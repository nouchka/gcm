//! GTK 4 / libadwaita user interface: main window with the grouped list of
//! connections and the actions on them.

mod colors;
mod dialogs;
mod group_editor;
mod host_editor;
mod preferences;
mod terminal_tab;
mod tree;
mod workspace;

use crate::i18n::{tr, tr_args};
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;
use vte::prelude::*;

use crate::config;
use crate::hosts::{is_same_or_inside, join_group, normalize_group, HostError};
use crate::update;
use crate::store::{SharedStore, Store};

pub const APP_ID: &str = "com.kuthulu.gcm";

pub fn run() -> gtk::glib::ExitCode {
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    app.add_main_option(
        "group",
        gtk::glib::Char::from(b'g'),
        gtk::glib::OptionFlags::NONE,
        gtk::glib::OptionArg::StringArray,
        &tr("Open all the connections of a group, e.g. prod/web (can be repeated)"),
        Some("GROUP"),
    );
    app.connect_activate(build_main_window);
    // gcm --group NAME starts the application, or asks the one already running, to open the group.
    app.connect_command_line(|app, command_line| {
        app.activate();
        let groups: Vec<String> = command_line
            .options_dict()
            .lookup_value("group", None)
            .and_then(|v| v.get())
            .unwrap_or_default();
        if let Some(window) = app.active_window() {
            for group in groups {
                let _ = window.activate_action("win.open-group", Some(&group.to_variant()));
            }
        }
        0
    });
    app.run()
}

fn build_main_window(app: &adw::Application) {
    // Already running (a second `gcm` was started): show the window instead of making another.
    if let Some(window) = app.active_window() {
        window.present();
        return;
    }
    let store: SharedStore = match config::default_config_dir()
        .ok_or_else(|| "HOME is not set".to_owned())
        .and_then(|dir| Store::open(&dir).map_err(|e| e.to_string()))
    {
        Ok(s) => Rc::new(RefCell::new(s)),
        Err(e) => {
            eprintln!("gcm: cannot open configuration: {e}");
            app.quit();
            return;
        }
    };

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Gnome Connexion Manager Reboot")
        .default_width(900)
        .default_height(600)
        .build();

    let toasts = adw::ToastOverlay::new();

    let tree = tree::Tree::new();
    let list = tree.list().clone();

    let empty = adw::StatusPage::builder()
        .icon_name("network-server-symbolic")
        .title(tr("No connections yet"))
        .description(tr("Use the + button to add a connection."))
        .build();

    let stack = gtk::Stack::new();
    stack.add_named(tree.widget(), Some("list"));
    stack.add_named(&empty, Some("empty"));

    // Re-reads the configuration and rebuilds the tree.
    let refresh: Rc<dyn Fn()> = {
        let tree = tree.clone();
        let stack = stack.clone();
        let store = store.clone();
        Rc::new(move || {
            let st = store.borrow();
            tree.rebuild(&st.config);
            let has_hosts = !st.config.hosts.is_empty();
            stack.set_visible_child_name(if has_hosts { "list" } else { "empty" });
        })
    };
    refresh();

    let header = adw::HeaderBar::new();
    let connect_btn = icon_button("media-playback-start-symbolic", &tr("Connect"));
    let reconnect_btn = icon_button("view-refresh-symbolic", &tr("Reconnect the selected tab (Ctrl+N)"));
    let local_btn = icon_button("utilities-terminal-symbolic", &tr("Open a local terminal (Ctrl+Shift+T)"));
    let add_btn = icon_button("list-add-symbolic", &tr("New connection"));
    let edit_btn = icon_button("document-edit-symbolic", &tr("Edit connection"));
    let dup_btn = icon_button("edit-copy-symbolic", &tr("Duplicate connection or group"));
    let del_btn = icon_button("user-trash-symbolic", &tr("Delete connection or group"));
    let prefs_btn = icon_button("emblem-system-symbolic", &tr("Preferences"));
    header.pack_start(&connect_btn);
    header.pack_start(&reconnect_btn);
    header.pack_start(&local_btn);
    header.pack_start(&add_btn);
    header.pack_start(&edit_btn);
    header.pack_start(&dup_btn);
    header.pack_end(&del_btn);
    header.pack_end(&prefs_btn);
    let cluster_btn = icon_button("network-workgroup-symbolic", &tr("Cluster: send input to several sessions"));
    let export_btn = icon_button("document-save-symbolic", &tr("Export connections"));
    let import_btn = icon_button("document-open-symbolic", &tr("Import connections"));
    header.pack_end(&cluster_btn);
    header.pack_end(&export_btn);
    header.pack_end(&import_btn);

    // Right pane: tabs of open connections, which can be split in two.
    let ws = workspace::Workspace::new();
    let split_menu = gio::Menu::new();
    split_menu.append(Some(&tr("Split side by side")), Some("win.split-horizontal"));
    split_menu.append(Some(&tr("Split top and bottom")), Some("win.split-vertical"));
    split_menu.append(Some(&tr("Merge panes")), Some("win.unsplit"));
    let split_btn = gtk::MenuButton::builder()
        .icon_name("view-dual-symbolic")
        .tooltip_text(tr("Split the terminal area"))
        .menu_model(&split_menu)
        .build();
    header.pack_end(&split_btn);

    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    paned.set_start_child(Some(&stack));
    paned.set_end_child(Some(ws.widget()));
    paned.set_position(280);
    paned.set_shrink_start_child(false);
    paned.set_resize_end_child(true);

    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&paned));
    toasts.set_child(Some(&view));
    window.set_content(Some(&toasts));

    // Callback used after the editor saves: notify and refresh the list.
    let on_saved = saved_callback(toasts.clone(), refresh.clone());

    // Folding a group is remembered in gcm.conf ([window] collapsed-folders).
    let on_fold: tree::FoldHandler = {
        let store = store.clone();
        let toasts = toasts.clone();
        Rc::new(move |folded| {
            store.borrow_mut().config.window.collapsed_folders = folded;
            if let Err(e) = store.borrow().save() {
                toasts.add_toast(adw::Toast::new(&tr_args("Could not save: {error}", &[("error", &e.to_string())])));
            }
        })
    };
    // Drag and drop: a connection or a group moves into the group dropped on.
    let on_drop: tree::DropHandler = {
        let store = store.clone();
        let toasts = toasts.clone();
        let refresh = refresh.clone();
        let tree = tree.clone();
        Rc::new(move |dragged, group| {
            let group = normalize_group(&group);
            let result = {
                let mut st = store.borrow_mut();
                match &dragged {
                    tree::Dragged::Host(i) => st.config.move_host(*i, &group).map(|()| tr("Connection moved")),
                    tree::Dragged::Group(path) => st.config.move_group(path, &group).map(|_| tr("Group moved")),
                }
            };
            let message = match result {
                Ok(message) => message,
                Err(HostError::GroupIntoItself) => {
                    toasts.add_toast(adw::Toast::new(&tr("A group cannot be moved into itself")));
                    return;
                }
                Err(e) => {
                    toasts.add_toast(adw::Toast::new(&e.to_string()));
                    return;
                }
            };
            // Show where it went: unfold the destination.
            store.borrow_mut().config.window.collapsed_folders.retain(|p| normalize_group(p) != group);
            if let Err(e) = store.borrow().save() {
                toasts.add_toast(adw::Toast::new(&tr_args("Could not save: {error}", &[("error", &e.to_string())])));
            }
            let key = match &dragged {
                tree::Dragged::Host(i) => tree::Tree::host_key(*i),
                tree::Dragged::Group(path) => {
                    let leaf = path.rsplit('/').next().unwrap_or(path);
                    tree::Tree::group_key(&join_group(&group, leaf))
                }
            };
            toasts.add_toast(adw::Toast::new(&message));
            // The rows are rebuilt once the drag has ended, not inside the drop signal.
            let refresh = refresh.clone();
            let tree = tree.clone();
            gtk::glib::idle_add_local_once(move || {
                refresh();
                tree.select(&key);
            });
        })
    };
    tree.set_handlers(on_fold, on_drop);

    {
        let window = window.clone();
        let store = store.clone();
        let on_saved = on_saved.clone();
        add_btn.connect_clicked(move |_| {
            host_editor::open(&window, store.clone(), None, on_saved.clone());
        });
    }

    let selected = {
        let list = list.clone();
        move || list.selected_row().and_then(|r| tree::Tree::host_of(&r))
    };

    let selected_group = {
        let list = list.clone();
        move || list.selected_row().and_then(|r| tree::Tree::group_of(&r))
    };

    {
        let window = window.clone();
        let ws = ws.clone();
        let toasts = toasts.clone();
        cluster_btn.connect_clicked(move |_| dialogs::open_cluster(&window, &ws, &toasts));
    }
    {
        let window = window.clone();
        let store = store.clone();
        let toasts = toasts.clone();
        export_btn.connect_clicked(move |_| dialogs::export(&window, store.clone(), &toasts));
    }
    {
        let window = window.clone();
        let store = store.clone();
        let toasts = toasts.clone();
        let refresh = refresh.clone();
        import_btn.connect_clicked(move |_| {
            dialogs::import(&window, store.clone(), &toasts, refresh.clone())
        });
    }

    // Right-click on a row: edit, duplicate and delete; a group also has its settings.
    {
        let window_ref = window.clone();
        let store = store.clone();
        let on_saved = on_saved.clone();
        let list_ref = list.clone();
        let selected_group = selected_group.clone();
        let action = gio::SimpleAction::new("group-settings", None);
        action.connect_activate(move |_, _| {
            if let Some(path) = selected_group() {
                group_editor::open(&window_ref, store.clone(), &path, on_saved.clone());
            }
        });
        window.add_action(&action);

        // The menu entries press the header buttons, which act on the selected row.
        for (name, button) in [("row-edit", edit_btn.clone()), ("row-duplicate", dup_btn.clone()), ("row-delete", del_btn.clone())] {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(move |_, _| button.emit_clicked());
            window.add_action(&action);
        }
        let group_menu = gio::Menu::new();
        group_menu.append(Some(&tr("Open all connections")), Some("win.group-open"));
        group_menu.append(Some(&tr("Group settings…")), Some("win.group-settings"));
        group_menu.append(Some(&tr("Duplicate")), Some("win.row-duplicate"));
        group_menu.append(Some(&tr("Delete")), Some("win.row-delete"));
        let host_menu = gio::Menu::new();
        host_menu.append(Some(&tr("Edit connection")), Some("win.row-edit"));
        host_menu.append(Some(&tr("Duplicate")), Some("win.row-duplicate"));
        host_menu.append(Some(&tr("Delete")), Some("win.row-delete"));
        let click = gtk::GestureClick::builder().button(3).build();
        click.connect_pressed(move |gesture, _, x, y| {
            let Some(row) = list_ref.row_at_y(y as i32) else { return };
            let menu = if tree::Tree::group_of(&row).is_some() { &group_menu } else { &host_menu };
            list_ref.select_row(Some(&row));
            let popover = gtk::PopoverMenu::from_model(Some(menu));
            popover.set_parent(&list_ref);
            popover.set_has_arrow(false);
            popover.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            popover.connect_closed(|p| {
                let p = p.clone();
                gtk::glib::idle_add_local_once(move || p.unparent());
            });
            popover.popup();
            gesture.set_state(gtk::EventSequenceState::Claimed);
        });
        list.add_controller(click);
    }

    // A shell on this machine, in a tab like any other (Ctrl+N reopens it once it has ended).
    let open_local: Rc<dyn Fn()> = {
        let store = store.clone();
        let ws = ws.clone();
        Rc::new(move || {
            let st = store.borrow();
            let host = config::Host {
                name: tr("Local terminal"),
                kind: crate::session::LOCAL_KIND.to_owned(),
                log: st.config.options.log_local.unwrap_or(false),
                ..config::Host::default()
            };
            terminal_tab::open(&ws, &host, &terminal_settings(&st.config), &st.log_dir(), terminal_tab::local_shell_dir(&ws).as_deref());
        })
    };
    {
        let open_local = open_local.clone();
        local_btn.connect_clicked(move |_| open_local());
    }

    // Keyboard shortcuts of the original GCM, acting on the tabs.
    let shortcut = |name: &str, accels: &[&str], f: Box<dyn Fn()>| {
        let action = gio::SimpleAction::new(name, None);
        action.connect_activate(move |_, _| f());
        window.add_action(&action);
        app.set_accels_for_action(&format!("win.{name}"), accels);
    };
    {
        let open_local = open_local.clone();
        shortcut("local-terminal", &["<Primary><Shift>t"], Box::new(move || open_local()));
    }
    {
        let ws = ws.clone();
        shortcut("close-tab", &["<Primary>w"], Box::new(move || {
            let tabs = ws.active_view();
            if let Some(page) = tabs.selected_page() {
                tabs.close_page(&page);
            }
        }));
    }
    {
        let ws = ws.clone();
        shortcut("next-tab", &["<Primary>Tab"], Box::new(move || {
            ws.active_view().select_next_page();
        }));
    }
    {
        let ws = ws.clone();
        shortcut("previous-tab", &["<Primary><Shift>Tab"], Box::new(move || {
            ws.active_view().select_previous_page();
        }));
    }
    {
        let accels: Vec<String> = (1..=9).map(|n| format!("<Alt>{n}")).collect();
        let accel_refs: Vec<&str> = accels.iter().map(String::as_str).collect();
        // One action per digit, so that each accelerator has its own target.
        for n in 1..=9 {
            let ws = ws.clone();
            shortcut(&format!("select-tab-{n}"), &[accel_refs[n - 1]], Box::new(move || {
                let tabs = ws.active_view();
                if (n as i32) <= tabs.n_pages() {
                    tabs.set_selected_page(&tabs.nth_page(n as i32 - 1));
                }
            }));
        }
    }
    {
        let ws = ws.clone();
        shortcut("reset-tab", &["<Primary><Shift>k"], Box::new(move || {
            if let Some(term) = ws.selected_terminal() {
                term.reset(true, true);
            }
        }));
    }

    {
        // Lets the tab menus show a message in the window.
        let toast = gio::SimpleAction::new("toast", Some(gtk::glib::VariantTy::STRING));
        let toasts = toasts.clone();
        toast.connect_activate(move |_, message| {
            if let Some(message) = message.and_then(|m| m.get::<String>()) {
                toasts.add_toast(adw::Toast::new(&message));
            }
        });
        window.add_action(&toast);
    }
    {
        let ws = ws.clone();
        shortcut("rename-tab", &["F2"], Box::new(move || ws.rename_selected()));
    }

    // Splitting the terminal area: Ctrl+Shift+E side by side, Ctrl+Shift+O
    // top and bottom, Ctrl+Shift+M merges the panes back.
    {
        let split_h = gio::SimpleAction::new("split-horizontal", None);
        let split_v = gio::SimpleAction::new("split-vertical", None);
        let unsplit = gio::SimpleAction::new("unsplit", None);
        for (action, orientation) in [(&split_h, gtk::Orientation::Horizontal), (&split_v, gtk::Orientation::Vertical)] {
            let ws = ws.clone();
            let toasts = toasts.clone();
            action.connect_activate(move |_, _| {
                if let Err(message) = ws.split(orientation) {
                    toasts.add_toast(adw::Toast::new(&message));
                }
            });
            window.add_action(action);
        }
        {
            let ws = ws.clone();
            unsplit.connect_activate(move |_, _| ws.unsplit());
            window.add_action(&unsplit);
        }
        app.set_accels_for_action("win.split-horizontal", &["<Primary><Shift>e"]);
        app.set_accels_for_action("win.split-vertical", &["<Primary><Shift>o"]);
        app.set_accels_for_action("win.unsplit", &["<Primary><Shift>m"]);
        // Splitting needs two sessions; merging needs a split.
        let update: Rc<dyn Fn()> = {
            let ws = ws.clone();
            Rc::new(move || {
                let can_split = ws.total_pages() >= 2 || ws.is_split();
                split_h.set_enabled(can_split);
                split_v.set_enabled(can_split);
                unsplit.set_enabled(ws.is_split());
            })
        };
        update();
        ws.set_on_change(update);
    }
    // Opens the preferences: from the header button or Ctrl+comma.
    let prefs_action = gio::SimpleAction::new("preferences", None);
    {
        let window = window.clone();
        let store = store.clone();
        let toasts = toasts.clone();
        prefs_action.connect_activate(move |_, _| preferences::open(&window, store.clone(), &toasts));
    }
    window.add_action(&prefs_action);
    app.set_accels_for_action("win.preferences", &["<Primary>comma"]);
    prefs_btn.connect_clicked(move |_| {
        prefs_action.activate(None);
    });

    // Reconnects the selected tab: from the Ctrl+N shortcut or the button.
    let reconnect_action = gio::SimpleAction::new("reconnect", None);
    {
        let ws = ws.clone();
        let toasts = toasts.clone();
        reconnect_action.connect_activate(move |_, _| {
            let Some(term) = ws.selected_terminal() else { return };
            match terminal_tab::reconnect(&ws, &term) {
                Ok(()) => toasts.add_toast(adw::Toast::new(&tr("Reconnecting…"))),
                Err(message) => toasts.add_toast(adw::Toast::new(&message)),
            }
        });
    }
    window.add_action(&reconnect_action);
    app.set_accels_for_action("win.reconnect", &["<Primary>n"]);
    reconnect_btn.connect_clicked(move |_| {
        reconnect_action.activate(None);
    });

    // Opens a tab for each of these connections, then one toast for all.
    let open_hosts: OpenHosts = {
        let store = store.clone();
        let ws = ws.clone();
        let toasts = toasts.clone();
        Rc::new(move |indexes| {
            let st = store.borrow();
            let settings = terminal_settings(&st.config);
            let log_dir = st.log_dir();
            let mut opened = 0;
            for host in indexes.iter().filter_map(|&i| st.config.hosts.get(i)) {
                // Variables of the group first, then the colors of the group.
                let mut host = st.config.expanded_host(host);
                let own = colors::parse(&host.font_color).zip(colors::parse(&host.back_color));
                if own.is_none() {
                    if let Some((text, back)) = st.config.group_colors(&host.group) {
                        (host.font_color, host.back_color) = (text, back);
                    }
                }
                terminal_tab::open(&ws, &host, &settings, &log_dir, None);
                opened += 1;
            }
            drop(st);
            let message = match opened {
                0 => return,
                1 => tr("Connecting…"),
                n => tr_args("Opening {count} connections…", &[("count", &n.to_string())]),
            };
            toasts.add_toast(adw::Toast::new(&message));
        })
    };
    // Right-click a group, "Open all": a tab for each connection of the group and its subgroups.
    {
        let open_hosts = open_hosts.clone();
        let store = store.clone();
        let selected_group = selected_group.clone();
        let action = gio::SimpleAction::new("group-open", None);
        action.connect_activate(move |_, _| {
            if let Some(path) = selected_group() {
                let indexes = store.borrow().config.hosts_under_group(&path);
                open_hosts(&indexes);
            }
        });
        window.add_action(&action);
    }
    // "open-group" with a group name, from `gcm --group NAME`.
    {
        let open_hosts = open_hosts.clone();
        let store = store.clone();
        let toasts = toasts.clone();
        let action = gio::SimpleAction::new("open-group", Some(gtk::glib::VariantTy::STRING));
        action.connect_activate(move |_, name| {
            let Some(name) = name.and_then(|n| n.get::<String>()) else { return };
            let found = store.borrow().config.find_group(&name);
            match found {
                Some(path) => {
                    let indexes = store.borrow().config.hosts_under_group(&path);
                    open_hosts(&indexes);
                }
                None => {
                    eprintln!("gcm: no group named '{name}'");
                    toasts.add_toast(adw::Toast::new(&tr_args("No group named “{name}”", &[("name", &name)])));
                }
            }
        });
        window.add_action(&action);
    }
    // Connects to the selected connection (double-click or the Connect button).
    let connect: Rc<dyn Fn(usize)> = {
        let open_hosts = open_hosts.clone();
        Rc::new(move |i| open_hosts(&[i]))
    };

    {
        let connect = connect.clone();
        let selected = selected.clone();
        shortcut("connect-selected", &["<Primary>Return"], Box::new(move || {
            if let Some(i) = selected() {
                connect(i);
            }
        }));
    }

    {
        let connect = connect.clone();
        let selected = selected.clone();
        connect_btn.connect_clicked(move |_| {
            if let Some(i) = selected() {
                connect(i);
            }
        });
    }

    {
        let connect = connect.clone();
        let tree = tree.clone();
        list.connect_row_activated(move |_, row| {
            if let Some(i) = tree::Tree::host_of(row) {
                connect(i);
            } else if let Some(path) = tree::Tree::group_of(row) {
                tree.toggle(&path);
            }
        });
    }

    {
        let window = window.clone();
        let store = store.clone();
        let on_saved = on_saved.clone();
        let selected = selected.clone();
        edit_btn.connect_clicked(move |_| {
            if let Some(i) = selected() {
                host_editor::open(&window, store.clone(), Some(i), on_saved.clone());
            }
        });
    }

    {
        let store = store.clone();
        let toasts = toasts.clone();
        let refresh = refresh.clone();
        let selected = selected.clone();
        let selected_group = selected_group.clone();
        dup_btn.connect_clicked(move |_| {
            // A group row copies the whole group; a connection row copies the connection.
            let (result, done) = match (selected(), selected_group()) {
                (Some(i), _) => (store.borrow_mut().config.duplicate_host(i).map(|_| ()), tr("Connection duplicated")),
                (None, Some(path)) => (store.borrow_mut().config.duplicate_group(&path).map(|_| ()), tr("Group duplicated")),
                (None, None) => return,
            };
            match result {
                Ok(()) => {
                    if let Err(e) = store.borrow().save() {
                        toasts.add_toast(adw::Toast::new(&tr_args("Could not save: {error}", &[("error", &e.to_string())])));
                    }
                    refresh();
                    toasts.add_toast(adw::Toast::new(&done));
                }
                Err(e) => toasts.add_toast(adw::Toast::new(&e.to_string())),
            }
        });
    }

    {
        let window = window.clone();
        let store = store.clone();
        let toasts = toasts.clone();
        let refresh = refresh.clone();
        let selected = selected.clone();
        let selected_group = selected_group.clone();
        del_btn.connect_clicked(move |_| {
            // A connection row deletes the connection; a group row the group and all it holds.
            enum Target {
                Host(usize),
                Group(String),
            }
            let (target, name, count) = match (selected(), selected_group()) {
                (Some(i), _) => {
                    let name = store.borrow().config.hosts.get(i).map(|h| h.name.clone()).unwrap_or_default();
                    (Target::Host(i), name, 1)
                }
                (None, Some(path)) => {
                    let count = store.borrow().config.hosts.iter().filter(|h| is_same_or_inside(&normalize_group(&h.group), &path)).count();
                    (Target::Group(path.clone()), path, count)
                }
                (None, None) => return,
            };
            let dialog = match target {
                Target::Host(_) => adw::AlertDialog::builder()
                    .heading(tr("Delete connection?"))
                    .body(tr_args("“{name}” will be removed from the configuration.", &[("name", &name)]))
                    .build(),
                Target::Group(_) => adw::AlertDialog::builder()
                    .heading(tr("Delete group?"))
                    .body(tr_args("The group “{name}” and its {count} connection(s) will be removed from the configuration.", &[("name", &name), ("count", &count.to_string())]))
                    .build(),
            };
            dialog.add_response("cancel", &tr("Cancel"));
            dialog.add_response("delete", &tr("Delete"));
            dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
            dialog.set_default_response(Some("cancel"));
            dialog.set_close_response("cancel");
            let store = store.clone();
            let toasts = toasts.clone();
            let refresh = refresh.clone();
            dialog.connect_response(None, move |_, response| {
                if response != "delete" {
                    return;
                }
                let removed = match &target {
                    Target::Host(i) => store.borrow_mut().config.remove_host(*i).map(|_| ()),
                    Target::Group(path) => store.borrow_mut().config.delete_group(path).map(|_| ()),
                };
                if let Err(e) = removed {
                    toasts.add_toast(adw::Toast::new(&e.to_string()));
                    return;
                }
                if let Err(e) = store.borrow().save() {
                    toasts.add_toast(adw::Toast::new(&tr_args("Could not save: {error}", &[("error", &e.to_string())])));
                }
                refresh();
            });
            dialog.present(Some(&window));
        });
    }

    window.present();

    // Tell the user when saved passwords could not be decrypted (and were kept as they were).
    let undecryptable = store.borrow().config.undecryptable_count();
    if undecryptable > 0 {
        let message = tr_args("{count} saved password(s) could not be decrypted and were kept unchanged.", &[("count", &undecryptable.to_string())]);
        toasts.add_toast(adw::Toast::new(&message));
    }

    // Update check two seconds after the start, unless disabled (as in the original).
    if store.borrow().config.options.check_updates.unwrap_or(true) {
        let window = window.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(2), move || {
            start_update_check(&window);
        });
    }
}

/// Runs the check on a thread; the result is shown on the main loop, if any.
/// Errors (no network, site down) are ignored, as in the original.
fn start_update_check(window: &adw::ApplicationWindow) {
    let current = env!("CARGO_PKG_VERSION");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(update::check(current));
    });
    let window = window.clone();
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
        match rx.try_recv() {
            Ok(Ok(Some(newer))) => {
                show_update_dialog(&window, current, &newer);
                gtk::glib::ControlFlow::Break
            }
            Ok(_) => gtk::glib::ControlFlow::Break,
            Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
        }
    });
}

fn show_update_dialog(window: &adw::ApplicationWindow, current: &str, newer: &str) {
    let body = format!(
        "{}\n\n{}\n{}",
        tr_args("A new version is available at {url}", &[("url", update::DOWNLOAD_PAGE)]),
        tr_args("Current version: {current}", &[("current", current)]),
        tr_args("New version: {new}", &[("new", newer)]),
    );
    let dialog = adw::AlertDialog::builder()
        .heading(tr("Update available"))
        .body(body)
        .build();
    dialog.add_response("close", &tr("Close"));
    dialog.set_close_response("close");
    dialog.present(Some(window));
}

/// Returns a callback that shows a confirmation toast and refreshes the list.
/// Opens a tab for each of the connections (indexes into the configuration).
type OpenHosts = Rc<dyn Fn(&[usize])>;

/// Font, scrollback, TERM and colors that the preferences give to new terminals.
fn terminal_settings(config: &config::Config) -> terminal_tab::TerminalSettings {
    terminal_tab::TerminalSettings {
        font: config.options.font_or_default(),
        scrollback: config.options.scrollback_or_default(),
        term: config.options.term_or_default(),
        text_color: config.options.font_color.clone().unwrap_or_default(),
        back_color: config.options.back_color.clone().unwrap_or_default(),
    }
}

fn saved_callback(toasts: adw::ToastOverlay, refresh: Rc<dyn Fn()>) -> Rc<dyn Fn(String)> {
    Rc::new(move |message: String| {
        toasts.add_toast(adw::Toast::new(&message));
        refresh();
    })
}

fn icon_button(icon: &str, tooltip: &str) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .build()
}
