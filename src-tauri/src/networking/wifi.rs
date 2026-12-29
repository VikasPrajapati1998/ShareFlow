//! Local network (Wi-Fi or cable): direct TCP connections.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::Duration;

use async_trait::async_trait;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::timeout;

use crate::error::{Error, ErrorCode, Result};
use crate::model::{OperatingSystem, TransportKind, TransportStatus};
use crate::networking::discovery::{browse, Announcement};
use crate::networking::transport::{Advertisement, BoxedStream, Candidate, Incoming, Listening, Transport};

const CONNECT_LIMIT: Duration = Duration::from_secs(5);
/// Parts of names of adapters that lead to virtual machines, not to other computers.
const VIRTUAL: [&str; 8] = ["vethernet", "virtualbox", "vmware", "docker", "virbr", "veth", "wsl", "br-"];

/// The local network transport.
pub struct LanTransport {
    bind: Ipv4Addr,
}

impl Default for LanTransport {
    fn default() -> Self {
        Self { bind: Ipv4Addr::UNSPECIFIED }
    }
}

impl LanTransport {
    /// Accepts connections from this computer only. For tests.
    pub fn loopback() -> Self {
        Self { bind: Ipv4Addr::LOCALHOST }
    }
}

struct LanListening {
    port: u16,
    bind: Ipv4Addr,
    accepting: JoinHandle<()>,
    /// None if discovery is turned off.
    announcement: Option<Result<Announcement>>,
}

impl Listening for LanListening {
    fn addresses(&self) -> Vec<String> {
        if self.bind.is_unspecified() {
            local_addresses().into_iter().map(|ip| format!("{ip}:{}", self.port)).collect()
        } else {
            vec![format!("{}:{}", self.bind, self.port)]
        }
    }

    fn notice(&self) -> Option<String> {
        let failed = matches!(self.announcement, Some(Err(_)));
        failed.then(|| "Other computers cannot find this one automatically. Enter the address below on the receiving computer.".to_owned())
    }
}

impl Drop for LanListening {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

#[async_trait]
impl Transport for LanTransport {
    fn kind(&self) -> TransportKind {
        TransportKind::Lan
    }

    async fn status(&self) -> TransportStatus {
        let available = !local_addresses().is_empty();
        TransportStatus {
            kind: self.kind(),
            available,
            detail: if available {
                "Ready. Works between computers on the same network, also without internet."
            } else {
                "Not connected. Join a Wi-Fi network or plug in a network cable."
            }
            .to_owned(),
        }
    }

    async fn listen(&self, advertisement: &Advertisement, incoming: mpsc::Sender<Incoming>) -> Result<Box<dyn Listening>> {
        let unavailable = |e| Error::from(ErrorCode::NetworkUnavailable).caused_by(e);
        let listener = TcpListener::bind((self.bind, 0)).await.map_err(unavailable)?;
        let port = listener.local_addr().map_err(unavailable)?.port();
        let announcement = advertisement.discoverable.then(|| Announcement::start(advertisement, port));
        if let Some(Err(error)) = &announcement {
            tracing::warn!(?error, "the sender cannot be announced");
        }
        let accepting = tokio::spawn(accept_connections(listener, TransportKind::Lan, incoming));
        Ok(Box::new(LanListening { port, bind: self.bind, accepting, announcement }))
    }

    async fn discover(&self) -> Result<Vec<Candidate>> {
        browse().await
    }

    /// Tries all addresses at once and keeps the first connection that works.
    async fn connect(&self, candidate: &Candidate) -> Result<BoxedStream> {
        let mut attempts = JoinSet::new();
        for endpoint in candidate.endpoints.iter().filter_map(|e| e.parse::<SocketAddr>().ok()) {
            attempts.spawn(async move { timeout(CONNECT_LIMIT, TcpStream::connect(endpoint)).await });
        }
        let mut failure = Error::new(
            ErrorCode::ConnectionRefused,
            "The sending computer did not answer. Check that both are on the same network and that its firewall allows ShareFlow.",
        );
        while let Some(attempt) = attempts.join_next().await {
            match attempt {
                Ok(Ok(Ok(stream))) => {
                    prepare(&stream);
                    return Ok(Box::new(stream));
                }
                Ok(Ok(Err(error))) => failure = failure.caused_by(error),
                Ok(Err(_)) | Err(_) => {}
            }
        }
        Err(failure)
    }
}

/// Reads an address typed by the user. Only addresses on local networks are allowed, so
/// that a transfer never crosses the internet by accident.
pub fn parse_address(input: &str) -> Result<Candidate> {
    let address: SocketAddr = input.trim().parse().map_err(|_| {
        Error::new(ErrorCode::InvalidInput, "Enter the address as shown by the sender, for example 192.168.1.20:50123.")
    })?;
    if !is_nearby(address.ip()) {
        return Err(Error::new(ErrorCode::InvalidInput, "This address is not on your local network."));
    }
    Ok(Candidate {
        id: address.to_string(),
        name: address.to_string(),
        os: OperatingSystem::Unknown,
        kind: TransportKind::Lan,
        endpoints: vec![address.to_string()],
    })
}

/// Delivers TCP connections from nearby computers until nobody wants them any more.
pub async fn accept_connections(listener: TcpListener, kind: TransportKind, incoming: mpsc::Sender<Incoming>) {
    loop {
        match listener.accept().await {
            Ok((stream, peer)) if is_nearby(peer.ip()) => {
                prepare(&stream);
                if incoming.send(Incoming { stream: Box::new(stream), kind, peer: peer.ip().to_string() }).await.is_err() {
                    return;
                }
            }
            Ok(_) => tracing::warn!("refused a connection from outside the local network"),
            Err(error) => {
                // For example too many open files; pausing avoids a busy loop.
                tracing::warn!(%error, "accepting a connection failed");
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
}

fn prepare(stream: &TcpStream) {
    if let Err(error) = stream.set_nodelay(true) {
        tracing::debug!(%error, "TCP_NODELAY not set");
    }
}

fn is_nearby(ip: IpAddr) -> bool {
    let IpAddr::V4(ip) = ip else { return false };
    if ip.is_loopback() || ip.is_private() || ip.is_link_local() {
        return true;
    }
    // Some networks use public addresses internally; the same subnet is still local.
    interfaces().iter().any(|(_, own, mask)| {
        let mask = u32::from(*mask);
        mask != 0 && u32::from(*own) & mask == u32::from(ip) & mask
    })
}

fn interfaces() -> Vec<(String, Ipv4Addr, Ipv4Addr)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback() && i.is_oper_up())
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(v4) => Some((i.name, v4.ip, v4.netmask)),
            if_addrs::IfAddr::V6(_) => None,
        })
        .collect()
}

/// IPv4 addresses other computers can reach, the most likely one first.
fn local_addresses() -> Vec<Ipv4Addr> {
    let preferred = outgoing_address();
    let mut addresses: Vec<Ipv4Addr> = interfaces()
        .into_iter()
        .filter(|(name, ip, _)| {
            // A virtual adapter can also carry the real network, for example a Hyper-V bridge.
            let name = name.to_lowercase();
            Some(*ip) == preferred || !VIRTUAL.iter().any(|v| name.contains(v))
        })
        .map(|(_, ip, _)| ip)
        .collect();
    addresses.sort_by_key(|ip| (Some(*ip) != preferred, ip.is_link_local(), *ip));
    addresses
}

/// The address the system would use for other networks. Choosing a peer for a UDP socket
/// only consults the routing table; nothing is sent.
fn outgoing_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_addresses_can_be_typed() {
        assert_eq!(parse_address(" 192.168.1.20:50123 ").unwrap().endpoints, ["192.168.1.20:50123"]);
        assert!(parse_address("127.0.0.1:1").is_ok());
        for bad in ["8.8.8.8:443", "192.168.1.20", "example.com:80", ""] {
            assert_eq!(parse_address(bad).unwrap_err().code, ErrorCode::InvalidInput, "{bad}");
        }
    }
}
