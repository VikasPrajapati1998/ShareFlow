//! Types shown by the interface. They mirror `src/types/index.ts`.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::ErrorView;

/// One mebibyte; sizes are shown in units of 1024.
pub const MB: u64 = 1024 * 1024;
/// One gibibyte.
pub const GB: u64 = 1024 * MB;
/// The hard limit for one transfer, which settings can only lower.
pub const HARD_MAX_BYTES: u64 = 20 * GB;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TransportKind {
    Lan,
    WifiDirect,
    Bluetooth,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TransportPreference {
    #[default]
    Auto,
    Lan,
    WifiDirect,
    Bluetooth,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OperatingSystem {
    Windows,
    Linux,
    Macos,
    #[serde(other)]
    Unknown,
}

impl OperatingSystem {
    /// The system this build runs on.
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else if cfg!(target_os = "macos") {
            Self::Macos
        } else {
            Self::Unknown
        }
    }

    /// The identifier used in discovery records.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Macos => "macos",
            Self::Unknown => "unknown",
        }
    }

    /// Parses an identifier from a discovery record.
    pub fn from_id(id: &str) -> Self {
        match id {
            "windows" => Self::Windows,
            "linux" => Self::Linux,
            "macos" => Self::Macos,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransportStatus {
    pub kind: TransportKind,
    pub available: bool,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    Send,
    Receive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Preparing,
    Waiting,
    CodeExpired,
    Confirming,
    AwaitingApproval,
    Searching,
    Choosing,
    Connecting,
    AwaitingSender,
    Reviewing,
    Transferring,
    Reconnecting,
    Verifying,
    Completed,
    Failed,
    Cancelled,
}

impl Phase {
    /// True when the session is over.
    pub fn is_final(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct PeerInfo {
    pub name: String,
    pub os: OperatingSystem,
    pub transport: TransportKind,
    pub verification: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CandidateView {
    pub id: String,
    pub name: String,
    pub os: OperatingSystem,
    pub transport: TransportKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EntryKind {
    File,
    Text,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfferEntry {
    pub id: u32,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub mime: Option<String>,
    pub kind: EntryKind,
    pub text_preview: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub entries: Vec<OfferEntry>,
    pub file_count: usize,
    pub text_count: usize,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub current_file: Option<String>,
    pub files_done: usize,
    pub files_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub bytes_per_second: u64,
    pub seconds_remaining: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferResult {
    pub destination: Option<PathBuf>,
    pub files_transferred: usize,
    pub files_skipped: usize,
    pub texts_transferred: usize,
    pub bytes_transferred: u64,
}

/// A complete picture of the running session. Fields of the other role stay at their defaults.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub role: Role,
    pub phase: Phase,
    pub peer: Option<PeerInfo>,
    pub progress: Option<Progress>,
    pub error: Option<ErrorView>,
    pub result: Option<TransferResult>,
    pub notices: Vec<String>,
    pub code: Option<String>,
    pub code_expires_at: Option<u64>,
    pub addresses: Vec<String>,
    pub transports: Vec<TransportKind>,
    pub total_bytes: u64,
    pub file_count: usize,
    pub candidates: Vec<CandidateView>,
    pub offer: Option<Offer>,
}

impl Session {
    /// A new session in its first phase.
    pub fn new(id: String, role: Role) -> Self {
        Self {
            id,
            role,
            phase: match role {
                Role::Send => Phase::Preparing,
                Role::Receive => Phase::Searching,
            },
            peer: None,
            progress: None,
            error: None,
            result: None,
            notices: Vec::new(),
            code: None,
            code_expires_at: None,
            addresses: Vec::new(),
            transports: Vec::new(),
            total_bytes: 0,
            file_count: 0,
            candidates: Vec::new(),
            offer: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictAction {
    Rename,
    Skip,
    Replace,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptRequest {
    pub destination: PathBuf,
    pub default_action: ConflictAction,
    #[serde(default)]
    pub overrides: HashMap<u32, ConflictAction>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Conflict {
    pub id: u32,
    pub path: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DestinationCheck {
    pub conflicts: Vec<Conflict>,
    pub required_bytes: u64,
    pub free_bytes: u64,
    pub enough_space: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReceivedText {
    pub id: u32,
    pub name: String,
    pub text: String,
    pub truncated: bool,
    pub size: u64,
}
