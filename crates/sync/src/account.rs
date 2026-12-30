//! Name and master password instead of the code. The server keeps the secret of
//! the vault wrapped with a key that only comes out of the password. It can tell
//! whether somebody knows the password, but whoever steals the server has to
//! calculate as long as we do for every guess.
use crate::{Link, Result};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};
use wyrmvault_core::Error;
use zeroize::Zeroizing;

/// KiB and rounds for each guess. Changing them locks everybody out.
const MEMORY: u32 = 128 << 10;
const ROUNDS: u32 = 4;

pub struct Account {
    name: String,
    login: Zeroizing<String>,
    wrap: Zeroizing<[u8; 32]>,
}
/// Capitals and spaces around it do not matter.
pub fn tidy_name(typed: &str) -> Result<String> {
    let name = typed.trim().to_lowercase();
    let good = |c: char| c.is_alphanumeric() || " ._-@+".contains(c);
    match (2..=60).contains(&name.chars().count()) && name.chars().all(good) {
        true => Ok(name),
        false => Err(Error::Name),
    }
}
impl Account {
    /// Takes a moment, that is the point of it.
    pub fn new(name: &str, password: &str) -> Result<Self> {
        let name = tidy_name(name)?;
        let salt = Sha256::new_with_prefix(b"wyrmvault konto 1 ")
            .chain_update(name.as_bytes())
            .finalize();
        let how = argon2::Config {
            variant: argon2::Variant::Argon2id,
            mem_cost: MEMORY,
            time_cost: ROUNDS,
            lanes: 1,
            hash_length: 32,
            ..Default::default()
        };
        let root = argon2::hash_raw(password.as_bytes(), &salt, &how);
        let root = Zeroizing::new(root.map_err(|_| Error::Library)?);
        let derive = |what: &[u8]| {
            let mut out = Zeroizing::new([0; 32]);
            hkdf::Hkdf::<Sha256>::new(Some(b"wyrmvault konto 1"), &root)
                .expand(what, &mut *out)
                .expect("short enough");
            out
        };
        Ok(Self {
            name,
            login: hex::encode(*derive(b"login")).into(),
            wrap: derive(b"wrap"),
        })
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Shows the server who is asking.
    pub fn pass(&self) -> Zeroizing<String> {
        format!("Konto {}.{}", hex::encode(&self.name), *self.login).into()
    }
    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new((&*self.wrap).into())
    }
    /// What the server keeps for this account, as it goes there. It lies in the
    /// vault too, so that both always change together.
    pub fn record(&self, l: &Link) -> Result<Zeroizing<String>> {
        let mut nonce = [0; 24];
        getrandom::fill(&mut nonce).map_err(|_| Error::Library)?;
        let load = Payload {
            msg: &*l.secret,
            aad: self.name.as_bytes(),
        };
        let sealed = self.cipher().encrypt(XNonce::from_slice(&nonce), load);
        let sealed = sealed.map_err(|_| Error::Library)?;
        let (name, wrapped) = (hex::encode(&self.name), hex::encode(nonce));
        let all = format!("{name}.{}.{wrapped}{}", *self.login, hex::encode(sealed));
        Ok(all.into())
    }
    /// The way to the vault, out of what the server keeps.
    pub fn link(&self, server: &str, wrapped: &str) -> Result<Link> {
        let all = hex::decode(wrapped.trim()).map_err(|_| Error::Forged)?;
        if all.len() != 24 + 32 + 16 {
            return Err(Error::Forged);
        }
        let load = Payload {
            msg: &all[24..],
            aad: self.name.as_bytes(),
        };
        let plain = self.cipher().decrypt(XNonce::from_slice(&all[..24]), load);
        let plain = Zeroizing::new(plain.map_err(|_| Error::Forged)?);
        Link::from_secret(server, &plain)
    }
}
/// Whose record it is.
pub fn name_of(record: &str) -> Option<String> {
    let name = hex::decode(record.split('.').next()?).ok()?;
    String::from_utf8(name).ok()
}
/// Shows the server who is asking, out of the record alone.
pub fn pass_of(record: &str) -> Option<Zeroizing<String>> {
    let mut p = record.split('.');
    Some(format!("Konto {}.{}", p.next()?, p.next()?).into())
}
/// Invitations are addresses, `https://server/#e.…`. Only the last part counts.
pub fn invitation(typed: &str) -> Option<&str> {
    let (_, i) = typed.trim().split_once("#e.")?;
    Some(i)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_name_and_a_password_lead_to_the_vault() {
        let l = Link::new("https://a.example").unwrap();
        let a = Account::new(" Ada ", "nur zum Testen").unwrap();
        let record = a.record(&l).unwrap();
        assert_eq!(name_of(&record).as_deref(), Some("ada"));
        let parts: Vec<_> = record.split('.').collect();
        let again = Account::new("ADA", "nur zum Testen").unwrap();
        assert_eq!(*a.pass(), *again.pass());
        assert_eq!(pass_of(&record), Some(a.pass()));
        assert!(again.link("a.example", parts[2]) == Ok(l.clone()));
        // Neither another password nor another name, and nothing readable.
        for (n, p) in [("ada", "nur zum testen"), ("bragi", "nur zum Testen")] {
            let other = Account::new(n, p).unwrap();
            assert_ne!(*other.pass(), *a.pass());
            assert!(other.link("a.example", parts[2]).err() == Some(Error::Forged));
        }
        assert!(!record.contains(&hex::encode(*l.secret)));
        assert!(!record.contains(&hex::encode("nur zum Testen")));
        assert!(a.link("a.example", "00").err() == Some(Error::Forged));
    }
    #[test]
    fn names() {
        assert_eq!(
            tidy_name(" Änne@Example.org ").as_deref(),
            Ok("änne@example.org")
        );
        for bad in ["", "a", "a\nb", "a/b", "<b>"] {
            assert_eq!(tidy_name(bad), Err(Error::Name), "{bad}");
        }
        assert_eq!(invitation("https://a/#e.abc \n"), Some("abc"));
        assert_eq!(invitation("https://a/#1.abc"), None);
    }
}
