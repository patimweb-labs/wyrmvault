//! Passkeys in the fields that KeePassXC uses, so both can work with them. How
//! they sign is the matter of the app.
use crate::entries::Draft;
use crate::store::{Error, Result, Vault};
use keepass::db::{EntryId, Times};
use uuid::Uuid;
use zeroize::Zeroizing;

pub(crate) const PREFIX: &str = "KPEX_PASSKEY";
const USER: &str = "KPEX_PASSKEY_USERNAME";
const ID: &str = "KPEX_PASSKEY_CREDENTIAL_ID";
const KEY: &str = "KPEX_PASSKEY_PRIVATE_KEY_PEM";
const SITE: &str = "KPEX_PASSKEY_RELYING_PARTY";
const HANDLE: &str = "KPEX_PASSKEY_USER_HANDLE";
const FLAGS: [&str; 2] = ["KPEX_PASSKEY_FLAG_BE", "KPEX_PASSKEY_FLAG_BS"];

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
        FLAGS.iter().for_each(|f| e.set_unprotected(*f, "1"));
        e.times.last_modification = Some(Times::now());
        self.rev += 1;
        Ok(id)
    }
}
