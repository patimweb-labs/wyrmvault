//! WyrmVault: keeps passwords in a file that belongs to you.
#![cfg_attr(windows, windows_subsystem = "windows")]
mod ask;
mod bridge;
mod browser;
mod clip;
mod dialogs;
mod health;
#[allow(dead_code)]
mod icons;
mod import;
#[allow(dead_code)]
mod lang;
mod life;
mod list;
mod safe;
mod share;
mod shell;
mod sync;
#[allow(dead_code)]
mod theme;
mod update;
mod watch;
#[allow(dead_code)]
mod widgets;
mod window;

use eframe::egui::*;
use lang::{t, tf};
use safe::{Open, Safe};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use theme::{look, round, Tone};
use widgets::*;
use wyrmvault_core::generator::{self, Letters};
use wyrmvault_core::{Error, Strength, Uuid, Vault, Zeroizing};

#[global_allocator]
static WIPING: wyrmvault_core::Wiping = wyrmvault_core::Wiping;
const LOGO: &[u8] = include_bytes!("../assets/icon.png");
/// Smallest and first size.
const FULL: (Vec2, Vec2) = (vec2(360., 480.), vec2(1180., 760.));

pub type Waker = Arc<Mutex<Option<Context>>>;
pub fn wake(w: &Waker) {
    // Not while the lock is held: the window may be drawing.
    let ctx = w.lock().unwrap().clone();
    if let Some(ctx) = ctx {
        ctx.request_repaint()
    }
}
pub fn profile_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("WYRMVAULT_PROFILE") {
        return dir.into();
    }
    let home = if cfg!(windows) { "APPDATA" } else { "HOME" };
    PathBuf::from(std::env::var_os(home).unwrap_or_else(|| ".".into())).join(".wyrmvault")
}
fn own_folder() -> PathBuf {
    let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    PathBuf::from(std::env::var_os(home).unwrap_or_else(|| ".".into()))
}
/// Short, and without the name of the user, who may be sharing the screen.
fn short(p: &Path) -> String {
    match p.strip_prefix(own_folder()) {
        Ok(rest) if !cfg!(windows) => Path::new("~").join(rest).display().to_string(),
        _ => p.display().to_string(),
    }
}
fn documents() -> PathBuf {
    let home = own_folder();
    let named = std::fs::read_to_string(home.join(".config/user-dirs.dirs")).unwrap_or_default();
    let named = named.lines().find_map(|l| {
        let l = l.strip_prefix("XDG_DOCUMENTS_DIR=\"$HOME/")?;
        Some(home.join(l.strip_suffix('"')?))
    });
    let all = [named, Some(home.join("Documents"))];
    let there = all.into_iter().flatten().find(|p| p.is_dir());
    there.unwrap_or(home)
}
/// Nothing in here is secret: no names, no passwords.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Profile {
    /// Vaults that were open before, the last one first.
    vaults: Vec<Known>,
    /// Minutes without a hand on it until the vault locks.
    lock: u32,
    /// Seconds until the clipboard is emptied.
    clip: u32,
    theme: String,
    language: String,
    /// Closing the window leaves the app running.
    tray: bool,
    /// It was said once where the app has gone.
    tray_known: bool,
    /// Look for new versions.
    updates: bool,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct Known {
    path: PathBuf,
    /// Where the key file was, never what is in it.
    key: Option<PathBuf>,
    #[serde(default)]
    backup: Option<i64>,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            vaults: vec![],
            lock: 5,
            clip: 20,
            theme: String::new(),
            language: String::new(),
            tray: true,
            tray_known: false,
            updates: true,
        }
    }
}
impl Profile {
    fn load() -> Self {
        let data = std::fs::read(profile_dir().join("settings.json"));
        data.ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    fn save(&self) {
        let dir = profile_dir();
        let _ = std::fs::create_dir_all(&dir);
        let tmp = dir.join(format!("settings.{}.tmp", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let mut new = std::fs::OpenOptions::new();
        new.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
        let Ok(data) = serde_json::to_vec_pretty(self) else {
            return;
        };
        let written = new
            .open(&tmp)
            .and_then(|mut f| std::io::Write::write_all(&mut f, &data));
        if written.is_ok() {
            let _ = std::fs::rename(tmp, dir.join("settings.json"));
        }
    }
}
fn notify(title: String, body: String) {
    std::thread::spawn(move || {
        let _ = notify_rust::Notification::new()
            .appname("WyrmVault")
            .icon("wyrmvault")
            .summary(&title)
            .body(&body)
            .show();
    });
}
fn pictures(ctx: &Context) -> [TextureHandle; 2] {
    let smooth = TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear));
    let art = include_bytes!("../assets/valley.png");
    [("Dragon", LOGO), ("Valley", art)].map(|(name, bytes)| {
        let img = image::load_from_memory(bytes).unwrap().to_rgba8();
        let size = [img.width() as usize, img.height() as usize];
        let mut img = ColorImage::from_rgba_unmultiplied(size, &img);
        look().tint(&mut img);
        ctx.load_texture(name, img, smooth)
    })
}
/// Fills `area` with the picture, cutting off what does not fit.
fn cover(p: &Painter, texture: &TextureHandle, area: Rect) {
    let ratio = area.aspect_ratio() / texture.aspect_ratio();
    let size = vec2(ratio.min(1.), (1. / ratio).min(1.));
    let from = pos2((1. - size.x) * 0.3, (1. - size.y) * 0.5);
    let part = Rect::from_min_size(from, size);
    p.image(texture.id(), area, part, Color32::WHITE);
}
fn main() -> anyhow::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_ref().is_some_and(|a| a == ask::FLAG) {
        ask::answer(args);
        return Ok(());
    }
    ask::shield();
    if browser::requested() {
        return browser::run();
    }
    let in_tray = first.as_ref().is_some_and(|a| a == "--tray");
    if let Some(p) = first.filter(|_| !in_tray) {
        hand_over(Path::new(&p))
    }
    life::open(in_tray)
}
/// A vault named at the start, as by "open with". The path lies in the profile
/// for a moment, because the app may be running already.
fn hand_over(p: &Path) {
    let Some(p) = std::path::absolute(p).ok().filter(|p| p.is_file()) else {
        return;
    };
    let _ = std::fs::create_dir_all(profile_dir());
    if let Ok(data) = serde_json::to_vec(&p) {
        let _ = std::fs::write(profile_dir().join(HANDED), data);
    }
}
const HANDED: &str = "handed.json";
/// A place for a second factor that nothing lies at yet.
fn free_key() -> PathBuf {
    let name = |n: u32| match n {
        1 => profile_dir().join("WyrmVault.keyx"),
        n => profile_dir().join(format!("WyrmVault {n}.keyx")),
    };
    (1..1000)
        .map(name)
        .find(|p| !p.exists())
        .unwrap_or_else(|| name(1000))
}
/// While no vault is open.
#[derive(PartialEq, Clone, Copy)]
enum Page {
    Unlock,
    Create,
    /// From the server.
    Join,
}
/// From threads that wait for a dialog.
enum Found {
    Import(Result<wyrmvault_core::import::Batch, Error>),
    Attach(Uuid, Result<(String, Vec<u8>), Error>),
    Extract(Uuid, String, PathBuf),
    Vault(PathBuf),
    New(PathBuf),
    Key(PathBuf),
    Copy(PathBuf),
    Verify(PathBuf),
    /// Where the second factor shall lie.
    NewKey(PathBuf),
    KeyCopy(PathBuf),
    Strength(Strength),
    Otp(Result<Zeroizing<String>, Error>),
}
#[derive(PartialEq, Clone, Copy)]
enum Filter {
    All,
    Favourites,
    Bin,
    Group(Uuid),
}
#[derive(PartialEq, Clone)]
enum Dialog {
    Import,
    Health,
    Settings,
    Vault,
    Password,
    /// Give up the second factor.
    Factor,
    /// To a server, and away from it.
    Connect,
    Disconnect,
    /// Folders for several people, perhaps to put an entry into one.
    Share(Option<Uuid>),
    Unshare(Uuid),
    Group(Option<Uuid>, String),
    /// All earlier versions.
    Versions,
    /// Delete for good.
    Delete(Uuid),
    /// Leave the form with changes in it.
    Discard,
}
type Tried = Result<Vault, Error>;
struct App {
    shell: shell::Shell,
    /// The window is closed, the app goes on.
    hidden: bool,
    quitting: bool,
    /// Frames since the start in the tray.
    frames: u8,
    /// The system starts the app at login.
    at_login: bool,
    normal: window::WindowState,
    logo: Option<TextureHandle>,
    art: Option<TextureHandle>,
    pointers: theme::Pointers,
    profile: Profile,
    note: Option<(String, Instant)>,
    news: update::News,
    waker: Waker,
    switch: Option<PathBuf>,
    epoch: u64,
    safe: Safe,
    dialog: Option<Dialog>,
    finding: Option<mpsc::Receiver<Option<Found>>>,
    /// A key is being calculated, that takes a moment.
    trying: Option<mpsc::Receiver<Tried>>,
    failed: Option<Error>,
    page: Page,
    file: Option<PathBuf>,
    key: Option<PathBuf>,
    /// A new vault gets a second factor.
    second: bool,
    /// Typed twice for a new one.
    typed: [Zeroizing<String>; 2],
    /// The one until now, before changing it.
    old: Zeroizing<String>,
    /// The way to a vault on a server.
    server: String,
    name: String,
    folder: Option<Uuid>,
    filter: Filter,
    letters: Letters,
    words: usize,
    by_words: bool,
    generator: bool,
    /// Results of trying earlier versions.
    tested: Vec<(PathBuf, Result<usize, Error>)>,
    testing: Option<mpsc::Receiver<(PathBuf, Result<usize, Error>)>>,
    was_focused: bool,
}
impl App {
    fn new(shell: shell::Shell) -> anyhow::Result<Self> {
        let profile = Profile::load();
        theme::set(&profile.theme);
        lang::set(&profile.language);
        let waker = Waker::default();
        let safe = Safe::new(waker.clone());
        safe.limit(profile.lock);
        let mut app = Self {
            shell,
            hidden: false,
            quitting: false,
            frames: 0,
            at_login: false,
            normal: window::WindowState::load(),
            logo: None,
            art: None,
            pointers: Default::default(),
            page: Page::Unlock,
            file: None,
            key: None,
            second: true,
            profile,
            note: None,
            news: update::News::new(),
            waker,
            switch: None,
            epoch: safe.epoch(),
            safe,
            dialog: None,
            finding: None,
            trying: None,
            failed: None,
            typed: Default::default(),
            old: Default::default(),
            server: String::new(),
            name: String::new(),
            folder: None,
            filter: Filter::All,
            letters: Default::default(),
            words: 6,
            by_words: false,
            generator: false,
            tested: vec![],
            testing: None,
            was_focused: true,
        };
        app.last();
        Ok(app)
    }
    /// Offers the vault that was open last.
    fn last(&mut self) {
        let k = self.profile.vaults.first().cloned();
        self.key = k.as_ref().and_then(|k| k.key.clone());
        self.file = k.map(|k| k.path);
    }
    fn say(&mut self, s: String) {
        self.note = Some((s, Instant::now()))
    }
    fn copy(&mut self, s: &str) {
        let long = self.profile.clip;
        self.safe
            .clip
            .lock()
            .unwrap()
            .copy(s.to_owned().into(), long);
        self.say(tf(
            "Kopiert. Wird nach {} s aus der Zwischenablage gelöscht.",
            &[&long.to_string()],
        ))
    }
    /// A link has to last until it is in the message to the other person.
    fn copy_link(&mut self, s: &str) {
        let mut c = self.safe.clip.lock().unwrap();
        c.copy(s.to_owned().into(), 3600);
        drop(c);
        self.say(t("Link kopiert").into())
    }
    /// Asks the system for a file. The window goes on meanwhile.
    fn find(&mut self, f: impl FnOnce() -> Option<Found> + Send + 'static) {
        if self.finding.is_some() {
            return;
        }
        let (tell, found) = mpsc::channel();
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            let _ = tell.send(f());
            wake(&waker);
        });
        self.finding = Some(found);
    }
    fn attempt(&mut self, f: impl FnOnce() -> Tried + Send + 'static) {
        if self.trying.is_some() {
            return;
        }
        self.failed = None;
        let (tell, tried) = mpsc::channel();
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            let _ = tell.send(f());
            wake(&waker);
        });
        self.trying = Some(tried);
    }
    fn wipe(&mut self) {
        self.typed = Default::default();
        self.old = Default::default();
    }
    /// Also without a window.
    fn mind(&mut self) {
        let epoch = self.safe.epoch();
        if self.epoch != epoch {
            self.epoch = epoch;
            self.trying = None;
            self.finding = None;
            self.testing = None;
            self.tested.clear();
            self.wipe();
        }
        let notes = std::mem::take(&mut *self.safe.notes.lock().unwrap());
        if let Some(n) = notes.into_iter().last() {
            self.say(n)
        }
        if let Some(Ok(f)) = self.finding.as_ref().map(|f| f.try_recv()) {
            self.finding = None;
            match f {
                Some(Found::Import(result)) => {
                    let slot = self.safe.slot.clone();
                    if let Some(o) = slot.lock().unwrap().as_mut() {
                        match result {
                            Ok(batch) => {
                                o.batch = Some(batch);
                                self.dialog = Some(Dialog::Import)
                            }
                            Err(e) => self.say(t(&e.to_string()).into()),
                        }
                    };
                }
                Some(Found::Attach(id, result)) => {
                    let slot = self.safe.slot.clone();
                    if let Some(o) = slot.lock().unwrap().as_mut() {
                        match result.and_then(|(name, data)| o.vault.attach(id, &name, data)) {
                            Ok(()) => o.read(),
                            Err(e) => self.say(t(&e.to_string()).into()),
                        }
                    };
                }
                Some(Found::Extract(id, name, to)) => {
                    let slot = self.safe.slot.clone();
                    let done = slot
                        .lock()
                        .unwrap()
                        .as_ref()
                        .map(|o| o.vault.extract(id, &name, &to));
                    self.told(done, "Anhang gespeichert")
                }
                Some(Found::Vault(p)) => self.choose(p),
                Some(Found::New(p)) => self.file = Some(p),
                Some(Found::Key(p)) => self.key = Some(p),
                Some(Found::Verify(p)) => {
                    if let Some(v) = self
                        .safe
                        .slot
                        .lock()
                        .unwrap()
                        .as_ref()
                        .map(|o| o.vault.clone())
                    {
                        let (tx, rx) = mpsc::channel();
                        let w = self.waker.clone();
                        std::thread::spawn(move || {
                            let r = v.check_copy(&p);
                            let _ = tx.send((p, r));
                            wake(&w);
                        });
                        self.testing = Some(rx);
                    }
                }
                Some(Found::Copy(p)) => self.keep_copy(p),
                Some(Found::NewKey(p)) => self.new_key(p),
                Some(Found::KeyCopy(p)) => {
                    let slot = self.safe.slot.clone();
                    let done = slot
                        .lock()
                        .unwrap()
                        .as_ref()
                        .map(|o| o.vault.copy_key_file(&p));
                    self.told(done, "Kopie der Schlüsseldatei gespeichert")
                }
                Some(Found::Strength(s)) => {
                    let slot = self.safe.slot.clone();
                    let mut slot = slot.lock().unwrap();
                    let done = slot.as_mut().map(|o| o.vault.strengthen(s));
                    self.told(done, "Die Verschlüsselung ist jetzt stärker")
                }
                Some(Found::Otp(r)) => {
                    let slot = self.safe.slot.clone();
                    let mut slot = slot.lock().unwrap();
                    let edit = slot.as_mut().and_then(|o| o.edit.as_mut());
                    match (r, edit) {
                        (Ok(s), Some(e)) => {
                            e.draft.otp = s;
                            self.say(t("QR-Code gelesen").into())
                        }
                        (Err(e), _) => self.say(t(&e.to_string()).into()),
                        _ => (),
                    }
                }
                None => (),
            }
        }
        if let Some(Ok(v)) = self.trying.as_ref().map(|f| f.try_recv()) {
            self.trying = None;
            match v {
                Ok(v) => {
                    self.wipe();
                    self.remember(&v);
                    self.filter = Filter::All;
                    self.tested.clear();
                    self.safe.put(v, self.epoch)
                }
                Err(e) => self.failed = Some(e),
            }
        }
        if let Some(Ok(r)) = self.testing.as_ref().map(|f| f.try_recv()) {
            self.testing = None;
            let text = match r.1 {
                Ok(n) => tf("{} Einträge", &[&n.to_string()]),
                Err(e) => t(&e.to_string()).to_owned(),
            };
            self.say(format!("{} · {text}", short(&r.0)));
            self.tested.push(r)
        }
        self.handed();
    }
    fn told(&mut self, r: Option<Result<(), Error>>, fine: &str) {
        match r {
            Some(Ok(())) => self.say(t(fine).into()),
            Some(Err(e)) => self.say(t(&e.to_string()).into()),
            None => (),
        }
    }
    /// For a vault to come, or for the one that is open.
    fn new_key(&mut self, p: PathBuf) {
        let slot = self.safe.slot.clone();
        let mut slot = slot.lock().unwrap();
        let Some(o) = &mut *slot else {
            self.key = Some(p);
            return;
        };
        let done = wyrmvault_core::make_key_file(&p);
        let done = done.and_then(|_| o.vault.set_key_file(Some(&p)));
        if done.is_ok() {
            self.key = Some(p);
            self.remember(&o.vault)
        }
        self.told(Some(done), "Der zweite Faktor ist eingerichtet")
    }
    fn choose(&mut self, p: PathBuf) {
        let known = self.profile.vaults.iter().find(|k| k.path == p);
        self.key = known.and_then(|k| k.key.clone());
        (self.file, self.page, self.failed) = (Some(p), Page::Unlock, None);
        self.wipe()
    }
    fn handed(&mut self) {
        let file = profile_dir().join(HANDED);
        let Ok(data) = std::fs::read(&file) else {
            return;
        };
        let _ = std::fs::remove_file(file);
        if let Ok(p) = serde_json::from_slice(&data) {
            self.safe.lock();
            self.choose(p)
        }
    }
    fn remember(&mut self, v: &Vault) {
        let path = v.path().to_owned();
        let backup = self
            .profile
            .vaults
            .iter()
            .find(|k| k.path == path)
            .and_then(|k| k.backup);
        self.profile.vaults.retain(|k| k.path != path);
        let key = self.key.clone();
        self.profile.vaults.insert(0, Known { path, key, backup });
        self.profile.vaults.truncate(20);
        self.profile.save()
    }
    fn keep_copy(&mut self, to: PathBuf) {
        let slot = self.safe.slot.clone();
        let done = slot.lock().unwrap().as_ref().map(|o| o.vault.copy_to(&to));
        match done {
            Some(Ok(())) => {
                if let Some(k) = self.profile.vaults.first_mut() {
                    k.backup = Some(chrono::Utc::now().timestamp());
                    self.profile.save();
                }
                self.say(tf("Sicherung gespeichert: {}", &[&short(&to)]))
            }
            Some(Err(e)) => self.say(t(&e.to_string()).into()),
            None => (),
        }
    }
    fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.normal.rescue(&ctx);
        self.normal.observe(&ctx);
        // The mouse alone counts as well, a window left alone does not.
        if ctx.input(|i| !i.events.is_empty() || i.pointer.delta() != Vec2::ZERO) {
            self.safe.awake()
        }
        let focused = ctx.input(|i| i.focused);
        if focused && !std::mem::replace(&mut self.was_focused, focused) {
            self.safe.look()
        }
        self.was_focused = focused;
        ui.painter().rect_filled(ui.max_rect(), 0., look().bg);
        let slot = self.safe.slot.clone();
        let mut slot = slot.lock().unwrap();
        let mut lock = false;
        match &mut *slot {
            Some(o) => {
                self.main(ui, o, &mut lock);
                let safe = self.safe.clone();
                safe.save(o)
            }
            None => {
                // What belongs to an opened vault must not stay behind.
                let ours = matches!(self.dialog, None | Some(Dialog::Settings));
                if !ours {
                    self.dialog = None
                }
                if self.dialog.is_none() && !self.old.is_empty() {
                    self.wipe()
                }
                self.generator = false;
                self.outside(ui)
            }
        }
        self.dialogs(&ctx, slot.as_mut());
        drop(slot);
        if let Some(path) = self.switch.take() {
            self.dialog = None;
            self.choose(path);
            lock = true;
        }
        if lock {
            self.safe.lock();
            self.safe.clip.lock().unwrap().clear()
        }
        self.updates(&ctx);
        self.toast(ui);
        self.pointers.apply(&ctx);
        if self.finding.is_some() || self.trying.is_some() || self.testing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(150))
        }
    }
    fn toast(&mut self, ui: &Ui) {
        let Some((text, at)) = &self.note else { return };
        if at.elapsed() > Duration::from_secs(5) {
            self.note = None;
            return;
        }
        // An area keeps the width of the text before, so this one says its own.
        let font = TextStyle::Body.resolve(ui.style());
        let galley = (ui.painter()).layout_no_wrap(text.clone(), font, look().text);
        let width = (galley.size().x + 1.).min(ui.ctx().content_rect().width() - 64.);
        Area::new(Id::unique("note"))
            .anchor(Align2::CENTER_BOTTOM, vec2(0., -22.))
            .order(Order::Tooltip)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                Frame::new()
                    .fill(look().tile)
                    .stroke(Stroke::new(1., look().edge))
                    .corner_radius(round(10))
                    .inner_margin(Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.label(text.as_str())
                    })
            });
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }
    /// Picture on the left, one thing to do on the right.
    fn outside(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let narrow = area.width() < 760.;
        let cut = if narrow {
            pos2(area.right(), area.top() + 130.)
        } else {
            pos2(area.left() + area.width() * 0.54, area.bottom())
        };
        let art = Rect::from_min_max(area.min, cut);
        let p = ui.painter().with_clip_rect(art);
        if let (Some(a), Some(logo)) = (&self.art, &self.logo) {
            cover(&p, a, art);
            // Darker behind the name.
            let mut mesh = Mesh::default();
            let top = art.bottom() - 220_f32.min(art.height());
            for (x, y, c) in [
                (art.left(), top, Color32::TRANSPARENT),
                (art.right(), top, Color32::TRANSPARENT),
                (art.right(), art.bottom(), look().bg),
                (art.left(), art.bottom(), look().bg),
            ] {
                mesh.colored_vertex(pos2(x, y), c);
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            p.add(mesh);
            let size = if narrow { 48. } else { 66. };
            let at = art.left_bottom() + vec2(36., -size - if narrow { 14. } else { 44. });
            let whole = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
            let place = Rect::from_min_size(at, Vec2::splat(size));
            p.image(logo.id(), place, whole, Color32::WHITE);
            let x = place.right() + 18.;
            let y = place.center().y;
            let width = art.right() - x - 16.;
            let text = look().text;
            line(&p, pos2(x, y - 12.), width, "WyrmVault", bold(28.), text);
            let under = t("Deine Passwörter in deiner Datei");
            let font = FontId::proportional(14.5);
            line(&p, pos2(x, y + 18.), width, under, font, text);
        }
        let rest = if narrow {
            Rect::from_min_max(pos2(area.left(), cut.y), area.max)
        } else {
            Rect::from_min_max(pos2(cut.x, area.top()), area.max)
        };
        look().backdrop(ui.painter(), rest);
        let mut inner = rest.shrink2(vec2(if narrow { 24. } else { 40. }, 24.));
        let spare = (inner.width() - 460.).max(0.);
        inner = inner.shrink2(vec2(spare / 2., 0.));
        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                let width = ui.available_width();
                ui.set_width(width);
                if !narrow {
                    ui.add_space((inner.height() * 0.14).max(0.));
                }
                match self.page {
                    Page::Unlock => self.unlock(ui, width),
                    Page::Create => self.create(ui, width),
                    Page::Join => self.join(ui, width),
                }
                ui.add_space(8.);
                let more = btn(icons::SETTINGS_2, "Einstellungen", Tone::Ghost).width(width);
                if ui.add(more).clicked() {
                    self.show_settings()
                }
            })
        });
    }
    fn show_settings(&mut self) {
        self.at_login = shell::login::on(life::PROGRAM);
        self.dialog = Some(Dialog::Settings);
    }
    fn trouble(&self, ui: &mut Ui) {
        if let Some(e) = self.failed {
            ui.add_space(4.);
            callout(ui, icons::CIRCLE_ALERT, look().red, &e.to_string());
        }
    }
    fn unlock(&mut self, ui: &mut Ui, width: f32) {
        let busy = self.trying.is_some();
        let Some(file) = self.file.clone() else {
            ui.label(title("Dein Tresor", 26.));
            ui.add_space(12.);
            hint(
                ui,
                "Ein Tresor ist eine verschlüsselte Datei auf deinem Gerät. Nur dein Masterpasswort öffnet sie.",
            );
            let b = btn(icons::PLUS, "Neuen Tresor anlegen", Tone::Primary).width(width);
            if ui.add(b).clicked() {
                self.begin_create()
            }
            ui.add_space(16.);
            hint(
                ui,
                "Auch Tresore aus KeePass und KeePassXC lassen sich öffnen.",
            );
            let b = btn(icons::FOLDER_OPEN, "Vorhandenen Tresor öffnen", Tone::On).width(width);
            if ui.add(b).clicked() {
                self.pick_vault()
            }
            ui.add_space(10.);
            hint(ui, "Du hast schon ein Konto auf einem eigenen Server?");
            let b = btn(icons::SERVER, "Anmelden", Tone::On).width(width);
            if ui.add(b).clicked() {
                self.begin_join()
            }
            return;
        };
        ui.label(title("Tresor öffnen", 26.));
        ui.add_space(12.);
        let name = file.file_stem().unwrap_or_default().to_string_lossy();
        ui.horizontal(|ui| {
            icon_label(ui, icons::LOCK, 18., look().gold);
            ui.vertical(|ui| {
                ui.add(Label::new(title(&name, 17.)).truncate());
                let at = RichText::new(short(&file)).color(look().dim).size(13.);
                ui.add(Label::new(at).truncate());
            })
        });
        ui.add_space(8.);
        let place = "Masterpasswort";
        let r = field(
            ui,
            "master",
            icons::KEY_ROUND,
            &mut self.typed[0],
            place,
            width,
            true,
        );
        // Before the focus goes back into the field.
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let nothing = ui.memory(|m| m.focused().is_none());
        if nothing && self.dialog.is_none() && !busy {
            r.request_focus()
        }
        if let Some(k) = &self.key {
            let name = k.file_name().unwrap_or_default().to_string_lossy();
            let text = tf("Schlüsseldatei: {}", &[&name]);
            let mut gone = false;
            ui.horizontal(|ui| {
                hint(ui, &text);
                let b = icon_btn(icons::X, "Entfernen", Tone::Ghost);
                gone = ui.add(b).clicked();
            });
            if gone {
                self.key = None
            }
        }
        self.trouble(ui);
        ui.add_space(8.);
        let label = if busy {
            "Schlüssel wird berechnet"
        } else {
            "Öffnen"
        };
        let ready = !busy && (!self.typed[0].is_empty() || self.key.is_some());
        let b = btn(icons::DOOR_OPEN, label, Tone::Primary).width(width);
        let go = ui.add_enabled(ready, b).clicked();
        if go || enter && ready {
            let (word, key, file) = (self.typed[0].clone(), self.key.clone(), file.clone());
            self.attempt(move || Vault::open(&file, &word, key.as_deref()))
        }
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            let b = btn(icons::KEY_ROUND, "Schlüsseldatei", Tone::Ghost);
            if self.key.is_none() && ui.add(b).clicked() {
                let at = self.key_folder();
                self.find(move || ask::ask(ask::What::Key, at, "").map(Found::Key))
            }
            let b = btn(icons::FOLDER_OPEN, "Anderer Tresor", Tone::Ghost);
            if ui.add(b).clicked() {
                self.pick_vault()
            }
            if ui
                .add(btn(icons::PLUS, "Neuer Tresor", Tone::Ghost))
                .clicked()
            {
                self.begin_create()
            }
            let b = btn(icons::SERVER, "Anmelden", Tone::Ghost);
            if ui.add(b).clicked() {
                self.begin_join()
            }
        });
        let others: Vec<_> = self.profile.vaults.iter().map(|k| k.path.clone()).collect();
        let others: Vec<_> = others.into_iter().filter(|p| *p != file).collect();
        if !others.is_empty() {
            ui.add_space(6.);
            ui.label(
                RichText::new(t("Zuletzt geöffnet"))
                    .color(look().dim)
                    .size(13.),
            );
            ScrollArea::vertical().max_height(155.).show(ui, |ui| {
                for p in others {
                    let name = short(&p);
                    if entry(ui, icons::LOCK, &name, look().text) {
                        self.choose(p)
                    }
                }
            });
        }
    }
    fn pick_vault(&mut self) {
        let at = self
            .file
            .as_ref()
            .and_then(|p| p.parent())
            .map(Path::to_owned);
        let at = at.unwrap_or_else(documents);
        self.find(move || ask::ask(ask::What::Vault, at, "").map(Found::Vault))
    }
    /// Beside the vault it would lie in every copy of that folder.
    fn key_folder(&self) -> PathBuf {
        let at = self.key.as_ref().and_then(|k| k.parent());
        at.map(Path::to_owned).unwrap_or_else(profile_dir)
    }
    fn begin_join(&mut self) {
        self.begin_create();
        (self.page, self.key) = (Page::Join, None)
    }
    /// Where a new file goes.
    fn place(&mut self, ui: &mut Ui) {
        let file = self.file.clone().unwrap_or_default();
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let b = icon_btn(icons::FOLDER_OPEN, "Speicherort ändern", Tone::Plain);
                if ui.add(b).clicked() {
                    let (at, name) = (file.parent().map(Path::to_owned), file.file_name());
                    let name = name.unwrap_or_default().to_string_lossy().into_owned();
                    let at = at.unwrap_or_else(documents);
                    self.find(move || ask::ask(ask::What::NewVault, at, &name).map(Found::New))
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    icon_label(ui, icons::LOCK, 18., look().gold);
                    ui.add(Label::new(short(&file)).truncate())
                });
            })
        });
    }
    fn begin_create(&mut self) {
        self.wipe();
        let free = |n: u32| {
            let name = match n {
                1 => format!("{}.kdbx", t("Tresor")),
                n => format!("{} {n}.kdbx", t("Tresor")),
            };
            documents().join(name)
        };
        self.file = (1..100).map(free).find(|p| !p.exists());
        (self.page, self.failed, self.second) = (Page::Create, None, true);
        self.key = Some(free_key());
    }
    fn create(&mut self, ui: &mut Ui, width: f32) {
        let busy = self.trying.is_some();
        ui.label(title("Neuen Tresor anlegen", 26.));
        ui.add_space(8.);
        let file = self.file.clone().unwrap_or_default();
        self.place(ui);
        self.new_password(ui, width);
        ui.add_space(6.);
        switch(ui, &mut self.second, "Zweiter Faktor: Schlüsseldatei");
        if self.second {
            hint(
                ui,
                "Wer nur dein Passwort und den Tresor hat, kommt damit nicht hinein. Dieses Gerät merkt sich, wo die Datei liegt.",
            );
            let key = self.key.clone().unwrap_or_default();
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = icon_btn(icons::FOLDER_OPEN, "Speicherort ändern", Tone::Plain);
                    if ui.add(b).clicked() {
                        self.ask_new_key()
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        icon_label(ui, icons::KEY_ROUND, 18., look().gold);
                        ui.add(Label::new(short(&key)).truncate())
                    });
                })
            });
        }
        let text = match self.second {
            true => "Vergisst du das Masterpasswort oder verlierst die Schlüsseldatei, kann niemand den Tresor öffnen, auch wir nicht. Bewahre eine Kopie der Datei auf einem USB-Stick auf.",
            false => "Vergisst du das Masterpasswort, kann niemand den Tresor öffnen, auch wir nicht.",
        };
        callout(ui, icons::INFO, look().gold, text);
        self.trouble(ui);
        ui.add_space(8.);
        let label = if busy {
            "Schlüssel wird berechnet"
        } else {
            "Tresor anlegen"
        };
        let b = btn(icons::SHIELD_CHECK, label, Tone::Primary).width(width);
        if ui.add_enabled(self.new_is_fine() && !busy, b).clicked() {
            let word = self.typed[0].clone();
            let name = file
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            self.key = self.key.take().filter(|_| self.second);
            let key = self.key.clone();
            self.attempt(move || {
                if file.exists() {
                    return Err(Error::Exists);
                }
                if let Some(k) = &key {
                    if let Some(d) = k.parent() {
                        let _ = std::fs::create_dir_all(d);
                    }
                    wyrmvault_core::make_key_file(k)?;
                }
                let new = Vault::create(&file, &word, key.as_deref(), &name, Strength::fitting()?);
                // Without a vault nobody needs the file that was just made.
                if let (Err(_), Some(k)) = (&new, &key) {
                    let _ = std::fs::remove_file(k);
                }
                new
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
    fn ask_new_key(&mut self) {
        let at = self.key_folder();
        self.find(move || ask::ask(ask::What::NewKey, at, "WyrmVault.keyx").map(Found::NewKey))
    }
    fn new_is_fine(&self) -> bool {
        self.typed[0] == self.typed[1] && generator::score(&self.typed[0]) >= 3
    }
    /// Twice, with an opinion about it.
    fn new_password(&mut self, ui: &mut Ui, width: f32) {
        let [a, b] = &mut self.typed;
        ui.add_space(4.);
        field(
            ui,
            "new",
            icons::KEY_ROUND,
            a,
            "Neues Masterpasswort",
            width,
            true,
        );
        ui.add_space(4.);
        field(ui, "again", icons::KEY_ROUND, b, "Noch einmal", width, true);
        ui.add_space(6.);
        let score = generator::score(a);
        let share = if a.is_empty() {
            0.
        } else {
            (score as f32 + 1.) / 5.
        };
        let color = match score {
            0 | 1 => look().red,
            2 => look().gold,
            _ => look().mint,
        };
        list::bar(ui, share, color);
        ui.add_space(4.);
        let text = match score {
            _ if a.is_empty() => "Gut sind mehrere Wörter, die nichts miteinander zu tun haben.",
            0 | 1 => "Leicht zu erraten",
            2 => "Noch zu schwach",
            _ if b.is_empty() => "Stark. Gib es noch einmal ein.",
            _ if a != b => "Die beiden Eingaben sind verschieden.",
            _ => "Stark",
        };
        hint(ui, text);
    }
}
