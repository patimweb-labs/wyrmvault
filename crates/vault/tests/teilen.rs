//! Two people with a folder in common, without a network in between.
use wyrmvault_core::{Draft, Key, Strength, Uuid, Vault, Zeroizing};

const LINK: &str = "https://a.example/#1.abc";
fn person(name: &str) -> Vault {
    let quick = Strength {
        memory: 1 << 20,
        rounds: 1,
    };
    Vault::blank(Key::from_parts(name, None), name, quick)
}
fn draft(group: Uuid, title: &str, password: &str) -> Draft {
    Draft {
        title: title.into(),
        password: Zeroizing::new(password.into()),
        group,
        ..Default::default()
    }
}
/// What is written comes back the same, on every way.
fn again(v: &Vault, key: &str) -> Vault {
    let n = Vault::from_bytes(&v.to_bytes().unwrap(), Key::from_parts(key, None)).unwrap();
    assert!(v.equals(&n));
    n
}
fn trade(v: &mut Vault, g: Uuid, s: &mut Vault) {
    v.exchange(g, s).unwrap();
    // The second time there is nothing left to do.
    let rev = v.revision();
    assert!(!v.exchange(g, s).unwrap());
    assert_eq!(v.revision(), rev);
    *s = again(s, "x");
}
fn words(v: &Vault, g: Uuid) -> Vec<(String, String)> {
    let all = v.items().into_iter().filter(|i| i.group == g);
    let mut all: Vec<_> = all
        .map(|i| (i.title, v.draft(i.id).unwrap().password.to_string()))
        .collect();
    all.sort();
    all
}
fn set(v: &mut Vault, id: Uuid, password: &str) {
    let mut d = v.draft(id).unwrap();
    d.password = Zeroizing::new(password.into());
    v.change(id, &d).unwrap()
}
fn both() -> (Vault, Uuid, Vault, Uuid, Vault, Uuid) {
    let (mut a, mut b, mut s) = (person("a"), person("b"), Vault::shared("x", "Zusammen"));
    let ga = a.add_group(a.root(), "Zusammen").unwrap();
    let id = a.add(&draft(ga, "Laden", "1")).unwrap();
    a.add(&draft(a.root(), "Privat", "geheim")).unwrap();
    a.share(ga, LINK).unwrap();
    trade(&mut a, ga, &mut s);
    let gb = b.join("Zusammen", LINK).unwrap();
    trade(&mut b, gb, &mut s);
    (a, ga, b, gb, s, id)
}
fn pair(a: &str, b: &str) -> (String, String) {
    (a.into(), b.into())
}
#[test]
fn only_the_folder_reaches_the_other_person() {
    let (a, ga, mut b, gb, s, _) = both();
    assert_eq!(words(&b, gb), [pair("Laden", "1")]);
    assert_eq!((b.items().len(), s.items().len()), (1, 1));
    assert_eq!(b.join("Zusammen", LINK).unwrap(), gb);
    assert_eq!(b.folders().len(), 1);
    assert_eq!(a.folder_of(ga), Some(ga));
    assert_eq!(a.folder_of(a.root()), None);
    // Its link goes along with the own vault to the own devices.
    assert_eq!(again(&b, "b").folders(), b.folders());
}
#[test]
fn not_everything_can_be_shared() {
    let (mut a, ga, ..) = both();
    let within = a.add_group(ga, "Unten").unwrap();
    let above = a.add_group(a.root(), "Oben").unwrap();
    assert!(a.may_share(above) && !a.may_share(a.root()));
    assert!(!a.may_share(ga) && !a.may_share(within));
    let e = a.add(&draft(above, "x", "x")).unwrap();
    a.delete(e).unwrap();
    let bin = a.groups().into_iter().find(|g| g.bin).unwrap().id;
    assert!(!a.may_share(bin));
}
#[test]
fn changes_go_both_ways_with_what_was_before() {
    let (mut a, ga, mut b, gb, mut s, id) = both();
    set(&mut b, id, "2");
    b.add(&draft(gb, "Kino", "k")).unwrap();
    // Wrong clocks do not matter.
    b.shift_times(-7200);
    trade(&mut b, gb, &mut s);
    trade(&mut a, ga, &mut s);
    assert_eq!(words(&a, ga), [pair("Kino", "k"), pair("Laden", "2")]);
    set(&mut a, id, "3");
    trade(&mut a, ga, &mut s);
    trade(&mut b, gb, &mut s);
    assert_eq!(words(&b, gb), [pair("Kino", "k"), pair("Laden", "3")]);
    for v in [&a, &b] {
        let old = v.earlier(id).unwrap().into_iter().map(|e| e.1.to_string());
        let mut old: Vec<_> = old.collect();
        old.sort();
        assert_eq!(old, ["1", "2"]);
    }
}
#[test]
fn both_versions_stay_when_nobody_knew() {
    let (mut a, ga, mut b, gb, mut s, id) = both();
    set(&mut a, id, "von a");
    set(&mut b, id, "von b");
    trade(&mut a, ga, &mut s);
    trade(&mut b, gb, &mut s);
    trade(&mut a, ga, &mut s);
    assert_eq!(words(&a, ga), words(&b, gb));
    let all: Vec<_> = words(&a, ga).into_iter().map(|w| w.1).collect();
    assert_eq!(all.len(), 2);
    assert!(all.contains(&"von a".into()) && all.contains(&"von b".into()));
}
#[test]
fn taken_out_and_brought_back() {
    let (mut a, ga, mut b, gb, mut s, id) = both();
    // Into the private part: the other one finds it in the bin.
    let mut d = a.draft(id).unwrap();
    d.group = a.root();
    a.change(id, &d).unwrap();
    trade(&mut a, ga, &mut s);
    trade(&mut b, gb, &mut s);
    assert_eq!(words(&b, gb), []);
    assert!(b.items().iter().any(|i| i.id == id && i.binned));
    assert_eq!(a.draft(id).unwrap().group, a.root());
    // And back, by the other one.
    let mut d = b.draft(id).unwrap();
    d.group = gb;
    b.change(id, &d).unwrap();
    trade(&mut b, gb, &mut s);
    trade(&mut a, ga, &mut s);
    assert_eq!(words(&a, ga), [pair("Laden", "1")]);
    // For good, while the other one was away.
    b.delete(id).unwrap();
    b.delete(id).unwrap();
    trade(&mut b, gb, &mut s);
    trade(&mut a, ga, &mut s);
    assert!(a.items().iter().any(|i| i.id == id && i.binned));
}
#[test]
fn a_change_wins_against_taking_out() {
    let (mut a, ga, mut b, gb, mut s, id) = both();
    a.delete(id).unwrap();
    trade(&mut a, ga, &mut s);
    set(&mut b, id, "neu");
    b.shift_times(5);
    trade(&mut b, gb, &mut s);
    trade(&mut a, ga, &mut s);
    assert_eq!(words(&a, ga), [pair("Laden", "neu")]);
}
#[test]
fn leaving_keeps_the_entries_and_coming_back_deletes_nothing() {
    let (mut a, ga, mut b, gb, mut s, id) = both();
    b.unshare(gb).unwrap();
    assert_eq!(words(&b, gb), [pair("Laden", "1")]);
    b.delete(id).unwrap();
    b.delete(id).unwrap();
    b.shift_times(-10);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let gb = b.join("Zusammen", LINK).unwrap();
    trade(&mut b, gb, &mut s);
    trade(&mut a, ga, &mut s);
    assert_eq!(words(&a, ga), [pair("Laden", "1")]);
    assert_eq!(words(&b, gb), [pair("Laden", "1")]);
}
#[test]
fn files_travel_and_favourites_do_not() {
    let (mut a, ga, mut b, gb, mut s, id) = both();
    a.attach(id, "plan.txt", vec![7; 9000]).unwrap();
    let mut d = a.draft(id).unwrap();
    d.favourite = true;
    a.change(id, &d).unwrap();
    trade(&mut a, ga, &mut s);
    trade(&mut b, gb, &mut s);
    assert_eq!(b.attachment(id, "plan.txt").unwrap(), vec![7; 9000]);
    assert!(!b.draft(id).unwrap().favourite);
    // Many changes do not carry the file along each time.
    for i in 0..8 {
        set(&mut b, id, &i.to_string());
        trade(&mut b, gb, &mut s);
        trade(&mut a, ga, &mut s);
    }
    assert!(a.draft(id).unwrap().favourite);
    assert_eq!(a.attachment(id, "plan.txt").unwrap(), vec![7; 9000]);
    assert!(again(&a, "a").equals(&a));
}
#[test]
fn moves_from_one_folder_to_another() {
    let (mut a, g1, mut b, h1, mut s1, id) = both();
    let mut s2 = Vault::shared("x", "Zwei");
    let g2 = a.add_group(a.root(), "Zwei").unwrap();
    a.share(g2, "https://a.example/#1.zwei").unwrap();
    let h2 = b.join("Zwei", "https://a.example/#1.zwei").unwrap();
    let mut d = a.draft(id).unwrap();
    d.group = g2;
    a.change(id, &d).unwrap();
    for _ in 0..2 {
        for (v, one, two) in [(&mut a, g1, g2), (&mut b, h1, h2)] {
            v.exchange(two, &mut s2).unwrap();
            v.exchange(one, &mut s1).unwrap();
        }
    }
    assert_eq!((words(&a, g1), words(&b, h1)), (vec![], vec![]));
    assert_eq!(words(&a, g2), [pair("Laden", "1")]);
    assert_eq!(words(&b, h2), [pair("Laden", "1")]);
}
/// Two devices of one person get the news on both ways.
#[test]
fn own_devices_and_others_at_once() {
    let (mut a, ga, mut b, gb, mut s, id) = both();
    let base = a.clone();
    let mut a2 = a.clone();
    set(&mut b, id, "2");
    trade(&mut b, gb, &mut s);
    trade(&mut a, ga, &mut s);
    trade(&mut a2, ga, &mut s);
    let other = a2.add(&draft(ga, "Zoo", "z")).unwrap();
    assert_eq!(a2.absorb(&a, Some(&base)).unwrap(), 0);
    trade(&mut a2, ga, &mut s);
    assert_eq!(a.absorb(&a2, Some(&base)).unwrap(), 0);
    trade(&mut a, ga, &mut s);
    trade(&mut b, gb, &mut s);
    assert!(b.draft(other).is_ok());
    assert_eq!(words(&b, gb), [pair("Laden", "2"), pair("Zoo", "z")]);
    assert_eq!(words(&a, ga), words(&b, gb));
    assert_eq!(words(&a2, ga), words(&b, gb));
}
/// Whatever two people do: they agree in the end, and every password that was
/// ever typed is still somewhere.
#[test]
fn nothing_gets_lost_in_many_random_days() {
    let mut seed = 7u64;
    let mut dice = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for round in 0..60 {
        let (a, ga, b, gb, mut s, _) = both();
        let mut all = [(a, ga), (b, gb)];
        let mut typed = vec!["1".to_owned()];
        for step in 0..14 {
            let (v, g) = &mut all[dice(2)];
            let ids: Vec<_> = v
                .items()
                .into_iter()
                .filter(|i| i.title != "Privat")
                .collect();
            let word = format!("{round}-{step}");
            match dice(7) {
                0 => {
                    v.add(&draft(*g, &format!("E{step}"), &word)).unwrap();
                    typed.push(word)
                }
                1 | 2 if !ids.is_empty() => {
                    set(v, ids[dice(ids.len())].id, &word);
                    typed.push(word)
                }
                3 if !ids.is_empty() => {
                    let i = &ids[dice(ids.len())];
                    if !i.binned {
                        v.delete(i.id).unwrap();
                    }
                }
                4 if !ids.is_empty() => {
                    let id = ids[dice(ids.len())].id;
                    let mut d = v.draft(id).unwrap();
                    d.group = if dice(2) == 0 { *g } else { v.root() };
                    v.change(id, &d).unwrap()
                }
                5 => v.shift_times([-60, 60][dice(2)]),
                _ => {
                    v.exchange(*g, &mut s).unwrap();
                }
            }
        }
        for _ in 0..3 {
            for (v, g) in &mut all {
                v.exchange(*g, &mut s).unwrap();
            }
        }
        let [(a, ga), (b, gb)] = &all;
        assert_eq!(words(a, *ga), words(b, *gb), "round {round}");
        for w in &typed {
            let somewhere = [a, b].iter().any(|v| {
                v.items().iter().any(|i| {
                    let old = v.earlier(i.id).unwrap();
                    *v.draft(i.id).unwrap().password == *w || old.iter().any(|o| *o.1 == *w)
                })
            });
            assert!(somewhere, "round {round}: {w} is gone");
        }
        again(a, "a");
        again(b, "b");
    }
}
#[test]
fn a_passkey_is_for_both() {
    let (mut a, ga, mut b, gb, mut s, id) = both();
    let p = wyrmvault_core::Passkey {
        site: "laden.example".into(),
        user: "mia".into(),
        id: "AAAA".into(),
        handle: "Nw".into(),
        key: Zeroizing::new("-----BEGIN PRIVATE KEY-----\nAA==\n".into()),
    };
    a.add_passkey(Some(id), &p).unwrap();
    assert!(a.add_passkey(Some(id), &p).is_err());
    // Editing the entry leaves it alone.
    set(&mut a, id, "2");
    trade(&mut a, ga, &mut s);
    trade(&mut b, gb, &mut s);
    let b = again(&b, "b");
    let all = b.passkeys("laden.example");
    assert!(all.len() == 1 && all[0].1 == p);
    assert!(b.passkeys("example").is_empty());
}
