//! The server's self-signed certificate. Clients pin its SHA-256 fingerprint
//! when they pair (trust on first use), so it must outlive restarts: the
//! application keeps [`Identity::encode`] in its secure store.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use sha2::{Digest, Sha256};

#[derive(Debug)]
pub struct IdentityError(pub String);

impl std::fmt::Display for IdentityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for IdentityError {}

/// A certificate and its PKCS#8 private key, both DER.
#[derive(Clone)]
pub struct Identity {
    pub(crate) cert: Vec<u8>,
    pub(crate) key: Vec<u8>,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the key.
        f.debug_struct("Identity")
            .field("fingerprint", &self.fingerprint())
            .finish()
    }
}

impl Identity {
    /// A new ECDSA P-256 certificate for `name`.
    pub fn generate(name: &str) -> Result<Self, IdentityError> {
        let err = |e: rcgen::Error| IdentityError(e.to_string());
        let key = rcgen::KeyPair::generate().map_err(err)?;
        let mut params =
            rcgen::CertificateParams::new(vec!["kairo.local".to_owned()]).map_err(err)?;
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, format!("Kairo – {name}"));
        let cert = params.self_signed(&key).map_err(err)?;
        Ok(Self {
            cert: cert.der().to_vec(),
            key: key.serialize_der(),
        })
    }

    /// `<cert>.<key>`, each base64: what the application stores.
    pub fn encode(&self) -> String {
        format!(
            "{}.{}",
            STANDARD.encode(&self.cert),
            STANDARD.encode(&self.key)
        )
    }

    pub fn decode(text: &str) -> Option<Self> {
        let (cert, key) = text.split_once('.')?;
        Some(Self {
            cert: STANDARD.decode(cert).ok()?,
            key: STANDARD.decode(key).ok()?,
        })
    }

    /// SHA-256 of the certificate, `AB:CD:…` uppercase: the form Node's
    /// `getPeerCertificate().fingerprint256` gives, so clients compare as is.
    pub fn fingerprint(&self) -> String {
        Sha256::digest(&self.cert)
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(":")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_identity_survives_encoding_and_keeps_its_fingerprint() {
        let identity = Identity::generate("Booth Mac").unwrap();
        let back = Identity::decode(&identity.encode()).unwrap();
        assert_eq!(back.fingerprint(), identity.fingerprint());
        assert_eq!(identity.fingerprint().len(), 32 * 3 - 1);
        assert!(Identity::decode("not an identity").is_none());
    }
}
