//! Ein erfundener Tresor auf einem laufenden Server, zum Ausprobieren der Seite:
//! `cargo run -p wyrmvault-server --example probe -- http://localhost:8080 KENNWORT ORDNER`
use wyrmvault_core::{Draft, Strength, Vault, make_key_file};
use wyrmvault_sync::{Client, Link, Right};

fn main() {
    let a: Vec<_> = std::env::args().skip(1).collect();
    let dir = std::path::Path::new(&a[2]);
    let (file, key) = (dir.join("Probe.kdbx"), dir.join("Probe.keyx"));
    make_key_file(&key).unwrap();
    // So viel Arbeit wie ein echter, neuer Tresor auf einem mittleren Gerät.
    let strength = Strength {
        memory: 256 << 20,
        rounds: 4,
    };
    let word = "nur zum Testen gedacht";
    let mut v = Vault::create(&file, word, Some(&key), "Probe", strength).unwrap();
    let games = v.add_group(v.root(), "Spiele").unwrap();
    for (title, user, group) in [
        ("Beispielbank", "ada@example.org", v.root()),
        ("Forum", "bragi", games),
        ("Webpost", "ada@example.org", v.root()),
    ] {
        let d = Draft {
            title: title.into(),
            user: user.into(),
            password: format!("erfunden-{title}").into(),
            url: "https://example.org/an".into(),
            notes: "Zeile 1\n<b>Zeile 2</b>".to_owned().into(),
            otp: "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP".to_owned().into(),
            favourite: title == "Forum",
            group,
        };
        v.add(&d).unwrap();
    }
    let link = Link::new(&a[0]).unwrap();
    v.set_link(Some(&link.code())).unwrap();
    v.save().unwrap();
    Client::default()
        .create(
            &link,
            Right::Password(&a[1]),
            None,
            &v.file_bytes().unwrap(),
        )
        .unwrap();
    println!("{}", *link.code());
}
