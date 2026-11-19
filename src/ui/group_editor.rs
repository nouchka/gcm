//! Settings of a group of connections, shared by its connections and subgroups:
//! the terminal colors.

use std::rc::Rc;

use adw::prelude::*;

use crate::hosts::normalize_group;
use crate::i18n::{tr, tr_args};
use crate::store::SharedStore;
use crate::ui::colors::ColorRows;

/// Opens the settings of the group `path`. `on_saved` gets the message to show
/// and is expected to refresh the list.
pub fn open(parent: &adw::ApplicationWindow, store: SharedStore, path: &str, on_saved: Rc<dyn Fn(String)>) {
    let path = normalize_group(path);
    if path.is_empty() {
        return;
    }
    let (own_text, own_back, inherited_text, inherited_back) = {
        let st = store.borrow();
        let (own_text, own_back) = st.config.own_group_colors(&path);
        // What the buttons suggest: the parent group's colors, else the preferences'.
        let parent_path = path.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
        let (text, back) = st.config.group_colors(parent_path).unwrap_or_else(|| {
            let o = &st.config.options;
            (o.font_color.clone().unwrap_or_default(), o.back_color.clone().unwrap_or_default())
        });
        (own_text, own_back, text, back)
    };

    let colors = ColorRows::new(&tr("Custom colors for this group"), &own_text, &own_back, &inherited_text, &inherited_back);
    let group = adw::PreferencesGroup::new();
    colors.add_to(&group);

    let dialog = adw::AlertDialog::builder()
        .heading(tr_args("Group “{name}”", &[("name", &path)]))
        .body(tr("Applied to the connections of the group and of its subgroups that have no colors of their own. Apply to new tabs."))
        .extra_child(&group)
        .build();
    dialog.add_response("cancel", &tr("Cancel"));
    dialog.add_response("save", &tr("Save"));
    dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("save"));
    dialog.set_close_response("cancel");

    dialog.connect_response(None, move |_, response| {
        if response != "save" {
            return;
        }
        let (text, back) = colors.values();
        let result = store.borrow_mut().config.set_group_colors(&path, &text, &back);
        let message = match result.map_err(|e| e.to_string()).and_then(|()| {
            store.borrow().save().map_err(|e| tr_args("Could not save: {error}", &[("error", &e.to_string())]))
        }) {
            Ok(()) => tr("Group colors saved"),
            Err(message) => message,
        };
        on_saved(message);
    });
    dialog.present(Some(parent));
}
