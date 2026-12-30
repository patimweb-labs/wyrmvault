//! What lies over the window.
use super::*;

impl App {
    pub(super) fn dialogs(&mut self, ctx: &Context, o: Option<&mut Open>) {
        let Some(d) = self.dialog.clone() else { return };
        let done = match (d, o) {
            (Dialog::Health, Some(o)) => self.report(ctx, o),
            (Dialog::Import, Some(o)) => self.preview(ctx, o),
            (Dialog::Settings, _) => self.settings(ctx),
            (Dialog::Vault, Some(o)) => self.vault(ctx, o),
            (Dialog::Password, Some(o)) => self.password(ctx, o),
            (Dialog::Factor, Some(o)) => self.drop_factor(ctx, o),
            (Dialog::Group(id, name), Some(o)) => self.group(ctx, o, id, name),
            (Dialog::Delete(id), Some(o)) => {
                let text = "Der Eintrag wird mit allen früheren Passwörtern entfernt. In den Sicherungen bleibt er erhalten.";
                let yes = "Endgültig löschen";
                let (closed, sure) = self.sure(ctx, icons::TRASH_2, yes, text, yes);
                if sure {
                    self.delete(o, id)
                }
                closed || sure
            }
            (Dialog::Versions, Some(o)) => {
                let text = "Danach kannst du nicht mehr zu einem früheren Stand zurück. Der Tresor selbst bleibt.";
                let head = "Frühere Fassungen löschen";
                let (closed, sure) = self.sure(ctx, icons::TRASH_2, head, text, "Löschen");
                if sure {
                    self.told(
                        Some(o.vault.forget_versions()),
                        "Frühere Fassungen gelöscht",
                    )
                }
                closed || sure
            }
            (Dialog::Share(about), Some(o)) => self.share_dialog(ctx, o, about),
            (Dialog::Unshare(group), Some(o)) => self.unshare_dialog(ctx, o, group),
            (Dialog::Connect, Some(o)) => self.connect(ctx, o),
            (Dialog::Disconnect, Some(o)) => {
                let text = "Konto und Tresor werden vom Server gelöscht, auch im Browser geht es dann nicht mehr. Auf deinen Geräten bleibt der Tresor.";
                let yes = "Abgleich beenden";
                let (closed, sure) = self.sure(ctx, icons::SERVER, yes, text, yes);
                if sure {
                    let safe = self.safe.clone();
                    safe.disconnect(o)
                }
                closed || sure
            }
            (Dialog::Discard, Some(o)) => {
                let text = "Deine Änderung an diesem Eintrag ist noch nicht gespeichert.";
                let yes = "Verwerfen";
                let (closed, sure) =
                    self.sure(ctx, icons::PENCIL, "Änderung verwerfen?", text, yes);
                if sure {
                    o.edit = None
                }
                closed || sure
            }
            _ => true,
        };
        if done {
            self.dialog = match self.dialog {
                Some(Dialog::Versions | Dialog::Disconnect) => Some(Dialog::Vault),
                Some(Dialog::Password | Dialog::Factor | Dialog::Connect) => {
                    self.wipe();
                    Some(Dialog::Vault)
                }
                Some(Dialog::Unshare(_)) => Some(Dialog::Share(None)),
                _ => None,
            }
        }
    }
    fn sure(&self, ctx: &Context, icon: &str, head: &str, text: &str, yes: &str) -> (bool, bool) {
        let (closed, (yes, no)) = modal(ctx, icon, t(head), 420., |ui| {
            ui.label(t(text));
            ui.add_space(10.);
            ui.horizontal_wrapped(|ui| {
                let yes = ui.add(btn("", yes, Tone::Off)).clicked();
                (yes, ui.add(btn("", "Abbrechen", Tone::Ghost)).clicked())
            })
            .inner
        });
        (closed || no, yes)
    }
    fn group(&mut self, ctx: &Context, o: &mut Open, id: Option<Uuid>, mut name: String) -> bool {
        let head = if id.is_some() {
            "Umbenennen"
        } else {
            "Neue Gruppe"
        };
        let (closed, ok) = modal(ctx, icons::FOLDER, t(head), 400., |ui| {
            let w = ui.available_width();
            let r = field(ui, "group-name", icons::FOLDER, &mut name, "Name", w, false);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if ui.memory(|m| m.focused().is_none()) {
                r.request_focus()
            }
            ui.add_space(10.);
            let ready = !name.trim().is_empty();
            let b = btn(icons::CHECK, "Speichern", Tone::Primary);
            ready && (ui.add_enabled(ready, b).clicked() || enter)
        });
        if ok {
            let done = match id {
                Some(id) => o.vault.rename_group(id, name.trim()).map(|_| id),
                None => o.vault.add_group(o.vault.root(), name.trim()),
            };
            match done {
                Ok(id) => self.filter = Filter::Group(id),
                Err(e) => self.say(t(&e.to_string()).into()),
            }
            o.read()
        }
        self.dialog = Some(Dialog::Group(id, name));
        closed || ok
    }
    fn password(&mut self, ctx: &Context, o: &mut Open) -> bool {
        let head = "Masterpasswort ändern";
        let (closed, ok) = modal(ctx, icons::KEY_ROUND, t(head), 440., |ui| {
            let w = ui.available_width();
            let now = "Bisheriges Masterpasswort";
            field(ui, "old", icons::LOCK, &mut self.old, now, w, true);
            self.new_password(ui, w);
            ui.add_space(4.);
            callout(
                ui,
                icons::INFO,
                look().gold,
                "Ältere Sicherungen öffnet weiterhin nur das Passwort, mit dem sie gespeichert wurden. Kennt jemand das alte, lösche auch sie.",
            );
            if self.failed.is_some() {
                self.trouble(ui)
            }
            ui.add_space(8.);
            let ready = self.new_is_fine() && !self.old.is_empty();
            let b = btn(icons::CHECK, "Ändern", Tone::Primary);
            ui.add_enabled(ready, b).clicked()
        });
        if !ok {
            return closed;
        }
        if !o.vault.is_password(&self.old) {
            self.failed = Some(Error::Password);
            return false;
        }
        self.failed = None;
        match sync::set_password(&mut o.vault, &self.typed[0]) {
            Ok(()) => self.say(t("Masterpasswort geändert").into()),
            Err(e) => self.say(t(&e.to_string()).into()),
        }
        true
    }
    fn vault(&mut self, ctx: &Context, o: &mut Open) -> bool {
        let head = o.vault.name();
        let (closed, _) = modal(ctx, icons::SHIELD_CHECK, &head, 520., |ui| {
            let height = (ctx.content_rect().height() - 190.).max(200.);
            let least = height.min(560.);
            let area = ScrollArea::vertical().max_height(height);
            area.min_scrolled_height(least).show(ui, |ui| {
                let width = ui.available_width() - 10.;
                ui.set_width(width);
                ui.label(short(o.vault.path()));
                hint(ui, &o.vault.protection());
                self.vault_switch(ui,o);
                let full = *o.vault.access() == wyrmvault_core::Access::Full;
                let b = btn(icons::KEY_ROUND, "Masterpasswort ändern", Tone::Plain).width(width);
                if ui.add_enabled(full, b).clicked() {
                    self.wipe();
                    self.failed = None;
                    self.dialog = Some(Dialog::Password)
                }
                if o.vault.weak() {
                    let text = "Das Masterpasswort lässt sich hier schneller durchprobieren als nötig.";
                    callout(ui, icons::CIRCLE_ALERT, look().gold, text);
                    let b = btn(icons::SHIELD, "Verschlüsselung verstärken", Tone::Primary);
                    let ready = full && self.finding.is_none();
                    if ui.add_enabled(ready, b.width(width)).clicked() {
                        self.find(|| Strength::fitting().ok().map(Found::Strength))
                    }
                }
                self.tools(ui,o,width,full);
                self.second_factor(ui, o, width, full);
                self.sync_section(ui, o, width, full);
                self.backups(ui,o,width,&head);
                Self::caption(ui, "Frühere Fassungen");
                hint(
                    ui,
                    "Vor jedem Speichern bleibt die bisherige Datei erhalten, die letzten 20 davon.",
                );
                self.versions(ui, o)
            })
        });
        closed
    }

    fn vault_switch(&mut self, ui: &mut Ui, o: &Open) {
        if self.profile.vaults.len() > 1 {
            let enabled =
                o.edit.is_none() && !o.saving && !o.vault.dirty() && self.finding.is_none();
            ui.add_enabled_ui(enabled, |ui| {
                choice(ui, "switch", t("Anderer Tresor"), |ui| {
                    for k in &self.profile.vaults {
                        if k.path != o.vault.path()
                            && ui.selectable_label(false, short(&k.path)).clicked()
                        {
                            self.switch = Some(k.path.clone());
                        }
                    }
                });
            });
        }
    }
    fn tools(&mut self, ui: &mut Ui, o: &mut Open, width: f32, full: bool) {
        let check = btn(icons::SHIELD_CHECK, "Passwortcheck", Tone::Plain).width(width);
        if ui.add_enabled(o.edit.is_none(), check).clicked() {
            o.report = Some(health::Report::start(o.vault.clone()));
            self.dialog = Some(Dialog::Health);
        }
        let import = btn(icons::ARCHIVE, "Importieren", Tone::Plain).width(width);
        if ui
            .add_enabled(
                full && !o.saving && !o.vault.dirty() && o.edit.is_none() && self.finding.is_none(),
                import,
            )
            .clicked()
        {
            self.find(|| {
                ask::ask(ask::What::Import, documents(), "")
                    .map(|p| Found::Import(import::read(&p)))
            })
        }
    }
    fn backups(&mut self, ui: &mut Ui, o: &Open, width: f32, head: &str) {
        Self::caption(ui, "Sicherung");
        let last = self
            .profile
            .vaults
            .iter()
            .find(|k| k.path == o.vault.path())
            .and_then(|k| k.backup)
            .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0));
        if let Some(last) = last {
            ui.label(tf(
                "Letzte Kopie: {}",
                &[&last
                    .with_timezone(&chrono::Local)
                    .format("%Y-%m-%d %H:%M")
                    .to_string()],
            ));
        }
        if last.is_none_or(|ts| chrono::Utc::now() - ts > chrono::Duration::days(30)) {
            callout(
                ui,
                icons::ARCHIVE,
                look().gold,
                "Keine neue Kopie in den letzten 30 Tagen.",
            );
        }
        hint(
                    ui,
                    "Eine verschlüsselte Kopie, zum Beispiel für einen Stick. Sie braucht dasselbe Masterpasswort.",
                );
        let b = btn(icons::SAVE, "Kopie speichern", Tone::Plain).width(width);
        if ui.add_enabled(!o.vault.dirty(), b).clicked() {
            let day = wyrmvault_core::when_file(std::time::SystemTime::now());
            let name = format!("{head} {}.kdbx", &day[..10]);
            self.find(move || ask::ask(ask::What::NewVault, documents(), &name).map(Found::Copy))
        }
        let check = btn(icons::SHIELD_CHECK, "Sicherung prüfen", Tone::Plain).width(width);
        if ui
            .add_enabled(self.testing.is_none() && self.finding.is_none(), check)
            .clicked()
        {
            self.find(|| ask::ask(ask::What::Vault, documents(), "").map(Found::Verify))
        }
    }
    fn second_factor(&mut self, ui: &mut Ui, o: &mut Open, width: f32, full: bool) {
        Self::caption(ui, "Zweiter Faktor");
        if !o.vault.has_key_file() {
            hint(
                ui,
                "Ausgeschaltet. Mit einer Schlüsseldatei reicht das Masterpasswort allein nicht mehr aus.",
            );
            let b = btn(icons::KEY_ROUND, "Schlüsseldatei einrichten", Tone::On).width(width);
            if ui.add_enabled(full, b).clicked() {
                self.ask_new_key()
            }
            return;
        }
        let at = self.key.as_deref().map(short).unwrap_or_default();
        hint(ui, &tf("Schlüsseldatei: {}", &[&at]));
        hint(
            ui,
            "Geht sie verloren, ist der Tresor verloren. Bewahre eine Kopie getrennt vom Tresor auf.",
        );
        let b = btn(icons::SAVE, "Kopie der Schlüsseldatei", Tone::Plain).width(width);
        if ui.add(b).clicked() {
            let ask = || ask::ask(ask::What::NewKey, documents(), "WyrmVault.keyx");
            self.find(move || ask().map(Found::KeyCopy))
        }
        let b = btn(icons::X, "Ausschalten", Tone::Ghost).width(width);
        if ui.add_enabled(full, b).clicked() {
            self.wipe();
            self.failed = None;
            self.dialog = Some(Dialog::Factor)
        }
    }
    fn drop_factor(&mut self, ctx: &Context, o: &mut Open) -> bool {
        let head = "Zweiten Faktor ausschalten?";
        let (closed, ok) = modal(ctx, icons::KEY_ROUND, t(head), 440., |ui| {
            hint(
                ui,
                "Danach genügt das Masterpasswort, um den Tresor zu öffnen.",
            );
            let w = ui.available_width();
            let now = "Masterpasswort";
            let r = field(ui, "old", icons::LOCK, &mut self.old, now, w, true);
            if ui.memory(|m| m.focused().is_none()) {
                r.request_focus()
            }
            self.trouble(ui);
            ui.add_space(8.);
            let b = btn(icons::X, "Ausschalten", Tone::Off);
            ui.add_enabled(!self.old.is_empty(), b).clicked()
        });
        if !ok {
            return closed;
        }
        if !o.vault.is_password(&self.old) {
            self.failed = Some(Error::Password);
            return false;
        }
        self.failed = None;
        let done = o.vault.set_key_file(None);
        if done.is_ok() {
            self.key = None;
            self.remember(&o.vault)
        }
        self.told(Some(done), "Ab jetzt genügt das Masterpasswort");
        true
    }
    fn versions(&mut self, ui: &mut Ui, o: &mut Open) {
        // From the disk only now and then, not with every frame.
        let id = Id::unique("versions").with(o.vault.path());
        type Kept = (Instant, Vec<wyrmvault_core::Version>);
        let kept = ui.data(|d| d.get_temp::<Kept>(id));
        let fresh = kept.filter(|k| k.0.elapsed() < Duration::from_secs(1));
        let (_, all) = fresh.unwrap_or_else(|| {
            let new = (Instant::now(), o.vault.versions());
            ui.data_mut(|d| d.insert_temp(id, new.clone()));
            new
        });
        if all.is_empty() {
            return hint(ui, "Noch keine");
        }
        hint(
            ui,
            "Sie öffnen mit dem Schlüssel von damals. Hast du Masterpasswort oder zweiten Faktor geändert, lösche sie, sobald alles klappt.",
        );
        let width = ui.available_width();
        let b = btn(icons::TRASH_2, "Frühere Fassungen löschen", Tone::Ghost).width(width);
        if ui.add_enabled(!o.saving, b).clicked() {
            self.dialog = Some(Dialog::Versions)
        }
        for v in &all {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = icon_btn(
                        icons::HISTORY,
                        "Als eigenen Tresor wiederherstellen",
                        Tone::Ghost,
                    );
                    if ui.add(b).clicked() {
                        self.restore(o, v)
                    }
                    let b = icon_btn(icons::SHIELD_CHECK, "Prüfen", Tone::Ghost);
                    if ui.add_enabled(self.testing.is_none(), b).clicked() {
                        let (tell, tested) = mpsc::channel();
                        let (vault, v, waker) = (o.vault.clone(), v.clone(), self.waker.clone());
                        self.tested.retain(|r| r.0 != v.path);
                        std::thread::spawn(move || {
                            let r = vault.test(&v);
                            let _ = tell.send((v.path, r));
                            wake(&waker)
                        });
                        self.testing = Some(tested)
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        icon_label(ui, icons::ARCHIVE, 15., look().dim);
                        ui.label(wyrmvault_core::when_file(v.when));
                        let result = self.tested.iter().find(|r| r.0 == v.path);
                        let (text, color) = match result.map(|r| r.1) {
                            Some(Ok(n)) => (tf("{} Einträge", &[&n.to_string()]), look().mint),
                            Some(Err(Error::Password)) => {
                                (t("Anderes Masterpasswort").to_owned(), look().gold)
                            }
                            Some(Err(e)) => (t(&e.to_string()).to_owned(), look().red),
                            None => (format!("{} KiB", v.size.div_ceil(1024)), look().dim),
                        };
                        ui.add(Label::new(RichText::new(text).color(color).size(13.)).truncate())
                    });
                })
            });
        }
    }
    fn restore(&mut self, o: &Open, v: &wyrmvault_core::Version) {
        let stem = o
            .vault
            .path()
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        let when = wyrmvault_core::when_file(v.when).replace(':', "-");
        let to = o
            .vault
            .path()
            .with_file_name(format!("{stem} ({when}).kdbx"));
        match v.restore(&to) {
            Ok(()) => {
                let name = to
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let known = Known {
                    backup: None,
                    path: to,
                    key: self.key.clone(),
                };
                self.profile.vaults.insert(1, known);
                self.profile.vaults.truncate(20);
                self.profile.save();
                self.say(tf("Wiederhergestellt als {}", &[&name]))
            }
            Err(e) => self.say(t(&e.to_string()).into()),
        }
    }
    fn settings(&mut self, ctx: &Context) -> bool {
        let before = serde_json::to_string(&self.profile).unwrap_or_default();
        let (closed, _) = modal(ctx, icons::SETTINGS_2, t("Einstellungen"), 460., |ui| {
            let height = (ctx.content_rect().height() - 190.).max(200.);
            ScrollArea::vertical()
                .max_height(height)
                .min_scrolled_height(height.min(560.))
                .show(ui, |ui| {
                    let width = ui.available_width() - 10.;
                    ui.set_width(width);
                    Self::caption(ui, "Sperren, wenn nichts passiert");
                    const MINUTES: [u32; 4] = [1, 5, 15, 60];
                    let names = MINUTES.map(|m| format!("{m} min"));
                    let names: Vec<_> = names.iter().map(|s| s.as_str()).collect();
                    let now = MINUTES.iter().position(|m| *m == self.profile.lock);
                    if let Some(n) = segments(ui, &names, now) {
                        self.profile.lock = MINUTES[n];
                        self.safe.limit(MINUTES[n])
                    }
                    hint(
                        ui,
                        "Bei Bildschirmsperre, Ruhezustand und Benutzerwechsel sperrt der Tresor sofort.",
                    );
                    Self::caption(ui, "Zwischenablage leeren nach");
                    const SECONDS: [u32; 4] = [10, 20, 45, 90];
                    let names = SECONDS.map(|m| format!("{m} s"));
                    let names: Vec<_> = names.iter().map(|s| s.as_str()).collect();
                    let now = SECONDS.iter().position(|m| *m == self.profile.clip);
                    if let Some(n) = segments(ui, &names, now) {
                        self.profile.clip = SECONDS[n]
                    }
                    Self::caption(ui, "Design");
                    Grid::new("themes").spacing(vec2(8., 8.)).show(ui, |ui| {
                        for (i, th) in theme::ALL.iter().enumerate() {
                            if theme_card(ui, th, (width - 8.) / 2.) {
                                self.profile.theme = th.id.into();
                                theme::set(th.id);
                                style(ctx);
                                let [logo, art] = pictures(ctx);
                                (self.logo, self.art) = (Some(logo), Some(art));
                            }
                            if i % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
                    Self::caption(ui, "Sprache");
                    let now = lang::name(&self.profile.language).to_owned();
                    choice(ui, "language", &now, |ui| {
                        for code in std::iter::once("").chain(lang::ALL.iter().map(|l| l.0)) {
                            let on = self.profile.language == code;
                            if ui.selectable_label(on, lang::name(code)).clicked() {
                                self.profile.language = code.into();
                                lang::set(code);
                            }
                        }
                    });
                    ui.add_space(4.);
                    self.life_settings(ui);
                    self.browser_settings(ui);
                    ui.add_space(6.);
                    self.update_settings(ui);
                });
        });
        if before != serde_json::to_string(&self.profile).unwrap_or_default() {
            self.profile.save()
        }
        closed
    }
}
