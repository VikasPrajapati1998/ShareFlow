//! A ShareFlow peer without a window, for testing between systems. It uses the same engine
//! as the app and approves everything, so it is a test tool and not part of the product.
//!
//! ```text
//! cargo run --release --no-default-features --example peer -- send <path>...
//! cargo run --release --no-default-features --example peer -- receive <code> <folder> [address]
//! ```

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use shareflow_lib::error::{Error, ErrorCode, Result};
use shareflow_lib::filesystem::selection::collect;
use shareflow_lib::model::{AcceptRequest, ConflictAction, Phase, Session, TransportPreference, HARD_MAX_BYTES};
use shareflow_lib::networking::manager::TransportManager;
use shareflow_lib::networking::wifi::parse_address;
use shareflow_lib::security::code::PairingCode;
use shareflow_lib::transfer::receiver::ReceiveJob;
use shareflow_lib::transfer::sender::SendJob;
use shareflow_lib::transfer::session::{Action, SessionHandle};

#[tokio::main]
async fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let device_name = format!("Test peer ({})", std::env::consts::OS);
    let handle = match arguments.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["send", paths @ ..] if !paths.is_empty() => {
            let selection = collect(&paths.iter().map(PathBuf::from).collect::<Vec<_>>())?;
            selection.check_size(HARD_MAX_BYTES)?;
            SessionHandle::send(SendJob {
                selection,
                text_folder: None,
                code_lifetime: Duration::from_secs(300),
                device_name,
                discoverable: true,
                preference: TransportPreference::Lan,
                networks: TransportManager::default(),
                chunk_size: 256 * 1024,
            })
        }
        ["receive", code, _, address @ ..] => SessionHandle::receive(ReceiveJob {
            code: PairingCode::parse(code)?,
            manual: address.first().map(|a| parse_address(a)).transpose()?,
            max_bytes: HARD_MAX_BYTES,
            device_name,
            preference: TransportPreference::Lan,
            networks: TransportManager::default(),
            scratch: std::env::temp_dir(),
        }),
        _ => return Err(Error::new(ErrorCode::InvalidInput, "usage: peer send <path>... | peer receive <code> <folder> [address]")),
    };
    follow(&handle, arguments.get(2).map(PathBuf::from)).await
}

async fn follow(handle: &SessionHandle, destination: Option<PathBuf>) -> Result<()> {
    let mut states = handle.view().subscribe();
    states.mark_changed();
    let mut last = None;
    let start = Instant::now();
    while states.changed().await.is_ok() {
        let session: Session = states.borrow_and_update().clone();
        if last.replace((session.phase, session.addresses.len())) == Some((session.phase, session.addresses.len())) {
            continue;
        }
        println!("{:>8.2?} {:?}", start.elapsed(), session.phase);
        match session.phase {
            Phase::Waiting => println!("code {} at {:?}", session.code.unwrap_or_default(), session.addresses),
            Phase::Confirming => {
                println!("receiver {:?}", session.peer);
                handle.act(Action::ConfirmSend(true), &[Phase::Confirming]).await?;
            }
            Phase::Reviewing => {
                let destination = destination.clone().unwrap_or_default();
                handle
                    .accept(AcceptRequest { destination, default_action: ConflictAction::Rename, overrides: HashMap::new() })
                    .await?;
            }
            Phase::Completed => {
                println!("{:?}", session.result);
                // Lets the closing messages leave before the program ends.
                tokio::time::sleep(Duration::from_secs(1)).await;
                return Ok(());
            }
            Phase::Failed | Phase::Cancelled => {
                let message = session.error.map(|e| e.message).unwrap_or_default();
                return Err(Error::new(ErrorCode::Internal, message));
            }
            _ => {}
        }
    }
    Ok(())
}
