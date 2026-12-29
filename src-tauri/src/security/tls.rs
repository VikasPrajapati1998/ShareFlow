//! TLS 1.3 over any byte stream, with a key exchange that also resists quantum computers.
//!
//! The sender's certificate is self-signed and new for every session, so TLS by itself only
//! gives secrecy against passive listeners. The caller must bind the returned channel
//! binding value into the pairing or resume proof (`security::pairing`), which is what
//! authenticates the connection.

use std::sync::Arc;
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{aws_lc_rs, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, ServerConfig, SignatureScheme};
use tokio::time::timeout;
use tokio_rustls::{TlsAcceptor, TlsConnector};

use crate::error::{Error, ErrorCode, Result};
use crate::networking::transport::BoxedStream;

/// A value unique to one TLS connection, which both ends can compute and nobody can choose.
pub type ChannelBinding = [u8; 32];

const EXPORTER_LABEL: &[u8] = b"EXPORTER-shareflow-channel-binding-v1";
const SERVER_NAME: &str = "shareflow.invalid";
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(8);

/// The sender's TLS identity for one session.
#[derive(Clone)]
pub struct TlsIdentity(TlsAcceptor);

impl TlsIdentity {
    /// Creates a new key pair and certificate that exist only in memory.
    pub fn generate() -> Result<Self> {
        let certified = rcgen::generate_simple_self_signed(vec![SERVER_NAME.to_owned()])
            .map_err(|e| Error::from(ErrorCode::Internal).caused_by(e))?;
        let key = PrivatePkcs8KeyDer::from(certified.signing_key.serialize_der());
        let config = ServerConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .and_then(|b| {
                b.with_no_client_auth()
                    .with_single_cert(vec![certified.cert.der().clone()], key.into())
            })
            .map_err(|e| Error::from(ErrorCode::Internal).caused_by(e))?;
        Ok(Self(TlsAcceptor::from(Arc::new(config))))
    }

    /// Performs the server side of the handshake.
    pub async fn accept(&self, stream: BoxedStream) -> Result<(BoxedStream, ChannelBinding)> {
        let tls = timeout(HANDSHAKE_TIMEOUT, self.0.accept(stream))
            .await
            .map_err(|_| ErrorCode::Interrupted)?
            .map_err(handshake_error)?;
        let mut binding = ChannelBinding::default();
        tls.get_ref()
            .1
            .export_keying_material(&mut binding, EXPORTER_LABEL, None)
            .map_err(|e| Error::from(ErrorCode::Internal).caused_by(e))?;
        Ok((Box::new(tls), binding))
    }
}

/// Performs the client side of the handshake.
pub async fn connect(stream: BoxedStream) -> Result<(BoxedStream, ChannelBinding)> {
    let config = ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| Error::from(ErrorCode::Internal).caused_by(e))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(DeferredVerifier(provider())))
        .with_no_client_auth();
    let name = ServerName::try_from(SERVER_NAME)
        .map_err(|e| Error::from(ErrorCode::Internal).caused_by(e))?;
    let tls = timeout(HANDSHAKE_TIMEOUT, TlsConnector::from(Arc::new(config)).connect(name, stream))
        .await
        .map_err(|_| ErrorCode::Interrupted)?
        .map_err(handshake_error)?;
    let mut binding = ChannelBinding::default();
    tls.get_ref()
        .1
        .export_keying_material(&mut binding, EXPORTER_LABEL, None)
        .map_err(|e| Error::from(ErrorCode::Internal).caused_by(e))?;
    Ok((Box::new(tls), binding))
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(aws_lc_rs::default_provider())
}

fn handshake_error(error: std::io::Error) -> Error {
    Error::from(ErrorCode::Interrupted).caused_by(error)
}

/// Accepts any certificate, because identity is proven right after the handshake by the
/// pairing step that covers the channel binding. The handshake signature is still checked.
#[derive(Debug)]
struct DeferredVerifier(Arc<CryptoProvider>);

impl ServerCertVerifier for DeferredVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 is not offered".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}
