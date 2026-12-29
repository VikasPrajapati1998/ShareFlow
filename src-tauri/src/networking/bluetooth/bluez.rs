//! RFCOMM through BlueZ, the Linux Bluetooth service.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use bluer::rfcomm::{Profile, ProfileHandle, Role};
use bluer::{Adapter, Address, Session, Uuid};
use futures_util::StreamExt;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::{COMPUTER_CLASS, SERVICE_UUID};
use crate::error::{Error, ErrorCode, Result};
use crate::model::{OperatingSystem, TransportKind, TransportStatus};
use crate::networking::transport::{hold_while_open, Advertisement, BoxedStream, Candidate, Incoming, Listening, Transport};
use crate::transfer::sender::display_name;

const QUERY_LIMIT: Duration = Duration::from_secs(12);
const CONNECT_LIMIT: Duration = Duration::from_secs(20);
const UUID: Uuid = Uuid::from_u128(SERVICE_UUID);

/// Bluetooth on Linux.
#[derive(Default)]
pub struct BluetoothTransport;

struct RfcommListening(JoinHandle<()>);

impl Listening for RfcommListening {}

impl Drop for RfcommListening {
    fn drop(&mut self) {
        // Ends the profile registration, which the task owns.
        self.0.abort();
    }
}

#[async_trait]
impl Transport for BluetoothTransport {
    fn kind(&self) -> TransportKind {
        TransportKind::Bluetooth
    }

    async fn status(&self) -> TransportStatus {
        let powered = async { adapter().await?.1.is_powered().await };
        let (available, detail) = match powered.await {
            Ok(true) => (true, "Slower than Wi-Fi. Pair both computers in the Bluetooth settings first."),
            Ok(false) => (false, "Bluetooth is turned off."),
            Err(_) => (false, "No Bluetooth adapter was found, or the BlueZ service is not running."),
        };
        TransportStatus { kind: self.kind(), available, detail: detail.to_owned() }
    }

    async fn listen(&self, _advertisement: &Advertisement, incoming: mpsc::Sender<Incoming>) -> Result<Box<dyn Listening>> {
        let session = Session::new().await.map_err(unavailable)?;
        let mut requests = register(&session, Role::Server).await.map_err(unavailable)?;
        Ok(Box::new(RfcommListening(tokio::spawn(async move {
            // The registration lives as long as the session.
            let _session = session;
            while let Some(request) = requests.next().await {
                let peer = request.device().to_string();
                match request.accept() {
                    Ok(stream) => {
                        let connection = Incoming { stream: Box::new(stream), kind: TransportKind::Bluetooth, peer };
                        if incoming.send(connection).await.is_err() {
                            return;
                        }
                    }
                    Err(error) => tracing::warn!(%error, "accepting a Bluetooth connection failed"),
                }
            }
        }))))
    }

    async fn discover(&self) -> Result<Vec<Candidate>> {
        let (_session, adapter) = adapter().await.map_err(unavailable)?;
        let adapter = Arc::new(adapter);
        let addresses = adapter.device_addresses().await.map_err(unavailable)?;
        let queries = addresses.into_iter().map(|address| {
            let adapter = Arc::clone(&adapter);
            async move { timeout(QUERY_LIMIT, find_service(&adapter, address)).await.ok()?.ok()? }
        });
        Ok(futures_util::future::join_all(queries).await.into_iter().flatten().collect())
    }

    async fn connect(&self, candidate: &Candidate) -> Result<BoxedStream> {
        let failure = || Error::new(ErrorCode::ConnectionRefused, "The Bluetooth connection failed. Move the computers closer together and try again.");
        let address: Address = candidate.id.parse().map_err(|_| failure())?;
        let open = async {
            let (session, adapter) = adapter().await?;
            let device = adapter.device(address)?;
            let mut requests = register(&session, Role::Client).await?;
            // BlueZ hands over the connection through the profile while this call runs.
            let (connected, request) = tokio::join!(device.connect_profile(&UUID), requests.next());
            connected?;
            match request {
                // BlueZ may close the connection when the profile is withdrawn.
                Some(request) => Ok(hold_while_open(request.accept()?, (session, requests))),
                None => Err(bluer::Error { kind: bluer::ErrorKind::NotAvailable, message: "no connection".into() }),
            }
        };
        timeout(CONNECT_LIMIT, open).await.map_err(|_| failure())?.map_err(|e| failure().caused_by(e))
    }
}

async fn adapter() -> bluer::Result<(Session, Adapter)> {
    let session = Session::new().await?;
    let adapter = session.default_adapter().await?;
    Ok((session, adapter))
}

async fn register(session: &Session, role: Role) -> bluer::Result<ProfileHandle> {
    session
        .register_profile(Profile {
            uuid: UUID,
            name: Some("ShareFlow".into()),
            role: Some(role),
            require_authentication: Some(true),
            require_authorization: Some(false),
            ..Default::default()
        })
        .await
}

async fn find_service(adapter: &Adapter, address: Address) -> bluer::Result<Option<Candidate>> {
    let device = adapter.device(address)?;
    let is_computer = device.class().await?.is_some_and(|class| (class >> 8) & 0x1f == COMPUTER_CLASS);
    if !device.is_paired().await? || !is_computer {
        return Ok(None);
    }
    // Connecting refreshes the list of services, which exists only while a sender waits.
    if !device.is_connected().await? {
        device.connect().await?;
    }
    if !device.uuids().await?.unwrap_or_default().contains(&UUID) {
        return Ok(None);
    }
    Ok(Some(Candidate {
        id: address.to_string(),
        name: display_name(&device.alias().await?),
        os: OperatingSystem::Unknown,
        kind: TransportKind::Bluetooth,
        endpoints: Vec::new(),
    }))
}

fn unavailable(error: bluer::Error) -> Error {
    Error::from(ErrorCode::BluetoothUnavailable).caused_by(error)
}
