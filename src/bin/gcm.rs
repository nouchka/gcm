//! The GTK 4 application.

fn main() -> gtk::glib::ExitCode {
    gcm::i18n::init();
    gcm::ui::run()
}
