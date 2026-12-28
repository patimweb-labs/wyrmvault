//! A vault with invented content, for trying things out and for pictures:
//! `cargo run -p wyrmvault-core --example muster -- Muster.kdbx`. The password is "muster".
use wyrmvault_core::{Draft, Strength, Vault, generator, otp};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("Wohin?")?;
    let quick = Strength {
        memory: 8 << 20,
        rounds: 1,
    };
    let mut v = Vault::create(path.as_ref(), "muster", None, "Familie", quick)?;
    let all = [
        ("Zuhause", "WLAN Gäste", "", "", ""),
        ("Zuhause", "Router", "admin", "http://192.0.2.1", ""),
        (
            "Zuhause",
            "Stromanbieter",
            "mia@example.org",
            "https://strom.example",
            "",
        ),
        (
            "Einkaufen",
            "Buchladen",
            "mia@example.org",
            "https://buecher.example",
            "",
        ),
        (
            "Einkaufen",
            "Marktplatz",
            "mia_s",
            "https://markt.example",
            "JBSWY3DPEHPK3PXP",
        ),
        (
            "Spiele",
            "Drachenhort",
            "Aschenflügel",
            "https://hort.example",
            "GEZDGNBVGY3TQOJQ",
        ),
        (
            "Spiele",
            "Spielebibliothek",
            "aschenfluegel",
            "https://spiele.example",
            "",
        ),
        (
            "",
            "E-Mail",
            "mia@example.org",
            "https://post.example",
            "KRSXG5CTMVRXEZLU",
        ),
        (
            "",
            "Bank",
            "4711 0815",
            "https://bank.example",
            "MFRGGZDFMZTWQ2LK",
        ),
        ("", "Fotos", "mia@example.org", "https://fotos.example", ""),
    ];
    for (group, title, user, url, key) in all {
        let known = v.groups().into_iter().find(|g| g.name == group);
        let group = match (group, known) {
            ("", _) => v.root(),
            (_, Some(g)) => g.id,
            (name, _) => v.add_group(v.root(), name)?,
        };
        let mut d = Draft {
            title: title.into(),
            user: user.into(),
            url: url.into(),
            password: generator::letters(&Default::default()),
            otp: otp::tidy(key, title)?,
            favourite: ["E-Mail", "Bank"].contains(&title),
            group,
            ..Default::default()
        };
        if title == "E-Mail" {
            *d.notes = "Wiederherstellungscodes liegen im Ordner im Schrank.".into()
        }
        let id = v.add(&d)?;
        if title == "E-Mail" {
            d.password = generator::phrase(5, "-");
            v.change(id, &d)?
        }
    }
    Ok(v.save()?)
}
