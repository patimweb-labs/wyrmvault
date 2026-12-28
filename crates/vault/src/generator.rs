//! Passwords nobody has to think of. All chance comes from the system.
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Letters {
    pub length: usize,
    pub upper: bool,
    pub digits: bool,
    pub signs: bool,
    /// Leaves out what looks alike, such as l, I and 1.
    pub clear: bool,
}
impl Default for Letters {
    fn default() -> Self {
        Self {
            length: 20,
            upper: true,
            digits: true,
            signs: true,
            clear: false,
        }
    }
}
/// The long list of the EFF, CC BY 3.0 US.
fn words() -> &'static [&'static str] {
    static ALL: std::sync::OnceLock<Vec<&str>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| include_str!("../assets/eff.txt").lines().collect())
}
/// Every number below `n` is equally likely.
fn below(n: usize) -> usize {
    let n = n as u32;
    let most = u32::MAX - u32::MAX % n;
    loop {
        let mut b = [0; 4];
        // Without chance there must be no password.
        getrandom::fill(&mut b).expect("Zufall des Systems fehlt");
        let v = u32::from_le_bytes(b);
        if v < most {
            return (v % n) as usize;
        }
    }
}
fn kinds(l: &Letters) -> Vec<Vec<char>> {
    let mut all = vec![('a'..='z').collect::<Vec<_>>()];
    if l.upper {
        all.push(('A'..='Z').collect())
    }
    if l.digits {
        all.push(('0'..='9').collect())
    }
    if l.signs {
        all.push("!#$%&*+-./:;=?@_".chars().collect())
    }
    if l.clear {
        all.iter_mut()
            .for_each(|k| k.retain(|c| !"lI1O0o|".contains(*c)))
    }
    all
}
pub fn letters(l: &Letters) -> Zeroizing<String> {
    let kinds = kinds(l);
    let all: Vec<char> = kinds.concat();
    let length = l.length.clamp(kinds.len(), 256);
    // Drawn anew until every kind is in it: that keeps all results equally likely.
    loop {
        let s: String = (0..length).map(|_| all[below(all.len())]).collect();
        let s = Zeroizing::new(s);
        if kinds.iter().all(|k| s.chars().any(|c| k.contains(&c))) {
            return s;
        }
    }
}
pub fn phrase(count: usize, between: &str) -> Zeroizing<String> {
    let w = words();
    let all: Vec<_> = (0..count.clamp(3, 20)).map(|_| w[below(w.len())]).collect();
    all.join(between).into()
}
pub fn bits(l: &Letters) -> f64 {
    let n: usize = kinds(l).iter().map(Vec::len).sum();
    l.length as f64 * (n as f64).log2()
}
pub fn phrase_bits(count: usize) -> f64 {
    count as f64 * (words().len() as f64).log2()
}
/// 0 to 4, for passwords somebody thought of.
pub fn score(typed: &str) -> u8 {
    // It gets slow with long input, and more does not make it better.
    let short: String = typed.chars().take(100).collect();
    match short.is_empty() {
        true => 0,
        false => zxcvbn::zxcvbn(&short, &["wyrmvault", "keepass"]).score() as u8,
    }
}
#[test]
fn chance_is_fair_and_every_kind_is_there() {
    let l = Letters {
        length: 8,
        clear: true,
        ..Default::default()
    };
    for _ in 0..2000 {
        let s = letters(&l);
        assert_eq!(s.chars().count(), 8);
        assert!(!s.contains(['l', 'I', '1', 'O', '0', 'o']));
        assert!(s.contains(|c: char| c.is_ascii_digit()) && s.contains(|c: char| c.is_uppercase()));
    }
    let mut seen = [0; 10];
    (0..50_000).for_each(|_| seen[below(10)] += 1);
    assert!(seen.iter().all(|n| (4600..5400).contains(n)), "{seen:?}");
    assert_eq!(words().len(), 7776);
    assert_eq!(phrase(6, " ").split(' ').count(), 6);
    assert!(phrase_bits(6) > 77. && bits(&Letters::default()) > 120.);
    assert!(score("passwort1") < 2 && score(&phrase(6, " ")) == 4);
}
