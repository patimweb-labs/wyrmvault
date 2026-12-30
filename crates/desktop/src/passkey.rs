//! Signing in without a password. The browser only passes on what the page asks
//! for. Which site it is comes from the browser itself, and everything that is
//! signed is put together here.
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as URL};
use base64::Engine as _;
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use wyrmvault_core::{Error, Passkey, Zeroizing};

type Result<T> = std::result::Result<T, Error>;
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
        let above = host.strip_suffix(&site).is_some_and(|r| r.ends_with('.'));
        let own = psl::domain(site.as_bytes()).is_some();
        (host == site || above && own).then_some(site)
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
        let text = |s: &str| serde_json::Value::from(s).to_string();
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
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0; N];
    let r = SystemRandom::new().fill(&mut b);
    r.map(|_| b).map_err(|_| Error::Library)
}
fn pair(p: &Passkey) -> Result<EcdsaKeyPair> {
    let lines = p.key.lines().filter(|l| !l.starts_with("-----"));
    let text = Zeroizing::new(lines.map(str::trim).collect::<String>());
    let der = Zeroizing::new(STANDARD.decode(&*text).map_err(|_| Error::Library)?);
    let how = &ECDSA_P256_SHA256_ASN1_SIGNING;
    EcdsaKeyPair::from_pkcs8(how, &der, &SystemRandom::new()).map_err(|_| Error::Library)
}
/// A new one, and what the site gets to know about it.
pub fn make(w: &Wish, origin: &str) -> Result<(Passkey, Proof)> {
    let site = w.site(origin).ok_or(Error::Library)?;
    let user = w.user.as_ref().ok_or(Error::Library)?;
    let how = &ECDSA_P256_SHA256_ASN1_SIGNING;
    let der = EcdsaKeyPair::generate_pkcs8(how, &SystemRandom::new());
    let der = der.map_err(|_| Error::Library)?;
    let text = Zeroizing::new(STANDARD.encode(der.as_ref()));
    let mut key = Zeroizing::new(String::with_capacity(400));
    key.push_str("-----BEGIN PRIVATE KEY-----\n");
    for l in text.as_bytes().chunks(64) {
        key.push_str(std::str::from_utf8(l).unwrap_or_default());
        key.push('\n')
    }
    key.push_str("-----END PRIVATE KEY-----\n");
    let id = random::<32>()?;
    let p = Passkey {
        site: site.clone(),
        user: user.name.clone(),
        id: URL.encode(id),
        handle: user.id.clone(),
        key,
    };
    let pair = pair(&p)?;
    // 4, x and y.
    let point = pair.public_key().as_ref();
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
    let mut spki = hex::decode("3059301306072a8648ce3d020106082a8648ce3d030107034200")
        .map_err(|_| Error::Library)?;
    spki.extend(point);
    let proof = Proof {
        id: p.id.clone(),
        client_data: URL.encode(w.client_data(origin, "webauthn.create")),
        auth_data: URL.encode(auth),
        attestation: Some(URL.encode(att)),
        public_key: Some(URL.encode(spki)),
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
    let signed = pair(p)?.sign(&SystemRandom::new(), &all);
    Ok(Proof {
        id: p.id.clone(),
        client_data: URL.encode(client),
        auth_data: URL.encode(auth),
        attestation: None,
        public_key: None,
        signature: Some(URL.encode(signed.map_err(|_| Error::Library)?)),
        user_handle: Some(p.handle.clone()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{UnparsedPublicKey, ECDSA_P256_SHA256_ASN1};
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
        let key = UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, point);
        let sig = URL.decode(s.signature.unwrap()).unwrap();
        key.verify(&all, &sig).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&client).unwrap();
        assert_eq!(v["origin"], origin);
        assert!(sign(&w, "https://example.com", &p).is_err());
        assert_eq!(p.key.lines().next(), Some("-----BEGIN PRIVATE KEY-----"));
    }
}
