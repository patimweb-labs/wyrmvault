//! Two accounts and a folder in common, over the real server.
use std::path::Path;
use wyrmvault_core::{Draft, Error, Key, Strength, Vault};
use wyrmvault_server::{Settings, router};
use wyrmvault_sync::{Account, Client, Common, Link, Right};

const PASSWORD: &str = "nur zum Testen";
async fn start(dir: &Path) -> String {
    let s = Settings {
        password: PASSWORD.into(),
        data: dir.into(),
        largest: 1 << 20,
        keep: 3,
        page: false,
    };
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, router(s).unwrap()).await });
    at
}
fn person(at: &str, name: &str, right: Right) -> (Vault, String) {
    let quick = Strength {
        memory: 1 << 20,
        rounds: 1,
    };
    let v = Vault::blank(Key::from_parts(name, None), name, quick);
    let l = Link::new(at).unwrap();
    let record = Account::new(name, name).unwrap().record(&l).unwrap();
    let data = v.to_bytes().unwrap();
    Client::default()
        .create(&l, right, Some(&record), &data)
        .unwrap();
    (v, record.to_string())
}
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_for_two() {
    let dir = tempfile::tempdir().unwrap();
    let at = start(dir.path()).await;
    let data = dir.path().to_owned();
    let work = move || {
        let c = Client::default();
        let (mut a, ada) = person(&at, "ada", Right::Password(PASSWORD));
        // Ada shares a folder.
        let g = a.add_group(a.root(), "Einkauf").unwrap();
        let d = Draft {
            title: "Laden".into(),
            password: "geheim im Laden".to_owned().into(),
            group: g,
            ..Default::default()
        };
        a.add(&d).unwrap();
        let folder = Link::new(&at).unwrap();
        a.share(g, &folder.code()).unwrap();
        let new = Common::new(&folder, "Einkauf");
        let (mut a, news) = new.trade(&a, g).unwrap();
        let sent = news.unwrap().to_bytes().unwrap();
        // Only for people with an account.
        let wrong = ada.replacen(char::is_numeric, "0", 200);
        for (who, why) in [
            (Right::Member(&wrong), Error::Refused),
            (Right::Member("quatsch"), Error::Refused),
        ] {
            assert_eq!(c.create(&folder, who, None, &sent).err(), Some(why));
        }
        c.create(&folder, Right::Member(&ada), None, &sent).unwrap();
        let ticket = c.offer(&ada, "Einkauf", &folder).unwrap();
        assert!(c.offer(&wrong, "Einkauf", &folder).is_err());

        // Somebody else gets it, once.
        let t = Link::from_ticket(&ticket).unwrap();
        let o = c.look(&t).unwrap();
        assert_eq!((&*o.from, &*o.name), ("ada", "Einkauf"));
        let quick = Strength {
            memory: 1 << 20,
            rounds: 1,
        };
        let mut b = Vault::blank(Key::from_parts("b", None), "b", quick);
        let h = b.join(&o.name, &o.code).unwrap();
        c.used(&t).unwrap();
        assert_eq!(c.look(&t).err(), Some(Error::Invitation));
        assert_eq!(c.used(&t).err(), Some(Error::NotThere));
        let l = Link::parse(&o.code).unwrap();
        let there = c.folder(&l, None).unwrap().unwrap();
        assert!(c.folder(&l, Some(&there.etag)).unwrap().is_none());
        let (mut b, news) = there.trade(&b, h).unwrap();
        assert!(news.is_none());
        let id = b.items()[0].id;
        assert_eq!(&**b.draft(id).unwrap().password, "geheim im Laden");

        // Both change something. The slower one is told and tries again.
        let change = |v: &mut Vault, user: &str| {
            let mut d = v.draft(id).unwrap();
            d.user = user.into();
            v.change(id, &d).unwrap()
        };
        change(&mut b, "von b");
        let (_, news) = there.trade(&b, h).unwrap();
        let news = news.unwrap().to_bytes().unwrap();
        c.put(&l, &there.etag, None, &news).unwrap();
        change(&mut a, "von a");
        let (_, news) = there.trade(&a, g).unwrap();
        let news = news.unwrap().to_bytes().unwrap();
        assert_eq!(
            c.put(&l, &there.etag, None, &news).err(),
            Some(Error::Changed)
        );
        let now = c.folder(&l, None).unwrap().unwrap();
        let (a, news) = now.trade(&a, g).unwrap();
        assert!(news.is_some());
        assert_eq!(a.items().len(), 2, "both versions");

        // It ends for everybody.
        c.remove(&l).unwrap();
        assert_eq!(c.folder(&l, None).err(), Some(Error::NotThere));
        // Nothing readable lay on the server.
        let mut all = vec![data.clone()];
        while let Some(p) = all.pop() {
            if p.is_dir() {
                all.extend(std::fs::read_dir(p).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            let d = std::fs::read(&p).unwrap();
            for s in ["Einkauf", "Laden", &**folder.code()] {
                assert!(!d.windows(s.len()).any(|w| w == s.as_bytes()), "{p:?}");
            }
        }
    };
    tokio::task::spawn_blocking(work).await.unwrap()
}
