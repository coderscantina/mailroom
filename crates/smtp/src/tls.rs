//! TLS for a listener: the mode, the acceptor from a PEM certificate and key, and the
//! self-signed certificate a server makes when it is given none.

use std::fmt;
use std::io;
use std::sync::Arc;

use rustls::ServerConfig;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
pub use tokio_rustls::TlsAcceptor;

/// How a listener encrypts its sessions.
#[derive(Clone, Default)]
pub enum Tls {
    /// Plain text only.
    #[default]
    None,
    /// Sessions start in plain text and may upgrade with STARTTLS.
    StartTls(TlsAcceptor),
    /// Every connection starts with the TLS handshake, as on port 465.
    Implicit(TlsAcceptor),
}

impl fmt::Debug for Tls {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::None => "None",
            Self::StartTls(_) => "StartTls",
            Self::Implicit(_) => "Implicit",
        })
    }
}

/// An acceptor for a PEM certificate chain and its PEM private key. The errors name what is
/// wrong and never quote the key.
pub fn acceptor(cert_pem: &[u8], key_pem: &[u8]) -> io::Result<TlsAcceptor> {
    let invalid = |message: String| io::Error::new(io::ErrorKind::InvalidData, message);
    let certs = CertificateDer::pem_slice_iter(cert_pem)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| invalid(format!("the certificate is not PEM: {error}")))?;
    if certs.is_empty() {
        return Err(invalid("the certificate file holds no certificate".into()));
    }
    let key = PrivateKeyDer::from_pem_slice(key_pem)
        .map_err(|error| invalid(format!("the key is not a PEM private key: {error}")))?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|builder| builder.with_no_client_auth().with_single_cert(certs, key))
        .map_err(|error| invalid(format!("the certificate and key do not fit: {error}")))?;
    Ok(TlsAcceptor::from(Arc::new(config)))
}

/// A new self-signed certificate and its private key, both PEM.
pub struct SelfSigned {
    pub cert_pem: String,
    pub key_pem: String,
}

/// Makes a self-signed certificate for `names`, which are DNS names or IP addresses.
pub fn self_signed(names: &[&str]) -> io::Result<SelfSigned> {
    let names = names
        .iter()
        .map(|name| (*name).to_owned())
        .collect::<Vec<_>>();
    let made = rcgen::generate_simple_self_signed(names).map_err(io::Error::other)?;
    Ok(SelfSigned {
        cert_pem: made.cert.pem(),
        key_pem: made.signing_key.serialize_pem(),
    })
}
