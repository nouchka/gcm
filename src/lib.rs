//! GCM (GNOME Connection Manager): tabbed SSH/Telnet connection manager.
//!
//! The configuration and session logic is shared by two front ends: the GTK 4
//! application (`gcm`, feature `gui`) and the terminal application (`gcm-tui`,
//! feature `tui`).

pub mod cluster;
pub mod config;
pub mod crypto;
pub mod hosts;
pub mod i18n;
pub mod legacy_aes;
pub mod session;
pub mod store;
pub mod transfer;
pub mod update;

#[cfg(feature = "gui")]
pub mod session_log;
#[cfg(feature = "gui")]
pub mod ui;

#[cfg(feature = "tui")]
pub mod tui;
