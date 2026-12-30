//! Keeps the vault the same on several devices. The network never holds up the
//! window, and the file on this device always comes first: nothing is sent that
//! is not saved here.
use super::*;
use wyrmvault_core::Key as Keys;
use wyrmvault_sync::{invitation, name_of, number, Account, Client, Link, Right};

use std::collections::HashMap;
use wyrmvault_sync::Common;

const PAUSE: Duration = Duration::from_secs(20);

pub struct Sync {
    pub link: Link,
    /// The last version both sides had: its name, and what is in it.
    etag: Option<String>,
    base: Option<Vault>,
    /// Goes to the disk as soon as the vault itself is there.
    unwritten: Option<Vec<u8>>,
    /// What others have of shared folders, by their links. And with which state
    /// of our own it was compared.
    pub(super) commons: HashMap<String, Common>,
    pub(super) traded: HashMap<String, (u64, String)>,
    pub busy: bool,
    next: Instant,
    pub trouble: Option<Error>,
    pub done: bool,
    /// Not begun on this device, as with a restored copy.
    pub paused: bool,
    /// Typed because another device has changed it.
    pub other: Option<Keys>,
}
/// Encrypted like the vault. One for every file, a copy elsewhere starts anew.
fn state_file(link: &Link, vault: &Path) -> PathBuf {
    use sha2::{Digest, Sha256};
    let at = hex::encode(&Sha256::digest(vault.as_os_str().as_encoded_bytes())[..6]);
    let name = format!("{}-{at}.state", link.id());
    profile_dir().join("sync").join(name)
}
pub fn remember(link: &Link, vault: &Path, etag: &str, data: &[u8]) {
    let to = state_file(link, vault);
    let dir = to.parent().unwrap();
    let _ = std::fs::create_dir_all(dir);
    let write = || -> std::io::Result<()> {
        // Readable for nobody else, and complete or not there.
        let mut f = tempfile::NamedTempFile::new_in(dir)?;
        std::io::Write::write_all(&mut f, format!("{etag}\n").as_bytes())?;
        std::io::Write::write_all(&mut f, data)?;
        f.as_file().sync_all()?;
        f.persist(&to)?;
        Ok(())
    };
    // Without it the next comparison takes longer, nothing else.
    let _ = write();
}
fn recall(link: &Link, vault: &Path) -> Option<(String, Vec<u8>)> {
    let all = std::fs::read(state_file(link, vault)).ok()?;
    let at = all.iter().position(|b| *b == b'\n')?;
    let etag = std::str::from_utf8(&all[..at]).ok()?.to_owned();
    Some((etag, all[at + 1..].to_vec()))
}
/// With a name, or with the code of a vault that has no account.
pub fn sign_in(server: &str, name: &str, word: &str) -> Result<Link, Error> {
    match server.contains("#1.") {
        true => Link::parse(server),
        false => Client::default().log_in(server, &Account::new(name, word)?),
    }
}
/// On a new device: checks the password before anything is written here.
pub fn fetch(link: Link, file: &Path, word: &str, key: Option<&Path>) -> Result<Vault, Error> {
    if file.exists() {
        return Err(Error::Exists);
    }
    let keys = Keys::new(word, key)?;
    let r = Client::default().fetch(&link, None)?.ok_or(Error::Server)?;
    Vault::from_bytes(&r.vault, keys)?;
    wyrmvault_core::put_new(&r.vault, file)?;
    let v = Vault::open(file, word, key)?;
    remember(&link, v.path(), &r.etag, &r.vault);
    Ok(v)
}
/// Vault and account always have the same master password.
pub fn set_password(v: &mut Vault, new: &str) -> Result<(), Error> {
    let name = v.account().and_then(name_of);
    let link = v.link().and_then(|l| Link::parse(l).ok());
    let record = match (name, link) {
        (Some(n), Some(l)) => Some(Account::new(&n, new)?.record(&l)?),
        _ => None,
    };
    v.set_password(new)?;
    match record {
        Some(r) => v.set_account(Some(&r)),
        None => Ok(()),
    }
}
impl Sync {
    pub fn of(v: &Vault) -> Option<Self> {
        let link = Link::parse(v.link()?).ok()?;
        let known = recall(&link, v.path());
        Some(Self {
            paused: known.is_none(),
            etag: known.map(|k| k.0),
            link,
            base: None,
            unwritten: None,
            commons: Default::default(),
            traded: Default::default(),
            busy: false,
            next: Instant::now(),
            trouble: None,
            done: false,
            other: None,
        })
    }
}
impl Open {
    pub(super) fn may_sync(&self) -> bool {
        let still = !self.saving && !self.vault.dirty() && self.trouble.is_none();
        still && self.edit.is_none() && *self.vault.access() == wyrmvault_core::Access::Full
    }
}
pub type Session = Arc<()>;
/// What a round found out.
enum Step {
    /// Look again right away.
    Again,
    Done,
    /// The vault is needed for something else. Another round comes.
    Later,
}
impl Safe {
    /// In the background. `now` does not wait for the next turn.
    pub fn sync(&self, o: &mut Open, now: bool) {
        let ready = o.may_sync();
        let Some(s) = &mut o.sync else { return };
        if !ready || s.busy || s.paused || !now && s.next > Instant::now() {
            return;
        }
        s.busy = true;
        let (me, session) = (self.clone(), o.session.clone());
        std::thread::spawn(move || {
            let client = Client::default();
            let mut result = Ok(Step::Later);
            for _ in 0..8 {
                result = me.round(&client, &session);
                if !matches!(result, Ok(Step::Again)) {
                    break;
                }
            }
            if matches!(result, Ok(Step::Done)) {
                result = me.folders(&client, &session).map(|news| match news {
                    // Our other devices get it too.
                    true => Step::Later,
                    false => Step::Done,
                })
            }
            me.with(&session, |o| {
                let Some(s) = &mut o.sync else { return };
                s.busy = false;
                let wait = match result {
                    Ok(Step::Done) => {
                        s.done = true;
                        PAUSE
                    }
                    Ok(_) => Duration::from_secs(2),
                    Err(_) => PAUSE,
                };
                s.trouble = result.err();
                s.next = Instant::now() + wait;
            });
            wake(&me.waker);
        });
    }
    /// Only if the same vault is still open.
    pub(super) fn with<T>(&self, session: &Session, f: impl FnOnce(&mut Open) -> T) -> Option<T> {
        let mut slot = self.slot.lock().unwrap();
        let o = slot.as_mut().filter(|o| Arc::ptr_eq(session, &o.session));
        o.map(f)
    }
    fn round(&self, client: &Client, session: &Session) -> Result<Step, Error> {
        let now = self.with(session, |o| {
            let s = o.sync.as_ref().filter(|_| o.may_sync())?;
            let known = (s.link.clone(), s.etag.clone(), s.other.clone());
            Some((known, s.base.is_some(), o.vault.clone()))
        });
        let Some(((link, mut etag, other), has_base, v)) = now.flatten() else {
            return Ok(Step::Later);
        };
        if etag.is_some() && !has_base {
            let old = recall(&link, v.path()).filter(|k| Some(&k.0) == etag.as_ref());
            let base = old.and_then(|k| v.sibling(&k.1, other.as_ref()).ok());
            if base.is_none() {
                etag = None
            }
            let kept = etag.clone();
            self.with(session, |o| {
                if let Some(s) = &mut o.sync {
                    (s.base, s.etag) = (base, kept)
                }
            });
        }
        match client.fetch(&link, etag.as_deref())? {
            Some(r) => {
                let theirs = match v.sibling(&r.vault, other.as_ref()) {
                    Err(Error::Password) => return Err(Error::OtherKey),
                    t => t?,
                };
                self.receive(session, theirs, r)
            }
            None => self.send(client, session, &link, etag.ok_or(Error::Server)?),
        }
    }
    fn receive(
        &self,
        session: &Session,
        theirs: Vault,
        r: wyrmvault_sync::Remote,
    ) -> Result<Step, Error> {
        let n = number(&r.etag)?;
        let take = |o: &mut Open| -> Result<Step, Error> {
            if !o.may_sync() {
                return Ok(Step::Later);
            }
            let Some(s) = &mut o.sync else {
                return Ok(Step::Later);
            };
            let known = s.etag.as_deref().and_then(|e| number(e).ok());
            let before = o.vault.revision();
            let twice = match &s.base {
                // The server has lost something, perhaps by an old backup.
                _ if known.is_some_and(|k| n <= k) => o.vault.absorb(&theirs, Some(&theirs))?,
                Some(b) if o.vault.equals(b) => o.vault.adopt(&theirs).map(|_| 0)?,
                b => o.vault.absorb(&theirs, b.as_ref())?,
            };
            s.etag = Some(r.etag.clone());
            s.unwritten = Some(r.vault.clone());
            s.base = Some(theirs.clone());
            if o.vault.revision() == before {
                return Ok(Step::Again);
            }
            o.read();
            let text = match twice {
                0 => t("Neuer Stand vom Server").to_owned(),
                n => tf(
                    "Auf zwei Geräten geändert: {}. Beide Fassungen sind erhalten.",
                    &[&n.to_string()],
                ),
            };
            self.notes.lock().unwrap().push(text);
            // Saving calls for the next round.
            self.save(o);
            Ok(Step::Later)
        };
        match self.with(session, take).unwrap_or(Ok(Step::Later)) {
            // Better two files than a loss nobody notices.
            Err(Error::Check) => self.set_aside(session, theirs, r),
            step => step,
        }
    }
    fn set_aside(
        &self,
        session: &Session,
        theirs: Vault,
        r: wyrmvault_sync::Remote,
    ) -> Result<Step, Error> {
        let Some(v) = self.with(session, |o| o.vault.clone()) else {
            return Ok(Step::Later);
        };
        let beside = v.save_beside()?;
        self.with(session, |o| {
            if !o.may_sync() || o.vault.revision() != v.revision() {
                return Ok(Step::Later);
            }
            o.vault.adopt(&theirs)?;
            if let Some(s) = &mut o.sync {
                (s.etag, s.unwritten) = (Some(r.etag), Some(r.vault));
                s.base = Some(theirs)
            }
            o.read();
            let name = beside.file_name().unwrap_or_default().to_string_lossy();
            let text = tf("Dein Stand liegt jetzt daneben: {}", &[&name]);
            self.notes.lock().unwrap().push(text);
            self.save(o);
            Ok(Step::Later)
        })
        .unwrap_or(Ok(Step::Later))
    }
    /// The server still has what we know. It gets what is new here.
    fn send(
        &self,
        client: &Client,
        session: &Session,
        link: &Link,
        etag: String,
    ) -> Result<Step, Error> {
        let next = self.with(session, |o| {
            if !o.may_sync() {
                return Ok(Err(Step::Later));
            }
            let Some(s) = &mut o.sync else {
                return Ok(Err(Step::Later));
            };
            if let Some(data) = s.unwritten.take() {
                remember(&s.link, o.vault.path(), &etag, &data)
            }
            let Some(b) = &s.base else {
                return Ok(Err(Step::Later));
            };
            if o.vault.equals(b) {
                return Ok(Err(Step::Done));
            }
            // Somebody may have put an older file here. What it lacks comes back.
            let before = o.vault.revision();
            o.vault.absorb(b, Some(b))?;
            if o.vault.revision() != before {
                o.read();
                self.save(o);
                return Ok(Err(Step::Later));
            }
            Ok(Ok(o.vault.clone()))
        });
        let v = match next.unwrap_or(Ok(Err(Step::Later)))? {
            Ok(v) => v,
            Err(step) => return Ok(step),
        };
        let data = v.file_bytes()?;
        let new = match client.put(link, &etag, v.account(), &data) {
            Err(Error::Changed) => return Ok(Step::Again),
            r => r?,
        };
        remember(link, v.path(), &new, &data);
        self.with(session, |o| {
            if let Some(s) = &mut o.sync {
                (s.etag, s.base) = (Some(new), Some(v))
            }
        });
        Ok(Step::Again)
    }
    /// Makes an account for the open vault. `right` is the password of the server
    /// or an invitation. A vault that is there already keeps its place.
    pub fn connect(&self, o: &mut Open, server: String, name: String, right: Zeroizing<String>) {
        o.connecting = Some(Ok(()));
        let (me, session) = (self.clone(), o.session.clone());
        let mut v = o.vault.clone();
        let there = o
            .sync
            .as_ref()
            .and_then(|s| Some((s.link.clone(), s.etag.clone()?)));
        std::thread::spawn(move || {
            let sent = || -> Result<_, Error> {
                let link = match &there {
                    Some((l, _)) => l.clone(),
                    None => Link::new(server.split('#').next().unwrap_or_default())?,
                };
                let record = v.with_password(|p| Account::new(&name, p))?.record(&link)?;
                v.set_link(Some(&link.code()))?;
                v.set_account(Some(&record))?;
                let data = v.to_bytes()?;
                let right = match invitation(&right) {
                    Some(i) => Right::Invitation(i),
                    None => Right::Password(&right),
                };
                let c = Client::default();
                let etag = match &there {
                    Some((_, e)) => c.enrol(&link, e, right, &record, &data)?,
                    None => c.create(&link, right, Some(&record), &data)?,
                };
                Ok((link, record, etag, data))
            }();
            me.with(&session, |o| {
                let done = sent.and_then(|(link, record, etag, data)| {
                    o.vault.set_link(Some(&link.code()))?;
                    o.vault.set_account(Some(&record))?;
                    remember(&link, o.vault.path(), &etag, &data);
                    o.sync = Sync::of(&o.vault);
                    let text = t("Dein Konto ist fertig").into();
                    me.notes.lock().unwrap().push(text);
                    me.save(o);
                    Ok(())
                });
                o.connecting = done.err().map(Err);
            });
            wake(&me.waker);
        });
    }
    /// Takes the vault off the server. The devices keep theirs.
    pub fn disconnect(&self, o: &mut Open) {
        let Some(s) = &mut o.sync else { return };
        s.busy = true;
        let (me, session, link) = (self.clone(), o.session.clone(), s.link.clone());
        std::thread::spawn(move || {
            let gone = match Client::default().remove(&link) {
                Err(Error::NotThere) => Ok(()),
                r => r,
            };
            me.with(&session, |o| {
                for f in o.vault.folders() {
                    let _ = o.vault.unshare(f.group);
                }
                let text = match gone
                    .and_then(|_| o.vault.set_link(None))
                    .and_then(|_| o.vault.set_account(None))
                {
                    Ok(()) => {
                        o.sync = None;
                        let _ = std::fs::remove_file(state_file(&link, o.vault.path()));
                        me.save(o);
                        "Abgleich beendet".to_owned()
                    }
                    Err(e) => {
                        if let Some(s) = &mut o.sync {
                            s.busy = false
                        }
                        e.to_string()
                    }
                };
                me.notes.lock().unwrap().push(t(&text).into());
            });
            wake(&me.waker);
        });
    }
}
/// The vault was locked right after a change. It is saved, now the others get
/// it too. If they were faster, the next opening brings both together.
pub fn farewell(o: Open) {
    let Some(s) = o.sync.filter(|s| !s.paused && s.trouble.is_none()) else {
        return;
    };
    let folders = match o.vault.dirty() {
        true => vec![],
        false => share::last_words(&o.vault, &s),
    };
    let (Some(etag), Some(base)) = (s.etag, s.base) else {
        return;
    };
    let sent = !o.vault.dirty() && o.vault.equals(&base);
    let (path, data) = (o.vault.path().to_owned(), o.vault.file_bytes());
    let account = o.vault.account().map(str::to_owned);
    // Nothing readable waits for the network.
    drop((o.vault, base, o.items, o.shown));
    for (link, etag, data) in folders {
        let _ = Client::quick().put(&link, &etag, None, &data);
    }
    let Ok(data) = data else { return };
    if sent || s.unwritten.is_some() {
        return;
    }
    if let Ok(new) = Client::quick().put(&s.link, &etag, account.as_deref(), &data) {
        remember(&s.link, &path, &new, &data)
    }
}
impl App {
    pub(super) fn sync_section(&mut self, ui: &mut Ui, o: &mut Open, width: f32, full: bool) {
        Self::caption(ui, "Abgleich");
        let Some(s) = &mut o.sync else {
            hint(
                ui,
                "Auf Wunsch liegt der Tresor zusätzlich auf deinem eigenen Server. Dort ist er ein zweites Mal verschlüsselt, der Server kann ihn nicht lesen.",
            );
            let b = btn(icons::SERVER, "Konto anlegen", Tone::On).width(width);
            if ui.add_enabled(full, b).clicked() {
                self.wipe();
                (self.server, self.name) = Default::default();
                o.connecting = None;
                self.dialog = Some(Dialog::Connect)
            }
            return;
        };
        let host = s.link.server().trim_start_matches("https://").to_owned();
        hint(ui, &tf("Server: {}", &[&host]));
        if s.paused {
            hint(
                ui,
                "Dieser Tresor wird auf diesem Gerät noch nicht abgeglichen. Einschalten führt beide Stände zusammen.",
            );
            let b = btn(icons::REFRESH_CW, "Abgleich einschalten", Tone::On).width(width);
            if ui.add_enabled(full, b).clicked() {
                s.paused = false;
                let safe = self.safe.clone();
                safe.sync(o, true)
            }
            return;
        }
        if let Some(e) = s.trouble {
            callout(ui, icons::CIRCLE_ALERT, look().gold, &e.to_string());
        }
        if s.trouble == Some(Error::OtherKey) {
            let now = "Masterpasswort";
            field(ui, "other", icons::LOCK, &mut self.old, now, width, true);
            let b = btn(icons::KEY_ROUND, "Schlüsseldatei", Tone::Ghost).width(width);
            if ui.add(b).clicked() {
                let at = self.key_folder();
                self.find(move || ask::ask(ask::What::Key, at, "").map(Found::Key))
            }
            let b = btn(icons::CHECK, "Übernehmen", Tone::Primary).width(width);
            if ui.add_enabled(!self.old.is_empty() && !s.busy, b).clicked() {
                match Keys::new(&self.old, self.key.as_deref()) {
                    Ok(k) => s.other = Some(k),
                    Err(e) => self.note = Some((t(&e.to_string()).into(), Instant::now())),
                }
                self.old = Default::default();
                self.remember(&o.vault);
                let safe = self.safe.clone();
                safe.sync(o, true)
            }
            return;
        }
        let busy = s.busy;
        match o.vault.account().and_then(name_of) {
            Some(name) => {
                hint(ui, &tf("Angemeldet als {}", &[&name]));
                hint(
                    ui,
                    "Auf anderen Geräten und im Browser meldest du dich mit diesem Namen und deinem Masterpasswort an.",
                );
            }
            None => {
                hint(
                    ui,
                    "Mit einem Konto reichen auf anderen Geräten Benutzername und Masterpasswort.",
                );
                let b = btn(icons::KEY_ROUND, "Konto anlegen", Tone::On).width(width);
                if ui.add_enabled(full && !busy, b).clicked() {
                    self.wipe();
                    (self.server, self.name) = (s.link.server().into(), String::new());
                    o.connecting = None;
                    self.dialog = Some(Dialog::Connect)
                }
            }
        }
        let (text, free) = match busy {
            true => ("Wird abgeglichen", false),
            false => ("Jetzt abgleichen", true),
        };
        let b = btn(icons::REFRESH_CW, text, Tone::Plain).width(width);
        if ui.add_enabled(free, b).clicked() {
            let safe = self.safe.clone();
            safe.sync(o, true)
        }
        let b = btn(icons::X, "Abgleich beenden", Tone::Ghost).width(width);
        if ui.add_enabled(free && full, b).clicked() {
            self.dialog = Some(Dialog::Disconnect)
        }
    }
    pub(super) fn connect(&mut self, ctx: &Context, o: &mut Open) -> bool {
        let busy = matches!(o.connecting, Some(Ok(())));
        let head = "Konto anlegen";
        let (closed, ok) = modal(ctx, icons::SERVER, t(head), 440., |ui| {
            let w = ui.available_width();
            let place = "Adresse des Servers";
            if o.sync.is_none() {
                field(
                    ui,
                    "server",
                    icons::SERVER,
                    &mut self.server,
                    place,
                    w,
                    false,
                );
                ui.add_space(4.);
            }
            let place = "Benutzername";
            field(ui, "name", icons::USER, &mut self.name, place, w, false);
            ui.add_space(4.);
            let place = "Kennwort des Servers oder Einladungslink";
            field(ui, "old", icons::LOCK, &mut self.old, place, w, true);
            ui.add_space(4.);
            hint(
                ui,
                "Dein Masterpasswort bleibt dasselbe wie für diesen Tresor.",
            );
            if let Some(Err(e)) = o.connecting {
                ui.add_space(4.);
                callout(ui, icons::CIRCLE_ALERT, look().red, &e.to_string());
            }
            ui.add_space(8.);
            let ready = !busy && !self.server.trim().is_empty();
            let ready = ready && !self.name.trim().is_empty() && !self.old.is_empty();
            let text = if busy {
                "Wird verbunden"
            } else {
                "Konto anlegen"
            };
            let b = btn(icons::CHECK, text, Tone::Primary);
            ui.add_enabled(ready, b).clicked()
        });
        if ok {
            let safe = self.safe.clone();
            safe.connect(o, self.server.clone(), self.name.clone(), self.old.clone())
        }
        closed || !busy && o.connecting.is_none() && o.vault.account().is_some()
    }
    /// The vault of another device, for this one.
    pub(super) fn join(&mut self, ui: &mut Ui, width: f32) {
        let busy = self.trying.is_some();
        ui.label(title("Anmelden", 26.));
        ui.add_space(8.);
        hint(
            ui,
            "Mit demselben Namen und Masterpasswort wie auf der Webseite. Danach liegt dein Tresor auch auf diesem Gerät.",
        );
        let place = "Adresse des Servers";
        field(
            ui,
            "server",
            icons::SERVER,
            &mut self.server,
            place,
            width,
            false,
        );
        ui.add_space(4.);
        let coded = self.server.contains("#1.");
        if !coded {
            let place = "Benutzername";
            field(ui, "name", icons::USER, &mut self.name, place, width, false);
            ui.add_space(4.);
        }
        let place = "Masterpasswort";
        let word = &mut self.typed[0];
        let r = field(ui, "master", icons::LOCK, word, place, width, true);
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.add_space(4.);
        let name = self.key.as_ref().and_then(|k| k.file_name());
        let text = name.map(|n| tf("Schlüsseldatei: {}", &[&n.to_string_lossy()]));
        let text = text.unwrap_or_else(|| t("Schlüsseldatei (nur falls du eine hast)").into());
        let b = btn(icons::KEY_ROUND, &text, Tone::Ghost).width(width);
        if ui.add(b).clicked() {
            let at = self.key_folder();
            self.find(move || ask::ask(ask::What::Key, at, "").map(Found::Key))
        }
        ui.add_space(4.);
        self.place(ui);
        self.trouble(ui);
        ui.add_space(8.);
        let ready = !busy && !self.server.trim().is_empty();
        let ready = ready && (coded || !self.name.trim().is_empty());
        let ready = ready && (!self.typed[0].is_empty() || self.key.is_some());
        let text = if busy { "Wird geholt" } else { "Anmelden" };
        let b = btn(icons::DOWNLOAD, text, Tone::Primary).width(width);
        if ui.add_enabled(ready, b).clicked() || ready && enter {
            let (server, word) = (self.server.clone(), self.typed[0].clone());
            let name = self.name.clone();
            let (file, key) = (self.file.clone().unwrap_or_default(), self.key.clone());
            self.attempt(move || {
                let link = sign_in(&server, &name, &word)?;
                fetch(link, &file, &word, key.as_deref())
            })
        }
        ui.add_space(8.);
        let b = btn(icons::ARROW_LEFT, "Zurück", Tone::Ghost).width(width);
        if ui.add_enabled(!busy, b).clicked() {
            self.wipe();
            (self.page, self.failed) = (Page::Unlock, None);
            self.last()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wyrmvault_core::Draft;
    const WORD: &str = "nur zum Testen gedacht";
    const ACCESS: &str = "synthetic access";

    fn server(dir: PathBuf) -> String {
        let (tell, at) = mpsc::channel();
        std::thread::spawn(move || {
            let run = tokio::runtime::Runtime::new().unwrap();
            run.block_on(async {
                let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                tell.send(format!("http://{}", door.local_addr().unwrap()))
                    .unwrap();
                let set = wyrmvault_server::Settings {
                    password: ACCESS.into(),
                    data: dir,
                    largest: 1 << 20,
                    keep: 5,
                    page: false,
                };
                axum::serve(door, wyrmvault_server::router(set).unwrap())
                    .await
                    .unwrap()
            })
        });
        at.recv().unwrap()
    }
    fn on<T>(s: &Safe, f: impl FnOnce(&mut Open) -> T) -> T {
        f(s.slot.lock().unwrap().as_mut().unwrap())
    }
    #[track_caller]
    /// Goes on like the window and the watching thread do.
    fn until(s: &Safe, what: &str, f: impl Fn(&Open) -> bool) {
        let began = Instant::now();
        while !on(s, |o| {
            s.save(o);
            f(o) || {
                s.sync(o, true);
                false
            }
        }) {
            let slow = || {
                let o = s.slot.lock().unwrap();
                let o = o.as_ref().unwrap();
                let y = o.sync.as_ref();
                let y = y.map(|y| {
                    (
                        y.busy,
                        y.paused,
                        y.trouble,
                        y.etag.clone(),
                        y.base.is_some(),
                    )
                });
                format!(
                    "{what}: {:?} {:?} {:?}",
                    (o.saving, o.vault.dirty()),
                    o.trouble,
                    y
                )
            };
            assert!(began.elapsed() < Duration::from_secs(15), "{}", slow());
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    #[track_caller]
    /// Nothing is under way and the server has everything.
    fn settled(s: &Safe) {
        on(s, |o| o.sync.as_mut().unwrap().done = false);
        until(s, "settled", |o| {
            let s = o.sync.as_ref().unwrap();
            let same = s.base.as_ref().is_some_and(|b| b.equals(&o.vault));
            same && s.done && !s.busy && s.unwritten.is_none() && !o.vault.dirty() && !o.saving
        })
    }
    fn add(s: &Safe, title: &str, password: &str) {
        on(s, |o| {
            let d = Draft {
                title: title.into(),
                password: password.to_owned().into(),
                group: o.vault.root(),
                ..Default::default()
            };
            o.vault.add(&d).unwrap();
            o.read()
        })
    }
    fn set(s: &Safe, title: &str, password: &str) {
        on(s, |o| {
            let id = o.items.iter().find(|i| i.title == title).unwrap().id;
            let mut d = o.vault.draft(id).unwrap();
            d.password = password.to_owned().into();
            o.vault.change(id, &d).unwrap();
            o.read()
        })
    }
    fn all(o: &Open) -> Vec<String> {
        let one = |i: &wyrmvault_core::Item| o.vault.draft(i.id).unwrap().password.to_string();
        let mut all: Vec<_> = o.items.iter().map(one).collect();
        all.sort();
        all
    }
    fn open(p: &Path, word: &str) -> Safe {
        let s = Safe::quiet(Default::default());
        s.put(Vault::open(p, word, None).unwrap(), s.epoch());
        s
    }
    #[test]
    fn two_devices_and_a_server() {
        let d = tempfile::tempdir().unwrap();
        std::env::set_var("WYRMVAULT_PROFILE", d.path().join("profile"));
        let at = server(d.path().join("server"));
        let (pa, pb) = (d.path().join("a.kdbx"), d.path().join("b.kdbx"));
        let quick = Strength {
            memory: 1 << 20,
            rounds: 1,
        };
        Vault::create(&pa, WORD, None, "Probe", quick).unwrap();
        let a = open(&pa, WORD);
        add(&a, "Bank", "eins");
        until(&a, "saved", |o| !o.vault.dirty());

        // A wrong password changes nothing.
        on(&a, |o| {
            a.connect(o, at.clone(), "Ada".into(), "falsch".to_owned().into())
        });
        until(&a, "refused", |o| o.connecting == Some(Err(Error::Refused)));
        assert!(on(&a, |o| o.vault.link().is_none()));
        on(&a, |o| {
            a.connect(o, at.clone(), "Ada".into(), ACCESS.to_owned().into())
        });
        until(&a, "connected", |o| o.sync.is_some());
        settled(&a);

        // The second device gets it with the code and the password only.
        let join = |file: &Path, word: &str| fetch(sign_in(&at, " ada", word)?, file, word, None);
        assert_eq!(join(&pb, "falsch").err(), Some(Error::Login));
        assert!(!pb.exists());
        drop(join(&pb, WORD).unwrap());
        assert_eq!(join(&pb, WORD).err(), Some(Error::Exists));
        let b = open(&pb, WORD);
        settled(&b);
        assert_eq!(on(&b, |o| all(o)), ["eins"]);

        // Back and forth, and both at once.
        add(&a, "Neu", "von A");
        settled(&a);
        until(&b, "b sees it", |o| o.items.len() == 2);
        settled(&b);
        set(&a, "Bank", "BankA");
        set(&b, "Bank", "BankB");
        settled(&a);
        settled(&b);
        settled(&a);
        let want = ["BankA", "BankB", "von A"];
        assert_eq!(
            (on(&a, |o| all(o)), on(&b, |o| all(o))),
            (
                want.map(String::from).to_vec(),
                want.map(String::from).to_vec()
            )
        );

        // Now it is quiet: nobody sends the same thing back and forth.
        let name = |s: &Safe| on(s, |o| o.sync.as_ref().unwrap().etag.clone());
        let before = name(&a);
        for _ in 0..3 {
            settled(&b);
            settled(&a);
        }
        assert_eq!((name(&a), name(&b)), (before.clone(), before));

        // Locked in the middle of it: the change is still sent.
        settled(&b);
        add(&b, "Zuletzt", "vor dem Sperren");
        b.lock();
        assert!(!b.is_open());
        b.finish(false);
        until(&a, "a sees the last one", |o| {
            all(o).contains(&"vor dem Sperren".into())
        });

        // While an entry is being written nothing changes under it.
        let b = open(&pb, WORD);
        settled(&b);
        on(&b, |o| {
            o.edit = Some(safe::Edit {
                id: None,
                draft: Default::default(),
                before: Default::default(),
            })
        });
        add(&a, "Spaeter", "wartet");
        settled(&a);
        on(&b, |o| b.sync(o, true));
        std::thread::sleep(Duration::from_millis(400));
        assert!(!on(&b, |o| all(o)).contains(&"wartet".into()));
        on(&b, |o| o.edit = None);
        until(&b, "then it comes", |o| all(o).contains(&"wartet".into()));
        settled(&b);

        // An older file put back does not take the news away from the others.
        let old = Vault::open(&pb, WORD, None)
            .unwrap()
            .versions()
            .last()
            .unwrap()
            .path
            .clone();
        b.lock();
        b.finish(false);
        std::fs::copy(old, &pb).unwrap();
        let b = open(&pb, WORD);
        settled(&b);
        settled(&a);
        assert!(on(&a, |o| all(o)).contains(&"wartet".into()));
        assert_eq!(on(&a, |o| all(o)), on(&b, |o| all(o)));

        // A copy elsewhere waits until it is asked for.
        let pc = d.path().join("c.kdbx");
        std::fs::copy(&pb, &pc).unwrap();
        let c = open(&pc, WORD);
        assert!(on(&c, |o| o.sync.as_ref().unwrap().paused));
        on(&c, |o| o.sync.as_mut().unwrap().paused = false);
        settled(&c);

        // A new master password is asked for once on the other device.
        on(&a, |o| {
            set_password(&mut o.vault, "ein anderes Wort").unwrap()
        });
        settled(&a);
        assert_eq!(sign_in(&at, "ada", WORD).err(), Some(Error::Login));
        assert!(sign_in(&at, "ada", "ein anderes Wort").is_ok());
        until(&b, "b notices", |o| {
            o.sync.as_ref().unwrap().trouble == Some(Error::OtherKey)
        });
        on(&b, |o| {
            o.sync.as_mut().unwrap().other = Some(Keys::new("ein anderes Wort", None).unwrap())
        });
        settled(&b);
        assert!(on(&b, |o| o.vault.is_password("ein anderes Wort")));
        b.lock();
        b.finish(false);
        assert_eq!(Vault::open(&pb, WORD, None).err(), Some(Error::Password));

        // Off the server, but not off the devices.
        on(&a, |o| a.disconnect(o));
        until(&a, "gone", |o| o.sync.is_none() && !o.vault.dirty());
        assert_eq!(
            join(&d.path().join("x"), "ein anderes Wort").err(),
            Some(Error::Login)
        );
        let b = open(&pb, "ein anderes Wort");
        until(&b, "b is told", |o| {
            o.sync.as_ref().unwrap().trouble == Some(Error::NotThere)
        });
        assert!(on(&b, |o| all(o)).contains(&"wartet".into()));
    }
    #[test]
    fn a_folder_for_two_people() {
        let d = tempfile::tempdir().unwrap();
        let at = server(d.path().join("server"));
        let quick = Strength {
            memory: 1 << 20,
            rounds: 1,
        };
        let begin = |name: &str| {
            let p = d.path().join(format!("{name}.kdbx"));
            Vault::create(&p, WORD, None, name, quick).unwrap();
            open(&p, WORD)
        };
        let (a, b) = (begin("ada"), begin("bo"));
        add(&a, "Privat", "nur ada");
        on(&a, |o| {
            a.connect(o, at.clone(), "Ada".into(), ACCESS.to_owned().into())
        });
        until(&a, "ada", |o| o.sync.is_some());
        settled(&a);
        let account = Account::new("ada", WORD).unwrap();
        let token = invite(&at, &account.pass(), "bo");
        let way = format!("{at}/#e.{token}");
        on(&b, |o| b.connect(o, at.clone(), "Bo".into(), way.into()));
        until(&b, "bo", |o| o.sync.is_some());
        settled(&b);

        // Ada shares a folder with one entry, Bo takes it.
        on(&a, |o| {
            let g = o.vault.add_group(o.vault.root(), "Einkauf").unwrap();
            let draft = Draft {
                title: "Laden".into(),
                password: "eins".to_owned().into(),
                group: g,
                ..Default::default()
            };
            o.vault.add(&draft).unwrap();
            o.read();
            a.offer(o, g)
        });
        until(&a, "ticket", |o| matches!(o.ticket, safe::Task::Done(_)));
        let link = on(&a, |o| match &o.ticket {
            safe::Task::Done(l) => l.clone(),
            _ => unreachable!(),
        });
        on(&b, |o| b.accept(o, &link));
        until(&b, "bo has it", |o| all(o) == ["eins"]);
        settled(&b);
        // Once only.
        on(&b, |o| b.accept(o, &link));
        until(&b, "used", |o| {
            matches!(o.ticket, safe::Task::Failed(Error::Invitation))
        });

        // Changes go both ways, and a last one while locking.
        set(&b, "Laden", "zwei");
        settled(&b);
        until(&a, "ada sees it", |o| all(o).contains(&"zwei".into()));
        settled(&a);
        set(&a, "Laden", "drei");
        on(&a, |o| a.save(o));
        until_saved(&a);
        a.lock();
        a.finish(false);
        until(&b, "bo sees it", |o| all(o) == ["drei"]);
        settled(&b);

        // Quiet afterwards.
        let state = |s: &Safe| {
            on(s, |o| {
                let c = &o.sync.as_ref().unwrap().commons;
                (
                    c.values().map(|c| c.etag.clone()).collect::<Vec<_>>(),
                    o.vault.revision(),
                )
            })
        };
        let a = open(&d.path().join("ada.kdbx"), WORD);
        settled(&a);
        settled(&b);
        settled(&a);
        let before = (state(&a), state(&b));
        settled(&a);
        settled(&b);
        assert_eq!(before, (state(&a), state(&b)));

        // It ends for both, and everybody keeps a copy.
        on(&b, |o| {
            let g = o.vault.folders()[0].group;
            b.leave(o, g, true)
        });
        until(&a, "ended", |o| o.vault.folders().is_empty());
        until(&b, "ended too", |o| o.vault.folders().is_empty());
        assert_eq!(on(&b, |o| all(o)), ["drei"]);
        assert_eq!(on(&a, |o| all(o)), ["drei", "nur ada"]);
    }
    fn until_saved(s: &Safe) {
        let began = Instant::now();
        while on(s, |o| o.saving || o.vault.dirty()) {
            assert!(began.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5))
        }
    }
    /// The page does this, not the app.
    fn invite(at: &str, pass: &str, name: &str) -> String {
        use std::io::{Read, Write};
        let host = at.trim_start_matches("http://");
        let mut c = std::net::TcpStream::connect(host).unwrap();
        let name = hex::encode(name);
        let first = ["POST", "/v1/einladung", "HTTP/1.1"].join(" ");
        for line in [
            first,
            format!("host: {host}"),
            format!("authorization: {pass}"),
            format!("x-wyrmvault-name: {name}"),
            "content-length: 0\r\nconnection: close\r\n".into(),
        ] {
            write!(c, "{line}\r\n").unwrap()
        }
        let mut all = String::new();
        c.read_to_string(&mut all).unwrap();
        all.rsplit("\r\n").next().unwrap().to_owned()
    }
}
