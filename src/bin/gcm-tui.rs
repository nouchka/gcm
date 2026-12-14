//! The terminal application.

fn main() -> std::io::Result<()> {
    gcm::i18n::init();
    gcm::tui::run()
}
