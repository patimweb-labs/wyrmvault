//! The opened vault, shared with the threads that lock it. Locking must not
//! wait for the window: behind a lock screen nothing is drawn.
use super::*;
use wyrmvault_core::{otp, Draft, Error, Extra, GroupLine, Item, Uuid, Vault};

/// An entry being written. Without id it is a new one.
pub struct Edit {
    pub id: Option<Uuid>,
    pub draft: Draft,
    pub before: Draft,
}
/// Everything that has to be gone after locking.
/// Something the server is asked for from a dialog.
pub enum Task {
    Idle,
    Busy,
    Done(Zeroizing<String>),
    Failed(Error),
}
pub struct Open {
    pub batch: Option<wyrmvault_core::import::Batch>,
    pub report: Option<health::Report>,
    pub(super) session: Arc<()>,
    /// To other devices, if there is a server.
    pub sync: Option<sync::Sync>,
    /// While it is being put there for the first time, and why not.
    pub connecting: Option<Result<(), Error>>,
    /// The address that gives a folder to somebody.
    pub ticket: Task,
    pub vault: Vault,
    pub items: Vec<Item>,
    pub groups: Vec<GroupLine>,
    pub shown: Option<Shown>,
    pub edit: Option<Edit>,
    pub made: Zeroizing<String>,
    pub search: String,
    pub saving: bool,
    pub trouble: Option<Error>,
}
/// The entry on the right.
pub struct Shown {
    pub id: Uuid,
    pub draft: Draft,
    pub extras: Vec<Extra>,
    pub earlier: Vec<(String, Zeroizing<String>)>,
    /// Names of what is not hidden at the moment.
    pub bare: Vec<String>,
}
impl Open {
    pub fn new(vault: Vault) -> Self {
        let mut o = Self {
            session: Arc::new(()),
            batch: None,
            report: None,
            sync: sync::Sync::of(&vault),
            connecting: None,
            ticket: Task::Idle,
            vault,
            items: vec![],
            groups: vec![],
            shown: None,
            edit: None,
            made: Default::default(),
            search: String::new(),
            saving: false,
            trouble: None,
        };
        o.read();
        o
    }
    /// After every change.
    pub fn read(&mut self) {
        self.report = None;
        self.items = self.vault.items();
        self.groups = self.vault.groups();
        if let Some(id) = self.shown.as_ref().map(|s| s.id) {
            self.show(id)
        }
    }
    pub fn show(&mut self, id: Uuid) {
        let get = || -> Result<Shown, Error> {
            let when = |w: Option<_>| w.map(wyrmvault_core::when).unwrap_or_default();
            let earlier = self.vault.earlier(id)?.into_iter();
            Ok(Shown {
                id,
                draft: self.vault.draft(id)?,
                extras: self.vault.extras(id)?,
                earlier: earlier.map(|(w, p)| (when(w), p)).collect(),
                bare: vec![],
            })
        };
        self.shown = get().ok()
    }
    /// Takes over what is in the form.
    pub fn finish_edit(&mut self) -> Result<(), Error> {
        if let Some(e) = &mut self.edit {
            e.draft.otp = otp::tidy(&e.draft.otp, &e.draft.title)?
        }
        self.store_edit()
    }
    /// When nobody can be asked any more.
    fn rescue_edit(&mut self) {
        if let Some(e) = &mut self.edit {
            let was = e.before.otp.clone();
            e.draft.otp = otp::tidy(&e.draft.otp, &e.draft.title).unwrap_or(was)
        }
        let _ = self.store_edit();
    }
    fn store_edit(&mut self) -> Result<(), Error> {
        let Some(mut e) = self.edit.take() else {
            return Ok(());
        };
        if e.draft == e.before {
            return Ok(());
        }
        if e.draft.title.trim().is_empty() {
            e.draft.title = t("Ohne Titel").into()
        }
        let result = match e.id {
            Some(id) => self.vault.change(id, &e.draft).map(|_| id),
            None => self.vault.add(&e.draft),
        };
        let id = match result {
            Ok(id) => id,
            Err(err) => {
                self.edit = Some(e);
                return Err(err);
            }
        };
        self.read();
        self.show(id);
        Ok(())
    }
}
pub type Slot = Arc<Mutex<Option<Open>>>;
/// What the thread that watches has to know.
struct Idle {
    last: Instant,
    limit: Duration,
}
#[derive(Clone)]
pub struct Safe {
    epoch: Arc<std::sync::atomic::AtomicU64>,
    pub slot: Slot,
    idle: Arc<Mutex<Idle>>,
    /// Messages for the window.
    pub notes: Arc<Mutex<Vec<String>>>,
    jobs: Arc<Mutex<Vec<std::thread::JoinHandle<()>>>>,
    pub clip: Arc<Mutex<clip::Clip>>,
    pub(super) waker: Waker,
}
impl Safe {
    /// Without anybody who watches the computer.
    pub(super) fn quiet(waker: Waker) -> Self {
        Self {
            epoch: Default::default(),
            slot: Default::default(),
            idle: Arc::new(Mutex::new(Idle {
                last: Instant::now(),
                limit: Duration::from_secs(300),
            })),
            notes: Default::default(),
            jobs: Default::default(),
            clip: Arc::new(Mutex::new(clip::Clip::new())),
            waker,
        }
    }
    pub fn new(waker: Waker) -> Self {
        let s = Self::quiet(waker);
        let me = s.clone();
        watch::start(move |why| match why {
            watch::Why::Away => {
                me.lock();
                me.clip.lock().unwrap().clear()
            }
            watch::Why::Look => {
                let i = me.idle.lock().unwrap();
                let over = i.last.elapsed() > i.limit;
                drop(i);
                if over {
                    me.lock()
                } else if let Some(o) = me.slot.lock().unwrap().as_mut() {
                    me.sync(o, false)
                }
            }
        });
        s
    }
    pub fn awake(&self) {
        self.idle.lock().unwrap().last = Instant::now()
    }
    pub fn limit(&self, minutes: u32) {
        self.idle.lock().unwrap().limit = Duration::from_secs(minutes as u64 * 60)
    }
    pub fn is_open(&self) -> bool {
        self.slot.lock().unwrap().is_some()
    }
    pub fn epoch(&self) -> u64 {
        self.epoch.load(std::sync::atomic::Ordering::Acquire)
    }
    pub fn put(&self, v: Vault, epoch: u64) {
        self.awake();
        let mut slot = self.slot.lock().unwrap();
        if self.epoch() == epoch && slot.is_none() {
            *slot = Some(Open::new(v))
        }
    }
    /// Gone at once. What is not in the file yet is written afterwards.
    pub fn lock(&self) {
        let taken = {
            let mut slot = self.slot.lock().unwrap();
            self.epoch.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            slot.take()
        };
        let Some(mut o) = taken else { return };
        let ctx = self.waker.lock().unwrap().clone();
        if let Some(ctx) = ctx {
            // Text fields remember what was typed, for undoing.
            ctx.data_mut(|d| d.remove_by_type::<text_edit::TextEditState>());
            ctx.request_repaint();
        }
        // Better a half finished entry than a lost password.
        o.rescue_edit();
        let full = *o.vault.access() == wyrmvault_core::Access::Full;
        if !o.vault.dirty() && (o.sync.is_none() || !full) {
            return;
        }
        let notes = self.notes.clone();
        self.job(move || {
            let Err(why) = o.vault.save() else {
                return sync::farewell(o);
            };
            let text = match o.vault.save_beside() {
                Ok(p) => tf(
                    "Dein Stand liegt jetzt daneben: {}",
                    &[&p.file_name().unwrap_or_default().to_string_lossy()],
                ),
                Err(_) => match o.vault.rescue_to(&profile_dir().join("recovery")) {
                    Ok(path) => tf("Rettungskopie: {}", &[&short(&path)]),
                    Err(_) => t("Die letzte Änderung ist verloren.").into(),
                },
            };
            let text = format!("{}. {text}", t(&why.to_string()));
            notes.lock().unwrap().push(text.clone());
            notify(t("WyrmVault konnte nicht speichern").into(), text);
        });
    }
    fn job(&self, f: impl FnOnce() + Send + 'static) {
        let mut all = self.jobs.lock().unwrap();
        all.retain(|j| !j.is_finished());
        all.push(std::thread::spawn(f));
    }
    /// In the background, `o` is what lies in the slot.
    pub fn save(&self, o: &mut Open) {
        if !o.vault.dirty() || o.saving || o.trouble.is_some() {
            return;
        }
        (o.saving, o.trouble) = (true, None);
        let session = o.session.clone();
        let (v, me) = (o.vault.clone(), self.clone());
        self.job(move || {
            let done = v.save();
            let mut slot = me.slot.lock().unwrap();
            if let Some(o) = slot.as_mut().filter(|o| Arc::ptr_eq(&session, &o.session)) {
                o.saving = false;
                match done {
                    // There may be more by now.
                    Ok(()) => {
                        me.save(o);
                        me.sync(o, true)
                    }
                    Err(e) => o.trouble = Some(e),
                }
            }
            drop(slot);
            wake(&me.waker);
        });
    }
    /// Another program has written: takes its state, ours remains beside it.
    pub fn take_theirs(&self, o: &mut Open) {
        o.saving = true;
        let session = o.session.clone();
        let (v, me) = (o.vault.clone(), self.clone());
        self.job(move || {
            let beside = match v.dirty() {
                true => v.save_beside().map(Some),
                false => Ok(None),
            };
            let new = beside.and_then(|b| Ok((b, v.reopen()?)));
            let mut slot = me.slot.lock().unwrap();
            if let Some(o) = slot.as_mut().filter(|o| Arc::ptr_eq(&session, &o.session)) {
                if o.vault.revision() != v.revision() || o.edit.is_some() {
                    o.saving = false;
                    o.trouble = Some(Error::Changed);
                    return;
                }
                match new {
                    Ok((beside, new)) => {
                        *o = Open::new(new);
                        let text = match beside {
                            Some(p) => tf(
                                "Dein Stand liegt jetzt daneben: {}",
                                &[&p.file_name().unwrap_or_default().to_string_lossy()],
                            ),
                            None => t("Tresor neu geladen").into(),
                        };
                        me.notes.lock().unwrap().push(text);
                    }
                    Err(e) => (o.saving, o.trouble) = (false, Some(e)),
                }
            }
            drop(slot);
            wake(&me.waker);
        });
    }
    /// Whether another program has written, asked when the window comes back.
    pub fn look(&self) {
        let slot = self.slot.lock().unwrap();
        let Some(o) = slot.as_ref().filter(|o| !o.saving) else {
            return;
        };
        let session = o.session.clone();
        let (v, me) = (o.vault.clone(), self.clone());
        self.job(move || {
            if v.untouched() != Ok(false) {
                return;
            }
            if let Some(o) = me
                .slot
                .lock()
                .unwrap()
                .as_mut()
                .filter(|o| Arc::ptr_eq(&session, &o.session))
            {
                // Nothing of ours is at stake, and nobody is writing.
                match o.vault.dirty() || o.edit.is_some() || o.saving {
                    true => o.trouble = Some(Error::Changed),
                    false => me.take_theirs(o),
                }
            }
            wake(&me.waker);
        });
    }
    /// Before the window or the whole program ends.
    pub fn finish(&self, all: bool) {
        self.lock();
        loop {
            let Some(j) = self.jobs.lock().unwrap().pop() else {
                break;
            };
            let _ = j.join();
        }
        if all {
            self.clip.lock().unwrap().finish()
        }
    }
}

#[test]
fn old_reload_must_not_replace_new_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let make = |name: &str| {
        Vault::create(
            &dir.join(name),
            "synthetic sample",
            None,
            name,
            wyrmvault_core::Strength {
                memory: 1 << 20,
                rounds: 1,
            },
        )
        .unwrap()
    };
    let a = make("alpha.kdbx");
    let b = make("beta.kdbx");
    let current = b.path().to_owned();
    let safe = Safe::quiet(Default::default());
    let expired = safe.epoch();
    safe.lock();
    safe.put(a.clone(), expired);
    assert!(!safe.is_open());
    safe.put(a, safe.epoch());
    {
        let mut slot = safe.slot.lock().unwrap();
        safe.take_theirs(slot.as_mut().unwrap());
        // Model vault A closing and B opening before the job can publish.
        drop(slot.take());
        *slot = Some(Open::new(b));
    }
    let job = safe.jobs.lock().unwrap().pop().unwrap();
    job.join().unwrap();
    assert_eq!(
        safe.slot.lock().unwrap().as_ref().unwrap().vault.path(),
        current
    );
}
