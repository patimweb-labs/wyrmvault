//! The app goes on while its window is closed.
use super::shell::{self, Event, Shell};
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

pub(super) const PROGRAM: shell::Program = shell::Program {
    id: "wyrmvault",
    name: "WyrmVault",
    bundle: "dev.patimweb.wyrmvault",
};
/// At login the panel with the symbols may come later than we do.
const PANEL: Duration = Duration::from_secs(30);

/// The window. There can be several one after the other for the same app.
struct Window {
    app: Rc<RefCell<App>>,
}
impl eframe::App for Window {
    /// The window can be transparent for the sake of the overlay, but is not.
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        look().bg.to_normalized_gamma_f32()
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        let app = self.app.borrow();
        app.normal.store();
        // What was copied stays for its time while the app goes on.
        app.safe.finish(!app.hidden)
    }
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.app.borrow_mut().life(ctx)
    }
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.app.borrow_mut().frame(ui)
    }
}
pub fn open(in_tray: bool) -> anyhow::Result<()> {
    let picture = image::load_from_memory(LOGO)?.to_rgba8();
    let (w, h) = picture.dimensions();
    let shell = Shell::new(PROGRAM, picture.clone().into_raw(), w);
    if !shell.alone(&crate::profile_dir()) {
        return Ok(());
    }
    // Pictures and fonts follow with the first window.
    let app = Rc::new(RefCell::new(App::new(shell)?));
    app.borrow_mut().hidden = in_tray;
    if shell::REOPENS {
        let menu = app.borrow().menu();
        app.borrow_mut().shell.show(menu, in_tray);
    }
    loop {
        if shell::REOPENS && app.borrow().hidden && !app.borrow_mut().asleep() {
            return Ok(());
        }
        let viewport = ViewportBuilder::default()
            .with_title(PROGRAM.name)
            .with_app_id(PROGRAM.id)
            .with_inner_size(FULL.1)
            .with_min_inner_size(FULL.0)
            // Only the overlay is, but all windows share this choice.
            .with_transparent(true)
            .with_icon(IconData {
                width: w,
                height: h,
                rgba: picture.clone().into_raw(),
            });
        let options = eframe::NativeOptions {
            viewport: window::WindowState::load().apply(viewport),
            ..Default::default()
        };
        let window = Window { app: app.clone() };
        eframe::run_native(
            PROGRAM.name,
            options,
            Box::new(move |cc| {
                window.app.borrow_mut().awake(&cc.egui_ctx);
                Ok(Box::new(window))
            }),
        )
        .map_err(|e| anyhow::anyhow!("{e}"))?;
        if !(shell::REOPENS && app.borrow().hidden) {
            return Ok(());
        }
    }
}
impl App {
    fn menu(&self) -> shell::Menu {
        shell::Menu {
            show: t("WyrmVault öffnen").into(),
            extra: Some((t("Gesperrt").into(), !self.safe.is_open())),
            quit: t("WyrmVault beenden").into(),
            tip: String::new(),
        }
    }
    /// Everything that belongs to the previous window is made anew.
    fn awake(&mut self, ctx: &Context) {
        if !shell::REOPENS {
            let menu = self.menu();
            self.shell.show(menu, self.hidden);
            let ctx = ctx.clone();
            self.shell.wake(move || ctx.request_repaint());
        } else {
            self.hidden = false;
        }
        // Screenshots and shared screens show nothing of it. Linux cannot do that.
        ctx.send_viewport_cmd(ViewportCommand::ContentProtected(true));
        style(ctx);
        let [logo, art] = pictures(ctx);
        (self.logo, self.art) = (Some(logo), Some(art));
        self.normal = window::WindowState::load();
        self.pointers = Default::default();
        *self.waker.lock().unwrap() = Some(ctx.clone());
        self.frames = 0;
    }
    /// The app goes on, only the window is gone.
    fn rest(&mut self) {
        // Nobody is looking any more. What was copied keeps its time: closing the
        // window is often the way to where it is needed.
        self.safe.lock();
        self.dialog = None;
        self.wipe();
        *self.waker.lock().unwrap() = None;
        if !self.profile.tray_known {
            self.profile.tray_known = true;
            self.profile.save();
            notify(
                t("WyrmVault läuft weiter").into(),
                t("Öffnen und beenden kannst du es über das Symbol im Tray.").into(),
            );
        }
    }
    /// Runs before every frame, and on Windows and macOS also while hidden.
    fn life(&mut self, ctx: &Context) {
        self.mind();
        let menu = self.menu();
        self.shell.update(menu);
        while let Ok(e) = self.shell.events.try_recv() {
            match e {
                Event::Show => {
                    if std::mem::take(&mut self.hidden) {
                        shell::in_dock(true);
                        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    }
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                Event::Extra => {
                    self.safe.lock();
                    self.safe.clip.lock().unwrap().clear()
                }
                Event::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
        if ctx.input(|i| i.viewport().close_requested())
            && !self.quitting
            && !self.hidden
            && self.profile.tray
            && self.shell.visible()
        {
            self.hidden = true;
            self.rest();
            if !shell::REOPENS {
                self.normal.store();
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                shell::in_dock(false);
            }
        }
        // Started at login: the window library insists on showing the first frame.
        if self.hidden && !shell::REOPENS {
            if self.frames < 3 {
                self.frames += 1;
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                shell::in_dock(false);
            }
            // For the menu and its tick.
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }
    /// Waits without a window. False when the app shall end.
    fn asleep(&mut self) -> bool {
        let since = Instant::now();
        loop {
            match self.shell.events.recv_timeout(Duration::from_millis(500)) {
                Ok(Event::Show) => return true,
                Ok(Event::Quit) => return false,
                Ok(Event::Extra) | Err(_) => (),
            }
            self.mind();
            let menu = self.menu();
            self.shell.update(menu);
            // Without a symbol only the window is left.
            if !self.shell.visible() && since.elapsed() > PANEL {
                return true;
            }
        }
    }
    /// In the settings, under "Allgemein".
    pub(super) fn life_settings(&mut self, ui: &mut Ui) {
        switch(
            ui,
            &mut self.profile.tray,
            "Beim Schließen im Tray weiterlaufen",
        );
        ui.add_space(4.);
        let mut on = self.at_login;
        if switch(ui, &mut on, "Beim Anmelden starten").changed() {
            match shell::login::set(PROGRAM, on) {
                Ok(()) => self.at_login = on,
                Err(e) => self.say(tf("Autostart nicht geändert: {}", &[&e.to_string()])),
            }
        }
    }
}
