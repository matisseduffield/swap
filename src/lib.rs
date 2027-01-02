//! Everything about accounts that can be tested without a window.

pub mod bring;
pub mod confirm;
pub mod disk;
pub mod files;
pub mod guard;
pub mod icons;
pub mod keys;
pub mod order;
pub mod prefs;
/// Stands in for Steam's sites. Only used with a made-up Steam.
pub mod pretend;
pub mod session;
pub mod sounds;
pub mod steam;
pub mod switch;
pub mod vault;
pub mod vdf;
pub mod web;

/// Drives the real Steam. Nothing else in here starts, stops or types into anything.
#[cfg(windows)]
pub mod drive;
#[cfg(not(windows))]
#[path = "linux/drive.rs"]
pub mod drive;

#[cfg(not(feature = "film"))]
pub const NAME: &str = "Swap";
#[cfg(feature = "film")]
pub const NAME: &str = "Swap film";
/// What's shown.
pub const TITLE: &str = "Swap";
