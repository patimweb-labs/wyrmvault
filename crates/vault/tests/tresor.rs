//! Whole vaults on the disk, without any network.
use std::path::{Path, PathBuf};
use wyrmvault_core::generator::{self, Letters};
use wyrmvault_core::otp;
use wyrmvault_core::{Access, Draft, Error, Extra, Strength, Vault};

#[global_allocator]
static WIPING: wyrmvault_core::Wiping = wyrmvault_core::Wiping;
const WORD: &str = "nur zum Testen gedacht";
/// Quick, because nothing here needs protection.
const QUICK: Strength = Strength {
    memory: 1 << 20,
    rounds: 1,
};
fn draft(v: &Vault, title: &str, password: &str) -> Draft {
    Draft {
        title: title.into(),
        user: "ada@example.org".into(),
        password: password.to_owned().into(),
        url: "https://example.org/an?melden=1&x=<2>".into(),
        notes: "Zeile 1\nZeile 2 äöü 🐉".to_owned().into(),
        otp: Default::default(),
        favourite: true,
        group: v.root(),
    }
}
fn new(dir: &Path) -> (PathBuf, Vault) {
    let p = dir.join("Größe & Co.kdbx");
    let v = Vault::create(&p, WORD, None, "Prüfung", QUICK).unwrap();
    (p, v)
}
fn err<T>(r: Result<T, Error>) -> Error {
    r.err().unwrap()
}
#[test]
fn entries_survive_locking() {
    let d = tempfile::tempdir().unwrap();
    let (p, mut v) = new(d.path());
    let g = v.add_group(v.root(), "Spiele").unwrap();
    let a = v.add(&draft(&v, "Zebra", "eins")).unwrap();
    let mut b = draft(&v, "alpha", "MARKE-geheim-7731");
    b.group = g;
    let b = v.add(&b).unwrap();
    for new in ["zwei", "drei", "drei"] {
        let mut x = v.draft(a).unwrap();
        x.password = new.to_owned().into();
        v.change(a, &x).unwrap();
    }
    v.save().unwrap();
    assert!(!v.dirty());
    drop(v);
    let v = Vault::open(&p, WORD, None).unwrap();
    assert_eq!((v.access(), v.name()), (&Access::Full, "Prüfung".into()));
    let items = v.items();
    assert_eq!(items.iter().map(|i| i.id).collect::<Vec<_>>(), [b, a]);
    let x = v.draft(b).unwrap();
    assert_eq!((&**x.password, x.group), ("MARKE-geheim-7731", g));
    assert_eq!(&**x.notes, "Zeile 1\nZeile 2 äöü 🐉");
    let earlier: Vec<_> = v
        .earlier(a)
        .unwrap()
        .into_iter()
        .map(|e| e.1.to_string())
        .collect();
    assert_eq!(earlier, ["zwei", "eins"]);
    // Nothing of it lies on the disk in the open.
    for f in walk(d.path()) {
        let data = std::fs::read(&f).unwrap();
        for word in [
            &b"MARKE-geheim"[..],
            b"ada@example",
            b"Spiele",
            WORD.as_bytes(),
        ] {
            assert!(!data.windows(word.len()).any(|w| w == word), "{f:?}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(f.metadata().unwrap().permissions().mode() & 0o77, 0);
        }
    }
}
fn walk(d: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(d).unwrap().flatten() {
        match e.path() {
            p if p.is_dir() => out.extend(walk(&p)),
            p => out.push(p),
        }
    }
    out
}
#[test]
fn wrong_or_broken_files_are_refused() {
    let d = tempfile::tempdir().unwrap();
    let (p, _) = new(d.path());
    assert_eq!(err(Vault::open(&p, "falsch", None)), Error::Password);
    assert_eq!(err(Vault::open(&p, "", None)), Error::Password);
    assert_eq!(
        err(Vault::create(&p, WORD, None, "x", QUICK)),
        Error::Exists
    );
    let good = std::fs::read(&p).unwrap();
    let bad = d.path().join("kaputt");
    let open = |data: &[u8]| {
        std::fs::write(&bad, data).unwrap();
        Vault::open(&bad, WORD, None).map(|_| ())
    };
    assert_eq!(open(b""), Err(Error::NoVault));
    assert_eq!(open(b"Das ist nur ein Text."), Err(Error::NoVault));
    open(&good).unwrap();
    for n in [13, 40, 200, good.len() / 2, good.len() - 1] {
        assert!(open(&good[..n]).is_err(), "{n}");
    }
    for at in (12..good.len()).step_by(good.len() / 60) {
        let mut b = good.clone();
        b[at] ^= 0x10;
        assert!(open(&b).is_err(), "{at}");
    }
}
#[test]
fn greedy_files_are_refused_before_the_work() {
    let d = tempfile::tempdir().unwrap();
    let (p, _) = new(d.path());
    let good = std::fs::read(&p).unwrap();
    // The value of "M", the memory, lies after name and length.
    let at = good.windows(5).position(|w| w == b"\x01\0\0\0M").unwrap() + 9;
    for wish in [1u64 << 40, u64::MAX] {
        let mut b = good.clone();
        b[at..at + 8].copy_from_slice(&wish.to_le_bytes());
        let bad = d.path().join("gierig");
        std::fs::write(&bad, b).unwrap();
        let began = std::time::Instant::now();
        assert_eq!(err(Vault::open(&bad, WORD, None)), Error::TooMuch);
        assert!(began.elapsed().as_millis() < 200);
    }
}
#[test]
fn foreign_changes_are_not_overwritten() {
    let d = tempfile::tempdir().unwrap();
    let (p, mut a) = new(d.path());
    let mut b = Vault::open(&p, WORD, None).unwrap();
    b.add(&draft(&b, "von b", "x")).unwrap();
    b.save().unwrap();
    a.add(&draft(&a, "von a", "y")).unwrap();
    assert!(!a.untouched().unwrap());
    assert_eq!(err(a.save()), Error::Changed);
    assert_eq!(err(a.copy_to(&d.path().join("k"))), Error::Changed);
    assert!(a.dirty());
    let now = Vault::open(&p, WORD, None).unwrap();
    assert_eq!(now.items().len(), 1);
    assert_eq!(now.items()[0].title, "von b");
}
#[test]
fn earlier_versions_and_copies_can_be_opened() {
    let d = tempfile::tempdir().unwrap();
    let (p, mut v) = new(d.path());
    let id = v.add(&draft(&v, "Konto", "alt")).unwrap();
    v.save().unwrap();
    v.set_password("neues Masterpasswort").unwrap();
    v.delete(id).unwrap();
    assert!(v.delete(id).unwrap());
    v.save().unwrap();
    let all = v.versions();
    assert_eq!(all.len(), 2);
    let old = Vault::open(&all[0].path, WORD, None).unwrap();
    assert_eq!(old.items().len(), 1);
    assert_eq!(
        err(Vault::open(&all[0].path, "neues Masterpasswort", None)),
        Error::Password
    );
    let to = d.path().join("Kopie.kdbx");
    v.copy_to(&to).unwrap();
    assert_eq!(err(v.copy_to(&to)), Error::Exists);
    let copy = Vault::open(&to, "neues Masterpasswort", None).unwrap();
    assert_eq!(copy.items().len(), 0);
    // Not more than twenty of them.
    for i in 0..22 {
        v.add_group(v.root(), &format!("{i}")).unwrap();
        v.save().unwrap();
    }
    assert_eq!(v.versions().len(), 20);
    let rest = walk(d.path());
    assert!(
        rest.iter()
            .all(|f| f.extension().is_some_and(|x| x == "kdbx")),
        "{rest:?}"
    );
    assert_eq!(rest.len(), 22);
    v.forget_versions().unwrap();
    assert!(v.versions().is_empty());
    drop(v);
    Vault::open(&p, "neues Masterpasswort", None).unwrap();
}
#[test]
fn clones_save_without_getting_in_each_others_way() {
    let d = tempfile::tempdir().unwrap();
    let (p, mut v) = new(d.path());
    std::thread::scope(|s| {
        for i in 0..12 {
            v.add(&draft(&v, &format!("{i}"), "x")).unwrap();
            let c = v.clone();
            s.spawn(move || c.save().unwrap());
        }
    });
    v.save().unwrap();
    assert!(!v.dirty());
    assert_eq!(v.reopen().unwrap().items().len(), 12);
    // Somebody else, and both states remain.
    let mut other = Vault::open(&p, WORD, None).unwrap();
    other.add(&draft(&other, "fremd", "x")).unwrap();
    other.save().unwrap();
    v.add(&draft(&v, "eigen", "x")).unwrap();
    assert_eq!(err(v.save()), Error::Changed);
    let beside = Vault::open(&v.save_beside().unwrap(), WORD, None).unwrap();
    assert!(beside.items().iter().any(|i| i.title == "eigen"));
    let v = v.reopen().unwrap();
    assert!(v.items().iter().any(|i| i.title == "fremd"));
    let old = &v.versions()[0];
    assert_eq!(v.test(old), Ok(12));
    let to = d.path().join("zurück.kdbx");
    old.restore(&to).unwrap();
    assert_eq!(err(old.restore(&to)), Error::Exists);
}
#[test]
fn the_key_file_is_a_second_factor() {
    let d = tempfile::tempdir().unwrap();
    let (p, mut v) = new(d.path());
    let [one, two] = ["eins.keyx", "zwei.keyx"].map(|n| d.path().join(n));
    for k in [&one, &two] {
        wyrmvault_core::make_key_file(k).unwrap();
    }
    assert_ne!(std::fs::read(&one).unwrap(), std::fs::read(&two).unwrap());
    assert_eq!(err(wyrmvault_core::make_key_file(&one)), Error::Exists);
    v.set_key_file(Some(&one)).unwrap();
    v.save().unwrap();
    // The right password alone is worth nothing, and neither is the file alone.
    for (word, key) in [
        (WORD, None),
        (WORD, Some(&two)),
        ("", Some(&one)),
        ("x", Some(&one)),
    ] {
        let e = err(Vault::open(&p, word, key.map(|k| k.as_path())));
        assert_eq!(e, Error::Password);
    }
    assert_eq!(
        err(Vault::open(&p, WORD, Some(&d.path().join("weg")))),
        Error::KeyFile
    );
    let mut v = Vault::open(&p, WORD, Some(&one)).unwrap();
    assert!(v.has_key_file());
    v.set_key_file(None).unwrap();
    assert!(v.weak());
    v.strengthen(Strength {
        memory: 64 << 20,
        rounds: 3,
    })
    .unwrap();
    v.save().unwrap();
    let v = Vault::open(&p, WORD, None).unwrap();
    assert!(!v.weak());
    assert_eq!(v.protection(), "AES-256 · Argon2id, 64 MiB, 3");
    let p = d.path().join("neu.kdbx");
    Vault::create(&p, WORD, Some(&two), "neu", QUICK).unwrap();
    assert_eq!(err(Vault::open(&p, WORD, None)), Error::Password);
    Vault::open(&p, WORD, Some(&two)).unwrap();
}
#[test]
fn deleting_goes_over_the_bin() {
    let d = tempfile::tempdir().unwrap();
    let (_, mut v) = new(d.path());
    let id = v.add(&draft(&v, "a", "b")).unwrap();
    assert!(!v.delete(id).unwrap());
    assert!(v.items()[0].binned);
    let bin = v.groups().into_iter().find(|g| g.bin).unwrap();
    assert_eq!((bin.name.as_str(), bin.entries), ("Papierkorb", 1));
    assert!(!v.delete_group(bin.id).unwrap() && !v.delete_group(v.root()).unwrap());
    assert!(v.delete(id).unwrap());
    assert!(v.items().is_empty() && v.draft(id).is_err());
    let g = v.add_group(v.root(), "leer").unwrap();
    v.rename_group(g, "umbenannt").unwrap();
    assert!(v.delete_group(g).unwrap());
    v.save().unwrap();
}
#[cfg(target_os = "linux")]
#[test]
fn a_link_to_the_vault_stays_a_link() {
    let d = tempfile::tempdir().unwrap();
    let (_, _) = new(d.path());
    let link = d.path().join("link.kdbx");
    std::os::unix::fs::symlink("Größe & Co.kdbx", &link).unwrap();
    let mut v = Vault::open(&link, WORD, None).unwrap();
    v.add(&draft(&v, "a", "b")).unwrap();
    v.save().unwrap();
    assert!(link.symlink_metadata().unwrap().is_symlink());
    assert_eq!(Vault::open(&link, WORD, None).unwrap().items().len(), 1);
}
/// The other half of the next test.
#[test]
#[ignore = "saves until it is killed"]
fn saves_forever() {
    let Ok(p) = std::env::var("WYRMVAULT_DAUER") else {
        return;
    };
    let mut v = Vault::open(Path::new(&p), WORD, None).unwrap();
    loop {
        v.add(&draft(&v, "noch einer", "x")).unwrap();
        v.save().unwrap();
    }
}
#[test]
fn a_kill_while_saving_leaves_a_whole_file() {
    let d = tempfile::tempdir().unwrap();
    let (p, _) = new(d.path());
    let mut most = 0;
    for i in 0..25 {
        let mut c = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "saves_forever", "--ignored"])
            .env("WYRMVAULT_DAUER", &p)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(80 + i * 7));
        c.kill().unwrap();
        c.wait().unwrap();
        let n = Vault::open(&p, WORD, None).unwrap().items().len();
        assert!(n >= most, "{n} {most}");
        most = n;
    }
    assert!(most > 25, "{most}");
}
/// How often something lies in the memory of this program that can be written.
#[cfg(target_os = "linux")]
fn in_memory(what: &[u8]) -> usize {
    use std::io::{Read, Seek, SeekFrom};
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
    let mut mem = std::fs::File::open("/proc/self/mem").unwrap();
    let mut n = 0;
    let mut part = vec![0; 1 << 20];
    for l in maps.lines().filter(|l| l.contains(" rw")) {
        let (from, to) = l.split(' ').next().unwrap().split_once('-').unwrap();
        let at = |s: &str| u64::from_str_radix(s, 16).unwrap();
        let (mut from, to) = (at(from), at(to));
        while from < to {
            let len = (to - from).min(part.len() as u64) as usize;
            let read = mem.seek(SeekFrom::Start(from)).is_ok();
            // The first letter is changed, or this search would find itself.
            if read && mem.read_exact(&mut part[..len]).is_ok() {
                let all = part[..len].windows(what.len());
                n += all
                    .filter(|w| w[0] == what[0] ^ 1 && w[1..] == what[1..])
                    .count();
            }
            part.fill(0);
            from += len as u64;
        }
    }
    n
}
/// Alone in its process: `cargo test -- --ignored --exact locking_clears_the_memory`.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "other tests would disturb it"]
fn locking_clears_the_memory() {
    let d = tempfile::tempdir().unwrap();
    // Made at run time and never whole in this function.
    let word = |n: u32| {
        let s: String = (0..24)
            .map(|i| (b'a' + ((i * 7 + n * 5 + i * i) % 26) as u8) as char)
            .collect();
        s
    };
    let changed = |n: u32| {
        let mut b = word(n).into_bytes();
        b[0] ^= 1;
        b
    };
    let p = d.path().join("m.kdbx");
    let exe = std::env::current_exe().unwrap();
    if std::env::var_os("WYRMVAULT_MACHEN").is_none() {
        // Another process writes the file, so that this one only opens it.
        let mut c = std::process::Command::new(exe);
        c.args(["--exact", "locking_clears_the_memory", "--ignored"]);
        c.env("WYRMVAULT_MACHEN", &p);
        assert!(c.status().unwrap().success());
    } else {
        let p = PathBuf::from(std::env::var_os("WYRMVAULT_MACHEN").unwrap());
        let mut v = Vault::create(&p, &word(1), None, "m", QUICK).unwrap();
        let mut x = draft(&v, "m", &word(2));
        x.notes = word(3).into();
        v.add(&x).unwrap();
        v.save().unwrap();
        return;
    }
    let mut v = Vault::open(&p, &wyrmvault_core::Zeroizing::new(word(1)), None).unwrap();
    let id = v.items()[0].id;
    let mut x = v.draft(id).unwrap();
    x.title = "neu".into();
    v.change(id, &x).unwrap();
    v.save().unwrap();
    drop(x);
    let names = ["Masterpasswort", "Passwort", "Notiz"];
    let count = || [1, 2, 3].map(|n| in_memory(&changed(n)));
    println!("offen:    {names:?} {:?}", count());
    drop(v);
    let left = count();
    println!("gesperrt: {names:?} {left:?}");
    assert_eq!(left, [0; 3]);
}
/// `WYRMVAULT_VOLL` is a folder with about 40 kB left.
#[test]
#[ignore = "needs a small disk"]
fn a_full_disk_keeps_the_old_file() {
    let d = PathBuf::from(std::env::var("WYRMVAULT_VOLL").unwrap());
    let (p, mut v) = new(&d);
    let mut x = draft(&v, "groß", "x");
    let before = std::fs::read(&p).unwrap();
    for _ in 0..400 {
        // Different ones, they are compressed.
        x.notes = generator::letters(&Letters {
            length: 256,
            ..Default::default()
        });
        v.add(&x).unwrap();
    }
    assert_eq!(err(v.save()), Error::Write);
    assert_eq!(std::fs::read(&p).unwrap(), before);
    assert!(v.dirty());
    let other = tempfile::tempdir().unwrap();
    let rescue = v.rescue_to(other.path()).unwrap();
    assert_eq!(Vault::open(&rescue, WORD, None).unwrap().items().len(), 400);
    assert!(v.dirty());
    assert!(
        walk(&d)
            .iter()
            .all(|f| f.extension().is_some_and(|x| x == "kdbx"))
    );
}
/// The reference client. `WYRMVAULT_REFERENZ` is a command such as
/// `podman run --rm -i --network none -v {}:{}:Z kpxc:pruefung keepassxc-cli`.
struct Reference(PathBuf);
impl Reference {
    fn run(&self, args: &[&str], typed: &str) -> String {
        use std::io::Write;
        let c = std::env::var("WYRMVAULT_REFERENZ").unwrap();
        let c = c.replace("{}", self.0.to_str().unwrap());
        let mut parts = c.split(' ');
        let mut p = std::process::Command::new(parts.next().unwrap())
            .args(parts)
            .args(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        write!(p.stdin.take().unwrap(), "{typed}").unwrap();
        let o = p.wait_with_output().unwrap();
        let said = String::from_utf8_lossy(&o.stderr);
        assert!(o.status.success(), "{args:?}: {said}");
        String::from_utf8(o.stdout).unwrap()
    }
}
const FULL: &str = include_str!("referenz.xml");
/// Without what changes with every export.
fn facts(xml: &str) -> Vec<String> {
    let doc = roxmltree::Document::parse(xml).unwrap();
    let mut out = vec![];
    for e in doc.descendants().filter(|n| n.has_tag_name("Entry")) {
        let text = |n: roxmltree::Node, w: &str| {
            let f = n.children().find(|c| c.has_tag_name(w));
            f.and_then(|c| c.text()).unwrap_or_default().to_owned()
        };
        let old = e.parent().unwrap().has_tag_name("History");
        let group = e.ancestors().find(|a| a.has_tag_name("Group")).unwrap();
        let mut all: Vec<_> = e
            .children()
            .filter(|c| c.has_tag_name("String") || c.has_tag_name("Binary"))
            .map(|c| format!("{}={}", text(c, "Key"), text(c, "Value")))
            .collect();
        all.sort();
        let (id, tags) = (text(e, "UUID"), text(e, "Tags"));
        out.push(format!("{id} {old} {} {tags} {all:?}", text(group, "Name")));
    }
    out.sort();
    out
}
#[test]
#[ignore = "needs KeePassXC"]
fn keepassxc_reads_what_we_write_and_the_other_way_round() {
    let d = tempfile::tempdir().unwrap();
    let r = Reference(d.path().into());
    let at = |n: &str| d.path().join(n).to_str().unwrap().to_owned();
    let twice = format!("{WORD}\n{WORD}\n");
    let once = format!("{WORD}\n");
    // Theirs, with everything the format knows.
    std::fs::write(at("alles.xml"), FULL).unwrap();
    r.run(
        &["import", "-p", &at("alles.xml"), &at("fremd.kdbx")],
        &twice,
    );
    std::fs::write(at("bild.bin"), (0..=255).collect::<Vec<u8>>()).unwrap();
    let import = [
        "attachment-import",
        &at("fremd.kdbx"),
        "Bank",
        "bild.bin",
        &at("bild.bin"),
    ];
    r.run(&import, &once);
    let before = r.run(&["export", &at("fremd.kdbx")], &once);
    let mut v = Vault::open(Path::new(&at("fremd.kdbx")), WORD, None).unwrap();
    println!("Zugriff: {:?}, {}", v.access(), v.protection());
    assert_eq!(v.access(), &Access::Full);
    let bank = v
        .items()
        .into_iter()
        .find(|i| i.title == "Bank")
        .unwrap()
        .id;
    let extras = v.extras(bank).unwrap();
    let file = |e: &Extra| matches!(e, Extra::File { name, size: 256 } if name == "bild.bin");
    assert!(extras.iter().any(file) && extras.len() >= 3);
    // Saved without a change, then with one.
    v.add_group(v.root(), "von WyrmVault").unwrap();
    v.save().unwrap();
    let after = r.run(&["export", &at("fremd.kdbx")], &once);
    assert_eq!(facts(&before), facts(&after));
    let out = at("zurück.bin");
    r.run(
        &[
            "attachment-export",
            &at("fremd.kdbx"),
            "Bank",
            "bild.bin",
            &out,
        ],
        &once,
    );
    assert_eq!(
        std::fs::read(&out).unwrap(),
        std::fs::read(at("bild.bin")).unwrap()
    );
    let mut x = v.draft(bank).unwrap();
    x.password = "ganz neu ß<&>".to_owned().into();
    v.change(bank, &x).unwrap();
    v.save().unwrap();
    let show = |f: &str, e: &str| r.run(&["show", "-s", "-a", "Password", &at(f), e], &once);
    assert_eq!(show("fremd.kdbx", "Bank").trim_end(), "ganz neu ß<&>");
    let now = facts(&r.run(&["export", &at("fremd.kdbx")], &once));
    assert_eq!(now.len(), facts(&before).len() + 1);
    let lost: Vec<_> = facts(&before)
        .into_iter()
        .filter(|f| !now.contains(f))
        .collect();
    // The one that was changed is in the history now.
    assert_eq!(lost.len(), 1, "{lost:?}");
    // Theirs once more: they change, we read.
    r.run(
        &["edit", "-u", "neuer Name", &at("fremd.kdbx"), "Bank"],
        &once,
    );
    let v = Vault::open(Path::new(&at("fremd.kdbx")), WORD, None).unwrap();
    assert_eq!(v.access(), &Access::Full);
    assert_eq!(v.draft(bank).unwrap().user, "neuer Name");
    // Ours from the start.
    let mut v = Vault::create(Path::new(&at("eigen.kdbx")), WORD, None, "Eigen", QUICK).unwrap();
    let mut x = draft(&v, "Zugang", "p\"w'<>&äöü");
    x.otp = otp::tidy("JBSWY3DPEHPK3PXP", "Zugang").unwrap();
    v.add(&x).unwrap();
    let old = v.add(&draft(&v, "weg", "x")).unwrap();
    v.delete(old).unwrap();
    v.save().unwrap();
    assert_eq!(show("eigen.kdbx", "Zugang").trim_end(), "p\"w'<>&äöü");
    // Both show the same code. Around the change of codes it may take a second try.
    let same = || {
        let theirs = r.run(&["show", "-t", &at("eigen.kdbx"), "Zugang"], &once);
        theirs.trim() == *otp::code_now(&x.otp).unwrap().digits
    };
    assert!(same() || same());
    let info = r.run(&["db-info", &at("eigen.kdbx")], &once);
    println!("{info}");
    assert!(info.contains("Argon2id"));
    r.run(&["add", "-u", "bo", "-g", &at("eigen.kdbx"), "Neu"], &once);
    let mut v = Vault::open(Path::new(&at("eigen.kdbx")), WORD, None).unwrap();
    assert_eq!(v.items().len(), 3);
    assert_eq!(v.access(), &Access::Full);
    // The second factor means the same to both.
    wyrmvault_core::make_key_file(Path::new(&at("zwei.keyx"))).unwrap();
    v.set_key_file(Some(Path::new(&at("zwei.keyx")))).unwrap();
    v.save().unwrap();
    let list = r.run(&["ls", "-k", &at("zwei.keyx"), &at("eigen.kdbx")], &once);
    assert!(list.contains("Zugang"), "{list}");
}
#[test]
#[ignore = "meant for release builds"]
fn measured() {
    for (mib, rounds) in [(64, 3), (64, 10), (256, 3), (1024, 2)] {
        let memory = mib << 20;
        let t = wyrmvault_core::measure(Strength { memory, rounds }).unwrap();
        println!("Argon2id {mib} MiB, {rounds} Runden: {t:?}");
    }
}

#[test]
fn keep_unrelated_backup_when_purging_generated_versions() {
    let dir = tempfile::tempdir().unwrap();
    let (p, mut v) = new(dir.path());
    v.add_group(v.root(), "Beispiel").unwrap();
    v.save().unwrap();
    let imported = v.versions()[0].path.with_file_name("manuelle-kopie.kdbx");
    std::fs::copy(p, &imported).unwrap();
    v.forget_versions().unwrap();
    assert!(imported.is_file());
}

#[test]
fn encrypted_attachment_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let (p, mut v) = new(tmp.path());
    let id = v.add(&draft(&v, "demo", "test")).unwrap();
    let sample = b"synthetic attachment";
    v.attach(id, "sample.txt", sample.to_vec()).unwrap();
    assert_eq!(v.attach(id, "sample.txt", vec![2]), Err(Error::Exists));
    v.save().unwrap();
    let opened = Vault::open(&p, WORD, None).unwrap();
    let target = tmp.path().join("export.txt");
    opened.extract(id, "sample.txt", &target).unwrap();
    assert!(opened.extract(id, "sample.txt", &target).is_err());
    assert_eq!(std::fs::read(target).unwrap(), sample);
}
