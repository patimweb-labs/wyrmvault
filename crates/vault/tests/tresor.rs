//! Whole vaults on the disk, without any network.
use std::path::{Path, PathBuf};
use wyrmvault_core::generator::{self, Letters};
use wyrmvault_core::{Access, Draft, Error, Extra, Strength, Vault};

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
        favourite: true,
        group: v.root(),
    }
}
fn new(dir: &Path) -> (PathBuf, Vault) {
    let p = dir.join("Größe & Co.kdbx");
    let v = Vault::create(&p, WORD, "Prüfung", QUICK).unwrap();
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
    assert_eq!(err(Vault::create(&p, WORD, "x", QUICK)), Error::Exists);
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
    drop(v);
    Vault::open(&p, "neues Masterpasswort", None).unwrap();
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
    let mut v = Vault::create(Path::new(&at("eigen.kdbx")), WORD, "Eigen", QUICK).unwrap();
    v.add(&draft(&v, "Zugang", "p\"w'<>&äöü")).unwrap();
    let old = v.add(&draft(&v, "weg", "x")).unwrap();
    v.delete(old).unwrap();
    v.save().unwrap();
    assert_eq!(show("eigen.kdbx", "Zugang").trim_end(), "p\"w'<>&äöü");
    let info = r.run(&["db-info", &at("eigen.kdbx")], &once);
    println!("{info}");
    assert!(info.contains("Argon2id"));
    r.run(&["add", "-u", "bo", "-g", &at("eigen.kdbx"), "Neu"], &once);
    let v = Vault::open(Path::new(&at("eigen.kdbx")), WORD, None).unwrap();
    assert_eq!(v.items().len(), 3);
    assert_eq!(v.access(), &Access::Full);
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
