//! Folders that several people have. Each has a small vault of its own on the
//! server, and everybody has a copy of what is in it in their own vault. So it
//! can be used without the server and with any other KeePass program as well.
//!
//! What was exchanged last is noted at each entry. That tells who has changed
//! something, whatever the clocks say.
use crate::entries::FAVOURITE;
use crate::store::{Error, Key, Result, Strength, Vault};
use chrono::NaiveDateTime;
use keepass::Database;
use keepass::db::{
    CustomDataItem, CustomDataValue, Entry, EntryId, EntryRef, GroupId, History, Times, Value,
    fields,
};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// At the folder: the way to its vault on the server.
const FOLDER: &str = "WyrmVault.Ordner";
/// At an entry, for each folder: what both sides had last.
pub(crate) const MARK: &str = "WyrmVault.Geteilt.";
/// At earlier states that came without their files: what they were.
const WAS: &str = "WyrmVault.Inhalt";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub group: Uuid,
    pub name: String,
    pub link: String,
}
type Custom = HashMap<String, CustomDataItem>;
fn read<'a>(all: &'a Custom, name: &str) -> Option<&'a str> {
    match all.get(name)?.value.as_ref()? {
        CustomDataValue::String(s) => Some(s),
        _ => None,
    }
}
fn item(s: &str) -> CustomDataItem {
    CustomDataItem {
        value: Some(CustomDataValue::String(s.into())),
        // The same on every device.
        last_modification_time: None,
    }
}
/// The part of an entry that others get. Favourites, colours and what other
/// programs note stay with their owner.
#[derive(Clone)]
struct State {
    fields: HashMap<String, Value<String>>,
    /// Earlier states travel without them.
    files: Option<Vec<(String, Value<Vec<u8>>)>>,
    tags: Vec<String>,
    url: Option<String>,
    times: Times,
    sum: String,
}
impl State {
    fn of(e: &EntryRef, past: bool) -> Self {
        let mut files: Vec<_> = e
            .attachments_named()
            .map(|(n, f)| (n.to_owned(), f.data.clone()))
            .collect();
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let mut tags: Vec<_> = e.tags.iter().filter(|t| *t != FAVOURITE).cloned().collect();
        tags.sort();
        let mut s = Self {
            fields: e.fields.clone(),
            files: Some(files),
            tags,
            url: e.override_url.clone(),
            times: e.times.clone(),
            sum: String::new(),
        };
        s.sum = match read(&e.custom_data, WAS).filter(|_| past) {
            Some(sum) => sum.into(),
            None => s.count(),
        };
        s
    }
    fn past(e: &EntryRef) -> Vec<Self> {
        let n = e.history.as_ref().map_or(0, |h| h.get_entries().len());
        let all = (0..n).filter_map(|i| e.historical(i));
        all.map(|h| Self::of(&h, true)).collect()
    }
    fn count(&self) -> String {
        let mut h = Sha256::new();
        let mut add = |b: &[u8]| {
            h.update((b.len() as u64).to_be_bytes());
            h.update(b)
        };
        let mut all: Vec<_> = self
            .fields
            .iter()
            .filter(|f| !f.1.get().is_empty())
            .collect();
        all.sort_by_key(|f| f.0);
        for (n, v) in all {
            add(n.as_bytes());
            add(v.get().as_bytes())
        }
        add(b"files");
        for (n, d) in self.files.iter().flatten() {
            add(n.as_bytes());
            add(d.get())
        }
        add(b"tags");
        self.tags.iter().for_each(|t| add(t.as_bytes()));
        add(self.url.as_deref().unwrap_or_default().as_bytes());
        // Without the colon it would be read as data in base64.
        let sum = h.finalize();
        let hex = sum[..16].iter().map(|b| format!("{b:02x}"));
        format!(":{}", hex.collect::<String>())
    }
    fn when(&self) -> NaiveDateTime {
        self.times.last_modification.unwrap_or_default()
    }
    /// As an earlier state of the entry `id`.
    fn as_past(&self, id: EntryId) -> Entry {
        let mut empty = Database::new();
        let mut root = empty.root_mut();
        let mut e = root.add_entry_with_id(id).expect("nothing in it yet");
        e.fields = self.fields.clone();
        e.tags = self.tags.clone();
        e.override_url = self.url.clone();
        e.times = self.times.clone();
        e.custom_data.insert(WAS.into(), item(&self.sum));
        (*e).clone()
    }
}
/// Makes `s` the present state of an entry that exists. What it was before and
/// what `s` was before both go into its history.
fn put(db: &mut Database, id: EntryId, s: &State, before: &[State], keep_present: bool) {
    let most = db.meta.history_max_items.unwrap_or(10);
    let now = db.entry(id).expect("looked up before");
    let present = State::of(&now, false);
    let sums: Vec<_> = State::past(&now).into_iter().map(|p| p.sum).collect();
    let mut old: Vec<(String, Entry)> = vec![];
    if let Some(h) = &now.history {
        old.extend(sums.into_iter().zip(h.get_entries().iter().cloned()))
    }
    if keep_present && present.sum != s.sum {
        let mut e: Entry = (*now).clone();
        e.history = None;
        e.custom_data.retain(|n, _| !n.starts_with(MARK));
        old.push((present.sum.clone(), e))
    }
    for b in before.iter().filter(|b| b.sum != s.sum) {
        if !old.iter().any(|o| o.0 == b.sum) {
            old.push((b.sum.clone(), b.as_past(id)))
        }
    }
    // Oldest first, as in the file.
    old.sort_by_key(|o| o.1.times.last_modification);
    if most >= 0 {
        old.drain(..old.len().saturating_sub(most as usize));
    }
    let mut h = History::default();
    old.into_iter().rev().for_each(|o| h.add_entry(o.1));

    let mut e = db.entry_mut(id).expect("looked up before");
    e.history = Some(h);
    if let Some(files) = s
        .files
        .as_ref()
        .filter(|f| Some(*f) != present.files.as_ref())
    {
        for (name, _) in present.files.iter().flatten() {
            e.remove_attachment_by_name(name)
        }
        for (name, data) in files {
            e.add_attachment(name, data.clone());
        }
    }
    let favourite = e.tags.iter().any(|t| t == FAVOURITE);
    e.tags = s.tags.clone();
    if favourite {
        e.tags.push(FAVOURITE.into())
    }
    e.fields = s.fields.clone();
    e.override_url = s.url.clone();
    // Later than what was here, for the other devices of the same person.
    let after =
        present.when() + chrono::Duration::seconds((keep_present && present.sum != s.sum) as i64);
    e.times.last_modification = Some(s.when().max(after));
}
fn add(db: &mut Database, to: GroupId, id: EntryId, s: &State, before: &[State]) -> Result<()> {
    let mut g = db.group_mut(to).ok_or(Error::Gone)?;
    let mut e = g.add_entry_with_id(id).map_err(|_| Error::Check)?;
    e.times = s.times.clone();
    e.times.location_changed = Some(Times::now());
    db.deleted_objects.remove(&id.uuid());
    put(db, id, s, before, false);
    Ok(())
}
fn remove(db: &mut Database, id: EntryId) {
    if let Some(e) = db.entry_mut(id) {
        e.remove();
        db.deleted_objects.insert(id.uuid(), Some(Times::now()));
    }
}
impl Vault {
    /// For what several people share. The cover around it is the lock, so its
    /// own key costs nothing.
    pub fn shared(key: &str, name: &str) -> Self {
        let quick = Strength {
            memory: 1 << 20,
            rounds: 1,
        };
        let mut v = Self::blank(Key::from_parts(key, None), name, quick);
        v.db.meta.recyclebin_enabled = Some(false);
        v
    }
    /// The folders that others have too.
    pub fn folders(&self) -> Vec<Folder> {
        let all = self.db.iter_all_groups().filter_map(|g| {
            Some(Folder {
                group: g.id().uuid(),
                name: g.name.clone(),
                link: read(&g.custom_data, FOLDER)?.into(),
            })
        });
        let mut all: Vec<_> = all.collect();
        all.sort_by_key(|f| f.group);
        all
    }
    /// The folder with this group in it, or that it is.
    pub fn folder_of(&self, group: Uuid) -> Option<Uuid> {
        let mut at = Some(GroupId::from_uuid(group));
        while let Some(g) = at.and_then(|g| self.db.group(g)) {
            if g.custom_data.contains_key(FOLDER) {
                return Some(g.id().uuid());
            }
            at = g.parent().map(|p| p.id())
        }
        None
    }
    /// Neither everything, nor the bin, nor one folder within another.
    pub fn may_share(&self, group: Uuid) -> bool {
        let Some(g) = self.db.group(GroupId::from_uuid(group)) else {
            return false;
        };
        let top = g.id();
        let within = |f: &Folder| {
            let f = self.db.group(GroupId::from_uuid(f.group));
            f.is_some_and(|f| self.under(f.id(), top))
        };
        g.parent().is_some()
            && !self.in_bin(g)
            && self.folder_of(group).is_none()
            && !self.folders().iter().any(within)
    }
    fn under(&self, group: GroupId, top: GroupId) -> bool {
        let mut at = Some(group);
        while let Some(g) = at {
            if g == top {
                return true;
            }
            at = self.db.group(g).and_then(|g| g.parent().map(|p| p.id()))
        }
        false
    }
    /// From now on `exchange` keeps it the same for everybody with this link.
    pub fn share(&mut self, group: Uuid, link: &str) -> Result<()> {
        self.may_write()?;
        if !self.may_share(group) {
            return Err(Error::Gone);
        }
        let mut g = self
            .db
            .group_mut(GroupId::from_uuid(group))
            .ok_or(Error::Gone)?;
        g.custom_data.insert(FOLDER.into(), item(link));
        g.times.last_modification = Some(Times::now());
        self.rev += 1;
        Ok(())
    }
    /// A folder of somebody else. It is empty until the next `exchange`.
    pub fn join(&mut self, name: &str, link: &str) -> Result<Uuid> {
        if let Some(f) = self.folders().iter().find(|f| f.link == link) {
            return Ok(f.group);
        }
        let group = self.add_group(self.root(), name)?;
        self.share(group, link)?;
        Ok(group)
    }
    /// It becomes an ordinary folder of this vault. Everything in it stays.
    pub fn unshare(&mut self, group: Uuid) -> Result<()> {
        self.may_write()?;
        let mut g = self
            .db
            .group_mut(GroupId::from_uuid(group))
            .ok_or(Error::Gone)?;
        g.custom_data.remove(FOLDER);
        g.times.last_modification = Some(Times::now());
        let mark = format!("{MARK}{group}");
        self.db.foreach_entry_mut(|mut e| {
            e.custom_data.remove(&mark);
        });
        self.rev += 1;
        Ok(())
    }
    /// Brings a folder and what the others have of it together. Afterwards both
    /// are the same. `shared` goes to the server if this returns true. Nothing
    /// here may be kept before it is there.
    pub fn exchange(&mut self, group: Uuid, shared: &mut Self) -> Result<bool> {
        self.may_write()?;
        let top = GroupId::from_uuid(group);
        let there = self.db.group(top).ok_or(Error::Gone)?;
        if !there.custom_data.contains_key(FOLDER) {
            return Err(Error::Gone);
        }
        let since = there.times.creation.unwrap_or_default();
        let mark = format!("{MARK}{group}");
        let root = shared.db.root().id();
        let (mut mine, mut theirs) = (false, false);
        let ids: Vec<_> = self.db.iter_all_entries().map(|e| e.id()).collect();
        for id in ids {
            let e = self.db.entry(id).ok_or(Error::Check)?;
            let known = read(&e.custom_data, &mark).map(str::to_owned);
            let inside = self.under(e.parent().id(), top);
            let other = shared.db.entry(id);
            if !inside && known.is_none() && other.is_none() {
                continue;
            }
            if let (false, true) = (inside, known.is_some()) {
                // Taken out here.
                if other.is_some() {
                    remove(&mut shared.db, id);
                    theirs = true
                }
                let mut e = self.db.entry_mut(id).ok_or(Error::Check)?;
                e.custom_data.remove(&mark);
                mine = true;
                continue;
            }
            let here = State::of(&e, false);
            let past = State::past(&e);
            let Some(other) = other else {
                let gone = shared.db.deleted_objects.get(&id.uuid());
                let changed = gone.is_some_and(|w| Some(here.when()) > *w);
                if known.as_ref() == Some(&here.sum) && gone.is_some()
                    || known.is_some() && gone.is_some() && !changed
                {
                    // Taken out by somebody else. Here it can still be found.
                    let bin = self.make_bin();
                    let mut e = self.db.entry_mut(id).ok_or(Error::Check)?;
                    e.custom_data.remove(&mark);
                    let _ = e.move_to(bin);
                    e.times.location_changed = Some(Times::now());
                    mine = true
                } else {
                    add(&mut shared.db, root, id, &here, &past)?;
                    theirs = true;
                    mine |= self.note_mark(id, &mark, &here.sum)
                }
                continue;
            };
            if !inside {
                // Brought back by somebody else, from the bin for example.
                let mut e = self.db.entry_mut(id).ok_or(Error::Check)?;
                let _ = e.move_to(top);
                e.times.location_changed = Some(Times::now());
                mine = true
            }
            let (now, before) = (State::of(&other, false), State::past(&other));
            if here.sum == now.sum {
                mine |= self.note_mark(id, &mark, &here.sum);
                continue;
            }
            let had = |all: &[State], s: &State| all.iter().any(|p| p.sum == s.sum);
            let changed = |s: &State| known.as_ref() != Some(&s.sum);
            let (ours, copy) = match (changed(&here), changed(&now)) {
                (true, false) => (true, false),
                (false, true) => (false, false),
                _ => match (had(&past, &now), had(&before, &here)) {
                    (true, false) => (true, false),
                    (false, true) => (false, false),
                    (both, _) => (here.when() >= now.when(), !both),
                },
            };
            let (win, lost) = if ours { (&here, &now) } else { (&now, &here) };
            if ours {
                put(&mut shared.db, id, win, &past, true);
                theirs = true
            } else {
                put(&mut self.db, id, win, &before, true);
                mine = true
            }
            mine |= self.note_mark(id, &mark, &win.sum);
            if copy {
                // Neither knew of the other. Nobody loses anything.
                let mut lost = lost.clone();
                let title = lost.fields.get(fields::TITLE).map(|t| t.get().as_str());
                let title = format!("{} (andere Fassung)", title.unwrap_or_default());
                lost.fields
                    .insert(fields::TITLE.into(), Value::Unprotected(title));
                lost.sum = lost.count();
                let new = EntryId::from_uuid(Uuid::new_v4());
                add(&mut self.db, top, new, &lost, &[])?;
                add(&mut shared.db, root, new, &lost, &[])?;
                self.note_mark(new, &mark, &lost.sum);
                (mine, theirs) = (true, true)
            }
        }
        let here: HashSet<_> = self.db.iter_all_entries().map(|e| e.id()).collect();
        let new: Vec<_> = shared.db.iter_all_entries().map(|e| e.id()).collect();
        for id in new.into_iter().filter(|id| !here.contains(id)) {
            let e = shared.db.entry(id).ok_or(Error::Check)?;
            let (now, before) = (State::of(&e, false), State::past(&e));
            let gone = self.db.deleted_objects.get(&id.uuid()).copied().flatten();
            // Deletions from before this folder came here do not count.
            if gone.is_some_and(|w| w >= now.when() && w >= since) {
                remove(&mut shared.db, id);
                theirs = true;
                continue;
            }
            add(&mut self.db, top, id, &now, &before)?;
            self.note_mark(id, &mark, &now.sum);
            mine = true
        }
        if mine {
            self.db.remove_unused_attachments();
            self.rev += 1
        }
        if theirs {
            shared.db.remove_unused_attachments();
            shared.rev += 1
        }
        Ok(theirs)
    }
    fn note_mark(&mut self, id: EntryId, mark: &str, sum: &str) -> bool {
        let Some(mut e) = self.db.entry_mut(id) else {
            return false;
        };
        let new = read(&e.custom_data, mark) != Some(sum);
        if new {
            e.custom_data.insert(mark.into(), item(sum));
        }
        new
    }
}
