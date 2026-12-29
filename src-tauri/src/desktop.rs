//! The Tauri shell: window, plugins, commands and events.

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, RunEvent};
use tauri_plugin_notification::NotificationExt;

use crate::app::{App, Observer};
use crate::model::Session;
use crate::{commands, logging};

/// Event that carries the session, or null when it was dismissed.
const SESSION_EVENT: &str = "session-update";
/// Overrides the data folder, for example to run two copies on one computer.
const DATA_DIR_VARIABLE: &str = "SHAREFLOW_DATA_DIR";

struct WindowObserver(AppHandle);

impl Observer for WindowObserver {
    fn session_changed(&self, session: Option<&Session>) {
        if let Err(error) = self.0.emit(SESSION_EVENT, session) {
            tracing::warn!(%error, "the interface could not be updated");
        }
    }

    fn notify(&self, title: &str, body: &str) {
        if let Err(error) = self.0.notification().builder().title(title).body(body).show() {
            tracing::warn!(%error, "the notification could not be shown");
        }
    }
}

/// Starts the application and returns when it is closed.
pub fn run() -> tauri::Result<()> {
    tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|tauri| {
            let paths = tauri.path();
            let data_dir = match std::env::var_os(DATA_DIR_VARIABLE) {
                Some(folder) => PathBuf::from(folder),
                None => paths.app_local_data_dir()?,
            };
            if let Some(guard) = logging::start(&data_dir.join("logs")) {
                tauri.manage(guard);
            }
            let downloads = paths.download_dir().or_else(|_| paths.home_dir())?;
            let observer = Arc::new(WindowObserver(tauri.handle().clone()));
            let app = App::open(&data_dir, downloads.clone(), Arc::clone(&observer) as Arc<dyn Observer>).or_else(|error| {
                tracing::error!(?error, "the data folder cannot be used, using a temporary one");
                App::open(&std::env::temp_dir().join("shareflow"), downloads, observer)
            })?;
            tauri.manage(app);
            tracing::info!(version = %tauri.package_info().version, "started");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::get_transports,
            commands::inspect_paths,
            commands::start_send,
            commands::confirm_send,
            commands::regenerate_code,
            commands::start_receive,
            commands::choose_sender,
            commands::check_destination,
            commands::accept_transfer,
            commands::reject_transfer,
            commands::cancel_session,
            commands::end_session,
            commands::get_session,
            commands::read_received_texts,
            commands::copy_received_text,
            commands::save_received_text,
            commands::open_received_folder,
            commands::list_history,
            commands::clear_history,
            commands::get_settings,
            commands::update_settings,
        ])
        .build(tauri::generate_context!())?
        .run(|handle, event| {
            // The process ends right after this event without running destructors.
            if let RunEvent::Exit = event {
                tauri::async_runtime::block_on(handle.state::<App>().shut_down());
            }
        });
    Ok(())
}
