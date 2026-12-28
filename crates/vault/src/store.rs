//! One vault file: how it is opened and how it is replaced.
use crate::guard;
use keepass::config::{DatabaseVersion, KdfConfig};
use keepass::{Database, DatabaseKey, db::DatabaseOpenError};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use zeroize::Zeroizing;

pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Error {
    NoVault,
    Damaged,
    /// The file wants more memory or time than any honest one.
    TooMuch,
    Password,
    Unreadable,
    Exists,
    ReadOnly,
    /// Somebody else has written the file since it was opened.
    Changed,
    Busy,
    Write,
    /// What was written could not be read again. The old file is still there.
    Check,
    Library,
    Gone,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Self::NoVault => "Das ist kein Tresor im KDBX-Format",
            Self::Damaged => "Die Datei ist beschädigt",
            Self::TooMuch => "Die Datei verlangt ungewöhnlich viel Speicher oder Rechenzeit",
            Self::Password => "Das Masterpasswort oder die Schlüsseldatei stimmt nicht",
            Self::Unreadable => "Die Datei lässt sich nicht lesen",
            Self::Exists => "Diese Datei gibt es schon",
            Self::ReadOnly => "Dieser Tresor ist schreibgeschützt",
            Self::Changed => "Ein anderes Programm hat den Tresor geändert",
            Self::Busy => "Ein anderes Programm speichert den Tresor gerade",
            Self::Write => "Speichern nicht möglich. Die bisherige Datei ist unverändert",
            Self::Check => {
                "Die neue Datei ließ sich nicht prüfen. Die bisherige Datei ist unverändert"
            }
            Self::Library => "Diese Art von Tresor wird nicht unterstützt",
            Self::Gone => "Den Eintrag gibt es nicht mehr",
        })
    }
}
impl std::error::Error for Error {}

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Access {
    Full,
    /// An older format.
    Old,
    /// Names of what this program would not write back.
    Lossy(Vec<String>),
}
/// How long an attacker, and you, have to calculate for one try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Strength {
    pub memory: u64,
    pub rounds: u64,
}
impl Strength {
    /// Half a second on this device, but never less than three rounds. OWASP asks
    /// for 46 MiB and one round at least.
    pub fn fitting() -> Result<Self> {
        let one = |rounds| Self {
            memory: 256 << 20,
            rounds,
        };
        let took = measure(one(1))?.as_secs_f64().max(0.001);
        Ok(one(((0.5 / took) as u64).clamp(3, 10)))
    }
}
/// Time for one unlock with these settings.
pub fn measure(s: Strength) -> Result<Duration> {
    let mut db = Database::with_config(guard::config(s.memory, s.rounds));
    db.meta.generator = None;
    let began = Instant::now();
    let key = DatabaseKey::new().with_password("x");
    db.save(&mut vec![], key).map_err(|_| Error::Library)?;
    Ok(began.elapsed())
}
/// An earlier state of the vault that is still there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub path: PathBuf,
    pub when: SystemTime,
    pub size: u64,
}
/// How many earlier states are kept.
const KEPT: usize = 20;

#[derive(Clone)]
struct Key {
    password: Zeroizing<String>,
    file: Option<Zeroizing<Vec<u8>>>,
}
impl Key {
    fn get(&self) -> Result<DatabaseKey> {
        let mut k = DatabaseKey::new();
        if !self.password.is_empty() || self.file.is_none() {
            k = k.with_password(&self.password)
        }
        match &self.file {
            Some(f) => k.with_keyfile(&mut &f[..]).map_err(|_| Error::Password),
            None => Ok(k),
        }
    }
}
/// The opened vault. Dropping it is what locking means. A clone can be saved in
/// the background.
#[derive(Clone)]
pub struct Vault {
    path: PathBuf,
    pub(crate) db: Database,
    key: Key,
    /// Of the file as it was read or written last.
    seen: [u8; 32],
    access: Access,
    pub(crate) dirty: bool,
}
fn sum(b: &[u8]) -> [u8; 32] {
    Sha256::digest(b).into()
}
fn read(path: &Path) -> Result<Vec<u8>> {
    let mut f = File::open(path).map_err(|_| Error::Unreadable)?;
    let mut data = vec![];
    let most = guard::LARGEST + 1;
    Read::by_ref(&mut f)
        .take(most)
        .read_to_end(&mut data)
        .map_err(|_| Error::Unreadable)?;
    if data.len() as u64 == most {
        return Err(Error::TooMuch);
    }
    Ok(data)
}
fn why(e: DatabaseOpenError) -> Error {
    match e {
        DatabaseOpenError::Key(_) => Error::Password,
        DatabaseOpenError::UnsupportedVersion => Error::Library,
        _ => Error::Damaged,
    }
}
impl Vault {
    pub fn create(path: &Path, password: &str, name: &str, s: Strength) -> Result<Self> {
        if std::fs::symlink_metadata(path).is_ok() {
            return Err(Error::Exists);
        }
        let mut db = Database::with_config(guard::config(s.memory, s.rounds));
        db.meta.generator = Some("WyrmVault".into());
        db.meta.database_name = Some(name.into());
        db.meta.memory_protection = Some(Default::default());
        db.meta.history_max_items = Some(10);
        db.meta.recyclebin_enabled = Some(true);
        db.root_mut().name = name.into();
        let key = Key {
            password: Zeroizing::new(password.into()),
            file: None,
        };
        let mut v = Self {
            path: path.into(),
            db,
            key,
            seen: [0; 32],
            access: Access::Full,
            dirty: true,
        };
        v.write(path, false)?;
        v.path = path.canonicalize().map_err(|_| Error::Unreadable)?;
        Ok(v)
    }
    pub fn open(path: &Path, password: &str, key_file: Option<&Path>) -> Result<Self> {
        // The file itself, so that saving does not replace a link to it.
        let path = path.canonicalize().map_err(|_| Error::Unreadable)?;
        let data = read(&path)?;
        guard::header(&data)?;
        let key = Key {
            password: Zeroizing::new(password.into()),
            file: key_file.map(|p| read(p).map(Zeroizing::new)).transpose()?,
        };
        let (k1, k2) = (key.get()?, key.get()?);
        // Both have to calculate the key, so they do it side by side.
        let (db, xml) = std::thread::scope(|s| {
            let xml = s.spawn(|| Database::get_xml(&mut &data[..], k1).map(Zeroizing::new));
            (Database::parse(&data, k2), xml.join())
        });
        let db = db.map_err(why)?;
        let xml = xml.map_err(|_| Error::Damaged)?.map_err(why)?;
        let access = match db.config.version {
            DatabaseVersion::KDB4(0 | 1) => match guard::losses(&xml, &db)? {
                l if l.is_empty() => Access::Full,
                l => Access::Lossy(l),
            },
            _ => Access::Old,
        };
        Ok(Self {
            seen: sum(&data),
            path,
            db,
            key,
            access,
            dirty: false,
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn name(&self) -> String {
        let name = self.db.meta.database_name.clone();
        let file = || self.path.file_stem().map(|s| s.to_string_lossy().into());
        name.filter(|n| !n.trim().is_empty())
            .or_else(file)
            .unwrap_or_default()
    }
    pub fn access(&self) -> &Access {
        &self.access
    }
    pub(crate) fn may_write(&self) -> Result<()> {
        match self.access {
            Access::Full => Ok(()),
            _ => Err(Error::ReadOnly),
        }
    }
    pub fn dirty(&self) -> bool {
        self.dirty
    }
    /// Such as "Argon2id, 64 MiB, 10".
    pub fn protection(&self) -> String {
        match &self.db.config.kdf_config {
            KdfConfig::Aes { rounds } => format!("AES-KDF, {rounds}"),
            KdfConfig::Argon2 {
                iterations, memory, ..
            } => format!("Argon2d, {} MiB, {iterations}", memory >> 20),
            KdfConfig::Argon2id {
                iterations, memory, ..
            } => format!("Argon2id, {} MiB, {iterations}", memory >> 20),
            _ => String::new(),
        }
    }
    /// Whether the file is still the one that was opened.
    pub fn untouched(&self) -> Result<bool> {
        Ok(sum(&read(&self.path)?) == self.seen)
    }
    pub fn is_password(&self, typed: &str) -> bool {
        // Both are on this side of the lock, so timing tells nobody anything.
        *self.key.password == *typed
    }
    /// Applies with the next saving. Earlier versions keep the old one.
    pub fn set_password(&mut self, new: &str) -> Result<()> {
        self.may_write()?;
        self.key.password = Zeroizing::new(new.into());
        self.db.meta.master_key_changed = Some(keepass::db::Times::now());
        self.dirty = true;
        Ok(())
    }
    pub fn save(&mut self) -> Result<()> {
        self.may_write()?;
        let path = self.path.clone();
        self.write(&path, true)
    }
    /// An encrypted copy, for instance on a stick. Checked like the vault itself.
    pub fn copy_to(&self, to: &Path) -> Result<()> {
        if std::fs::symlink_metadata(to).is_ok() {
            return Err(Error::Exists);
        }
        let data = read(&self.path)?;
        if sum(&data) != self.seen {
            return Err(Error::Changed);
        }
        let tmp = Tmp::new(to)?;
        tmp.fill(&data)?;
        if read(&tmp.0)? != data {
            return Err(Error::Check);
        }
        tmp.put(to, false)
    }
    /// Everything is written and read back before the old file is replaced.
    fn write(&mut self, path: &Path, replace: bool) -> Result<()> {
        let mut db = self.db.clone();
        db.upgrade().map_err(|_| Error::ReadOnly)?;
        let mut data = vec![];
        db.save(&mut data, self.key.get()?)
            .map_err(|_| Error::Library)?;
        let _lock = Lock::new(path)?;
        if replace {
            match read(path) {
                Ok(old) if sum(&old) == self.seen => (),
                _ => return Err(Error::Changed),
            }
        }
        sweep(path);
        let tmp = Tmp::new(path)?;
        tmp.fill(&data)?;
        let again = read(&tmp.0)?;
        let new = Database::parse(&again, self.key.get()?).map_err(|_| Error::Check)?;
        if again != data || !guard::same(&new, &db) {
            return Err(Error::Check);
        }
        if replace {
            keep(path)?;
            // Checked again, the calculation takes a moment.
            if sum(&read(path)?) != self.seen {
                return Err(Error::Changed);
            }
        }
        tmp.put(path, replace)?;
        (self.db, self.seen, self.dirty) = (new, sum(&data), false);
        Ok(())
    }
    /// Newest first.
    pub fn versions(&self) -> Vec<Version> {
        versions(&self.path)
    }
}
/// Next to the vault, so that a backup of the folder has them too.
fn shelf(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".versionen");
    path.with_file_name(name)
}
fn versions(path: &Path) -> Vec<Version> {
    let Ok(all) = std::fs::read_dir(shelf(path)) else {
        return vec![];
    };
    let mut all: Vec<_> = all
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.is_file())?;
            let path = e.path();
            path.extension().filter(|x| *x == "kdbx")?;
            Some(Version {
                path,
                when: m.modified().ok()?,
                size: m.len(),
            })
        })
        .collect();
    // The names begin with the time.
    all.sort_by(|a, b| b.path.cmp(&a.path));
    all
}
/// Puts a copy of the present file on the shelf.
fn keep(path: &Path) -> Result<()> {
    let shelf = shelf(path);
    let mut make = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    if !shelf.is_dir() {
        make.create(&shelf).map_err(|_| Error::Write)?
    }
    let data = read(path)?;
    let when = chrono::Utc::now().format("%Y-%m-%d %H-%M-%S-%3f");
    let to = shelf.join(format!("{when}.kdbx"));
    let tmp = Tmp::new(&to)?;
    tmp.fill(&data)?;
    tmp.put(&to, false)?;
    for old in versions(path).iter().skip(KEPT) {
        let _ = std::fs::remove_file(&old.path);
    }
    Ok(())
}
/// Left over by a program that was killed. Younger ones may be in use.
fn sweep(path: &Path) {
    let all = path.parent().and_then(|p| std::fs::read_dir(p).ok());
    for e in all.into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let ours = name.starts_with(".wyrmvault-") && name.ends_with(".tmp");
        let age = e.metadata().and_then(|m| m.modified()).ok();
        let old = age.and_then(|t| t.elapsed().ok());
        if ours && old.is_some_and(|o| o > Duration::from_secs(3600)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}
/// A file that vanishes unless it gets its name.
struct Tmp(PathBuf);
impl Tmp {
    fn new(beside: &Path) -> Result<Self> {
        let mut r = [0; 6];
        getrandom::fill(&mut r).map_err(|_| Error::Write)?;
        let r: String = r.iter().map(|b| format!("{b:02x}")).collect();
        Ok(Self(beside.with_file_name(format!(".wyrmvault-{r}.tmp"))))
    }
    fn fill(&self, data: &[u8]) -> Result<()> {
        let mut o = OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let mut f = o.open(&self.0).map_err(|_| Error::Write)?;
        f.write_all(data).map_err(|_| Error::Write)?;
        f.sync_all().map_err(|_| Error::Write)
    }
    fn put(self, to: &Path, replace: bool) -> Result<()> {
        if !replace && std::fs::symlink_metadata(to).is_ok() {
            return Err(Error::Exists);
        }
        std::fs::rename(&self.0, to).map_err(|_| Error::Write)?;
        // So that the new name survives a power cut.
        #[cfg(unix)]
        if let Some(d) = to.parent().and_then(|p| File::open(p).ok()) {
            let _ = d.sync_all();
        }
        Ok(())
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
/// Held while saving. The check for foreign changes covers other programs.
struct Lock(PathBuf, #[allow(dead_code)] File);
impl Lock {
    fn new(path: &Path) -> Result<Self> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let at = path.with_file_name(format!(".{name}.wyrmvault-lock"));
        let f = File::create(&at).map_err(|_| Error::Write)?;
        match f.try_lock() {
            Err(TryLockError::WouldBlock) => Err(Error::Busy),
            // Some network drives cannot do it.
            _ => Ok(Self(at, f)),
        }
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
