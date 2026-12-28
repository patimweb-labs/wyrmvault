//! Notices when somebody locks the computer, changes the user or puts it to sleep.
use std::time::{Duration, SystemTime};

pub enum Why {
    /// Nobody can be in front of the screen.
    Away,
    /// A second has passed.
    Look,
}
/// `tell` locks the vault before it returns.
pub fn start(tell: impl Fn(Why) + Send + Clone + 'static) {
    #[cfg(target_os = "linux")]
    linux::start(tell.clone());
    std::thread::spawn(move || {
        let mut before = SystemTime::now();
        let mut was = away();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            // The time jumps over sleep, whatever the system says about it.
            let now = SystemTime::now();
            let slept = now
                .duration_since(before)
                .map_or(true, |d| d > Duration::from_secs(10));
            before = now;
            let is = away();
            tell(if slept || is && !was {
                Why::Away
            } else {
                Why::Look
            });
            was = is;
        }
    });
}
/// Linux tells it by itself, see below.
#[cfg(target_os = "linux")]
fn away() -> bool {
    false
}
#[cfg(windows)]
fn away() -> bool {
    use windows_sys::Win32::System::RemoteDesktop::*;
    let (mut data, mut size) = (std::ptr::null_mut(), 0);
    unsafe {
        let ok = WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut data,
            &mut size,
        );
        if ok == 0 || data.is_null() {
            return false;
        }
        let info = &*(data as *const WTSINFOEXW);
        let one = &info.Data.WTSInfoExLevel1;
        let away = info.Level == 1
            && (one.SessionFlags == WTS_SESSIONSTATE_LOCK as i32 || one.SessionState != WTSActive);
        WTSFreeMemory(data as _);
        away
    }
}
#[cfg(target_os = "macos")]
fn away() -> bool {
    use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString, CFType};
    let Some(d) = objc2_core_graphics::CGSessionCopyCurrentDictionary() else {
        return true;
    };
    // Its keys are strings, the values we ask for are booleans.
    let d: CFRetained<CFDictionary<CFString, CFType>> = unsafe { CFRetained::cast_unchecked(d) };
    let is = |name: &'static str| {
        let v = d.get(&CFString::from_static_str(name))?;
        Some(v.downcast_ref::<CFBoolean>()?.as_bool())
    };
    is("CGSSessionScreenIsLocked") == Some(true) || is("kCGSSessionOnConsoleKey") == Some(false)
}
#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use futures_util::StreamExt;
    use zbus::{Connection, MatchRule, MessageStream};

    pub fn start(tell: impl Fn(Why) + Send + Clone + 'static) {
        for system in [true, false] {
            let tell = tell.clone();
            std::thread::spawn(move || {
                // Without these services the time and the idle limit remain.
                if let Err(e) = zbus::block_on(listen(system, tell)) {
                    eprintln!("Sperrereignisse: {e}")
                }
            });
        }
    }
    async fn listen(system: bool, tell: impl Fn(Why)) -> zbus::Result<()> {
        let c = match system {
            true => Connection::system().await?,
            false => Connection::session().await?,
        };
        let rules: &[(&str, &str)] = match system {
            true => &[
                ("org.freedesktop.login1.Manager", "PrepareForSleep"),
                ("org.freedesktop.login1.Session", "Lock"),
                ("org.freedesktop.DBus.Properties", "PropertiesChanged"),
            ],
            false => &[
                ("org.freedesktop.ScreenSaver", "ActiveChanged"),
                ("org.gnome.ScreenSaver", "ActiveChanged"),
            ],
        };
        let dbus = zbus::fdo::DBusProxy::new(&c).await?;
        for (interface, member) in rules {
            let mut r = MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface(*interface)?
                .member(*member)?;
            // Only our own session, others lock theirs as they like.
            if system && *member != "PrepareForSleep" {
                r = r.sender("org.freedesktop.login1")?;
                match own(&c).await {
                    Ok(p) => r = r.path(p)?,
                    Err(_) => continue,
                }
            }
            dbus.add_match_rule(r.build()).await?;
        }
        let mut hold = if system { inhibit(&c).await.ok() } else { None };
        let mut all = MessageStream::from(&c);
        while let Some(m) = all.next().await {
            let Ok(m) = m else { continue };
            let member = m.header().member().map(|m| m.to_string());
            let on = m.body().deserialize::<bool>().unwrap_or(false);
            match member.as_deref() {
                Some("PrepareForSleep") if !on => hold = inhibit(&c).await.ok(),
                Some("PrepareForSleep" | "ActiveChanged") if !on => (),
                Some("PropertiesChanged") if !hidden(&m) => (),
                Some("PrepareForSleep" | "ActiveChanged" | "Lock" | "PropertiesChanged") => {
                    tell(Why::Away);
                    if member.as_deref() == Some("PrepareForSleep") {
                        // Time to draw the locked window: it is what will be seen
                        // first after waking up.
                        std::thread::sleep(Duration::from_millis(400));
                        hold = None;
                    }
                }
                _ => (),
            }
        }
        drop(hold);
        Ok(())
    }
    /// Somebody else has the screen now, or it is locked.
    fn hidden(m: &zbus::Message) -> bool {
        use std::collections::HashMap;
        use zbus::zvariant::Value;
        let body = m.body();
        let Ok((_, new, _)) = body.deserialize::<(String, HashMap<String, Value>, Vec<String>)>()
        else {
            return false;
        };
        let is = |n: &str, on: bool| matches!(new.get(n), Some(Value::Bool(b)) if *b == on);
        is("Active", false) || is("LockedHint", true)
    }
    async fn own(c: &Connection) -> zbus::Result<zbus::zvariant::OwnedObjectPath> {
        let at = "/org/freedesktop/login1";
        let to = Some("org.freedesktop.login1");
        let manager = Some("org.freedesktop.login1.Manager");
        let id = std::env::var("XDG_SESSION_ID").unwrap_or_else(|_| "auto".into());
        c.call_method(to, at, manager, "GetSession", &(id,))
            .await?
            .body()
            .deserialize()
    }
    /// The system waits a moment with sleeping while this is held.
    async fn inhibit(c: &Connection) -> zbus::Result<zbus::zvariant::OwnedFd> {
        let what = ("sleep", "WyrmVault", "Tresor sperren", "delay");
        c.call_method(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1",
            Some("org.freedesktop.login1.Manager"),
            "Inhibit",
            &what,
        )
        .await?
        .body()
        .deserialize()
    }
}
