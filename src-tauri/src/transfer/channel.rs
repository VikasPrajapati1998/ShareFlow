//! An authenticated connection: frames in both directions, keep-alive and orderly closing.

use std::time::Duration;

use tokio::io::{AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::sync::{mpsc, Mutex};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::error::{Error, ErrorCode, Result};
use crate::networking::transport::BoxedStream;
use crate::transfer::frame::{connection_lost, read_frame, Frame, MAX_FRAME};

const PING_INTERVAL: Duration = Duration::from_secs(5);
/// Silence after which the connection counts as lost.
const SILENCE_LIMIT: Duration = Duration::from_secs(20);
/// Long enough for the content still in transit on a slow connection to arrive first.
const CLOSE_LIMIT: Duration = Duration::from_secs(15);
/// Frames waiting in each direction; bounds the memory used to a few chunks.
const QUEUE: usize = 4;

enum Outgoing {
    Frame(Vec<u8>),
    Close,
}

/// Sends and receives frames through two background tasks. Dropping it cuts the connection.
pub struct Channel {
    outgoing: mpsc::Sender<Outgoing>,
    incoming: Mutex<mpsc::Receiver<Result<Frame>>>,
    writer: JoinHandle<()>,
    reader: JoinHandle<()>,
}

impl Channel {
    /// Takes over a stream whose peer is authenticated. Needs a Tokio runtime.
    pub fn new(stream: BoxedStream) -> Self {
        let (read_half, write_half) = tokio::io::split(stream);
        let (outgoing, to_write) = mpsc::channel(QUEUE);
        let (received, incoming) = mpsc::channel(QUEUE);
        Self {
            outgoing,
            incoming: Mutex::new(incoming),
            writer: tokio::spawn(async move {
                if let Err(error) = write_loop(write_half, to_write).await {
                    tracing::debug!(?error, "connection can no longer be written");
                }
            }),
            reader: tokio::spawn(read_loop(read_half, received)),
        }
    }

    /// Queues a frame; waits while the queue is full.
    pub async fn send(&self, frame: Frame) -> Result<()> {
        let bytes = frame.encode()?;
        self.outgoing.send(Outgoing::Frame(bytes)).await.map_err(|_| ErrorCode::Interrupted.into())
    }

    /// Waits for the next frame. A failure reported by the peer is returned as an error.
    /// Can be cancelled without losing a frame.
    pub async fn receive(&self) -> Result<Frame> {
        match self.incoming.lock().await.recv().await {
            Some(Ok(Frame::Fail(code))) => Err(Error::from_peer(code)),
            Some(other) => other,
            None => Err(ErrorCode::Interrupted.into()),
        }
    }

    /// Sends a last frame, closes the sending side and waits briefly for the peer to do
    /// the same, so that the last frame is not lost. Returns whether the peer said goodbye.
    pub async fn finish(&self, last: Frame) -> bool {
        let closing = async {
            self.send(last).await?;
            self.outgoing.send(Outgoing::Close).await.map_err(|_| Error::from(ErrorCode::Interrupted))?;
            let mut incoming = self.incoming.lock().await;
            let mut goodbye = false;
            while let Some(Ok(frame)) = incoming.recv().await {
                goodbye |= matches!(frame, Frame::Bye);
            }
            Ok::<_, Error>(goodbye)
        };
        matches!(timeout(CLOSE_LIMIT, closing).await, Ok(Ok(true)))
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.writer.abort();
        self.reader.abort();
    }
}

async fn write_loop(mut stream: WriteHalf<BoxedStream>, mut queue: mpsc::Receiver<Outgoing>) -> Result<()> {
    loop {
        let bytes = match timeout(PING_INTERVAL, queue.recv()).await {
            Ok(Some(Outgoing::Frame(bytes))) => bytes,
            Ok(Some(Outgoing::Close) | None) => return stream.shutdown().await.map_err(connection_lost),
            Err(_) => Frame::Ping.encode()?,
        };
        stream.write_all(&bytes).await.map_err(connection_lost)?;
        if queue.is_empty() {
            stream.flush().await.map_err(connection_lost)?;
        }
    }
}

async fn read_loop(mut stream: ReadHalf<BoxedStream>, received: mpsc::Sender<Result<Frame>>) {
    loop {
        let frame = match timeout(SILENCE_LIMIT, read_frame(&mut stream, MAX_FRAME)).await {
            Ok(Ok(Frame::Ping)) => continue,
            Ok(result) => result,
            Err(_) => Err(ErrorCode::Interrupted.into()),
        };
        let ended = frame.is_err();
        if received.send(frame).await.is_err() || ended {
            return;
        }
    }
}
