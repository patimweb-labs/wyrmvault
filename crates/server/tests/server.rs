//! The real server and the real client, over a real connection.
use std::path::Path;
use wyrmvault_core::Error;
use wyrmvault_server::{Settings, router};
use wyrmvault_sync::{Client, Link};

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
        assert_eq!(c.create(&l, "falsch", b"x").err(), Some(Error::Refused));
        let one = c.create(&l, WORD, b"eins").unwrap();
        assert_eq!(c.create(&l, WORD, b"noch").err(), Some(Error::Changed));
        let r = c.fetch(&l, None).unwrap().unwrap();
        assert_eq!((&r.etag, &r.vault[..]), (&one, &b"eins"[..]));
        assert!(c.fetch(&l, Some(&one)).unwrap().is_none());
        let two = c.put(&l, &one, b"zwei").unwrap();
        // Who did not see the second one must look first.
        assert_eq!(c.put(&l, &one, b"alt").err(), Some(Error::Changed));
        assert_eq!(c.fetch(&l, Some(&one)).unwrap().unwrap().vault, b"zwei");
        let big = vec![1; 2 << 20];
        // The reason arrives although the server says no while it is sent.
        for _ in 0..20 {
            assert_eq!(c.put(&l, &two, &big).err(), Some(Error::TooBig));
        }
        let other = Link::new(&at).unwrap();
        assert_eq!(c.put(&other, &two, &big).err(), Some(Error::NotThere));
        assert_eq!(c.create(&other, "falsch", &big).err(), Some(Error::Refused));
        let mut last = two;
        for i in 0..5 {
            last = c.put(&l, &last, &[i]).unwrap()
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
        c.create(&other, WORD, b"fremd").unwrap();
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
        assert_eq!(c.put(&l, &last, b"x").err(), Some(Error::NotThere));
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
    let one = wait(move |c| c.create(&k, WORD, b"eins").unwrap()).await;
    let all: Vec<_> = (0..8u8)
        .map(|i| {
            let (l, one) = (l.clone(), one.clone());
            tokio::spawn(wait(move |c| c.put(&l, &one, &[i])))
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
            assert_eq!(c.create(&l, "falsch", b"x").err(), Some(Error::Refused));
        }
        assert_eq!(c.create(&l, WORD, b"x").err(), Some(Error::Later));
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
