//! The vault without a window: opening, changing and saving KDBX files.
mod entries;
pub mod generator;
mod guard;
pub mod import;
mod merge;
pub mod otp;
pub mod passkey;
mod share;
mod store;
mod wipe;

pub use entries::{Draft, Extra, GroupLine, Item};
pub use passkey::Passkey;
pub use share::Folder;
pub use store::{Access, Error, Key, Strength, Vault, Version, make_key_file, measure, put_new};
pub use uuid::Uuid;
pub use wipe::Wiping;
pub use zeroize::Zeroizing;

/// In the time of this computer. Files hold UTC.
pub fn when(t: chrono::NaiveDateTime) -> String {
    let t = t.and_utc().with_timezone(&chrono::Local);
    t.format("%Y-%m-%d %H:%M").to_string()
}
pub fn when_file(t: std::time::SystemTime) -> String {
    let t: chrono::DateTime<chrono::Local> = t.into();
    t.format("%Y-%m-%d %H:%M").to_string()
}
