//! The boundary between connection methods and everything above them.
//!
//! A transport finds senders and produces byte streams. Encryption, pairing and the
//! transfer itself are the same for all of them.

use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;

use crate::error::{ErrorCode, Result};
use crate::model::{OperatingSystem, TransportKind, TransportStatus};

/// Any bidirectional byte stream.
pub trait ByteStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> ByteStream for T {}

/// An owned stream of unknown kind.
pub type BoxedStream = Box<dyn ByteStream>;

/// What a sender makes visible to others nearby. It never contains the pairing code.
#[derive(Clone, Debug)]
pub struct Advertisement {
    /// Random identifier of the send session.
    pub session_id: String,
    pub device_name: String,
    /// False when the user turned automatic discovery off.
    pub discoverable: bool,
}

/// A sender found by a transport.
#[derive(Clone, Debug)]
pub struct Candidate {
    /// The advertised session identifier, or an address or device identifier without one.
    pub id: String,
    pub name: String,
    pub os: OperatingSystem,
    pub kind: TransportKind,
    /// Where to connect, in the transport's own notation, best first.
    pub endpoints: Vec<String>,
}

/// A connection accepted by a sender.
pub struct Incoming {
    pub stream: BoxedStream,
    pub kind: TransportKind,
    /// Tells connections of different computers apart.
    pub peer: String,
}

/// Keeps a transport listening; dropping it stops listening and advertising.
pub trait Listening: Send {
    /// Addresses a person can type on the receiving computer.
    fn addresses(&self) -> Vec<String> {
        Vec::new()
    }

    /// Something the user should know, although listening works.
    fn notice(&self) -> Option<String> {
        None
    }
}

/// Keeps `guard`, which the connection depends on, for exactly as long as the connection.
pub fn hold_while_open<S, G>(mut stream: S, guard: G) -> BoxedStream
where
    S: ByteStream + 'static,
    G: Send + 'static,
{
    let (ours, mut theirs) = tokio::io::duplex(256 * 1024);
    tokio::spawn(async move {
        // An error here means a lost connection, which the user of the stream notices itself.
        let _ = tokio::io::copy_bidirectional(&mut stream, &mut theirs).await;
        drop(guard);
    });
    Box::new(ours)
}

/// One way of connecting two computers.
#[async_trait]
pub trait Transport: Send + Sync {
    /// Which method this is.
    fn kind(&self) -> TransportKind;

    /// Checks hardware, drivers and settings now.
    async fn status(&self) -> TransportStatus;

    /// Starts accepting connections and delivers them to `incoming`.
    async fn listen(
        &self,
        advertisement: &Advertisement,
        incoming: mpsc::Sender<Incoming>,
    ) -> Result<Box<dyn Listening>>;

    /// Looks for senders and returns those found within the transport's own time limit.
    async fn discover(&self) -> Result<Vec<Candidate>>;

    /// Opens a stream to a sender.
    async fn connect(&self, candidate: &Candidate) -> Result<BoxedStream>;
}

/// Why a method does not exist on a platform.
pub trait Explanation: Send + Sync {
    const KIND: TransportKind;
    const DETAIL: &'static str;
}

/// Stands in for a method that this platform or build does not have. It never pretends.
#[derive(Default)]
pub struct Unsupported<E>(std::marker::PhantomData<E>);

#[async_trait]
impl<E: Explanation> Transport for Unsupported<E> {
    fn kind(&self) -> TransportKind {
        E::KIND
    }

    async fn status(&self) -> TransportStatus {
        TransportStatus { kind: E::KIND, available: false, detail: E::DETAIL.to_owned() }
    }

    async fn listen(&self, _: &Advertisement, _: mpsc::Sender<Incoming>) -> Result<Box<dyn Listening>> {
        Err(ErrorCode::UnsupportedTransport.into())
    }

    async fn discover(&self) -> Result<Vec<Candidate>> {
        Err(ErrorCode::UnsupportedTransport.into())
    }

    async fn connect(&self, _: &Candidate) -> Result<BoxedStream> {
        Err(ErrorCode::UnsupportedTransport.into())
    }
}
