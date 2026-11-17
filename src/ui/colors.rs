//! Rows to pick the text and background colors of a terminal, shared by the
//! connection editor and the preferences. Colors are stored as "#rrggbb",
//! which the original GCM reads as well.

use adw::prelude::*;
use gtk::gdk;

use crate::i18n::tr;

const FALLBACK_TEXT: &str = "#ffffff";
const FALLBACK_BACK: &str = "#000000";

/// A switch that turns custom colors on, and the two color buttons it enables.
pub struct ColorRows {
    switch: adw::SwitchRow,
    text: gtk::ColorDialogButton,
    back: gtk::ColorDialogButton,
    rows: [adw::ActionRow; 2],
}

impl ColorRows {
    /// `text` and `back` are the stored colors ("" for none). `suggested_*`
    /// is what the buttons show when nothing is stored yet.
    pub fn new(switch_title: &str, text: &str, back: &str, suggested_text: &str, suggested_back: &str) -> ColorRows {
        let stored = parse(text).zip(parse(back));
        let pick = |stored: &str, suggested: &str, fallback: &str| {
            parse(stored).or_else(|| parse(suggested)).or_else(|| parse(fallback)).unwrap_or(gdk::RGBA::BLACK)
        };

        let switch = adw::SwitchRow::builder().title(switch_title).active(stored.is_some()).build();
        let make = |title: String, color: gdk::RGBA| {
            let dialog = gtk::ColorDialog::builder().title(&title).with_alpha(false).modal(true).build();
            let button = gtk::ColorDialogButton::new(Some(dialog));
            button.set_rgba(&color);
            button.set_valign(gtk::Align::Center);
            let row = adw::ActionRow::builder().title(&title).build();
            row.add_suffix(&button);
            row.set_activatable_widget(Some(&button));
            switch.bind_property("active", &row, "sensitive").sync_create().build();
            (button, row)
        };
        let (text_button, text_row) = make(tr("Text color"), pick(text, suggested_text, FALLBACK_TEXT));
        let (back_button, back_row) = make(tr("Background color"), pick(back, suggested_back, FALLBACK_BACK));
        ColorRows { switch, text: text_button, back: back_button, rows: [text_row, back_row] }
    }

    pub fn add_to(&self, group: &adw::PreferencesGroup) {
        group.add(&self.switch);
        group.add(&self.rows[0]);
        group.add(&self.rows[1]);
    }

    /// The chosen colors, or two empty strings when custom colors are off.
    pub fn values(&self) -> (String, String) {
        if self.switch.is_active() {
            (to_hex(&self.text.rgba()), to_hex(&self.back.rgba()))
        } else {
            (String::new(), String::new())
        }
    }
}

/// "#rrggbb" for a color.
pub fn to_hex(color: &gdk::RGBA) -> String {
    let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", channel(color.red()), channel(color.green()), channel(color.blue()))
}

/// Reads a color such as "#336699" or "rgb(51,102,153)"; None for "" or garbage.
pub fn parse(spec: &str) -> Option<gdk::RGBA> {
    let spec = spec.trim();
    if spec.is_empty() {
        None
    } else {
        gdk::RGBA::parse(spec).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        for spec in ["#000000", "#ffffff", "#336699", "#0a0b0c"] {
            assert_eq!(to_hex(&parse(spec).unwrap()), spec);
        }
    }

    #[test]
    fn other_spellings_are_accepted() {
        assert_eq!(to_hex(&parse("rgb(51,102,153)").unwrap()), "#336699");
        assert_eq!(to_hex(&parse(" red ").unwrap()), "#ff0000");
    }

    #[test]
    fn empty_and_garbage_are_none() {
        assert!(parse("").is_none());
        assert!(parse("   ").is_none());
        assert!(parse("not a color").is_none());
    }
}
