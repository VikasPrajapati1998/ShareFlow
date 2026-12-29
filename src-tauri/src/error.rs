//! The single error type of the application and the codes sent to the interface and to peers.

use std::io;

use serde::{Deserialize, Serialize};

/// Result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Stable error codes shared with the interface (`ErrorCode` in `src/types/index.ts`) and
/// used in `Fail` frames between peers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCode {
    InvalidCode,
    CodeExpired,
    TooManyAttempts,
    SenderNotFound,
    ReceiverNotFound,
    ConnectionRefused,
    NetworkUnavailable,
    BluetoothUnavailable,
    UnsupportedTransport,
    TransferTooLarge,
    InsufficientDiskSpace,
    PermissionDenied,
    ChecksumMismatch,
    Cancelled,
    Declined,
    Interrupted,
    DestinationExists,
    FileChanged,
    NotFound,
    InvalidInput,
    Protocol,
    Busy,
    /// Also what an unknown code from a newer peer becomes.
    #[serde(other)]
    Internal,
}

impl ErrorCode {
    /// The message shown when no more specific one is known, for example for a code
    /// received from the other computer (whose own text is never displayed).
    pub fn default_message(self) -> &'static str {
        match self {
            Self::InvalidCode => "The code is not correct. Check it on the sending computer and try again.",
            Self::CodeExpired => "This code has expired. Ask the sender for a new one.",
            Self::TooManyAttempts => "Too many wrong codes were entered. The sender needs to create a new code.",
            Self::SenderNotFound => "No sender was found nearby. Check that both computers are on the same network and that the code is showing on the other computer.",
            Self::ReceiverNotFound => "The receiver did not come back in time.",
            Self::ConnectionRefused => "The other computer refused the connection. Its firewall may be blocking ShareFlow.",
            Self::NetworkUnavailable => "No local network is available. Connect to Wi-Fi or a cable and try again.",
            Self::BluetoothUnavailable => "Bluetooth is not available. Turn it on in your system settings, or use Wi-Fi.",
            Self::UnsupportedTransport => "This connection method is not supported on this computer.",
            Self::TransferTooLarge => "The transfer is larger than the 20 GB limit.",
            Self::InsufficientDiskSpace => "There is not enough free disk space.",
            Self::PermissionDenied => "ShareFlow does not have permission to use this file or folder.",
            Self::ChecksumMismatch => "A file did not arrive intact, so nothing was saved. Try the transfer again.",
            Self::Cancelled => "The transfer was cancelled.",
            Self::Declined => "The other person declined the transfer.",
            Self::Interrupted => "The connection to the other computer was lost.",
            Self::DestinationExists => "A file with this name already exists.",
            Self::FileChanged => "A file changed while it was being sent. Try the transfer again.",
            Self::NotFound => "The file or folder no longer exists.",
            Self::InvalidInput => "Something in the request was not valid.",
            Self::Protocol => "The other computer sent something unexpected, so the connection was closed. Check that both run the same version of ShareFlow.",
            Self::Busy => "The other computer is already busy with a transfer.",
            Self::Internal => "Something went wrong. Try again.",
        }
    }
}

/// An error with a stable code and a message fit for the user.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct Error {
    pub code: ErrorCode,
    pub message: String,
    #[source]
    source: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl Error {
    /// An error with a specific message.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), source: None }
    }

    /// Attaches the underlying cause, which is logged but not shown.
    pub fn caused_by(mut self, source: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Self {
        self.source = Some(source.into());
        self
    }

    /// A violation of the protocol by the peer. `detail` is only logged.
    pub fn protocol(detail: &str) -> Self {
        Self::from(ErrorCode::Protocol).caused_by(detail.to_owned())
    }

    /// An error reported by the other computer, worded from this side's point of view.
    pub fn from_peer(code: ErrorCode) -> Self {
        let message = match code {
            ErrorCode::InsufficientDiskSpace => "The other computer does not have enough free disk space.",
            ErrorCode::PermissionDenied | ErrorCode::DestinationExists => "The other computer could not save the files in the chosen folder.",
            ErrorCode::NotFound => "A file is no longer available on the other computer.",
            ErrorCode::TransferTooLarge => "The transfer is larger than the other computer accepts.",
            ErrorCode::Cancelled => "The other person cancelled the transfer.",
            ErrorCode::Internal | ErrorCode::InvalidInput => "Something went wrong on the other computer. Try again.",
            other => other.default_message(),
        };
        Self::new(code, message)
    }

    /// Wraps a filesystem error and names the file it concerns.
    pub fn file(name: &str, error: io::Error) -> Self {
        let code = io_code(&error).unwrap_or(ErrorCode::Internal);
        let message = match code {
            ErrorCode::PermissionDenied => format!("ShareFlow does not have permission to use \"{name}\"."),
            ErrorCode::NotFound => format!("\"{name}\" no longer exists."),
            ErrorCode::InsufficientDiskSpace => code.default_message().to_owned(),
            _ => format!("\"{name}\" could not be read or written."),
        };
        Self::new(code, message).caused_by(error)
    }

    /// True when the connection was lost, as opposed to ended on purpose.
    pub fn is_interruption(&self) -> bool {
        self.code == ErrorCode::Interrupted
    }
}

impl From<ErrorCode> for Error {
    fn from(code: ErrorCode) -> Self {
        Self::new(code, code.default_message())
    }
}

fn io_code(error: &io::Error) -> Option<ErrorCode> {
    Some(match error.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => ErrorCode::PermissionDenied,
        io::ErrorKind::NotFound => ErrorCode::NotFound,
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => ErrorCode::InsufficientDiskSpace,
        _ => return None,
    })
}

/// What the interface receives when a command or a session fails.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ErrorView {
    pub code: ErrorCode,
    pub message: String,
}

impl From<&Error> for ErrorView {
    fn from(error: &Error) -> Self {
        Self { code: error.code, message: error.message.clone() }
    }
}

impl Serialize for Error {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        ErrorView::from(self).serialize(serializer)
    }
}
