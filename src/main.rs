//! GCM (GNOME Connection Manager): tabbed SSH/Telnet connection manager, Rust rewrite.

pub mod cluster;
pub mod config;
pub mod crypto;
pub mod hosts;
pub mod i18n;
pub mod session;
pub mod session_log;
pub mod legacy_aes;
pub mod store;
pub mod transfer;
pub mod ui;
pub mod update;

fn main() -> gtk::glib::ExitCode {
    i18n::init();
    ui::run()
}
