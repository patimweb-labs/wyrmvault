//! Codes as an authenticator shows them (RFC 6238). They are kept in the field
//! KeePassXC uses as well.
use crate::store::{Error, Result};
use keepass::db::TOTP;
use zeroize::Zeroizing;

#[derive(Clone, PartialEq, Eq)]
pub struct Code {
    pub digits: Zeroizing<String>,
    /// Seconds until the next one, and how long each is good for.
    pub left: u64,
    pub period: u64,
}
/// Takes what a site shows: the link inside its QR code, or the key as text.
/// The result says everything, because programs differ in what they assume.
pub fn tidy(typed: &str, name: &str) -> Result<Zeroizing<String>> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Ok(Default::default());
    }
    let mut link = Zeroizing::new(typed.to_owned());
    if !typed.contains("://") {
        let mut key = Zeroizing::new(typed.to_uppercase());
        key.retain(|c| !c.is_whitespace() && c != '-' && c != '=');
        let fine = |c: char| c.is_ascii_uppercase() || ('2'..='7').contains(&c);
        if key.len() < 8 || !key.chars().all(fine) {
            return Err(Error::Otp);
        }
        let name: String = name
            .bytes()
            .map(|b| match b.is_ascii_alphanumeric() {
                true => (b as char).to_string(),
                false => format!("%{b:02X}"),
            })
            .collect();
        *link = format!("otpauth://totp/{name}?secret={}", *key);
    }
    let lower = link.to_ascii_lowercase();
    // Others count instead of looking at the clock, or have codes of their own.
    if !lower.starts_with("otpauth://totp/") || lower.contains("encoder=steam") {
        return Err(Error::Otp);
    }
    // The usual ones. Our library would assume eight digits.
    for (what, usual) in [("digits=", "6"), ("period=", "30")] {
        if !lower.contains(&format!("?{what}")) && !lower.contains(&format!("&{what}")) {
            link.push_str(&format!("&{what}{usual}"))
        }
    }
    read(&link).ok_or(Error::Otp)?;
    Ok(link)
}
fn read(link: &str) -> Option<TOTP> {
    let t: TOTP = link.parse().ok()?;
    // Anything else would be a trap for the calculation.
    let fine = (6..=8).contains(&t.digits) && (5..=600).contains(&t.period);
    (fine && t.get_secret().len() >= 8).then_some(t)
}
pub fn code(link: &str, unix: u64) -> Option<Code> {
    let c = read(&tidy(link, "").ok()?)?.value_at(unix);
    Some(Code {
        left: c.valid_for.as_secs(),
        period: c.period.as_secs(),
        digits: c.code.into(),
    })
}
pub fn code_now(link: &str) -> Option<Code> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    code(link, now.ok()?.as_secs())
}
/// The link in a QR code, from grey pixels.
pub fn from_picture(width: usize, height: usize, grey: &[u8]) -> Result<Zeroizing<String>> {
    // More is no screenshot, and would only keep the computer busy.
    if width * height > 80_000_000 || grey.len() != width * height || grey.is_empty() {
        return Err(Error::Qr);
    }
    let mut img =
        rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| grey[y * width + x]);
    let all = img.detect_grids();
    let mut texts = all
        .iter()
        .filter_map(|g| g.decode().ok())
        .map(|(_, s)| Zeroizing::new(s));
    let found = texts.find(|s| s.to_ascii_lowercase().starts_with("otpauth://"));
    tidy(&found.ok_or(Error::Qr)?, "")
}
#[cfg(test)]
mod tests {
    use super::*;
    /// From RFC 6238, appendix B.
    #[test]
    fn codes_are_those_of_the_standard() {
        let link = |n: usize, how: &str| {
            let key: String = "1234567890".chars().cycle().take(n).collect();
            let key = base32(key.as_bytes());
            format!("otpauth://totp/x?secret={key}&digits=8&algorithm={how}")
        };
        let all = [
            (59, "94287082", "46119246", "90693936"),
            (1111111109, "07081804", "68084774", "25091201"),
            (20000000000, "65353130", "77737706", "47863826"),
        ];
        for (at, a, b, c) in all {
            for (n, how, want) in [(20, "SHA1", a), (32, "SHA256", b), (64, "SHA512", c)] {
                assert_eq!(*code(&link(n, how), at).unwrap().digits, want, "{how} {at}");
            }
        }
    }
    fn base32(b: &[u8]) -> String {
        let bits: String = b.iter().map(|b| format!("{b:08b}")).collect();
        let all = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
        bits.as_bytes()
            .chunks(5)
            .map(|c| {
                let s = format!("{:0<5}", std::str::from_utf8(c).unwrap());
                all[usize::from_str_radix(&s, 2).unwrap()] as char
            })
            .collect()
    }
    #[test]
    fn keys_come_in_many_forms() {
        let want = code("otpauth://totp/a?secret=JBSWY3DPEHPK3PXP&digits=6", 1000).unwrap();
        assert_eq!((want.digits.len(), want.left, want.period), (6, 20, 30));
        for s in [
            "JBSWY3DPEHPK3PXP",
            " jbsw y3dp ehpk 3pxp ",
            "JBSW-Y3DP-EHPK-3PXP",
        ] {
            let link = tidy(s, "Größe & Co").unwrap();
            assert!(link.contains("digits=6") && link.contains("period=30"));
            assert!(code(&link, 1000).unwrap() == want, "{s}");
        }
        let bad = [
            "kurz",
            "JBSWY3DPEHPK3PX1",
            "https://example.org",
            "otpauth://hotp/a?secret=JBSWY3DPEHPK3PXP&counter=1",
            "otpauth://totp/a?secret=JBSWY3DPEHPK3PXP&period=0",
            "otpauth://totp/a?secret=JBSWY3DPEHPK3PXP&digits=4000000000",
            "otpauth://totp/a?digits=6",
        ];
        for s in bad {
            assert!(
                tidy(s, "") == Err(Error::Otp) && code(s, 1).is_none(),
                "{s}"
            );
        }
        assert!(tidy("  ", "").unwrap().is_empty());
    }
    #[test]
    fn pictures_with_a_code_are_read() {
        let link = "otpauth://totp/Beispiel:ada?secret=JBSWY3DPEHPK3PXP&issuer=Beispiel";
        let qr = qrcode::QrCode::new(link).unwrap();
        let (n, dark) = (qr.width(), qr.to_colors());
        let (size, zoom) = ((n + 8) * 5, 5);
        let mut grey = vec![255u8; size * size];
        for (i, p) in grey.iter_mut().enumerate() {
            let (x, y) = (i % size / zoom, i / size / zoom);
            let inside = (4..n + 4).contains(&x) && (4..n + 4).contains(&y);
            if inside && dark[(y - 4) * n + x - 4] == qrcode::Color::Dark {
                *p = 20
            }
        }
        let got = from_picture(size, size, &grey).unwrap();
        assert!(got.starts_with(link) && code(&got, 1).is_some());
        assert!(from_picture(9, 9, &[255; 81]) == Err(Error::Qr));
        assert!(from_picture(9, 9, &[0; 3]) == Err(Error::Qr));
    }
}
