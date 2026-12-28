//! Copies secrets and takes them back, as far as systems allow that.
use arboard::Clipboard;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use wyrmvault_core::Zeroizing;

pub enum Say {
    Copy(Zeroizing<String>, Duration),
    Clear,
}
/// Lives in a thread: on Linux the program that copied has to answer.
pub struct Clip {
    to: Option<Sender<Say>>,
    thread: Option<std::thread::JoinHandle<()>>,
    busy: bool,
}
impl Clip {
    pub fn new() -> Self {
        let (to, from) = channel();
        let thread = std::thread::spawn(move || {
            let mut board: Option<Clipboard> = None;
            let mut mine: Option<(Zeroizing<String>, Instant)> = None;
            loop {
                let wait = mine.as_ref().map_or(Duration::from_secs(3600), |m| {
                    m.1.saturating_duration_since(Instant::now())
                });
                match from.recv_timeout(wait) {
                    Ok(Say::Copy(s, long)) => {
                        board = board.or_else(|| Clipboard::new().ok());
                        if board.as_mut().is_some_and(|b| put(b, &s).is_ok()) {
                            mine = Some((s, Instant::now() + long));
                        }
                    }
                    Ok(Say::Clear) | Err(RecvTimeoutError::Timeout) => {
                        if let (Some((s, _)), Some(b)) = (mine.take(), &mut board) {
                            clear(b, &s)
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => {
                        if let (Some((s, _)), Some(b)) = (mine.take(), &mut board) {
                            clear(b, &s)
                        }
                        return;
                    }
                }
            }
        });
        Self {
            to: Some(to),
            thread: Some(thread),
            busy: false,
        }
    }
    fn say(&self, s: Say) {
        if let Some(to) = &self.to {
            let _ = to.send(s);
        }
    }
    /// Takes everything back before the program ends.
    pub fn finish(&mut self) {
        self.to = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
    pub fn copy(&mut self, s: Zeroizing<String>, seconds: u32) {
        let long = Duration::from_secs(seconds as u64);
        // The thread ends with the last window that was there.
        if self.to.is_none() {
            *self = Self::new()
        }
        self.busy = true;
        self.say(Say::Copy(s, long));
    }
    pub fn clear(&mut self) {
        if std::mem::take(&mut self.busy) {
            self.say(Say::Clear)
        }
    }
}
/// Asks histories and clouds to leave it out. Not all of them listen.
fn put(b: &mut Clipboard, s: &str) -> Result<(), arboard::Error> {
    let set = b.set();
    #[cfg(target_os = "linux")]
    let set = arboard::SetExtLinux::exclude_from_history(set);
    #[cfg(windows)]
    let set = {
        use arboard::SetExtWindows;
        set.exclude_from_cloud()
            .exclude_from_history()
            .exclude_from_monitoring()
    };
    #[cfg(target_os = "macos")]
    let set = arboard::SetExtApple::exclude_from_history(set);
    set.text(s)
}
/// Only what is still ours: somebody may have copied something else by now.
fn clear(b: &mut Clipboard, ours: &str) {
    let now = b.get_text().map(Zeroizing::new);
    if now.is_ok_and(|n| *n == ours) {
        let _ = b.clear();
    }
}
/// The QR code on a screenshot that was copied.
pub fn scan() -> Result<Zeroizing<String>, wyrmvault_core::Error> {
    let img = Clipboard::new().and_then(|mut b| b.get_image());
    let img = img.map_err(|_| wyrmvault_core::Error::Qr)?;
    let grey = |p: &[u8; 4]| ((p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32) / 10) as u8;
    let grey: Vec<u8> = img.bytes.as_chunks().0.iter().map(grey).collect();
    wyrmvault_core::otp::from_picture(img.width, img.height, &grey)
}
