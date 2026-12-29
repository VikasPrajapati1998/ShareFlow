//! The sending side of a session.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::sync::{mpsc, Semaphore};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::timeout;

use crate::error::{Error, ErrorCode, ErrorView, Result};
use crate::filesystem::selection::{Selection, Source};
use crate::filesystem::staging::StagingFolder;
use crate::model::{EntryKind, OperatingSystem, PeerInfo, Phase, TransferResult, TransportKind, TransportPreference};
use crate::networking::manager::TransportManager;
use crate::networking::transport::{Advertisement, Incoming};
use crate::power::StayAwake;
use crate::security::pairing::{Admission, Doorkeeper, ResumeTicket, SessionKeys};
use crate::security::tls::TlsIdentity;
use crate::transfer::channel::Channel;
use crate::transfer::frame::{Decision, Device, Frame};
use crate::transfer::manifest::{Manifest, ManifestEntry};
use crate::transfer::progress::Meter;
use crate::transfer::session::{lock, Action, Context, SessionView};

/// How long an interrupted transfer can be resumed.
pub const RESUME_WINDOW: Duration = Duration::from_secs(120);

const INTRODUCTION_LIMIT: Duration = Duration::from_secs(10);
const CODE_CHECK_INTERVAL: Duration = Duration::from_millis(250);
const MAX_HANDSHAKES: usize = 16;
/// One computer cannot keep the others out by opening many connections.
const MAX_HANDSHAKES_PER_PEER: usize = 3;

/// Everything needed to send.
pub struct SendJob {
    pub selection: Selection,
    /// Typed texts, stored as files while the session runs.
    pub text_folder: Option<StagingFolder>,
    pub code_lifetime: Duration,
    pub device_name: String,
    pub discoverable: bool,
    pub preference: TransportPreference,
    pub networks: TransportManager,
    pub chunk_size: usize,
}

struct Admitted {
    channel: Arc<Channel>,
    kind: TransportKind,
    admission: Admission,
}

/// Stops the task when dropped.
struct AbortOnDrop(JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Runs a send session until every file is confirmed by the receiver.
pub async fn run(job: SendJob, mut context: Context) -> Result<TransferResult> {
    let view = context.view.clone();
    let total = job.selection.total_bytes();
    let count = job.selection.sources.len();
    view.update(|s| {
        s.total_bytes = total;
        s.file_count = count;
    });
    let transfer_id = uuid::Uuid::new_v4().to_string();
    let manifest = {
        let _awake = StayAwake::new();
        let mut meter = Meter::new(view.clone(), count, total);
        Manifest::build(transfer_id.clone(), &job.selection, &mut meter).await?
    };
    view.update(|s| s.progress = None);

    let door = Doorkeeper::default();
    let (incoming, connections) = mpsc::channel(MAX_HANDSHAKES);
    let advertisement = Advertisement {
        session_id: uuid::Uuid::new_v4().simple().to_string(),
        device_name: job.device_name.clone(),
        discoverable: job.discoverable,
    };
    // The code exists before anyone can connect.
    issue_code(&door, job.code_lifetime, &view)?;
    let listening = job.networks.listen(job.preference, &advertisement, incoming, &view).await?;
    view.update(|s| {
        s.addresses = listening.addresses();
        s.transports = listening.kinds();
    });
    let (admitted_sender, mut admitted) = mpsc::channel(1);
    let _doorman = AbortOnDrop(tokio::spawn(doorman(TlsIdentity::generate()?, door.clone(), connections, admitted_sender)));

    let (mut channel, mut kind) = loop {
        let (candidate, keys) = wait_for_receiver(&job, &door, &mut admitted, &mut context).await?;
        let introduced = introduce(&candidate, keys, &job, &view).await;
        let resume_secret = match introduced {
            Ok(secret) => secret,
            Err(error) => {
                back_to_waiting(&door, &job, &view, format!("A receiver connected but left: {error}"))?;
                continue;
            }
        };
        let name = view.snapshot().peer.map(|p| p.name).unwrap_or_default();
        match wait_for_confirmation(&candidate.channel, &mut context).await {
            Ok(true) => {
                door.allow_resume(ResumeTicket { transfer_id: transfer_id.clone(), secret: resume_secret });
                break (candidate.channel, candidate.kind);
            }
            Ok(false) => {
                let refused = Arc::clone(&candidate.channel);
                tokio::spawn(async move { refused.finish(Frame::Fail(ErrorCode::Declined)).await });
                back_to_waiting(&door, &job, &view, format!("You declined {name}. A new code was created."))?;
            }
            Err(error) => back_to_waiting(&door, &job, &view, format!("{name} left: {error} A new code was created."))?,
        }
    };

    *lock(&context.peer) = Some(Arc::clone(&channel));
    view.enter(Phase::AwaitingApproval);
    channel.send(Frame::Offer(manifest.clone())).await?;
    // None while the connection is lost.
    let mut decisions = unless_interrupted(receive_decisions(&channel, &manifest).await)?;
    let _awake = StayAwake::new();
    let mut meter = None;
    let decisions = loop {
        let interrupted = match &decisions {
            None => None,
            Some(current) => {
                let meter = meter.get_or_insert_with(|| Meter::new(view.clone(), 0, 0));
                start_meter(meter, &manifest, current);
                view.enter(Phase::Transferring);
                let chunk_size = if kind == TransportKind::Bluetooth { job.chunk_size.min(32 * 1024) } else { job.chunk_size };
                tokio::select! {
                    result = transmit(&channel, &job.selection.sources, &manifest.entries, current, chunk_size, meter, &view) => {
                        if unless_interrupted(result)?.is_some() {
                            break current.clone();
                        }
                        None
                    }
                    // The receiver may notice a broken connection first and come back.
                    returned = next_resumed(&mut admitted) => Some(returned?),
                }
            }
        };
        let returned = match interrupted {
            Some(returned) => returned,
            None => {
                view.enter(Phase::Reconnecting);
                timeout(RESUME_WINDOW, next_resumed(&mut admitted)).await.map_err(|_| {
                    Error::new(
                        ErrorCode::Interrupted,
                        "The connection was lost and the receiver did not come back in time. It is not certain that everything arrived.",
                    )
                })??
            }
        };
        tracing::info!("receiver resumed the transfer");
        channel = returned.channel;
        kind = returned.kind;
        *lock(&context.peer) = Some(Arc::clone(&channel));
        decisions = unless_interrupted(receive_decisions(&channel, &manifest).await)?;
    };

    tokio::spawn(async move { channel.finish(Frame::Bye).await });
    let sent = |kind| {
        manifest.entries.iter().zip(&decisions).filter(|(e, d)| e.kind == kind && **d != Decision::Skip).count()
    };
    Ok(TransferResult {
        destination: None,
        files_transferred: sent(EntryKind::File),
        files_skipped: decisions.iter().filter(|d| **d == Decision::Skip).count(),
        texts_transferred: sent(EntryKind::Text),
        bytes_transferred: manifest
            .entries
            .iter()
            .zip(&decisions)
            .filter(|(_, d)| **d != Decision::Skip)
            .map(|(e, _)| e.size)
            .sum(),
    })
}

/// Turns a lost connection into `None`, because it can be restored; other errors remain.
fn unless_interrupted<T>(result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.is_interruption() => Ok(None),
        Err(error) => Err(error),
    }
}

/// Sets the meter to what the receiver wants and already has.
fn start_meter(meter: &mut Meter, manifest: &Manifest, decisions: &[Decision]) {
    let (mut files, mut bytes, mut files_done, mut bytes_done) = (0, 0, 0, 0);
    for (entry, decision) in manifest.entries.iter().zip(decisions) {
        let offset = match decision {
            Decision::Skip => continue,
            Decision::From(offset) => *offset,
            Decision::Done => {
                files_done += 1;
                entry.size
            }
        };
        files += 1;
        bytes += entry.size;
        bytes_done += offset;
    }
    meter.set_totals(files, bytes);
    meter.restart_at(files_done, bytes_done);
}

/// Encrypts and authenticates incoming connections, several at a time.
async fn doorman(identity: TlsIdentity, door: Doorkeeper, mut connections: mpsc::Receiver<Incoming>, admitted: mpsc::Sender<Admitted>) {
    let slots = Arc::new(Semaphore::new(MAX_HANDSHAKES));
    let mut handshakes = JoinSet::new();
    let per_peer: Arc<Mutex<HashMap<String, usize>>> = Arc::default();
    while let Some(connection) = connections.recv().await {
        while handshakes.try_join_next().is_some() {}
        let Some(place) = PeerPlace::take(&per_peer, connection.peer) else {
            tracing::info!("refused a connection, because the same computer has several open");
            continue;
        };
        // The semaphore is never closed.
        let Ok(slot) = Arc::clone(&slots).acquire_owned().await else { return };
        let (identity, door, admitted) = (identity.clone(), door.clone(), admitted.clone());
        handshakes.spawn(async move {
            let _places = (slot, place);
            let handshake = async {
                let (mut stream, binding) = identity.accept(connection.stream).await?;
                let admission = door.admit(&mut stream, &binding).await?;
                Ok::<_, Error>((stream, admission))
            };
            match handshake.await {
                Ok((stream, admission)) => {
                    let channel = Arc::new(Channel::new(stream));
                    // Fails only when the session is over.
                    let _ = admitted.send(Admitted { channel, kind: connection.kind, admission }).await;
                }
                Err(error) => tracing::info!(code = ?error.code, "a connection was turned away"),
            }
        });
    }
}

/// Counts the unfinished handshakes of one peer until dropped.
struct PeerPlace {
    counts: Arc<Mutex<HashMap<String, usize>>>,
    peer: String,
}

impl PeerPlace {
    fn take(counts: &Arc<Mutex<HashMap<String, usize>>>, peer: String) -> Option<Self> {
        let mut map = counts.lock().unwrap_or_else(PoisonError::into_inner);
        let count = map.entry(peer.clone()).or_default();
        if *count >= MAX_HANDSHAKES_PER_PEER {
            return None;
        }
        *count += 1;
        Some(Self { counts: Arc::clone(counts), peer })
    }
}

impl Drop for PeerPlace {
    fn drop(&mut self) {
        let mut map = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = map.get_mut(&self.peer) {
            *count -= 1;
            if *count == 0 {
                map.remove(&self.peer);
            }
        }
    }
}

fn issue_code(door: &Doorkeeper, lifetime: Duration, view: &SessionView) -> Result<()> {
    let code = door.issue_code(lifetime)?;
    let expires_at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default() + lifetime;
    view.update(|s| {
        s.phase = Phase::Waiting;
        s.error = None;
        s.peer = None;
        s.code = Some(code.digits().to_owned());
        s.code_expires_at = Some(expires_at.as_millis() as u64);
    });
    Ok(())
}

fn back_to_waiting(door: &Doorkeeper, job: &SendJob, view: &SessionView, notice: String) -> Result<()> {
    view.update(|s| s.notices.clear());
    view.notice(notice);
    issue_code(door, job.code_lifetime, view)
}

/// Shows the code until a receiver proves that it knows it.
async fn wait_for_receiver(job: &SendJob, door: &Doorkeeper, admitted: &mut mpsc::Receiver<Admitted>, context: &mut Context) -> Result<(Admitted, SessionKeys)> {
    let mut check = tokio::time::interval(CODE_CHECK_INTERVAL);
    let mut usable = true;
    loop {
        tokio::select! {
            arrival = admitted.recv() => {
                let arrival = arrival.ok_or(ErrorCode::Internal)?;
                if let Admission::Paired(keys) = arrival.admission {
                    let admitted = Admitted { admission: Admission::Resumed, ..arrival };
                    return Ok((admitted, keys));
                }
            }
            _ = check.tick(), if usable => {
                if let Err(error) = door.check_code() {
                    usable = false;
                    let message = match error.code {
                        ErrorCode::TooManyAttempts => "Someone entered a wrong code too many times, so this code was blocked.",
                        _ => "The code has expired.",
                    };
                    context.view.update(|s| {
                        s.phase = Phase::CodeExpired;
                        s.code = None;
                        s.code_expires_at = None;
                        s.error = Some(ErrorView { code: error.code, message: message.into() });
                    });
                }
            }
            action = context.actions.recv() => {
                if matches!(action.ok_or(ErrorCode::Cancelled)?, Action::RegenerateCode) {
                    issue_code(door, job.code_lifetime, &context.view)?;
                    usable = true;
                }
            }
        }
    }
}

/// Exchanges device names and shows the receiver to the user.
async fn introduce(admitted: &Admitted, keys: SessionKeys, job: &SendJob, view: &SessionView) -> Result<zeroize::Zeroizing<[u8; 32]>> {
    let peer = exchange_devices(&admitted.channel, &job.device_name).await?;
    view.update(|s| {
        s.phase = Phase::Confirming;
        s.code = None;
        s.code_expires_at = None;
        s.notices.clear();
        s.peer = Some(PeerInfo { name: peer.name, os: peer.os, transport: admitted.kind, verification: keys.verification });
    });
    Ok(keys.resume_secret)
}

/// Sends this device's name and returns the peer's, cleaned for display.
pub async fn exchange_devices(channel: &Channel, own_name: &str) -> Result<Device> {
    channel.send(Frame::Device(Device { name: own_name.to_owned(), os: OperatingSystem::current() })).await?;
    match timeout(INTRODUCTION_LIMIT, channel.receive()).await {
        Ok(Ok(Frame::Device(device))) => Ok(Device { name: display_name(&device.name), os: device.os }),
        Ok(Ok(_)) => Err(Error::protocol("expected device")),
        Ok(Err(error)) => Err(error),
        Err(_) => Err(ErrorCode::Interrupted.into()),
    }
}

/// Shortens a name from another device and removes characters that could disguise it.
pub fn display_name(raw: &str) -> String {
    let name: String = crate::filesystem::safe_path::safe_name(raw).chars().take(60).collect();
    if name == "_" { "Unknown device".to_owned() } else { name }
}

async fn wait_for_confirmation(channel: &Channel, context: &mut Context) -> Result<bool> {
    loop {
        tokio::select! {
            action = context.actions.recv() => {
                if let Action::ConfirmSend(accepted) = action.ok_or(ErrorCode::Cancelled)? {
                    return Ok(accepted);
                }
            }
            frame = channel.receive() => {
                frame?;
                return Err(Error::protocol("frame before the offer"));
            }
        }
    }
}

async fn next_resumed(admitted: &mut mpsc::Receiver<Admitted>) -> Result<Admitted> {
    loop {
        let arrival = admitted.recv().await.ok_or(ErrorCode::Internal)?;
        if matches!(arrival.admission, Admission::Resumed) {
            return Ok(arrival);
        }
    }
}

async fn receive_decisions(channel: &Channel, manifest: &Manifest) -> Result<Vec<Decision>> {
    let Frame::Accept(decisions) = channel.receive().await? else {
        return Err(Error::protocol("expected acceptance"));
    };
    let valid = decisions.len() == manifest.entries.len()
        && manifest.entries.iter().zip(&decisions).all(|(e, d)| !matches!(d, Decision::From(offset) if *offset > e.size));
    if valid {
        Ok(decisions)
    } else {
        Err(Error::protocol("decisions do not match the manifest"))
    }
}

/// Sends all wanted content and waits for the receiver to confirm that it is verified.
async fn transmit(
    channel: &Channel,
    sources: &[Source],
    entries: &[ManifestEntry],
    decisions: &[Decision],
    chunk_size: usize,
    meter: &mut Meter,
    view: &SessionView,
) -> Result<()> {
    let all_sent = std::sync::atomic::AtomicBool::new(false);
    let sending = async {
        for ((source, entry), decision) in sources.iter().zip(entries).zip(decisions) {
            if let Decision::From(offset) = decision {
                send_file(channel, source, entry, *offset, chunk_size, meter).await?;
            }
        }
        all_sent.store(true, std::sync::atomic::Ordering::Release);
        channel.send(Frame::AllSent).await?;
        view.enter(Phase::Verifying);
        std::future::pending::<Result<()>>().await
    };
    let confirmation = async {
        match channel.receive().await? {
            Frame::Complete if all_sent.load(std::sync::atomic::Ordering::Acquire) => Ok(()),
            _ => Err(Error::protocol("unexpected frame during the transfer")),
        }
    };
    let result = tokio::select! {
        result = sending => result,
        result = confirmation => return result,
    };
    match result {
        // The peer may have said why it left just before the connection closed.
        Err(error) if error.is_interruption() => match timeout(Duration::from_secs(1), channel.receive()).await {
            Ok(Err(reason)) => Err(reason),
            _ => Err(error),
        },
        other => other,
    }
}

async fn send_file(channel: &Channel, source: &Source, entry: &ManifestEntry, offset: u64, chunk_size: usize, meter: &mut Meter) -> Result<()> {
    let failed = |e| Error::file(&entry.name, e);
    let mut file = tokio::fs::File::open(&source.path).await.map_err(failed)?;
    let metadata = file.metadata().await.map_err(failed)?;
    if metadata.len() != entry.size || metadata.modified().ok() != source.modified {
        return Err(ErrorCode::FileChanged.into());
    }
    file.seek(std::io::SeekFrom::Start(offset)).await.map_err(failed)?;
    meter.start_file(&entry.name);
    channel.send(Frame::FileStart { id: entry.id, offset }).await?;
    let mut position = offset;
    while position < entry.size {
        let length = (entry.size - position).min(chunk_size as u64);
        let mut bytes = vec![0; length as usize];
        file.read_exact(&mut bytes).await.map_err(|e| match e.kind() {
            std::io::ErrorKind::UnexpectedEof => ErrorCode::FileChanged.into(),
            _ => failed(e),
        })?;
        channel.send(Frame::Data { id: entry.id, offset: position, bytes }).await?;
        position += length;
        meter.add(length);
    }
    channel.send(Frame::FileEnd { id: entry.id }).await?;
    meter.finish_file();
    Ok(())
}
