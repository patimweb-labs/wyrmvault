//! Local checks. Only IDs and flags survive the analysis.
use super::*;
use std::collections::HashMap;

struct Finding {
    id: Uuid,
    weak: bool,
    reused: bool,
    old: bool,
}
pub struct Report {
    receiver: mpsc::Receiver<Vec<Finding>>,
    results: Option<Vec<Finding>>,
    _live: Arc<()>,
}
fn inspect(v: &Vault, live: &std::sync::Weak<()>) -> Option<Vec<Finding>> {
    let mut passwords = HashMap::<String, (usize, bool)>::new();
    let mut findings = Vec::<Finding>::new();
    let cutoff = chrono::Utc::now().naive_utc() - chrono::Duration::days(365);
    for item in v.items().into_iter().filter(|i| !i.binned) {
        live.upgrade()?;
        let mut password = v.draft(item.id).ok()?.password;
        if password.is_empty() {
            continue;
        }
        let (weak, reused) = if let Some(&(first, weak)) = passwords.get(password.as_str()) {
            findings[first].reused = true;
            (weak, true)
        } else {
            let weak = generator::score(&password) < 3;
            passwords.insert(std::mem::take(&mut *password), (findings.len(), weak));
            (weak, false)
        };
        findings.push(Finding {
            id: item.id,
            weak,
            reused,
            old: item.changed.is_some_and(|d| d < cutoff),
        });
    }
    findings.retain(|f| f.weak || f.reused || f.old);
    Some(findings)
}
impl Report {
    pub fn start(v: Vault) -> Self {
        let live = Arc::new(());
        let check = Arc::downgrade(&live);
        let (tx, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            if let Some(rows) = inspect(&v, &check) {
                let _ = tx.send(rows);
            }
        });
        Self {
            receiver,
            results: None,
            _live: live,
        }
    }
}
impl App {
    pub fn report(&mut self, ctx: &Context, o: &mut Open) -> bool {
        let Some(report) = &mut o.report else {
            return true;
        };
        let mut selected = None;
        let (close, _) = modal(ctx, icons::SHIELD_CHECK, t("Passwortcheck"), 520., |ui| {
            if report.results.is_none() {
                match report.receiver.try_recv() {
                    Ok(v) => report.results = Some(v),
                    Err(mpsc::TryRecvError::Disconnected) => {
                        return hint(ui, &Error::Unreadable.to_string())
                    }
                    Err(_) => {
                        ui.spinner();
                        ctx.request_repaint_after(Duration::from_millis(150));
                        return;
                    }
                }
            }
            let rows = report.results.as_ref().unwrap();
            ui.label(tf("{} Einträge", &[&rows.len().to_string()]));
            let items: HashMap<_, _> = o.items.iter().map(|i| (i.id, i)).collect();
            ScrollArea::vertical()
                .max_height(ctx.content_rect().height() * 0.55)
                .show(ui, |ui| {
                    for f in rows {
                        let Some(item) = items.get(&f.id) else {
                            continue;
                        };
                        let mut tags = vec![];
                        if f.weak {
                            tags.push(t("Schwaches Passwort"));
                        }
                        if f.reused {
                            tags.push(t("Mehrfach verwendet"));
                        }
                        if f.old {
                            tags.push(t("Eintrag seit über einem Jahr unverändert"));
                        }
                        ui.push_id(f.id, |ui| {
                            ui.separator();
                            if ui
                                .selectable_label(false, format!("{} · {}", item.title, item.user))
                                .clicked()
                            {
                                selected = Some(item.id);
                            }
                            ui.colored_label(look().gold, tags.join(" · "));
                        });
                    }
                });
        });
        if let Some(id) = selected {
            self.filter = Filter::All;
            o.search.clear();
            o.show(id);
        }
        if close || selected.is_some() {
            o.report = None;
            return true;
        }
        false
    }
}
#[test]
fn finds_both_copies_and_excludes_bin_and_empty() {
    let tmp = tempfile::tempdir().unwrap();
    let mut v = Vault::create(
        &tmp.path().join("lab.kdbx"),
        "test",
        None,
        "lab",
        Strength {
            memory: 1 << 20,
            rounds: 1,
        },
    )
    .unwrap();
    for i in 0..4 {
        let mut d = wyrmvault_core::Draft {
            group: v.root(),
            title: i.to_string(),
            ..Default::default()
        };
        if i != 0 {
            d.password.push_str("12345")
        }
        let id = v.add(&d).unwrap();
        if i == 3 {
            v.delete(id).unwrap();
        }
    }
    let live = Arc::new(());
    let rows = inspect(&v, &Arc::downgrade(&live)).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|f| f.weak && f.reused));
}
