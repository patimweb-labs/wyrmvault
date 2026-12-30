//! One vault file: how it is opened and how it is replaced.
use crate::guard;
use keepass::config::{DatabaseVersion, KdfConfig, OuterCipherConfig};
use keepass::{Database, DatabaseKey, db::DatabaseOpenError};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs::{File, TryLockError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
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
    /// The second factor is not there, such as a stick that is not plugged in.
    KeyFile,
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
    Otp,
    Qr,
    /// Exports of others.
    Sealed,
    Foreign,
    /// Between the devices.
    Code,
    Address,
    Offline,
    NotThere,
    Refused,
    Later,
    TooBig,
    Server,
    Forged,
    OtherKey,
    /// With accounts.
    Name,
    Login,
    Taken,
    Invitation,
    Closed,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Self::NoVault => "Das ist kein Tresor im KDBX-Format",
            Self::Damaged => "Die Datei ist beschädigt",
            Self::TooMuch => "Die Datei verlangt ungewöhnlich viel Speicher oder Rechenzeit",
            Self::Password => "Das Masterpasswort oder die Schlüsseldatei stimmt nicht",
            Self::Unreadable => "Die Datei lässt sich nicht lesen",
            Self::KeyFile => "Die Schlüsseldatei ist nicht da. Steckt der Stick?",
            Self::Exists => "Diese Datei gibt es schon",
            Self::ReadOnly => "Dieser Tresor ist schreibgeschützt",
            Self::Changed => "Ein anderes Programm hat den Tresor geändert",
            Self::Busy => "Ein anderes Programm speichert den Tresor gerade",
            Self::Write => "Speichern nicht möglich. Die bisherige Datei ist unverändert",
            Self::Check => {
                "Die neue Datei ließ sich nicht prüfen. Die bisherige Datei ist unverändert"
            }
            Self::Library => "Diese Art von Tresor wird nicht unterstützt",
            Self::Otp => "Das ist kein Schlüssel für Authenticator-Codes",
            Self::Qr => "Kein QR-Code für Authenticator-Codes gefunden",
            Self::Gone => "Den Eintrag gibt es nicht mehr",
            Self::Sealed => "Dieser Export ist verschlüsselt. Exportiere noch einmal ohne Verschlüsselung",
            Self::Foreign => "Diesen Export kennt WyrmVault nicht",
            Self::Code => "Der Verbindungscode stimmt nicht",
            Self::Address => "Das ist keine Adresse mit https",
            Self::Offline => "Der Server ist nicht erreichbar",
            Self::NotThere => "Dieser Tresor liegt nicht auf dem Server",
            Self::Refused => "Das Kennwort des Servers stimmt nicht",
            Self::Later => "Zu viele Versuche. Probiere es in einer Minute noch einmal",
            Self::TooBig => "Der Tresor ist dem Server zu groß",
            Self::Server => "Der Server antwortet nicht richtig",
            Self::Forged => "Die Daten vom Server sind beschädigt oder gefälscht",
            Self::OtherKey => {
                "Auf dem Server gilt ein anderes Masterpasswort oder eine andere Schlüsseldatei"
            }
            Self::Name => "Der Benutzername braucht mindestens zwei Zeichen, nur Buchstaben, Ziffern und . _ - @ +",
            Self::Login => "Benutzername oder Masterpasswort stimmt nicht",
            Self::Taken => "Diesen Benutzernamen gibt es schon",
            Self::Invitation => "Die Einladung gilt nicht mehr. Lass dir eine neue schicken",
            Self::Closed => "Die Registrierung ist geschlossen. Du brauchst eine Einladung",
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
    /// One second on this device for every guess, but never less than four rounds.
    /// OWASP asks for 46 MiB and one round at least.
    pub fn fitting() -> Result<Self> {
        let one = |rounds| Self {
            memory: 256 << 20,
            rounds,
        };
        // The first round comes with work that the others do not have.
        let (a, b) = (
            measure(one(1))?.as_secs_f64(),
            measure(one(4))?.as_secs_f64(),
        );
        let each = ((b - a) / 3.).max(0.001);
        Ok(one((((1. - a) / each) as u64).clamp(4, 60)))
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
/// The second factor: 32 random bytes in the format of KeePass 2, which are part
/// of the encryption. Without them the right password opens nothing.
pub fn make_key_file(to: &Path) -> Result<()> {
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(Error::Exists);
    }
    let mut key = Zeroizing::new([0u8; 32]);
    getrandom::fill(&mut *key).map_err(|_| Error::Write)?;
    let hex = |b: &[u8]| -> Zeroizing<String> {
        let mut s = String::with_capacity(b.len() * 2);
        b.iter()
            .for_each(|b| write!(s, "{b:02X}").unwrap_or_default());
        s.into()
    };
    let sum = hex(&sum(&*key)[..4]);
    let text = Zeroizing::new(format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<KeyFile>\n\t<Meta>\n\t\t\
         <Version>2.0</Version>\n\t</Meta>\n\t<Key>\n\t\t<Data Hash=\"{}\">{}</Data>\n\
         \t</Key>\n</KeyFile>\n",
        *sum,
        *hex(&*key)
    ));
    copy(text.as_bytes(), to)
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

/// Masterpassword and second factor.
#[derive(Clone)]
pub struct Key {
    password: Zeroizing<String>,
    file: Option<Zeroizing<Vec<u8>>>,
}
impl Key {
    /// With what is in the key file.
    pub fn from_parts(password: &str, file: Option<Vec<u8>>) -> Self {
        Self {
            password: Zeroizing::new(password.into()),
            file: file.map(Zeroizing::new),
        }
    }
    pub fn new(password: &str, file: Option<&Path>) -> Result<Self> {
        let file = file.map(|p| read(p).map(Zeroizing::new)).transpose();
        Ok(Self {
            password: Zeroizing::new(password.into()),
            file: file.map_err(|_| Error::KeyFile)?,
        })
    }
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
    pub(crate) key: Key,
    /// Until the vault is locked. Another device may still use them.
    former: Vec<Key>,
    /// Of the file as it was read or written last. Held while writing.
    seen: Arc<Mutex<[u8; 32]>>,
    access: Access,
    /// Counts the changes. Clones share which one is in the file.
    pub(crate) rev: u64,
    saved: Arc<AtomicU64>,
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
    pub fn create(
        path: &Path,
        password: &str,
        key_file: Option<&Path>,
        name: &str,
        s: Strength,
    ) -> Result<Self> {
        if std::fs::symlink_metadata(path).is_ok() {
            return Err(Error::Exists);
        }
        let mut v = Self::blank(Key::new(password, key_file)?, name, s);
        v.path = path.into();
        v.save_new(path)?;
        v.path = path.canonicalize().map_err(|_| Error::Unreadable)?;
        Ok(v)
    }
    /// A new one without a file, as in the browser.
    pub fn blank(key: Key, name: &str, s: Strength) -> Self {
        let mut db = Database::with_config(guard::config(s.memory, s.rounds));
        db.meta.generator = Some("WyrmVault".into());
        db.meta.database_name = Some(name.into());
        db.meta.memory_protection = Some(Default::default());
        db.meta.history_max_items = Some(10);
        db.meta.recyclebin_enabled = Some(true);
        db.root_mut().name = name.into();
        Self {
            path: PathBuf::new(),
            db,
            key,
            former: vec![],
            seen: Default::default(),
            access: Access::Full,
            rev: 1,
            saved: Default::default(),
        }
    }
    pub fn open(path: &Path, password: &str, key_file: Option<&Path>) -> Result<Self> {
        // The file itself, so that saving does not replace a link to it.
        let path = path.canonicalize().map_err(|_| Error::Unreadable)?;
        let key = Key::new(password, key_file)?;
        Self::load(path, key)
    }
    fn load(path: PathBuf, key: Key) -> Result<Self> {
        let data = read(&path)?;
        Self::parse(path, &data, key)
    }
    /// The state of another device, with any key that is known here.
    pub fn sibling(&self, data: &[u8], other: Option<&Key>) -> Result<Self> {
        let mut last = Error::Password;
        for key in [&self.key].into_iter().chain(&self.former).chain(other) {
            match Self::parse(self.path.clone(), data, key.clone()) {
                Err(Error::Password) => last = Error::Password,
                r => return r,
            }
        }
        Err(last)
    }
    /// What lies in the file, if it is still ours.
    pub fn file_bytes(&self) -> Result<Vec<u8>> {
        let data = read(&self.path)?;
        if sum(&data) != *self.seen() {
            return Err(Error::Changed);
        }
        Ok(data)
    }
    /// Without a file, as in the browser. The app that wrote it has made sure
    /// that nothing gets lost.
    pub fn from_bytes(data: &[u8], key: Key) -> Result<Self> {
        guard::header(data)?;
        let db = Database::parse(data, key.get()?).map_err(why)?;
        if !matches!(db.config.version, DatabaseVersion::KDB4(_)) {
            return Err(Error::Library);
        }
        Ok(Self {
            path: PathBuf::new(),
            db,
            key,
            former: vec![],
            seen: Default::default(),
            access: Access::Full,
            rev: 0,
            saved: Default::default(),
        })
    }
    /// The other way round. Tried with a quick key first, the real one is slow.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        self.may_write()?;
        if !guard::trial(&self.db)?.1 {
            return Err(Error::Check);
        }
        let mut data = vec![];
        self.db
            .clone()
            .save(&mut data, self.key.get()?)
            .map_err(|_| Error::Library)?;
        Ok(data)
    }
    fn parse(path: PathBuf, data: &[u8], key: Key) -> Result<Self> {
        // The browser has no threads and no other programs' vaults either.
        if cfg!(target_arch = "wasm32") {
            return Self::from_bytes(data, key);
        }
        guard::header(data)?;
        let (k1, k2) = (key.get()?, key.get()?);
        // Both have to calculate the key, so they do it side by side.
        let (db, xml) = std::thread::scope(|s| {
            let xml = s.spawn(|| Database::get_xml(&mut &*data, k1).map(Zeroizing::new));
            (Database::parse(data, k2), xml.join())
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
            seen: Arc::new(Mutex::new(sum(data))),
            path,
            db,
            key,
            former: vec![],
            access,
            rev: 0,
            saved: Default::default(),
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
    pub fn revision(&self) -> u64 {
        self.rev
    }
    pub fn dirty(&self) -> bool {
        self.rev > self.saved.load(Ordering::Acquire)
    }
    fn seen(&self) -> MutexGuard<'_, [u8; 32]> {
        self.seen.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Such as "AES-256 · Argon2id, 64 MiB, 10".
    pub fn protection(&self) -> String {
        let cipher = match self.db.config.outer_cipher_config {
            OuterCipherConfig::AES256 => "AES-256",
            OuterCipherConfig::ChaCha20 => "ChaCha20",
            _ => "Twofish",
        };
        let key = match &self.db.config.kdf_config {
            KdfConfig::Aes { rounds } => format!("AES-KDF, {rounds}"),
            KdfConfig::Argon2 {
                iterations, memory, ..
            } => format!("Argon2d, {} MiB, {iterations}", memory >> 20),
            KdfConfig::Argon2id {
                iterations, memory, ..
            } => format!("Argon2id, {} MiB, {iterations}", memory >> 20),
            _ => String::new(),
        };
        format!("{cipher} · {key}")
    }
    /// Whether guessing the password costs an attacker too little.
    pub fn weak(&self) -> bool {
        match self.db.config.kdf_config {
            KdfConfig::Argon2 {
                iterations, memory, ..
            }
            | KdfConfig::Argon2id {
                iterations, memory, ..
            } => memory < 64 << 20 || memory.saturating_mul(iterations) < 192 << 20,
            _ => true,
        }
    }
    pub fn strengthen(&mut self, s: Strength) -> Result<()> {
        self.may_write()?;
        self.db.config.kdf_config = guard::config(s.memory, s.rounds).kdf_config;
        self.rev += 1;
        Ok(())
    }
    /// Whether the file is still the one that was opened.
    pub fn untouched(&self) -> Result<bool> {
        let seen = self.seen();
        Ok(sum(&read(&self.path)?) == *seen)
    }
    pub fn is_password(&self, typed: &str) -> bool {
        // Both are on this side of the lock, so timing tells nobody anything.
        *self.key.password == *typed
    }
    /// For what else comes out of it, such as the account on the server.
    pub fn with_password<T>(&self, f: impl FnOnce(&str) -> T) -> T {
        f(&self.key.password)
    }
    /// Applies with the next saving. Earlier versions keep the old one.
    pub fn set_password(&mut self, new: &str) -> Result<()> {
        self.may_write()?;
        self.former.push(self.key.clone());
        self.key.password = Zeroizing::new(new.into());
        self.db.meta.master_key_changed = Some(keepass::db::Times::now());
        self.rev += 1;
        Ok(())
    }
    pub fn has_key_file(&self) -> bool {
        self.key.file.is_some()
    }
    /// For a second place, in case the first one gets lost.
    pub fn copy_key_file(&self, to: &Path) -> Result<()> {
        if std::fs::symlink_metadata(to).is_ok() {
            return Err(Error::Exists);
        }
        copy(self.key.file.as_ref().ok_or(Error::KeyFile)?, to)
    }
    /// A second factor from now on, or none any more. Applies with the next saving.
    pub fn set_key_file(&mut self, file: Option<&Path>) -> Result<()> {
        self.may_write()?;
        let key = Key::new(&self.key.password, file)?;
        self.former.push(std::mem::replace(&mut self.key, key));
        self.db.meta.master_key_changed = Some(keepass::db::Times::now());
        self.rev += 1;
        Ok(())
    }
    /// Also right while a clone is being saved: the later state wins.
    pub fn save(&self) -> Result<()> {
        self.may_write()?;
        let mut seen = self.seen();
        if !self.dirty() {
            return Ok(());
        }
        *seen = self.write(&self.path, Some(*seen))?;
        self.saved.store(self.rev, Ordering::Release);
        Ok(())
    }
    fn save_new(&self, path: &Path) -> Result<()> {
        *self.seen() = self.write(path, None)?;
        self.saved.store(self.rev, Ordering::Release);
        Ok(())
    }
    /// Reads the file again, with the same key.
    pub fn reopen(&self) -> Result<Self> {
        Self::load(self.path.clone(), self.key.clone())
    }
    /// Whether an earlier version can be opened, and how much is in it.
    pub fn test(&self, v: &Version) -> Result<usize> {
        self.check_copy(&v.path)
    }
    pub fn check_copy(&self, path: &Path) -> Result<usize> {
        let old = Self::load(path.to_owned(), self.key.clone())?;
        Ok(old.items().iter().filter(|i| !i.binned).count())
    }
    /// An encrypted copy, for instance on a stick. Checked like the vault itself.
    pub fn copy_to(&self, to: &Path) -> Result<()> {
        if std::fs::symlink_metadata(to).is_ok() {
            return Err(Error::Exists);
        }
        let data = read(&self.path)?;
        if sum(&data) != *self.seen() {
            return Err(Error::Changed);
        }
        copy(&data, to)
    }
    /// When somebody else has changed the file: this state gets one of its own,
    /// so that nobody loses anything.
    pub fn save_beside(&self) -> Result<PathBuf> {
        self.may_write()?;
        let stem = self.path.file_stem().unwrap_or_default().to_string_lossy();
        let when = chrono::Local::now().format("%Y-%m-%d %H-%M-%S");
        let to = self.path.with_file_name(format!("{stem} ({when}).kdbx"));
        self.write(&to, None)?;
        Ok(to)
    }
    /// Save unsaved work on another volume without changing the open vault's path.
    pub fn rescue_to(&self, dir: &Path) -> Result<PathBuf> {
        self.may_write()?;
        std::fs::create_dir_all(dir).map_err(|_| Error::Write)?;
        let name = format!(
            "recovery-{}.kdbx",
            getrandom::u64().map_err(|_| Error::Write)?
        );
        let target = dir.join(name);
        self.write(&target, None)?;
        Ok(target)
    }
    /// Everything is written and read back before the old file is replaced.
    fn write(&self, path: &Path, replace: Option<[u8; 32]>) -> Result<[u8; 32]> {
        let mut db = self.db.clone();
        db.upgrade().map_err(|_| Error::ReadOnly)?;
        let mut data = vec![];
        db.save(&mut data, self.key.get()?)
            .map_err(|_| Error::Library)?;
        let _lock = Lock::new(path)?;
        if let Some(seen) = replace {
            match read(path) {
                Ok(old) if sum(&old) == seen => (),
                _ => return Err(Error::Changed),
            }
        }
        sweep(path);
        let tmp = Tmp::new(path)?;
        tmp.fill(&data)?;
        let again = read(tmp.0.path())?;
        let new = Database::parse(&again, self.key.get()?).map_err(|_| Error::Check)?;
        if again != data || !guard::same(&new, &db) {
            return Err(Error::Check);
        }
        if let Some(seen) = replace {
            keep(path)?;
            // Checked again, the calculation takes a moment.
            if sum(&read(path)?) != seen {
                return Err(Error::Changed);
            }
        }
        tmp.put(path, replace.is_some())?;
        Ok(sum(&data))
    }
    /// They open with the key of their time, which may be known to somebody.
    pub fn forget_versions(&self) -> Result<()> {
        // Nobody may be putting one there right now.
        let _seen = self.seen();
        for v in versions(&self.path) {
            std::fs::remove_file(&v.path).map_err(|_| Error::Write)?
        }
        Ok(())
    }
    /// Newest first.
    pub fn versions(&self) -> Vec<Version> {
        versions(&self.path)
    }
}
/// A file that must not exist yet, for a vault that came from elsewhere.
pub fn put_new(data: &[u8], to: &Path) -> Result<()> {
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(Error::Exists);
    }
    copy(data, to)
}
pub(crate) fn copy(data: &[u8], to: &Path) -> Result<()> {
    let tmp = Tmp::new(to)?;
    tmp.fill(data)?;
    if read(tmp.0.path())? != data {
        return Err(Error::Check);
    }
    tmp.put(to, false)
}
impl Version {
    /// Under a new name, the present vault stays as it is.
    pub fn restore(&self, to: &Path) -> Result<()> {
        if std::fs::symlink_metadata(to).is_ok() {
            return Err(Error::Exists);
        }
        copy(&read(&self.path)?, to)
    }
}
/// Next to the vault, so that a backup of the folder has them too.
fn shelf(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".versionen");
    path.with_file_name(name)
}
fn versions(path: &Path) -> Vec<Version> {
    let folder = shelf(path);
    if !folder.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return vec![];
    }
    let Ok(all) = std::fs::read_dir(folder) else {
        return vec![];
    };
    let mut all: Vec<_> = all
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.is_file())?;
            let path = e.path();
            let stem = path.file_name()?.to_str()?.strip_suffix(".kdbx")?;
            let format = "%Y-%m-%d %H-%M-%S-%3f";
            let time = chrono::NaiveDateTime::parse_from_str(stem, format).ok()?;
            if time.format(format).to_string() != stem {
                return None;
            }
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
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut make = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    if shelf.symlink_metadata().is_ok_and(|m| !m.is_dir()) {
        return Err(Error::Write);
    }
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
struct Tmp(tempfile::NamedTempFile);
impl Tmp {
    fn new(beside: &Path) -> Result<Self> {
        let parent = beside.parent().ok_or(Error::Write)?;
        let tmp = tempfile::Builder::new()
            .prefix(".wyrmvault-")
            .suffix(".tmp")
            .tempfile_in(parent)
            .map_err(|_| Error::Write)?;
        Ok(Self(tmp))
    }
    fn fill(&self, data: &[u8]) -> Result<()> {
        let mut f = self.0.as_file();
        f.write_all(data)
            .and_then(|_| f.sync_all())
            .map_err(|_| Error::Write)
    }
    fn put(self, to: &Path, replace: bool) -> Result<()> {
        let result = if replace {
            self.0.persist(to)
        } else {
            self.0.persist_noclobber(to)
        };
        result.map_err(|e| {
            if e.error.kind() == std::io::ErrorKind::AlreadyExists {
                Error::Exists
            } else {
                Error::Write
            }
        })?;
        // So that the new name survives a power cut.
        #[cfg(unix)]
        if let Some(d) = to.parent().and_then(|p| File::open(p).ok()) {
            let _ = d.sync_all();
        }
        Ok(())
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
