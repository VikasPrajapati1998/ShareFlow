//! The receiving side of a session.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tokio::fs::File;
use tokio::io::AsyncWriteExt;

use crate::error::{Error, ErrorCode, Result};
use crate::filesystem::safe_path::display_path;
use crate::filesystem::selection::size_text;
use crate::filesystem::staging::{check_file_size, check_folder, Placement, StagingFolder};
use crate::model::{
    AcceptRequest, CandidateView, Conflict, ConflictAction, DestinationCheck, EntryKind, PeerInfo, Phase, TransferResult, MB,
    TransportPreference,
};
use crate::networking::manager::TransportManager;
use crate::networking::transport::{BoxedStream, Candidate};
use crate::power::StayAwake;
use crate::security::code::PairingCode;
use crate::security::pairing::{pair_with_sender, resume_with_sender, SessionKeys};
use crate::security::tls;
use crate::transfer::channel::Channel;
use crate::transfer::checksum::hex;
use crate::transfer::frame::{Decision, Frame};
use crate::transfer::manifest::{SafeEntry, SafeManifest};
use crate::transfer::progress::Meter;
use crate::transfer::sender::{exchange_devices, RESUME_WINDOW};
use crate::transfer::session::{blocking, lock, Action, Context, SessionView, TextStore};

const RETRY_PAUSE: Duration = Duration::from_secs(1);
/// Space left free beyond the transfer itself.
const SPACE_MARGIN: u64 = 10 * MB;

/// Everything needed to receive.
pub struct ReceiveJob {
    pub code: PairingCode,
    /// Set when the user typed the sender's address.
    pub manual: Option<Candidate>,
    pub max_bytes: u64,
    pub device_name: String,
    pub preference: TransportPreference,
    pub networks: TransportManager,
    /// Where received texts are kept until the session is dismissed, and where temporary
    /// folders are recorded.
    pub scratch: PathBuf,
}

/// What happens with one entry.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Skip,
    Save { target: PathBuf, replace: bool },
    KeepText,
}

/// The approved offer: where everything goes.
#[derive(Clone, Debug)]
pub struct Plan {
    destination: PathBuf,
    steps: Vec<Step>,
}

/// Finds conflicts with existing files and compares the size with the free space. Blocking.
pub fn check_destination(manifest: &SafeManifest, destination: &Path) -> Result<DestinationCheck> {
    let shown = destination.display().to_string();
    let metadata = std::fs::metadata(destination).map_err(|e| Error::file(&shown, e))?;
    if !destination.is_absolute() || !metadata.is_dir() {
        return Err(Error::new(ErrorCode::InvalidInput, format!("\"{shown}\" is not a folder.")));
    }
    let free_bytes = fs4::available_space(destination).map_err(|e| Error::file(&shown, e))?;
    let required_bytes = manifest.total_bytes;
    Ok(DestinationCheck {
        conflicts: manifest
            .entries
            .iter()
            .filter(|e| e.kind == EntryKind::File && std::fs::symlink_metadata(destination.join(&e.path)).is_ok())
            .map(|e| Conflict { id: e.id, path: display_path(&e.path) })
            .collect(),
        required_bytes,
        free_bytes,
        enough_space: free_bytes >= required_bytes.saturating_add(SPACE_MARGIN),
    })
}

/// Turns the user's approval into a plan. Blocking.
pub fn plan(manifest: &SafeManifest, request: &AcceptRequest) -> Result<Plan> {
    if manifest.folders.is_empty() && manifest.entries.iter().all(|e| e.kind == EntryKind::Text) {
        // Nothing will be written to the destination, so it does not matter.
        let steps = vec![Step::KeepText; manifest.entries.len()];
        return Ok(Plan { destination: request.destination.clone(), steps });
    }
    let check = check_destination(manifest, &request.destination)?;
    if !check.enough_space {
        return Err(Error::new(
            ErrorCode::InsufficientDiskSpace,
            format!(
                "There is not enough free space in this folder: {} needed, {} free.",
                size_text(check.required_bytes + SPACE_MARGIN, true),
                size_text(check.free_bytes, false)
            ),
        ));
    }
    let steps = manifest
        .entries
        .iter()
        .map(|entry| {
            if entry.kind == EntryKind::Text {
                return Step::KeepText;
            }
            let conflict = check.conflicts.iter().any(|c| c.id == entry.id);
            let action = request.overrides.get(&entry.id).copied().unwrap_or(request.default_action);
            match (conflict, action) {
                (true, ConflictAction::Skip) => Step::Skip,
                (true, ConflictAction::Replace) => Step::Save { target: entry.path.clone(), replace: true },
                // Without a known conflict nothing may be replaced, even if a file appears later.
                _ => Step::Save { target: entry.path.clone(), replace: false },
            }
        })
        .collect::<Vec<_>>();
    // Found now rather than after everything has been transferred.
    for folder in &manifest.folders {
        check_folder(&request.destination, folder)?;
    }
    for (entry, step) in manifest.entries.iter().zip(&steps) {
        if let Step::Save { target, .. } = step {
            check_file_size(&request.destination, &entry.name(), entry.size)?;
            check_folder(&request.destination, target.parent().unwrap_or(Path::new("")))?;
        }
    }
    Ok(Plan { destination: request.destination.clone(), steps })
}

/// Runs a receive session until every accepted file is verified and in place.
pub async fn run(job: ReceiveJob, mut context: Context) -> Result<TransferResult> {
    let view = context.view.clone();
    let mut candidate = find_sender(&job, &mut context).await?;
    view.enter(Phase::Connecting);
    let (channel, keys) = pair(&job, &mut candidate, &view).await?;
    let mut channel = Arc::new(channel);
    *lock(&context.peer) = Some(Arc::clone(&channel));
    let device = exchange_devices(&channel, &job.device_name).await?;
    view.update(|s| {
        s.phase = Phase::AwaitingSender;
        s.peer = Some(PeerInfo {
            name: device.name,
            os: device.os,
            transport: candidate.kind,
            verification: keys.verification.clone(),
        });
    });

    let Frame::Offer(manifest) = channel.receive().await? else {
        return Err(Error::protocol("expected an offer"));
    };
    let manifest = manifest.validate(job.max_bytes)?;
    *lock(&context.manifest) = Some(manifest.clone());
    view.update(|s| {
        s.phase = Phase::Reviewing;
        s.offer = Some(manifest.offer());
        s.total_bytes = manifest.total_bytes;
        s.file_count = manifest.entries.len();
    });
    let plan = wait_for_approval(&channel, &mut context).await?;
    let _awake = StayAwake::new();

    // Large offers would otherwise travel to the interface with every progress update.
    view.update(|s| s.offer = None);

    let mut inbox = Inbox::new(&manifest, &plan, &job.scratch)?;
    let mut meter = Meter::new(view.clone(), inbox.files_wanted(), inbox.bytes_wanted());
    loop {
        meter.restart_at(inbox.files_done(), inbox.bytes_done());
        view.enter(Phase::Transferring);
        let outcome = async {
            channel.send(Frame::Accept(inbox.decisions())).await?;
            inbox.receive_all(&channel, &mut meter).await
        };
        match outcome.await {
            Ok(()) => break,
            Err(error) if error.is_interruption() => {
                tracing::info!("connection lost, trying to resume");
                view.enter(Phase::Reconnecting);
                channel = Arc::new(reconnect(&job, &mut candidate, &manifest.transfer_id, &keys).await?);
                *lock(&context.peer) = Some(Arc::clone(&channel));
            }
            Err(error) => return Err(error),
        }
    }

    context.committing.store(true, Ordering::Release);
    view.enter(Phase::Verifying);
    let decisions = inbox.decisions();
    let transfer_id = manifest.transfer_id.clone();
    let result = inbox.finish(manifest, plan, &context).await?;
    // The files are in place, so this side is done whatever happens to the connection. The
    // sender still needs to know.
    tokio::spawn(async move { confirm(&job, candidate, channel, &transfer_id, &keys, decisions).await });
    Ok(result)
}

/// Tells the sender that everything arrived, reconnecting if the connection broke just now.
async fn confirm(
    job: &ReceiveJob,
    mut candidate: Candidate,
    mut channel: Arc<Channel>,
    transfer_id: &str,
    keys: &SessionKeys,
    decisions: Vec<Decision>,
) {
    while !channel.finish(Frame::Complete).await {
        let again = async {
            let channel = reconnect(job, &mut candidate, transfer_id, keys).await?;
            channel.send(Frame::Accept(decisions.clone())).await?;
            match channel.receive().await? {
                Frame::AllSent => Ok(channel),
                _ => Err(Error::protocol("expected the end of the transfer")),
            }
        };
        match again.await {
            Ok(restored) => channel = Arc::new(restored),
            Err(error) => {
                tracing::info!(?error, "the sender could not be told that everything arrived");
                return;
            }
        }
    }
}

async fn find_sender(job: &ReceiveJob, context: &mut Context) -> Result<Candidate> {
    if let Some(manual) = &job.manual {
        return Ok(manual.clone());
    }
    let mut found = job.networks.discover(job.preference, &context.view).await?;
    if found.len() <= 1 {
        return found.pop().ok_or_else(|| ErrorCode::SenderNotFound.into());
    }
    context.view.update(|s| {
        s.phase = Phase::Choosing;
        s.candidates = found
            .iter()
            .map(|c| CandidateView { id: c.id.clone(), name: c.name.clone(), os: c.os, transport: c.kind })
            .collect();
    });
    loop {
        if let Action::ChooseSender(id) = context.actions.recv().await.ok_or(ErrorCode::Cancelled)? {
            if let Some(index) = found.iter().position(|c| c.id == id) {
                return Ok(found.swap_remove(index));
            }
        }
    }
}

async fn open(job: &ReceiveJob, candidate: &Candidate) -> Result<(BoxedStream, tls::ChannelBinding)> {
    tls::connect(job.networks.connect(candidate).await?).await
}

async fn pair(job: &ReceiveJob, candidate: &mut Candidate, view: &SessionView) -> Result<(Channel, SessionKeys)> {
    let stream = match job.networks.connect(candidate).await {
        Ok(stream) => stream,
        Err(error) => {
            tracing::warn!(?error, kind = ?candidate.kind, "cannot connect");
            let Some(route) = job.networks.local_route(candidate).await else { return Err(error) };
            view.notice("The direct connection did not work. Using the local network instead.".to_owned());
            *candidate = route;
            job.networks.connect(candidate).await?
        }
    };
    let (mut stream, binding) = tls::connect(stream).await?;
    let keys = pair_with_sender(&mut stream, &binding, &job.code).await?;
    Ok((Channel::new(stream), keys))
}

/// Looks for the sender again until the resume window closes.
async fn reconnect(job: &ReceiveJob, candidate: &mut Candidate, transfer_id: &str, keys: &SessionKeys) -> Result<Channel> {
    let deadline = Instant::now() + RESUME_WINDOW;
    let gave_up = || Error::new(ErrorCode::Interrupted, "The connection was lost and could not be restored. Nothing was saved.");
    while Instant::now() < deadline {
        let attempt = async {
            let (mut stream, binding) = open(job, candidate).await?;
            resume_with_sender(&mut stream, &binding, transfer_id, &keys.resume_secret).await?;
            Ok::<_, Error>(Channel::new(stream))
        };
        match attempt.await {
            Ok(channel) => return Ok(channel),
            // The sender is there but no longer has this transfer.
            Err(error) if matches!(error.code, ErrorCode::ReceiverNotFound | ErrorCode::Protocol) => {
                return Err(gave_up().caused_by(error));
            }
            Err(error) => tracing::debug!(?error, "reconnect attempt failed"),
        }
        tokio::time::sleep(RETRY_PAUSE).await;
        // The sender may have a new address, for example after changing networks.
        if job.manual.is_none() {
            if let Some(found) = job.networks.find_again(candidate).await {
                *candidate = found;
            }
        }
    }
    Err(gave_up())
}

async fn wait_for_approval(channel: &Channel, context: &mut Context) -> Result<Plan> {
    loop {
        tokio::select! {
            action = context.actions.recv() => match action.ok_or(ErrorCode::Cancelled)? {
                Action::Accept(plan) => return Ok(plan),
                Action::Reject => return Err(Error::new(ErrorCode::Declined, "You declined the transfer.")),
                _ => {}
            },
            frame = channel.receive() => {
                frame?;
                return Err(Error::protocol("frame before the approval"));
            }
        }
    }
}

/// One entry on its way in. It survives a lost connection, so the transfer can continue.
struct Slot {
    entry: SafeEntry,
    wanted: bool,
    path: PathBuf,
    file: Option<File>,
    hasher: Sha256,
    written: u64,
    done: bool,
}

/// Everything received so far, in staging folders.
struct Inbox {
    slots: Vec<Slot>,
    files: Option<StagingFolder>,
    texts: Option<StagingFolder>,
}

impl Inbox {
    fn new(manifest: &SafeManifest, plan: &Plan, scratch: &Path) -> Result<Self> {
        let needs = |test: fn(&Step) -> bool| plan.steps.iter().any(test);
        let saves = needs(|s| matches!(s, Step::Save { .. })) || !manifest.folders.is_empty();
        let files = saves.then(|| StagingFolder::create(&plan.destination, scratch)).transpose()?;
        let texts = needs(|s| *s == Step::KeepText).then(|| StagingFolder::create(scratch, scratch)).transpose()?;
        let slots = manifest
            .entries
            .iter()
            .zip(&plan.steps)
            .map(|(entry, step)| {
                let folder = match step {
                    Step::Skip => None,
                    Step::Save { .. } => files.as_ref(),
                    Step::KeepText => texts.as_ref(),
                };
                Slot {
                    wanted: folder.is_some(),
                    path: folder.map(|f| f.file(entry.id)).unwrap_or_default(),
                    entry: entry.clone(),
                    file: None,
                    hasher: Sha256::new(),
                    written: 0,
                    done: false,
                }
            })
            .collect();
        Ok(Self { slots, files, texts })
    }

    fn wanted(&self) -> impl Iterator<Item = &Slot> {
        self.slots.iter().filter(|s| s.wanted)
    }

    fn files_wanted(&self) -> usize {
        self.wanted().count()
    }

    fn bytes_wanted(&self) -> u64 {
        self.wanted().map(|s| s.entry.size).sum()
    }

    fn files_done(&self) -> usize {
        self.wanted().filter(|s| s.done).count()
    }

    fn bytes_done(&self) -> u64 {
        self.wanted().map(|s| s.written).sum()
    }

    fn decisions(&self) -> Vec<Decision> {
        self.slots
            .iter()
            .map(|s| match (s.wanted, s.done) {
                (false, _) => Decision::Skip,
                (true, true) => Decision::Done,
                (true, false) => Decision::From(s.written),
            })
            .collect()
    }

    /// Receives until the sender says that everything was sent. Accepts content only in the
    /// agreed order and never more than announced.
    async fn receive_all(&mut self, channel: &Channel, meter: &mut Meter) -> Result<()> {
        let pending: Vec<usize> = (0..self.slots.len()).filter(|&i| self.slots[i].wanted && !self.slots[i].done).collect();
        for index in pending {
            let slot = &mut self.slots[index];
            let name = slot.entry.name();
            let failed = |e| Error::file(&name, e);
            match channel.receive().await? {
                Frame::FileStart { id, offset } if id == slot.entry.id && offset == slot.written => {}
                _ => return Err(Error::protocol("expected the start of the next file")),
            }
            meter.start_file(&name);
            if slot.file.is_none() {
                let file = File::options().write(true).create_new(true).open(&slot.path).await.map_err(failed)?;
                slot.file = Some(file);
            }
            let Some(file) = slot.file.as_mut() else { return Err(ErrorCode::Internal.into()) };
            loop {
                match channel.receive().await? {
                    Frame::Data { id, offset, bytes }
                        if id == slot.entry.id
                            && offset == slot.written
                            && bytes.len() as u64 <= slot.entry.size - slot.written =>
                    {
                        file.write_all(&bytes).await.map_err(failed)?;
                        slot.hasher.update(&bytes);
                        slot.written += bytes.len() as u64;
                        meter.add(bytes.len() as u64);
                    }
                    Frame::FileEnd { id } if id == slot.entry.id && slot.written == slot.entry.size => break,
                    _ => return Err(Error::protocol("unexpected frame inside a file")),
                }
            }
            file.flush().await.map_err(failed)?;
            slot.file = None;
            if hex(&std::mem::take(&mut slot.hasher).finalize()) != slot.entry.sha256 {
                return Err(ErrorCode::ChecksumMismatch.into());
            }
            slot.done = true;
            meter.finish_file();
        }
        match channel.receive().await? {
            Frame::AllSent => Ok(()),
            _ => Err(Error::protocol("expected the end of the transfer")),
        }
    }

    /// Moves verified files into place and hands the texts to the session.
    async fn finish(self, manifest: SafeManifest, plan: Plan, context: &Context) -> Result<TransferResult> {
        let texts: Vec<_> = self
            .slots
            .iter()
            .filter(|s| s.entry.kind == EntryKind::Text)
            .map(|s| (s.entry.id, s.entry.name(), s.entry.size))
            .collect();
        let count = |test: fn(&Step) -> bool| plan.steps.iter().filter(|s| test(s)).count();
        let files_transferred = count(|s| matches!(s, Step::Save { .. }));
        let saves_something = files_transferred > 0 || !manifest.folders.is_empty();
        let result = TransferResult {
            destination: saves_something.then(|| plan.destination.clone()),
            files_transferred,
            files_skipped: count(|s| *s == Step::Skip),
            texts_transferred: texts.len(),
            bytes_transferred: self.bytes_done(),
        };
        let Self { slots, files, texts: text_folder } = self;
        blocking(move || {
            let Some(staging) = files else { return Ok(()) };
            let mut placement = Placement::new(&staging, &plan.destination);
            for folder in &manifest.folders {
                placement.folder(folder)?;
            }
            for (slot, step) in slots.iter().zip(&plan.steps) {
                if let Step::Save { target, replace } = step {
                    placement.file(slot.entry.id, target, *replace)?;
                }
            }
            placement.commit();
            Ok(())
        })
        .await?;
        if let Some(folder) = text_folder {
            *lock(&context.texts) = Some(TextStore { folder, texts });
        }
        Ok(result)
    }
}
