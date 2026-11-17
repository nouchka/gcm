//! Preferences window: terminal font, scrollback, default TERM and the log
//! folder. Changes are saved when the window is closed.

use adw::prelude::*;
use gtk::glib;

use crate::i18n::{tr, tr_args};
use crate::store::SharedStore;
use crate::ui::colors::ColorRows;

pub fn open(parent: &adw::ApplicationWindow, store: SharedStore, toasts: &adw::ToastOverlay) {
    let (font, scrollback, term, log_path, check_updates, text_color, back_color) = {
        let st = store.borrow();
        let o = &st.config.options;
        (
            o.font_or_default(),
            o.scrollback_or_default(),
            o.term_or_default(),
            o.log_path.clone().unwrap_or_default(),
            o.check_updates.unwrap_or(true),
            o.font_color.clone().unwrap_or_default(),
            o.back_color.clone().unwrap_or_default(),
        )
    };

    let window = adw::PreferencesWindow::builder()
        .transient_for(parent)
        .modal(true)
        .title(tr("Preferences"))
        .search_enabled(false)
        .build();

    let font_row = adw::EntryRow::builder().title(tr("Font")).build();
    font_row.set_text(&font);
    let scrollback_row = adw::SpinRow::builder()
        .title(tr("Scrollback lines"))
        .adjustment(&gtk::Adjustment::new(scrollback as f64, 100.0, 1_000_000.0, 100.0, 1000.0, 0.0))
        .build();
    let term_row = adw::EntryRow::builder().title(tr("Terminal type (TERM)")).build();
    term_row.set_text(&term);

    let terminal = adw::PreferencesGroup::builder().title(tr("Terminal")).build();
    terminal.add(&font_row);
    terminal.add(&scrollback_row);
    terminal.add(&term_row);

    // Colors of every terminal that does not set its own.
    let colors = ColorRows::new(&tr("Custom colors"), &text_color, &back_color, "", "");
    let appearance = adw::PreferencesGroup::builder()
        .title(tr("Colors"))
        .description(tr("Used by connections that have no colors of their own. Apply to new tabs."))
        .build();
    colors.add_to(&appearance);

    let log_row = adw::EntryRow::builder()
        .title(tr("Log folder (empty for the default)"))
        .build();
    log_row.set_text(&log_path);
    let logs = adw::PreferencesGroup::builder().title(tr("Logs")).build();
    logs.add(&log_row);

    let check_row = adw::SwitchRow::builder()
        .title(tr("Check for updates at startup"))
        .active(check_updates)
        .build();
    let updates = adw::PreferencesGroup::builder().title(tr("Updates")).build();
    updates.add(&check_row);

    let page = adw::PreferencesPage::new();
    page.add(&terminal);
    page.add(&appearance);
    page.add(&logs);
    page.add(&updates);
    window.add(&page);

    let store = store.clone();
    let toasts = toasts.clone();
    window.connect_close_request(move |_| {
        {
            let mut st = store.borrow_mut();
            let o = &mut st.config.options;
            o.font = Some(font_row.text().trim().to_owned()).filter(|s| !s.is_empty());
            o.buffer_lines = Some(scrollback_row.value() as i64);
            o.term = Some(term_row.text().trim().to_owned()).filter(|s| !s.is_empty());
            o.log_path = Some(log_row.text().trim().to_owned()).filter(|s| !s.is_empty());
            o.check_updates = Some(check_row.is_active());
            let (text, back) = colors.values();
            o.font_color = Some(text).filter(|s| !s.is_empty());
            o.back_color = Some(back).filter(|s| !s.is_empty());
        }
        if let Err(e) = store.borrow().save() {
            toasts.add_toast(adw::Toast::new(&tr_args("Could not save: {error}", &[("error", &e.to_string())])));
        }
        glib::Propagation::Proceed
    });

    window.present();
}
