// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! TLS 1.3 settings: X25519MLKEM768 only, no resumption, no early data, no key log.
//!
//! With one group on offer there is nothing to fall back to: a peer without it gets a failed
//! handshake. [`require_hybrid`] still checks what was negotiated, so a later change to the
//! provider cannot weaken this silently.

use rustls::crypto::{aws_lc_rs as lc, CryptoProvider};
use rustls::{CommonState, NamedGroup};
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use device::*;

/// Exporter label for channel bindings; the context separates protocols.
const EXPORTER: &[u8] = b"EXPORTER-traceweave-channel-v2";

pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(CryptoProvider {
        cipher_suites: vec![
            lc::cipher_suite::TLS13_AES_256_GCM_SHA384,
            lc::cipher_suite::TLS13_CHACHA20_POLY1305_SHA256,
        ],
        kx_groups: vec![lc::kx_group::X25519MLKEM768],
        ..lc::default_provider()
    })
}

/// Fails unless the finished handshake used the approved hybrid group.
pub fn require_hybrid(connection: &CommonState) -> Result<(), rustls::Error> {
    match connection.negotiated_key_exchange_group().map(|group| group.name()) {
        Some(NamedGroup::X25519MLKEM768) => Ok(()),
        other => Err(rustls::Error::General(format!("key exchange group not allowed: {other:?}"))),
    }
}

/// A value both ends of this one connection share, and nobody in the middle can match.
pub fn channel_binding<D>(connection: &rustls::ConnectionCommon<D>, protocol: &[u8]) -> Result<[u8; 48], rustls::Error> {
    require_hybrid(connection)?;
    connection.export_keying_material([0u8; 48], EXPORTER, Some(protocol))
}

/// The two ends of a channel; each signs its own role, so a proof cannot be sent back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Role {
    Dialer = 1,
    Listener = 2,
}

impl Role {
    pub fn other(self) -> Self {
        match self {
            Self::Dialer => Self::Listener,
            Self::Listener => Self::Dialer,
        }
    }
}

/// What a device signs to prove, with its hybrid key, that it is at this end of this channel.
pub fn proof(role: Role, binding: &[u8; 48]) -> Vec<u8> {
    crate::encoding::Writer::new().u8(role as u8).raw(binding).finish()
}

/// A socket on which every operation ends at the deadline, however slowly the peer drips bytes.
#[derive(Debug)]
pub struct Timed {
    pub socket: TcpStream,
    pub deadline: Instant,
}

impl Timed {
    fn left(&self) -> std::io::Result<Duration> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() { Err(ErrorKind::TimedOut.into()) } else { Ok(left.max(Duration::from_millis(1))) }
    }
}

/// macOS answers EINVAL when an option is set on a socket that the peer has already reset.
fn ended(error: std::io::Error) -> std::io::Error {
    if error.kind() == ErrorKind::InvalidInput { ErrorKind::ConnectionReset.into() } else { error }
}

impl Read for Timed {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.socket.set_read_timeout(Some(self.left()?)).map_err(ended)?;
        self.socket.read(buffer)
    }
}

impl Write for Timed {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.socket.set_write_timeout(Some(self.left()?)).map_err(ended)?;
        self.socket.write(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.socket.flush()
    }
}

mod device {
    use super::*;
    use crate::encoding::{Reader, Writer};
    use crate::policy::{purpose, KeyUsage};
    use crate::sign::{PublicKey, SigningKey, MAX_COMPOSITE_SIGNATURE, MAX_PUBLIC_KEY};
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
    use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
    use rustls::{DigitallySignedStruct, DistinguishedName, Error, SignatureScheme};

    /// Private-use OID (UUID arc) of the extension that ties a TLS key to a device key.
    const EXTENSION: &[u64] = &[2, 25, 7_305_527_133_984_261_377];
    const EXTENSION_TEXT: &str = "2.25.7305527133984261377";
    const VERSION: u8 = 1;

    /// Decides whether a device, already proven to hold its key, may connect. Called for every
    /// handshake: resumption is off, so revocation takes effect on the next connection.
    pub trait PeerPolicy: std::fmt::Debug + Send + Sync {
        fn allow(&self, device: &PublicKey) -> Result<(), String>;
    }

    /// A fresh ML-DSA-65 TLS key, vouched for by the device's hybrid key. The device key never
    /// signs handshakes itself, so it can stay in a key store and has one kind of use.
    pub struct DeviceCertificate {
        certificate: CertificateDer<'static>,
        key: PrivateKeyDer<'static>,
    }

    impl DeviceCertificate {
        pub fn issue(device: &SigningKey) -> Result<Self, String> {
            let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ML_DSA_65).map_err(|error| format!("tls key: {error}"))?;
            let spki = rcgen::PublicKeyData::subject_public_key_info(&key);
            let signature = device
                .sign(purpose::TLS_CERTIFICATE, &spki)
                .map_err(|error| format!("tls certificate: {error}"))?;
            let content = Writer::new().u8(VERSION).field(device.public().encode()).field(&signature).finish();
            let mut params = rcgen::CertificateParams::default();
            params.distinguished_name = rcgen::DistinguishedName::new();
            params.custom_extensions.push(rcgen::CustomExtension::from_oid_content(EXTENSION, content));
            let certificate = params.self_signed(&key).map_err(|error| format!("tls certificate: {error}"))?;
            Ok(Self {
                certificate: certificate.der().clone(),
                key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
            })
        }
    }

    /// The device key a certificate proves. The caller must still have verified the handshake
    /// signature, which rustls does through [`Verifier`].
    pub fn device_key(certificate: &CertificateDer<'_>) -> Result<PublicKey, Error> {
        let encoding = || Error::InvalidCertificate(rustls::CertificateError::BadEncoding);
        let signature_error = || Error::InvalidCertificate(rustls::CertificateError::BadSignature);
        let (rest, parsed) = x509_parser::parse_x509_certificate(certificate).map_err(|_| encoding())?;
        if !rest.is_empty() {
            return Err(encoding());
        }
        let mut found = parsed.extensions().iter().filter(|extension| extension.oid.to_id_string() == EXTENSION_TEXT);
        let (Some(extension), None) = (found.next(), found.next()) else {
            return Err(encoding());
        };
        let mut reader = Reader::new(extension.value, "device certificate");
        if reader.u8().map_err(|_| encoding())? != VERSION {
            return Err(encoding());
        }
        let device = reader.field(MAX_PUBLIC_KEY).map_err(|_| encoding())?;
        let signature = reader.field(MAX_COMPOSITE_SIGNATURE).map_err(|_| encoding())?;
        reader.finish().map_err(|_| encoding())?;
        let device = PublicKey::decode_for(device, KeyUsage::Device).map_err(|_| encoding())?;
        device
            .verify(purpose::TLS_CERTIFICATE, parsed.tbs_certificate.subject_pki.raw, signature)
            .map_err(|_| signature_error())?;
        Ok(device)
    }

    #[derive(Debug)]
    struct Verifier {
        policy: Arc<dyn PeerPolicy>,
        provider: Arc<CryptoProvider>,
    }

    impl Verifier {
        fn check(&self, certificate: &CertificateDer<'_>, others: &[CertificateDer<'_>]) -> Result<(), Error> {
            if !others.is_empty() {
                return Err(Error::InvalidCertificate(rustls::CertificateError::BadEncoding));
            }
            self.policy.allow(&device_key(certificate)?).map_err(Error::General)
        }

        fn handshake(&self, message: &[u8], certificate: &CertificateDer<'_>, signed: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
            if signed.scheme != SignatureScheme::ML_DSA_65 {
                return Err(Error::General("handshake signature scheme not allowed".to_string()));
            }
            rustls::crypto::verify_tls13_signature(
                message,
                certificate,
                signed,
                &self.provider.signature_verification_algorithms,
            )
        }
    }

    fn no_tls12() -> Error {
        Error::General("TLS 1.2 is not allowed".to_string())
    }

    impl ServerCertVerifier for Verifier {
        fn verify_server_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            intermediates: &[CertificateDer<'_>],
            _: &ServerName<'_>,
            _: &[u8],
            _: UnixTime,
        ) -> Result<ServerCertVerified, Error> {
            self.check(end_entity, intermediates).map(|()| ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
            Err(no_tls12())
        }
        fn verify_tls13_signature(&self, message: &[u8], certificate: &CertificateDer<'_>, signed: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
            self.handshake(message, certificate, signed)
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            vec![SignatureScheme::ML_DSA_65]
        }
    }

    impl ClientCertVerifier for Verifier {
        fn root_hint_subjects(&self) -> &[DistinguishedName] {
            &[]
        }
        fn verify_client_cert(&self, end_entity: &CertificateDer<'_>, intermediates: &[CertificateDer<'_>], _: UnixTime) -> Result<ClientCertVerified, Error> {
            self.check(end_entity, intermediates).map(|()| ClientCertVerified::assertion())
        }
        fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
            Err(no_tls12())
        }
        fn verify_tls13_signature(&self, message: &[u8], certificate: &CertificateDer<'_>, signed: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
            self.handshake(message, certificate, signed)
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            vec![SignatureScheme::ML_DSA_65]
        }
    }

    /// Server settings with a mandatory client certificate.
    pub fn server_config(device: &SigningKey, policy: Arc<dyn PeerPolicy>) -> Result<Arc<rustls::ServerConfig>, String> {
        let own = DeviceCertificate::issue(device)?;
        let provider = provider();
        let verifier = Arc::new(Verifier { policy, provider: provider.clone() });
        let mut config = rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|error| format!("tls versions: {error}"))?
            .with_client_cert_verifier(verifier)
            .with_single_cert(vec![own.certificate], own.key)
            .map_err(|error| format!("tls server: {error}"))?;
        config.send_tls13_tickets = 0;
        config.session_storage = Arc::new(rustls::server::NoServerSessionStorage {});
        Ok(Arc::new(config))
    }

    pub fn client_config(device: &SigningKey, policy: Arc<dyn PeerPolicy>) -> Result<Arc<rustls::ClientConfig>, String> {
        let own = DeviceCertificate::issue(device)?;
        let provider = provider();
        let verifier = Arc::new(Verifier { policy, provider: provider.clone() });
        let mut config = rustls::ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|error| format!("tls versions: {error}"))?
            // Self-signed certificates: trust comes from the device key and the peer policy.
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_client_auth_cert(vec![own.certificate], own.key)
            .map_err(|error| format!("tls client: {error}"))?;
        config.resumption = rustls::client::Resumption::disabled();
        config.enable_sni = false;
        Ok(Arc::new(config))
    }
}
