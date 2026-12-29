//! Chooses between the connection methods according to what works on this computer.

use std::sync::Arc;

use tokio::sync::mpsc;

use crate::error::{ErrorCode, Result};
use crate::model::{TransportKind, TransportPreference, TransportStatus};
use crate::networking::bluetooth::BluetoothTransport;
use crate::networking::transport::{Advertisement, BoxedStream, Candidate, Incoming, Listening, Transport};
use crate::networking::wifi::LanTransport;
use crate::networking::wifi_direct::WifiDirectTransport;
use crate::transfer::session::SessionView;

/// All connection methods, in the preferred order.
#[derive(Clone)]
pub struct TransportManager(Vec<Arc<dyn Transport>>);

impl Default for TransportManager {
    fn default() -> Self {
        Self(vec![
            Arc::new(LanTransport::default()),
            Arc::new(WifiDirectTransport),
            Arc::new(BluetoothTransport),
        ])
    }
}

/// The active listeners of a send session.
pub struct Listeners(Vec<(TransportKind, Box<dyn Listening>)>);

impl Listeners {
    /// Which methods are listening.
    pub fn kinds(&self) -> Vec<TransportKind> {
        self.0.iter().map(|(kind, _)| *kind).collect()
    }

    /// Addresses for manual entry.
    pub fn addresses(&self) -> Vec<String> {
        self.0.iter().flat_map(|(_, l)| l.addresses()).collect()
    }
}

impl TransportManager {
    /// Uses the given methods in the given order.
    pub fn new(transports: Vec<Arc<dyn Transport>>) -> Self {
        Self(transports)
    }

    /// The state of every method.
    pub async fn statuses(&self) -> Vec<TransportStatus> {
        futures_util::future::join_all(self.0.iter().map(|t| t.status())).await
    }

    /// Methods to use now, best first. The local network always remains as a fallback.
    async fn usable(&self, preference: TransportPreference, view: &SessionView) -> Vec<Arc<dyn Transport>> {
        let statuses = self.statuses().await;
        let available = |kind| statuses.iter().any(|s| s.kind == kind && s.available);
        let wanted = match preference {
            TransportPreference::Auto if available(TransportKind::Lan) => vec![TransportKind::Lan, TransportKind::Bluetooth],
            // Wi-Fi Direct takes over the Wi-Fi adapter, so it is only automatic without a network.
            TransportPreference::Auto => vec![TransportKind::WifiDirect, TransportKind::Bluetooth],
            TransportPreference::Lan => vec![TransportKind::Lan],
            TransportPreference::WifiDirect => vec![TransportKind::WifiDirect, TransportKind::Lan],
            TransportPreference::Bluetooth => vec![TransportKind::Bluetooth, TransportKind::Lan],
        };
        if preference != TransportPreference::Auto && !available(wanted[0]) {
            if let Some(status) = statuses.iter().find(|s| s.kind == wanted[0]) {
                let fallback = if wanted.len() > 1 { " Using the local network instead." } else { "" };
                view.notice(format!("{}{fallback}", status.detail));
            }
        }
        wanted
            .into_iter()
            .filter(|kind| available(*kind))
            .filter_map(|kind| self.0.iter().find(|t| t.kind() == kind).cloned())
            .collect()
    }

    /// Listens on every usable method. Succeeds if at least one works.
    pub async fn listen(
        &self,
        preference: TransportPreference,
        advertisement: &Advertisement,
        incoming: mpsc::Sender<Incoming>,
        view: &SessionView,
    ) -> Result<Listeners> {
        let mut listeners = Vec::new();
        let mut failures = Vec::new();
        for transport in self.usable(preference, view).await {
            match transport.listen(advertisement, incoming.clone()).await {
                Ok(listening) => {
                    if let Some(notice) = listening.notice() {
                        view.notice(notice);
                    }
                    listeners.push((transport.kind(), listening));
                }
                Err(error) => {
                    tracing::warn!(?error, kind = ?transport.kind(), "cannot listen");
                    failures.push(error);
                }
            }
        }
        if listeners.is_empty() {
            // Someone who did not choose a method only needs to know that there is no network.
            let chosen = failures.pop().filter(|_| preference != TransportPreference::Auto);
            return Err(chosen.unwrap_or_else(|| ErrorCode::NetworkUnavailable.into()));
        }
        for failure in failures {
            view.notice(failure.message);
        }
        Ok(Listeners(listeners))
    }

    /// Searches one method after the other and stops at the first that finds a sender.
    pub async fn discover(&self, preference: TransportPreference, view: &SessionView) -> Result<Vec<Candidate>> {
        let usable = self.usable(preference, view).await;
        if usable.is_empty() {
            return Err(ErrorCode::NetworkUnavailable.into());
        }
        for transport in usable {
            match transport.discover().await {
                Ok(found) if !found.is_empty() => return Ok(found),
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(?error, kind = ?transport.kind(), "search failed");
                    view.notice(error.message);
                }
            }
        }
        Err(ErrorCode::SenderNotFound.into())
    }

    /// Looks for a known sender at a possibly new address.
    pub async fn find_again(&self, known: &Candidate) -> Option<Candidate> {
        let transport = self.0.iter().find(|t| t.kind() == known.kind)?;
        transport.discover().await.ok()?.into_iter().find(|c| c.id == known.id)
    }

    /// Finds the same sender on the local network after another method failed to connect.
    pub async fn local_route(&self, known: &Candidate) -> Option<Candidate> {
        if known.kind == TransportKind::Lan {
            return None;
        }
        let lan = self.0.iter().find(|t| t.kind() == TransportKind::Lan)?;
        lan.discover().await.ok()?.into_iter().find(|c| c.id == known.id)
    }

    /// Connects with the method that found the candidate.
    pub async fn connect(&self, candidate: &Candidate) -> Result<BoxedStream> {
        let transport = self.0.iter().find(|t| t.kind() == candidate.kind).ok_or(ErrorCode::UnsupportedTransport)?;
        transport.connect(candidate).await
    }
}
