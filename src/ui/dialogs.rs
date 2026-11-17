//! Cluster window, and the export / import dialogs of the connection list.

use crate::i18n::{tr, tr_args};
use std::cell::RefCell;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;
use vte::prelude::*;

use crate::cluster;
use crate::store::SharedStore;
use crate::transfer;

/// Window that sends one typed line to the sessions ticked in its list.
/// The list is taken when the window opens: tabs opened later are not added.
pub fn open_cluster(parent: &adw::ApplicationWindow, ws: &super::workspace::Workspace, toasts: &adw::ToastOverlay) {
    let sessions: Vec<(String, vte::Terminal)> = ws.terminals();
    if sessions.is_empty() {
        toasts.add_toast(adw::Toast::new(&tr("No open connections")));
        return;
    }

    let window = adw::Window::builder()
        .transient_for(parent)
        .title(tr("Cluster"))
        .default_width(420)
        .default_height(480)
        .build();

    let checks: Rc<Vec<(gtk::CheckButton, vte::Terminal)>> = Rc::new(
        sessions
            .into_iter()
            .map(|(title, term)| (gtk::CheckButton::with_label(&title), term))
            .collect(),
    );

    let list = gtk::Box::new(gtk::Orientation::Vertical, 6);
    list.set_margin_top(12);
    list.set_margin_bottom(12);
    list.set_margin_start(12);
    list.set_margin_end(12);
    for (check, _) in checks.iter() {
        list.append(check);
    }

    let all = gtk::Button::with_label(&tr("All"));
    let none = gtk::Button::with_label(&tr("None"));
    let invert = gtk::Button::with_label(&tr("Invert"));
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.add_css_class("linked");
    buttons.append(&all);
    buttons.append(&none);
    buttons.append(&invert);
    buttons.set_margin_start(12);
    buttons.set_margin_end(12);
    buttons.set_margin_top(12);

    for (button, value) in [(&all, Some(true)), (&none, Some(false))] {
        let checks = checks.clone();
        button.connect_clicked(move |_| {
            for (c, _) in checks.iter() {
                c.set_active(value.unwrap_or(false));
            }
        });
    }
    {
        let checks = checks.clone();
        invert.connect_clicked(move |_| {
            let mut states: Vec<bool> = checks.iter().map(|(c, _)| c.is_active()).collect();
            cluster::invert(&mut states);
            for ((c, _), s) in checks.iter().zip(states) {
                c.set_active(s);
            }
        });
    }

    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some(&tr("Type a command, Enter sends it to the ticked sessions")));
    entry.set_margin_start(12);
    entry.set_margin_end(12);
    entry.set_margin_bottom(12);
    {
        let checks = checks.clone();
        entry.connect_activate(move |e| {
            let text = e.text().to_string();
            let data = cluster::payload(&text);
            for (c, term) in checks.iter() {
                if c.is_active() {
                    term.feed_child(data.as_bytes());
                }
            }
            e.set_text("");
        });
    }

    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    body.append(&buttons);
    body.append(&gtk::ScrolledWindow::builder().vexpand(true).child(&list).build());
    body.append(&entry);

    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&body));
    window.set_content(Some(&view));
    window.present();
}

/// Asks for a password with an adw dialog. `on_ok` gets the password text.
fn ask_password(
    parent: &adw::ApplicationWindow,
    heading: &str,
    ok_label: &str,
    on_ok: impl Fn(String) + 'static,
) {
    let entry = gtk::PasswordEntry::new();
    entry.set_show_peek_icon(true);
    entry.set_activates_default(true);
    let dialog = adw::AlertDialog::builder()
        .heading(heading)
        .body(tr("The password protects the file; it is not stored."))
        .build();
    dialog.add_response("cancel", &tr("Cancel"));
    dialog.add_response("ok", ok_label);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    dialog.set_extra_child(Some(&entry));
    dialog.connect_response(None, move |_, response| {
        if response == "ok" {
            on_ok(entry.text().to_string());
        }
    });
    dialog.present(Some(parent));
}

/// Exports the connections to a file protected by a password.
pub fn export(parent: &adw::ApplicationWindow, store: SharedStore, toasts: &adw::ToastOverlay) {
    let toasts = toasts.clone();
    let window = parent.clone();
    ask_password(parent, &tr("Export connections"), &tr("Export"), move |password| {
        if password.is_empty() {
            toasts.add_toast(adw::Toast::new(&tr("A password is required")));
            return;
        }
        let file_dialog = gtk::FileDialog::builder()
            .title(tr("Export connections"))
            .initial_name("gcm-connections.ini")
            .build();
        let store = store.clone();
        let toasts = toasts.clone();
        file_dialog.save(Some(&window), None::<&gio::Cancellable>, move |result| {
            let Ok(file) = result else { return };
            let Some(path) = file.path() else { return };
            let text = transfer::export(&store.borrow().config.hosts, &password);
            let written = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&path)
                .and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()))
                .and_then(|_| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)));
            let message = match written {
                Ok(()) => tr("Connections exported"),
                Err(e) => tr_args("Export failed: {error}", &[("error", &e.to_string())]),
            };
            toasts.add_toast(adw::Toast::new(&message));
        });
    });
}

/// Imports connections from an export file, replacing the current list
/// after confirmation. `refresh` redraws the main list.
pub fn import(
    parent: &adw::ApplicationWindow,
    store: SharedStore,
    toasts: &adw::ToastOverlay,
    refresh: Rc<dyn Fn()>,
) {
    let file_dialog = gtk::FileDialog::builder().title(tr("Import connections")).build();
    let window = parent.clone();
    let toasts = toasts.clone();
    file_dialog.open(Some(parent), None::<&gio::Cancellable>, move |result| {
        let Ok(file) = result else { return };
        let Some(path) = file.path() else { return };
        let Ok(text) = std::fs::read_to_string(&path) else {
            toasts.add_toast(adw::Toast::new(&tr("Cannot read the file")));
            return;
        };
        // The password step runs later, so the file text is kept alive in an Rc.
        let text = Rc::new(text);
        ask_password(&window, &tr("Import connections"), &tr("Import"), {
            let store = store.clone();
            let toasts = toasts.clone();
            let refresh = refresh.clone();
            let parent = window.clone();
            move |password| match transfer::import(&text, &password) {
                Err(transfer::TransferError::WrongPassword) => {
                    toasts.add_toast(adw::Toast::new(&tr("Wrong password for this file")));
                }
                Err(e) => toasts.add_toast(adw::Toast::new(&e.to_string())),
                Ok(hosts) => confirm_replace(&parent, store.clone(), hosts, toasts.clone(), refresh.clone()),
            }
        });
    });
}

fn confirm_replace(
    parent: &adw::ApplicationWindow,
    store: SharedStore,
    hosts: Vec<crate::config::Host>,
    toasts: adw::ToastOverlay,
    refresh: Rc<dyn Fn()>,
) {
    let dialog = adw::AlertDialog::builder()
        .heading(tr("Replace the connection list?"))
        .body(tr_args("The {count} imported connection(s) will replace the current list.", &[("count", &hosts.len().to_string())]))
        .build();
    dialog.add_response("cancel", &tr("Cancel"));
    dialog.add_response("replace", &tr("Replace"));
    dialog.set_response_appearance("replace", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    let hosts = RefCell::new(Some(hosts));
    dialog.connect_response(None, move |_, response| {
        if response != "replace" {
            return;
        }
        let Some(hosts) = hosts.borrow_mut().take() else { return };
        store.borrow_mut().config.hosts = hosts;
        match store.borrow().save() {
            Ok(()) => toasts.add_toast(adw::Toast::new(&tr("Connections imported"))),
            Err(e) => toasts.add_toast(adw::Toast::new(&tr_args("Could not save: {error}", &[("error", &e.to_string())]))),
        }
        refresh();
    });
    dialog.present(Some(parent));
}
