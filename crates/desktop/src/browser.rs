//! A window for one request of the browser: fill in a login, make a passkey or
//! sign in with one. No listening socket, no vault keys in the browser.
use super::*;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};

pub const CHROME: &str = "chrome-extension://jciniokbphmjgglbogfmnmdldajhjekn/";
pub const FIREFOX: &str = "vault@wyrmtools.local";

pub fn requested() -> bool {
    let mut args = std::env::args_os().skip(1);
    args.next().is_some_and(|s| s == CHROME) || args.next().is_some_and(|s| s == FIREFOX)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    origin: String,
    passkey: Option<passkey::Wish>,
}
/// What the window is for.
enum Want {
    Login,
    /// For which site.
    Make(passkey::Wish, String),
    Sign(passkey::Wish, String),
}

fn site(input: &str) -> Option<String> {
    let u = url::Url::parse(input).ok()?;
    (u.scheme() == "https"
        && u.host().is_some()
        && u.username().is_empty()
        && u.password().is_none())
    .then(|| u.origin().ascii_serialization())
}
fn read(mut pipe: impl Read) -> Option<(String, Want)> {
    let mut size = [0; 4];
    pipe.read_exact(&mut size).ok()?;
    let len = u32::from_ne_bytes(size) as usize;
    if !(1..=256 << 10).contains(&len) {
        return None;
    }
    let mut data = vec![0; len];
    pipe.read_exact(&mut data).ok()?;
    let r: Request = serde_json::from_slice(&data).ok()?;
    let origin = site(&r.origin)?;
    if origin != r.origin {
        return None;
    }
    let want = match r.passkey {
        None => Want::Login,
        Some(w) if !w.fine() => return None,
        Some(w) => {
            let site = w.site(&origin)?;
            match w.user.is_some() {
                true => Want::Make(w, site),
                false => Want::Sign(w, site),
            }
        }
    };
    Some((origin, want))
}
#[derive(Serialize)]
struct Login<'a> {
    origin: &'a str,
    user: &'a str,
    password: &'a str,
}
fn reply(answer: Option<impl Serialize>) -> anyhow::Result<()> {
    let data = Zeroizing::new(serde_json::to_vec(&answer)?);
    anyhow::ensure!(data.len() < 1024 * 1024);
    let mut out = std::io::stdout().lock();
    out.write_all(&(data.len() as u32).to_ne_bytes())?;
    out.write_all(&data)?;
    out.flush()?;
    Ok(())
}
/// What can be chosen: logins of this site, its passkeys, or entries that a new
/// one fits into.
fn choices(v: &Vault, origin: &str, want: &Want) -> Vec<wyrmvault_core::Item> {
    let near = |url: &str, to: &str| {
        let u = site(url).and_then(|u| url::Url::parse(&u).ok());
        let host = u.and_then(|u| u.domain().map(str::to_owned));
        host.is_some_and(|h| h == to || h.ends_with(&format!(".{to}")))
    };
    let mut all = v.items();
    all.retain(|i| !i.binned);
    match want {
        Want::Login => return matches(v, origin),
        Want::Make(_, to) => all.retain(|i| near(&i.url, to) && v.passkey(i.id).is_none()),
        Want::Sign(w, to) => all.retain(|i| {
            let p = v.passkey(i.id).filter(|p| p.site == *to);
            p.is_some_and(|p| w.ids.is_empty() || w.ids.contains(&p.id))
        }),
    }
    all
}
fn matches(v: &Vault, origin: &str) -> Vec<wyrmvault_core::Item> {
    v.items()
        .into_iter()
        .filter(|i| {
            !i.binned
                && site(&i.url).as_deref() == Some(origin)
                && v.draft(i.id).is_ok_and(|d| !d.password.is_empty())
        })
        .collect()
}
struct Picker {
    origin: String,
    want: Want,
    known: Vec<Known>,
    current: usize,
    password: Zeroizing<String>,
    loading: Option<mpsc::Receiver<Tried>>,
    error: Option<Error>,
    opened: Option<(Vault, Vec<wyrmvault_core::Item>)>,
    end: Instant,
    stopped: Arc<AtomicBool>,
    sent: Arc<AtomicBool>,
}
impl Picker {
    fn invalid(&self) -> bool {
        self.stopped.load(Ordering::Acquire) || Instant::now() >= self.end
    }
    /// Says yes to the browser. For a new passkey the vault is saved first.
    fn give(&mut self, entry: Option<Uuid>) -> Result<(), Error> {
        let Some((v, _)) = &mut self.opened else {
            return Err(Error::Gone);
        };
        if !v.untouched()? {
            return Err(Error::Changed);
        }
        let sent = match &self.want {
            Want::Login => {
                let d = v.draft(entry.ok_or(Error::Gone)?)?;
                if site(&d.url).as_ref() != Some(&self.origin) {
                    return Err(Error::Gone);
                }
                self.sent.store(true, Ordering::Release);
                reply(Some(Login {
                    origin: &self.origin,
                    user: &d.user,
                    password: &d.password,
                }))
            }
            Want::Make(w, _) => {
                let (p, proof) = passkey::make(w, &self.origin)?;
                let mut new = v.clone();
                new.add_passkey(entry, &p)?;
                new.save()?;
                self.sent.store(true, Ordering::Release);
                reply(Some(proof))
            }
            Want::Sign(w, _) => {
                let p = v.passkey(entry.ok_or(Error::Gone)?).ok_or(Error::Gone)?;
                let proof = passkey::sign(w, &self.origin, &p)?;
                self.sent.store(true, Ordering::Release);
                reply(Some(proof))
            }
        };
        sent.map_err(|_| Error::Unreadable)
    }
    fn unlock(&mut self, ui: &mut Ui) {
        if self.known.is_empty() {
            hint(ui, "Öffne zuerst einen Tresor in WyrmVault.");
            return;
        }
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Ok(Ok(v)) => {
                    let items = choices(&v, &self.origin, &self.want);
                    self.opened = Some((v, items));
                    self.loading = None;
                }
                Ok(Err(e)) => {
                    self.error = Some(e);
                    self.loading = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.loading = None;
                    self.error = Some(Error::Unreadable);
                }
                Err(_) => {
                    ui.spinner();
                    hint(ui, "Schlüssel wird berechnet");
                }
            }
            return;
        }
        let label = short(&self.known[self.current].path);
        choice(ui, "vault", &label, |ui| {
            for (i, k) in self.known.iter().enumerate() {
                if ui
                    .selectable_value(&mut self.current, i, short(&k.path))
                    .changed()
                {
                    self.password = Default::default();
                    self.error = None;
                }
            }
        });
        ui.add_space(8.);
        let w = ui.available_width();
        let r = field(
            ui,
            "master",
            icons::LOCK,
            &mut self.password,
            "Masterpasswort",
            w,
            true,
        );
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if ui.memory(|m| m.focused().is_none()) {
            r.request_focus()
        }
        if let Some(e) = self.error {
            callout(ui, icons::CIRCLE_ALERT, look().red, &e.to_string());
        }
        let ready = !self.password.is_empty();
        let b = btn(icons::KEY_ROUND, "Tresor öffnen", Tone::Primary).width(w);
        if (ui.add_enabled(ready, b).clicked() || enter) && ready {
            let k = self.known[self.current].clone();
            let pass = std::mem::take(&mut self.password);
            let (tx, rx) = mpsc::channel();
            self.loading = Some(rx);
            self.error = None;
            ui.ctx()
                .data_mut(|d| d.remove_by_type::<text_edit::TextEditState>());
            std::thread::spawn(move || {
                let _ = tx.send(Vault::open(&k.path, &pass, k.key.as_deref()));
            });
        }
    }
}
impl eframe::App for Picker {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let close = || ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        if self.invalid()
            || self.sent.load(Ordering::Acquire)
            || ui.input(|i| i.key_pressed(Key::Escape))
        {
            return close();
        }
        let ctx = ui.ctx().clone();
        ctx.request_repaint_after(Duration::from_millis(120));
        CentralPanel::default()
            .frame(Frame::new().fill(look().bg).inner_margin(22))
            .show(ui, |ui| {
                eyebrow(ui, "WyrmVault");
                ui.add_space(8.);
                ui.add(
                    Label::new(
                        RichText::new(&self.origin)
                            .color(look().mint)
                            .font(bold(19.)),
                    )
                    .wrap(),
                );
                match &self.want {
                    Want::Login => (),
                    Want::Make(..) => hint(ui, "Neuen Passkey speichern"),
                    Want::Sign(..) => hint(ui, "Mit Passkey anmelden"),
                }
                ui.add_space(12.);
                if let Some((v, items)) = &self.opened {
                    let known = match &self.want {
                        Want::Make(w, to) => {
                            let all = v.passkeys(to);
                            all.iter().any(|p| w.ids.contains(&p.1.id))
                        }
                        _ => false,
                    };
                    if known {
                        let text = "Für dieses Konto ist hier schon ein Passkey gespeichert.";
                        callout(ui, icons::INFO, look().gold, text)
                    } else if items.is_empty() && !matches!(self.want, Want::Make(..)) {
                        hint(ui, "Nichts gefunden");
                    }
                    if let Some(e) = self.error {
                        callout(ui, icons::CIRCLE_ALERT, look().red, &e.to_string());
                    }
                    let yes = match &self.want {
                        Want::Login => "Ausfüllen",
                        Want::Make(..) => "Hier speichern",
                        Want::Sign(..) => "Anmelden",
                    };
                    let mut picked = None;
                    ScrollArea::vertical().max_height(190.).show(ui, |ui| {
                        if let (Want::Make(w, _), false) = (&self.want, known) {
                            let user = w.user.as_ref().map_or("", |u| &u.name);
                            ui.label(RichText::new(user).strong());
                            let b = btn(icons::PLUS, "Als neuen Eintrag speichern", Tone::Primary);
                            if ui.add(b.width(ui.available_width())).clicked() {
                                picked = Some(None)
                            }
                            ui.separator();
                        }
                        for item in items.iter().filter(|_| !known) {
                            ui.push_id(item.id, |ui| {
                                ui.label(RichText::new(&item.title).strong());
                                ui.label(&item.user);
                                if ui
                                    .add(
                                        btn(icons::CHECK, yes, Tone::Primary)
                                            .width(ui.available_width()),
                                    )
                                    .clicked()
                                {
                                    picked = Some(Some(item.id));
                                }
                                ui.separator();
                            });
                        }
                    });
                    if let Some(entry) = picked.filter(|_| !self.invalid()) {
                        match self.give(entry) {
                            Ok(()) => ctx.send_viewport_cmd(ViewportCommand::Close),
                            Err(e) => self.error = Some(e),
                        }
                    }
                    if ui
                        .add(btn(icons::LOCK, "Anderer Tresor", Tone::Plain))
                        .clicked()
                    {
                        self.opened = None;
                        self.error = None;
                    }
                } else {
                    self.unlock(ui);
                }
                if ui.add(btn(icons::X, "Abbrechen", Tone::Ghost)).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            });
    }
}
pub fn run() -> anyhow::Result<()> {
    let Some((origin, want)) = read(std::io::stdin().lock()) else {
        return reply(None::<()>);
    };
    let p = Profile::load();
    theme::set(&p.theme);
    lang::set(&p.language);
    let sent = Arc::new(AtomicBool::new(false));
    let stopped = Arc::new(AtomicBool::new(false));
    let away = stopped.clone();
    watch::start(move |event| {
        if matches!(event, watch::Why::Away) {
            away.store(true, Ordering::Release)
        }
    });
    let picker = Picker {
        origin,
        want,
        known: p.vaults,
        current: 0,
        password: Default::default(),
        loading: None,
        error: None,
        opened: None,
        end: Instant::now() + Duration::from_secs(90),
        stopped,
        sent: sent.clone(),
    };
    let viewport = ViewportBuilder::default()
        .with_inner_size(vec2(490., 410.))
        .with_min_inner_size(vec2(360., 350.));
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "WyrmVault",
        options,
        Box::new(move |cc| {
            style(&cc.egui_ctx);
            Ok(Box::new(picker))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    if !sent.load(Ordering::Acquire) {
        reply(None::<()>)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_origin_only() {
        assert_eq!(
            site("https://Vault.example:443/a").unwrap(),
            "https://vault.example"
        );
        for bad in [
            "http://vault.example",
            "https://u@vault.example",
            "file:///tmp/x",
            "https://a.vault.example",
            "https://vault.example:8443",
        ] {
            assert_ne!(site(bad).as_deref(), Some("https://vault.example"));
        }
        assert!(read(u32::MAX.to_ne_bytes().as_slice()).is_none());
    }
}
