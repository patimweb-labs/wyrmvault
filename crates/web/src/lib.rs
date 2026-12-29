//! The same vault as in the app, callable from the page. It lives in a worker
//! of its own: ending that is what locking means here.
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;
use wyrmvault_core::generator::{self, Letters};
use wyrmvault_core::{Draft, Error, Extra, Key, Uuid, Vault, otp, when};
use wyrmvault_sync::{Link, number};

#[global_allocator]
static WIPING: wyrmvault_core::Wiping = wyrmvault_core::Wiping;

type Answer<T> = Result<T, JsError>;
fn json(v: &impl Serialize) -> String {
    serde_json::to_string(v).unwrap_or_default()
}
fn id(s: &str) -> Result<Uuid, Error> {
    Uuid::parse_str(s).map_err(|_| Error::Gone)
}
#[derive(Serialize)]
struct Where {
    server: String,
    id: String,
    token: String,
}
#[derive(Serialize)]
struct Line {
    id: String,
    group: String,
    title: String,
    user: String,
    url: String,
    favourite: bool,
    binned: bool,
}
#[derive(Serialize)]
struct Group {
    id: String,
    name: String,
    depth: usize,
    bin: bool,
}
#[derive(Serialize)]
struct All {
    name: String,
    root: String,
    groups: Vec<Group>,
    items: Vec<Line>,
    /// Something here is not on the server yet.
    pending: bool,
}
#[derive(Serialize, Deserialize)]
struct Form {
    title: String,
    user: String,
    password: String,
    url: String,
    notes: String,
    otp: String,
    favourite: bool,
    group: String,
}
#[derive(Serialize)]
struct Field {
    name: String,
    value: String,
    hidden: bool,
}
#[derive(Serialize)]
struct One {
    #[serde(flatten)]
    form: Form,
    fields: Vec<Field>,
    files: Vec<(String, usize)>,
    earlier: Vec<(String, String)>,
}

/// What a code says, without opening anything.
#[wasm_bindgen]
pub fn code(code: &str) -> Answer<String> {
    let l = Link::parse(code)?;
    Ok(json(&Where {
        server: l.server().into(),
        id: l.id(),
        token: l.token().to_string(),
    }))
}
#[wasm_bindgen]
pub fn letters(length: usize, signs: bool) -> String {
    let l = Letters {
        length,
        signs,
        ..Default::default()
    };
    generator::letters(&l).to_string()
}
#[wasm_bindgen]
pub fn phrase(words: usize) -> String {
    generator::phrase(words, "-").to_string()
}
/// Digits, seconds left, seconds in all.
#[wasm_bindgen]
pub fn otp_code(link: &str, unix: f64) -> String {
    match otp::code(link, unix as u64) {
        Some(c) => json(&(c.digits.to_string(), c.left, c.period)),
        None => "null".into(),
    }
}
#[wasm_bindgen]
pub struct Web {
    link: Link,
    vault: Vault,
    /// The last state that is on the server, and its name there.
    base: Vault,
    etag: String,
}
#[wasm_bindgen]
impl Web {
    #[wasm_bindgen(constructor)]
    pub fn new(
        code: &str,
        password: &str,
        key_file: Option<Vec<u8>>,
        cover: &[u8],
        etag: &str,
    ) -> Answer<Web> {
        let link = Link::parse(code)?;
        let data = link.open(number(etag)?, cover)?;
        let vault = Vault::from_bytes(&data, Key::from_parts(password, key_file))?;
        Ok(Self {
            link,
            base: vault.clone(),
            vault,
            etag: etag.into(),
        })
    }
    pub fn etag(&self) -> String {
        self.etag.clone()
    }
    pub fn all(&self) -> String {
        let items = self.vault.items().into_iter().map(|i| Line {
            id: i.id.to_string(),
            group: i.group.to_string(),
            title: i.title,
            user: i.user,
            url: i.url,
            favourite: i.favourite,
            binned: i.binned,
        });
        let groups = self.vault.groups().into_iter().map(|g| Group {
            id: g.id.to_string(),
            name: g.name,
            depth: g.depth,
            bin: g.bin,
        });
        json(&All {
            name: self.vault.name(),
            root: self.vault.root().to_string(),
            groups: groups.collect(),
            items: items.collect(),
            pending: !self.vault.equals(&self.base),
        })
    }
    pub fn one(&self, entry: &str) -> Answer<String> {
        let entry = id(entry)?;
        let d = self.vault.draft(entry)?;
        let (mut fields, mut files) = (vec![], vec![]);
        for e in self.vault.extras(entry)? {
            match e {
                Extra::Field {
                    name,
                    hidden,
                    value,
                } => fields.push(Field {
                    name,
                    hidden,
                    value: value.to_string(),
                }),
                Extra::File { name, size } => files.push((name, size)),
            }
        }
        let earlier = self.vault.earlier(entry)?.into_iter();
        Ok(json(&One {
            form: Form {
                title: d.title,
                user: d.user,
                password: d.password.to_string(),
                url: d.url,
                notes: d.notes.to_string(),
                otp: d.otp.to_string(),
                favourite: d.favourite,
                group: d.group.to_string(),
            },
            fields,
            files,
            earlier: earlier
                .map(|(w, p)| (w.map(when).unwrap_or_default(), p.to_string()))
                .collect(),
        }))
    }
    pub fn file(&self, entry: &str, name: &str) -> Answer<Vec<u8>> {
        Ok(self.vault.attachment(id(entry)?, name)?)
    }
    /// Without `entry` a new one. Returns which one it is.
    pub fn save(&mut self, entry: Option<String>, form: &str) -> Answer<String> {
        let f: Form = serde_json::from_str(form)?;
        let d = Draft {
            otp: otp::tidy(&f.otp, &f.title)?,
            title: f.title,
            user: f.user,
            password: f.password.into(),
            url: f.url,
            notes: f.notes.into(),
            favourite: f.favourite,
            group: id(&f.group)?,
        };
        Ok(match entry {
            Some(e) => {
                self.vault.change(id(&e)?, &d)?;
                e
            }
            None => self.vault.add(&d)?.to_string(),
        })
    }
    /// Into the bin, and from there for good.
    pub fn delete(&mut self, entry: &str) -> Answer<bool> {
        Ok(self.vault.delete(id(entry)?)?)
    }
    /// For the server, as the version after the one that is known.
    pub fn cover(&self) -> Answer<Vec<u8>> {
        Ok(self
            .link
            .seal(number(&self.etag)? + 1, &self.vault.to_bytes()?)?)
    }
    /// The server has it. Nothing was changed since `cover`.
    pub fn stored(&mut self, etag: &str) {
        self.etag = etag.into();
        self.base = self.vault.clone();
    }
    /// Another device was faster. Returns how many entries both had changed.
    pub fn receive(&mut self, cover: &[u8], etag: &str) -> Answer<usize> {
        let n = number(etag)?;
        let data = self.link.open(n, cover)?;
        let theirs = match self.vault.sibling(&data, None) {
            Err(Error::Password) => return Err(Error::OtherKey.into()),
            r => r?,
        };
        let back = n <= number(&self.etag)?;
        let twice = match (back, self.vault.equals(&self.base)) {
            // The server lost something, perhaps after a restored backup.
            (true, _) => self.vault.absorb(&theirs, Some(&theirs))?,
            (_, true) => {
                self.vault.adopt(&theirs)?;
                0
            }
            _ => self.vault.absorb(&theirs, Some(&self.base))?,
        };
        (self.base, self.etag) = (theirs, etag.into());
        Ok(twice)
    }
}
