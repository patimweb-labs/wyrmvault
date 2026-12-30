//! Signing in without a password. The browser only passes on what the page asks
//! for. Which site it is comes from the browser itself, and everything that is
//! signed is put together here. The fields are those of KeePassXC, so both can
//! work with them.
use crate::entries::{Draft, Item};
use crate::store::{Error, Result, Vault};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as URL;
use keepass::db::{EntryId, Times};
use p256::SecretKey;
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use p256::elliptic_curve::sec1::ToSec1Point;
use p256::pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey, LineEnding};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

pub(crate) const PREFIX: &str = "KPEX_PASSKEY";
/// More addresses of an entry, as KeePassXC writes them: with `_1` and so on.
pub(crate) const URLS: &str = "KP2A_URL";
const USER: &str = "KPEX_PASSKEY_USERNAME";
const ID: &str = "KPEX_PASSKEY_CREDENTIAL_ID";
const KEY: &str = "KPEX_PASSKEY_PRIVATE_KEY_PEM";
const SITE: &str = "KPEX_PASSKEY_RELYING_PARTY";
const HANDLE: &str = "KPEX_PASSKEY_USER_HANDLE";
const COPIED: [&str; 2] = ["KPEX_PASSKEY_FLAG_BE", "KPEX_PASSKEY_FLAG_BS"];

#[derive(Clone, PartialEq, Eq)]
pub struct Passkey {
    /// Such as `example.org`.
    pub site: String,
    pub user: String,
    /// Both in base64url without padding.
    pub id: String,
    pub handle: String,
    /// PKCS 8 as PEM.
    pub key: Zeroizing<String>,
}
impl Vault {
    /// The passkey of an entry, if there is one.
    pub fn passkey(&self, entry: Uuid) -> Option<Passkey> {
        let e = self.db.entry(EntryId::from_uuid(entry))?;
        let get = |f: &str| {
            e.get(f)
                .unwrap_or_default()
                .trim_end_matches('=')
                .to_owned()
        };
        let p = Passkey {
            site: get(SITE),
            user: e.get(USER).unwrap_or_default().into(),
            id: get(ID),
            handle: get(HANDLE),
            key: e.get(KEY)?.to_owned().into(),
        };
        (!p.site.is_empty() && !p.id.is_empty()).then_some(p)
    }
    /// All for one site, not those in the bin.
    pub fn passkeys(&self, site: &str) -> Vec<(Uuid, Passkey)> {
        let all = self.items().into_iter().filter(|i| !i.binned);
        all.filter_map(|i| Some((i.id, self.passkey(i.id)?)))
            .filter(|p| p.1.site == site)
            .collect()
    }
    /// Which entries fit to what a page asks for, and whether a new one is not
    /// wanted because it is here already.
    pub fn fitting(&self, w: &Wish, site: &str) -> (bool, Vec<Item>) {
        let here = |p: &Passkey| w.ids.contains(&p.id);
        let new = w.user.is_some();
        let known = new && self.passkeys(site).iter().any(|p| here(&p.1));
        let mut all = self.items();
        all.retain(|i| match (i.binned, self.passkey(i.id)) {
            (true, _) => false,
            (_, None) => new && !known && host(&i.url).is_some_and(|h| within(&h, site)),
            (_, Some(p)) => !new && p.site == site && (w.ids.is_empty() || here(&p)),
        });
        (known, all)
    }
    /// Logins for a page: first those of exactly this host, then those of the
    /// same owner. `a.github.io` and `b.github.io` are not.
    pub fn logins(&self, origin: &str) -> Vec<Item> {
        let Some(h) = host(origin).filter(|_| origin.starts_with("https://")) else {
            return vec![];
        };
        let owner = |h: &str| psl::domain_str(h).map(str::to_owned);
        let mut all: Vec<_> = self.items().into_iter().filter(|i| !i.binned).collect();
        let hosts = |i: &Item| -> Vec<String> {
            let e = self.db.entry(EntryId::from_uuid(i.id));
            let more = e.iter().flat_map(|e| e.fields.iter());
            let more = more
                .filter(|f| f.0.starts_with(URLS))
                .map(|f| f.1.get().as_str());
            std::iter::once(i.url.as_str())
                .chain(more)
                .filter_map(host)
                .collect()
        };
        let own = owner(&h);
        let near = |o: &String| *o == h || own.is_some() && owner(o) == own;
        all.retain(|i| hosts(i).iter().any(near));
        all.sort_by_cached_key(|i| !hosts(i).contains(&h));
        all
    }
    /// Into an entry that has none, or into a new one.
    pub fn add_passkey(&mut self, entry: Option<Uuid>, p: &Passkey) -> Result<Uuid> {
        self.may_write()?;
        let id = match entry {
            Some(e) if self.passkey(e).is_some() => return Err(Error::Exists),
            Some(e) => {
                self.draft(e)?;
                self.keep_state(e);
                e
            }
            None => self.add(&Draft {
                title: p.site.clone(),
                user: p.user.clone(),
                url: format!("https://{}", p.site),
                group: self.root(),
                ..Default::default()
            })?,
        };
        let mut e = self
            .db
            .entry_mut(EntryId::from_uuid(id))
            .ok_or(Error::Gone)?;
        e.set_unprotected(USER, p.user.as_str());
        e.set_unprotected(SITE, p.site.as_str());
        e.set_protected(ID, p.id.as_str());
        e.set_protected(HANDLE, p.handle.as_str());
        e.set_protected(KEY, p.key.as_str());
        COPIED.iter().for_each(|f| e.set_unprotected(*f, "1"));
        e.times.last_modification = Some(Times::now());
        self.rev += 1;
        Ok(id)
    }
}
/// Also of addresses that were typed without `https://`.
pub(crate) fn host(url: &str) -> Option<String> {
    let full = match url.contains("://") {
        true => url.to_owned(),
        false => format!("https://{url}"),
    };
    let u = url::Url::parse(full.trim()).ok()?;
    (u.scheme() == "https" || u.scheme() == "http").then_some(())?;
    u.host_str().map(str::to_owned)
}
fn within(host: &str, site: &str) -> bool {
    host.strip_suffix(site)
        .is_some_and(|r| r.is_empty() || r.ends_with('.'))
}
/// The user is there and has typed the password. The key can be on more than
/// one device, and it is.
const FLAGS: u8 = 0b0001_1101;
const NEW: u8 = 0b0100_0000;

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Wish {
    /// For which site, as the page says.
    pub site: Option<String>,
    pub challenge: String,
    /// With somebody to make a new one for.
    pub user: Option<User>,
    /// New: those must not be there yet. Otherwise: only one of these.
    #[serde(default)]
    pub ids: Vec<String>,
}
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct User {
    pub id: String,
    pub name: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proof {
    id: String,
    client_data: String,
    auth_data: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    attestation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    public_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    signature: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    user_handle: Option<String>,
}
impl Wish {
    /// Only for the site that asks or a domain it belongs to, but never for all
    /// of `.org`.
    pub fn site(&self, origin: &str) -> Option<String> {
        let u = url::Url::parse(origin).ok()?;
        let host = u.domain()?.to_owned();
        let Some(site) = &self.site else {
            return Some(host);
        };
        let site = url::Host::parse(site).ok()?;
        let url::Host::Domain(site) = site else {
            return None;
        };
        let own = psl::domain(site.as_bytes()).is_some();
        (host == site || within(&host, &site) && own).then_some(site)
    }
    pub fn fine(&self) -> bool {
        let data = |s: &str, most| URL.decode(s).is_ok_and(|d| (1..=most).contains(&d.len()));
        data(&self.challenge, 1024)
            && self.ids.iter().all(|i| data(i, 1023))
            && self
                .user
                .as_ref()
                .is_none_or(|u| data(&u.id, 64) && u.name.len() < 300)
    }
    /// In the order that the standard wants.
    fn client_data(&self, origin: &str, kind: &str) -> String {
        // Nothing in it needs an escape: `fine` and the parsed origin see to that.
        let text = |s: &str| format!("\"{s}\"");
        format!(
            "{{\"type\":{},\"challenge\":{},\"origin\":{},\"crossOrigin\":false}}",
            text(kind),
            text(&self.challenge),
            text(origin)
        )
    }
}
fn auth_data(site: &str, flags: u8) -> Vec<u8> {
    let mut d = Sha256::digest(site).to_vec();
    d.push(flags);
    // Copies on several devices cannot count together.
    d.extend([0; 4]);
    d
}
/// Bytes in CBOR, with a length that fits into two bytes.
fn bytes(b: &[u8], out: &mut Vec<u8>) {
    match b.len() {
        n @ 0..24 => out.push(0x40 | n as u8),
        n @ 24..256 => out.extend([0x58, n as u8]),
        n => {
            out.push(0x59);
            out.extend((n as u16).to_be_bytes())
        }
    }
    out.extend(b)
}
fn random() -> Result<Zeroizing<[u8; 32]>> {
    let mut b = Zeroizing::new([0; 32]);
    getrandom::fill(&mut *b).map_err(|_| Error::Library)?;
    Ok(b)
}
/// A new one, and what the site gets to know about it.
pub fn make(w: &Wish, origin: &str) -> Result<(Passkey, Proof)> {
    let site = w.site(origin).ok_or(Error::Library)?;
    let user = w.user.as_ref().ok_or(Error::Library)?;
    // Nearly every number is a key. The next one is then.
    let secret = loop {
        if let Ok(k) = SecretKey::from_slice(&*random()?) {
            break k;
        }
    };
    let key = secret.to_pkcs8_pem(LineEnding::LF);
    let key = Zeroizing::new(key.map_err(|_| Error::Library)?.to_string());
    let id = *random()?;
    let p = Passkey {
        site: site.clone(),
        user: user.name.clone(),
        id: URL.encode(id),
        handle: user.id.clone(),
        key,
    };
    // 4, x and y.
    let point = secret.public_key().to_sec1_point(false);
    let point = point.as_bytes();
    let mut auth = auth_data(&site, FLAGS | NEW);
    // No model: we are nobody in particular.
    auth.extend([0; 16]);
    auth.extend((id.len() as u16).to_be_bytes());
    auth.extend(id);
    // {1: 2, 3: -7, -1: 1, -2: x, -3: y}
    auth.extend([0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21]);
    bytes(&point[1..33], &mut auth);
    auth.push(0x22);
    bytes(&point[33..65], &mut auth);
    // {"fmt": "none", "attStmt": {}, "authData": …}
    let mut att = b"\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData".to_vec();
    bytes(&auth, &mut att);
    // The same point as X.509 writes it.
    let spki = secret.public_key().to_public_key_der();
    let spki = spki.map_err(|_| Error::Library)?;
    let proof = Proof {
        id: p.id.clone(),
        client_data: URL.encode(w.client_data(origin, "webauthn.create")),
        auth_data: URL.encode(auth),
        attestation: Some(URL.encode(att)),
        public_key: Some(URL.encode(spki.as_bytes())),
        signature: None,
        user_handle: None,
    };
    Ok((p, proof))
}
pub fn sign(w: &Wish, origin: &str, p: &Passkey) -> Result<Proof> {
    let site = w.site(origin).filter(|s| *s == p.site);
    let auth = auth_data(&site.ok_or(Error::Library)?, FLAGS);
    let client = w.client_data(origin, "webauthn.get");
    let mut all = auth.clone();
    all.extend(Sha256::digest(&client));
    let key = SecretKey::from_pkcs8_pem(&p.key).map_err(|_| Error::Library)?;
    let signed: Signature = SigningKey::from(key).sign(&all);
    Ok(Proof {
        id: p.id.clone(),
        client_data: URL.encode(client),
        auth_data: URL.encode(auth),
        attestation: None,
        public_key: None,
        signature: Some(URL.encode(signed.to_der().as_bytes())),
        user_handle: Some(p.handle.clone()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::{VerifyingKey, signature::Verifier};
    fn wish(site: Option<&str>) -> Wish {
        Wish {
            site: site.map(Into::into),
            challenge: URL.encode("nur ein Test"),
            user: Some(User {
                id: URL.encode("7"),
                name: "ada".into(),
            }),
            ids: vec![],
        }
    }
    #[test]
    fn only_for_its_own_site() {
        let at = |site, origin| wish(site).site(origin);
        let own = Some("example.org".to_owned());
        assert_eq!(at(None, "https://example.org"), own);
        assert_eq!(at(Some("example.org"), "https://login.example.org"), own);
        for (site, origin) in [
            ("org", "https://example.org"),
            ("co.uk", "https://shop.co.uk"),
            ("github.io", "https://ada.github.io"),
            ("ample.org", "https://example.org"),
            ("login.example.org", "https://example.org"),
            ("other.org", "https://example.org"),
            ("127.0.0.1", "https://127.0.0.1"),
            ("", "https://example.org"),
        ] {
            assert_eq!(at(Some(site), origin), None, "{site} {origin}");
        }
    }
    #[test]
    fn logins_of_the_same_owner() {
        let quick = crate::Strength {
            memory: 1 << 20,
            rounds: 1,
        };
        let mut v = Vault::blank(crate::Key::from_parts("x", None), "x", quick);
        for url in [
            "laden.example.org",
            "https://www.example.org/konto",
            "https://ada.github.io",
            "",
            "https://example.com",
        ] {
            let d = Draft {
                title: url.into(),
                url: url.into(),
                group: v.root(),
                ..Default::default()
            };
            v.add(&d).unwrap();
        }
        let at = |o| -> Vec<_> { v.logins(o).into_iter().map(|i| i.title).collect() };
        assert_eq!(
            at("https://www.example.org"),
            ["https://www.example.org/konto", "laden.example.org"]
        );
        assert_eq!(at("https://ada.github.io").len(), 1);
        assert!(at("https://eve.github.io").is_empty());
        assert!(at("http://example.com").is_empty());
        assert!(at("https://example.net").is_empty());
    }
    #[test]
    fn the_site_can_check_it() {
        let origin = "https://login.example.org";
        let w = wish(Some("example.org"));
        assert!(w.fine());
        let (p, made) = make(&w, origin).unwrap();
        let point = URL.decode(made.public_key.unwrap()).unwrap()[26..].to_vec();
        let s = sign(&w, origin, &p).unwrap();
        let mut all = URL.decode(&s.auth_data).unwrap();
        assert_eq!(all[32], 0x1d);
        let client = URL.decode(&s.client_data).unwrap();
        all.extend(Sha256::digest(&client));
        let key = VerifyingKey::from_sec1_bytes(&point).unwrap();
        let sig = URL.decode(s.signature.unwrap()).unwrap();
        key.verify(&all, &Signature::from_der(&sig).unwrap())
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&client).unwrap();
        assert_eq!(v["origin"], origin);
        assert!(sign(&w, "https://example.com", &p).is_err());
        assert_eq!(p.key.lines().next(), Some("-----BEGIN PRIVATE KEY-----"));
    }
}
