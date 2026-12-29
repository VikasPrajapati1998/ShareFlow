//! ShareFlow: direct, encrypted file sharing between nearby computers.

pub mod app;
#[cfg(feature = "desktop")]
mod commands;
pub mod database;
#[cfg(feature = "desktop")]
pub mod desktop;
pub mod error;
pub mod filesystem;
#[cfg(feature = "desktop")]
mod logging;
pub mod model;
pub mod networking;
mod power;
pub mod security;
pub mod transfer;
