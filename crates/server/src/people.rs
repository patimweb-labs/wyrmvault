//! Who has an account, and who may get one. One small file for each.
use crate::store::{Store, hash, random, write};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use subtle::ConstantTimeEq;

const DAYS: u64 = 7;

#[derive(Serialize, Deserialize, Clone)]
pub struct Person {
    pub name: String,
    /// The checksum of what the password shows, never that itself.
    login: String,
    /// The secret of the vault, for the password alone.
    pub wrapped: String,
    pub vault: String,
    pub admin: bool,
    pub since: u64,
}
#[derive(Serialize, Deserialize, Clone)]
pub struct Invitation {
    pub name: String,
    pub until: u64,
}
/// What an app sends about its account.
#[derive(Clone)]
pub struct Record {
    pub name: String,
    login: String,
    wrapped: String,
}
/// Why somebody may get an account.
#[derive(Clone)]
pub enum Why {
    /// The very first one knows the password of the server.
    First,
    Invited(String),
    /// Only for one that exists.
    Nothing,
}
#[derive(Debug, PartialEq, Eq)]
pub enum No {
    Taken,
    Closed,
    Expired,
}
pub fn now() -> u64 {
    let t = SystemTime::now().duration_since(UNIX_EPOCH);
    t.map_or(0, |t| t.as_secs())
}
fn is_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
/// The same rule as in the app.
fn is_name(n: &str) -> bool {
    let good = |c: char| c.is_alphanumeric() || " ._-@+".contains(c);
    (2..=60).contains(&n.chars().count())
        && n.chars().all(good)
        && n == n.trim()
        && n == n.to_lowercase()
}
pub fn name(hexed: &str) -> Option<String> {
    let n = String::from_utf8(hex::decode(hexed).ok()?).ok()?;
    is_name(&n).then_some(n)
}
impl Record {
    pub fn read(s: &str) -> Option<Self> {
        let mut p = s.split('.');
        let (n, login, wrapped) = (p.next()?, p.next()?, p.next()?);
        let whole = p.next().is_none() && is_hex(login, 64) && is_hex(wrapped, 144);
        whole.then_some(())?;
        Some(Self {
            name: name(n)?,
            login: hex::encode(hash(login.as_bytes())),
            wrapped: wrapped.into(),
        })
    }
}
fn all<T: for<'a> Deserialize<'a>>(dir: PathBuf) -> io::Result<Vec<(PathBuf, T)>> {
    let mut all = vec![];
    for e in fs::read_dir(dir)? {
        let path = e?.path();
        if path.extension().is_some_and(|e| e == "json") {
            let one = serde_json::from_slice(&fs::read(&path)?)?;
            all.push((path, one))
        }
    }
    Ok(all)
}
/// Leads somebody to a shared folder, once.
#[derive(Serialize, Deserialize)]
struct Ticket {
    access: String,
    cover: String,
    until: u64,
}
/// More than anybody needs in a week.
const TICKETS: usize = 500;
/// Everything here is called by `Store` or with its lock held.
impl Store {
    fn people_dir(&self) -> PathBuf {
        self.dir.join("konten")
    }
    fn invited_dir(&self) -> PathBuf {
        self.dir.join("einladungen")
    }
    pub(crate) fn prepare_people(&self) -> io::Result<()> {
        fs::create_dir_all(self.people_dir())?;
        fs::create_dir_all(self.invited_dir())?;
        fs::create_dir_all(self.tickets_dir())
    }
    fn tickets_dir(&self) -> PathBuf {
        self.dir.join("teilen")
    }
    fn file_of(&self, name: &str) -> String {
        format!("{}.json", hex::encode(&hash(name.as_bytes())[..16]))
    }
    fn person(&self, name: &str) -> io::Result<Option<Person>> {
        match fs::read(self.people_dir().join(self.file_of(name))) {
            Ok(d) => Ok(Some(serde_json::from_slice(&d)?)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn keep_person(&self, p: &Person) -> io::Result<()> {
        let data = serde_json::to_vec(p)?;
        write(&self.people_dir(), &self.file_of(&p.name), &data)
    }
    pub fn people(&self) -> io::Result<Vec<Person>> {
        let mut p: Vec<Person> = all(self.people_dir())?.into_iter().map(|p| p.1).collect();
        p.sort_by_key(|p| (p.since, p.name.clone()));
        Ok(p)
    }
    /// Nobody is there yet who could invite others.
    pub fn is_new(&self) -> io::Result<bool> {
        Ok(!self.people()?.iter().any(|p| p.admin))
    }
    pub fn log_in(&self, name: &str, login: &str) -> io::Result<Option<Person>> {
        let given = hex::encode(hash(login.as_bytes()));
        let p = self.person(name)?;
        // The same work whether the name exists or not.
        let known = p.as_ref().map_or("", |p| &p.login);
        let right: bool = known.as_bytes().ct_eq(given.as_bytes()).into();
        Ok(p.filter(|_| right))
    }
    /// Before the vault itself is written: whether that is allowed.
    pub(crate) fn settle(
        &self,
        vault: &str,
        r: &Record,
        why: &Why,
    ) -> io::Result<Result<Person, No>> {
        let mine = self.people()?.into_iter().find(|p| p.vault == vault);
        let there = self.person(&r.name)?;
        let person = |admin, since| Person {
            name: r.name.clone(),
            login: r.login.clone(),
            wrapped: r.wrapped.clone(),
            vault: vault.into(),
            admin,
            since,
        };
        if let Some(m) = mine {
            return Ok(match m.name == r.name {
                true => Ok(person(m.admin, m.since)),
                false => Err(No::Taken),
            });
        }
        let first = match why {
            Why::First if self.is_new()? => true,
            Why::Invited(i) if self.invitation(i)?.is_some() => false,
            Why::Invited(_) => return Ok(Err(No::Expired)),
            _ => return Ok(Err(No::Closed)),
        };
        Ok(match there {
            Some(_) => Err(No::Taken),
            None => Ok(person(first, now())),
        })
    }
    pub(crate) fn welcome(&self, p: &Person, why: &Why) -> io::Result<()> {
        let known = self.person(&p.name)?;
        if known.is_none_or(|k| (k.login, k.wrapped) != (p.login.clone(), p.wrapped.clone())) {
            self.keep_person(p)?
        }
        if let Why::Invited(i) = why {
            let _ = fs::remove_file(self.invited_dir().join(self.file_of(i)));
        }
        Ok(())
    }
    pub(crate) fn forget_owner(&self, vault: &str) -> io::Result<()> {
        for (path, p) in all::<Person>(self.people_dir())? {
            if p.vault == vault {
                fs::remove_file(path)?
            }
        }
        Ok(())
    }
    /// Valid ones only. The others go away.
    pub fn invitations(&self) -> io::Result<Vec<(String, Invitation)>> {
        let mut good = vec![];
        for (path, i) in all::<Invitation>(self.invited_dir())? {
            if i.until < now() {
                let _ = fs::remove_file(path);
            } else if let Some(id) = path.file_stem().and_then(|s| s.to_str()) {
                good.push((id.to_owned(), i))
            }
        }
        good.sort_by(|a, b| a.1.name.cmp(&b.1.name));
        Ok(good)
    }
    pub fn invitation(&self, token: &str) -> io::Result<Option<Invitation>> {
        match fs::read(self.invited_dir().join(self.file_of(token))) {
            Ok(d) => {
                let i: Invitation = serde_json::from_slice(&d)?;
                Ok(Some(i).filter(|i| i.until >= now()))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    /// Returns what goes into the address. Only its checksum stays here.
    pub fn invite(&self, name: &str) -> io::Result<Result<String, No>> {
        let _one = self.lock();
        if self.person(name)?.is_some() {
            return Ok(Err(No::Taken));
        }
        // A new one replaces the old one.
        for (path, i) in all::<Invitation>(self.invited_dir())? {
            if i.name == name {
                fs::remove_file(path)?
            }
        }
        let token = random()?;
        let i = Invitation {
            name: name.into(),
            until: now() + DAYS * 24 * 3600,
        };
        write(
            &self.invited_dir(),
            &self.file_of(&token),
            &serde_json::to_vec(&i)?,
        )?;
        Ok(Ok(token))
    }
    /// False if there are too many.
    pub fn leave_ticket(&self, id: &str, token: &str, cover: &[u8]) -> io::Result<bool> {
        let _one = self.lock();
        let mut there = 0;
        for (path, t) in all::<Ticket>(self.tickets_dir())? {
            match t.until < now() {
                true => fs::remove_file(path)?,
                false => there += 1,
            }
        }
        let name = self.file_of(id);
        if there >= TICKETS || self.tickets_dir().join(&name).exists() {
            return Ok(false);
        }
        let t = Ticket {
            access: hex::encode(hash(token.as_bytes())),
            cover: hex::encode(cover),
            until: now() + DAYS * 24 * 3600,
        };
        write(&self.tickets_dir(), &name, &serde_json::to_vec(&t)?)?;
        Ok(true)
    }
    /// With `used` it is gone afterwards.
    pub fn ticket(&self, id: &str, token: &str, used: bool) -> io::Result<Option<Vec<u8>>> {
        let _one = self.lock();
        let path = self.tickets_dir().join(self.file_of(id));
        let t: Ticket = match fs::read(&path) {
            Ok(d) => serde_json::from_slice(&d)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let given = hex::encode(hash(token.as_bytes()));
        let right: bool = t.access.as_bytes().ct_eq(given.as_bytes()).into();
        if !right || t.until < now() {
            return Ok(None);
        }
        if used {
            fs::remove_file(path)?
        }
        hex::decode(t.cover).map(Some).map_err(io::Error::other)
    }
    pub fn uninvite(&self, id: &str) -> io::Result<()> {
        let _one = self.lock();
        match is_hex(id, 32) {
            true => fs::remove_file(self.invited_dir().join(format!("{id}.json"))),
            false => Ok(()),
        }
    }
    /// With the vault. Admins only leave by themselves.
    pub fn dismiss(&self, name: &str) -> io::Result<bool> {
        let vault = match self.person(name)? {
            Some(p) if !p.admin => p.vault,
            _ => return Ok(false),
        };
        self.remove(&vault)?;
        Ok(true)
    }
}
