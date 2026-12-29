//! Wi-Fi Direct: a Wi-Fi link between two computers without a network.
//!
//! Only Windows offers it to applications. macOS keeps its equivalent to itself, and on
//! Linux it depends on driver and NetworkManager support that is too uneven to rely on.

#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::WifiDirectTransport;

#[cfg(not(windows))]
pub type WifiDirectTransport = super::transport::Unsupported<WifiDirectUnsupported>;

/// Explains why there is no Wi-Fi Direct on this system.
#[cfg(not(windows))]
#[derive(Default)]
pub struct WifiDirectUnsupported;

#[cfg(not(windows))]
impl super::transport::Explanation for WifiDirectUnsupported {
    const KIND: crate::model::TransportKind = crate::model::TransportKind::WifiDirect;
    const DETAIL: &'static str = if cfg!(target_os = "macos") {
        "macOS does not offer Wi-Fi Direct to applications. Connect both computers to the same Wi-Fi network."
    } else {
        "Wi-Fi Direct is not supported on Linux. Connect both computers to the same Wi-Fi network."
    };
}
