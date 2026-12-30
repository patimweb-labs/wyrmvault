//! Looks at files before the library does, and finds out whether it would lose
//! something when it writes them.
use crate::store::{Error, Result};
use keepass::config::{DatabaseConfig, KdfConfig};
use keepass::db::EntryRef;
use keepass::{Database, DatabaseKey};
use roxmltree::{Document, Node};

/// Vaults hold passwords, not films.
pub const LARGEST: u64 = 256 << 20;
const MOST_MEMORY: u64 = 2 << 30;
/// Memory times rounds. Far beyond what KeePassXC suggests for five seconds.
const MOST_WORK: u64 = 256 << 30;
const MOST_ROUNDS: u64 = 2_000_000_000;

/// Reads only the outer header, which anybody may have written: how much work
/// it asks for must be known before doing it.
pub fn header(data: &[u8]) -> Result<()> {
    if data.len() < 12 || data[..4] != [0x03, 0xd9, 0xa2, 0x9a] {
        return Err(Error::NoVault);
    }
    let major = u16::from_le_bytes([data[10], data[11]]);
    let (mut at, wide) = (12, major >= 4);
    let step = if wide { 5 } else { 3 };
    loop {
        let head = data.get(at..at + step).ok_or(Error::Damaged)?;
        let len = match wide {
            true => u32::from_le_bytes(head[1..5].try_into().unwrap()) as usize,
            false => u16::from_le_bytes([head[1], head[2]]) as usize,
        };
        let from = at + step;
        let end = from.checked_add(len).ok_or(Error::Damaged)?;
        let body = data.get(from..end).ok_or(Error::Damaged)?;
        match head[0] {
            0 => return Ok(()),
            // Rounds of AES in the old format.
            6 if !wide => bounded(number(body)?, MOST_ROUNDS)?,
            11 if wide => work(body)?,
            _ => (),
        }
        at = end;
    }
}
fn bounded(n: u64, most: u64) -> Result<()> {
    if n > most {
        Err(Error::TooMuch)
    } else {
        Ok(())
    }
}
fn number(b: &[u8]) -> Result<u64> {
    match b.len() {
        4 => Ok(u32::from_le_bytes(b.try_into().unwrap()) as u64),
        8 => Ok(u64::from_le_bytes(b.try_into().unwrap())),
        _ => Err(Error::Damaged),
    }
}
/// The parameters of the key derivation, a list of named values.
fn work(b: &[u8]) -> Result<()> {
    let mut at = 2usize;
    let (mut memory, mut rounds) = (1, 1);
    let mut take = |n: usize| -> Result<&[u8]> {
        let end = at.checked_add(n).ok_or(Error::Damaged)?;
        let part = b.get(at..end).ok_or(Error::Damaged)?;
        at = end;
        Ok(part)
    };
    loop {
        if take(1)?[0] == 0 {
            break;
        }
        let n = number(take(4)?)? as usize;
        let name = take(n)?.to_vec();
        let n = number(take(4)?)? as usize;
        let value = take(n)?;
        match &name[..] {
            b"M" => memory = number(value)?,
            b"I" => rounds = number(value)?,
            b"R" => bounded(number(value)?, MOST_ROUNDS)?,
            b"P" => bounded(number(value)?, 64)?,
            _ => (),
        }
    }
    bounded(memory, MOST_MEMORY)?;
    bounded(memory.checked_mul(rounds).ok_or(Error::TooMuch)?, MOST_WORK)
}
fn trial_key() -> DatabaseKey {
    DatabaseKey::new().with_password("x")
}
/// Writes everything and reads it again, and says whether it is still the same.
pub fn trial(db: &Database) -> Result<(Vec<u8>, bool)> {
    let mut copy = db.clone();
    let _ = copy.upgrade();
    // Only read again right away, so it needs no protection.
    copy.config.kdf_config = KdfConfig::Aes { rounds: 1 };
    let mut out = vec![];
    copy.save(&mut out, trial_key())
        .map_err(|_| Error::Library)?;
    let again = Database::parse(&out, trial_key()).map_err(|_| Error::Library)?;
    let whole = same(&again, &copy);
    Ok((out, whole))
}
/// Names of everything that would be missing after saving. No values: these
/// names are shown and may end up in a screenshot.
pub fn losses(xml: &[u8], db: &Database) -> Result<Vec<String>> {
    let (out, whole) = trial(db)?;
    let written = Database::get_xml(&mut &out[..], trial_key()).map_err(|_| Error::Library)?;
    let mut lost = vec![];
    if !whole {
        lost.push("KeePassFile".to_owned())
    }
    let read =
        |b: &[u8]| -> Result<String> { String::from_utf8(b.to_vec()).map_err(|_| Error::Damaged) };
    let (a, b) = (read(xml)?, read(&written)?);
    let parse = |s: &str| -> Result<Part> {
        let d = Document::parse(s).map_err(|_| Error::Damaged)?;
        Ok(part(d.root_element()))
    };
    compare(&parse(&a)?, &parse(&b)?, "", &mut lost);
    lost.sort();
    lost.dedup();
    Ok(lost)
}
/// Everything that is in a file. The library also compares its own numbering,
/// which changes when something is removed.
pub fn same(a: &Database, b: &Database) -> bool {
    let counts = |d: &Database| {
        (
            d.num_entries(),
            d.num_groups(),
            d.num_attachments(),
            d.num_custom_icons(),
        )
    };
    a.config == b.config
        && a.meta == b.meta
        && counts(a) == counts(b)
        && a.root().id() == b.root().id()
        && a.iter_all_groups().all(|g| {
            b.group(g.id()).is_some_and(|h| {
                let all = |x: &keepass::db::GroupRef| {
                    let (groups, entries) = (x.group_ids(), x.entry_ids());
                    (groups.collect::<Vec<_>>(), entries.collect::<Vec<_>>())
                };
                all(&g) == all(&h)
                    && (&g.name, &g.notes, &g.tags, &g.times)
                        == (&h.name, &h.notes, &h.tags, &h.times)
                    && (&g.custom_data, g.is_expanded, g.icon())
                        == (&h.custom_data, h.is_expanded, h.icon())
                    && (&g.default_autotype_sequence, g.enable_autotype)
                        == (&h.default_autotype_sequence, h.enable_autotype)
                    && g.enable_searching == h.enable_searching
            })
        })
        && a.iter_all_entries().all(|e| {
            let old = |x: &EntryRef| x.history.as_ref().map_or(0, |h| h.get_entries().len());
            b.entry(e.id()).is_some_and(|f| {
                alike(&e, &f)
                    && old(&e) == old(&f)
                    && (0..old(&e)).all(|i| match (e.historical(i), f.historical(i)) {
                        (Some(x), Some(y)) => alike(&x, &y),
                        _ => false,
                    })
            })
        })
        && a.iter_all_custom_icons().all(|i| {
            b.custom_icon(i.id())
                .is_some_and(|j| (&i.name, &i.data) == (&j.name, &j.data))
        })
}
fn alike(a: &EntryRef, b: &EntryRef) -> bool {
    a.id() == b.id() && a.times == b.times && content(a, b) && a.custom_data == b.custom_data
}
/// What somebody wrote into an entry, wherever and whenever that was. Notes about
/// what was exchanged in a shared folder are not by anybody.
pub fn content(a: &EntryRef, b: &EntryRef) -> bool {
    let custom = |e: &EntryRef| {
        let all = e.custom_data.iter();
        let mut all: Vec<_> = all
            .filter(|c| !c.0.starts_with(crate::share::MARK))
            .map(|(n, c)| (n.clone(), c.clone()))
            .collect();
        all.sort_by(|x, y| x.0.cmp(&y.0));
        all
    };
    let files = |e: &EntryRef| {
        let all = e
            .attachments_named()
            .map(|(n, f)| (n.to_owned(), f.data.clone()));
        let mut all: Vec<_> = all.collect();
        all.sort_by(|x, y| x.0.cmp(&y.0));
        all
    };
    a.fields == b.fields
        && files(a) == files(b)
        && (&a.autotype, &a.tags) == (&b.autotype, &b.tags)
        && (custom(a), a.icon(), &a.override_url) == (custom(b), b.icon(), &b.override_url)
        && (&a.foreground_color, &a.background_color, a.quality_check)
            == (&b.foreground_color, &b.background_color, b.quality_check)
}
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Part {
    name: String,
    /// For things in a list whose order means nothing.
    id: String,
    text: String,
    parts: Vec<Part>,
}
/// What both writers mean the same way looks the same afterwards.
fn part(n: Node) -> Part {
    let name = n.tag_name().name().to_owned();
    let mut text = n.text().unwrap_or("").to_owned();
    let mut parts: Vec<_> = n
        .children()
        .filter(Node::is_element)
        .map(part)
        // Empty and missing are the same.
        .filter(|p| !p.text.is_empty() || !p.parts.is_empty())
        .collect();
    for a in n.attributes() {
        // Encrypted anew with every file, its content is compared as read.
        let hidden = a.name() == "Protected";
        if hidden && !a.value().eq_ignore_ascii_case("true") {
            continue;
        }
        if hidden {
            text = "geschützt".into()
        }
        parts.push(Part {
            name: format!("@{}", a.name()),
            id: String::new(),
            text: a.value().to_lowercase(),
            parts: vec![],
        });
    }
    if !parts.is_empty() && text.trim().is_empty() {
        text.clear()
    }
    if ["true", "false"].contains(&&*text.to_lowercase()) {
        text = text.to_lowercase()
    }
    // "Inherit" and "not said" mean the same.
    if text == "null" {
        text.clear()
    }
    // KeePass separates tags with one sign, KeePassXC with another.
    if name == "Tags" {
        let all = text.split([';', ',', '\t']).map(str::trim);
        text = all.collect::<Vec<_>>().join(";")
    }
    // The usual symbol behind an own one is never seen.
    if parts.iter().any(|p| p.name == "CustomIconUUID") {
        parts.retain(|p| p.name != "IconID")
    }
    let named = |what: &str| {
        let f = parts.iter().find(|p| p.name == what);
        f.map(|p| p.text.clone()).unwrap_or_default()
    };
    let id = match &*name {
        "String" | "Item" | "Binary" => named("Key"),
        "DeletedObject" | "Icon" => named("UUID"),
        _ => String::new(),
    };
    parts.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    Part {
        name,
        id,
        text,
        parts,
    }
}
fn compare(a: &Part, b: &Part, at: &str, lost: &mut Vec<String>) {
    let here = match at {
        "" => a.name.clone(),
        at => format!("{at}/{}", a.name),
    };
    if a.text != b.text {
        lost.push(here.clone())
    }
    let mut left: Vec<_> = b.parts.iter().map(Some).collect();
    for p in &a.parts {
        let same = |o: &&mut Option<&Part>| o.is_some_and(|o| (&o.name, &o.id) == (&p.name, &p.id));
        match left.iter_mut().find(same).and_then(Option::take) {
            Some(o) => compare(p, o, &here, lost),
            None => lost.push(format!("{here}/{}", p.name)),
        }
    }
}
/// For new vaults: Argon2id, as KeePassXC does it, and AES-256.
pub fn config(memory: u64, rounds: u64) -> DatabaseConfig {
    let mut c = DatabaseConfig::default();
    if let KdfConfig::Argon2 { version, .. } = c.kdf_config {
        c.kdf_config = KdfConfig::Argon2id {
            iterations: rounds,
            memory,
            parallelism: 4,
            version,
        };
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lost(a: &str, b: &str) -> Vec<String> {
        let read = |s: &str| part(Document::parse(s).unwrap().root_element());
        let mut out = vec![];
        compare(&read(a), &read(b), "", &mut out);
        out
    }
    #[test]
    fn small_differences_are_noticed() {
        use keepass::db::{Value, fields};
        let mut a = Database::new();
        let mut e = a.root_mut();
        let mut e = e.add_entry();
        e.set_protected(fields::PASSWORD, "a");
        e.add_attachment("f", Value::unprotected(vec![1]));
        e.track_changes().set_protected(fields::PASSWORD, "b");
        let id = e.id();
        assert!(same(&a, &a.clone()));
        type Change = fn(&mut keepass::db::EntryMut);
        let changes: [Change; 5] = [
            |e| e.set_protected(fields::PASSWORD, "c"),
            |e| e.set_unprotected(fields::PASSWORD, "b"),
            |e| e.history = None,
            |e| e.tags.push("x".into()),
            |e| e.foreach_attachment_mut(|mut f| f.data = Value::unprotected(vec![2])),
        ];
        for (i, c) in changes.into_iter().enumerate() {
            let mut b = a.clone();
            c(&mut b.entry_mut(id).unwrap());
            assert!(!same(&a, &b), "{i}");
        }
        let mut b = a.clone();
        b.root_mut().name = "x".into();
        assert!(!same(&a, &b));
    }
    #[test]
    fn only_real_losses_count() {
        let same = [
            ("<E><T/></E>", "<E/>"),
            ("<E><Tags>a,b</Tags></E>", "<E><Tags>a;b</Tags></E>"),
            ("<E><On>True</On></E>", "<E><On>true</On></E>"),
            ("<E><On>null</On></E>", "<E/>"),
            (
                "<E><IconID>3</IconID><CustomIconUUID>x</CustomIconUUID></E>",
                "<E><CustomIconUUID>x</CustomIconUUID></E>",
            ),
            (
                r#"<V><P Protected="True">abc</P></V>"#,
                r#"<V><P Protected="true">xyz</P></V>"#,
            ),
            (
                "<E><String><Key>a</Key></String><String><Key>b</Key></String></E>",
                "<E><String><Key>b</Key></String><String><Key>a</Key></String></E>",
            ),
        ];
        for (a, b) in same {
            assert_eq!(lost(a, b), [""; 0], "{a}");
        }
        let other = [
            ("<E><Neu>1</Neu></E>", "<E/>", "E/Neu"),
            ("<E><A><B>1</B></A></E>", "<E><A><B>2</B></A></E>", "E/A/B"),
            ("<E><IconID>3</IconID></E>", "<E/>", "E/IconID"),
            (
                r#"<E><P Protected="True">a</P></E>"#,
                "<E><P>a</P></E>",
                "E/P",
            ),
            (
                "<E><H><X>1</X></H><H><X>2</X></H></E>",
                "<E><H><X>2</X></H><H><X>1</X></H></E>",
                "E/H/X",
            ),
        ];
        for (a, b, what) in other {
            assert!(lost(a, b).iter().any(|l| l == what), "{a}");
        }
    }
}
