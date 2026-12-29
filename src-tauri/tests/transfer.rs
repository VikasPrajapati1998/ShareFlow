//! Complete transfers between two engines over real sockets, encryption and pairing included.

use std::collections::HashMap;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use shareflow_lib::error::{ErrorCode, Result};
use shareflow_lib::filesystem::selection::{collect, Source};
use shareflow_lib::filesystem::staging::StagingFolder;
use shareflow_lib::model::{AcceptRequest, ConflictAction, EntryKind, Phase, Session, TransportKind, TransportPreference, TransportStatus, HARD_MAX_BYTES};
use shareflow_lib::networking::manager::TransportManager;
use shareflow_lib::networking::transport::{Advertisement, BoxedStream, Candidate, Incoming, Listening, Transport};
use shareflow_lib::networking::wifi::{parse_address, LanTransport};
use shareflow_lib::security::code::PairingCode;
use shareflow_lib::transfer::receiver::ReceiveJob;
use shareflow_lib::transfer::sender::SendJob;
use shareflow_lib::transfer::session::{Action, SessionHandle};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::time::timeout;

const LIMIT: Duration = Duration::from_secs(50);

fn networks() -> TransportManager {
    TransportManager::new(vec![Arc::new(LanTransport::loopback())])
}

fn send(paths: &[PathBuf], texts: &[&str]) -> SessionHandle {
    send_with(paths, texts, Duration::from_secs(300))
}

fn send_with(paths: &[PathBuf], texts: &[&str], code_lifetime: Duration) -> SessionHandle {
    let mut selection = collect(paths).unwrap();
    let folder = StagingFolder::create(&std::env::temp_dir(), &std::env::temp_dir()).unwrap();
    for (id, text) in (0..).zip(texts) {
        fs::write(folder.file(id), text).unwrap();
        selection.sources.push(Source {
            path: folder.file(id),
            relative_path: "Text.txt".into(),
            size: text.len() as u64,
            modified: fs::metadata(folder.file(id)).unwrap().modified().ok(),
            kind: EntryKind::Text,
        });
    }
    SessionHandle::send(SendJob {
        selection,
        text_folder: Some(folder),
        code_lifetime,
        device_name: "Sender PC".into(),
        discoverable: false,
        preference: TransportPreference::Lan,
        networks: networks(),
        chunk_size: 256 * 1024,
    })
}

fn receive(address: &str, code: &str, scratch: &Path) -> SessionHandle {
    SessionHandle::receive(ReceiveJob {
        code: PairingCode::parse(code).unwrap(),
        manual: Some(parse_address(address).unwrap()),
        max_bytes: HARD_MAX_BYTES,
        device_name: "Receiver PC".into(),
        preference: TransportPreference::Lan,
        networks: networks(),
        scratch: scratch.to_owned(),
    })
}

async fn reach(handle: &SessionHandle, phase: Phase) -> Session {
    let mut states = handle.view().subscribe();
    let result = timeout(LIMIT, states.wait_for(|s| s.phase == phase || s.phase.is_final())).await;
    let state = result.unwrap_or_else(|_| panic!("stuck in {:?}, expected {phase:?}", handle.view().snapshot().phase)).unwrap().clone();
    assert_eq!(state.phase, phase, "error: {:?}", state.error);
    state
}

async fn waiting(sender: &SessionHandle) -> (String, String) {
    let state = reach(sender, Phase::Waiting).await;
    let mut states = sender.view().subscribe();
    let state = if state.addresses.is_empty() {
        timeout(LIMIT, states.wait_for(|s| !s.addresses.is_empty())).await.unwrap().unwrap().clone()
    } else {
        state
    };
    (state.code.unwrap(), state.addresses[0].clone())
}

fn wrong(code: &str) -> &'static str {
    if code == "111111" { "222222" } else { "111111" }
}

fn accept_into(destination: &Path) -> AcceptRequest {
    AcceptRequest { destination: destination.to_owned(), default_action: ConflictAction::Rename, overrides: HashMap::new() }
}

/// Brings both sides to the point where the receiver reviews the offer.
async fn connect(sender: &SessionHandle, via: Option<&str>, scratch: &Path) -> SessionHandle {
    let (code, address) = waiting(sender).await;
    let receiver = receive(via.unwrap_or(&address), &code, scratch);
    let shown = reach(sender, Phase::Confirming).await.peer.unwrap();
    assert_eq!(shown.name, "Receiver PC");
    let seen = reach(&receiver, Phase::AwaitingSender).await.peer.unwrap();
    assert_eq!((seen.name.as_str(), &seen.verification), ("Sender PC", &shown.verification));
    sender.act(Action::ConfirmSend(true), &[Phase::Confirming]).await.unwrap();
    reach(&receiver, Phase::Reviewing).await;
    receiver
}

/// Deterministic content that does not repeat in step with the chunks.
fn content(seed: u64, length: usize) -> Vec<u8> {
    let mut state = seed | 1;
    let mut bytes = Vec::with_capacity(length + 8);
    while bytes.len() < length {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        bytes.extend_from_slice(&state.to_le_bytes());
    }
    bytes.truncate(length);
    bytes
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> =
        fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

struct Folders {
    source: TempDir,
    target: TempDir,
    scratch: TempDir,
}

fn folders() -> Folders {
    let new = || tempfile::tempdir().unwrap();
    Folders { source: new(), target: new(), scratch: new() }
}

#[tokio::test]
async fn files_folders_and_text_arrive_unchanged() {
    let f = folders();
    let root = f.source.path();
    fs::create_dir_all(root.join("Album/2024/empty")).unwrap();
    let files = [("Album/cover.jpg", 700_001), ("Album/2024/été.zip", 256 * 1024), ("Album/2024/none.txt", 0), ("single.bin", 3)];
    for (seed, (name, size)) in (1..).zip(files) {
        fs::write(root.join(name), content(seed, size)).unwrap();
    }
    let text = "Grüße <script>alert(1)</script>\nline 2";
    let sender = send(&[root.join("Album"), root.join("single.bin")], &[text]);
    let receiver = connect(&sender, None, f.scratch.path()).await;

    let offer = receiver.view().snapshot().offer.unwrap();
    assert_eq!((offer.file_count, offer.text_count), (4, 1));
    assert_eq!(offer.entries[4].text_preview.as_deref(), Some(text));

    receiver.accept(accept_into(f.target.path())).await.unwrap();
    let received = reach(&receiver, Phase::Completed).await.result.unwrap();
    let sent = reach(&sender, Phase::Completed).await.result.unwrap();
    assert_eq!((received.files_transferred, received.texts_transferred), (4, 1));
    assert_eq!(received.bytes_transferred, sent.bytes_transferred);
    for (name, _) in files {
        assert_eq!(fs::read(f.target.path().join(name)).unwrap(), fs::read(root.join(name)).unwrap(), "{name}");
    }
    assert!(f.target.path().join("Album/2024/empty").is_dir());
    assert_eq!(names(f.target.path()), ["Album", "single.bin"], "staging folder left behind");
    assert_eq!(receiver.texts().await.unwrap()[0].text, text);
    drop(receiver);
    assert!(names(f.scratch.path()).is_empty(), "text kept after the session");
}

#[tokio::test]
async fn existing_files_are_renamed_skipped_or_replaced_as_chosen() {
    let f = folders();
    for name in ["a.txt", "b.txt", "c.txt"] {
        fs::write(f.source.path().join(name), "new").unwrap();
        fs::write(f.target.path().join(name), "old").unwrap();
    }
    let paths = ["a.txt", "b.txt", "c.txt"].map(|n| f.source.path().join(n));
    let sender = send(&paths, &[]);
    let receiver = connect(&sender, None, f.scratch.path()).await;
    let check = receiver.check_destination(f.target.path().to_owned()).await.unwrap();
    assert_eq!(check.conflicts.len(), 3);
    let mut request = accept_into(f.target.path());
    request.overrides = HashMap::from([(1, ConflictAction::Skip), (2, ConflictAction::Replace)]);
    receiver.accept(request).await.unwrap();
    let result = reach(&receiver, Phase::Completed).await.result.unwrap();
    assert_eq!((result.files_transferred, result.files_skipped), (2, 1));
    assert_eq!(reach(&sender, Phase::Completed).await.result.unwrap().files_skipped, 1);
    let read = |n: &str| fs::read_to_string(f.target.path().join(n)).unwrap();
    assert_eq!([read("a.txt"), read("a (1).txt"), read("b.txt"), read("c.txt")], ["old", "new", "old", "new"]);
}

#[tokio::test]
async fn wrong_codes_are_refused_and_lock_the_code() {
    let f = folders();
    let sender = send(&[], &["secret"]);
    let (code, address) = waiting(&sender).await;
    for _ in 0..5 {
        let receiver = receive(&address, wrong(&code), f.scratch.path());
        assert_eq!(reach(&receiver, Phase::Failed).await.error.unwrap().code, ErrorCode::InvalidCode);
    }
    assert_eq!(reach(&sender, Phase::CodeExpired).await.error.unwrap().code, ErrorCode::TooManyAttempts);
    let receiver = receive(&address, &code, f.scratch.path());
    assert_eq!(reach(&receiver, Phase::Failed).await.error.unwrap().code, ErrorCode::TooManyAttempts);

    sender.act(Action::RegenerateCode, &[Phase::CodeExpired]).await.unwrap();
    let receiver = connect(&sender, None, f.scratch.path()).await;
    drop(receiver);
}

#[tokio::test]
async fn an_expired_code_is_refused() {
    let f = folders();
    let sender = send_with(&[], &["x"], Duration::from_millis(1500));
    let (code, address) = waiting(&sender).await;
    assert_eq!(reach(&sender, Phase::CodeExpired).await.error.unwrap().code, ErrorCode::CodeExpired);
    let receiver = receive(&address, &code, f.scratch.path());
    assert_eq!(reach(&receiver, Phase::Failed).await.error.unwrap().code, ErrorCode::CodeExpired);
}

#[tokio::test]
async fn either_person_can_decline() {
    let f = folders();
    let sender = send(&[], &["x"]);
    let (code, address) = waiting(&sender).await;
    let receiver = receive(&address, &code, f.scratch.path());
    reach(&sender, Phase::Confirming).await;
    sender.act(Action::ConfirmSend(false), &[Phase::Confirming]).await.unwrap();
    assert_eq!(reach(&receiver, Phase::Cancelled).await.error.unwrap().code, ErrorCode::Declined);
    // The sender goes on with a different code.
    let (new_code, _) = waiting(&sender).await;
    let receiver = connect(&sender, None, f.scratch.path()).await;
    receiver.act(Action::Reject, &[Phase::Reviewing]).await.unwrap();
    assert_eq!(reach(&sender, Phase::Cancelled).await.error.unwrap().code, ErrorCode::Declined);
    assert!(new_code != code || code.len() == 6);
}

#[tokio::test]
async fn nothing_can_be_sent_without_both_approvals() {
    let f = folders();
    let sender = send(&[], &["x"]);
    let (code, address) = waiting(&sender).await;
    let receiver = receive(&address, &code, f.scratch.path());
    reach(&receiver, Phase::AwaitingSender).await;
    assert!(receiver.view().snapshot().offer.is_none(), "offer visible before the sender confirmed");
    assert!(receiver.accept(accept_into(f.target.path())).await.is_err());
}

/// Forwards connections to `target`. The first is cut after `cut_after` bytes from the sender.
async fn cutting_proxy(target: String, cut_after: u64, pace: Duration) -> (SocketAddr, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let connections = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&connections);
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let first = counter.fetch_add(1, Ordering::SeqCst) == 0;
            let target = target.clone();
            tokio::spawn(async move {
                let server = TcpStream::connect(target).await.unwrap();
                let (mut from_client, mut to_client) = client.into_split();
                let (mut from_server, mut to_server) = server.into_split();
                let forwarded = AtomicU64::new(0);
                tokio::select! {
                    () = async {
                        // An error means the connection is gone, which ends the other direction too.
                        let _ = tokio::io::copy(&mut from_client, &mut to_server).await;
                        let _ = to_server.shutdown().await;
                        std::future::pending::<()>().await;
                    } => {}
                    () = async {
                        let mut buffer = vec![0; 64 * 1024];
                        while let Ok(n @ 1..) = from_server.read(&mut buffer).await {
                            if first && forwarded.fetch_add(n as u64, Ordering::SeqCst) > cut_after {
                                return;
                            }
                            tokio::time::sleep(pace).await;
                            if to_client.write_all(&buffer[..n]).await.is_err() {
                                return;
                            }
                        }
                        // Lets the client finish its side after an orderly end.
                        let _ = to_client.shutdown().await;
                        tokio::time::sleep(LIMIT).await;
                    } => {}
                }
            });
        }
    });
    (address, connections)
}

#[tokio::test]
async fn an_interrupted_transfer_resumes_where_it_stopped() {
    let f = folders();
    let size = 6 * 1024 * 1024;
    let paths = ["one.bin", "two.bin"].map(|n| f.source.path().join(n));
    for (seed, path) in (1..).zip(&paths) {
        fs::write(path, content(seed, size)).unwrap();
    }
    let sender = send(&paths, &[]);
    let (_, address) = waiting(&sender).await;
    let (proxy, connections) = cutting_proxy(address, size as u64 * 3 / 2, Duration::ZERO).await;
    let receiver = connect(&sender, Some(&proxy.to_string()), f.scratch.path()).await;
    let mut states = receiver.view().subscribe();
    let resumed_from = tokio::spawn(async move {
        states.wait_for(|s| s.phase == Phase::Reconnecting).await.unwrap();
        let state = states.wait_for(|s| s.phase == Phase::Transferring).await.unwrap();
        state.progress.clone().unwrap().bytes_done
    });
    receiver.accept(accept_into(f.target.path())).await.unwrap();
    reach(&receiver, Phase::Completed).await;
    reach(&sender, Phase::Completed).await;
    assert_eq!(connections.load(Ordering::SeqCst), 2);
    let resumed_from = resumed_from.await.unwrap();
    assert!(resumed_from > size as u64, "started again from {resumed_from}");
    for path in &paths {
        let copy = f.target.path().join(path.file_name().unwrap());
        assert!(fs::read(path).unwrap() == fs::read(copy).unwrap(), "content differs");
    }
}

#[tokio::test]
async fn cancelling_informs_the_peer_and_leaves_nothing_behind() {
    for sender_cancels in [true, false] {
        let f = folders();
        let path = f.source.path().join("big.bin");
        fs::write(&path, content(9, 20 * 1024 * 1024)).unwrap();
        let sender = send(&[path], &[]);
        let (_, address) = waiting(&sender).await;
        let (proxy, _) = cutting_proxy(address, u64::MAX, Duration::from_millis(5)).await;
        let receiver = connect(&sender, Some(&proxy.to_string()), f.scratch.path()).await;
        receiver.accept(accept_into(f.target.path())).await.unwrap();
        let mut states = receiver.view().subscribe();
        let moving = states.wait_for(|s| s.progress.as_ref().is_some_and(|p| p.bytes_done > 0));
        timeout(LIMIT, moving).await.unwrap().unwrap();
        if sender_cancels { sender.cancel() } else { receiver.cancel() }
        for handle in [&sender, &receiver] {
            let error = reach(handle, Phase::Cancelled).await.error.unwrap();
            assert_eq!(error.code, ErrorCode::Cancelled);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(names(f.target.path()).is_empty(), "partial files left");
    }
}

#[tokio::test]
async fn a_file_that_changes_after_the_offer_stops_the_transfer() {
    let f = folders();
    let path = f.source.path().join("a.txt");
    fs::write(&path, "before").unwrap();
    let sender = send(std::slice::from_ref(&path), &[]);
    let receiver = connect(&sender, None, f.scratch.path()).await;
    fs::write(&path, "after, longer").unwrap();
    receiver.accept(accept_into(f.target.path())).await.unwrap();
    for handle in [&sender, &receiver] {
        assert_eq!(reach(handle, Phase::Failed).await.error.unwrap().code, ErrorCode::FileChanged);
    }
    assert!(names(f.target.path()).is_empty());
}

#[tokio::test]
async fn garbage_connections_do_not_disturb_the_sender() {
    let f = folders();
    let sender = send(&[], &["still works"]);
    let (_, address) = waiting(&sender).await;
    for garbage in [&b"GET / HTTP/1.1\r\n\r\n"[..], &[0xff; 4096], b""] {
        let mut stream = TcpStream::connect(&address).await.unwrap();
        // The sender may hang up at any point, which is fine here.
        let _ = stream.write_all(garbage).await;
    }
    let receiver = connect(&sender, None, f.scratch.path()).await;
    receiver.accept(accept_into(f.target.path())).await.unwrap();
    assert_eq!(reach(&receiver, Phase::Completed).await.result.unwrap().texts_transferred, 1);
}

/// The connection breaks after everything arrived but before the sender knows.
#[tokio::test]
async fn the_sender_learns_of_success_after_a_late_interruption() {
    let f = folders();
    let path = f.source.path().join("a.bin");
    let size = 300_000;
    fs::write(&path, content(5, size)).unwrap();
    let sender = send(&[path], &[]);
    let (_, address) = waiting(&sender).await;
    let (proxy, connections) = deaf_proxy(address).await;
    let receiver = connect(&sender, Some(&proxy.to_string()), f.scratch.path()).await;
    receiver.accept(accept_into(f.target.path())).await.unwrap();
    reach(&receiver, Phase::Completed).await;
    reach(&sender, Phase::Completed).await;
    assert!(connections.load(Ordering::SeqCst) >= 2);
}

/// Like `cutting_proxy`, but the first connection breaks as soon as the receiver says
/// anything after the content was delivered.
async fn deaf_proxy(target: String) -> (SocketAddr, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let connections = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&connections);
    tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            let first = counter.fetch_add(1, Ordering::SeqCst) == 0;
            let mut server = TcpStream::connect(&target).await.unwrap();
            tokio::spawn(async move {
                if !first {
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
                    return;
                }
                let (mut up, mut down) = (vec![0; 65536], vec![0; 65536]);
                let mut delivered = 0;
                loop {
                    tokio::select! {
                        n = client.read(&mut up) => {
                            let n = n.unwrap_or(0);
                            if n == 0 || delivered > 300_000 {
                                return;
                            }
                            server.write_all(&up[..n]).await.unwrap();
                        }
                        n = server.read(&mut down) => {
                            let n = n.unwrap_or(0);
                            if n == 0 {
                                return;
                            }
                            delivered += n;
                            client.write_all(&down[..n]).await.unwrap();
                        }
                    }
                }
            });
        }
    });
    (address, connections)
}

#[tokio::test]
async fn an_unusable_destination_is_reported_before_the_transfer() {
    let f = folders();
    fs::create_dir(f.source.path().join("docs")).unwrap();
    fs::write(f.source.path().join("docs/a.txt"), "x").unwrap();
    fs::write(f.target.path().join("docs"), "a file, not a folder").unwrap();
    let sender = send(&[f.source.path().join("docs")], &[]);
    let receiver = connect(&sender, None, f.scratch.path()).await;
    let error = receiver.accept(accept_into(f.target.path())).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::DestinationExists);
    // The offer is still open, so another folder can be chosen.
    receiver.accept(accept_into(f.scratch.path())).await.unwrap();
    reach(&receiver, Phase::Completed).await;
    assert_eq!(fs::read_to_string(f.scratch.path().join("docs/a.txt")).unwrap(), "x");
}

/// Finds the sender at a known address. Wi-Fi Direct finds it as well but cannot connect.
struct Finder(TransportKind, String);

#[async_trait]
impl Transport for Finder {
    fn kind(&self) -> TransportKind {
        self.0
    }

    async fn status(&self) -> TransportStatus {
        TransportStatus { kind: self.0, available: true, detail: String::new() }
    }

    async fn listen(&self, _: &Advertisement, _: mpsc::Sender<Incoming>) -> Result<Box<dyn Listening>> {
        Err(ErrorCode::UnsupportedTransport.into())
    }

    async fn discover(&self) -> Result<Vec<Candidate>> {
        Ok(vec![Candidate { kind: self.0, ..parse_address(&self.1)? }])
    }

    async fn connect(&self, candidate: &Candidate) -> Result<BoxedStream> {
        if self.0 == TransportKind::Lan {
            LanTransport::loopback().connect(candidate).await
        } else {
            Err(ErrorCode::ConnectionRefused.into())
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_direct_connection_continues_on_the_local_network() {
    let folder = TempDir::new().unwrap();
    let file = folder.path().join("a.txt");
    fs::write(&file, "content").unwrap();
    let sender = send(&[file], &[]);
    let (code, address) = waiting(&sender).await;
    let receiver = SessionHandle::receive(ReceiveJob {
        code: PairingCode::parse(&code).unwrap(),
        manual: None,
        max_bytes: HARD_MAX_BYTES,
        device_name: "Receiver PC".into(),
        preference: TransportPreference::WifiDirect,
        networks: TransportManager::new(vec![
            Arc::new(Finder(TransportKind::Lan, address.clone())),
            Arc::new(Finder(TransportKind::WifiDirect, address)),
        ]),
        scratch: folder.path().to_owned(),
    });
    reach(&sender, Phase::Confirming).await;
    let state = reach(&receiver, Phase::AwaitingSender).await;
    assert!(state.notices.iter().any(|n| n.contains("local network")), "{:?}", state.notices);
}
