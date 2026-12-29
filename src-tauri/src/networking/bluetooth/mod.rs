//! Bluetooth Classic with RFCOMM, a stream connection suited to files.
//!
//! Bluetooth LE is not used: its small attributes are made for sensors, not for megabytes.
//! The computers must first be paired in the system's Bluetooth settings.

#[cfg(all(target_os = "linux", feature = "bluez"))]
mod bluez;
#[cfg(windows)]
mod windows;

#[cfg(all(target_os = "linux", feature = "bluez"))]
pub use bluez::BluetoothTransport;
#[cfg(windows)]
pub use windows::{bytes_of, BluetoothTransport};

/// Identifies the ShareFlow service among the services of a Bluetooth device.
#[cfg(any(windows, all(target_os = "linux", feature = "bluez")))]
const SERVICE_UUID: u128 = 0x5a1b7e0c_3f64_4d0e_9c1a_7d52e8b6f301;

/// Major device class of computers; others, such as headphones, are not contacted.
#[cfg(any(windows, all(target_os = "linux", feature = "bluez")))]
const COMPUTER_CLASS: u32 = 1;

#[cfg(not(any(windows, all(target_os = "linux", feature = "bluez"))))]
pub type BluetoothTransport = super::transport::Unsupported<BluetoothUnsupported>;

/// Explains why there is no Bluetooth in this build.
#[cfg(not(any(windows, all(target_os = "linux", feature = "bluez"))))]
#[derive(Default)]
pub struct BluetoothUnsupported;

#[cfg(not(any(windows, all(target_os = "linux", feature = "bluez"))))]
impl super::transport::Explanation for BluetoothUnsupported {
    const KIND: crate::model::TransportKind = crate::model::TransportKind::Bluetooth;
    const DETAIL: &'static str = if cfg!(target_os = "macos") {
        "Bluetooth transfers are not supported on macOS yet. Use Wi-Fi."
    } else {
        "This build does not include Bluetooth. Use Wi-Fi."
    };
}
