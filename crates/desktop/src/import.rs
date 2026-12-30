//! Takes in what other programs exported. The core reads it, without files in
//! between.
use super::*;
use std::io::Read;
use wyrmvault_core::import::{self, Batch, LARGEST};

pub fn bytes(path: &Path, limit: u64) -> Result<Vec<u8>, Error> {
    if !path.is_file() {
        return Err(Error::Unreadable);
    }
    let mut data = vec![];
    std::fs::File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut data))
        .map_err(|_| Error::Unreadable)?;
    if data.len() as u64 > limit {
        return Err(Error::TooMuch);
    }
    Ok(data)
}
pub fn read(path: &Path) -> Result<Batch, Error> {
    import::read(&Zeroizing::new(bytes(path, LARGEST)?))
}
impl App {
    pub fn preview(&mut self, ctx: &Context, o: &mut Open) -> bool {
        let Some(batch) = &o.batch else { return true };
        let (close, apply) = modal(ctx, icons::ARCHIVE, t("Importieren"), 510., |ui| {
            ui.label(tf("{} Einträge", &[&batch.rows.len().to_string()]));
            ui.colored_label(
                look().gold,
                tf("Übersprungen: {}", &[&batch.skipped.to_string()]),
            );
            let new = batch.passkeys();
            if new > 0 {
                ui.label(tf("Mit Passkey: {}", &[&new.to_string()]));
            }
            if batch.lost > 0 {
                let text = tf(
                    "Nicht übertragbare Passkeys: {}",
                    &[&batch.lost.to_string()],
                );
                ui.colored_label(look().gold, text);
            }
            hint(
                ui,
                "Anhänge kommen nicht mit. Lösche die exportierte Datei danach, darin steht alles offen lesbar.",
            );
            ScrollArea::vertical()
                .max_height(ctx.content_rect().height() * 0.4)
                .show(ui, |ui| {
                    for row in &batch.rows {
                        ui.add(Label::new(&row.draft.title).truncate());
                    }
                });
            ui.add_enabled(
                !o.saving && o.edit.is_none() && !o.vault.dirty(),
                btn(icons::CHECK, "Importieren", Tone::Primary),
            )
            .clicked()
        });
        if close {
            o.batch = None;
            return true;
        }
        if apply {
            let mut v = o.vault.clone();
            let result = o.batch.take().map_or(Err(Error::Gone), |b| v.take_in(b));
            match result {
                Ok(group) => {
                    o.vault = v;
                    o.read();
                    o.search.clear();
                    o.shown = None;
                    self.filter = Filter::Group(group);
                }
                Err(e) => self.say(t(&e.to_string()).into()),
            }
            return true;
        }
        false
    }
}
