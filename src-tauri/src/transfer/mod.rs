//! The transfer engine. It knows nothing about the interface or about how the connection
//! was made: it works on streams and reports through a `SessionView`.

pub mod channel;
pub mod checksum;
pub mod frame;
pub mod manifest;
pub mod progress;
pub mod receiver;
pub mod sender;
pub mod session;
