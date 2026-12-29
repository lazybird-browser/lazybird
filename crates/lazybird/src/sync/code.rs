//! The sync code connects a machine: the server's URL, with the sync key after the `#`. A browser never sends that part
//! of a URL to a server. Everything secret derives from the key. The interface calls the whole code the sync key.

use std::fmt;

use anyhow::{Context as _, Result, bail};
use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD, Engine as _};
use chacha20poly1305::{
    KeyInit as _, XChaCha20Poly1305, XNonce,
    aead::{Aead as _, Payload},
};
use hkdf::Hkdf;
use hmac::{Hmac, Mac as _};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

const NONCE_LENGTH: usize = 24;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SyncCode {
    server: String,
    key: [u8; 32],
}

/// What the user can type to connect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Address {
    /// Only the URL of a server, which gets a new account.
    Server(String),
    /// The code of an account that exists.
    Code(SyncCode),
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the system has random numbers");
    bytes
}

impl Address {
    pub fn parse(text: &str) -> Result<Self> {
        let (server, key) = match text.trim().split_once('#') {
            Some((server, key)) => (server, Some(key)),
            None => (text.trim(), None),
        };
        let server = server.trim_end_matches('/');
        let server = if server.contains("://") {
            server.to_owned()
        } else {
            format!("https://{server}")
        };
        let host = server
            .strip_prefix("https://")
            .or_else(|| server.strip_prefix("http://"));
        if host.is_none_or(|host| host.is_empty() || host.contains(char::is_whitespace)) {
            bail!("Enter the URL of a server, such as https://sync.example.com");
        }
        let Some(key) = key.filter(|key| !key.is_empty()) else {
            return Ok(Self::Server(server));
        };
        let key = BASE64_URL_SAFE_NO_PAD
            .decode(key)
            .ok()
            .and_then(|key| key.try_into().ok())
            .context("This sync key is not complete. Copy all of it.")?;
        Ok(Self::Code(SyncCode { server, key }))
    }
}

impl SyncCode {
    pub fn generate(server: String) -> Self {
        Self {
            server,
            key: random_bytes(),
        }
    }

    pub fn server(&self) -> &str {
        &self.server
    }

    pub fn keys(&self) -> Keys {
        let derive = |purpose: &[u8]| {
            let mut key = [0; 32];
            Hkdf::<Sha256>::new(None, &self.key)
                .expand(purpose, &mut key)
                .expect("32 bytes are a valid length");
            key
        };
        Keys {
            token: BASE64_URL_SAFE_NO_PAD.encode(derive(b"lazybird-sync auth token")),
            encryption: derive(b"lazybird-sync encryption key"),
            ids: derive(b"lazybird-sync record IDs"),
        }
    }
}

impl fmt::Display for SyncCode {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "{}/#{}",
            self.server,
            BASE64_URL_SAFE_NO_PAD.encode(self.key)
        )
    }
}

impl From<SyncCode> for String {
    fn from(code: SyncCode) -> Self {
        code.to_string()
    }
}

impl TryFrom<String> for SyncCode {
    type Error = anyhow::Error;

    fn try_from(text: String) -> Result<Self> {
        match Address::parse(&text)? {
            Address::Code(code) => Ok(code),
            Address::Server(_) => bail!("the sync key is missing"),
        }
    }
}

/// The key must not get into the log.
impl fmt::Debug for SyncCode {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "SyncCode({})", self.server)
    }
}

pub struct Keys {
    /// The server knows the account by this token. It cannot get the other keys from it.
    pub token: String,
    encryption: [u8; 32],
    ids: [u8; 32],
}

impl Keys {
    /// Every machine finds the same ID for a page, and the server cannot find the page for an ID.
    pub fn page_id(&self, url: &str) -> String {
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&self.ids).expect("HMAC takes a key of any length");
        mac.update(url.as_bytes());
        BASE64_URL_SAFE_NO_PAD.encode(&mac.finalize().into_bytes()[..16])
    }

    /// `id` is part of what the encryption protects. So the server cannot give the data of one record as another's.
    pub fn encrypt(&self, id: &str, text: &[u8]) -> String {
        let nonce: [u8; NONCE_LENGTH] = random_bytes();
        let payload = Payload {
            msg: text,
            aad: id.as_bytes(),
        };
        let encrypted = XChaCha20Poly1305::new(&self.encryption.into())
            .encrypt(&XNonce::from(nonce), payload)
            .expect("the text is not too long");
        BASE64_STANDARD.encode([&nonce[..], &encrypted].concat())
    }

    pub fn decrypt(&self, id: &str, data: &str) -> Result<Vec<u8>> {
        let data = BASE64_STANDARD.decode(data)?;
        let (nonce, encrypted) = data
            .split_first_chunk::<NONCE_LENGTH>()
            .context("the data is too short")?;
        let payload = Payload {
            msg: encrypted,
            aad: id.as_bytes(),
        };
        XChaCha20Poly1305::new(&self.encryption.into())
            .decrypt(&XNonce::from(*nonce), payload)
            .ok()
            .context("the sync key does not open the data")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code() -> SyncCode {
        SyncCode::generate("https://sync.example.com".into())
    }

    #[test]
    fn a_sync_code_and_a_server_are_told_apart() {
        let code = code();
        assert_eq!(
            Address::parse(&format!(" {code}\n")).unwrap(),
            Address::Code(code.clone())
        );
        for (text, server) in [
            ("sync.example.com", "https://sync.example.com"),
            ("https://sync.example.com/", "https://sync.example.com"),
            ("http://nas.local:8765", "http://nas.local:8765"),
            ("https://example.com/sync/#", "https://example.com/sync"),
        ] {
            assert_eq!(
                Address::parse(text).unwrap(),
                Address::Server(server.into())
            );
        }
        let cut = &code.to_string()[..40];
        for text in ["", "two words", "ftp://example.com", cut] {
            assert!(Address::parse(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn only_the_same_key_and_id_open_the_data() {
        let keys = code().keys();
        let data = keys.encrypt("a", b"secret");
        assert_eq!(keys.decrypt("a", &data).unwrap(), b"secret");
        assert!(keys.decrypt("b", &data).is_err());
        assert!(code().keys().decrypt("a", &data).is_err());
        assert!(keys.decrypt("a", "AAAA").is_err());
        assert_ne!(data, keys.encrypt("a", b"secret"));
    }

    /// Other machines, and later versions of Lazybird, must derive the same keys.
    #[test]
    fn the_derived_keys_never_change() {
        let keys = SyncCode {
            server: "https://sync.example.com".into(),
            key: [7; 32],
        }
        .keys();
        assert_eq!(keys.token, "7onxVWZO6h6Ywb3DsFYzRZqtQ12EN58LP1Sn--XnlTI");
        assert_eq!(
            keys.page_id("https://example.com/"),
            "kA_GCbI7Ow5VNpYrcrWiPA"
        );
    }

    #[test]
    fn the_log_does_not_show_the_key() {
        assert_eq!(
            format!("{:?}", code()),
            "SyncCode(https://sync.example.com)"
        );
    }
}
