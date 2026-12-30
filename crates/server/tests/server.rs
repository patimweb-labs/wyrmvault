//! The real server and the real client, over a real connection.
use std::path::Path;
use wyrmvault_core::Error;
use wyrmvault_server::{Settings, router};
use wyrmvault_sync::{Account, Client, Link, Right};

const WORD: &str = "Kennwort für den Test ä";
async fn start(dir: &Path) -> String {
    let set = Settings {
        password: WORD.into(),
        data: dir.into(),
        largest: 1 << 20,
        keep: 3,
        page: true,
    };
    let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = door.local_addr().unwrap();
    let r = router(set).unwrap();
    tokio::spawn(async move { axum::serve(door, r).await.unwrap() });
    format!("http://{at}")
}
/// The client waits for its answers, the server must go on.
async fn wait<T: Send + 'static>(f: impl FnOnce(Client) -> T + Send + 'static) -> T {
    let c = tokio::task::spawn_blocking(|| f(Client::default()));
    c.await.unwrap()
}
#[tokio::test(flavor = "multi_thread")]
async fn a_vault_comes_and_goes() {
    let d = tempfile::tempdir().unwrap();
    let at = start(d.path()).await;
    let dir = d.path().to_owned();
    wait(move |c| {
        let l = Link::new(&at).unwrap();
        assert_eq!(c.fetch(&l, None).err(), Some(Error::NotThere));
        assert_eq!(
            c.create(&l, Right::Password("falsch"), None, b"x").err(),
            Some(Error::Refused)
        );
        let one = c.create(&l, Right::Password(WORD), None, b"eins").unwrap();
        assert_eq!(
            c.create(&l, Right::Password(WORD), None, b"noch").err(),
            Some(Error::Changed)
        );
        let r = c.fetch(&l, None).unwrap().unwrap();
        assert_eq!((&r.etag, &r.vault[..]), (&one, &b"eins"[..]));
        assert!(c.fetch(&l, Some(&one)).unwrap().is_none());
        let two = c.put(&l, &one, None, b"zwei").unwrap();
        // Who did not see the second one must look first.
        assert_eq!(c.put(&l, &one, None, b"alt").err(), Some(Error::Changed));
        assert_eq!(c.fetch(&l, Some(&one)).unwrap().unwrap().vault, b"zwei");
        let big = vec![1; 2 << 20];
        // The reason arrives although the server says no while it is sent.
        for _ in 0..20 {
            assert_eq!(c.put(&l, &two, None, &big).err(), Some(Error::TooBig));
        }
        let other = Link::new(&at).unwrap();
        assert_eq!(c.put(&other, &two, None, &big).err(), Some(Error::NotThere));
        assert_eq!(
            c.create(&other, Right::Password("falsch"), None, &big)
                .err(),
            Some(Error::Refused)
        );
        let mut last = two;
        for i in 0..5 {
            last = c.put(&l, &last, None, &[i]).unwrap()
        }
        // Three versions and the access stay, no leftovers, nothing readable.
        let files: Vec<_> = std::fs::read_dir(dir.join(l.id())).unwrap().collect();
        assert_eq!(files.len(), 4);
        for f in files {
            let data = std::fs::read(f.unwrap().path()).unwrap();
            let token = l.token();
            for w in [&b"eins"[..], b"zwei", token.as_bytes()] {
                assert!(!data.windows(w.len()).any(|x| x == w));
            }
        }
        // Somebody else's code opens nothing, whatever they know about ours.
        let other = Link::new(&at).unwrap();
        c.create(&other, Right::Password(WORD), None, b"fremd")
            .unwrap();
        for method in ["GET", "PUT", "DELETE"] {
            let r = ureq::http::Request::builder()
                .method(method)
                .uri(format!("{at}/v1/tresor/{}", l.id()))
                .header("authorization", format!("Bearer {}", *other.token()))
                .header("if-match", &last)
                .body("WVS1")
                .unwrap();
            assert!(matches!(ureq::run(r), Err(ureq::Error::StatusCode(404))));
        }
        c.remove(&l).unwrap();
        assert_eq!(c.fetch(&l, None).err(), Some(Error::NotThere));
        assert_eq!(c.put(&l, &last, None, b"x").err(), Some(Error::NotThere));
        assert!(!dir.join(l.id()).exists());
        assert_eq!(c.fetch(&other, None).unwrap().unwrap().vault, b"fremd");
    })
    .await
}
#[tokio::test(flavor = "multi_thread")]
async fn of_many_at_once_one_wins() {
    let d = tempfile::tempdir().unwrap();
    let at = start(d.path()).await;
    let l = Link::new(&at).unwrap();
    let k = l.clone();
    let one = wait(move |c| c.create(&k, Right::Password(WORD), None, b"eins").unwrap()).await;
    let all: Vec<_> = (0..8u8)
        .map(|i| {
            let (l, one) = (l.clone(), one.clone());
            tokio::spawn(wait(move |c| c.put(&l, &one, None, &[i])))
        })
        .collect();
    let mut won = 0;
    for a in all {
        match a.await.unwrap() {
            Ok(_) => won += 1,
            Err(e) => assert_eq!(e, Error::Changed),
        }
    }
    assert_eq!(won, 1);
}
#[tokio::test(flavor = "multi_thread")]
async fn guessing_the_password_ends_soon() {
    let d = tempfile::tempdir().unwrap();
    let at = start(d.path()).await;
    wait(move |c| {
        let l = Link::new(&at).unwrap();
        for _ in 0..10 {
            assert_eq!(
                c.create(&l, Right::Password("falsch"), None, b"x").err(),
                Some(Error::Refused)
            );
        }
        assert_eq!(
            c.create(&l, Right::Password(WORD), None, b"x").err(),
            Some(Error::Later)
        );
    })
    .await
}
#[tokio::test(flavor = "multi_thread")]
async fn the_page_is_strict_and_files_stay_inside() {
    let d = tempfile::tempdir().unwrap();
    let at = start(d.path()).await;
    wait(move |_| {
        let r = ureq::get(format!("{at}/")).call().unwrap();
        let rules = r.headers()["content-security-policy"].to_str().unwrap();
        assert!(rules.contains("default-src 'none'") && !rules.contains("unsafe-inline"));
        for bad in ["%2e%2e%2fCargo.toml", "zugang", "v1/tresor/..%2f..", "x"] {
            let r = ureq::get(format!("{at}/{bad}")).call();
            assert!(matches!(r, Err(ureq::Error::StatusCode(404))), "{bad}");
        }
    })
    .await
}

fn ask(at: &str, method: &str, path: &str, head: &[(&str, &str)]) -> (u16, String) {
    let mut r = ureq::http::Request::builder()
        .method(method)
        .uri(format!("{at}{path}"));
    for (k, v) in head {
        r = r.header(*k, *v)
    }
    let quiet = ureq::Agent::config_builder().http_status_as_error(false);
    let a: ureq::Agent = quiet.build().into();
    let mut r = a.run(r.body("").unwrap()).unwrap();
    let text = r.body_mut().read_to_string().unwrap();
    (r.status().as_u16(), text)
}
#[tokio::test(flavor = "multi_thread")]
async fn first_one_then_only_invited_ones() {
    let d = tempfile::tempdir().unwrap();
    let at = start(d.path()).await;
    let dir = d.path().to_owned();
    wait(move |c| {
        let person = |n: &str, p: &str| {
            let (l, a) = (Link::new(&at).unwrap(), Account::new(n, p).unwrap());
            let r = a.record(&l).unwrap();
            (l, a, r)
        };
        let (l, ada, r) = person("Ada", "Wort von Ada");
        let new = |want: bool| {
            let (_, s) = ask(&at, "GET", "/v1/stand", &[]);
            assert_eq!(s, format!("{{\"neu\":{want}}}"));
        };
        new(true);
        let first = Right::Password(WORD);
        assert_eq!(c.log_in(&at, &ada).err(), Some(Error::Login));
        let wrong = c.create(&l, Right::Password("falsch"), Some(&r), b"x");
        assert_eq!(wrong.err(), Some(Error::Refused));
        let guess = c.create(&l, Right::Invitation("x"), Some(&r), b"x");
        assert_eq!(guess.err(), Some(Error::Invitation));
        let one = c.create(&l, first, Some(&r), b"von Ada").unwrap();
        new(false);
        assert!(c.log_in(&at, &ada) == Ok(l.clone()));

        // Closed now, even with the password of the server.
        let (m, bragi, rm) = person("Bragi", "Wort von Bragi");
        assert_eq!(
            c.create(&m, first, Some(&rm), b"x").err(),
            Some(Error::Closed)
        );
        assert_eq!(c.fetch(&m, None).err(), Some(Error::NotThere));

        let pass = ada.pass();
        let me = ("authorization", pass.as_str());
        let name = hex::encode("bragi");
        let about = ("x-wyrmvault-name", name.as_str());
        let (_, old) = ask(&at, "POST", "/v1/einladung", &[me, about]);
        let (s, token) = ask(&at, "POST", "/v1/einladung", &[me, about]);
        assert_eq!(s, 200);
        let shown = |t: &str| ask(&at, "GET", "/v1/einladung", &[("x-wyrmvault-einladung", t)]);
        assert_eq!(shown(&token), (200, "{\"name\":\"bragi\"}".into()));
        assert_eq!(shown(&old).0, 410);
        // Somebody else's name does not become free by an invitation.
        let (k, _, rk) = person("ada", "anderes Wort");
        let taken = c.create(&k, Right::Invitation(&token), Some(&rk), b"x");
        assert_eq!(taken.err(), Some(Error::Taken));
        c.create(&m, Right::Invitation(&token), Some(&rm), b"von Bragi")
            .unwrap();
        let again = c.create(&k, Right::Invitation(&token), Some(&rk), b"x");
        assert_eq!(again.err(), Some(Error::Invitation));

        // Everybody finds the own vault only, and only the first one decides.
        assert!(c.log_in(&at, &bragi) == Ok(m.clone()));
        let theirs = bragi.pass();
        let they = ("authorization", theirs.as_str());
        for (method, path) in [
            ("GET", "/v1/konten"),
            ("DELETE", "/v1/konten"),
            ("POST", "/v1/einladung"),
            ("DELETE", "/v1/einladung"),
        ] {
            assert_eq!(ask(&at, method, path, &[they, about]).0, 403);
            assert_eq!(ask(&at, method, path, &[about]).0, 401);
        }
        let (_, all) = ask(&at, "GET", "/v1/konten", &[me]);
        assert!(all.contains("bragi") && all.contains("\"einladungen\":[]"));
        assert!(!all.contains(&m.id()) && !all.contains("wrapped"));

        // A new password arrives together with the vault, or not at all.
        let new_ada = Account::new("ada", "neues Wort").unwrap();
        let rn = new_ada.record(&l).unwrap();
        assert_eq!(
            c.put(&l, "\"1-x\"", Some(&rn), b"x").err(),
            Some(Error::Changed)
        );
        assert!(c.log_in(&at, &ada).is_ok());
        // Nobody writes into another account.
        assert_eq!(c.put(&l, &one, Some(&rm), b"x").err(), Some(Error::Taken));
        let two = c.put(&l, &one, Some(&rn), b"neu").unwrap();
        assert_eq!(c.log_in(&at, &ada).err(), Some(Error::Login));
        assert!(c.log_in(&at, &new_ada) == Ok(l.clone()));
        assert_eq!(c.fetch(&l, None).unwrap().unwrap().etag, two);

        // Nothing on the disk opens anything.
        let mut disk = vec![];
        for e in std::fs::read_dir(dir.join("konten")).unwrap() {
            disk.extend(std::fs::read(e.unwrap().path()).unwrap())
        }
        let disk = String::from_utf8(disk).unwrap();
        let login = pass.split('.').next_back().unwrap();
        for w in [
            login,
            theirs.split('.').next_back().unwrap(),
            &l.token(),
            &m.token(),
        ] {
            assert!(!disk.contains(w));
        }

        // Out again, with everything. The first one cannot be thrown out.
        let pass = new_ada.pass();
        let me = ("authorization", pass.as_str());
        let ada_hex = hex::encode("ada");
        let myself = ("x-wyrmvault-name", ada_hex.as_str());
        assert_eq!(ask(&at, "DELETE", "/v1/konten", &[me, myself]).0, 409);
        assert_eq!(ask(&at, "DELETE", "/v1/konten", &[me, about]).0, 204);
        assert_eq!(c.log_in(&at, &bragi).err(), Some(Error::Login));
        assert_eq!(c.fetch(&m, None).err(), Some(Error::NotThere));
        // Without the vault there is no account either.
        c.remove(&l).unwrap();
        new(true);
    })
    .await
}
#[tokio::test(flavor = "multi_thread")]
async fn guessing_one_account_does_not_lock_the_others() {
    let d = tempfile::tempdir().unwrap();
    let at = start(d.path()).await;
    wait(move |c| {
        let (l, a) = (
            Link::new(&at).unwrap(),
            Account::new("ada", "Wort").unwrap(),
        );
        let r = a.record(&l).unwrap();
        c.create(&l, Right::Password(WORD), Some(&r), b"x").unwrap();
        let other = format!("Konto {}.{}", hex::encode("bragi"), "0".repeat(64));
        let guess = |p: &str| ask(&at, "POST", "/v1/anmelden", &[("authorization", p)]).0;
        for _ in 0..10 {
            assert_eq!(guess(&other), 401);
        }
        assert_eq!(guess(&other), 429);
        assert!(c.log_in(&at, &a).is_ok());
    })
    .await
}
