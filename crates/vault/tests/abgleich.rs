//! Two devices change the same vault without knowing of each other.
use wyrmvault_core::{Draft, Error, Key, Strength, Uuid, Vault};

const WORD: &str = "nur zum Testen gedacht";
const QUICK: Strength = Strength {
    memory: 1 << 20,
    rounds: 1,
};
fn draft(v: &Vault, title: &str, password: &str) -> Draft {
    Draft {
        title: title.into(),
        password: password.to_owned().into(),
        group: v.root(),
        ..Default::default()
    }
}
fn key(word: &str) -> Key {
    Key::from_parts(word, None)
}
/// Over the wire and back, as between two devices.
fn sent(v: &Vault) -> Vault {
    Vault::from_bytes(&v.to_bytes().unwrap(), key(WORD)).unwrap()
}
fn start(titles: &[&str]) -> (Vault, Vec<Uuid>) {
    let d = tempfile::tempdir().unwrap();
    let mut v = Vault::create(&d.path().join("a.kdbx"), WORD, None, "Prüfung", QUICK).unwrap();
    let ids = titles
        .iter()
        .map(|t| v.add(&draft(&v, t, "alt")).unwrap())
        .collect();
    (sent(&v), ids)
}
fn set(v: &mut Vault, id: Uuid, password: &str) {
    let mut d = v.draft(id).unwrap();
    d.password = password.to_owned().into();
    v.change(id, &d).unwrap()
}
fn words(v: &Vault) -> Vec<(String, String)> {
    let all = v.items().into_iter().filter(|i| !i.binned);
    all.map(|i| (i.title, v.draft(i.id).unwrap().password.to_string()))
        .collect()
}
fn pair(a: &str, b: &str) -> (String, String) {
    (a.into(), b.into())
}
#[test]
fn bytes_hold_everything() {
    let (v, _) = start(&["a", "b"]);
    assert!(sent(&v).equals(&v));
    let wrong = Vault::from_bytes(&v.to_bytes().unwrap(), key("falsch"));
    assert_eq!(wrong.err(), Some(Error::Password));
}
#[test]
fn different_entries_come_together() {
    let (base, ids) = start(&["a", "b", "c"]);
    let (mut a, mut b) = (sent(&base), sent(&base));
    set(&mut a, ids[0], "von A");
    set(&mut b, ids[1], "von B");
    b.add(&draft(&b, "neu", "B")).unwrap();
    assert_eq!(a.absorb(&b, Some(&base)), Ok(0));
    let want = [
        pair("a", "von A"),
        pair("b", "von B"),
        pair("c", "alt"),
        pair("neu", "B"),
    ];
    assert_eq!(words(&a), want);
    // A second time nothing happens any more.
    let before = a.revision();
    assert_eq!(a.absorb(&b, Some(&base)), Ok(0));
    assert_eq!(a.revision(), before);
    assert!(sent(&a).equals(&a));
}
/// A clock that is wrong must not decide what counts.
#[test]
fn the_only_change_counts_whatever_the_clock_says() {
    let (base, ids) = start(&["a", "b"]);
    let mut early = sent(&base);
    set(&mut early, ids[0], "Uhr geht nach");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    // Later here, but only the place of the entry has changed.
    let mut a = sent(&base);
    set(&mut a, ids[1], "von A");
    assert_eq!(a.absorb(&early, Some(&base)), Ok(0));
    assert_eq!(words(&a), [pair("a", "Uhr geht nach"), pair("b", "von A")]);
}
#[test]
fn both_versions_of_one_entry_stay() {
    for with_base in [true, false] {
        let (base, ids) = start(&["Bank"]);
        let (mut a, mut b) = (sent(&base), sent(&base));
        set(&mut a, ids[0], "von A");
        set(&mut b, ids[0], "von B");
        assert_eq!(a.absorb(&b, with_base.then_some(&base)), Ok(1));
        let all = words(&a);
        let mut passwords: Vec<_> = all.iter().map(|w| w.1.as_str()).collect();
        passwords.sort();
        assert_eq!(passwords, ["von A", "von B"]);
        assert_eq!(all[1].0, "Bank (andere Fassung)");
        // The same news again does not make a third one.
        assert_eq!(a.absorb(&b, with_base.then_some(&base)), Ok(0));
        assert_eq!(words(&a).len(), 2);
    }
}
/// Several changes within one second, and then the same news again and again.
#[test]
fn history_does_not_grow_by_itself() {
    let (base, ids) = start(&["a"]);
    let (mut a, mut b) = (sent(&base), sent(&base));
    for i in 0..4 {
        set(&mut a, ids[0], &format!("A{i}"));
        set(&mut b, ids[0], &format!("B{i}"));
    }
    a.absorb(&b, Some(&base)).unwrap();
    let (states, rev) = (a.earlier(ids[0]).unwrap().len(), a.revision());
    for _ in 0..10 {
        a.absorb(&b, Some(&base)).unwrap();
        let same = sent(&a);
        a.absorb(&same, Some(&same)).unwrap();
        assert_eq!(b.absorb(&a, None), Ok(0));
    }
    assert_eq!(
        (a.earlier(ids[0]).unwrap().len(), a.revision()),
        (states, rev)
    );
    assert!(b.earlier(ids[0]).unwrap().len() <= 8);
    let known = b.revision();
    b.absorb(&sent(&a), Some(&base)).unwrap();
    assert_eq!(b.revision(), known);
}
#[test]
fn an_old_state_changes_nothing() {
    let (base, ids) = start(&["a", "b"]);
    let mut a = sent(&base);
    set(&mut a, ids[0], "neu");
    a.delete(ids[1]).unwrap();
    a.delete(ids[1]).unwrap();
    let before = a.revision();
    for b in [None, Some(&base)] {
        assert_eq!(a.absorb(&base, b), Ok(0));
        assert_eq!((words(&a), a.revision()), (vec![pair("a", "neu")], before));
    }
    // The other way round it learns everything.
    let mut old = sent(&base);
    assert_eq!(old.absorb(&a, None), Ok(0));
    assert_eq!(words(&old), [pair("a", "neu")]);
}
#[test]
fn a_change_wins_against_deleting() {
    for deleted_here in [true, false] {
        let (base, ids) = start(&["a", "b"]);
        let (mut a, mut b) = (sent(&base), sent(&base));
        set(&mut a, ids[0], "gebraucht");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        for _ in 0..2 {
            b.delete(ids[0]).unwrap();
            b.delete(ids[1]).unwrap();
        }
        if deleted_here {
            std::mem::swap(&mut a, &mut b)
        }
        assert_eq!(a.absorb(&b, Some(&base)), Ok(0));
        assert_eq!(words(&a), [pair("a", "gebraucht")], "{deleted_here}");
    }
}
/// The other device lives an hour ahead.
#[test]
fn a_fast_clock_does_not_bring_things_back() {
    let (mut base, ids) = start(&["weg", "Papierkorb", "bleibt"]);
    base.shift_times(3600);
    let base = sent(&base);
    let mut a = sent(&base);
    a.delete(ids[0]).unwrap();
    a.delete(ids[0]).unwrap();
    a.delete(ids[1]).unwrap();
    for _ in 0..2 {
        assert_eq!(a.absorb(&base, Some(&base)), Ok(0));
        assert_eq!(words(&a), [pair("bleibt", "alt")]);
    }
    let mut b = sent(&base);
    set(&mut b, ids[2], "von B");
    assert_eq!(b.absorb(&a, Some(&base)), Ok(0));
    assert_eq!(words(&b), [pair("bleibt", "von B")]);
}
#[test]
fn attachments_and_links_travel() {
    let (base, ids) = start(&["a"]);
    let (mut a, mut b) = (sent(&base), sent(&base));
    b.attach(ids[0], "Foto.png", vec![7; 5000]).unwrap();
    b.set_link(Some("geheim")).unwrap();
    set(&mut a, ids[0], "von A");
    assert_eq!(a.absorb(&b, Some(&base)), Ok(1));
    let there = a.items().into_iter().map(|i| i.id);
    let files = there.filter(|i| a.attachment(*i, "Foto.png") == Ok(vec![7; 5000]));
    assert_eq!(files.count(), 1);
    assert_eq!(a.link(), Some("geheim"));
    assert_eq!(sent(&a).link(), Some("geheim"));
}
#[test]
fn a_new_password_reaches_the_other_device() {
    let (base, ids) = start(&["a"]);
    let (mut a, mut b) = (sent(&base), sent(&base));
    b.set_password("ein anderes Wort").unwrap();
    set(&mut b, ids[0], "von B");
    let bytes = b.to_bytes().unwrap();
    assert_eq!(a.sibling(&bytes, None).err(), Some(Error::Password));
    let new = key("ein anderes Wort");
    let other = a.sibling(&bytes, Some(&new)).unwrap();
    a.add(&draft(&a, "neu", "A")).unwrap();
    assert_eq!(a.absorb(&other, Some(&base)), Ok(0));
    assert!(a.is_password("ein anderes Wort"));
    assert_eq!(words(&a), [pair("a", "von B"), pair("neu", "A")]);
    // Who changed it can still read what others wrote with the old one.
    assert!(b.sibling(&base.to_bytes().unwrap(), None).is_ok());
}
#[test]
fn strange_vaults_are_not_mixed() {
    let ((mut a, _), (b, _)) = (start(&["a"]), start(&["b"]));
    assert_eq!(a.absorb(&b, None), Err(Error::Check));
    assert_eq!(words(&a), [pair("a", "alt")]);
}
/// Many random days on two devices. No password that somebody typed may be
/// missing, unless its entry was deleted for good.
#[test]
fn nothing_gets_lost_in_many_random_days() {
    let mut seed = 7u64;
    let mut dice = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for round in 0..40 {
        let (mut base, _) = start(&["a", "b", "c"]);
        let mut both = [sent(&base), sent(&base)];
        let mut n = 0;
        for _ in 0..3 {
            let mut typed = vec![];
            for (who, v) in both.iter_mut().enumerate() {
                for _ in 0..dice(5) {
                    let all = v.items();
                    let one = (!all.is_empty()).then(|| all[dice(all.len())].id);
                    n += 1;
                    let word = format!("{who}-{n}");
                    match (dice(6), one) {
                        (0..=2, Some(id)) => set(v, id, &word),
                        (3, Some(id)) => {
                            v.delete(id).unwrap();
                            continue;
                        }
                        (4, Some(id)) => {
                            let g = v.add_group(v.root(), &word).unwrap();
                            let mut d = v.draft(id).unwrap();
                            (d.group, d.password) = (g, word.clone().into());
                            v.change(id, &d).unwrap()
                        }
                        _ => {
                            v.add(&draft(v, &word, &word)).unwrap();
                        }
                    }
                    typed.push((who, word));
                }
            }
            let [a, b] = &mut both;
            // What each of them still had before they met.
            let held = |v: &Vault, w: &str| {
                v.items().iter().any(|i| {
                    *v.draft(i.id).unwrap().password == *w
                        || v.earlier(i.id).unwrap().iter().any(|e| *e.1 == *w)
                })
            };
            let had: Vec<_> = typed
                .iter()
                .filter(|(who, w)| held([&*a, &*b][*who], w))
                .collect();
            a.absorb(&sent(b), Some(&base)).unwrap();
            for (_, w) in had {
                assert!(held(a, w), "round {round}: {w}");
            }
            let common = sent(a);
            assert!(common.equals(a));
            b.adopt(&common).unwrap();
            assert!(b.equals(a));
            base = common;
        }
    }
}
