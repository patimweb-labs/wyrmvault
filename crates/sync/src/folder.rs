//! Folders for several people. Each is a small vault with a link of its own, and
//! whoever has the link belongs to it. A ticket brings the link to somebody: an
//! address that works once and for a few days. What the server keeps for it is
//! sealed with the part behind the `#`, which it never sees.
use crate::{BASE64, Link, Result, check, number};
use base64::Engine as _;
use wyrmvault_core::{Error, Key, Uuid, Vault};
use zeroize::Zeroizing;

/// What everybody in the folder has, as the server has it.
#[derive(Clone)]
pub struct Common {
    pub etag: String,
    pub vault: Vault,
}
impl Common {
    /// Not on the server yet.
    pub fn new(l: &Link, name: &str) -> Self {
        Self {
            etag: "\"0-\"".into(),
            vault: Vault::shared(&l.inner(), name),
        }
    }
    pub fn read(l: &Link, etag: &str, vault: &[u8]) -> Result<Self> {
        let key = Key::from_parts(&l.inner(), None);
        Ok(Self {
            etag: etag.into(),
            vault: Vault::from_bytes(vault, key).map_err(|_| Error::Forged)?,
        })
    }
    /// The own vault afterwards, and what the server has to take before that
    /// one counts.
    pub fn trade(&self, mine: &Vault, group: Uuid) -> Result<(Vault, Option<Vault>)> {
        let (mut mine, mut shared) = (mine.clone(), self.vault.clone());
        // An empty one has to get there as well.
        let news = mine.exchange(group, &mut shared)? || number(&self.etag)? == 0;
        Ok((mine, news.then_some(shared)))
    }
}
/// Who shares what with whoever has the ticket.
#[derive(Debug, PartialEq, Eq)]
pub struct Offer {
    pub from: String,
    pub name: String,
    pub code: Zeroizing<String>,
}
impl Link {
    /// The vault of a folder needs a password too. Nobody ever types it.
    fn inner(&self) -> Zeroizing<String> {
        hex::encode(*self.derive::<32>("ordner")).into()
    }
    /// The address to pass on. This link is only for the ticket.
    pub fn ticket(&self) -> Zeroizing<String> {
        let mut all = Zeroizing::new(self.secret.to_vec());
        all.extend(check(&*self.secret));
        format!(
            "{}/#t.{}",
            self.server,
            *Zeroizing::new(BASE64.encode(&*all))
        )
        .into()
    }
    pub fn from_ticket(typed: &str) -> Result<Self> {
        let typed: Zeroizing<String> = typed.split_whitespace().collect::<String>().into();
        let (server, rest) = typed.split_once("/#t.").ok_or(Error::Invitation)?;
        let code = Zeroizing::new(format!("{server}/#1.{rest}"));
        Self::parse(&code).map_err(|_| Error::Invitation)
    }
    pub fn seal_offer(&self, from: &str, name: &str, folder: &Self) -> Result<Vec<u8>> {
        let line = |s: &str| s.replace(char::is_control, " ");
        let all = format!("{}\n{}\n{}", line(from), line(name), *folder.code());
        self.seal(1, Zeroizing::new(all).as_bytes())
    }
    pub fn open_offer(&self, cover: &[u8]) -> Result<Offer> {
        let all = Zeroizing::new(self.open(1, cover)?);
        let all = std::str::from_utf8(&all).map_err(|_| Error::Forged)?;
        let mut p = all.splitn(3, '\n');
        let mut next = || p.next().ok_or(Error::Forged);
        let (from, name, code) = (next()?, next()?, next()?);
        // Never to another server than the one that was asked.
        if Self::parse(code)?.server != self.server {
            return Err(Error::Forged);
        }
        Ok(Offer {
            from: from.into(),
            name: name.into(),
            code: code.to_owned().into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_ticket_brings_the_folder() {
        let (t, f) = (
            Link::new("a.example").unwrap(),
            Link::new("a.example").unwrap(),
        );
        let cover = t.seal_offer("Ada", "Ein\nkauf", &f).unwrap();
        let again = Link::from_ticket(&format!(" {} \n", *t.ticket())).unwrap();
        let o = again.open_offer(&cover).unwrap();
        assert_eq!((&*o.from, &*o.name), ("Ada", "Ein kauf"));
        assert_eq!(*o.code, *f.code());
        assert!(f.open_offer(&cover).is_err());
        assert_eq!(Link::from_ticket(&f.code()).err(), Some(Error::Invitation));
        let foreign = Link::new("b.example").unwrap();
        let cover = t.seal_offer("Ada", "x", &foreign).unwrap();
        assert_eq!(t.open_offer(&cover), Err(Error::Forged));
    }
}
