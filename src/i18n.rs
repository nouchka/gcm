//! Translations, using gettext with the domain `gcm`.
//!
//! Messages are written in English in the source; the catalogues are in
//! `po/<lang>.po` and are compiled to `<dir>/<lang>/LC_MESSAGES/gcm.mo` by
//! `make`. The directory is `GCM_LOCALEDIR` at run time, or the one given
//! at build time (`make build` sets it to `$(PREFIX)/share/locale`).

use std::path::PathBuf;

use gettextrs::{bind_textdomain_codeset, bindtextdomain, gettext, setlocale, textdomain, LocaleCategory};

pub const DOMAIN: &str = "gcm";

/// Sets the locale from the environment and binds the `gcm` catalogues.
/// Failures are ignored: the messages then stay in English.
pub fn init() {
    let dir = std::env::var_os("GCM_LOCALEDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(option_env!("GCM_LOCALEDIR").unwrap_or("/usr/share/locale")));
    let _ = setlocale(LocaleCategory::LcAll, "");
    let _ = bindtextdomain(DOMAIN, dir);
    let _ = bind_textdomain_codeset(DOMAIN, "UTF-8");
    let _ = textdomain(DOMAIN);
}

/// Translation of `msgid`, or `msgid` itself when there is none.
pub fn tr(msgid: &str) -> String {
    gettext(msgid)
}

/// Translation of `msgid` with `{name}` placeholders replaced by `args`.
/// Placeholders stay in the msgid so that translators can move them.
pub fn tr_args(msgid: &str, args: &[(&str, &str)]) -> String {
    let mut text = tr(msgid);
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_filled_in_order_of_name_not_position() {
        assert_eq!(tr_args("{a} and {b}", &[("b", "2"), ("a", "1")]), "1 and 2");
    }

    /// Needs compiled catalogues and a French locale. Runs only when
    /// GCM_TEST_FRENCH is set:
    /// `make translations && GCM_TEST_FRENCH=1 GCM_LOCALEDIR=build/locale LANG=fr_FR.UTF-8 cargo test french`
    #[test]
    fn french_catalogue_is_used_when_the_locale_is_french() {
        if std::env::var_os("GCM_TEST_FRENCH").is_none() {
            return;
        }
        init();
        assert_eq!(tr("Cancel"), "Annuler");
        assert_eq!(tr_args("Could not save: {error}", &[("error", "disk full")]), "Enregistrement impossible : disk full");
    }

    #[test]
    fn untranslated_text_is_returned_unchanged() {
        assert_eq!(tr("no translation for this"), "no translation for this");
    }
}
