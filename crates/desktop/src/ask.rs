//! File dialogs in a process of their own. The one with the vault forbids others
//! to look into it, and the desktop then refuses to open dialogs for it. This
//! way the dialog, with all that it loads, is also kept away from the secrets.
use std::path::PathBuf;

pub enum What {
    Import,
    Vault,
    NewVault,
    Key,
    NewKey,
}
impl What {
    fn name(&self) -> &'static str {
        match self {
            Self::Import => "import",
            Self::Vault => "vault",
            Self::NewVault => "new-vault",
            Self::Key => "key",
            Self::NewKey => "new-key",
        }
    }
}
pub const FLAG: &str = "--ask";

pub fn ask(what: What, folder: PathBuf, name: &str) -> Option<PathBuf> {
    let mut c = std::process::Command::new(std::env::current_exe().ok()?);
    c.args([FLAG, what.name()]).arg(folder).arg(name);
    let out = c.stderr(std::process::Stdio::null()).output().ok()?;
    serde_json::from_slice(&out.stdout).ok()?
}
/// The other side.
pub fn answer(mut args: impl Iterator<Item = std::ffi::OsString>) {
    let what = args.next().unwrap_or_default();
    let folder = args.next().unwrap_or_default();
    let name = args.next().unwrap_or_default();
    let (name, d) = (name.to_string_lossy(), rfd::FileDialog::new());
    let d = d.set_directory(folder);
    let picked = match what.to_str() {
        Some("import") => d
            .add_filter("JSON, CSV, 1PUX, ZIP", &["json", "csv", "1pux", "zip"])
            .pick_file(),
        Some("vault") => d.add_filter("KDBX", &["kdbx"]).pick_file(),
        Some("new-vault") => d
            .add_filter("KDBX", &["kdbx"])
            .set_file_name(name)
            .save_file()
            .map(|p| p.with_extension("kdbx")),
        Some("key") => d.pick_file(),
        Some("new-key") => d.set_file_name(name).save_file(),
        _ => None,
    };
    if let Ok(s) = serde_json::to_string(&picked) {
        println!("{s}")
    }
}
/// No other program of the same user may read the memory, and none of it
/// gets written to the disk after a crash.
pub fn shield() {
    #[cfg(unix)]
    unsafe {
        let none = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        libc::setrlimit(libc::RLIMIT_CORE, &none);
        #[cfg(target_os = "linux")]
        libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
        #[cfg(target_os = "macos")]
        libc::ptrace(libc::PT_DENY_ATTACH, 0, std::ptr::null_mut(), 0);
    }
}
#[cfg(target_os = "linux")]
#[test]
fn nobody_reads_our_memory() {
    // A fork, so that the other tests stay as they are.
    unsafe {
        let child = libc::fork();
        if child == 0 {
            shield();
            libc::sleep(5);
            libc::_exit(0);
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        let open = std::fs::File::open(format!("/proc/{child}/mem"));
        let maps = std::fs::read(format!("/proc/{child}/environ"));
        libc::kill(child, libc::SIGKILL);
        libc::waitpid(child, std::ptr::null_mut(), 0);
        assert!(open.is_err() && maps.is_err());
    }
}
