//! What the small taskbar apps share. Taken from Stash and cut down to what a popup without secrets needs.

#[cfg(windows)]
pub mod card;
pub mod careful;
pub mod ending;
pub mod links;
pub mod look;
pub mod menu;
pub mod motion;
pub mod notice;
pub mod paint;
pub mod paper;
pub mod platform;
pub mod pull;
#[cfg(windows)]
pub mod d3d;
#[cfg(windows)]
pub mod run;
#[cfg(windows)]
pub mod store;
#[cfg(not(windows))]
#[path = "nowhere.rs"]
pub mod run;
#[cfg(windows)]
mod shade;
mod taskbar;
mod watch;
