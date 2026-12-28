//! The vault without a window: opening, changing and saving KDBX files.
mod entries;
pub mod generator;
mod guard;
mod store;

pub use entries::{Draft, Extra, GroupLine, Item};
pub use store::{Access, Error, Strength, Vault, Version, measure};
pub use uuid::Uuid;
pub use zeroize::Zeroizing;
