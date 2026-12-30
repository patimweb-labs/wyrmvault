//! The opened vault: groups, entries, one entry and its form.
use super::*;
use safe::{Edit, Shown};
use wyrmvault_core::{Draft, Extra, Item};

const ROW: f32 = 56.;

pub(super) fn bar(ui: &mut Ui, share: f32, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.), Sense::hover());
    ui.painter().rect_filled(r, round(3), look().edge);
    let full = Rect::from_min_size(r.min, vec2(r.width() * share.clamp(0., 1.), r.height()));
    ui.painter().rect_filled(full, round(3), color);
}
/// Every word has to be somewhere in it.
fn fits(i: &Item, words: &[String]) -> bool {
    let all = [&i.title, &i.user, &i.url].map(|s| s.to_lowercase());
    words.iter().all(|w| all.iter().any(|a| a.contains(w)))
}
fn number(id: Uuid) -> i64 {
    id.as_bytes()[15] as i64
}
fn title_of(i: &Item) -> &str {
    if i.title.trim().is_empty() {
        t("Ohne Titel")
    } else {
        &i.title
    }
}
impl App {
    pub(super) fn main(&mut self, ui: &mut Ui, o: &mut Open, lock: &mut bool) {
        self.keys(ui, o, lock);
        let area = ui.max_rect();
        look().backdrop(ui.painter(), area);
        let (wide, narrow) = (area.width() >= 980., area.width() < 680.);
        let mut left = area.left();
        let mut part = |w: f32| {
            let r = Rect::from_min_max(pos2(left, area.top()), pos2(left + w, area.bottom()));
            left += w;
            r
        };
        let show = |ui: &mut Ui, r: Rect, side: bool, f: &mut dyn FnMut(&mut Ui)| {
            if side {
                ui.painter().rect_filled(r, 0., look().side);
                look().seam(ui.painter(), r.right_top(), r.right_bottom());
            }
            let inner = r.shrink2(vec2(16., 16.));
            ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
                ui.set_clip_rect(r);
                f(ui)
            });
        };
        if wide {
            let r = part((area.width() * 0.17).clamp(220., 290.));
            show(ui, r, true, &mut |ui| self.groups(ui, o, lock));
        }
        let one = o.shown.is_some() || o.edit.is_some();
        if narrow {
            let r = part(area.width());
            show(ui, r, false, &mut |ui| match one {
                true => self.right(ui, o, true),
                false => self.entries(ui, o, wide, lock),
            });
            return;
        }
        let r = part(match wide {
            true => (area.width() * 0.25).clamp(300., 440.),
            false => (area.width() * 0.4).clamp(290., 360.),
        });
        show(ui, r, true, &mut |ui| self.entries(ui, o, wide, lock));
        let r = part(area.right() - r.right());
        show(ui, r, false, &mut |ui| self.right(ui, o, false));
    }
    fn keys(&mut self, ui: &mut Ui, o: &mut Open, lock: &mut bool) {
        if self.dialog.is_some() {
            return;
        }
        let key = |k| ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        let free = ui.memory(|m| m.focused().is_none());
        let copied = |i: &InputState| i.events.iter().any(|e| matches!(e, Event::Copy));
        if let (Some(s), true, None) = (&o.shown, free && ui.input(copied), &o.edit) {
            let word = s.draft.password.clone();
            self.copy(&word)
        }
        let mut pressed = [Key::L, Key::N, Key::F, Key::S].map(key).into_iter();
        *lock |= pressed.next() == Some(true);
        if pressed.next() == Some(true) && o.edit.is_none() {
            self.write_new(o)
        }
        if pressed.next() == Some(true) {
            ui.memory_mut(|m| m.request_focus(Id::unique(("field", "search"))))
        }
        if pressed.next() == Some(true) {
            self.finish(o)
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) && o.edit.is_some() {
            self.leave_form(o)
        }
    }
    fn may(o: &Open) -> bool {
        *o.vault.access() == wyrmvault_core::Access::Full
    }
    fn write_new(&mut self, o: &mut Open) {
        if !Self::may(o) {
            return self.say(t(&Error::ReadOnly.to_string()).into());
        }
        let group = match self.filter {
            Filter::Group(g) => g,
            _ => o.vault.root(),
        };
        let before = Draft {
            group,
            favourite: self.filter == Filter::Favourites,
            ..Default::default()
        };
        let mut draft = before.clone();
        draft.password = self.make();
        // An untouched form is no entry, the suggested password alone does not count.
        let before = draft.clone();
        self.generator = false;
        o.edit = Some(Edit {
            id: None,
            draft,
            before,
        });
    }
    fn leave_form(&mut self, o: &mut Open) {
        match o.edit.as_ref().is_some_and(|e| e.draft != e.before) {
            true => self.dialog = Some(Dialog::Discard),
            false => o.edit = None,
        }
    }
    fn finish(&mut self, o: &mut Open) {
        if let Err(e) = o.finish_edit() {
            self.say(t(&e.to_string()).into())
        }
    }
    fn make(&self) -> Zeroizing<String> {
        match self.by_words {
            true => generator::phrase(self.words, "-"),
            false => generator::letters(&self.letters),
        }
    }
    fn groups(&mut self, ui: &mut Ui, o: &mut Open, lock: &mut bool) {
        ui.horizontal(|ui| {
            if let Some(l) = &self.logo {
                ui.add(Image::new((l.id(), Vec2::splat(38.))));
            }
            ui.vertical(|ui| {
                ui.add(Label::new(title(&o.vault.name(), 17.)).truncate());
                let text = match (o.saving, o.vault.dirty()) {
                    (true, _) => "Wird gespeichert",
                    (_, true) => "Nicht gespeichert",
                    _ if !Self::may(o) => "Schreibgeschützt",
                    _ => match &o.sync {
                        None => "Gespeichert",
                        Some(s) if s.paused || s.trouble.is_some() => "Noch nicht abgeglichen",
                        Some(s) if s.done => "Abgeglichen",
                        _ => "Wird abgeglichen",
                    },
                };
                ui.label(RichText::new(t(text)).color(look().dim).size(12.5));
            });
        });
        ui.add_space(10.);
        let shares = o.vault.account().is_some() && Self::may(o);
        let below = (3 + shares as u8) as f32 * 44. + 8.;
        let height = (ui.available_height() - below).max(80.);
        ScrollArea::vertical()
            .id_salt("groups")
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink(false)
            .show(ui, |ui| self.filters(ui, o));
        ui.add_space(8.);
        let width = ui.available_width();
        let b = btn(icons::USERS, "Teilen", Tone::Ghost).width(width);
        if shares && ui.add(b).clicked() {
            self.show_sharing(o, None)
        }
        let b = btn(icons::SHIELD_CHECK, "Tresor", Tone::Ghost).width(width);
        if ui.add(b).clicked() {
            self.dialog = Some(Dialog::Vault)
        }
        let b = btn(icons::SETTINGS_2, "Einstellungen", Tone::Ghost).width(width);
        if ui.add(b).clicked() {
            self.show_settings()
        }
        let b = btn(icons::LOCK, "Sperren", Tone::On).width(width);
        *lock |= ui.add(b).clicked();
    }
    fn filters(&mut self, ui: &mut Ui, o: &mut Open) {
        ui.spacing_mut().item_spacing.y = 2.;
        let alive = |i: &&Item| !i.binned;
        let all = o.items.iter().filter(alive).count();
        let loved = o.items.iter().filter(alive).filter(|i| i.favourite).count();
        let bin = o.items.len() - all;
        let mut rows = vec![
            (Filter::All, icons::KEY_ROUND, t("Alle").to_owned(), 0, all),
            (
                Filter::Favourites,
                icons::STAR,
                t("Favoriten").to_owned(),
                0,
                loved,
            ),
        ];
        let mut binned = None;
        for g in &o.groups {
            // Everything below the bin belongs to it.
            match binned {
                Some(d) if g.depth > d => continue,
                _ => binned = g.bin.then_some(g.depth),
            }
            if g.bin || g.depth == 0 {
                continue;
            }
            let f = Filter::Group(g.id);
            let icon = match o.vault.folder_of(g.id) == Some(g.id) {
                true => icons::USERS,
                false => icons::FOLDER,
            };
            rows.push((f, icon, g.name.clone(), g.depth - 1, g.entries));
        }
        rows.push((
            Filter::Bin,
            icons::TRASH_2,
            t("Papierkorb").to_owned(),
            0,
            bin,
        ));
        let full = Self::may(o);
        for (n, (f, icon, name, depth, count)) in rows.into_iter().enumerate() {
            if n == 2 {
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    eyebrow(ui, "Gruppen");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(28., 28.), Sense::hover());
                        let new = "Neue Gruppe";
                        if full && small_btn(ui, r, icons::PLUS, new, look().dim) {
                            self.dialog = Some(Dialog::Group(None, String::new()))
                        }
                    })
                });
            }
            let on = self.filter == f;
            let size = vec2(ui.available_width(), 34.);
            let (r, resp) = ui.allocate_exact_size(size, Sense::click());
            resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &name));
            let p = ui.painter();
            if on || resp.hovered() || resp.has_focus() {
                p.rect_filled(r, round(8), if on { look().on } else { look().edge });
            }
            let x = r.left() + 14. + 14. * depth.min(6) as f32;
            let color = if on { look().mint } else { look().dim };
            symbol(p, pos2(x + 4., r.center().y), icon, 16., color);
            let font = FontId::proportional(14.);
            let space = r.right() - x - 60.;
            line(
                p,
                pos2(x + 22., r.center().y),
                space,
                &name,
                font,
                look().text,
            );
            let font = FontId::proportional(12.5);
            let at = r.right_center() - vec2(10., 0.);
            p.text(
                at,
                Align2::RIGHT_CENTER,
                count.to_string(),
                font,
                look().dim,
            );
            if let (Filter::Group(id), true) = (f, full) {
                resp.context_menu(|ui| {
                    ui.set_width(210.);
                    if entry(ui, icons::PENCIL, "Umbenennen", look().text) {
                        self.dialog = Some(Dialog::Group(Some(id), name.clone()));
                        ui.close()
                    }
                    if entry(ui, icons::TRASH_2, "Leere Gruppe löschen", look().red) {
                        match o.vault.delete_group(id) {
                            Ok(true) => o.read(),
                            Ok(false) => self.say(t("In der Gruppe ist noch etwas.").into()),
                            Err(e) => self.say(t(&e.to_string()).into()),
                        }
                        self.filter = Filter::All;
                        ui.close()
                    }
                });
            }
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.filter = f;
                o.shown = o.shown.take().filter(|_| o.edit.is_some())
            }
        }
    }
    fn entries(&mut self, ui: &mut Ui, o: &mut Open, wide: bool, lock: &mut bool) {
        if !wide {
            // The left side as one line.
            ui.horizontal(|ui| {
                let mut now = match self.filter {
                    Filter::All => t("Alle").to_owned(),
                    Filter::Favourites => t("Favoriten").to_owned(),
                    Filter::Bin => t("Papierkorb").to_owned(),
                    Filter::Group(id) => {
                        let g = o.groups.iter().find(|g| g.id == id);
                        g.map(|g| g.name.clone()).unwrap_or_default()
                    }
                };
                // Room for the three buttons beside it.
                let shares = o.vault.account().is_some() && Self::may(o);
                let buttons = (3 + shares as u8) as f32;
                let room = ((ui.available_width() - buttons * 48. - 70.) / 9.) as usize;
                if now.chars().count() > room {
                    now = now.chars().take(room).chain(['…']).collect()
                }
                let b = ui.add(btn(icons::CHEVRON_DOWN, &now, Tone::Plain));
                Popup::menu(&b).show(|ui| {
                    ui.set_width(240.);
                    ScrollArea::vertical()
                        .max_height(400.)
                        .show(ui, |ui| self.filters(ui, o));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    *lock |= ui.add(icon_btn(icons::LOCK, "Sperren", Tone::On)).clicked();
                    let b = icon_btn(icons::SETTINGS_2, "Einstellungen", Tone::Ghost);
                    if ui.add(b).clicked() {
                        self.show_settings()
                    }
                    let b = icon_btn(icons::SHIELD_CHECK, "Tresor", Tone::Ghost);
                    if ui.add(b).clicked() {
                        self.dialog = Some(Dialog::Vault)
                    }
                    let b = icon_btn(icons::USERS, "Teilen", Tone::Ghost);
                    if shares && ui.add(b).clicked() {
                        self.show_sharing(o, None)
                    }
                });
            });
            ui.add_space(6.);
        }
        let mut go = false;
        ui.horizontal(|ui| {
            let w = ui.available_width() - 48.;
            let r = field(
                ui,
                "search",
                icons::SEARCH,
                &mut o.search,
                "Suchen",
                w,
                false,
            );
            go = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if ui
                .add(icon_btn(icons::PLUS, "Neuer Eintrag", Tone::Primary))
                .clicked()
                && o.edit.is_none()
            {
                self.write_new(o)
            }
        });
        ui.add_space(6.);
        self.state(ui, o);
        let words: Vec<_> = o.search.split_whitespace().map(str::to_lowercase).collect();
        let here = |i: &&Item| match self.filter {
            Filter::All => !i.binned,
            Filter::Favourites => i.favourite && !i.binned,
            Filter::Bin => i.binned,
            Filter::Group(g) => i.group == g,
        };
        let found: Vec<_> = o
            .items
            .iter()
            .filter(here)
            .filter(|i| fits(i, &words))
            .collect();
        if found.is_empty() {
            ui.add_space(30.);
            ui.vertical_centered(|ui| {
                let (icon, text) = match words.is_empty() {
                    true => (icons::KEY_ROUND, "Hier ist noch nichts."),
                    false => (icons::SEARCH, "Nichts gefunden"),
                };
                icon_label(ui, icon, 28., look().dim);
                hint(ui, text);
            });
            return;
        }
        let mut chosen = go.then(|| found[0].id);
        let now = o.shown.as_ref().map(|s| s.id);
        let busy = o.edit.is_some();
        ui.spacing_mut().item_spacing.y = 4.;
        ScrollArea::vertical()
            .id_salt("entries")
            .auto_shrink(false)
            .show_rows(ui, ROW, found.len(), |ui, range| {
                for i in &found[range] {
                    let size = vec2(ui.available_width(), ROW);
                    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                    let (on, name) = (now == Some(i.id), title_of(i));
                    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
                    let p = ui.painter();
                    if on || resp.hovered() || resp.has_focus() {
                        p.rect_filled(r, round(10), if on { look().on } else { look().edge });
                    }
                    avatar(
                        p,
                        r.left_center() + vec2(28., 0.),
                        17.,
                        name,
                        number(i.id),
                        false,
                    );
                    let x = r.left() + 56.;
                    let w = r.width() - 56. - if i.favourite { 34. } else { 10. };
                    let y = r.center().y;
                    line(p, pos2(x, y - 9.), w, name, bold(14.5), look().text);
                    let under = if i.user.is_empty() { &i.url } else { &i.user };
                    let font = FontId::proportional(13.);
                    line(p, pos2(x, y + 11.), w, under, font, look().dim);
                    if i.favourite {
                        symbol(
                            p,
                            r.right_center() - vec2(18., 0.),
                            icons::STAR,
                            15.,
                            look().gold,
                        );
                    }
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        chosen = Some(i.id)
                    }
                }
            });
        match chosen {
            Some(_) if busy => self.say(t("Speichere oder verwirf zuerst deine Änderung.").into()),
            Some(id) => o.show(id),
            None => (),
        }
    }
    /// What went wrong, or why nothing can be changed.
    fn state(&mut self, ui: &mut Ui, o: &mut Open) {
        use wyrmvault_core::Access;
        match o.vault.access() {
            Access::Full => (),
            Access::Old => {
                let text = "Älteres Format, nur zum Lesen. Speichere den Tresor in KeePassXC als KDBX 4, um ihn hier zu ändern.";
                callout(ui, icons::EYE, look().gold, text);
            }
            Access::Lossy(what) => {
                let text = t("Nur zum Lesen: Beim Speichern ginge hier etwas verloren.");
                callout(ui, icons::EYE, look().gold, text);
                ui.scope_builder(UiBuilder::new(), |ui| {
                    let names = RichText::new(what.join("\n")).size(12.).color(look().dim);
                    ui.add(Label::new(names).truncate())
                        .on_hover_text(what.join("\n"));
                });
            }
        }
        let Some(e) = o.trouble else { return };
        callout(ui, icons::CIRCLE_ALERT, look().red, &e.to_string());
        let width = ui.available_width();
        if e == Error::Changed {
            hint(
                ui,
                "Lädt den neuen Stand. Was du geändert hast, kommt in eine eigene Datei daneben.",
            );
            let b = btn(icons::REFRESH_CW, "Neu laden", Tone::Primary).width(width);
            if ui.add_enabled(!o.saving, b).clicked() {
                if let Err(e) = o.finish_edit() {
                    self.say(t(&e.to_string()).into());
                    return;
                }
                let safe = self.safe.clone();
                safe.take_theirs(o)
            }
        } else {
            let b = btn(icons::REFRESH_CW, "Noch einmal speichern", Tone::Primary).width(width);
            if ui.add_enabled(!o.saving, b).clicked() {
                o.trouble = None
            }
        }
        ui.add_space(6.);
    }
    fn right(&mut self, ui: &mut Ui, o: &mut Open, narrow: bool) {
        ScrollArea::vertical()
            .id_salt("one")
            .auto_shrink(false)
            .show(ui, |ui| {
                // In the middle, and never so wide that name and button lose each other.
                let room = ui.available_rect_before_wrap();
                let width = room.width().min(720.);
                let left = room.left() + (room.width() - width) / 2.;
                let part = Rect::from_min_size(pos2(left, room.top()), vec2(width, room.height()));
                ui.scope_builder(UiBuilder::new().max_rect(part), |ui| {
                    if o.edit.is_some() {
                        return self.form(ui, o, width);
                    }
                    let Some(mut s) = o.shown.take() else {
                        return ui
                            .vertical_centered(|ui| {
                                ui.add_space(ui.ctx().content_rect().height() * 0.3);
                                icon_label(ui, icons::SHIELD_CHECK, 40., look().edge);
                                hint(ui, "Wähle links einen Eintrag.");
                            })
                            .inner;
                    };
                    if narrow
                        && ui
                            .add(btn(icons::ARROW_LEFT, "Zurück", Tone::Ghost))
                            .clicked()
                    {
                        return;
                    }
                    self.one(ui, o, &mut s);
                    // Something else may be shown by now.
                    if o.shown.is_none() && o.items.iter().any(|i| i.id == s.id) {
                        o.shown = Some(s)
                    }
                })
            });
    }
    fn one(&mut self, ui: &mut Ui, o: &mut Open, s: &mut Shown) {
        let Some(i) = o.items.iter().find(|i| i.id == s.id).cloned() else {
            return;
        };
        let full = Self::may(o) && o.trouble != Some(Error::Changed);
        let shared = o.vault.folder_of(i.group);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(52., 52.), Sense::hover());
            avatar(
                ui.painter(),
                r.center(),
                24.,
                title_of(&i),
                number(i.id),
                false,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if full {
                    if ui
                        .add(icon_btn(icons::TRASH_2, "Löschen", Tone::Ghost))
                        .clicked()
                    {
                        match i.binned {
                            true => self.dialog = Some(Dialog::Delete(i.id)),
                            false => {
                                self.delete(o, i.id);
                                let text = match shared.is_some() {
                                    true => "Liegt jetzt bei allen im Papierkorb",
                                    false => "Liegt jetzt im Papierkorb",
                                };
                                self.say(t(text).into())
                            }
                        }
                    }
                    let (icon, label) = match i.binned {
                        true => (icons::REFRESH_CW, "Wiederherstellen"),
                        false => (icons::PENCIL, "Bearbeiten"),
                    };
                    if ui.add(icon_btn(icon, label, Tone::Plain)).clicked() {
                        match i.binned {
                            true => {
                                let mut d = s.draft.clone();
                                d.group = o.vault.root();
                                self.change(o, i.id, &d)
                            }
                            false => {
                                self.generator = false;
                                o.edit = Some(Edit {
                                    id: Some(i.id),
                                    draft: s.draft.clone(),
                                    before: s.draft.clone(),
                                })
                            }
                        }
                    }
                    let may = !i.binned && shared.is_none() && o.vault.account().is_some();
                    let b = icon_btn(icons::USERS, "Teilen", Tone::Ghost);
                    if may && ui.add(b).clicked() {
                        self.show_sharing(o, Some(i.id))
                    }
                    let tone = if i.favourite { Tone::On } else { Tone::Ghost };
                    if !i.binned && ui.add(icon_btn(icons::STAR, "Favorit", tone)).clicked() {
                        let mut d = s.draft.clone();
                        d.favourite = !d.favourite;
                        self.change(o, i.id, &d)
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(Label::new(title(title_of(&i), 23.)).truncate())
                        .on_hover_text(title_of(&i))
                });
            });
        });
        if let Some(g) = shared.and_then(|s| o.groups.iter().find(|g| g.id == s)) {
            ui.horizontal(|ui| {
                icon_label(ui, icons::USERS, 14., look().mint);
                hint(ui, &tf("Geteilt: {}", &[&g.name]))
            });
        }
        ui.add_space(12.);
        let d = s.draft.clone();
        self.value(ui, &mut s.bare, "Benutzername", &d.user, false);
        self.value(ui, &mut s.bare, "Passwort", &d.password, true);
        self.code(ui, &d.otp);
        self.value(ui, &mut s.bare, "Adresse", &d.url, false);
        self.value(ui, &mut s.bare, "Notiz", &d.notes, false);
        let mut files = vec![];
        for x in &s.extras {
            match x {
                Extra::Field {
                    name,
                    hidden,
                    value,
                } => self.value(ui, &mut s.bare, name, value, *hidden),
                Extra::File { name, size } => files.push((name, *size)),
            }
        }
        if full
            && !i.binned
            && ui
                .add_enabled(
                    self.finding.is_none(),
                    btn(icons::PAPERCLIP, "Datei anhängen", Tone::Plain),
                )
                .clicked()
        {
            let id = i.id;
            self.find(move || {
                let p = ask::ask(ask::What::Key, documents(), "")?;
                let name = p.file_name()?.to_string_lossy().to_string();
                Some(Found::Attach(
                    id,
                    import::bytes(&p, 8 << 20).map(|data| (name, data)),
                ))
            })
        }
        if !files.is_empty() {
            Self::caption(ui, "Anhänge");
            for (name, size) in files {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.finding.is_none(),
                            icon_btn(icons::SAVE, "Unverschlüsselt speichern", Tone::Ghost),
                        )
                        .clicked()
                    {
                        let id = i.id;
                        let name = name.clone();
                        self.find(move || {
                            ask::ask(ask::What::NewKey, documents(), "attachment.bin")
                                .map(|p| Found::Extract(id, name, p))
                        })
                    }
                    ui.add(Label::new(name.as_str()).truncate());
                    let kib = format!("{} KiB", size.div_ceil(1024));
                    ui.label(RichText::new(kib).color(look().dim).size(13.));
                });
            }
            hint(ui, "Unverschlüsselt speichern");
        }
        if !s.earlier.is_empty() {
            Self::caption(ui, "Frühere Passwörter");
            for (n, (until, p)) in s.earlier.iter().enumerate() {
                let name = format!("{} · {}", tf("Bis {}", &[until]), n + 1);
                self.value(ui, &mut s.bare, &name, p, true)
            }
        }
        if let Some(w) = i.changed {
            ui.add_space(8.);
            hint(ui, &tf("Geändert {}", &[&wyrmvault_core::when(w)]));
        }
    }
    pub(super) fn caption(ui: &mut Ui, s: &str) {
        ui.add_space(6.);
        ui.label(RichText::new(t(s)).color(look().dim).size(13.));
    }
    /// One value with what can be done with it.
    fn value(&mut self, ui: &mut Ui, bare: &mut Vec<String>, name: &str, v: &str, hidden: bool) {
        if v.is_empty() {
            return;
        }
        let seen = !hidden || bare.iter().any(|b| b == name);
        ui.push_id(name, |ui| {
            Frame::new()
                .fill(look().side)
                .stroke(Stroke::new(1., look().edge))
                .corner_radius(round(10))
                .inner_margin(Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(icon_btn(icons::COPY, "Kopieren", Tone::Ghost))
                                .clicked()
                            {
                                self.copy(v)
                            }
                            let (icon, label) = match seen {
                                true => (icons::EYE_OFF, "Verbergen"),
                                false => (icons::EYE, "Anzeigen"),
                            };
                            if hidden && ui.add(icon_btn(icon, label, Tone::Ghost)).clicked() {
                                match seen {
                                    true => bare.retain(|b| b != name),
                                    false => bare.push(name.into()),
                                }
                            }
                            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                ui.label(RichText::new(t(name)).color(look().dim).size(12.5));
                                // The same number of dots for every length.
                                let text = if seen {
                                    v
                                } else {
                                    "••••••••••"
                                };
                                let text = RichText::new(text).size(15.);
                                let text = if hidden { text.monospace() } else { text };
                                ui.add(Label::new(text).wrap().selectable(false));
                            });
                        })
                    })
                });
        });
        ui.add_space(2.);
    }
    /// The code of an authenticator, with the time it is still good for.
    fn code(&mut self, ui: &mut Ui, link: &str) {
        if link.is_empty() {
            return;
        }
        let Some(c) = wyrmvault_core::otp::code_now(link) else {
            let text = "Diese Art von Authenticator-Code wird nicht unterstützt.";
            return callout(ui, icons::TIMER, look().gold, text);
        };
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        Frame::new()
            .fill(look().side)
            .stroke(Stroke::new(1., look().edge))
            .corner_radius(round(10))
            .inner_margin(Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(icon_btn(icons::COPY, "Code kopieren", Tone::Ghost))
                            .clicked()
                        {
                            self.copy(&c.digits)
                        }
                        ui.label(RichText::new(format!("{} s", c.left)).color(look().dim));
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            let head = RichText::new(t("Authenticator-Code"));
                            ui.label(head.color(look().dim).size(12.5));
                            let (a, b) = c.digits.split_at(c.digits.len() / 2);
                            let text = RichText::new(format!("{a} {b}")).monospace().size(24.);
                            let color = if c.left <= 5 { look().red } else { look().mint };
                            ui.add(Label::new(text.color(color)).selectable(false));
                        });
                    })
                });
                let color = if c.left <= 5 { look().red } else { look().mint };
                bar(ui, c.left as f32 / c.period as f32, color);
            });
        ui.add_space(2.);
    }
    pub(super) fn change(&mut self, o: &mut Open, id: Uuid, d: &Draft) {
        match o.vault.change(id, d) {
            Ok(()) => {
                o.read();
                o.show(id)
            }
            Err(e) => self.say(t(&e.to_string()).into()),
        }
    }
    pub(super) fn delete(&mut self, o: &mut Open, id: Uuid) {
        if let Err(e) = o.vault.delete(id) {
            self.say(t(&e.to_string()).into())
        }
        o.shown = None;
        o.read()
    }
    fn form(&mut self, ui: &mut Ui, o: &mut Open, width: f32) {
        let Some(mut e) = o.edit.take() else { return };
        ui.label(title(
            if e.id.is_some() {
                "Bearbeiten"
            } else {
                "Neuer Eintrag"
            },
            23.,
        ));
        let d = &mut e.draft;
        Self::caption(ui, "Titel");
        let r = field(
            ui,
            "title",
            icons::HASH,
            &mut d.title,
            "Wofür ist der Zugang?",
            width,
            false,
        );
        if e.id.is_none() && d.title.is_empty() && ui.memory(|m| m.focused().is_none()) {
            r.request_focus()
        }
        Self::caption(ui, "Benutzername");
        field(
            ui,
            "user",
            icons::USER,
            &mut d.user,
            "Name oder E-Mail-Adresse",
            width,
            false,
        );
        Self::caption(ui, "Passwort");
        let id = ui.scope_id().with("bare");
        let mut bare = ui.data(|m| m.get_temp(id).unwrap_or(false));
        ui.horizontal(|ui| {
            let w = width - 2. * 48.;
            field(
                ui,
                "password",
                icons::KEY_ROUND,
                &mut d.password,
                "Passwort",
                w,
                !bare,
            );
            let (icon, label) = match bare {
                true => (icons::EYE_OFF, "Verbergen"),
                false => (icons::EYE, "Anzeigen"),
            };
            bare ^= ui.add(icon_btn(icon, label, Tone::Plain)).clicked();
            let tone = if self.generator {
                Tone::On
            } else {
                Tone::Plain
            };
            if ui
                .add(icon_btn(icons::DICES, "Passwort erzeugen", tone))
                .clicked()
            {
                self.generator ^= true;
                o.made = self.make();
            }
        });
        ui.data_mut(|m| m.insert_temp(id, bare));
        if self.generator {
            ui.add_space(6.);
            self.generate(ui, &mut o.made, d);
        }
        Self::caption(ui, "Authenticator");
        ui.horizontal(|ui| {
            let w = width - 48.;
            let place = "Schlüssel, den die Seite anzeigt";
            field(ui, "otp", icons::TIMER, &mut d.otp, place, w, !bare);
            let b = icon_btn(
                icons::IMAGE,
                "QR-Code aus der Zwischenablage lesen",
                Tone::Plain,
            );
            if ui.add(b).clicked() {
                self.find(|| Some(Found::Otp(clip::scan())))
            }
        });
        hint(
            ui,
            "Oder mach ein Bildschirmfoto vom QR-Code der Seite, kopiere es und klicke auf das Bild.",
        );
        Self::caption(ui, "Adresse");
        field(
            ui,
            "url",
            icons::EXTERNAL_LINK,
            &mut d.url,
            "https://",
            width,
            false,
        );
        Self::caption(ui, "Gruppe");
        let name = |id: Uuid| match o.groups.iter().find(|g| g.id == id) {
            Some(g) if g.depth == 0 => t("Keine").to_owned(),
            Some(g) => g.name.clone(),
            None => String::new(),
        };
        choice(ui, "group", &name(d.group), |ui| {
            for g in o.groups.iter().filter(|g| !g.bin) {
                let text = format!("{}{}", "   ".repeat(g.depth.saturating_sub(1)), name(g.id));
                if ui.selectable_label(d.group == g.id, text).clicked() {
                    d.group = g.id
                }
            }
        });
        Self::caption(ui, "Notiz");
        Frame::new()
            .fill(look().bg)
            .stroke(Stroke::new(1., look().edge))
            .corner_radius(round(9))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.add(
                    TextEdit::multiline(&mut *d.notes)
                        .id(Id::unique(("field", "notes")))
                        .frame(Frame::NONE)
                        .desired_rows(2)
                        .desired_width(width - 26.),
                )
            });
        ui.add_space(4.);
        switch(ui, &mut d.favourite, "Favorit");
        ui.add_space(8.);
        o.edit = Some(e);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(btn(icons::CHECK, "Speichern", Tone::Primary))
                .clicked()
            {
                self.finish(o)
            }
            if ui.add(btn(icons::X, "Abbrechen", Tone::Ghost)).clicked() {
                self.leave_form(o)
            }
        });
    }
    fn generate(&mut self, ui: &mut Ui, made: &mut Zeroizing<String>, d: &mut Draft) {
        Frame::new()
            .fill(look().side)
            .stroke(Stroke::new(1., look().edge))
            .corner_radius(round(12))
            .inner_margin(14)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let before = (self.by_words, self.words, self.letters);
                let now = Some(self.by_words as usize);
                if let Some(n) = segments(ui, &["Zeichen", "Wörter"], now) {
                    self.by_words = n == 1
                }
                ui.add_space(6.);
                let l = &mut self.letters;
                if self.by_words {
                    let n = self.words.to_string();
                    slide(ui, "Anzahl", n, Slider::new(&mut self.words, 4..=12));
                } else {
                    let n = l.length.to_string();
                    slide(ui, "Länge", n, Slider::new(&mut l.length, 8..=64));
                    switch(ui, &mut l.upper, "Großbuchstaben");
                    switch(ui, &mut l.digits, "Ziffern");
                    switch(ui, &mut l.signs, "Sonderzeichen");
                    switch(ui, &mut l.clear, "Ohne leicht Verwechselbares");
                }
                if before != (self.by_words, self.words, self.letters) || made.is_empty() {
                    *made = self.make()
                }
                ui.add_space(8.);
                ui.add(Label::new(RichText::new(made.as_str()).monospace().size(16.)).wrap());
                ui.add_space(4.);
                let bits = match self.by_words {
                    true => generator::phrase_bits(self.words),
                    false => generator::bits(&self.letters),
                };
                let color = match bits {
                    b if b < 50. => look().red,
                    b if b < 75. => look().gold,
                    _ => look().mint,
                };
                bar(ui, bits as f32 / 128., color);
                hint(ui, &tf("{} Bit Zufall", &[&(bits as u32).to_string()]));
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(btn(icons::CHECK, "Übernehmen", Tone::Primary))
                        .clicked()
                    {
                        d.password = std::mem::take(made);
                        self.generator = false
                    }
                    if ui
                        .add(btn(icons::DICES, "Neu würfeln", Tone::Plain))
                        .clicked()
                    {
                        *made = self.make()
                    }
                });
            });
    }
}
#[test]
fn search_looks_for_every_word() {
    let i = Item {
        id: Uuid::nil(),
        group: Uuid::nil(),
        title: "Größe Bank".into(),
        user: "ada@example.org".into(),
        url: "https://bank.example".into(),
        favourite: false,
        binned: false,
        changed: None,
    };
    let find = |s: &str| {
        let words: Vec<_> = s.split_whitespace().map(str::to_lowercase).collect();
        fits(&i, &words)
    };
    assert!(find("") && find("GRÖSSE") == find("grösse") && find("größe ADA") && find("bank.ex"));
    assert!(!find("größe bob"));
}
