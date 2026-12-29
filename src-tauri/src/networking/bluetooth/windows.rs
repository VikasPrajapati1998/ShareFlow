//! RFCOMM through the Windows Runtime.

use std::time::Duration;

use async_trait::async_trait;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio::time::timeout;
use windows::core::{Array, Result as WinResult, GUID, HSTRING};
use windows::Devices::Bluetooth::Rfcomm::{RfcommDeviceService, RfcommServiceId, RfcommServiceProvider};
use windows::Devices::Bluetooth::{BluetoothAdapter, BluetoothCacheMode, BluetoothDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::Radios::RadioState;
use windows::Foundation::TypedEventHandler;
use windows::Networking::Sockets::{
    SocketProtectionLevel, StreamSocket, StreamSocketListener, StreamSocketListenerConnectionReceivedEventArgs,
};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Storage::Streams::{Buffer, IBuffer, InputStreamOptions};

use super::{COMPUTER_CLASS, SERVICE_UUID};
use crate::error::{Error, ErrorCode, Result};
use crate::model::{OperatingSystem, TransportKind, TransportStatus};
use crate::networking::transport::{Advertisement, BoxedStream, Candidate, Incoming, Listening, Transport};
use crate::transfer::sender::display_name;

const QUERY_LIMIT: Duration = Duration::from_secs(12);
const CONNECT_LIMIT: Duration = Duration::from_secs(20);
const BUFFER: usize = 32 * 1024;
/// How long the other side may take to read the last bytes before the socket closes.
const LINGER: Duration = Duration::from_secs(5);

/// Bluetooth on Windows.
#[derive(Default)]
pub struct BluetoothTransport;

struct RfcommListening {
    provider: RfcommServiceProvider,
    listener: StreamSocketListener,
}

impl Listening for RfcommListening {}

impl Drop for RfcommListening {
    fn drop(&mut self) {
        // Both fail only if the radio was switched off, which stops them as well.
        let _ = self.provider.StopAdvertising();
        let _ = self.listener.Close();
    }
}

#[async_trait]
impl Transport for BluetoothTransport {
    fn kind(&self) -> TransportKind {
        TransportKind::Bluetooth
    }

    async fn status(&self) -> TransportStatus {
        // Without an adapter Windows returns nothing, which arrives here as an error.
        let state = async {
            let adapter = BluetoothAdapter::GetDefaultAsync()?.await?;
            let on = adapter.GetRadioAsync()?.await?.State()? == RadioState::On;
            WinResult::Ok((adapter.IsClassicSupported()?, on))
        };
        let (available, detail) = match state.await {
            Ok((true, true)) => (true, "Slower than Wi-Fi. Pair both computers in the Bluetooth settings first."),
            Ok((true, false)) => (false, "Bluetooth is turned off."),
            Ok((false, _)) => (false, "This Bluetooth adapter cannot transfer files."),
            Err(_) => (false, "This computer has no usable Bluetooth adapter."),
        };
        TransportStatus { kind: self.kind(), available, detail: detail.to_owned() }
    }

    async fn listen(&self, _advertisement: &Advertisement, incoming: mpsc::Sender<Incoming>) -> Result<Box<dyn Listening>> {
        let start = async {
            let provider = RfcommServiceProvider::CreateAsync(&service_id()?)?.await?;
            let listener = StreamSocketListener::new()?;
            let runtime = tokio::runtime::Handle::current();
            listener.ConnectionReceived(&TypedEventHandler::new(
                move |_, arguments: windows::core::Ref<StreamSocketListenerConnectionReceivedEventArgs>| {
                    let socket = arguments.ok()?.Socket()?;
                    let peer = socket.Information()?.RemoteAddress()?.ToString()?.to_string_lossy();
                    // This callback runs on a system thread outside the Tokio runtime.
                    let _runtime = runtime.enter();
                    let connection = Incoming { peer, stream: bridge(socket)?, kind: TransportKind::Bluetooth };
                    if incoming.try_send(connection).is_err() {
                        tracing::warn!("a Bluetooth connection was dropped because too many are waiting");
                    }
                    Ok(())
                },
            ))?;
            listener
                .BindServiceNameWithProtectionLevelAsync(
                    &provider.ServiceId()?.AsString()?,
                    SocketProtectionLevel::BluetoothEncryptionAllowNullAuthentication,
                )?
                .await?;
            provider.StartAdvertising(&listener)?;
            WinResult::Ok(RfcommListening { provider, listener })
        };
        Ok(Box::new(start.await.map_err(unavailable)?))
    }

    async fn discover(&self) -> Result<Vec<Candidate>> {
        let paired = async {
            let filter = BluetoothDevice::GetDeviceSelectorFromPairingState(true)?;
            let devices = DeviceInformation::FindAllAsyncAqsFilter(&filter)?.await?;
            (0..devices.Size()?).map(|i| devices.GetAt(i)?.Id()).collect::<WinResult<Vec<HSTRING>>>()
        };
        let paired = paired.await.map_err(unavailable)?;
        let queries = paired.iter().map(|id| async move {
            match timeout(QUERY_LIMIT, find_service(id)).await {
                Ok(Ok(found)) => found,
                Ok(Err(error)) => {
                    tracing::debug!(%error, "a paired device could not be queried");
                    None
                }
                Err(_) => None,
            }
        });
        Ok(futures_util::future::join_all(queries).await.into_iter().flatten().collect())
    }

    async fn connect(&self, candidate: &Candidate) -> Result<BoxedStream> {
        let id = HSTRING::from(candidate.id.as_str());
        let open = async {
            let service = service_of(&BluetoothDevice::FromIdAsync(&id)?.await?).await?;
            let service = service.ok_or_else(windows::core::Error::empty)?;
            let socket = StreamSocket::new()?;
            socket
                .ConnectWithProtectionLevelAsync(
                    &service.ConnectionHostName()?,
                    &service.ConnectionServiceName()?,
                    SocketProtectionLevel::BluetoothEncryptionAllowNullAuthentication,
                )?
                .await?;
            bridge(socket)
        };
        let failure = || Error::new(ErrorCode::ConnectionRefused, "The Bluetooth connection failed. Move the computers closer together and try again.");
        timeout(CONNECT_LIMIT, open).await.map_err(|_| failure())?.map_err(|e| failure().caused_by(e))
    }
}

fn service_id() -> WinResult<RfcommServiceId> {
    RfcommServiceId::FromUuid(GUID::from_u128(SERVICE_UUID))
}

/// Asks a paired computer whether ShareFlow is sending there.
async fn find_service(id: &HSTRING) -> WinResult<Option<Candidate>> {
    let device = BluetoothDevice::FromIdAsync(id)?.await?;
    if device.ClassOfDevice()?.MajorClass()?.0 as u32 != COMPUTER_CLASS || service_of(&device).await?.is_none() {
        return Ok(None);
    }
    Ok(Some(Candidate {
        id: id.to_string_lossy(),
        name: display_name(&device.Name()?.to_string_lossy()),
        os: OperatingSystem::Unknown,
        kind: TransportKind::Bluetooth,
        endpoints: Vec::new(),
    }))
}

async fn service_of(device: &BluetoothDevice) -> WinResult<Option<RfcommDeviceService>> {
    // Uncached, because the service exists only while a sender is waiting.
    let services = device
        .GetRfcommServicesForIdWithCacheModeAsync(&service_id()?, BluetoothCacheMode::Uncached)?
        .await?
        .Services()?;
    if services.Size()? == 0 { Ok(None) } else { services.GetAt(0).map(Some) }
}

/// Connects a Windows socket to a Tokio stream with two copying tasks. Needs a runtime.
fn bridge(socket: StreamSocket) -> WinResult<BoxedStream> {
    let (ours, theirs) = tokio::io::duplex(2 * BUFFER);
    let (mut to_send, mut received) = tokio::io::split(theirs);
    // Stream objects may not move between threads, but the socket may, so each step asks for them.
    let source = socket.clone();
    let reading = tokio::spawn(async move {
        let copy = async {
            loop {
                let reading = {
                    let buffer = Buffer::Create(BUFFER as u32)?;
                    source.InputStream()?.ReadAsync(&buffer, BUFFER as u32, InputStreamOptions::Partial)?
                };
                let bytes = bytes_of(&reading.await?)?;
                if bytes.is_empty() {
                    return WinResult::Ok(());
                }
                if received.write_all(&bytes).await.is_err() {
                    return Ok(());
                }
            }
        };
        if let Err(error) = copy.await {
            tracing::debug!(%error, "Bluetooth reading ended");
        }
        // The other side of the pipe sees the end of the stream.
        let _ = received.shutdown().await;
    });
    tokio::spawn(async move {
        let copy = async {
            let mut bytes = vec![0; BUFFER];
            while let Ok(length @ 1..) = to_send.read(&mut bytes).await {
                let writing = socket
                    .OutputStream()?
                    .WriteAsync(&CryptographicBuffer::CreateFromByteArray(&bytes[..length])?)?;
                writing.await?;
            }
            WinResult::Ok(())
        };
        if let Err(error) = copy.await {
            tracing::debug!(%error, "Bluetooth writing ended");
        }
        // Closing discards what is still on its way, so the other side gets time to finish.
        let _ = timeout(LINGER, reading).await;
        let _ = socket.Close();
    });
    Ok(Box::new(ours))
}

/// Copies a Windows buffer into memory of its own.
pub fn bytes_of(buffer: &IBuffer) -> WinResult<Vec<u8>> {
    if buffer.Length()? == 0 {
        return Ok(Vec::new());
    }
    let mut bytes = Array::new();
    CryptographicBuffer::CopyToByteArray(buffer, &mut bytes)?;
    Ok(bytes.to_vec())
}

fn unavailable(error: windows::core::Error) -> Error {
    Error::from(ErrorCode::BluetoothUnavailable).caused_by(error)
}
