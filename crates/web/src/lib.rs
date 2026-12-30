//! The same vault as in the app, callable from the page. It lives in a worker
//! of its own: ending that is what locking means here.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use wasm_bindgen::prelude::*;
use wyrmvault_core::generator::{self, Letters};
use wyrmvault_core::{Draft, Error, Extra, Key, Strength, Uuid, Vault, import, otp, passkey, when};
use wyrmvault_sync::{Account, Common, Link, name_of, number};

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
    shared: bool,
}
/// A folder that others have too.
#[derive(Serialize)]
struct Folder {
    group: String,
    name: String,
    id: String,
    token: String,
    etag: Option<String>,
}
#[derive(Serialize)]
struct Ticket {
    url: String,
    id: String,
    token: String,
    cover: Vec<u8>,
}
#[derive(Serialize)]
struct Offer {
    from: String,
    name: String,
    code: String,
}
#[derive(Serialize)]
struct Group {
    id: String,
    name: String,
    depth: usize,
    bin: bool,
    /// Shared itself, or whether it could be.
    shared: bool,
    may_share: bool,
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
/// Where the offer behind a ticket lies.
#[wasm_bindgen]
pub fn ticket(url: &str) -> Answer<String> {
    let l = Link::from_ticket(url)?;
    Ok(json(&Where {
        server: l.server().into(),
        id: l.id(),
        token: l.token().to_string(),
    }))
}
#[wasm_bindgen]
pub fn offer(url: &str, cover: &[u8]) -> Answer<String> {
    let o = Link::from_ticket(url)?.open_offer(cover)?;
    Ok(json(&Offer {
        from: o.from,
        name: o.name,
        code: o.code.to_string(),
    }))
}
/// 0 to 4. New master passwords need 3.
#[wasm_bindgen]
pub fn score(password: &str) -> u8 {
    generator::score(password)
}
/// Somebody with name and master password.
#[wasm_bindgen]
pub struct Login(Account);
#[wasm_bindgen]
impl Login {
    #[wasm_bindgen(constructor)]
    pub fn new(name: &str, password: &str) -> Answer<Login> {
        Ok(Self(Account::new(name, password)?))
    }
    pub fn pass(&self) -> String {
        self.0.pass().to_string()
    }
    /// The code of the vault, out of what the server keeps for this account.
    pub fn code(&self, server: &str, wrapped: &str) -> Answer<String> {
        Ok(self.0.link(server, wrapped)?.code().to_string())
    }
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
fn wanted(wish: &str, origin: &str) -> Answer<(passkey::Wish, String)> {
    let w: passkey::Wish = serde_json::from_str(wish)?;
    let site = w
        .site(origin)
        .filter(|_| w.fine() && origin.starts_with("https://"));
    Ok((w, site.ok_or(Error::Library)?))
}
#[wasm_bindgen]
pub struct Web {
    link: Link,
    vault: Vault,
    /// The last state that is on the server, and its name there.
    base: Vault,
    etag: String,
    /// What the others have, by the id of the folder.
    commons: HashMap<String, Common>,
    /// Counts as soon as the server has it.
    next: Option<(String, Vault, Vault)>,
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
            commons: HashMap::new(),
            next: None,
        })
    }
    /// An empty vault for a new account. The server does not know it yet.
    pub fn fresh(server: &str, login: &Login, title: &str, password: &str) -> Answer<Web> {
        let link = Link::new(server)?;
        // The page cannot measure the device. This is the least any vault gets.
        let strength = Strength {
            memory: 256 << 20,
            rounds: 4,
        };
        let mut vault = Vault::blank(Key::from_parts(password, None), title.trim(), strength);
        vault.set_link(Some(&link.code()))?;
        vault.set_account(Some(&login.0.record(&link)?))?;
        Ok(Self {
            link,
            base: vault.clone(),
            vault,
            etag: "\"0-\"".into(),
            commons: HashMap::new(),
            next: None,
        })
    }
    pub fn code(&self) -> String {
        self.link.code().to_string()
    }
    /// Goes along with every version.
    pub fn record(&self) -> Option<String> {
        self.vault.account().map(Into::into)
    }
    /// Reaches the server with the next version, vault and account at once.
    pub fn set_password(&mut self, old: &str, new: &str) -> Answer<Login> {
        if !self.vault.is_password(old) {
            return Err(Error::Password.into());
        }
        let name = self.vault.account().and_then(name_of).ok_or(Error::Name)?;
        let login = Login::new(&name, new)?;
        let record = login.0.record(&self.link)?;
        self.vault.set_password(new)?;
        self.vault.set_account(Some(&record))?;
        Ok(login)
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
            shared: self.vault.folder_of(i.group).is_some(),
        });
        let groups = self.vault.groups().into_iter().map(|g| Group {
            id: g.id.to_string(),
            name: g.name,
            depth: g.depth,
            bin: g.bin,
            shared: self.vault.folder_of(g.id) == Some(g.id),
            may_share: self.vault.may_share(g.id),
        });
        json(&All {
            name: self.vault.name(),
            root: self.vault.root().to_string(),
            groups: groups.collect(),
            items: items.collect(),
            pending: !self.vault.equals(&self.base),
        })
    }
    fn folder(&self, id: &str) -> Result<(Uuid, Link), Error> {
        let all = self.vault.folders().into_iter();
        let mut all = all.filter_map(|f| Some((f.group, Link::parse(&f.link).ok()?)));
        all.find(|f| f.1.id() == id).ok_or(Error::Gone)
    }
    pub fn folders(&self) -> String {
        let all = self.vault.folders().into_iter().filter_map(|f| {
            let l = Link::parse(&f.link).ok()?;
            Some(Folder {
                group: f.group.to_string(),
                name: f.name,
                token: l.token().to_string(),
                etag: self.commons.get(&l.id()).map(|c| c.etag.clone()),
                id: l.id(),
            })
        });
        json(&all.collect::<Vec<_>>())
    }
    /// Without `group` a new folder. Returns its id on the server, which does
    /// not know it yet.
    pub fn share(&mut self, group: Option<String>, name: &str) -> Answer<String> {
        let group = match group {
            Some(g) => id(&g)?,
            None => self.vault.add_group(self.vault.root(), name.trim())?,
        };
        let l = Link::new(self.link.server())?;
        self.vault.share(group, &l.code())?;
        self.commons.insert(l.id(), Common::new(&l, name));
        Ok(l.id())
    }
    pub fn join(&mut self, name: &str, code: &str) -> Answer<String> {
        let l = Link::parse(code)?;
        self.vault.join(name, code)?;
        Ok(l.id())
    }
    /// It is an ordinary folder again.
    /// With `whole` it also goes away if nothing is in it.
    pub fn unshare(&mut self, folder: &str, whole: bool) -> Answer<()> {
        let (group, _) = self.folder(folder)?;
        self.commons.remove(folder);
        self.vault.unshare(group)?;
        if whole {
            self.vault.delete_group(group)?;
        }
        Ok(())
    }
    /// What the server has of a folder.
    pub fn folder_state(&mut self, folder: &str, cover: &[u8], etag: &str) -> Answer<()> {
        let (_, l) = self.folder(folder)?;
        let c = Common::read(&l, etag, &l.open(number(etag)?, cover)?)?;
        self.commons.insert(folder.into(), c);
        Ok(())
    }
    /// Brings a folder up to date. Returns what the server has to take first.
    pub fn trade(&mut self, folder: &str) -> Answer<Option<Vec<u8>>> {
        let (group, l) = self.folder(folder)?;
        let c = self.commons.get(folder).ok_or(Error::Gone)?;
        let (mine, news) = c.trade(&self.vault, group)?;
        let Some(news) = news else {
            self.vault = mine;
            return Ok(None);
        };
        let cover = l.seal(number(&c.etag)? + 1, &news.to_bytes()?)?;
        self.next = Some((folder.into(), mine, news));
        Ok(Some(cover))
    }
    /// The server has taken it.
    pub fn traded(&mut self, etag: &str) {
        if let Some((folder, mine, vault)) = self.next.take() {
            let etag = etag.into();
            self.commons.insert(folder, Common { etag, vault });
            self.vault = mine
        }
    }
    /// For one more person.
    pub fn ticket(&self, folder: &str) -> Answer<String> {
        let (group, l) = self.folder(folder)?;
        let name = self.vault.groups().into_iter().find(|g| g.id == group);
        let name = name.map(|g| g.name).unwrap_or_default();
        let from = self.vault.account().and_then(name_of);
        let t = Link::new(l.server())?;
        Ok(json(&Ticket {
            cover: t.seal_offer(&from.unwrap_or_default(), &name, &l)?,
            url: t.ticket().to_string(),
            id: t.id(),
            token: t.token().to_string(),
        }))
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
    /// The entries that fit to a page, best first.
    pub fn logins(&self, origin: &str) -> String {
        let all = self.vault.logins(origin).into_iter();
        json(&all.map(|i| i.id.to_string()).collect::<Vec<_>>())
    }
    /// For which site a page wants a passkey, whether there is one already, and
    /// which entries fit.
    pub fn passkeys(&self, wish: &str, origin: &str) -> Answer<String> {
        let (w, site) = wanted(wish, origin)?;
        let (known, all) = self.vault.fitting(&w, &site);
        let all = all.iter().map(|i| i.id.to_string());
        Ok(json(&(site, known, all.collect::<Vec<_>>())))
    }
    /// Has to reach the server before the page gets the answer.
    pub fn make_passkey(
        &mut self,
        wish: &str,
        origin: &str,
        entry: Option<String>,
    ) -> Answer<String> {
        let (w, _) = wanted(wish, origin)?;
        let (p, proof) = passkey::make(&w, origin)?;
        let entry = entry.map(|e| id(&e)).transpose()?;
        self.vault.add_passkey(entry, &p)?;
        Ok(json(&proof))
    }
    pub fn use_passkey(&self, wish: &str, origin: &str, entry: &str) -> Answer<String> {
        let (w, _) = wanted(wish, origin)?;
        let p = self.vault.passkey(id(entry)?).ok_or(Error::Gone)?;
        Ok(json(&passkey::sign(&w, origin, &p)?))
    }
    /// What an export of another program would bring.
    pub fn look(&self, data: &[u8]) -> Answer<String> {
        let b = import::read(data)?;
        Ok(json(&(
            b.from,
            b.rows.len(),
            b.skipped,
            b.passkeys(),
            b.lost,
        )))
    }
    /// Returns the new group.
    pub fn take_in(&mut self, data: &[u8]) -> Answer<String> {
        let mut new = self.vault.clone();
        let group = new.take_in(import::read(data)?)?;
        self.vault = new;
        Ok(group.to_string())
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
