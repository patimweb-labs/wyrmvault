//! Two states of the same vault become one, without losing anything of either.
use crate::guard::{content, same};
use crate::store::{Error, Result, Vault};
use chrono::NaiveDateTime;
use keepass::Database;
use keepass::db::{CustomDataItem, CustomDataValue, EntryId, EntryRef, History, Times, fields};

/// Travels in the vault itself, so whoever opens it can keep it up to date.
const LINK: &str = "WyrmVault.Abgleich";
/// What the server keeps about the account of this vault.
const ACCOUNT: &str = "WyrmVault.Konto";

type Deleted = std::collections::HashMap<uuid::Uuid, Option<NaiveDateTime>>;

/// Whether this content was in the entry before.
fn had(e: &EntryRef, what: &EntryRef) -> bool {
    let n = e.history.as_ref().map_or(0, |h| h.get_entries().len());
    (0..n).any(|i| e.historical(i).is_some_and(|h| content(&h, what)))
}
fn past<'a>(e: &'a EntryRef) -> Vec<EntryRef<'a>> {
    let n = e.history.as_ref().map_or(0, |h| h.get_entries().len());
    (0..n).filter_map(|i| e.historical(i)).collect()
}
/// The library adds states of the same second again with every merge, in any
/// order. Each stays once, in the order that is known already.
fn tidy_history(new: &mut Database, before: [&Database; 2]) {
    let ids: Vec<_> = new.iter_all_entries().map(|e| e.id()).collect();
    for id in ids {
        let one = |a: &EntryRef, b: &EntryRef| {
            a.times.last_modification == b.times.last_modification && content(a, b)
        };
        let now = new.entry(id).unwrap();
        let all = past(&now);
        let mut order: Vec<usize> = vec![];
        for (i, h) in all.iter().enumerate() {
            if !order.iter().any(|j| one(&all[*j], h)) {
                order.push(i)
            }
        }
        for db in before {
            let Some(e) = db.entry(id) else { continue };
            let known = past(&e);
            let find = |k: &EntryRef| order.iter().copied().find(|i| one(&all[*i], k));
            let as_known: Option<Vec<_>> = known.iter().map(find).collect();
            if let Some(o) = as_known.filter(|o| o.len() == order.len()) {
                order = o;
                break;
            }
        }
        if order.iter().copied().eq(0..all.len()) {
            continue;
        }
        let Some(old) = now.history.clone() else {
            continue;
        };
        let mut h = History::default();
        for i in order.into_iter().rev() {
            h.add_entry(old.get_entries()[i].clone())
        }
        new.entry_mut(id).unwrap().history = Some(h);
    }
}
impl Vault {
    /// The way to the server, if there is one.
    pub fn link(&self) -> Option<&str> {
        self.note(LINK)
    }
    pub fn set_link(&mut self, link: Option<&str>) -> Result<()> {
        self.set_note(LINK, link)
    }
    /// Changes together with the master password.
    pub fn account(&self) -> Option<&str> {
        self.note(ACCOUNT)
    }
    pub fn set_account(&mut self, record: Option<&str>) -> Result<()> {
        self.set_note(ACCOUNT, record)
    }
    fn note(&self, name: &str) -> Option<&str> {
        match self.db.meta.custom_data.get(name)?.value.as_ref()? {
            CustomDataValue::String(s) => Some(s),
            _ => None,
        }
    }
    fn set_note(&mut self, name: &str, text: Option<&str>) -> Result<()> {
        self.may_write()?;
        let all = &mut self.db.meta.custom_data;
        match text {
            Some(s) => {
                let item = CustomDataItem {
                    value: Some(CustomDataValue::String(s.into())),
                    last_modification_time: Some(Times::now()),
                };
                all.insert(name.into(), item);
            }
            None => {
                all.remove(name);
            }
        }
        self.rev += 1;
        Ok(())
    }
    /// As if the clock had been wrong. For tests only.
    #[doc(hidden)]
    pub fn shift_times(&mut self, seconds: i64) {
        let by = chrono::Duration::seconds(seconds);
        self.db.foreach_entry_mut(|mut e| {
            let t = &mut e.times;
            t.last_modification = t.last_modification.map(|x| x + by);
            t.location_changed = t.location_changed.map(|x| x + by);
        });
    }
    pub fn equals(&self, other: &Self) -> bool {
        same(&self.db, &other.db)
    }
    /// Nothing was changed here, so the other state simply replaces this one.
    pub fn adopt(&mut self, other: &Self) -> Result<()> {
        self.may_write()?;
        other.may_write()?;
        self.db = other.db.clone();
        self.key = other.key.clone();
        self.rev += 1;
        Ok(())
    }
    /// Takes over what happened in `other`. `base` is the last state both had.
    /// The later change of an entry counts. If both changed it, the other one
    /// gets an entry of its own. Returns how many of those there are.
    pub fn absorb(&mut self, other: &Self, base: Option<&Self>) -> Result<usize> {
        self.may_write()?;
        other.may_write()?;
        if self.equals(other) {
            return Ok(0);
        }
        let (mine, mut theirs, mut new) = (&self.db, other.db.clone(), self.db.clone());
        let changed = |db: &Database, id: EntryId| {
            let now = db.entry(id);
            match (now, base.and_then(|b| b.db.entry(id))) {
                (Some(now), Some(b)) => !content(&now, &b),
                (now, _) => now.is_some(),
            }
        };
        // Whoever deleted it did not know about the change.
        if base.is_some() {
            let settle = |a: &Database, b: &Database, gone: &mut Deleted| {
                for e in a.iter_all_entries().filter(|e| b.entry(e.id()).is_none()) {
                    let id = e.id().uuid();
                    if changed(a, e.id()) {
                        gone.remove(&id);
                    } else if let Some(Some(when)) = gone.get_mut(&id) {
                        // Deleted for sure after that, whatever the clocks say.
                        *when = (*when).max(e.times.last_modification.unwrap_or(*when))
                    }
                }
            };
            let as_sent = theirs.clone();
            settle(mine, &as_sent, &mut theirs.deleted_objects);
            settle(&as_sent, mine, &mut new.deleted_objects);
        }
        // Clocks go wrong and only count seconds. Which state came out of which
        // is certain, so its time is put right for the library.
        let after = |x: Option<NaiveDateTime>| x.map(|x| x + chrono::Duration::seconds(1));
        for m in mine.iter_all_entries() {
            let id = m.id();
            let Some(t) = theirs.entry(id) else { continue };
            let old = base.and_then(|b| b.db.entry(id)).map(|b| b.parent().id());
            let (a, b) = (m.times.location_changed, t.times.location_changed);
            let here = m.parent().id();
            let there = t.parent().id();
            if here != there && old == Some(there) && a <= b {
                new.entry_mut(id).unwrap().times.location_changed = after(b)
            } else if here != there && old == Some(here) && b <= a {
                theirs.entry_mut(id).unwrap().times.location_changed = after(a)
            }
            let t = theirs.entry(id).unwrap();
            if content(&m, &t) {
                theirs.entry_mut(id).unwrap().times.last_modification = m.times.last_modification;
                continue;
            }
            let later = match (had(&m, &t), had(&t, &m)) {
                (true, false) => Some(true),
                (false, true) => Some(false),
                _ => match (changed(mine, id), changed(&theirs, id)) {
                    (true, false) => Some(true),
                    (false, true) => Some(false),
                    _ => None,
                },
            };
            let (a, b) = (m.times.last_modification, t.times.last_modification);
            match later {
                Some(true) if a < b => {
                    new.entry_mut(id).unwrap().times.last_modification = after(b)
                }
                Some(false) if b <= a => {
                    theirs.entry_mut(id).unwrap().times.last_modification = after(a)
                }
                _ => (),
            }
        }
        let both: Vec<_> = mine
            .iter_all_entries()
            .filter_map(|m| Some((m.id(), theirs.entry(m.id())?, m)))
            .filter(|(id, t, m)| {
                !content(m, t)
                    && changed(mine, *id)
                    && changed(&theirs, *id)
                    && !had(m, t)
                    && !had(t, m)
            })
            .map(|(id, ..)| id)
            .collect();
        new.merge(&theirs).map_err(|_| Error::Check)?;
        tidy_history(&mut new, [mine, &theirs]);
        for id in &both {
            let (m, t) = (mine.entry(*id).unwrap(), theirs.entry(*id).unwrap());
            let now = new.entry(*id).ok_or(Error::Check)?;
            let lost = if content(&now, &m) { t } else { m };
            let at = now.parent().id();
            let mut group = new.group_mut(at).ok_or(Error::Check)?;
            let mut e = group.add_entry();
            e.fields = lost.fields.clone();
            let title = lost.get(fields::TITLE).unwrap_or_default();
            e.set_unprotected(fields::TITLE, format!("{title} (andere Fassung)"));
            (e.tags, e.autotype) = (lost.tags.clone(), lost.autotype.clone());
            e.custom_data = lost.custom_data.clone();
            e.override_url = lost.override_url.clone();
            for (name, file) in lost.attachments_named() {
                e.add_attachment(name, file.data.clone());
            }
        }
        // The library is young. What it says it did is looked at once more.
        for db in [mine, &theirs] {
            for e in db.iter_all_entries() {
                let there = match new.entry(e.id()) {
                    Some(n) => content(&n, &e) || had(&n, &e),
                    None => new.deleted_objects.contains_key(&e.id().uuid()),
                };
                if !there {
                    return Err(Error::Check);
                }
            }
        }
        new.remove_unused_attachments();
        if other.db.meta.master_key_changed > mine.meta.master_key_changed {
            new.meta.master_key_changed = other.db.meta.master_key_changed;
            new.config = other.db.config.clone();
            self.key = other.key.clone();
        }
        if !same(&new, mine) {
            self.db = new;
            self.rev += 1;
        }
        Ok(both.len())
    }
}
