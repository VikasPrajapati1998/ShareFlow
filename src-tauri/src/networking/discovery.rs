//! Finding senders on the local network with mDNS/DNS-SD.

use std::collections::HashMap;
use std::time::Duration;

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use tokio::time::{timeout_at, Instant};

use crate::error::{Error, ErrorCode, Result};
use crate::model::{OperatingSystem, TransportKind};
use crate::networking::transport::{Advertisement, Candidate};
use crate::transfer::frame::PROTOCOL_VERSION;
use crate::transfer::sender::display_name;

const SERVICE: &str = "_shareflow._tcp.local.";
const SEARCH_LIMIT: Duration = Duration::from_secs(6);
/// After the first sender is found, others get this long to answer too.
const SETTLE_TIME: Duration = Duration::from_millis(1200);
/// TXT values are limited to 255 bytes, including the key.
const MAX_NAME_BYTES: usize = 200;

/// Announces a sender until dropped. New network interfaces are picked up automatically.
pub struct Announcement {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Announcement {
    /// Starts announcing the given TCP port.
    pub fn start(advertisement: &Advertisement, port: u16) -> Result<Self> {
        let mut name = advertisement.device_name.clone();
        while name.len() > MAX_NAME_BYTES {
            name.pop();
        }
        let version = PROTOCOL_VERSION.to_string();
        let properties = [("v", version.as_str()), ("name", name.as_str()), ("os", OperatingSystem::current().id())];
        let host = format!("{}.local.", advertisement.session_id);
        let info = ServiceInfo::new(SERVICE, &advertisement.session_id, &host, "", port, &properties[..])
            .map_err(unavailable)?
            .enable_addr_auto();
        let fullname = info.get_fullname().to_owned();
        let daemon = ServiceDaemon::new().map_err(unavailable)?;
        daemon.register(info).map_err(unavailable)?;
        Ok(Self { daemon, fullname })
    }
}

impl Drop for Announcement {
    fn drop(&mut self) {
        // Best effort: without the goodbye message the record simply times out.
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

/// Ends a search also when it is cancelled; the daemon's thread would otherwise stay.
struct Search(ServiceDaemon);

impl Drop for Search {
    fn drop(&mut self) {
        // Fails only if the daemon has already ended.
        let _ = self.0.shutdown();
    }
}

/// Collects the senders that answer.
pub async fn browse() -> Result<Vec<Candidate>> {
    let search = Search(ServiceDaemon::new().map_err(unavailable)?);
    let events = search.0.browse(SERVICE).map_err(unavailable)?;
    let mut found: HashMap<String, Candidate> = HashMap::new();
    let mut deadline = Instant::now() + SEARCH_LIMIT;
    while let Ok(Ok(event)) = timeout_at(deadline, events.recv_async()).await {
        match event {
            ServiceEvent::ServiceResolved(service) => {
                if service.get_property_val_str("v") != Some(PROTOCOL_VERSION.to_string().as_str()) {
                    continue;
                }
                let endpoints: Vec<String> =
                    service.get_addresses_v4().iter().map(|ip| format!("{ip}:{}", service.get_port())).collect();
                if endpoints.is_empty() {
                    continue;
                }
                if found.is_empty() {
                    deadline = deadline.min(Instant::now() + SETTLE_TIME);
                }
                let fullname = service.get_fullname().to_owned();
                let id = fullname.split('.').next().unwrap_or_default().to_owned();
                found.insert(
                    fullname,
                    Candidate {
                        id,
                        name: display_name(service.get_property_val_str("name").unwrap_or_default()),
                        os: OperatingSystem::from_id(service.get_property_val_str("os").unwrap_or_default()),
                        kind: TransportKind::Lan,
                        endpoints,
                    },
                );
            }
            ServiceEvent::ServiceRemoved(_, fullname) => {
                found.remove(&fullname);
            }
            _ => {}
        }
    }
    let mut candidates: Vec<_> = found.into_values().collect();
    candidates.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(candidates)
}

fn unavailable(error: mdns_sd::Error) -> Error {
    Error::new(ErrorCode::NetworkUnavailable, "Searching the local network is not possible right now.").caused_by(error)
}
