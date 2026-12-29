//! Single-use read-only picker. No listening socket, no vault keys in the browser.
use super::*;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};

const CHROME: &str = "chrome-extension://jciniokbphmjgglbogfmnmdldajhjekn/";
const FIREFOX: &str = "vault@wyrmtools.local";

pub fn requested() -> bool {
    let mut args = std::env::args_os().skip(1);
    args.next().is_some_and(|s| s == CHROME) || args.next().is_some_and(|s| s == FIREFOX)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    origin: String,
}

fn site(input: &str) -> Option<String> {
    let u = url::Url::parse(input).ok()?;
    (u.scheme() == "https"
        && u.host().is_some()
        && u.username().is_empty()
        && u.password().is_none())
    .then(|| u.origin().ascii_serialization())
}
fn read(mut pipe: impl Read) -> Option<String> {
    let mut size = [0; 4];
    pipe.read_exact(&mut size).ok()?;
    let len = u32::from_ne_bytes(size) as usize;
    if !(1..=4096).contains(&len) {
        return None;
    }
    let mut data = vec![0; len];
    pipe.read_exact(&mut data).ok()?;
    let r: Request = serde_json::from_slice(&data).ok()?;
    let origin = site(&r.origin)?;
    (origin == r.origin).then_some(origin)
}
#[derive(Serialize)]
struct Login<'a> {
    origin: &'a str,
    user: &'a str,
    password: &'a str,
}
fn reply(login: Option<Login<'_>>) -> anyhow::Result<()> {
    let data = Zeroizing::new(serde_json::to_vec(&login)?);
    anyhow::ensure!(data.len() < 1024 * 1024);
    let mut out = std::io::stdout().lock();
    out.write_all(&(data.len() as u32).to_ne_bytes())?;
    out.write_all(&data)?;
    out.flush()?;
    Ok(())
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
    fn unlock(&mut self, ui: &mut Ui) {
        if self.known.is_empty() {
            hint(ui, "Öffne zuerst einen Tresor in WyrmVault.");
            return;
        }
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Ok(Ok(v)) => {
                    let items = matches(&v, &self.origin);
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
                ui.add_space(12.);
                if let Some((v, items)) = &self.opened {
                    if items.is_empty() {
                        hint(ui, "Nichts gefunden");
                    }
                    let mut picked = None;
                    ScrollArea::vertical().max_height(190.).show(ui, |ui| {
                        for item in items {
                            ui.push_id(item.id, |ui| {
                                ui.label(RichText::new(&item.title).strong());
                                ui.label(&item.user);
                                if ui
                                    .add(
                                        btn(icons::CHECK, "Ausfüllen", Tone::Primary)
                                            .width(ui.available_width()),
                                    )
                                    .clicked()
                                {
                                    picked = Some(item.id);
                                }
                                ui.separator();
                            });
                        }
                    });
                    if let Some(id) = picked {
                        if let Ok(d) = v.draft(id) {
                            if !self.invalid()
                                && site(&d.url).as_ref() == Some(&self.origin)
                                && v.untouched() == Ok(true)
                            {
                                self.sent.store(true, Ordering::Release);
                                let _ = reply(Some(Login {
                                    origin: &self.origin,
                                    user: &d.user,
                                    password: &d.password,
                                }));
                            }
                        }
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                    if ui
                        .add(btn(icons::LOCK, "Anderer Tresor", Tone::Plain))
                        .clicked()
                    {
                        self.opened = None;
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
    let Some(origin) = read(std::io::stdin().lock()) else {
        return reply(None);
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
        reply(None)?;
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
