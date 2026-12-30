//! Exports of others, all invented, with the fields that they really have.
use std::io::Write;
use wyrmvault_core::import::{Batch, read};
use wyrmvault_core::{Error, Extra, Key, Strength, Uuid, Vault};

fn vault(b: Batch) -> (Vault, Uuid) {
    let quick = Strength {
        memory: 1 << 20,
        rounds: 1,
    };
    let mut v = Vault::blank(Key::from_parts("x", None), "x", quick);
    let g = v.take_in(b).unwrap();
    let again = Vault::from_bytes(&v.to_bytes().unwrap(), Key::from_parts("x", None)).unwrap();
    assert!(v.equals(&again));
    (again, g)
}
fn id(v: &Vault, title: &str) -> Uuid {
    let i = v.items().into_iter().find(|i| i.title == title);
    i.unwrap_or_else(|| panic!("{title}")).id
}
fn field(v: &Vault, title: &str, name: &str) -> (String, bool) {
    for e in v.extras(id(v, title)).unwrap() {
        match e {
            Extra::Field {
                name: n,
                value,
                hidden,
            } if n == name => return (value.to_string(), hidden),
            _ => (),
        }
    }
    panic!("{title}: {name}")
}
fn group(v: &Vault, title: &str) -> String {
    let g = v.draft(id(v, title)).unwrap().group;
    v.groups().into_iter().find(|l| l.id == g).unwrap().name
}
const KEY: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgwNRVBLE7uEszGiPyhmeTT3Qk1acS83z1FOPla1bOZmihRANCAASprEXXDC0QCGUPgcVxF-aaLhaJ3AL9Q2bqBnlJ9LibAEQhaEWwYiuWKhy3GHszIkaBe2iaY5KA0OE98arE5Eta";

#[test]
fn bitwarden_with_everything() {
    let text = r#"{"encrypted":false,"folders":[{"id":"f1","name":"Einkauf/Bücher"}],"items":[
    {"id":"1","type":1,"name":"Laden","notes":"Zeile 1\nZeile 2","favorite":true,"folderId":"f1","reprompt":0,
     "fields":[{"name":"Kundennummer","value":"77","type":0},{"name":"PIN","value":"1234","type":1},{"name":"Password","value":"x","type":0},{"name":null,"value":null,"type":3}],
     "passwordHistory":[{"lastUsedDate":"2024-05-06T07:08:09.000Z","password":"alt"}],
     "login":{"uris":[{"match":null,"uri":"androidapp://org.example"},{"match":null,"uri":"https://laden.example"},{"uri":"https://shop.example"}],
       "username":"mia","password":"geheim","totp":"JBSWY3DPEHPK3PXP",
       "fido2Credentials":[{"credentialId":"6f1c0e2a-8b7d-4e55-9a10-2c3d4e5f6a7b","keyType":"public-key","keyAlgorithm":"ECDSA","keyCurve":"P-256","keyValue":"KEY","rpId":"laden.example","userHandle":"Nw","userName":"mia","counter":"0","discoverable":"true","creationDate":"2026-01-01T00:00:00.000Z"},
         {"credentialId":"b64.AAAA","keyAlgorithm":"ML-DSA-44","keyCurve":"","keyValue":"AAAA","rpId":"laden.example"}]}},
    {"id":"2","type":2,"name":"Zettel","notes":"nur Text","favorite":false,"folderId":null,"secureNote":{"type":0}},
    {"id":"3","type":3,"name":"Karte","notes":null,"card":{"cardholderName":"Mia","number":"4111","code":"123","expMonth":"4","expYear":"2030","brand":"Visa"}},
    {"id":"4","type":4,"name":"Ich","identity":{"firstName":"Mia","ssn":"99","phone":"555"}},
    {"id":"5","type":1,"name":"Steam","login":{"username":"m","password":"p","totp":"steam://ABC"}},
    {"id":"6","type":1,"name":"Weg","deletedDate":"2025-01-01T00:00:00.000Z","login":{"password":"x"}}]}"#;
    let b = read(text.replace("KEY", KEY).as_bytes()).unwrap();
    assert_eq!((b.from, b.rows.len(), b.skipped), ("Bitwarden", 5, 1));
    assert_eq!((b.passkeys(), b.lost), (1, 1));
    let (v, _) = vault(b);
    let d = v.draft(id(&v, "Laden")).unwrap();
    assert!(d.favourite && d.user == "mia" && *d.password == "geheim");
    assert!(d.url == "https://laden.example" && d.notes.contains('\n'));
    assert!(d.otp.contains("JBSWY3DPEHPK3PXP"));
    assert_eq!(group(&v, "Laden"), "Bücher");
    assert_eq!(group(&v, "Zettel"), "Bitwarden");
    assert_eq!(field(&v, "Laden", "PIN"), ("1234".into(), true));
    assert_eq!(field(&v, "Laden", "Kundennummer"), ("77".into(), false));
    // Never over the real one.
    assert_eq!(field(&v, "Laden", "Password 2"), ("x".into(), false));
    assert_eq!(field(&v, "Laden", "Passwort bis 2024-05-06").0, "alt");
    assert_eq!(field(&v, "Karte", "Number"), ("4111".into(), true));
    assert_eq!(field(&v, "Karte", "Cardholder name"), ("Mia".into(), false));
    assert_eq!(field(&v, "Ich", "Phone"), ("555".into(), false));
    assert_eq!(field(&v, "Steam", "TOTP"), ("steam://ABC".into(), true));
    let p = v.passkeys("laden.example");
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].1.id, "bxwOKot9TlWaECw9Tl9qew");
    // The other address counts as well.
    assert_eq!(v.logins("https://shop.example").len(), 1);
}
#[test]
fn one_password_packed() {
    let text = r#"{"accounts":[{"attrs":{},"vaults":[{"attrs":{"name":"Privat"},"items":[
      {"uuid":"a","favIndex":1,"state":"active","categoryUuid":"001","overview":{"title":"Laden","url":"https://a.example","urls":[{"label":"","url":"https://a.example"},{"label":"","url":"https://b.example"}],"tags":[]},
       "details":{"loginFields":[{"value":"mia","designation":"username","fieldType":"T"},{"value":"geheim","designation":"password","fieldType":"P"}],"notesPlain":"n",
         "sections":[{"title":"","fields":[{"title":"Code","id":"TOTP_1","value":{"totp":"JBSWY3DPEHPK3PXP"}},{"title":"Antwort","id":"x","value":{"concealed":"rot"}},{"title":"Seit","id":"y","value":{"date":1700000000}}]}]}}]}]}]}"#;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (name, data) in [("export.attributes", "{}"), ("export.data", text)] {
        z.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(data.as_bytes()).unwrap();
    }
    let b = read(&z.finish().unwrap().into_inner()).unwrap();
    assert_eq!(b.from, "1Password");
    let (v, _) = vault(b);
    let d = v.draft(id(&v, "Laden")).unwrap();
    assert!(d.user == "mia" && *d.password == "geheim" && d.favourite && !d.otp.is_empty());
    assert_eq!(group(&v, "Laden"), "Privat");
    assert_eq!(field(&v, "Laden", "Antwort"), ("rot".into(), true));
    assert_eq!(field(&v, "Laden", "Seit").0, "2023-11-14");
    assert_eq!(field(&v, "Laden", "KP2A_URL").0, "https://b.example");
}
#[test]
fn proton_and_enpass() {
    let b = read(br#"{"version":"1","encrypted":false,"vaults":{"v":{"name":"Haus","items":[
      {"state":1,"pinned":true,"data":{"metadata":{"name":"Laden","note":"n"},"type":"login","extraFields":[{"fieldName":"Frage","type":"hidden","data":{"content":"rot"}}],
        "content":{"itemUsername":"","itemEmail":"mia@example.org","password":"geheim","urls":["https://a.example"],"totpUri":"","passkeys":[{}]}}},
      {"state":2,"data":{"metadata":{"name":"Weg"},"type":"login","content":{}}}]}}}"#).unwrap();
    assert_eq!((b.skipped, b.lost), (1, 1));
    let (v, _) = vault(b);
    assert_eq!(v.draft(id(&v, "Laden")).unwrap().user, "mia@example.org");
    assert_eq!(field(&v, "Laden", "Frage"), ("rot".into(), true));
    let b = read(br#"{"folders":[{"uuid":"1","title":"Oben","parent_uuid":"2"},{"uuid":"2","title":"Kreis","parent_uuid":"1"}],"items":[
      {"title":"Laden","note":"","favorite":0,"template_type":"login.default","folders":["1"],"fields":[
       {"type":"email","label":"E-mail","value":"mia@example.org"},{"type":"password","label":"P","value":"geheim","sensitive":1},{"type":"url","label":"W","value":"a.example"}]}]}"#).unwrap();
    assert_eq!(b.from, "Enpass");
    let (v, _) = vault(b);
    let d = v.draft(id(&v, "Laden")).unwrap();
    assert!(d.user == "mia@example.org" && d.url == "a.example");
}
#[test]
fn tables_of_browsers_and_others() {
    let same = [
        // Chrome, Firefox, Apple, Bitwarden, LastPass, 1Password, Dashlane, NordPass, KeePassXC, RoboForm
        "name,url,username,password,note\na.example,https://a.example/x,mia,\"ge,heim\",n\n",
        "\u{feff}\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\"\n\"https://a.example/x\",\"mia\",\"ge,heim\",,\"\",\"{1}\"\nchrome://FirefoxAccounts,x,y,,,\n",
        "Title,URL,Username,Password,Notes,OTPAuth\na.example,https://a.example/x,mia,\"ge,heim\",,\n",
        "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\nHaus,,login,a.example,,,0,https://a.example/x,mia,\"ge,heim\",\n",
        "url,username,password,totp,extra,name,grouping,fav\nhttps://a.example/x,mia,\"ge,heim\",,,a.example,Haus,0\n",
        "Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes\na.example,https://a.example/x,mia,\"ge,heim\",,false,false,,\n",
        "username,username2,username3,title,password,note,url,category,otpUrl\nmia,,,a.example,\"ge,heim\",,https://a.example/x,,\n",
        "name,url,additional_urls,username,password,note,folder,type,custom_fields\na.example,https://a.example/x,[],mia,\"ge,heim\",,,password,[]\n",
        "\"Group\",\"Title\",\"Username\",\"Password\",\"URL\",\"Notes\",\"TOTP\"\n\"Root\",\"a.example\",\"mia\",\"ge,heim\",\"https://a.example/x\",\"\",\"\"\n",
        "Name,Url,MatchUrl,Login,Pwd,Note,Folder,RfFieldsV2\na.example,https://a.example/x,https://a.example,mia,\"ge,heim\",,/Haus,\n",
    ];
    for text in same {
        let (v, _) = vault(read(text.as_bytes()).unwrap_or_else(|e| panic!("{e}: {text}")));
        assert_eq!(v.items().len(), 1, "{text}");
        let d = v.draft(id(&v, "a.example")).unwrap();
        assert_eq!((&*d.user, &**d.password), ("mia", "ge,heim"), "{text}");
        assert_eq!(d.url, "https://a.example/x");
    }
    let b = read(b"url,username,password,totp,extra,name,grouping,fav\nhttp://sn,,,,nur Text,Zettel,A\\B,1\n").unwrap();
    let (v, _) = vault(b);
    let d = v.draft(id(&v, "Zettel")).unwrap();
    assert!(d.url.is_empty() && *d.notes == "nur Text" && d.favourite);
    assert_eq!(group(&v, "Zettel"), "B");
}
#[test]
fn what_cannot_be_read_says_so() {
    let why = |d: &[u8]| read(d).err();
    assert_eq!(
        why(br#"{"encrypted":true,"passwordProtected":true,"data":"2.x"}"#),
        Some(Error::Sealed)
    );
    assert_eq!(why(b"{\"items\":[]}"), Some(Error::Foreign));
    assert_eq!(why(b"eins,zwei\n1,2\n"), Some(Error::Foreign));
    assert_eq!(why(b""), Some(Error::Unreadable));
    assert_eq!(why(b"{\"items\":[{"), Some(Error::Unreadable));
    assert_eq!(why(b"PK\x03\x04kaputt"), Some(Error::Unreadable));
    assert_eq!(why("[".repeat(100_000).as_bytes()), Some(Error::Foreign));
    assert!(why(("{\"items\":".to_owned() + &"[".repeat(100_000)).as_bytes()).is_some());
}
