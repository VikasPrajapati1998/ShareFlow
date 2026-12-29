//! The commands the interface can call. They check input and pass it on; no logic lives here.

use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_opener::OpenerExt;

use crate::app::App;
use crate::database::{HistoryEntry, Settings};
use crate::error::{Error, ErrorCode, Result};
use crate::filesystem::selection::{self, Inspection};
use crate::model::{
    AcceptRequest, DestinationCheck, OperatingSystem, Phase, ReceivedText, Session, TransportStatus, HARD_MAX_BYTES,
};
use crate::transfer::session::{blocking, Action};

/// Fixed facts about this installation.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: String,
    device_name: String,
    os: OperatingSystem,
    hard_max_bytes: u64,
}

#[tauri::command]
pub async fn app_info(handle: AppHandle, app: State<'_, App>) -> Result<AppInfo> {
    Ok(AppInfo {
        version: handle.package_info().version.to_string(),
        device_name: app.settings()?.device_name,
        os: OperatingSystem::current(),
        hard_max_bytes: HARD_MAX_BYTES,
    })
}

#[tauri::command]
pub async fn get_transports(app: State<'_, App>) -> Result<Vec<TransportStatus>> {
    Ok(app.transports().await)
}

#[tauri::command]
pub async fn inspect_paths(paths: Vec<PathBuf>) -> Result<Inspection> {
    blocking(move || Ok(selection::inspect(&paths))).await
}

#[tauri::command]
pub async fn start_send(app: State<'_, App>, paths: Vec<PathBuf>, texts: Vec<String>) -> Result<Session> {
    app.start_send(paths, texts).await
}

#[tauri::command]
pub async fn confirm_send(app: State<'_, App>, accept: bool) -> Result<()> {
    app.with_session(async |s| s.act(Action::ConfirmSend(accept), &[Phase::Confirming]).await).await
}

#[tauri::command]
pub async fn regenerate_code(app: State<'_, App>) -> Result<()> {
    app.with_session(async |s| s.act(Action::RegenerateCode, &[Phase::Waiting, Phase::CodeExpired]).await).await
}

#[tauri::command]
pub async fn start_receive(app: State<'_, App>, code: String, address: Option<String>) -> Result<Session> {
    app.start_receive(&code, address.as_deref()).await
}

#[tauri::command]
pub async fn choose_sender(app: State<'_, App>, id: String) -> Result<()> {
    app.with_session(async |s| s.act(Action::ChooseSender(id), &[Phase::Choosing]).await).await
}

#[tauri::command]
pub async fn check_destination(app: State<'_, App>, destination: PathBuf) -> Result<DestinationCheck> {
    app.with_session(async |s| s.check_destination(destination).await).await
}

#[tauri::command]
pub async fn accept_transfer(app: State<'_, App>, request: AcceptRequest) -> Result<()> {
    app.with_session(async |s| s.accept(request).await).await
}

#[tauri::command]
pub async fn reject_transfer(app: State<'_, App>) -> Result<()> {
    app.with_session(async |s| s.act(Action::Reject, &[Phase::Reviewing]).await).await
}

#[tauri::command]
pub async fn cancel_session(app: State<'_, App>) -> Result<()> {
    app.with_session(async |s| {
        s.cancel();
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn end_session(app: State<'_, App>) -> Result<()> {
    app.end_session().await
}

#[tauri::command]
pub async fn get_session(app: State<'_, App>) -> Result<Option<Session>> {
    Ok(app.session().await)
}

#[tauri::command]
pub async fn read_received_texts(app: State<'_, App>) -> Result<Vec<ReceivedText>> {
    app.with_session(async |s| s.texts().await).await
}

#[tauri::command]
pub async fn copy_received_text(handle: AppHandle, app: State<'_, App>, id: u32) -> Result<()> {
    let text = app.with_session(async |s| s.full_text(id).await).await?;
    handle
        .clipboard()
        .write_text(text)
        .map_err(|e| Error::new(ErrorCode::Internal, "The text could not be copied to the clipboard.").caused_by(e))
}

/// The user picked `path` in the system's save dialog, which also confirms overwriting.
#[tauri::command]
pub async fn save_received_text(app: State<'_, App>, id: u32, path: PathBuf) -> Result<()> {
    let source = app.with_session(async |s| s.text_path(id)).await?;
    blocking(move || {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        std::fs::copy(source, &path).map(drop).map_err(|e| Error::file(&name, e))
    })
    .await
}

/// Opens the folder of the finished transfer in the file manager, never a received file.
#[tauri::command]
pub async fn open_received_folder(handle: AppHandle, app: State<'_, App>) -> Result<()> {
    let folder = app
        .session()
        .await
        .and_then(|s| s.result)
        .and_then(|r| r.destination)
        .filter(|d| d.is_dir())
        .ok_or_else(|| Error::new(ErrorCode::NotFound, "The folder no longer exists."))?;
    handle
        .opener()
        .open_path(folder.to_string_lossy(), None::<&str>)
        .map_err(|e| Error::new(ErrorCode::Internal, "The folder could not be opened.").caused_by(e))
}

#[tauri::command]
pub async fn list_history(app: State<'_, App>) -> Result<Vec<HistoryEntry>> {
    app.database().history()
}

#[tauri::command]
pub async fn clear_history(app: State<'_, App>) -> Result<()> {
    app.database().clear_history()
}

#[tauri::command]
pub async fn get_settings(app: State<'_, App>) -> Result<Settings> {
    app.settings()
}

#[tauri::command]
pub async fn update_settings(app: State<'_, App>, settings: Settings) -> Result<Settings> {
    app.update_settings(settings)
}
