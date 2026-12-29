//! A running transfer session: its visible state, the user's actions and its shutdown.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{mpsc, watch};

use crate::error::{Error, ErrorCode, ErrorView, Result};
use crate::filesystem::staging::StagingFolder;
use crate::model::{AcceptRequest, DestinationCheck, Phase, ReceivedText, Role, Session, TransferResult};
use crate::transfer::channel::Channel;
use crate::transfer::frame::Frame;
use crate::transfer::manifest::SafeManifest;
use crate::transfer::receiver::{self, Plan, ReceiveJob};
use crate::transfer::sender::{self, SendJob};

/// Text shown in the interface at most; copying and saving use all of it.
const TEXT_DISPLAY_BYTES: u64 = 1024 * 1024;
/// Limit for all displayed texts of a session together.
const TEXTS_DISPLAY_BYTES: u64 = 4 * 1024 * 1024;
/// Longer texts can be saved but not copied, because the clipboard needs them in memory.
const TEXT_COPY_BYTES: u64 = 64 * 1024 * 1024;

/// The session state, observed by the interface.
#[derive(Clone)]
pub struct SessionView(Arc<watch::Sender<Session>>);

impl SessionView {
    /// Wraps the initial state.
    pub fn new(session: Session) -> Self {
        Self(Arc::new(watch::Sender::new(session)))
    }

    /// Changes the state and notifies observers.
    pub fn update(&self, change: impl FnOnce(&mut Session)) {
        self.0.send_modify(change);
    }

    /// Moves to a phase and clears an earlier error.
    pub fn enter(&self, phase: Phase) {
        self.update(|s| {
            s.phase = phase;
            s.error = None;
        });
    }

    /// Adds an informational line once.
    pub fn notice(&self, text: impl Into<String>) {
        let text = text.into();
        self.update(|s| {
            if !s.notices.contains(&text) {
                s.notices.push(text);
            }
        });
    }

    /// The current state.
    pub fn snapshot(&self) -> Session {
        self.0.borrow().clone()
    }

    /// Follows changes; fast changes are merged.
    pub fn subscribe(&self) -> watch::Receiver<Session> {
        self.0.subscribe()
    }
}

/// What the user does during a session.
#[derive(Debug)]
pub enum Action {
    ConfirmSend(bool),
    RegenerateCode,
    ChooseSender(String),
    Accept(Plan),
    Reject,
}

/// A value the session task shares with commands.
pub type Shared<T> = Arc<Mutex<Option<T>>>;

/// Locks a shared value. Values are replaced as a whole, so a poisoned lock is still valid.
pub fn lock<T>(shared: &Shared<T>) -> std::sync::MutexGuard<'_, Option<T>> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Received texts, kept only until the session is dismissed.
pub struct TextStore {
    pub folder: StagingFolder,
    /// Entry ID, name and size.
    pub texts: Vec<(u32, String, u64)>,
}

/// What a session task works with.
pub struct Context {
    pub view: SessionView,
    pub actions: mpsc::Receiver<Action>,
    /// The connection to say goodbye on when the session ends early.
    pub peer: Shared<Arc<Channel>>,
    pub manifest: Shared<SafeManifest>,
    pub texts: Shared<TextStore>,
    /// Set when files start to be moved into place. From then on cancelling has no effect,
    /// so that the reported outcome is always the real one.
    pub committing: Arc<AtomicBool>,
}

/// Controls a session from outside. Dropping it aborts the session.
pub struct SessionHandle {
    view: SessionView,
    actions: mpsc::Sender<Action>,
    cancel: watch::Sender<bool>,
    manifest: Shared<SafeManifest>,
    texts: Shared<TextStore>,
    task: tokio::task::JoinHandle<()>,
}

impl SessionHandle {
    /// Starts sending. Needs a Tokio runtime.
    pub fn send(job: SendJob) -> Self {
        Self::start(Role::Send, |context| sender::run(job, context))
    }

    /// Starts receiving. Needs a Tokio runtime.
    pub fn receive(job: ReceiveJob) -> Self {
        Self::start(Role::Receive, |context| receiver::run(job, context))
    }

    fn start<F>(role: Role, work: impl FnOnce(Context) -> F) -> Self
    where
        F: Future<Output = Result<TransferResult>> + Send + 'static,
    {
        let view = SessionView::new(Session::new(uuid::Uuid::new_v4().to_string(), role));
        let (actions, action_receiver) = mpsc::channel(4);
        let (cancel, cancelled) = watch::channel(false);
        let (peer, manifest, texts) = (Shared::default(), Shared::default(), Shared::default());
        let committing = Arc::new(AtomicBool::new(false));
        let work = work(Context {
            view: view.clone(),
            actions: action_receiver,
            peer: Arc::clone(&peer),
            manifest: Arc::clone(&manifest),
            texts: Arc::clone(&texts),
            committing: Arc::clone(&committing),
        });
        let task = tokio::spawn(supervise(view.clone(), peer, cancelled, committing, work));
        Self { view, actions, cancel, manifest, texts, task }
    }

    /// The observable state.
    pub fn view(&self) -> &SessionView {
        &self.view
    }

    /// Passes an action on if the session is in one of the phases where it makes sense.
    pub async fn act(&self, action: Action, phases: &[Phase]) -> Result<()> {
        if !phases.contains(&self.view.snapshot().phase) {
            return Err(Error::new(ErrorCode::InvalidInput, "This is no longer possible, because the transfer has moved on."));
        }
        self.actions.send(action).await.map_err(|_| ErrorCode::Internal.into())
    }

    /// Checks a destination for conflicts and free space.
    pub async fn check_destination(&self, destination: PathBuf) -> Result<DestinationCheck> {
        let manifest = self.offered()?;
        blocking(move || receiver::check_destination(&manifest, &destination)).await
    }

    /// Accepts the offer. Problems with the destination are returned and leave the offer open.
    pub async fn accept(&self, request: AcceptRequest) -> Result<()> {
        let manifest = self.offered()?;
        let plan = blocking(move || receiver::plan(&manifest, &request)).await?;
        self.act(Action::Accept(plan), &[Phase::Reviewing]).await
    }

    /// Asks the session to end. The peer is informed.
    pub fn cancel(&self) {
        // Fails only if the session has already ended.
        let _ = self.cancel.send(true);
    }

    /// The received texts, shortened for display if very long.
    pub async fn texts(&self) -> Result<Vec<ReceivedText>> {
        let texts = lock(&self.texts).as_ref().map(|t| t.texts.clone()).unwrap_or_default();
        let mut result = Vec::with_capacity(texts.len());
        let mut remaining = TEXTS_DISPLAY_BYTES;
        for (id, name, size) in texts {
            let path = self.text_path(id)?;
            let limit = remaining.min(TEXT_DISPLAY_BYTES);
            let text = blocking(move || read_text(&path, limit)).await?;
            remaining -= size.min(limit);
            result.push(ReceivedText { id, name, text, truncated: size > limit, size });
        }
        Ok(result)
    }

    /// The complete content of one received text.
    pub async fn full_text(&self, id: u32) -> Result<String> {
        let path = self.text_path(id)?;
        let size = lock(&self.texts).as_ref().and_then(|t| t.texts.iter().find(|(known, ..)| *known == id).map(|t| t.2));
        if size.is_some_and(|size| size > TEXT_COPY_BYTES) {
            return Err(Error::new(ErrorCode::InvalidInput, "This text is too long for the clipboard. Save it as a file instead."));
        }
        blocking(move || read_text(&path, TEXT_COPY_BYTES)).await
    }

    /// Where a received text is stored temporarily.
    pub fn text_path(&self, id: u32) -> Result<PathBuf> {
        lock(&self.texts)
            .as_ref()
            .filter(|store| store.texts.iter().any(|(known, ..)| *known == id))
            .map(|store| store.folder.file(id))
            .ok_or_else(|| ErrorCode::NotFound.into())
    }

    fn offered(&self) -> Result<SafeManifest> {
        lock(&self.manifest).clone().ok_or_else(|| ErrorCode::InvalidInput.into())
    }
}

impl Drop for SessionHandle {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Runs blocking work outside the asynchronous threads.
pub async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| Error::from(ErrorCode::Internal).caused_by(e))?
}

async fn supervise(
    view: SessionView,
    peer: Shared<Arc<Channel>>,
    mut cancelled: watch::Receiver<bool>,
    committing: Arc<AtomicBool>,
    work: impl Future<Output = Result<TransferResult>>,
) {
    let mut work = Box::pin(work);
    let finished = tokio::select! {
        result = &mut work => Some(result),
        // Also ends the session if the handle, and with it the cancel sender, is gone.
        _ = cancelled.wait_for(|cancel| *cancel) => None,
    };
    let outcome = match finished {
        Some(result) => result,
        None if committing.load(Ordering::Acquire) => work.await,
        None => Err(Error::new(ErrorCode::Cancelled, "You cancelled the transfer.")),
    };
    let peer = lock(&peer).take();
    match outcome {
        Ok(result) => view.update(|s| {
            s.phase = Phase::Completed;
            s.error = None;
            s.result = Some(result);
        }),
        Err(error) => {
            tracing::info!(code = ?error.code, ?error, "session ended early");
            view.update(|s| {
                s.phase = match error.code {
                    ErrorCode::Cancelled | ErrorCode::Declined => Phase::Cancelled,
                    _ => Phase::Failed,
                };
                s.code = None;
                s.code_expires_at = None;
                s.error = Some(ErrorView::from(&error));
            });
            if let Some(peer) = peer {
                // Separate, so that dismissing the session does not cut the goodbye short.
                tokio::spawn(async move { peer.finish(Frame::Fail(error.code)).await });
            }
        }
    }
}

fn read_text(path: &Path, limit: u64) -> Result<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(limit).read_to_end(&mut bytes))
        .map_err(|e| Error::file("Text", e))?;
    // The text was hashed and verified; the limit may cut a character, which this repairs.
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
