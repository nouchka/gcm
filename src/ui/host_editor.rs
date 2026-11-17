//! Dialog to create or edit one connection.
//!
//! Only the fields shown here are changed on save; every other field of the
//! stored connection (tunnels, commands, colours, ...) is kept as it was.

use crate::i18n::{tr, tr_args};
use std::rc::Rc;

use adw::prelude::*;

use crate::hosts::HostError;
use crate::ui::colors::ColorRows;
use crate::store::SharedStore;

const KINDS: [&str; 2] = ["ssh", "telnet"];

/// Opens the editor. `index` is `None` to create a connection.
/// `on_saved` receives a confirmation message after a successful save.
pub fn open(
    parent: &adw::ApplicationWindow,
    store: SharedStore,
    index: Option<usize>,
    on_saved: Rc<dyn Fn(String)>,
) {
    let initial = index
        .and_then(|i| store.borrow().config.hosts.get(i).cloned())
        .unwrap_or_default();

    let window = adw::Window::builder()
        .modal(true)
        .transient_for(parent)
        .title(if index.is_some() { tr("Edit connection") } else { tr("New connection") })
        .default_width(480)
        .default_height(640)
        .build();

    let group = entry_row(&tr("Group"), &initial.group);
    let name = entry_row(&tr("Name"), &initial.name);
    let description = entry_row(&tr("Description"), &initial.description);

    let address = entry_row(&tr("Host"), &initial.host);
    let port = entry_row(&tr("Port"), &initial.port);
    let kind = adw::ComboRow::builder()
        .title(tr("Type"))
        .model(&gtk::StringList::new(&KINDS))
        .build();
    kind.set_selected(KINDS.iter().position(|k| *k == initial.kind).unwrap_or(0) as u32);

    let user = entry_row(&tr("User"), &initial.user);
    let password = adw::PasswordEntryRow::builder().title(tr("Password")).build();
    password.set_text(&initial.password);
    let private_key = entry_row(&tr("Private key file"), &initial.private_key);

    let tunnels = entry_row(&tr("Tunnels (comma separated)"), &initial.tunnel.join(","));
    let keepalive = entry_row(&tr("Keep-alive (seconds)"), &initial.keepalive);
    let x11 = switch_row(&tr("X11 forwarding"), initial.x11);
    let agent = switch_row(&tr("Agent forwarding"), initial.agent);
    let compression = switch_row(&tr("Compression"), initial.compression);
    let log = switch_row(&tr("Log session to file"), initial.log);

    let general = adw::PreferencesGroup::builder().title(tr("Connection")).build();
    general.add(&name);
    general.add(&group);
    general.add(&description);

    let server = adw::PreferencesGroup::builder().title(tr("Server")).build();
    server.add(&address);
    server.add(&port);
    server.add(&kind);
    server.add(&tunnels);

    let auth = adw::PreferencesGroup::builder().title(tr("Authentication")).build();
    auth.add(&user);
    auth.add(&password);
    auth.add(&private_key);

    let options = adw::PreferencesGroup::builder().title(tr("Options")).build();
    options.add(&keepalive);
    options.add(&x11);
    options.add(&agent);
    options.add(&compression);
    options.add(&log);

    // Colors of this connection's terminal; off means the colors of the preferences.
    let (default_text, default_back) = {
        let st = store.borrow();
        let o = &st.config.options;
        (o.font_color.clone().unwrap_or_default(), o.back_color.clone().unwrap_or_default())
    };
    let colors = ColorRows::new(&tr("Custom colors for this connection"), &initial.font_color, &initial.back_color, &default_text, &default_back);
    let appearance = adw::PreferencesGroup::builder().title(tr("Colors")).build();
    colors.add_to(&appearance);

    // Commands typed after login, one per line. Lines "##D=<ms>" pause the sending.
    let commands_view = gtk::TextView::builder()
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(6)
        .bottom_margin(6)
        .left_margin(6)
        .right_margin(6)
        .build();
    commands_view.buffer().set_text(&initial.commands);
    let commands_scroll = gtk::ScrolledWindow::builder()
        .min_content_height(120)
        .child(&commands_view)
        .build();
    commands_scroll.add_css_class("frame");
    let commands = adw::PreferencesGroup::builder()
        .title(tr("Commands after login"))
        .description(tr("Sent one batch at a time, 3 seconds after connecting. ##D=<ms> pauses."))
        .build();
    commands.add(&commands_scroll);

    let page = adw::PreferencesPage::new();
    page.add(&general);
    page.add(&server);
    page.add(&auth);
    page.add(&options);
    page.add(&appearance);
    page.add(&commands);

    let banner = adw::Banner::new("");
    banner.set_revealed(false);

    let cancel = gtk::Button::with_label(&tr("Cancel"));
    let save = gtk::Button::with_label(&tr("Save"));
    save.add_css_class("suggested-action");
    let header = adw::HeaderBar::new();
    header.pack_start(&cancel);
    header.pack_end(&save);

    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.add_top_bar(&banner);
    view.set_content(Some(&page));
    window.set_content(Some(&view));

    {
        let window = window.clone();
        cancel.connect_clicked(move |_| window.close());
    }

    {
        let window = window.clone();
        save.connect_clicked(move |_| {
            let mut host = initial.clone();
            host.group = crate::hosts::normalize_group(group.text().as_str());
            host.name = name.text().trim().to_owned();
            host.description = description.text().to_string();
            host.host = address.text().trim().to_owned();
            host.port = port.text().trim().to_owned();
            host.kind = KINDS[kind.selected() as usize].to_owned();
            host.user = user.text().trim().to_owned();
            host.password = password.text().to_string();
            // A changed password replaces the stored one; an untouched one (possibly
            // undecryptable, shown empty) keeps the original ciphertext.
            if host.password != initial.password {
                host.stored_pass = None;
            }
            host.private_key = private_key.text().trim().to_owned();
            host.keepalive = keepalive.text().trim().to_owned();
            let buffer = commands_view.buffer();
            host.commands = buffer
                .text(&buffer.start_iter(), &buffer.end_iter(), false)
                .trim()
                .to_owned();
            host.tunnel = tunnels
                .text()
                .split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .collect();
            host.x11 = x11.is_active();
            host.agent = agent.is_active();
            host.compression = compression.is_active();
            host.log = log.is_active();
            (host.font_color, host.back_color) = colors.values();

            let result: Result<String, Vec<HostError>> = {
                let mut st = store.borrow_mut();
                match index {
                    Some(i) => st.config.update_host(i, host).map(|_| tr("Connection updated")),
                    None => st.config.add_host(host).map(|_| tr("Connection added")),
                }
            };

            match result {
                Err(errors) => {
                    let text = errors.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("; ");
                    banner.set_title(&text);
                    banner.set_revealed(true);
                }
                Ok(message) => {
                    if let Err(e) = store.borrow().save() {
                        banner.set_title(&tr_args("Could not save the configuration: {error}", &[("error", &e.to_string())]));
                        banner.set_revealed(true);
                        return;
                    }
                    on_saved(message);
                    window.close();
                }
            }
        });
    }

    window.present();
}

fn entry_row(title: &str, text: &str) -> adw::EntryRow {
    let row = adw::EntryRow::builder().title(title).build();
    row.set_text(text);
    row
}

fn switch_row(title: &str, active: bool) -> adw::SwitchRow {
    adw::SwitchRow::builder().title(title).active(active).build()
}
