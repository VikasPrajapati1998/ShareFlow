// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(error) = shareflow_lib::desktop::run() {
        tracing::error!(%error, "ShareFlow could not start");
        eprintln!("ShareFlow could not start: {error}");
        std::process::exit(1);
    }
}
