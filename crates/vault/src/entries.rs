//! What is in the vault, as the window shows it.
use crate::store::{Error, Result, Vault};
use chrono::NaiveDateTime;
use keepass::db::{Entry, EntryId, EntryRef, GroupId, GroupRef, History, Times, Value, fields};
use uuid::Uuid;
use zeroize::Zeroizing;

/// Strongbox and others use this one as well.
pub(crate) const FAVOURITE: &str = "Favorite";

/// A line of the list. No password, so that the list holds none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: Uuid,
    pub group: Uuid,
    pub title: String,
    pub user: String,
    pub url: String,
    pub favourite: bool,
    pub binned: bool,
    pub changed: Option<NaiveDateTime>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupLine {
    pub id: Uuid,
    pub name: String,
    pub depth: usize,
    pub entries: usize,
    pub bin: bool,
}
/// What can be changed about an entry.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Draft {
    pub title: String,
    pub user: String,
    pub password: Zeroizing<String>,
    pub url: String,
    pub notes: Zeroizing<String>,
    /// For the codes of an authenticator, as a link.
    pub otp: Zeroizing<String>,
    pub favourite: bool,
    pub group: Uuid,
}
/// Fields of other programs and attachments. They are kept and shown.
#[derive(Clone, PartialEq, Eq)]
pub enum Extra {
    Field {
        name: String,
        hidden: bool,
        value: Zeroizing<String>,
    },
    File {
        name: String,
        size: usize,
    },
}
impl Vault {
    fn entry(&self, id: Uuid) -> Result<EntryRef<'_>> {
        self.db.entry(EntryId::from_uuid(id)).ok_or(Error::Gone)
    }
    fn bin(&self) -> Option<Uuid> {
        self.db.recycle_bin().map(|g| g.id().uuid())
    }
    pub(crate) fn in_bin<'a>(&'a self, mut g: GroupRef<'a>) -> bool {
        let Some(bin) = self.bin() else { return false };
        loop {
            if g.id().uuid() == bin {
                return true;
            }
            let Some(p) = g.parent().map(|p| p.id()) else {
                return false;
            };
            let Some(p) = self.db.group(p) else {
                return false;
            };
            g = p
        }
    }
    pub fn root(&self) -> Uuid {
        self.db.root().id().uuid()
    }
    /// As a tree, the parents first.
    pub fn groups(&self) -> Vec<GroupLine> {
        fn walk(g: &GroupRef, depth: usize, bin: Option<Uuid>, out: &mut Vec<GroupLine>) {
            out.push(GroupLine {
                id: g.id().uuid(),
                name: g.name.clone(),
                depth,
                entries: g.entry_ids().count(),
                bin: bin == Some(g.id().uuid()),
            });
            // Files can be nested deeper than a stack is.
            if depth < 64 {
                for c in g.groups() {
                    walk(&c, depth + 1, bin, out)
                }
            }
        }
        let mut out = vec![];
        walk(&self.db.root(), 0, self.bin(), &mut out);
        out
    }
    pub fn items(&self) -> Vec<Item> {
        let mut all: Vec<_> = self
            .db
            .iter_all_entries()
            .map(|e| {
                let get = |f| e.get(f).unwrap_or_default().to_owned();
                Item {
                    id: e.id().uuid(),
                    group: e.parent().id().uuid(),
                    title: get(fields::TITLE),
                    user: get(fields::USERNAME),
                    url: get(fields::URL),
                    favourite: e.tags.iter().any(|t| t == FAVOURITE),
                    binned: self.in_bin(e.parent()),
                    changed: e.times.last_modification,
                }
            })
            .collect();
        all.sort_by_cached_key(|i| (i.title.to_lowercase(), i.user.to_lowercase(), i.id));
        all
    }
    pub fn draft(&self, id: Uuid) -> Result<Draft> {
        let e = self.entry(id)?;
        let get = |f| e.get(f).unwrap_or_default().to_owned();
        Ok(Draft {
            title: get(fields::TITLE),
            user: get(fields::USERNAME),
            password: get(fields::PASSWORD).into(),
            url: get(fields::URL),
            notes: get(fields::NOTES).into(),
            otp: get(fields::OTP).into(),
            favourite: e.tags.iter().any(|t| t == FAVOURITE),
            group: e.parent().id().uuid(),
        })
    }
    pub fn attach(&mut self, id: Uuid, name: &str, data: Vec<u8>) -> Result<()> {
        self.may_write()?;
        if data.len() > 8 << 20 {
            return Err(Error::TooMuch);
        }
        if name.trim().is_empty() || name.chars().any(char::is_control) {
            return Err(Error::Unreadable);
        }
        if self.entry(id)?.attachment_by_name(name).is_some() {
            return Err(Error::Exists);
        }
        self.keep_state(id);
        let mut entry = self.db.entry_mut(EntryId::from_uuid(id)).unwrap();
        entry.add_attachment(name, Value::protected(data));
        entry.times.last_modification = Some(Times::now());
        self.rev += 1;
        Ok(())
    }
    pub fn extract(&self, id: Uuid, name: &str, to: &std::path::Path) -> Result<()> {
        let entry = self.entry(id)?;
        let file = entry.attachment_by_name(name).ok_or(Error::Gone)?;
        crate::store::copy(file.data.get(), to)
    }
    pub fn attachment(&self, id: Uuid, name: &str) -> Result<Vec<u8>> {
        let entry = self.entry(id)?;
        let file = entry.attachment_by_name(name).ok_or(Error::Gone)?;
        Ok(file.data.get().clone())
    }
    pub fn extras(&self, id: Uuid) -> Result<Vec<Extra>> {
        let e = self.entry(id)?;
        let known = |n: &str| {
            fields::KNOWN_FIELDS.contains(&n)
                || n == fields::OTP
                || n.starts_with(crate::passkey::PREFIX)
        };
        let mut all: Vec<_> = e
            .fields
            .iter()
            .filter(|(n, _)| !known(n))
            .map(|(n, v)| Extra::Field {
                name: n.clone(),
                hidden: v.is_protected(),
                value: v.get().clone().into(),
            })
            .collect();
        if let Some(p) = self.passkey(id) {
            all.push(Extra::Field {
                name: "Passkey".into(),
                hidden: false,
                value: format!("{} · {}", p.site, p.user).into(),
            })
        }
        all.extend(e.attachments_named().map(|(n, a)| Extra::File {
            name: n.into(),
            size: a.data.get().len(),
        }));
        let name = |e: &Extra| match e {
            Extra::Field { name, .. } => (0, name.clone()),
            Extra::File { name, .. } => (1, name.clone()),
        };
        all.sort_by_key(name);
        Ok(all)
    }
    /// Earlier passwords with the time until which they were used. Newest first.
    pub fn earlier(&self, id: Uuid) -> Result<Vec<(Option<NaiveDateTime>, Zeroizing<String>)>> {
        let e = self.entry(id)?;
        let mut all: Vec<&Entry> = e.history.iter().flat_map(|h| h.get_entries()).collect();
        // Times are only as fine as a second, the order of the file decides then.
        all.reverse();
        all.sort_by_key(|h| std::cmp::Reverse(h.times.last_modification));
        let mut last = e.get(fields::PASSWORD).unwrap_or_default();
        let (mut until, mut out) = (e.times.last_modification, vec![]);
        for h in all {
            let p = h.get(fields::PASSWORD).unwrap_or_default();
            if p != last && !p.is_empty() {
                out.push((until, p.to_owned().into()));
            }
            last = p;
            until = h.times.last_modification;
        }
        Ok(out)
    }
    pub fn add(&mut self, d: &Draft) -> Result<Uuid> {
        self.may_write()?;
        let mut g = self
            .db
            .group_mut(GroupId::from_uuid(d.group))
            .ok_or(Error::Gone)?;
        let mut e = g.add_entry();
        put(&mut e, d);
        let id = e.id().uuid();
        self.rev += 1;
        Ok(id)
    }
    /// For new entries. No other field is replaced, and none that has a meaning.
    pub(crate) fn set_field(
        &mut self,
        id: Uuid,
        name: &str,
        value: &str,
        hide: bool,
    ) -> Result<()> {
        let mut e = self
            .db
            .entry_mut(EntryId::from_uuid(id))
            .ok_or(Error::Gone)?;
        let taken = |n: &str| {
            let special = [crate::passkey::PREFIX, "WyrmVault."];
            fields::KNOWN_FIELDS
                .iter()
                .any(|k| k.eq_ignore_ascii_case(n))
                || n.eq_ignore_ascii_case(fields::OTP)
                || special.iter().any(|s| n.starts_with(s))
                || e.fields.contains_key(n)
        };
        let base = if name.is_empty() { "Feld" } else { name };
        let mut name = base.to_owned();
        let mut n = 2;
        while taken(&name) {
            name = format!("{base} {n}");
            if base.starts_with("WyrmVault.") || base.starts_with(crate::passkey::PREFIX) {
                name = format!("({base}) {n}")
            }
            n += 1
        }
        match hide {
            true => e.set_protected(name, value),
            false => e.set_unprotected(name, value),
        }
        self.rev += 1;
        Ok(())
    }
    /// The state before goes into the history of the entry.
    pub fn change(&mut self, id: Uuid, d: &Draft) -> Result<()> {
        self.may_write()?;
        if self.draft(id)? == *d {
            return Ok(());
        }
        if self.db.group(GroupId::from_uuid(d.group)).is_none() {
            return Err(Error::Gone);
        }
        self.keep_state(id);
        let mut e = self.db.entry_mut(EntryId::from_uuid(id)).unwrap();
        put(&mut e, d);
        e.times.last_modification = Some(Times::now());
        if e.as_ref().parent().id().uuid() != d.group {
            let _ = e.move_to(GroupId::from_uuid(d.group));
            e.times.location_changed = Some(Times::now());
        }
        // Dropped versions may have been the last ones with their attachment.
        self.db.remove_unused_attachments();
        self.rev += 1;
        Ok(())
    }
    /// Puts the present state of an entry into its history.
    pub(crate) fn keep_state(&mut self, id: Uuid) {
        let most = self.db.meta.history_max_items.unwrap_or(10);
        let mut e = self.db.entry_mut(EntryId::from_uuid(id)).unwrap();
        let mut before: Entry = (*e).clone();
        before.history = None;
        let mut all = e.history.take().map_or(vec![], |h| h.get_entries().clone());
        all.push(before);
        if most >= 0 {
            let n = all.len().saturating_sub(most as usize);
            all.drain(..n);
        }
        // Files hold the oldest first, the library puts each in front.
        let mut h = History::default();
        all.into_iter().rev().for_each(|x| h.add_entry(x));
        e.history = Some(h);
    }
    /// Into the bin first, from there for good. True if it is gone now.
    pub fn delete(&mut self, id: Uuid) -> Result<bool> {
        self.may_write()?;
        let binned = self.in_bin(self.entry(id)?.parent());
        let keep = self.db.meta.recyclebin_enabled.unwrap_or(true);
        let bin = (keep && !binned).then(|| self.make_bin());
        let mut e = self.db.entry_mut(EntryId::from_uuid(id)).unwrap();
        match bin {
            Some(b) => {
                let _ = e.move_to(b);
                e.times.location_changed = Some(Times::now());
            }
            // The deletion is written down for programs that compare copies.
            None => e.track_changes().remove(),
        }
        self.rev += 1;
        Ok(bin.is_none())
    }
    pub(crate) fn make_bin(&mut self) -> GroupId {
        if let Some(b) = self.db.recycle_bin() {
            return b.id();
        }
        let mut root = self.db.root_mut();
        let mut g = root.add_group();
        g.name = "Papierkorb".into();
        g.set_icon_builtin(43);
        g.enable_searching = Some(false);
        g.enable_autotype = Some(false);
        let id = g.id();
        self.db.meta.recyclebin_uuid = Some(id.uuid());
        self.db.meta.recyclebin_changed = Some(Times::now());
        self.db.meta.recyclebin_enabled = Some(true);
        id
    }
    pub fn add_group(&mut self, within: Uuid, name: &str) -> Result<Uuid> {
        self.may_write()?;
        let mut g = self
            .db
            .group_mut(GroupId::from_uuid(within))
            .ok_or(Error::Gone)?;
        let mut new = g.add_group();
        new.name = name.into();
        self.rev += 1;
        Ok(new.id().uuid())
    }
    pub fn rename_group(&mut self, id: Uuid, name: &str) -> Result<()> {
        self.may_write()?;
        let mut g = self
            .db
            .group_mut(GroupId::from_uuid(id))
            .ok_or(Error::Gone)?;
        g.name = name.into();
        g.times.last_modification = Some(Times::now());
        self.rev += 1;
        Ok(())
    }
    /// Only empty ones, so that nothing disappears with them.
    pub fn delete_group(&mut self, id: Uuid) -> Result<bool> {
        self.may_write()?;
        let at = GroupId::from_uuid(id);
        let g = self.db.group(at).ok_or(Error::Gone)?;
        let full = g.entry_ids().next().is_some() || g.group_ids().next().is_some();
        if full || g.parent().is_none() || self.bin() == Some(id) {
            return Ok(false);
        }
        let done = self.db.group_mut(at).unwrap().track_changes().remove();
        self.rev += 1;
        Ok(done.is_ok())
    }
}
/// Keeps what is protected in the file protected.
fn put(e: &mut Entry, d: &Draft) {
    let all = [
        (fields::TITLE, &d.title),
        (fields::USERNAME, &d.user),
        (fields::PASSWORD, &*d.password),
        (fields::URL, &d.url),
        (fields::NOTES, &*d.notes),
        (fields::OTP, &*d.otp),
    ];
    for (name, v) in all {
        let before = e.fields.get(name);
        if before.is_some_and(|b| b.get() == v) {
            continue;
        }
        if name == fields::OTP && v.is_empty() {
            e.fields.remove(name);
            continue;
        }
        let hide = before.is_some_and(Value::is_protected)
            || [fields::PASSWORD, fields::OTP].contains(&name);
        match hide {
            true => e.set_protected(name, v.as_str()),
            false => e.set_unprotected(name, v.as_str()),
        }
    }
    let on = e.tags.iter().any(|t| t == FAVOURITE);
    match d.favourite {
        true if !on => e.tags.push(FAVOURITE.into()),
        false => e.tags.retain(|t| t != FAVOURITE),
        _ => (),
    }
}
