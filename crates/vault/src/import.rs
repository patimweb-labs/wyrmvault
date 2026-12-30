//! What other password managers and browsers export, read without a detour over
//! the disk. Nothing is dropped quietly: what has no place of its own becomes a
//! field, and what cannot come along is counted.
use crate::entries::Draft;
use crate::store::{Error, Result, Vault};
use crate::{Passkey, otp};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as URL;
use p256::SecretKey;
use p256::pkcs8::{DecodePrivateKey, EncodePrivateKey, LineEnding};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use uuid::Uuid;
use zeroize::Zeroizing;

const ROWS: usize = 10_000;
/// Of the file, and of what is in it if it is packed.
pub const LARGEST: u64 = 32 << 20;

#[derive(Default)]
pub struct Row {
    pub draft: Draft,
    folder: Vec<String>,
    /// Name, value, hidden.
    fields: Vec<(String, Zeroizing<String>, bool)>,
    urls: Vec<String>,
    passkeys: Vec<Passkey>,
}
pub struct Batch {
    /// Whose export it is.
    pub from: &'static str,
    pub rows: Vec<Row>,
    /// Empty ones and those in the bin.
    pub skipped: usize,
    /// Passkeys of a kind that cannot be read or used here.
    pub lost: usize,
}
impl Batch {
    fn new(from: &'static str) -> Self {
        Self {
            from,
            rows: vec![],
            skipped: 0,
            lost: 0,
        }
    }
    pub fn passkeys(&self) -> usize {
        self.rows.iter().map(|r| r.passkeys.len()).sum()
    }
    fn push(&mut self, mut r: Row) -> Result<()> {
        // The first real address is the one of the entry.
        r.urls.retain(|u| !u.trim().is_empty());
        if r.draft.url.is_empty() {
            let web = r
                .urls
                .iter()
                .position(|u| !u.contains("://") || u.starts_with("http"));
            if let Some(i) = web {
                r.draft.url = r.urls.remove(i)
            }
        }
        let d = &mut r.draft;
        let empty = d.user.is_empty()
            && d.password.is_empty()
            && d.url.is_empty()
            && d.notes.is_empty()
            && d.otp.is_empty()
            && r.fields.is_empty()
            && r.passkeys.is_empty();
        if d.title.trim().is_empty() {
            let host = crate::passkey::host(&d.url);
            d.title = host.unwrap_or_else(|| d.user.clone())
        }
        if empty || d.title.is_empty() {
            self.skipped += 1;
            return Ok(());
        }
        if self.rows.len() == ROWS {
            return Err(Error::TooMuch);
        }
        self.rows.push(r);
        Ok(())
    }
    fn done(self) -> Result<Self> {
        match self.rows.is_empty() {
            true => Err(Error::Foreign),
            false => Ok(self),
        }
    }
}
impl Row {
    fn field(&mut self, name: &str, value: &str, hidden: bool) {
        if !value.trim().is_empty() {
            let value = Zeroizing::new(value.to_owned());
            self.fields.push((name.trim().to_owned(), value, hidden))
        }
    }
    /// Keys that make no codes here are kept as they are.
    fn otp(&mut self, key: &str) {
        match otp::tidy(key, &self.draft.title) {
            Ok(k) if self.draft.otp.is_empty() => self.draft.otp = k,
            _ => self.field("TOTP", key, true),
        }
    }
    fn folder(&mut self, path: &str) {
        let parts = path.split(['/', '\\']).map(str::trim);
        self.folder = parts
            .filter(|p| !p.is_empty())
            .take(8)
            .map(Into::into)
            .collect()
    }
    /// Everything that is written in an object, such as a card or a person.
    fn all_of(&mut self, v: &Value, except: &[&str]) {
        for (k, v) in v.as_object().into_iter().flatten() {
            if !except.contains(&k.as_str()) {
                self.field(&label(k), &text(v), secret(k))
            }
        }
    }
}
/// `cardholderName` as `Cardholder name`.
fn label(key: &str) -> String {
    let mut s = String::new();
    for c in key.replace('_', " ").chars() {
        match c {
            _ if s.is_empty() => s.extend(c.to_uppercase()),
            _ if c.is_uppercase() => {
                s.push(' ');
                s.extend(c.to_lowercase())
            }
            _ => s.push(c),
        }
    }
    s
}
fn secret(name: &str) -> bool {
    let n = name.to_lowercase();
    [
        "pass", "pwd", "key", "secret", "pin", "cvv", "cvc", "code", "number", "ssn", "token",
    ]
    .iter()
    .any(|w| n.contains(w))
        && !["phone", "postal", "zip", "public"]
            .iter()
            .any(|w| n.contains(w))
}
fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(true) => "✓".into(),
        Value::Array(a) => a
            .iter()
            .map(text)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(o) => o
            .values()
            .map(text)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}
fn at<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], |a| a)
}

pub fn read(data: &[u8]) -> Result<Batch> {
    if data.len() as u64 > LARGEST {
        return Err(Error::TooMuch);
    }
    match data.starts_with(b"PK\x03\x04") {
        true => inside(&unpack(data)?),
        false => inside(data),
    }
}
/// 1Password and Proton Pass pack their file.
fn unpack(data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let mut zip =
        zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| Error::Unreadable)?;
    let names: Vec<_> = zip
        .file_names()
        .filter_map(|n| Some(n.ok()?.into_owned()))
        .collect();
    let end = |e: &str| names.iter().find(|n| n.ends_with(e));
    if names.iter().any(|n| n.ends_with(".pgp")) {
        return Err(Error::Sealed);
    }
    let name = ["export.data", "data.json", ".json", ".csv"]
        .iter()
        .find_map(|e| end(e));
    let file = zip
        .by_name(name.ok_or(Error::Foreign)?)
        .map_err(|_| Error::Unreadable)?;
    let mut out = Zeroizing::new(vec![]);
    file.take(LARGEST + 1)
        .read_to_end(&mut out)
        .map_err(|_| Error::Unreadable)?;
    match out.len() as u64 > LARGEST {
        true => Err(Error::TooMuch),
        false => Ok(out),
    }
}
fn inside(data: &[u8]) -> Result<Batch> {
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    match data.trim_ascii_start().first() {
        Some(b'{') => (),
        Some(_) => return table(data),
        None => return Err(Error::Unreadable),
    }
    let v: Value = serde_json::from_slice(data).map_err(|_| Error::Unreadable)?;
    if v["encrypted"] == true {
        return Err(Error::Sealed);
    }
    let first = &v["items"][0];
    match () {
        _ if v["accounts"].is_array() => one_password(&v),
        _ if v["vaults"].is_object() => proton(&v),
        _ if first["type"].is_u64() => bitwarden(&v),
        _ if first["fields"].is_array() => enpass(&v),
        _ => Err(Error::Foreign),
    }
}
fn bitwarden(v: &Value) -> Result<Batch> {
    let mut b = Batch::new("Bitwarden");
    let names: HashMap<_, _> = [&v["folders"], &v["collections"]]
        .into_iter()
        .flat_map(list)
        .map(|f| (at(f, "id"), at(f, "name")))
        .collect();
    for i in list(&v["items"]) {
        if i["deletedDate"].is_string() {
            b.skipped += 1;
            continue;
        }
        let mut r = Row::default();
        r.draft.title = at(i, "name").into();
        r.draft.notes = at(i, "notes").to_owned().into();
        r.draft.favourite = i["favorite"] == true;
        let shared = i["collectionIds"][0]
            .as_str()
            .or(i["collectionIds"].as_str());
        let folder = i["folderId"].as_str().or(shared);
        if let Some(name) = folder.and_then(|f| names.get(f)) {
            r.folder(name)
        }
        let l = &i["login"];
        r.draft.user = at(l, "username").into();
        r.draft.password = at(l, "password").to_owned().into();
        r.urls = list(&l["uris"])
            .iter()
            .map(|u| at(u, "uri").into())
            .collect();
        if !at(l, "totp").is_empty() {
            r.otp(at(l, "totp"))
        }
        for p in list(&l["fido2Credentials"]) {
            match bitwarden_passkey(p) {
                Some(p) => r.passkeys.push(p),
                None => b.lost += 1,
            }
        }
        for kind in [
            "card",
            "identity",
            "sshKey",
            "bankAccount",
            "driversLicense",
            "passport",
        ] {
            r.all_of(&i[kind], &[])
        }
        for f in list(&i["fields"]) {
            // 0 text, 1 hidden, 2 a tick, 3 only points to another one.
            r.field(at(f, "name"), &text(&f["value"]), f["type"] == 1)
        }
        for p in list(&i["passwordHistory"]) {
            let day = at(p, "lastUsedDate").get(..10).unwrap_or_default();
            r.field(&format!("Passwort bis {day}"), at(p, "password"), true)
        }
        b.push(r)?
    }
    b.done()
}
fn bitwarden_passkey(p: &Value) -> Option<Passkey> {
    let id = at(p, "credentialId");
    let id = match id.strip_prefix("b64.") {
        Some(b) => URL.decode(b.trim_end_matches('=')).ok()?,
        None => Uuid::parse_str(id).ok()?.as_bytes().to_vec(),
    };
    let der = Zeroizing::new(URL.decode(at(p, "keyValue").trim_end_matches('=')).ok()?);
    // Anything but P-256 ends here.
    let key = SecretKey::from_pkcs8_der(&der).ok()?;
    let site = at(p, "rpId");
    (!site.is_empty()).then_some(())?;
    Some(Passkey {
        site: site.into(),
        user: at(p, "userName").into(),
        id: URL.encode(id),
        handle: at(p, "userHandle").trim_end_matches('=').into(),
        key: key.to_pkcs8_pem(LineEnding::LF).ok()?.to_string().into(),
    })
}
fn one_password(v: &Value) -> Result<Batch> {
    let mut b = Batch::new("1Password");
    for vault in list(&v["accounts"]).iter().flat_map(|a| list(&a["vaults"])) {
        for i in list(&vault["items"]) {
            let (o, d) = (&i["overview"], &i["details"]);
            let mut r = Row::default();
            r.draft.title = at(o, "title").into();
            r.draft.notes = at(d, "notesPlain").to_owned().into();
            r.draft.favourite = i["favIndex"].as_u64().is_some_and(|n| n > 0);
            r.folder(at(&vault["attrs"], "name"));
            r.urls = vec![at(o, "url").into()];
            let more = list(&o["urls"]).iter().map(|u| at(u, "url"));
            r.urls
                .extend(more.filter(|u| *u != at(o, "url")).map(Into::into));
            r.draft.password = at(d, "password").to_owned().into();
            for f in list(&d["loginFields"]) {
                match at(f, "designation") {
                    "username" => r.draft.user = at(f, "value").into(),
                    "password" => r.draft.password = at(f, "value").to_owned().into(),
                    _ => r.field(at(f, "name"), &text(&f["value"]), at(f, "fieldType") == "P"),
                }
            }
            for s in list(&d["sections"]) {
                for f in list(&s["fields"]) {
                    let Some((kind, value)) = f["value"].as_object().and_then(|o| o.iter().next())
                    else {
                        continue;
                    };
                    match kind.as_str() {
                        "totp" => r.otp(&text(value)),
                        "date" => r.field(at(f, "title"), &day(value), false),
                        // Lies there without what it takes to use it.
                        "passkey" => b.lost += 1,
                        "url" => r.urls.push(text(value)),
                        _ => {
                            let hide = ["concealed", "creditCardNumber", "sshKey"];
                            r.field(at(f, "title"), &text(value), hide.contains(&kind.as_str()))
                        }
                    }
                }
            }
            b.push(r)?
        }
    }
    b.done()
}
fn day(v: &Value) -> String {
    let t = v
        .as_i64()
        .and_then(|s| chrono::DateTime::from_timestamp(s, 0));
    t.map(|t| t.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}
fn proton(v: &Value) -> Result<Batch> {
    let mut b = Batch::new("Proton Pass");
    for vault in v["vaults"].as_object().into_iter().flat_map(|o| o.values()) {
        for i in list(&vault["items"]) {
            if i["state"] == 2 {
                b.skipped += 1;
                continue;
            }
            let (d, c) = (&i["data"], &i["data"]["content"]);
            let mut r = Row::default();
            r.draft.title = at(&d["metadata"], "name").into();
            r.draft.notes = at(&d["metadata"], "note").to_owned().into();
            r.draft.favourite = i["pinned"] == true;
            r.folder(at(vault, "name"));
            r.urls = list(&c["urls"]).iter().map(text).collect();
            let (user, mail) = (at(c, "itemUsername"), at(c, "itemEmail"));
            r.draft.user = if user.is_empty() { mail } else { user }.into();
            if !user.is_empty() {
                r.field("E-Mail", mail, false)
            }
            r.field("E-Mail", at(i, "aliasEmail"), false);
            r.draft.password = at(c, "password").to_owned().into();
            if !at(c, "totpUri").is_empty() {
                r.otp(at(c, "totpUri"))
            }
            b.lost += list(&c["passkeys"]).len();
            let own = [
                "urls",
                "itemUsername",
                "itemEmail",
                "password",
                "totpUri",
                "passkeys",
                "sections",
            ];
            r.all_of(c, &own);
            let parts = list(&c["sections"])
                .iter()
                .flat_map(|s| list(&s["sectionFields"]));
            for f in list(&d["extraFields"]).iter().chain(parts) {
                match at(f, "type") {
                    "totp" => r.otp(at(&f["data"], "totpUri")),
                    kind => r.field(at(f, "fieldName"), &text(&f["data"]), kind == "hidden"),
                }
            }
            b.push(r)?
        }
    }
    b.done()
}
fn enpass(v: &Value) -> Result<Batch> {
    let mut b = Batch::new("Enpass");
    let names: HashMap<_, _> = list(&v["folders"])
        .iter()
        .map(|f| (at(f, "uuid"), f))
        .collect();
    for i in list(&v["items"]) {
        let on = |k: &str| i[k] == true || i[k].as_i64().is_some_and(|n| n > 0);
        if on("trashed") {
            b.skipped += 1;
            continue;
        }
        let mut r = Row::default();
        r.draft.title = at(i, "title").into();
        r.draft.notes = at(i, "note").to_owned().into();
        r.draft.favourite = on("favorite");
        let mut next = i["folders"][0].as_str().and_then(|f| names.get(f));
        // Never more than eight, so a circle ends too.
        while let (Some(f), true) = (next, r.folder.len() < 8) {
            r.folder.insert(0, at(f, "title").into());
            next = names.get(at(f, "parent_uuid"));
        }
        let mut mail = "";
        for f in list(&i["fields"]) {
            let value = at(f, "value");
            if value.is_empty() || f["deleted"] == 1 || f["deleted"] == true {
                continue;
            }
            match at(f, "type") {
                "username" if r.draft.user.is_empty() => r.draft.user = value.into(),
                "email" if mail.is_empty() => mail = value,
                "password" if r.draft.password.is_empty() => {
                    r.draft.password = value.to_owned().into()
                }
                "totp" => r.otp(value),
                "url" => r.urls.push(value.into()),
                _ => r.field(
                    at(f, "label"),
                    value,
                    f["sensitive"] == 1 || f["sensitive"] == true,
                ),
            }
        }
        match r.draft.user.is_empty() {
            true => r.draft.user = mail.into(),
            false => r.field("E-Mail", mail, false),
        }
        b.push(r)?
    }
    b.done()
}
/// Browsers and nearly everybody else. Only the names of the columns differ.
fn table(data: &[u8]) -> Result<Batch> {
    const TITLE: &[&str] = &["name", "title", "account_name"];
    const USER: &[&str] = &[
        "username",
        "login_username",
        "login",
        "user name",
        "user",
        "email",
    ];
    const PASS: &[&str] = &["password", "login_password", "pwd"];
    const LINK: &[&str] = &[
        "url",
        "login_uri",
        "website",
        "web site",
        "urls",
        "hostname",
    ];
    const NOTES: &[&str] = &["notes", "note", "notesplain", "extra"];
    const CODES: &[&str] = &[
        "login_totp",
        "totp",
        "otp",
        "otpauth",
        "otpsecret",
        "otpurl",
        "one-time password",
    ];
    const FOLDER: &[&str] = &["folder", "group", "grouping", "category", "collections"];
    const STAR: &[&str] = &["favorite", "favourite", "fav"];
    /// Of no use to anybody here.
    const NOTHING: &[&str] = &[
        "type",
        "reprompt",
        "guid",
        "uuid",
        "httprealm",
        "formactionorigin",
        "timecreated",
        "timelastused",
        "timepasswordchanged",
        "created",
        "modified",
        "last modified",
        "icon",
        "archived",
        "createtime",
        "modifytime",
        "vault",
        "matchurl",
    ];
    let line = data.split(|b| *b == b'\n').next().unwrap_or_default();
    let split = if line.contains(&b';') && !line.contains(&b',') {
        b';'
    } else {
        b','
    };
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(split)
        .flexible(true)
        .from_reader(data);
    let heads = reader.headers().map_err(|_| Error::Unreadable)?.clone();
    let heads: Vec<_> = heads.iter().map(|s| s.trim().to_lowercase()).collect();
    let has = |names: &[&str]| heads.iter().any(|h| names.contains(&h.as_str()));
    if heads.len() > 100 || !(has(PASS) || has(TITLE) && has(NOTES)) {
        return Err(Error::Foreign);
    }
    let mut b = Batch::new("CSV");
    for rec in reader.records() {
        let rec = rec.map_err(|_| Error::Unreadable)?;
        let (mut r, mut used) = (Row::default(), vec![]);
        let mut take = |names: &[&str]| {
            // In the order of the names, the first that says something.
            let all = names
                .iter()
                .filter_map(|n| heads.iter().position(|h| h == n));
            let i = all
                .into_iter()
                .find(|i| rec.get(*i).is_some_and(|v| !v.trim().is_empty()));
            used.extend(i);
            i.and_then(|i| rec.get(i)).unwrap_or_default()
        };
        r.draft.title = take(TITLE).into();
        r.draft.user = take(USER).into();
        r.draft.password = take(PASS).to_owned().into();
        r.draft.notes = take(NOTES).to_owned().into();
        r.draft.favourite = matches!(take(STAR).to_lowercase().as_str(), "1" | "true" | "yes");
        r.urls = take(LINK).lines().map(Into::into).collect();
        let folder = take(FOLDER);
        r.folder(
            folder
                .strip_prefix("Root/")
                .unwrap_or(folder.trim_matches('/')),
        );
        let code = take(CODES);
        if !code.is_empty() {
            r.otp(code)
        }
        // LastPass marks notes like that, Firefox its own account.
        r.urls.retain(|u| u != "http://sn" && u != "http://group");
        if r.urls.iter().any(|u| u == "chrome://FirefoxAccounts") {
            b.skipped += 1;
            continue;
        }
        for (i, h) in heads.iter().enumerate() {
            let value = rec.get(i).unwrap_or_default();
            if used.contains(&i) || NOTHING.contains(&h.as_str()) || STAR.contains(&h.as_str()) {
                continue;
            }
            match (h.as_str(), serde_json::from_str(value)) {
                ("additional_urls", Ok(v)) => r.urls.extend(list(&v).iter().map(text)),
                ("custom_fields", Ok(v)) => {
                    for f in list(&v) {
                        r.field(
                            at(f, "label"),
                            &text(&f["value"]),
                            at(f, "type") == "hidden",
                        )
                    }
                }
                _ => r.field(&label(h), value, secret(h)),
            }
        }
        b.push(r)?
    }
    b.done()
}
impl Vault {
    /// Into a group of its own, so that it can be looked at and undone.
    pub fn take_in(&mut self, b: Batch) -> Result<Uuid> {
        let top = self.add_group(self.root(), b.from)?;
        let mut groups: HashMap<Vec<String>, Uuid> = HashMap::from([(vec![], top)]);
        for mut r in b.rows {
            let mut group = top;
            for n in 1..=r.folder.len() {
                let path = &r.folder[..n];
                group = match groups.get(path) {
                    Some(g) => *g,
                    None => {
                        let g = self.add_group(group, &path[n - 1])?;
                        groups.insert(path.to_vec(), g);
                        g
                    }
                };
            }
            r.draft.group = group;
            let id = self.add(&r.draft)?;
            for (i, u) in r.urls.iter().enumerate() {
                let name = match i {
                    0 => crate::passkey::URLS.to_owned(),
                    n => format!("{}_{n}", crate::passkey::URLS),
                };
                self.set_field(id, &name, u, false)?
            }
            for (name, value, hidden) in &r.fields {
                self.set_field(id, name, value, *hidden)?
            }
            for (i, p) in r.passkeys.iter().enumerate() {
                let entry = match i {
                    0 => id,
                    // One entry has one passkey.
                    _ => self.add(&Draft {
                        title: format!("{} {}", r.draft.title, i + 1),
                        user: p.user.clone(),
                        url: r.draft.url.clone(),
                        group,
                        ..Default::default()
                    })?,
                };
                self.add_passkey(Some(entry), p)?;
            }
        }
        Ok(top)
    }
}
