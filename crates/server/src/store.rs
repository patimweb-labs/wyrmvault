//! Covers on the disk: one folder for each vault, one file for each version.
use crate::people::{No, Person, Record, Why};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use subtle::ConstantTimeEq;

const ACCESS: &str = "zugang";
const END: &str = "tresor";

pub struct Store {
    pub(crate) dir: PathBuf,
    /// How many versions of each vault stay.
    keep: usize,
    /// Comparing and writing are one step, for everybody.
    one: Mutex<()>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Put {
    Done(String),
    /// Somebody else has written, or it exists already.
    Stale,
    Gone,
    No(No),
}
/// The account that comes with a vault.
pub type Who = Option<(Record, Why)>;
pub fn hash(s: &[u8]) -> [u8; 32] {
    Sha256::digest(s).into()
}
/// 32 digits as the app makes them, so never a path.
pub fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
pub(crate) fn random() -> io::Result<String> {
    let mut b = [0; 12];
    getrandom::fill(&mut b).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(hex::encode(b))
}
fn sync_dir(dir: &Path) -> io::Result<()> {
    match cfg!(unix) {
        true => File::open(dir)?.sync_all(),
        false => Ok(()),
    }
}
/// Complete or not at all, also when the power goes.
pub(crate) fn write(dir: &Path, name: &str, data: &[u8]) -> io::Result<()> {
    let tmp = dir.join(format!(".{}.tmp", random()?));
    let done = File::create_new(&tmp).and_then(|mut f| {
        f.write_all(data)?;
        f.sync_all()?;
        fs::rename(&tmp, dir.join(name))
    });
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done?;
    sync_dir(dir)
}
fn etag(n: u64, data: &[u8]) -> String {
    format!("\"{n}-{}\"", hex::encode(&hash(data)[..12]))
}
/// Oldest first.
fn versions(dir: &Path) -> io::Result<Vec<(u64, PathBuf)>> {
    let mut all = vec![];
    for e in fs::read_dir(dir)? {
        let path = e?.path();
        let stem = path.file_stem().and_then(|s| s.to_str());
        let n = stem.and_then(|s| s.parse().ok());
        if let (Some(n), true) = (n, path.extension().is_some_and(|e| e == END)) {
            all.push((n, path))
        }
    }
    all.sort();
    Ok(all)
}
impl Store {
    pub fn new(dir: PathBuf, keep: usize) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        // Left over from a crash.
        for e in fs::read_dir(&dir)?.flatten() {
            if e.file_name().to_string_lossy().starts_with(".weg-") {
                let _ = fs::remove_dir_all(e.path());
            }
        }
        let s = Self {
            dir,
            keep: keep.max(1),
            one: Mutex::new(()),
        };
        s.prepare_people()?;
        Ok(s)
    }
    fn check(&self, id: &str, who: &Who) -> io::Result<Result<Option<Person>, No>> {
        match who {
            Some((r, why)) => Ok(self.settle(id, r, why)?.map(Some)),
            None => Ok(Ok(None)),
        }
    }
    fn greet(&self, p: Option<Person>, who: &Who) -> io::Result<()> {
        match (p, who) {
            (Some(p), Some((_, why))) => self.welcome(&p, why),
            _ => Ok(()),
        }
    }
    pub(crate) fn lock(&self) -> MutexGuard<'_, ()> {
        self.one.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Whether this token belongs to this vault. An unknown vault looks the same.
    pub fn allowed(&self, id: &str, token: &str) -> bool {
        let known = is_id(id)
            .then(|| fs::read_to_string(self.dir.join(id).join(ACCESS)).ok())
            .flatten();
        let given = hex::encode(hash(token.as_bytes()));
        let known = known.unwrap_or_default();
        known.trim().as_bytes().ct_eq(given.as_bytes()).into()
    }
    pub fn get(&self, id: &str) -> io::Result<Option<(String, Vec<u8>)>> {
        let _one = self.lock();
        let Some((n, path)) = versions(&self.dir.join(id))?.pop() else {
            return Ok(None);
        };
        let data = fs::read(path)?;
        Ok(Some((etag(n, &data), data)))
    }
    pub fn create(&self, id: &str, token: &str, who: &Who, data: &[u8]) -> io::Result<Put> {
        let _one = self.lock();
        let dir = self.dir.join(id);
        if dir.exists() {
            return Ok(Put::Stale);
        }
        let person = match self.check(id, who)? {
            Ok(p) => p,
            Err(no) => return Ok(Put::No(no)),
        };
        let new = self.dir.join(format!(".weg-{}", random()?));
        fs::create_dir(&new)?;
        let access = hex::encode(hash(token.as_bytes()));
        let done = write(&new, ACCESS, access.as_bytes())
            .and_then(|_| write(&new, &format!("{:012}.{END}", 1), data))
            .and_then(|_| fs::rename(&new, &dir));
        if done.is_err() {
            let _ = fs::remove_dir_all(&new);
        }
        done?;
        sync_dir(&self.dir)?;
        if let Err(e) = self.greet(person, who) {
            // Nobody would ever find it.
            let _ = fs::remove_dir_all(&dir);
            return Err(e);
        }
        Ok(Put::Done(etag(1, data)))
    }
    pub fn put(&self, id: &str, known: &str, who: &Who, data: &[u8]) -> io::Result<Put> {
        let _one = self.lock();
        let dir = self.dir.join(id);
        if !dir.exists() {
            return Ok(Put::Gone);
        }
        let all = versions(&dir)?;
        let Some((n, last)) = all.last() else {
            return Ok(Put::Gone);
        };
        if etag(*n, &fs::read(last)?) != known {
            return Ok(Put::Stale);
        }
        match self.check(id, who)? {
            // First the account: if it ends here, the app sends both again.
            Ok(p) => self.greet(p, who)?,
            Err(no) => return Ok(Put::No(no)),
        }
        write(&dir, &format!("{:012}.{END}", n + 1), data)?;
        for (_, old) in all.iter().rev().skip(self.keep - 1) {
            let _ = fs::remove_file(old);
        }
        Ok(Put::Done(etag(n + 1, data)))
    }
    pub fn remove(&self, id: &str) -> io::Result<()> {
        let _one = self.lock();
        let away = self.dir.join(format!(".weg-{}", random()?));
        self.forget_owner(id)?;
        fs::rename(self.dir.join(id), &away)?;
        fs::remove_dir_all(away)?;
        sync_dir(&self.dir)
    }
}
