//! Folders that others have too: keeping them the same, giving them to somebody
//! and taking them from somebody.
use super::*;
use safe::Task;
use wyrmvault_core::Folder;
use wyrmvault_sync::{Client, Common, Link, Right};

impl Safe {
    /// Everything of our own is on the server. Now what is shared. Returns
    /// whether something came in.
    pub(super) fn folders(&self, client: &Client, session: &sync::Session) -> Result<bool, Error> {
        let all = self.with(session, |o| o.vault.folders());
        let (mut news, mut first) = (false, Ok(()));
        for f in all.unwrap_or_default() {
            match self.folder(client, session, &f) {
                Ok(n) => news |= n,
                // The others go on.
                Err(e) => first = first.and(Err(e)),
            }
        }
        first.map(|_| news)
    }
    fn folder(&self, client: &Client, session: &sync::Session, f: &Folder) -> Result<bool, Error> {
        let link = Link::parse(&f.link)?;
        for _ in 0..5 {
            let now = self.with(session, |o| {
                let free = o.may_sync();
                let s = o.sync.as_ref().filter(|_| free)?;
                let known = s.commons.get(&f.link).cloned();
                Some((o.vault.clone(), known, s.traded.get(&f.link).cloned()))
            });
            let Some((v, known, traded)) = now.flatten() else {
                return Ok(false);
            };
            let common = match client.folder(&link, known.as_ref().map(|c| &*c.etag)) {
                Ok(Some(c)) => c,
                Ok(None) => {
                    let c = known.ok_or(Error::Server)?;
                    if traded == Some((v.revision(), c.etag.clone())) {
                        return Ok(false);
                    }
                    c
                }
                Err(Error::NotThere) => {
                    let end = self.with(session, |o| {
                        o.vault.unshare(f.group)?;
                        self.save(o);
                        let text = "{} ist nicht mehr geteilt. Deine Kopie bleibt.";
                        self.notes.lock().unwrap().push(tf(text, &[&f.name]));
                        Ok(true)
                    });
                    return end.unwrap_or(Ok(false));
                }
                Err(e) => return Err(e),
            };
            let (mine, news) = common.trade(&v, f.group)?;
            let common = match news {
                None => common,
                Some(vault) => {
                    let data = vault.to_bytes()?;
                    match client.put(&link, &common.etag, None, &data) {
                        // Somebody was faster.
                        Err(Error::Changed) => continue,
                        etag => Common { etag: etag?, vault },
                    }
                }
            };
            let done = self.with(session, |o| {
                let same = o.may_sync() && o.vault.revision() == v.revision();
                let changed = mine.revision() != v.revision();
                if same && changed {
                    o.vault.adopt(&mine)?;
                    o.read();
                    self.save(o)
                }
                let rev = o.vault.revision();
                if let Some(s) = &mut o.sync {
                    if same {
                        let state = (rev, common.etag.clone());
                        s.traded.insert(f.link.clone(), state);
                    }
                    s.commons.insert(f.link.clone(), common);
                }
                Ok::<_, Error>(same.then_some(changed))
            });
            match done.unwrap_or(Ok(Some(false)))? {
                Some(changed) => return Ok(changed),
                // Something else happened here meanwhile. The same once more.
                None => continue,
            }
        }
        Ok(false)
    }
    /// Shares the folder if it is not yet, and makes an address for one person.
    pub fn offer(&self, o: &mut Open, group: Uuid) {
        o.ticket = Task::Busy;
        let (me, session, mut v) = (self.clone(), o.session.clone(), o.vault.clone());
        std::thread::spawn(move || {
            let mut run = || -> Result<Zeroizing<String>, Error> {
                let record = v.account().ok_or(Error::Login)?.to_owned();
                let name = v.groups().into_iter().find(|g| g.id == group);
                let name = name.ok_or(Error::Gone)?.name;
                let there = v.folders().into_iter().find(|f| f.group == group);
                let client = Client::default();
                let link = match there {
                    Some(f) => Link::parse(&f.link)?,
                    None => {
                        let own = Link::parse(v.link().ok_or(Error::Login)?)?;
                        let link = Link::new(own.server())?;
                        v.share(group, &link.code())?;
                        let (_, news) = Common::new(&link, &name).trade(&v, group)?;
                        let vault = news.ok_or(Error::Check)?;
                        let data = vault.to_bytes()?;
                        let etag = client.create(&link, Right::Member(&record), None, &data)?;
                        let shared = me.with(&session, |o| {
                            o.vault.share(group, &link.code())?;
                            if let Some(s) = &mut o.sync {
                                let c = Common { etag, vault };
                                s.commons.insert(link.code().to_string(), c);
                            }
                            me.save(o);
                            Ok::<_, Error>(())
                        });
                        shared.unwrap_or(Err(Error::Gone))?;
                        link
                    }
                };
                client.offer(&record, &name, &link)
            };
            let done = run();
            me.with(&session, |o| {
                o.ticket = match done {
                    Ok(t) => Task::Done(t),
                    Err(e) => Task::Failed(e),
                }
            });
            wake(&me.waker);
        });
    }
    /// The folder of somebody else, by the address they sent.
    pub fn accept(&self, o: &mut Open, address: &str) {
        o.ticket = Task::Busy;
        let (me, session, address) = (self.clone(), o.session.clone(), address.to_owned());
        std::thread::spawn(move || {
            let client = Client::default();
            let found = Link::from_ticket(&address).and_then(|t| Ok((client.look(&t)?, t)));
            let done = me.with(&session, |o| {
                let (offer, ticket) = match found {
                    Ok(f) => f,
                    Err(e) => {
                        o.ticket = Task::Failed(e);
                        return None;
                    }
                };
                if let Err(e) = o.vault.join(&offer.name, &offer.code) {
                    o.ticket = Task::Failed(e);
                    return None;
                }
                o.ticket = Task::Idle;
                o.read();
                me.save(o);
                let text = tf(
                    "{} hat dir einen Ordner geteilt: {}",
                    &[&offer.from, &offer.name],
                );
                me.notes.lock().unwrap().push(text);
                Some(ticket)
            });
            if let Some(t) = done.flatten() {
                let _ = client.used(&t);
            }
            wake(&me.waker);
        });
    }
    /// With `all` nobody gets news any more. Everybody keeps a copy.
    pub fn leave(&self, o: &mut Open, group: Uuid, all: bool) {
        let Some(f) = o.vault.folders().into_iter().find(|f| f.group == group) else {
            return;
        };
        let (me, session) = (self.clone(), o.session.clone());
        std::thread::spawn(move || {
            let gone = match (all, Link::parse(&f.link)) {
                (true, Ok(l)) => match Client::default().remove(&l) {
                    Err(Error::NotThere) => Ok(()),
                    r => r,
                },
                _ => Ok(()),
            };
            me.with(&session, |o| {
                let text = match gone.and_then(|_| o.vault.unshare(group)) {
                    Ok(()) => {
                        me.save(o);
                        let text = "{} ist nicht mehr geteilt. Deine Kopie bleibt.";
                        tf(text, &[&f.name])
                    }
                    Err(e) => t(&e.to_string()).into(),
                };
                me.notes.lock().unwrap().push(text)
            });
            wake(&me.waker);
        });
    }
}
/// What was changed right before locking, for the others. If it does not get
/// there, the next opening makes up for it.
pub fn last_words(v: &Vault, s: &sync::Sync) -> Vec<(Link, String, Vec<u8>)> {
    let send = |f: Folder| {
        let c = s.commons.get(&f.link)?;
        let (_, news) = c.trade(v, f.group).ok()?;
        Some((
            Link::parse(&f.link).ok()?,
            c.etag.clone(),
            news?.to_bytes().ok()?,
        ))
    };
    v.folders().into_iter().filter_map(send).collect()
}
impl App {
    pub(super) fn share_dialog(
        &mut self,
        ctx: &Context,
        o: &mut Open,
        about: Option<Uuid>,
    ) -> bool {
        let head = if about.is_some() {
            "Eintrag teilen"
        } else {
            "Teilen"
        };
        let safe = self.safe.clone();
        let folders = o.vault.folders();
        let busy = matches!(o.ticket, Task::Busy);
        let (closed, done) = modal(ctx, icons::USERS, t(head), 480., |ui| {
            let height = (ctx.content_rect().height() - 190.).max(200.);
            let area = ScrollArea::vertical().max_height(height);
            area.show(ui, |ui| {
                let w = ui.available_width() - 10.;
                ui.set_width(w);
                if let Task::Done(link) = &o.ticket {
                    let link = link.clone();
                    ui.label(t("Schick diesen Link an die Person. Sie meldet sich an und nimmt an, dann habt ihr den Ordner beide. Er gilt sieben Tage und nur einmal."));
                    ui.add_space(6.);
                    ui.add(Label::new(RichText::new(&**link).monospace().size(13.)).wrap());
                    ui.add_space(6.);
                    let b = btn(icons::COPY, "Link kopieren", Tone::Primary).width(w);
                    if ui.add(b).clicked() {
                        self.copy_link(&link)
                    }
                    return false;
                }
                hint(ui, match about {
                    Some(_) => "Der Eintrag zieht in einen geteilten Ordner um. Alle, die ihn haben, sehen und ändern ihn dann.",
                    None => "Was in einem geteilten Ordner liegt, sehen und ändern alle, die ihn haben. Alles andere in deinem Tresor bleibt privat.",
                });
                if let Task::Failed(e) = o.ticket {
                    callout(ui, icons::CIRCLE_ALERT, look().red, &e.to_string());
                }
                for f in &folders {
                    ui.add_space(4.);
                    ui.horizontal(|ui| {
                        icon_label(ui, icons::USERS, 16., look().mint);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if let Some(id) = about {
                                let b = btn(icons::CHECK, "Hier hinein", Tone::On);
                                if ui.add(b).clicked() {
                                    self.move_to(o, id, f.group);
                                    o.ticket = Task::Idle;
                                    self.dialog = None
                                }
                            } else {
                                let b = icon_btn(icons::X, "Teilen beenden", Tone::Ghost);
                                if ui.add_enabled(!busy, b).clicked() {
                                    self.dialog = Some(Dialog::Unshare(f.group))
                                }
                                let b = btn(icons::PLUS, "Person dazu", Tone::Plain);
                                if ui.add_enabled(!busy, b).clicked() {
                                    safe.offer(o, f.group)
                                }
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(Label::new(f.name.as_str()).truncate())
                            });
                        });
                    });
                }
                Self::caption(ui, "Neuer geteilter Ordner");
                let free: Vec<_> = o.groups.iter().filter(|g| o.vault.may_share(g.id)).cloned().collect();
                if about.is_none() && !free.is_empty() {
                    let now = free.iter().find(|g| Some(g.id) == self.folder);
                    let now = now.map_or(t("Neuer Ordner"), |g| g.name.as_str());
                    choice(ui, "which", now, |ui| {
                        if ui.selectable_label(self.folder.is_none(), t("Neuer Ordner")).clicked() {
                            self.folder = None
                        }
                        for g in &free {
                            if ui.selectable_label(self.folder == Some(g.id), &g.name).clicked() {
                                self.folder = Some(g.id)
                            }
                        }
                    });
                    ui.add_space(4.);
                }
                if self.folder.is_none() {
                    field(ui, "folder", icons::FOLDER, &mut self.name, "Name", w, false);
                    ui.add_space(4.);
                }
                let ready = !busy && (self.folder.is_some() || !self.name.trim().is_empty());
                let text = if busy { "Einen Moment" } else { "Ordner teilen" };
                let b = btn(icons::USERS, text, Tone::Primary).width(w);
                if ui.add_enabled(ready, b).clicked() {
                    let group = match self.folder {
                        Some(g) => Ok(g),
                        None => o.vault.add_group(o.vault.root(), self.name.trim()),
                    };
                    match group {
                        Ok(g) => {
                            if let Some(id) = about {
                                self.move_to(o, id, g)
                            }
                            o.read();
                            self.name.clear();
                            self.folder = None;
                            self.dialog = Some(Dialog::Share(None));
                            safe.offer(o, g)
                        }
                        Err(e) => self.say(t(&e.to_string()).into()),
                    }
                }
                if about.is_none() {
                    Self::caption(ui, "Link bekommen?");
                    field(ui, "ticket", icons::KEY_ROUND, &mut self.server, "Link hier einfügen", w, false);
                    ui.add_space(4.);
                    let ready = !busy && self.server.contains("#t.");
                    let b = btn(icons::CHECK, "Annehmen", Tone::On).width(w);
                    if ui.add_enabled(ready, b).clicked() {
                        let link = std::mem::take(&mut self.server);
                        safe.accept(o, &link)
                    }
                }
                false
            })
            .inner
        });
        if closed {
            o.ticket = Task::Idle
        }
        closed || done
    }
    fn move_to(&mut self, o: &mut Open, id: Uuid, group: Uuid) {
        if let Ok(mut d) = o.vault.draft(id) {
            d.group = group;
            self.change(o, id, &d);
            self.say(t("Der Eintrag ist jetzt geteilt").into())
        }
    }
    pub(super) fn unshare_dialog(&mut self, ctx: &Context, o: &mut Open, group: Uuid) -> bool {
        let (closed, all) = modal(ctx, icons::USERS, t("Teilen beenden"), 440., |ui| {
            ui.label(t("Was darin liegt, behält jeder als eigene Kopie. Neue Änderungen kommen nicht mehr an."));
            ui.add_space(10.);
            let w = ui.available_width();
            let one = btn(icons::LOG_OUT, "Nur ich steige aus", Tone::Plain).width(w);
            let one = ui.add(one).clicked().then_some(false);
            ui.add_space(4.);
            let all = btn(icons::X, "Für alle beenden", Tone::Off).width(w);
            ui.add(all).clicked().then_some(true).or(one)
        });
        if let Some(all) = all {
            let safe = self.safe.clone();
            safe.leave(o, group, all)
        }
        closed || all.is_some()
    }
    pub(super) fn show_sharing(&mut self, o: &mut Open, about: Option<Uuid>) {
        o.ticket = Task::Idle;
        self.server.clear();
        self.folder = None;
        self.name = match o.vault.folders().is_empty() {
            true => t("Gemeinsam").into(),
            false => String::new(),
        };
        self.dialog = Some(Dialog::Share(about))
    }
}
