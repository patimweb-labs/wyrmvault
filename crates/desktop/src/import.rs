//! Explicit, local CSV import into a new group. No plaintext staging files.
use super::*;
use std::io::Read;
use wyrmvault_core::Draft;
pub struct Batch {
    pub rows: Vec<Draft>,
    skipped: usize,
}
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
    let data = Zeroizing::new(bytes(path, 4 << 20)?);
    parse(&data)
}
fn parse(data: &[u8]) -> Result<Batch, Error> {
    let mut reader = csv::Reader::from_reader(data);
    let headers: Vec<_> = reader
        .headers()
        .map_err(|_| Error::Unreadable)?
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .collect();
    if headers.len() > 100
        || !headers
            .iter()
            .any(|k| matches!(k.as_str(), "password" | "login_password"))
    {
        return Err(Error::Unreadable);
    }
    let mut rows = vec![];
    let mut skipped = 0;
    for (i, record) in reader.records().enumerate() {
        if i >= 5000 {
            return Err(Error::TooMuch);
        }
        let record = record.map_err(|_| Error::Unreadable)?;
        let value = |names: &[&str]| {
            headers
                .iter()
                .position(|k| names.contains(&k.as_str()))
                .and_then(|j| record.get(j))
                .unwrap_or("")
        };
        let title = value(&["name", "title"]);
        if title.trim().is_empty()
            || !matches!(
                value(&["type"]).to_ascii_lowercase().as_str(),
                "login" | "note" | "" | "secure note"
            )
        {
            skipped += 1;
            continue;
        }
        let otp = wyrmvault_core::otp::tidy(
            value(&["login_totp", "otp", "totp", "otpauth", "one-time password"]),
            title,
        )?;
        rows.push(Draft {
            title: title.into(),
            user: value(&["username", "login_username", "email"]).into(),
            password: Zeroizing::new(value(&["password", "login_password"]).into()),
            notes: Zeroizing::new(value(&["notes", "notesplain"]).into()),
            favourite: matches!(value(&["favorite", "favourite"]), "1" | "true"),
            url: value(&["url", "login_uri", "website"]).into(),
            otp,
            ..Default::default()
        });
    }
    if rows.is_empty() {
        return Err(Error::Unreadable);
    }
    Ok(Batch { rows, skipped })
}
impl App {
    pub fn preview(&mut self, ctx: &Context, o: &mut Open) -> bool {
        let Some(batch) = &o.batch else { return true };
        let (close, apply) = modal(ctx, icons::ARCHIVE, t("CSV importieren"), 510., |ui| {
            ui.label(tf("{} Einträge", &[&batch.rows.len().to_string()]));
            ui.colored_label(
                look().gold,
                tf("Übersprungen: {}", &[&batch.skipped.to_string()]),
            );
            hint(ui, "Nur Standardfelder. Die CSV bleibt unverschlüsselt.");
            ScrollArea::vertical()
                .max_height(ctx.content_rect().height() * 0.4)
                .show(ui, |ui| {
                    for row in &batch.rows {
                        ui.add(Label::new(&row.title).truncate());
                    }
                });
            ui.add_enabled(
                !o.saving && o.edit.is_none() && !o.vault.dirty(),
                btn(icons::CHECK, "CSV importieren", Tone::Primary),
            )
            .clicked()
        });
        if close {
            o.batch = None;
            return true;
        }
        if apply {
            let mut v = o.vault.clone();
            let result = (|| {
                let group = v.add_group(v.root(), "CSV")?;
                for mut row in o.batch.take().unwrap().rows {
                    row.group = group;
                    v.add(&row)?;
                }
                Ok::<_, Error>(group)
            })();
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
#[test]
fn import_formats() {
    let b=parse(b"type,name,login_username,login_password,login_uri,notes\nlogin,lab,user,abc,https://example.org,\"one,two\"\ncard,skip,,,,\n").unwrap();
    assert_eq!(b.skipped, 1);
    assert_eq!(b.rows[0].notes.as_str(), "one,two");
    let a =
        parse(b"Title,Username,Password,URL,Notes\nlab,user,abc,https://example.org,\"one,two\"\n")
            .unwrap();
    assert!(a.rows == b.rows);
    assert!(parse(b"title,password\nwrong\n").is_err());
}
