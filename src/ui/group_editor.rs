//! Settings of a group of connections, shared by its connections and subgroups:
//! the terminal colors and the variables.

use std::rc::Rc;

use adw::prelude::*;

use crate::hosts::{normalize_group, parse_variables};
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
    let (own_text, own_back, inherited_text, inherited_back, own_variables) = {
        let st = store.borrow();
        let (own_text, own_back) = st.config.own_group_colors(&path);
        // What the buttons suggest: the parent group's colors, else the preferences'.
        let parent_path = path.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
        let (text, back) = st.config.group_colors(parent_path).unwrap_or_else(|| {
            let o = &st.config.options;
            (o.font_color.clone().unwrap_or_default(), o.back_color.clone().unwrap_or_default())
        });
        let variables = st.config.own_group_variables(&path);
        (own_text, own_back, text, back, variables)
    };

    // The name of the group (its last segment); the parents are changed by dragging.
    let leaf = path.rsplit('/').next().unwrap_or(&path).to_owned();
    let name = adw::EntryRow::builder().title(tr("Group name")).text(&leaf).build();
    let names = adw::PreferencesGroup::new();
    names.add(&name);

    let colors = ColorRows::new(&tr("Custom colors for this group"), &own_text, &own_back, &inherited_text, &inherited_back);
    let group = adw::PreferencesGroup::new();
    colors.add_to(&group);

    group.set_description(Some(&tr("Used by the connections of the group and of its subgroups that have no colors of their own. Apply to new tabs.")));

    // One NAME=value per line; a connection of the group writes ${NAME}.
    let variables = gtk::TextView::builder()
        .monospace(true)
        .accepts_tab(false)
        .top_margin(6)
        .bottom_margin(6)
        .left_margin(6)
        .right_margin(6)
        .build();
    variables.buffer().set_text(&own_variables.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("\n"));
    let scroller = gtk::ScrolledWindow::builder().child(&variables).min_content_height(90).max_content_height(180).build();
    scroller.add_css_class("card");
    let hint = gtk::Label::builder()
        .label(tr("Variables: one NAME=value per line. Write ${NAME} in the address, user, port, key, tunnels or commands of a connection of the group or of its subgroups; a subgroup's value wins."))
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["dim-label".to_owned(), "caption".to_owned()])
        .build();
    let error = gtk::Label::builder().wrap(true).xalign(0.0).css_classes(vec!["error".to_owned()]).visible(false).build();

    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.append(&names);
    content.append(&group);
    content.append(&hint);
    content.append(&scroller);
    content.append(&error);

    let dialog = adw::AlertDialog::builder()
        .heading(tr_args("Group “{name}”", &[("name", &path)]))
        .extra_child(&content)
        .build();
    dialog.add_response("cancel", &tr("Cancel"));
    dialog.add_response("save", &tr("Save"));
    dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("save"));
    dialog.set_close_response("cancel");

    // Saving is possible only while the name and every line of the variables are valid.
    let text_of = |buffer: &gtk::TextBuffer| buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).to_string();
    let validate = {
        let dialog = dialog.clone();
        let error = error.clone();
        let name = name.clone();
        let variables = variables.clone();
        Rc::new(move || {
            let new_name = name.text();
            let new_name = new_name.trim();
            let problem = if new_name.is_empty() || new_name.contains('/') {
                Some(tr("The group name cannot be empty or contain “/”."))
            } else {
                parse_variables(&text_of(&variables.buffer()))
                    .err()
                    .map(|line| tr_args("Not a valid variable: {line}", &[("line", &line)]))
            };
            error.set_visible(problem.is_some());
            if let Some(problem) = &problem {
                error.set_label(problem);
            }
            dialog.set_response_enabled("save", problem.is_none());
        })
    };
    {
        let validate = validate.clone();
        variables.buffer().connect_changed(move |_| validate());
    }
    name.connect_changed(move |_| validate());
    dialog.connect_response(Some("save"), move |_, _| {
        let Ok(parsed) = parse_variables(&text_of(&variables.buffer())) else { return };
        let (font, back) = colors.values();
        let result = {
            let mut st = store.borrow_mut();
            // Rename first: the settings are then saved under the new path.
            st.config.rename_group_leaf(&path, name.text().as_str()).and_then(|new_path| {
                st.config.set_group_colors(&new_path, &font, &back)?;
                st.config.set_group_variables(&new_path, parsed)
            })
        };
        let message = match result.map_err(|e| e.to_string()).and_then(|()| {
            store.borrow().save().map_err(|e| tr_args("Could not save: {error}", &[("error", &e.to_string())]))
        }) {
            Ok(()) => tr("Group settings saved"),
            Err(message) => message,
        };
        on_saved(message);
    });
    dialog.present(Some(parent));
}
