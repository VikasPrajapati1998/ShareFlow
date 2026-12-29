//! The application behind the interface: one session at a time, settings and history.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Mutex, MutexGuard};
use tokio::task::JoinHandle;

use crate::database::{Database, Direction, HistoryEntry, HistoryStatus, Settings};
use crate::error::{Error, ErrorCode, Result};
use crate::filesystem::selection::{collect, Source};
use crate::filesystem::staging::{remove_leftovers, StagingFolder};
use crate::model::{EntryKind, Phase, Role, Session, TransportStatus, MB};
use crate::networking::manager::TransportManager;
use crate::networking::wifi::parse_address;
use crate::security::code::PairingCode;
use crate::transfer::receiver::ReceiveJob;
use crate::transfer::sender::SendJob;
use crate::transfer::session::{blocking, SessionHandle};

const CHUNK_SIZE: usize = 256 * 1024;
const TEXT_NAME: &str = "Text.txt";

/// Where session changes and notifications go.
pub trait Observer: Send + Sync + 'static {
    /// The session changed, or ended with `None`.
    fn session_changed(&self, session: Option<&Session>);
    /// Something happened that deserves a system notification.
    fn notify(&self, title: &str, body: &str);
}

struct Active {
    handle: Arc<SessionHandle>,
    forwarder: JoinHandle<()>,
}

impl Drop for Active {
    fn drop(&mut self) {
        self.forwarder.abort();
    }
}

/// The application state.
pub struct App {
    database: Arc<Database>,
    default_download_dir: PathBuf,
    scratch: PathBuf,
    networks: TransportManager,
    observer: Arc<dyn Observer>,
    active: Mutex<Option<Active>>,
    /// Held while this copy of the program may have temporary data.
    _scratch_lock: Option<File>,
}

impl App {
    /// Opens the data folder. Blocking.
    pub fn open(data_dir: &Path, default_download_dir: PathBuf, observer: Arc<dyn Observer>) -> Result<Self> {
        let scratch = data_dir.join("incoming");
        std::fs::create_dir_all(&scratch).map_err(|e| Error::file(&data_dir.display().to_string(), e))?;
        let scratch_lock = lock_scratch(&scratch).unwrap_or_else(|error| {
            tracing::warn!(%error, "temporary data cannot be protected");
            None
        });
        Ok(Self {
            database: Arc::new(Database::open(&data_dir.join("shareflow.db"))?),
            default_download_dir,
            scratch,
            networks: TransportManager::default(),
            observer,
            active: Mutex::new(None),
            _scratch_lock: scratch_lock,
        })
    }

    /// The current settings.
    pub fn settings(&self) -> Result<Settings> {
        self.database.settings(Settings::defaults(self.default_download_dir.clone()))
    }

    /// Validates and stores settings.
    pub fn update_settings(&self, settings: Settings) -> Result<Settings> {
        let settings = settings.validated()?;
        self.database.save_settings(&settings)?;
        Ok(settings)
    }

    /// The transfer history and its management.
    pub fn database(&self) -> &Database {
        &self.database
    }

    /// Which connection methods work right now.
    pub async fn transports(&self) -> Vec<TransportStatus> {
        self.networks.statuses().await
    }

    /// Starts a send session with files, folders and texts.
    pub async fn start_send(&self, paths: Vec<PathBuf>, texts: Vec<String>) -> Result<Session> {
        let settings = self.settings()?;
        drop(self.vacant().await?);
        let scratch = self.scratch.clone();
        let max_bytes = settings.max_transfer_mb * MB;
        let (selection, text_folder) = blocking(move || {
            let mut selection = collect(&paths)?;
            let folder = if texts.is_empty() { None } else { Some(StagingFolder::create(&scratch, &scratch)?) };
            for (id, text) in (0u32..).zip(&texts) {
                let Some(folder) = &folder else { break };
                let path = folder.file(id);
                let write = std::fs::write(&path, text).and_then(|()| std::fs::metadata(&path));
                let metadata = write.map_err(|e| Error::file("Text", e))?;
                selection.sources.push(Source {
                    path,
                    relative_path: TEXT_NAME.to_owned(),
                    size: metadata.len(),
                    modified: metadata.modified().ok(),
                    kind: EntryKind::Text,
                });
            }
            selection.check_size(max_bytes)?;
            Ok((selection, folder))
        })
        .await?;
        let label = label(selection.folders.iter().chain(selection.sources.iter().map(|s| &s.relative_path)).map(String::as_str));
        // Taken only now, because reading large folders must not block other commands.
        let mut active = self.vacant().await?;
        let handle = SessionHandle::send(SendJob {
            selection,
            text_folder,
            code_lifetime: Duration::from_secs(settings.code_expiry_seconds),
            device_name: settings.device_name.clone(),
            discoverable: settings.auto_discovery,
            preference: settings.preferred_transport,
            networks: self.networks.clone(),
            chunk_size: CHUNK_SIZE,
        });
        Ok(self.activate(&mut active, handle, Some(label), &settings))
    }

    /// Starts a receive session with the code the user entered.
    pub async fn start_receive(&self, code: &str, address: Option<&str>) -> Result<Session> {
        let settings = self.settings()?;
        let code = PairingCode::parse(code)?;
        let manual = address.map(str::trim).filter(|a| !a.is_empty()).map(parse_address).transpose()?;
        if manual.is_none() && !settings.auto_discovery {
            return Err(Error::new(ErrorCode::InvalidInput, "Automatic discovery is off, so enter the sender's address."));
        }
        let mut active = self.vacant().await?;
        let handle = SessionHandle::receive(ReceiveJob {
            code,
            manual,
            max_bytes: settings.max_transfer_mb * MB,
            device_name: settings.device_name.clone(),
            preference: settings.preferred_transport,
            networks: self.networks.clone(),
            scratch: self.scratch.clone(),
        });
        Ok(self.activate(&mut active, handle, None, &settings))
    }

    /// The state of the running or finished session.
    pub async fn session(&self) -> Option<Session> {
        self.active.lock().await.as_ref().map(|a| a.handle.view().snapshot())
    }

    /// Runs `work` with the current session.
    pub async fn with_session<T>(&self, work: impl AsyncFnOnce(&SessionHandle) -> Result<T>) -> Result<T> {
        // The lock is not held during the work, so that cancelling is always possible.
        let handle = self.active.lock().await.as_ref().map(|a| Arc::clone(&a.handle));
        let handle = handle.ok_or_else(|| Error::new(ErrorCode::InvalidInput, "There is no active transfer."))?;
        work(&handle).await
    }

    /// Dismisses a finished session and deletes its temporary data.
    pub async fn end_session(&self) -> Result<()> {
        let mut active = self.active.lock().await;
        if active.as_ref().is_some_and(|a| !a.handle.view().snapshot().phase.is_final()) {
            return Err(Error::new(ErrorCode::Busy, "The transfer is still running. Cancel it first."));
        }
        *active = None;
        self.observer.session_changed(None);
        Ok(())
    }

    /// Cancels a running session and removes temporary data before the program ends.
    pub async fn shut_down(&self) {
        let Some(active) = self.active.lock().await.take() else { return };
        let mut states = active.handle.view().subscribe();
        active.handle.cancel();
        // Ends early when the session is over; the limit keeps closing the window quick.
        let _ = tokio::time::timeout(Duration::from_secs(5), states.wait_for(|s| s.phase.is_final())).await;
        drop(active);
        // Lets the peer be told and the files be deleted.
        tokio::time::sleep(Duration::from_millis(300)).await;
    }

    async fn vacant(&self) -> Result<MutexGuard<'_, Option<Active>>> {
        let mut active = self.active.lock().await;
        if active.as_ref().is_some_and(|a| !a.handle.view().snapshot().phase.is_final()) {
            return Err(Error::new(ErrorCode::Busy, "Another transfer is already running."));
        }
        *active = None;
        Ok(active)
    }

    fn activate(&self, active: &mut Option<Active>, handle: SessionHandle, label: Option<String>, settings: &Settings) -> Session {
        let session = handle.view().snapshot();
        let forwarder = tokio::spawn(forward(
            handle.view().subscribe(),
            Arc::clone(&self.observer),
            settings.save_history.then(|| Arc::clone(&self.database)),
            settings.notifications,
            label,
        ));
        *active = Some(Active { handle: Arc::new(handle), forwarder });
        session
    }
}

/// Passes every change on and records the end of the session.
async fn forward(
    mut states: tokio::sync::watch::Receiver<Session>,
    observer: Arc<dyn Observer>,
    history: Option<Arc<Database>>,
    notifications: bool,
    label: Option<String>,
) {
    let mut last_phase = None;
    let mut label = label;
    states.mark_changed();
    while states.changed().await.is_ok() {
        let session = states.borrow_and_update().clone();
        // The offer is only part of the state while it is being reviewed.
        if let (None, Some(offer)) = (&label, &session.offer) {
            label = Some(self::label(offer.entries.iter().map(|e| e.path.as_str())));
        }
        observer.session_changed(Some(&session));
        if last_phase.replace(session.phase) != Some(session.phase) && notifications {
            if let Some((title, body)) = notification(&session) {
                observer.notify(title, &body);
            }
        }
        if session.phase.is_final() {
            if let (Some(database), Some(entry)) = (history, history_entry(&session, label.as_deref())) {
                if let Err(error) = database.add_history(&entry) {
                    tracing::warn!(?error, "the transfer could not be added to the history");
                }
            }
            return;
        }
    }
}

fn notification(session: &Session) -> Option<(&'static str, String)> {
    let peer = session.peer.as_ref().map(|p| p.name.as_str())?;
    let skipped = session.result.as_ref().map_or(0, |r| r.files_skipped);
    Some(match (session.phase, session.role) {
        (Phase::Completed, Role::Send) if skipped > 0 => {
            ("Transfer complete", format!("{peer} received the files it wanted and skipped {skipped}."))
        }
        (Phase::Completed, Role::Receive) if skipped > 0 => {
            ("Transfer complete", format!("The files from {peer} were verified. You skipped {skipped}."))
        }
        (Phase::Confirming, _) => ("Confirm the receiver", format!("{peer} entered your code.")),
        (Phase::Reviewing, _) => ("Incoming transfer", format!("{peer} wants to send you something.")),
        (Phase::Completed, Role::Send) => ("Transfer complete", format!("{peer} received everything.")),
        (Phase::Completed, Role::Receive) => ("Transfer complete", format!("Everything from {peer} arrived and was verified.")),
        (Phase::Failed, _) => ("Transfer failed", session.error.as_ref()?.message.clone()),
        _ => return None,
    })
}

/// Transfers that never reached another device are not history.
fn history_entry(session: &Session, label: Option<&str>) -> Option<HistoryEntry> {
    let peer = session.peer.as_ref()?;
    let name = label.filter(|name| !name.is_empty()).unwrap_or("Unknown content").to_owned();
    // What was really transferred if it was completed, otherwise what was planned.
    let (count, size) = match &session.result {
        Some(result) => (result.files_transferred + result.texts_transferred, result.bytes_transferred),
        None => (session.file_count, session.total_bytes),
    };
    Some(HistoryEntry {
        id: 0,
        name,
        file_count: count as u32,
        direction: match session.role {
            Role::Send => Direction::Sent,
            Role::Receive => Direction::Received,
        },
        size,
        device_name: peer.name.clone(),
        status: match (session.phase, session.error.as_ref().map(|e| e.code)) {
            (Phase::Completed, _) => HistoryStatus::Completed,
            (_, Some(ErrorCode::Declined)) => HistoryStatus::Declined,
            (_, Some(ErrorCode::Cancelled)) => HistoryStatus::Cancelled,
            _ => HistoryStatus::Failed,
        },
        timestamp: 0,
    })
}

/// Marks the temporary data as used by this program. If no other copy uses it, what an
/// earlier run left behind is deleted first.
fn lock_scratch(scratch: &Path) -> std::io::Result<Option<File>> {
    let file = File::options().create(true).truncate(false).write(true).open(scratch.join("lock"))?;
    match file.try_lock() {
        Ok(()) => remove_leftovers(scratch),
        Err(std::fs::TryLockError::WouldBlock) => {}
        Err(std::fs::TryLockError::Error(error)) => return Err(error),
    }
    // Shared, so that any number of copies can run while none of them cleans up. Unlocking
    // first is harmless if this copy did not get the exclusive lock.
    let _ = file.unlock();
    file.lock_shared()?;
    Ok(Some(file))
}

/// "report.pdf" or "report.pdf and 3 more"; a folder counts as one.
fn label<'a>(paths: impl Iterator<Item = &'a str>) -> String {
    let mut tops: Vec<&str> = Vec::new();
    let mut texts = 0;
    for path in paths {
        let top = path.split('/').next().unwrap_or_default();
        if top == TEXT_NAME && path == top {
            texts += 1;
        } else if tops.last() != Some(&top) && !tops.contains(&top) {
            tops.push(top);
        }
    }
    let count = tops.len() + texts;
    let first = tops.first().copied().unwrap_or(if texts > 0 { "Text" } else { "" });
    if count > 1 { format!("{first} and {} more", count - 1) } else { first.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::label;

    #[test]
    fn labels_count_top_level_items() {
        assert_eq!(label(["a.pdf"].into_iter()), "a.pdf");
        assert_eq!(label(["d", "d/x", "d/y", "a.pdf", "Text.txt"].into_iter()), "d and 2 more");
        assert_eq!(label(["Text.txt"].into_iter()), "Text");
    }
}
