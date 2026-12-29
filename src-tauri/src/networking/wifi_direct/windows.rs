//! Wi-Fi Direct through the Windows Runtime.
//!
//! The sender advertises itself with a vendor element that holds its TCP port and session
//! ID. After the radio link is up, the connection is ordinary TCP.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use windows::core::{Result as WinResult, HSTRING};
use windows::Devices::Enumeration::{
    DeviceInformation, DeviceInformationPairing, DevicePairingProtectionLevel, DevicePairingRequestedEventArgs,
    DevicePairingResultStatus,
};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Devices::WiFiDirect::{
    WiFiDirectAdvertisementListenStateDiscoverability, WiFiDirectAdvertisementPublisher,
    WiFiDirectAdvertisementPublisherStatus, WiFiDirectConnectionListener, WiFiDirectConnectionRequestedEventArgs,
    WiFiDirectConfigurationMethod, WiFiDirectConnectionParameters, WiFiDirectDevice, WiFiDirectDeviceSelectorType, WiFiDirectInformationElement,
};
use windows::Foundation::TypedEventHandler;
use windows::Security::Cryptography::CryptographicBuffer;

use crate::error::{Error, ErrorCode, Result};
use crate::model::{OperatingSystem, TransportKind, TransportStatus};
use crate::networking::bluetooth::bytes_of;
use crate::networking::transport::{hold_while_open, Advertisement, BoxedStream, Candidate, Incoming, Listening, Transport};
use crate::networking::wifi::accept_connections;
use crate::transfer::sender::display_name;

/// A locally administered identifier, so it cannot belong to a manufacturer.
const VENDOR: [u8; 3] = [0x0A, 0x53, 0x46];
const ELEMENT_TYPE: u8 = 1;
const ELEMENTS_PROPERTY: &str = "System.Devices.WiFiDirect.InformationElements";
const SEARCH_LIMIT: Duration = Duration::from_secs(20);
/// Windows gives up a pairing that nobody answers after about half a minute.
const LINK_LIMIT: Duration = Duration::from_secs(60);
/// The sender runs the group, the receiver joins it.
const OWNER_INTENT: i16 = 15;
const MEMBER_INTENT: i16 = 1;
const START_LIMIT: Duration = Duration::from_secs(3);

/// Wi-Fi Direct on Windows.
#[derive(Default)]
pub struct WifiDirectTransport;

type Links = Arc<Mutex<Vec<Link>>>;

struct DirectListening {
    publisher: WiFiDirectAdvertisementPublisher,
    // Held so that connection requests keep arriving.
    _requests: WiFiDirectConnectionListener,
    links: Links,
    accepting: JoinHandle<()>,
}

impl Listening for DirectListening {}

impl Drop for DirectListening {
    fn drop(&mut self) {
        self.accepting.abort();
        // Fails only if the radio is already off.
        let _ = self.publisher.Stop();
        self.links.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }
}

#[async_trait]
impl Transport for WifiDirectTransport {
    fn kind(&self) -> TransportKind {
        TransportKind::WifiDirect
    }

    async fn status(&self) -> TransportStatus {
        let radio_on = async {
            let radios = Radio::GetRadiosAsync()?.await?;
            for index in 0..radios.Size()? {
                let radio = radios.GetAt(index)?;
                if radio.Kind()? == RadioKind::WiFi {
                    return WinResult::Ok(Some(radio.State()? == RadioState::On));
                }
            }
            Ok(None)
        };
        let (available, detail) = match radio_on.await {
            Ok(Some(true)) => (true, "For two Windows computers without a shared network. The Wi-Fi adapter must support it."),
            Ok(Some(false)) => (false, "Wi-Fi is turned off."),
            Ok(None) | Err(_) => (false, "This computer has no usable Wi-Fi adapter."),
        };
        TransportStatus { kind: self.kind(), available, detail: detail.to_owned() }
    }

    async fn listen(&self, advertisement: &Advertisement, incoming: mpsc::Sender<Incoming>) -> Result<Box<dyn Listening>> {
        let listener = TcpListener::bind("0.0.0.0:0").await.map_err(|e| unavailable().caused_by(e))?;
        let port = listener.local_addr().map_err(|e| unavailable().caused_by(e))?.port();
        let links = Links::default();
        let (publisher, requests) =
            publish(port, &advertisement.session_id, &links).map_err(|e| unavailable().caused_by(e))?;
        let listening = DirectListening {
            publisher,
            _requests: requests,
            links,
            accepting: tokio::spawn(accept_connections(listener, TransportKind::WifiDirect, incoming)),
        };
        let started = async {
            loop {
                match listening.publisher.Status() {
                    Ok(WiFiDirectAdvertisementPublisherStatus::Started) => return true,
                    Ok(WiFiDirectAdvertisementPublisherStatus::Aborted) | Err(_) => return false,
                    Ok(_) => sleep(Duration::from_millis(100)).await,
                }
            }
        };
        if timeout(START_LIMIT, started).await == Ok(true) { Ok(Box::new(listening)) } else { Err(unavailable()) }
    }

    async fn discover(&self) -> Result<Vec<Candidate>> {
        let search = async {
            let searching = {
                let filter = WiFiDirectDevice::GetDeviceSelector2(WiFiDirectDeviceSelectorType::AssociationEndpoint)?;
                let properties: windows::Foundation::Collections::IIterable<HSTRING> =
                    vec![HSTRING::from(ELEMENTS_PROPERTY)].into();
                DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&filter, &properties)?
            };
            let devices = searching.await?;
            let mut found = Vec::new();
            for index in 0..devices.Size()? {
                // One device with unreadable elements must not hide the others.
                if let Ok(Some(candidate)) = devices.GetAt(index).and_then(|d| read_candidate(&d)) {
                    found.push(candidate);
                }
            }
            WinResult::Ok(found)
        };
        match timeout(SEARCH_LIMIT, search).await {
            Ok(found) => found.map_err(|e| unavailable().caused_by(e)),
            Err(_) => Ok(Vec::new()),
        }
    }

    async fn connect(&self, candidate: &Candidate) -> Result<BoxedStream> {
        let failure = || Error::new(ErrorCode::ConnectionRefused, "The Wi-Fi Direct connection failed. Connect both computers to the same Wi-Fi network instead.");
        let [device_id, port] = candidate.endpoints.as_slice() else { return Err(failure()) };
        let link = async {
            let id = HSTRING::from(device_id.as_str());
            let first = open_link(DeviceInformation::CreateFromIdAsync(&id)?.await?, MEMBER_INTENT).await;
            let link = match first {
                Ok(link) => link,
                // An old pairing may have been in the way, and is gone now.
                Err(error) => {
                    tracing::info!(%error, "trying the Wi-Fi Direct link a second time");
                    open_link(DeviceInformation::CreateFromIdAsync(&id)?.await?, MEMBER_INTENT).await?
                }
            };
            let host = link.device.GetConnectionEndpointPairs()?.GetAt(0)?.RemoteHostName()?.ToString()?;
            WinResult::Ok((link, host.to_string_lossy()))
        };
        let (link, host) = timeout(LINK_LIMIT, link).await.map_err(|_| failure())?.map_err(|e| failure().caused_by(e))?;
        let address = format!("{host}:{port}");
        // The address may take a moment to become usable after the link is up.
        let open = async {
            loop {
                if let Ok(stream) = TcpStream::connect(&address).await {
                    return stream;
                }
                sleep(Duration::from_millis(500)).await;
            }
        };
        let stream = timeout(Duration::from_secs(15), open).await.map_err(|_| failure())?;
        Ok(hold_while_open(stream, link))
    }
}

/// A radio link that ends when dropped.
struct Link {
    device: WiFiDirectDevice,
    information: DeviceInformation,
}

impl Drop for Link {
    fn drop(&mut self) {
        // Fails only if the link is already gone.
        let _ = self.device.Close();
        // Continues in the background; see `forget`.
        let _ = self.information.Pairing().and_then(|p| p.UnpairAsync());
    }
}

fn publish(port: u16, session_id: &str, links: &Links) -> WinResult<(WiFiDirectAdvertisementPublisher, WiFiDirectConnectionListener)> {
    let requests = WiFiDirectConnectionListener::new()?;
    let runtime = tokio::runtime::Handle::current();
    let links = Arc::clone(links);
    requests.ConnectionRequested(&TypedEventHandler::new(
        move |_, arguments: windows::core::Ref<WiFiDirectConnectionRequestedEventArgs>| {
            // Kept until the link is up: letting go of a request declines it.
            let request = arguments.ok()?.GetConnectionRequest()?;
            let information = request.DeviceInformation()?;
            let links = Arc::clone(&links);
            tracing::info!("another computer asks for a Wi-Fi Direct link");
            runtime.spawn(async move {
                match timeout(LINK_LIMIT, open_link(information, OWNER_INTENT)).await {
                    Ok(Ok(link)) => {
                        tracing::info!("the Wi-Fi Direct link is up");
                        links.lock().unwrap_or_else(PoisonError::into_inner).push(link);
                    }
                    Ok(Err(error)) => tracing::warn!(%error, "a Wi-Fi Direct request failed"),
                    Err(_) => tracing::warn!("a Wi-Fi Direct request took too long"),
                }
                drop(request);
            });
            Ok(())
        },
    ))?;

    let element = WiFiDirectInformationElement::new()?;
    element.SetOui(&CryptographicBuffer::CreateFromByteArray(&VENDOR)?)?;
    element.SetOuiType(ELEMENT_TYPE)?;
    let mut value = port.to_be_bytes().to_vec();
    value.extend_from_slice(session_id.as_bytes());
    element.SetValue(&CryptographicBuffer::CreateFromByteArray(&value)?)?;

    let publisher = WiFiDirectAdvertisementPublisher::new()?;
    let advertisement = publisher.Advertisement()?;
    advertisement.InformationElements()?.Append(&element)?;
    advertisement.SetListenStateDiscoverability(WiFiDirectAdvertisementListenStateDiscoverability::Normal)?;
    advertisement.SetIsAutonomousGroupOwnerEnabled(true)?;
    publisher.Start()?;
    Ok((publisher, requests))
}

/// Pairs the adapters and opens the radio link.
async fn open_link(information: DeviceInformation, owner_intent: i16) -> WinResult<Link> {
    let pairing = information.Pairing()?;
    if !pairing.IsPaired()? {
        let status = pair(&pairing, owner_intent).await?;
        // Not final: adapters that still know each other can report a failure and join anyway.
        tracing::info!(status = status.0, "Wi-Fi Direct pairing ended");
    }
    match WiFiDirectDevice::FromIdAsync(&information.Id()?)?.await {
        Ok(device) => Ok(Link { device, information }),
        Err(error) => {
            forget(&information).await;
            Err(error)
        }
    }
}

/// Establishes the radio-level pairing. Confirming it automatically is safe, because the
/// people are authenticated by the pairing code on top of it.
async fn pair(pairing: &DeviceInformationPairing, owner_intent: i16) -> WinResult<DevicePairingResultStatus> {
    let custom = pairing.Custom()?;
    custom.PairingRequested(&TypedEventHandler::new(
        |_, arguments: windows::core::Ref<DevicePairingRequestedEventArgs>| arguments.ok()?.Accept(),
    ))?;
    let pairing = {
        // Both sides name the method that needs no PIN, so that they cannot choose differently.
        let settings = WiFiDirectConnectionParameters::new()?;
        settings.SetGroupOwnerIntent(owner_intent)?;
        settings.PreferenceOrderedConfigurationMethods()?.Append(WiFiDirectConfigurationMethod::PushButton)?;
        let kinds = WiFiDirectConnectionParameters::GetDevicePairingKinds(WiFiDirectConfigurationMethod::PushButton)?;
        custom.PairWithProtectionLevelAndSettingsAsync(kinds, DevicePairingProtectionLevel::Default, &settings)?
    };
    pairing.await?.Status()
}

/// Removes the pairing. One that only this side remembers would block the next connection.
async fn forget(information: &DeviceInformation) {
    let unpair = async { information.Pairing()?.UnpairAsync()?.await?.Status() };
    if let Err(error) = unpair.await {
        tracing::debug!(%error, "the Wi-Fi Direct pairing was not removed");
    }
}

/// Recognises a ShareFlow sender by its vendor element.
fn read_candidate(device: &DeviceInformation) -> WinResult<Option<Candidate>> {
    let elements = WiFiDirectInformationElement::CreateFromDeviceInformation(device)?;
    for index in 0..elements.Size()? {
        let element = elements.GetAt(index)?;
        if bytes_of(&element.Oui()?)? != VENDOR || element.OuiType()? != ELEMENT_TYPE {
            continue;
        }
        let value = bytes_of(&element.Value()?)?;
        let Some((port, session)) = value.split_first_chunk::<2>() else { continue };
        return Ok(Some(Candidate {
            id: String::from_utf8_lossy(session).into_owned(),
            name: display_name(&device.Name()?.to_string_lossy()),
            os: OperatingSystem::Windows,
            kind: TransportKind::WifiDirect,
            endpoints: vec![device.Id()?.to_string_lossy(), u16::from_be_bytes(*port).to_string()],
        }));
    }
    Ok(None)
}

fn unavailable() -> Error {
    Error::new(ErrorCode::UnsupportedTransport, "Wi-Fi Direct could not be started on this computer. Connect both computers to the same Wi-Fi network instead.")
}
