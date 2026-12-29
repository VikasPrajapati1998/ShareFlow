//! One log for the whole application: a file per day, kept for a week.

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;

/// Starts logging to `folder`. Keep the guard until the program ends, or lines are lost.
/// Returns `None` if the folder cannot be used; the app works without a log.
pub fn start(folder: &Path) -> Option<WorkerGuard> {
    // The appender looks for old files first and complains if the folder is missing.
    std::fs::create_dir_all(folder).ok()?;
    let files = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("shareflow")
        .filename_suffix("log")
        .max_log_files(7)
        .build(folder)
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(files);
    let filter = EnvFilter::try_from_env("SHAREFLOW_LOG").unwrap_or_else(|_| EnvFilter::new("info,mdns_sd=warn"));
    tracing_subscriber::fmt().with_env_filter(filter).with_ansi(false).with_writer(writer).try_init().ok()?;
    Some(guard)
}
