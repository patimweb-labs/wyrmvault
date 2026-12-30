//! What leaves the device: the vault in a second, sealed cover. Its key is in
//! the code that only the devices know, never on the server. So nobody there can
//! even begin to guess the master password.
mod account;
#[cfg(feature = "client")]
mod client;
mod folder;
pub use account::{Account, invitation, name_of, pass_of, tidy_name};
#[cfg(feature = "client")]
pub use client::{Client, Remote, Right};
pub use folder::{Common, Offer};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as BASE64;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};
use wyrmvault_core::Error;
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, Error>;
const MAGIC: &[u8; 4] = b"WVS1";
/// The size shows only this roughly how much is inside.
const STEP: usize = 16 << 10;

/// The address of the server and the secret of one vault on it.
#[derive(Clone, PartialEq, Eq)]
pub struct Link {
    /// Such as `https://tresor.example.org`, without a slash at the end.
    server: String,
    secret: Zeroizing<[u8; 32]>,
}
fn check(secret: &[u8]) -> [u8; 3] {
    let sum = Sha256::new_with_prefix(b"wyrmvault code")
        .chain_update(secret)
        .finalize();
    [sum[0], sum[1], sum[2]]
}
/// Only with encryption, except on the same computer.
pub fn address(typed: &str) -> Result<String> {
    let typed = typed.trim().trim_end_matches('/');
    let full = match typed.contains("://") {
        true => typed.to_owned(),
        false => format!("https://{typed}"),
    };
    let (kind, rest) = full.split_once("://").ok_or(Error::Address)?;
    let host = rest.split('/').next().unwrap_or_default();
    let odd = |c: char| !c.is_ascii() || c.is_ascii_control() || " @?#\\\"<>%".contains(c);
    if host.is_empty() || rest.contains(odd) {
        return Err(Error::Address);
    }
    let name = match host.strip_prefix('[') {
        Some(h) => h.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    let here = ["localhost", "127.0.0.1", "::1"].contains(&name);
    match kind.to_ascii_lowercase().as_str() {
        "https" => Ok(format!("https://{rest}")),
        "http" if here => Ok(format!("http://{rest}")),
        _ => Err(Error::Address),
    }
}
impl Link {
    /// For a vault that is not on a server yet.
    pub fn new(server: &str) -> Result<Self> {
        let server = address(server)?;
        let mut secret = Zeroizing::new([0; 32]);
        getrandom::fill(&mut *secret).map_err(|_| Error::Library)?;
        Ok(Self { server, secret })
    }
    /// It is also the address of the page. Browsers keep what is behind the `#`
    /// to themselves.
    pub fn code(&self) -> Zeroizing<String> {
        let mut all = Zeroizing::new(self.secret.to_vec());
        all.extend(check(&*self.secret));
        let text = Zeroizing::new(BASE64.encode(&*all));
        format!("{}/#1.{}", self.server, *text).into()
    }
    pub fn parse(code: &str) -> Result<Self> {
        let code: Zeroizing<String> = code.split_whitespace().collect::<String>().into();
        let (server, secret) = code.split_once("/#1.").ok_or(Error::Code)?;
        let all = Zeroizing::new(BASE64.decode(secret).map_err(|_| Error::Code)?);
        if all.len() != 35 || all[32..] != check(&all[..32]) {
            return Err(Error::Code);
        }
        Self::from_secret(server, &all[..32]).map_err(|_| Error::Code)
    }
    fn from_secret(server: &str, from: &[u8]) -> Result<Self> {
        let mut secret = Zeroizing::new([0; 32]);
        secret.copy_from_slice(from);
        Ok(Self {
            server: address(server)?,
            secret,
        })
    }
    pub fn server(&self) -> &str {
        &self.server
    }
    fn derive<const N: usize>(&self, what: &str) -> Zeroizing<[u8; N]> {
        let mut out = Zeroizing::new([0; N]);
        hkdf::Hkdf::<Sha256>::new(Some(b"wyrmvault sync 1"), &*self.secret)
            .expand(what.as_bytes(), &mut *out)
            .expect("short enough");
        out
    }
    /// Where the vault lies on the server.
    pub fn id(&self) -> String {
        hex::encode(*self.derive::<16>("id"))
    }
    /// Shows the server that we may read and write it.
    pub fn token(&self) -> Zeroizing<String> {
        hex::encode(*self.derive::<32>("token")).into()
    }
    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new((&*self.derive::<32>("cover")).into())
    }
    /// What must not be exchanged: the vault and the number of its version.
    fn head(&self, n: u64) -> Vec<u8> {
        let mut head = MAGIC.to_vec();
        head.extend(n.to_be_bytes());
        head.extend(self.id().as_bytes());
        head
    }
    pub fn seal(&self, n: u64, vault: &[u8]) -> Result<Vec<u8>> {
        let mut plain = Vec::with_capacity((vault.len() + 8).next_multiple_of(STEP));
        plain.extend((vault.len() as u64).to_be_bytes());
        plain.extend(vault);
        plain.resize(plain.len().next_multiple_of(STEP), 0);
        let mut nonce = [0; 24];
        getrandom::fill(&mut nonce).map_err(|_| Error::Library)?;
        let head = self.head(n);
        let load = Payload {
            msg: &plain,
            aad: &head,
        };
        let sealed = self.cipher().encrypt(XNonce::from_slice(&nonce), load);
        let mut out = head[..12].to_vec();
        out.extend(nonce);
        out.extend(sealed.map_err(|_| Error::Library)?);
        Ok(out)
    }
    /// `n` is what the server calls it. It cannot pass off an old one as new.
    pub fn open(&self, n: u64, cover: &[u8]) -> Result<Vec<u8>> {
        let head = self.head(n);
        if cover.len() < 36 || cover[..12] != head[..12] {
            return Err(Error::Forged);
        }
        let load = Payload {
            msg: &cover[36..],
            aad: &head,
        };
        let plain = self
            .cipher()
            .decrypt(XNonce::from_slice(&cover[12..36]), load);
        let plain = plain.map_err(|_| Error::Forged)?;
        let len = plain.get(..8).ok_or(Error::Forged)?;
        let len = u64::from_be_bytes(len.try_into().unwrap()) as usize;
        let end = len.checked_add(8).ok_or(Error::Forged)?;
        Ok(plain.get(8..end).ok_or(Error::Forged)?.to_vec())
    }
}
/// The server names versions `"12-ab34…"`: a number that grows and a part of the
/// checksum.
pub fn number(etag: &str) -> Result<u64> {
    let etag = etag.trim_start_matches("W/").trim_matches('"');
    let n = etag.split('-').next().and_then(|n| n.parse().ok());
    n.ok_or(Error::Server)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codes_survive_copying() {
        let l = Link::new("tresor.example.org/").unwrap();
        let code = l.code();
        assert!(code.starts_with("https://tresor.example.org/#1."));
        assert!(Link::parse(&format!(" {} \n", *code)) == Ok(l.clone()));
        let (a, b) = code.split_at(40);
        assert!(Link::parse(&format!("{a}\n{b}")) == Ok(l));
        let last = code.chars().last().unwrap();
        let other = if last == 'A' { 'B' } else { 'A' };
        for wrong in [
            code[..code.len() - 1].to_owned() + &other.to_string(),
            code[..code.len() - 1].into(),
            code.replace("https", "http"),
            code.replace("#1.", "#2."),
            String::new(),
        ] {
            assert!(Link::parse(&wrong).err() == Some(Error::Code), "{wrong}");
        }
    }
    #[test]
    fn only_encrypted_addresses() {
        let good = [
            ("https://a.example:8443/x/", "https://a.example:8443/x"),
            ("http://localhost:8080", "http://localhost:8080"),
            ("http://[::1]:80", "http://[::1]:80"),
        ];
        for (typed, want) in good {
            assert_eq!(address(typed).as_deref(), Ok(want));
        }
        for bad in [
            "",
            "http://a.example",
            "http://localhost.example",
            "http://localhost@a.example",
            "ftp://a",
            "https://a b",
            "https://a/?x",
        ] {
            assert_eq!(address(bad), Err(Error::Address), "{bad}");
        }
    }
    #[test]
    fn covers_belong_to_one_vault_and_version() {
        let (a, b) = (Link::new("a").unwrap(), Link::new("a").unwrap());
        assert_ne!((a.id(), a.token()), (b.id(), b.token()));
        let c = a.seal(7, b"MARKE").unwrap();
        assert_eq!(a.open(7, &c).as_deref(), Ok(&b"MARKE"[..]));
        assert_eq!(a.open(8, &c), Err(Error::Forged));
        assert_eq!(b.open(7, &c), Err(Error::Forged));
        assert!(!c.windows(5).any(|w| w == b"MARKE"));
        assert_ne!(c, a.seal(7, b"MARKE").unwrap());
        for i in [0, 11, 12, 40, c.len() - 1] {
            let mut d = c.clone();
            d[i] ^= 1;
            assert_eq!(a.open(7, &d), Err(Error::Forged), "{i}");
        }
        // The number in front raised as well.
        let mut d = c.clone();
        d[11] = 8;
        assert_eq!(a.open(8, &d), Err(Error::Forged));
        assert_eq!(a.open(7, &c[..20]), Err(Error::Forged));
        // One password more does not show.
        assert_eq!(c.len(), a.seal(8, &[1; 3000]).unwrap().len());
    }
    #[test]
    fn numbers_of_versions() {
        assert_eq!(number("\"12-ab\""), Ok(12));
        assert_eq!(number("W/\"3-x\""), Ok(3));
        assert_eq!(number("\"x\""), Err(Error::Server));
    }
}
