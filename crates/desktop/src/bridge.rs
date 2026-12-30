//! Tells the browsers of this user where the app is, so that the extension can
//! ask it. Nothing runs because of that until the extension asks.
use super::*;
use anyhow::{Context as _, Result};

const NAME: &str = "dev.patimweb.wyrmvault";
/// Name, folder on Linux below `.config`, on macOS below `Application Support`,
/// key on Windows, and the name as Flatpak.
type Browser = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);
const ALL: [Browser; 5] = [
    (
        "Chrome",
        "google-chrome",
        "Google/Chrome",
        r"Google\Chrome",
        "com.google.Chrome",
    ),
    (
        "Chromium",
        "chromium",
        "Chromium",
        "Chromium",
        "org.chromium.Chromium",
    ),
    (
        "Edge",
        "microsoft-edge",
        "Microsoft Edge",
        r"Microsoft\Edge",
        "com.microsoft.Edge",
    ),
    (
        "Brave",
        "BraveSoftware/Brave-Browser",
        "BraveSoftware/Brave-Browser",
        r"BraveSoftware\Brave-Browser",
        "com.brave.Browser",
    ),
    (
        "Firefox",
        "../.mozilla",
        "Mozilla",
        "Mozilla",
        "org.mozilla.firefox",
    ),
];
fn text(browser: &str, app: &str) -> String {
    let mut m = serde_json::json!({
        "name": NAME, "description": "WyrmVault", "type": "stdio", "path": app,
    });
    match browser {
        "Firefox" => m["allowed_extensions"] = serde_json::json!([browser::FIREFOX]),
        _ => m["allowed_origins"] = serde_json::json!([browser::CHROME]),
    }
    format!("{m:#}")
}
fn home() -> Result<PathBuf> {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    Ok(std::env::var_os(name).context("HOME")?.into())
}
/// Those that are there, and where they look for us.
#[cfg(not(windows))]
fn places(home: &std::path::Path) -> Vec<(&'static str, PathBuf)> {
    let mac = cfg!(target_os = "macos");
    let base = home.join(if mac {
        "Library/Application Support"
    } else {
        ".config"
    });
    let all = ALL.iter().filter_map(|b| {
        let dir = match (mac, b.0) {
            (true, _) => base.join(b.2),
            (_, "Firefox") => home.join(".mozilla"),
            _ => base.join(b.1),
        };
        let hosts = match (mac, b.0) {
            (false, "Firefox") => "native-messaging-hosts",
            _ => "NativeMessagingHosts",
        };
        dir.is_dir()
            .then(|| (b.0, dir.join(hosts).join(format!("{NAME}.json"))))
    });
    all.collect()
}
/// Browsers in a Flatpak may not start other programs.
fn shut_in(home: &std::path::Path) -> Vec<&'static str> {
    let there =
        |b: &&Browser| cfg!(target_os = "linux") && home.join(".var/app").join(b.4).is_dir();
    ALL.iter().filter(there).map(|b| b.0).collect()
}
#[cfg(not(windows))]
fn write(home: &std::path::Path, app: &str) -> Result<Vec<&'static str>> {
    let mut done = vec![];
    for (name, file) in places(home) {
        std::fs::create_dir_all(file.parent().context("Ordner")?)?;
        std::fs::write(file, text(name, app))?;
        done.push(name)
    }
    Ok(done)
}
#[cfg(windows)]
fn write(_: &std::path::Path, app: &str) -> Result<Vec<&'static str>> {
    let mut done = vec![];
    for b in ALL {
        let vendor = format!(r"Software\{}", b.3);
        let user = windows_registry::CURRENT_USER;
        if user.open(&vendor).is_err() {
            continue;
        }
        let file = profile_dir().join(format!("{NAME}.{}.json", b.0.to_lowercase()));
        std::fs::write(&file, text(b.0, app))?;
        user.create(format!(r"{vendor}\NativeMessagingHosts\{NAME}"))?
            .set_string("", file.to_string_lossy())?;
        done.push(b.0)
    }
    Ok(done)
}
impl App {
    pub(super) fn browser_settings(&mut self, ui: &mut Ui) {
        Self::caption(ui, "Browser");
        hint(
            ui,
            "Mit der Browser-Erweiterung füllt WyrmVault Logins aus und speichert Passkeys.",
        );
        let b = btn(icons::SERVER, "Mit Browsern verbinden", Tone::Plain);
        if ui.add(b).clicked() {
            let done = shell::login::program()
                .and_then(|app| Ok((write(&home()?, &app.to_string_lossy())?, home()?)));
            let text = match done {
                Ok((all, _)) if !all.is_empty() => tf("Verbunden: {}", &[&all.join(", ")]),
                Ok(_) => t("Kein passender Browser gefunden").into(),
                Err(e) => tf("Browser nicht verbunden: {}", &[&e.to_string()]),
            };
            self.say(text)
        }
        let shut = home().map(|h| shut_in(&h)).unwrap_or_default();
        if !shut.is_empty() {
            let text = "Als Flatpak installiert und deshalb nicht verbunden: {}";
            hint(ui, &tf(text, &[&shut.join(", ")]))
        }
    }
}
#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    #[test]
    fn only_browsers_that_are_there() {
        let dir = tempfile::tempdir().unwrap();
        assert!(write(dir.path(), "/x").unwrap().is_empty());
        let mac = cfg!(target_os = "macos");
        let base = if mac {
            "Library/Application Support/Google/Chrome"
        } else {
            ".config/google-chrome"
        };
        std::fs::create_dir_all(dir.path().join(base)).unwrap();
        std::fs::create_dir_all(dir.path().join(".var/app/com.brave.Browser")).unwrap();
        assert_eq!(write(dir.path(), "/a \"b\"/wyrmvault").unwrap(), ["Chrome"]);
        let file = dir.path().join(base).join("NativeMessagingHosts");
        let data = std::fs::read(file.join(format!("{NAME}.json"))).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(v["path"], "/a \"b\"/wyrmvault");
        assert_eq!(v["allowed_origins"][0], browser::CHROME);
        assert_eq!(shut_in(dir.path()).len(), usize::from(!mac));
    }
}
