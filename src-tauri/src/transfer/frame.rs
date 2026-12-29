//! The wire format: `u32 length | u8 type | payload`. See `docs/PROTOCOL.md`.

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::error::{Error, ErrorCode, Result};
use crate::model::OperatingSystem;
use crate::transfer::manifest::Manifest;

/// Version of the protocol; both sides must use the same one.
pub const PROTOCOL_VERSION: u32 = 1;
/// Largest frame accepted before the peer is authenticated.
pub const MAX_HANDSHAKE_FRAME: usize = 4 * 1024;
/// Largest frame accepted afterwards.
pub const MAX_FRAME: usize = 8 * 1024 * 1024;
/// Largest piece of file content in one frame.
pub const MAX_DATA: usize = 1024 * 1024;

const DATA_HEADER: usize = 4 + 8;

/// How the receiver wants to be authenticated.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HelloMode {
    /// First contact: the receiver's SPAKE2 message.
    Pair { message: Vec<u8> },
    /// Return after a lost connection: proof of the resume secret.
    Resume { transfer_id: String, proof: Vec<u8> },
}

/// The receiver's first frame.
#[derive(Debug, Serialize, Deserialize)]
pub struct Hello {
    pub version: u32,
    pub mode: HelloMode,
}

/// How a device introduces itself once it is authenticated.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    pub os: OperatingSystem,
}

/// The receiver's choice for one manifest entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Decision {
    /// Send the content from this byte onwards.
    From(u64),
    /// The receiver has all of it already (after resuming).
    Done,
    /// The receiver does not want it.
    Skip,
}

/// One message between peers.
#[derive(Debug)]
pub enum Frame {
    Hello(Hello),
    HelloReply(Vec<u8>),
    Confirm(Vec<u8>),
    Device(Device),
    Offer(Manifest),
    Accept(Vec<Decision>),
    FileStart { id: u32, offset: u64 },
    Data { id: u32, offset: u64, bytes: Vec<u8> },
    FileEnd { id: u32 },
    AllSent,
    Complete,
    Bye,
    Ping,
    Fail(ErrorCode),
}

impl Frame {
    fn type_id(&self) -> u8 {
        match self {
            Self::Hello(_) => 1,
            Self::HelloReply(_) => 2,
            Self::Confirm(_) => 3,
            Self::Device(_) => 4,
            Self::Offer(_) => 5,
            Self::Accept(_) => 6,
            Self::FileStart { .. } => 7,
            Self::Data { .. } => 8,
            Self::FileEnd { .. } => 9,
            Self::AllSent => 10,
            Self::Complete => 11,
            Self::Bye => 12,
            Self::Ping => 13,
            Self::Fail(_) => 14,
        }
    }

    /// Serialises the frame including its length prefix.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut out = vec![0, 0, 0, 0, self.type_id()];
        match self {
            Self::Hello(v) => write_json(&mut out, v)?,
            Self::HelloReply(v) | Self::Confirm(v) => out.extend_from_slice(v),
            Self::Device(v) => write_json(&mut out, v)?,
            Self::Offer(v) => write_json(&mut out, v)?,
            Self::Accept(v) => write_json(&mut out, v)?,
            Self::FileStart { id, offset } => {
                out.extend_from_slice(&id.to_be_bytes());
                out.extend_from_slice(&offset.to_be_bytes());
            }
            Self::Data { id, offset, bytes } => {
                out.reserve_exact(DATA_HEADER + bytes.len());
                out.extend_from_slice(&id.to_be_bytes());
                out.extend_from_slice(&offset.to_be_bytes());
                out.extend_from_slice(bytes);
            }
            Self::FileEnd { id } => out.extend_from_slice(&id.to_be_bytes()),
            Self::AllSent | Self::Complete | Self::Bye | Self::Ping => {}
            Self::Fail(code) => write_json(&mut out, code)?,
        }
        let length = out.len() - 4;
        if length > MAX_FRAME {
            return Err(Error::new(ErrorCode::InvalidInput, "There are too many files for one transfer."));
        }
        // The check above keeps the length well inside u32.
        out[..4].copy_from_slice(&(length as u32).to_be_bytes());
        Ok(out)
    }

    /// Parses a frame body (type byte and payload) from the peer.
    pub fn decode(body: &[u8]) -> Result<Self> {
        let (&type_id, payload) = body.split_first().ok_or_else(|| Error::protocol("empty frame"))?;
        Ok(match type_id {
            1 => Self::Hello(read_json(payload)?),
            2 => Self::HelloReply(payload.to_vec()),
            3 => Self::Confirm(payload.to_vec()),
            4 => Self::Device(read_json(payload)?),
            5 => Self::Offer(read_json(payload)?),
            6 => Self::Accept(read_json(payload)?),
            7 => {
                let (id, offset) = read_position(payload)?;
                expect_length(payload, DATA_HEADER)?;
                Self::FileStart { id, offset }
            }
            8 => {
                let (id, offset) = read_position(payload)?;
                let bytes = &payload[DATA_HEADER..];
                if bytes.is_empty() || bytes.len() > MAX_DATA {
                    return Err(Error::protocol("data frame of invalid size"));
                }
                Self::Data { id, offset, bytes: bytes.to_vec() }
            }
            9 => {
                let id = payload.try_into().map_err(|_| Error::protocol("invalid file end"))?;
                Self::FileEnd { id: u32::from_be_bytes(id) }
            }
            10..=13 => {
                expect_length(payload, 0)?;
                match type_id {
                    10 => Self::AllSent,
                    11 => Self::Complete,
                    12 => Self::Bye,
                    _ => Self::Ping,
                }
            }
            14 => Self::Fail(read_json(payload)?),
            _ => return Err(Error::protocol("unknown frame type")),
        })
    }
}

/// Reads one frame of at most `max` bytes. A closed or broken stream is an interruption.
pub async fn read_frame<R: AsyncRead + Unpin + ?Sized>(reader: &mut R, max: usize) -> Result<Frame> {
    let length = reader.read_u32().await.map_err(connection_lost)? as usize;
    if length == 0 || length > max {
        return Err(Error::protocol("frame length out of range"));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).await.map_err(connection_lost)?;
    Frame::decode(&body)
}

/// Writes and flushes one frame.
pub async fn write_frame<W: AsyncWrite + Unpin + ?Sized>(writer: &mut W, frame: &Frame) -> Result<()> {
    writer.write_all(&frame.encode()?).await.map_err(connection_lost)?;
    writer.flush().await.map_err(connection_lost)
}

/// Turns a stream error into the error for a lost connection.
pub fn connection_lost(error: std::io::Error) -> Error {
    Error::from(ErrorCode::Interrupted).caused_by(error)
}

fn write_json<T: Serialize>(out: &mut Vec<u8>, value: &T) -> Result<()> {
    serde_json::to_writer(out, value).map_err(|e| Error::from(ErrorCode::Internal).caused_by(e))
}

fn read_json<T: DeserializeOwned>(payload: &[u8]) -> Result<T> {
    serde_json::from_slice(payload).map_err(|e| Error::from(ErrorCode::Protocol).caused_by(e))
}

fn read_position(payload: &[u8]) -> Result<(u32, u64)> {
    let (id, rest) = payload.split_first_chunk::<4>().ok_or_else(|| Error::protocol("short frame"))?;
    let (offset, _) = rest.split_first_chunk::<8>().ok_or_else(|| Error::protocol("short frame"))?;
    Ok((u32::from_be_bytes(*id), u64::from_be_bytes(*offset)))
}

fn expect_length(payload: &[u8], length: usize) -> Result<()> {
    if payload.len() == length {
        Ok(())
    } else {
        Err(Error::protocol("frame has an unexpected length"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn read(bytes: &[u8]) -> Result<Frame> {
        read_frame(&mut &bytes[..], MAX_FRAME).await
    }

    #[tokio::test]
    async fn frames_survive_a_round_trip() {
        let data = Frame::Data { id: 7, offset: 1 << 40, bytes: vec![1, 2, 3] }.encode().unwrap();
        match read(&data).await.unwrap() {
            Frame::Data { id: 7, offset, bytes } => {
                assert_eq!(offset, 1 << 40);
                assert_eq!(bytes, [1, 2, 3]);
            }
            other => panic!("unexpected {other:?}"),
        }
        let accept = Frame::Accept(vec![Decision::From(5), Decision::Skip, Decision::Done]);
        match read(&accept.encode().unwrap()).await.unwrap() {
            Frame::Accept(d) => assert_eq!(d, [Decision::From(5), Decision::Skip, Decision::Done]),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[tokio::test]
    async fn hostile_frames_are_refused() {
        let cases: [&[u8]; 9] = [
            &[0, 0, 0, 0],                         // empty
            &[0xff, 0xff, 0xff, 0xff, 8],          // 4 GiB announced
            &[0, 0, 0, 1, 99],                     // unknown type
            &[0, 0, 0, 1, 5],                      // offer without content
            &[0, 0, 0, 3, 5, b'{', b'}'],          // offer without fields
            &[0, 0, 0, 2, 13, 0],                  // ping with payload
            &[0, 0, 0, 5, 8, 0, 0, 0, 1],          // data with a short header
            &[0, 0, 0, 13, 8, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0], // data without bytes
            &[0, 0, 0, 3, 9, 0, 1],                // short file end
        ];
        for case in cases {
            assert_eq!(read(case).await.unwrap_err().code, ErrorCode::Protocol, "{case:?}");
        }
    }

    #[tokio::test]
    async fn a_cut_frame_is_an_interruption() {
        assert!(read(&[0, 0, 0, 9, 8, 0]).await.unwrap_err().is_interruption());
    }

    #[tokio::test]
    async fn unknown_error_codes_are_tolerated() {
        let body = b"\x0e\"somethingNew\"";
        assert!(matches!(Frame::decode(body).unwrap(), Frame::Fail(ErrorCode::Internal)));
    }
}
