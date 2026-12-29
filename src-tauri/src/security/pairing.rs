//! Authenticates a TLS connection with the pairing code, or with the resume secret of an
//! earlier pairing. Both proofs cover the channel binding, so they are worthless on any
//! other connection. See `docs/PROTOCOL.md`, sections 3 and 7.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use spake2::{Ed25519Group, Identity, Password, Spake2};
use tokio::io::AsyncWriteExt;
use tokio::time::timeout;
use zeroize::Zeroizing;

use crate::error::{Error, ErrorCode, Result};
use crate::networking::transport::BoxedStream;
use crate::security::code::{PairingCode, PairingGate};
use crate::security::tls::ChannelBinding;
use crate::transfer::frame::{
    read_frame, write_frame, Frame, Hello, HelloMode, MAX_HANDSHAKE_FRAME, PROTOCOL_VERSION,
};

const STEP_TIMEOUT: Duration = Duration::from_secs(8);
const RECEIVER: &[u8] = b"shareflow receiver";
const SENDER: &[u8] = b"shareflow sender";

type HmacSha256 = Hmac<Sha256>;
type Key = Zeroizing<[u8; 32]>;

/// What both sides hold after a successful pairing.
pub struct SessionKeys {
    /// Lets the receiver return after a lost connection.
    pub resume_secret: Key,
    /// Four digits both screens show.
    pub verification: String,
}

/// Permission to resume one transfer, kept by the sender.
pub struct ResumeTicket {
    pub transfer_id: String,
    pub secret: Key,
}

/// The outcome of a receiver's handshake with the sender.
pub enum Admission {
    Paired(SessionKeys),
    Resumed,
}

/// Decides who may connect to the sender. Shared by all connection attempts.
#[derive(Clone)]
pub struct Doorkeeper(Arc<Mutex<DoorState>>);

struct DoorState {
    gate: PairingGate,
    ticket: Option<ResumeTicket>,
}

impl Default for Doorkeeper {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(DoorState { gate: PairingGate::closed(), ticket: None })))
    }
}

impl Doorkeeper {
    fn state(&self) -> MutexGuard<'_, DoorState> {
        // The state is replaced as a whole, so it is valid even after a panic elsewhere.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Issues a new pairing code and forgets any resume permission.
    pub fn issue_code(&self, lifetime: Duration) -> Result<PairingCode> {
        let mut state = self.state();
        state.ticket = None;
        state.gate.issue(lifetime, Instant::now())
    }

    /// Reports why the current code is unusable, if it is.
    pub fn check_code(&self) -> Result<()> {
        self.state().gate.check(Instant::now())
    }

    /// Allows the paired receiver to come back.
    pub fn allow_resume(&self, ticket: ResumeTicket) {
        self.state().ticket = Some(ticket);
    }

    /// Runs the sender's side of the handshake. On failure the receiver is told the reason.
    pub async fn admit(&self, stream: &mut BoxedStream, binding: &ChannelBinding) -> Result<Admission> {
        let result = self.admit_inner(stream, binding).await;
        if let Err(error) = &result {
            // The peer may already be gone; the original error is what matters.
            let _ = timeout(STEP_TIMEOUT, async {
                write_frame(stream, &Frame::Fail(error.code)).await?;
                stream.shutdown().await.map_err(crate::transfer::frame::connection_lost)?;
                // Reading until the end lets the message arrive before the socket closes.
                while read_frame(stream, MAX_HANDSHAKE_FRAME).await.is_ok() {}
                Ok::<_, Error>(())
            })
            .await;
        }
        result
    }

    async fn admit_inner(&self, stream: &mut BoxedStream, binding: &ChannelBinding) -> Result<Admission> {
        let Frame::Hello(hello) = next(stream).await? else {
            return Err(Error::protocol("expected hello"));
        };
        if hello.version != PROTOCOL_VERSION {
            return Err(Error::protocol("different protocol version"));
        }
        match hello.mode {
            HelloMode::Pair { message } => self.pair(stream, binding, &message).await.map(Admission::Paired),
            HelloMode::Resume { transfer_id, proof } => {
                let reply = {
                    let state = self.state();
                    let ticket = state
                        .ticket
                        .as_ref()
                        .filter(|t| t.transfer_id == transfer_id)
                        .ok_or(ErrorCode::ReceiverNotFound)?;
                    verify(&ticket.secret, RECEIVER, binding, &proof)?;
                    prove(&ticket.secret, SENDER, binding)
                };
                write_frame(stream, &Frame::HelloReply(reply)).await?;
                Ok(Admission::Resumed)
            }
        }
    }

    async fn pair(&self, stream: &mut BoxedStream, binding: &ChannelBinding, theirs: &[u8]) -> Result<SessionKeys> {
        let attempt = self.state().gate.begin_attempt(Instant::now())?;
        let (exchange, message) = Spake2::<Ed25519Group>::start_b(
            &Password::new(attempt.code.digits().as_bytes()),
            &Identity::new(RECEIVER),
            &Identity::new(SENDER),
        );
        let secret = exchange.finish(theirs).map_err(|_| Error::protocol("invalid key exchange"))?;
        let schedule = KeySchedule::new(&Zeroizing::new(secret), binding)?;
        write_frame(stream, &Frame::HelloReply(message)).await?;

        let Frame::Confirm(proof) = next(stream).await? else {
            return Err(Error::protocol("expected confirmation"));
        };
        verify(&schedule.confirm, RECEIVER, binding, &proof).map_err(|_| ErrorCode::InvalidCode)?;
        self.state().gate.redeem(&attempt, Instant::now())?;
        write_frame(stream, &Frame::Confirm(prove(&schedule.confirm, SENDER, binding))).await?;
        Ok(schedule.keys)
    }
}

/// Runs the receiver's side of the first handshake with the code the user entered.
pub async fn pair_with_sender(stream: &mut BoxedStream, binding: &ChannelBinding, code: &PairingCode) -> Result<SessionKeys> {
    let (exchange, message) = Spake2::<Ed25519Group>::start_a(
        &Password::new(code.digits().as_bytes()),
        &Identity::new(RECEIVER),
        &Identity::new(SENDER),
    );
    let hello = Hello { version: PROTOCOL_VERSION, mode: HelloMode::Pair { message } };
    write_frame(stream, &Frame::Hello(hello)).await?;
    let Frame::HelloReply(theirs) = next(stream).await? else {
        return Err(Error::protocol("expected hello reply"));
    };
    let secret = exchange.finish(&theirs).map_err(|_| Error::protocol("invalid key exchange"))?;
    let schedule = KeySchedule::new(&Zeroizing::new(secret), binding)?;
    write_frame(stream, &Frame::Confirm(prove(&schedule.confirm, RECEIVER, binding))).await?;
    let Frame::Confirm(proof) = next(stream).await? else {
        return Err(Error::protocol("expected confirmation"));
    };
    verify(&schedule.confirm, SENDER, binding, &proof).map_err(|_| ErrorCode::InvalidCode)?;
    Ok(schedule.keys)
}

/// Runs the receiver's side of the handshake after a lost connection.
pub async fn resume_with_sender(stream: &mut BoxedStream, binding: &ChannelBinding, transfer_id: &str, secret: &Key) -> Result<()> {
    let mode = HelloMode::Resume {
        transfer_id: transfer_id.to_owned(),
        proof: prove(secret, RECEIVER, binding),
    };
    write_frame(stream, &Frame::Hello(Hello { version: PROTOCOL_VERSION, mode })).await?;
    let Frame::HelloReply(proof) = next(stream).await? else {
        return Err(Error::protocol("expected resume reply"));
    };
    verify(secret, SENDER, binding, &proof)
}

/// Reads the next handshake frame; a `Fail` frame becomes the error it carries.
async fn next(stream: &mut BoxedStream) -> Result<Frame> {
    match timeout(STEP_TIMEOUT, read_frame(stream, MAX_HANDSHAKE_FRAME)).await {
        Ok(Ok(Frame::Fail(code))) => Err(code.into()),
        Ok(other) => other,
        Err(_) => Err(ErrorCode::Interrupted.into()),
    }
}

struct KeySchedule {
    confirm: Key,
    keys: SessionKeys,
}

impl KeySchedule {
    fn new(shared_secret: &[u8], binding: &ChannelBinding) -> Result<Self> {
        let hkdf = Hkdf::<Sha256>::new(Some(binding), shared_secret);
        let expand = |label: &[u8]| -> Result<Key> {
            let mut key = Key::default();
            hkdf.expand(label, key.as_mut())
                .map_err(|e| Error::from(ErrorCode::Internal).caused_by(e.to_string()))?;
            Ok(key)
        };
        let digest = expand(b"shareflow v1 verification")?;
        let number = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 10_000;
        Ok(Self {
            confirm: expand(b"shareflow v1 confirm")?,
            keys: SessionKeys {
                resume_secret: expand(b"shareflow v1 resume")?,
                verification: format!("{:02} {:02}", number / 100, number % 100),
            },
        })
    }
}

fn mac(key: &Key, role: &[u8], binding: &ChannelBinding) -> HmacSha256 {
    // HMAC accepts keys of every length, so this cannot fail for a 32-byte key.
    let mut mac = HmacSha256::new_from_slice(key.as_ref()).expect("HMAC takes any key length");
    mac.update(role);
    mac.update(binding);
    mac
}

fn prove(key: &Key, role: &[u8], binding: &ChannelBinding) -> Vec<u8> {
    mac(key, role, binding).finalize().into_bytes().to_vec()
}

/// Compares in constant time.
fn verify(key: &Key, role: &[u8], binding: &ChannelBinding, proof: &[u8]) -> Result<()> {
    mac(key, role, binding)
        .verify_slice(proof)
        .map_err(|_| Error::protocol("authentication failed"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::code::MAX_ATTEMPTS;
    use crate::security::tls::{self, TlsIdentity};

    const LIFETIME: Duration = Duration::from_secs(60);

    /// Runs both sides over TLS in memory.
    async fn handshake(door: &Doorkeeper, code: &str) -> (Result<Admission>, Result<SessionKeys>) {
        let (a, b) = tokio::io::duplex(64 * 1024);
        let identity = TlsIdentity::generate().unwrap();
        let code = PairingCode::parse(code).unwrap();
        tokio::join!(
            async {
                let (mut stream, binding) = identity.accept(Box::new(a)).await?;
                door.admit(&mut stream, &binding).await
            },
            async {
                let (mut stream, binding) = tls::connect(Box::new(b)).await?;
                pair_with_sender(&mut stream, &binding, &code).await
            }
        )
    }

    fn other_code(code: &PairingCode) -> &'static str {
        if code.digits() == "000000" { "000001" } else { "000000" }
    }

    #[tokio::test]
    async fn the_right_code_gives_both_sides_the_same_keys() {
        let door = Doorkeeper::default();
        let code = door.issue_code(LIFETIME).unwrap();
        let (sender, receiver) = handshake(&door, code.digits()).await;
        let (Admission::Paired(sender), receiver) = (sender.unwrap(), receiver.unwrap()) else {
            panic!("expected a pairing");
        };
        assert_eq!(*sender.resume_secret, *receiver.resume_secret);
        assert_eq!(sender.verification, receiver.verification);
        assert_eq!(sender.verification.len(), 5);
    }

    #[tokio::test]
    async fn wrong_codes_fail_and_then_lock_the_code() {
        let door = Doorkeeper::default();
        let code = door.issue_code(LIFETIME).unwrap();
        for _ in 0..MAX_ATTEMPTS {
            let (sender, receiver) = handshake(&door, other_code(&code)).await;
            assert_eq!(sender.err().unwrap().code, ErrorCode::InvalidCode);
            assert_eq!(receiver.err().unwrap().code, ErrorCode::InvalidCode);
        }
        // Even the right code is refused now.
        let (_, receiver) = handshake(&door, code.digits()).await;
        assert_eq!(receiver.err().unwrap().code, ErrorCode::TooManyAttempts);
    }

    #[tokio::test]
    async fn an_expired_code_is_reported_as_expired() {
        let door = Doorkeeper::default();
        let code = door.issue_code(Duration::ZERO).unwrap();
        let (_, receiver) = handshake(&door, code.digits()).await;
        assert_eq!(receiver.err().unwrap().code, ErrorCode::CodeExpired);
    }

    /// The attacker terminates TLS on both sides and forwards every message unchanged.
    #[tokio::test]
    async fn a_relay_in_the_middle_is_detected() {
        let door = Doorkeeper::default();
        let code = door.issue_code(LIFETIME).unwrap();
        let (sender_end, relay_a) = tokio::io::duplex(64 * 1024);
        let (relay_b, receiver_end) = tokio::io::duplex(64 * 1024);
        let (real, fake) = (TlsIdentity::generate().unwrap(), TlsIdentity::generate().unwrap());
        let relay = tokio::spawn(async move {
            let (mut to_sender, _) = tls::connect(Box::new(relay_a)).await?;
            let (mut to_receiver, _) = fake.accept(Box::new(relay_b)).await?;
            tokio::io::copy_bidirectional(&mut to_sender, &mut to_receiver)
                .await
                .map_err(crate::transfer::frame::connection_lost)
        });
        let (sender, receiver) = tokio::join!(
            async {
                let (mut stream, binding) = real.accept(Box::new(sender_end)).await?;
                door.admit(&mut stream, &binding).await
            },
            async {
                let (mut stream, binding) = tls::connect(Box::new(receiver_end)).await?;
                pair_with_sender(&mut stream, &binding, &code).await
            }
        );
        assert_eq!(sender.err().unwrap().code, ErrorCode::InvalidCode);
        assert!(receiver.is_err());
        relay.abort();
    }

    #[test]
    fn a_resume_proof_is_bound_to_connection_and_role() {
        let key = Key::new([7; 32]);
        let proof = prove(&key, RECEIVER, &[1; 32]);
        assert!(verify(&key, RECEIVER, &[1; 32], &proof).is_ok());
        assert!(verify(&key, RECEIVER, &[2; 32], &proof).is_err(), "replay on another connection");
        assert!(verify(&key, SENDER, &[1; 32], &proof).is_err(), "reflection");
        assert!(verify(&Key::new([8; 32]), RECEIVER, &[1; 32], &proof).is_err());
    }
}
