//! The area on the right of the window: the tabs of the open sessions. With
//! two or more sessions it can be split in two panes, side by side or one
//! above the other, each with its own tabs. Tabs move between the panes by
//! dragging, and a pane that becomes empty goes away.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use adw::prelude::*;
use gtk::{gio, glib};

use crate::i18n::tr;
use crate::ui::terminal_tab::Sessions;

struct Pane {
    view: adw::TabView,
    root: gtk::Box,
}

pub struct Workspace {
    paned: gtk::Paned,
    /// One pane, or two when the area is split. The first is never empty of
    /// meaning: it stays when the second goes away.
    panes: RefCell<Vec<Pane>>,
    /// The pane that last had the focus: where new sessions open.
    active: RefCell<adw::TabView>,
    /// Set while pages are being moved, so that the temporary state is not tidied.
    busy: Cell<bool>,
    sessions: Rc<Sessions>,
    on_change: RefCell<Option<Rc<dyn Fn()>>>,
}

impl Workspace {
    pub fn new() -> Rc<Workspace> {
        let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
        paned.set_wide_handle(true);
        paned.set_resize_start_child(true);
        paned.set_resize_end_child(true);
        paned.set_shrink_start_child(false);
        paned.set_shrink_end_child(false);
        let first = Pane::new();
        paned.set_start_child(Some(&first.root));
        let ws = Rc::new(Workspace {
            paned,
            active: RefCell::new(first.view.clone()),
            panes: RefCell::new(Vec::new()),
            busy: Cell::new(false),
            sessions: Sessions::new(),
            on_change: RefCell::new(None),
        });
        ws.wire(&first);
        ws.panes.borrow_mut().push(first);
        ws
    }

    pub fn widget(&self) -> &gtk::Paned {
        &self.paned
    }

    pub fn sessions(&self) -> &Rc<Sessions> {
        &self.sessions
    }

    /// Called whenever the number of tabs or panes changes.
    pub fn set_on_change(&self, callback: Rc<dyn Fn()>) {
        *self.on_change.borrow_mut() = Some(callback);
    }

    /// The pane where new sessions open and where the tab shortcuts act.
    pub fn active_view(&self) -> adw::TabView {
        self.active.borrow().clone()
    }

    pub fn is_split(&self) -> bool {
        self.panes.borrow().len() > 1
    }

    pub fn total_pages(&self) -> i32 {
        self.panes.borrow().iter().map(|p| p.view.n_pages()).sum()
    }

    /// Every open terminal with its tab title, first pane first.
    pub fn terminals(&self) -> Vec<(String, vte::Terminal)> {
        let mut found = Vec::new();
        for pane in self.panes.borrow().iter() {
            for i in 0..pane.view.n_pages() {
                let page = pane.view.nth_page(i);
                if let Ok(term) = page.child().downcast::<vte::Terminal>() {
                    found.push((page.title().to_string(), term));
                }
            }
        }
        found
    }

    /// The tab holding `term`, or None when the tab has been closed.
    /// (adw::TabView::page panics for a widget that is not one of its pages.)
    pub fn page_of(&self, term: &vte::Terminal) -> Option<adw::TabPage> {
        let widget: &gtk::Widget = term.upcast_ref();
        self.panes.borrow().iter().find_map(|pane| {
            (0..pane.view.n_pages()).map(|i| pane.view.nth_page(i)).find(|page| page.child() == *widget)
        })
    }

    /// Asks for a new title for the selected tab of the active pane.
    pub fn rename_selected(&self) {
        if let Some(page) = self.active_view().selected_page() {
            rename_page(&page, &self.paned);
        }
    }

    /// The selected terminal of the active pane.
    pub fn selected_terminal(&self) -> Option<vte::Terminal> {
        self.active_view().selected_page()?.child().downcast::<vte::Terminal>().ok()
    }

    /// Splits the area in two panes, moving the selected tab into the new one;
    /// when it is already split, only changes the layout. Needs two sessions.
    pub fn split(self: &Rc<Self>, orientation: gtk::Orientation) -> Result<(), String> {
        if !self.is_split() {
            if self.total_pages() < 2 {
                return Err(tr("Open at least two sessions to split the view"));
            }
            self.busy.set(true);
            let second = Pane::new();
            self.wire(&second);
            let first = self.panes.borrow()[0].view.clone();
            // The selected tab of a single pane with two tabs or more: the other stays.
            if let Some(page) = first.selected_page() {
                first.transfer_page(&page, &second.view, 0);
                second.view.set_selected_page(&page);
            }
            self.attach_second(second, false);
            self.busy.set(false);
        }
        self.set_layout(orientation);
        self.focus_selected();
        self.changed();
        Ok(())
    }

    /// Makes `second` the other pane, after the first or before it.
    fn attach_second(&self, second: Pane, before: bool) {
        let first_root = self.panes.borrow()[0].root.clone();
        self.paned.set_start_child(None::<&gtk::Widget>);
        self.paned.set_end_child(None::<&gtk::Widget>);
        if before {
            self.paned.set_start_child(Some(&second.root));
            self.paned.set_end_child(Some(&first_root));
        } else {
            self.paned.set_start_child(Some(&first_root));
            self.paned.set_end_child(Some(&second.root));
        }
        *self.active.borrow_mut() = second.view.clone();
        if before {
            self.panes.borrow_mut().insert(0, second);
        } else {
            self.panes.borrow_mut().push(second);
        }
    }

    /// Orientation of the split, with the divider in the middle.
    fn set_layout(&self, orientation: gtk::Orientation) {
        self.paned.set_orientation(orientation);
        let paned = self.paned.clone();
        glib::idle_add_local_once(move || {
            let size = if paned.orientation() == gtk::Orientation::Horizontal { paned.width() } else { paned.height() };
            paned.set_position(size / 2);
        });
    }

    /// Moves a tab to the other pane, creating it first (below or on the right)
    /// when the area is not split yet. Needs two sessions to split.
    pub fn move_tab_aside(self: &Rc<Self>, page: &adw::TabPage, orientation: gtk::Orientation) -> Result<(), String> {
        let from = self.view_of(page).ok_or_else(|| tr("This tab is already closed"))?;
        let target = if self.is_split() {
            self.set_layout(orientation);
            let other = self.panes.borrow().iter().map(|p| p.view.clone()).find(|v| *v != from);
            other.expect("two panes")
        } else {
            if self.total_pages() < 2 {
                return Err(tr("Open at least two sessions to split the view"));
            }
            self.new_pane(orientation, false)
        };
        self.busy.set(true);
        from.transfer_page(page, &target, target.n_pages());
        target.set_selected_page(page);
        self.busy.set(false);
        *self.active.borrow_mut() = target;
        self.tidy();
        self.focus_selected();
        Ok(())
    }

    /// Adds the second pane and returns its tab view.
    fn new_pane(self: &Rc<Self>, orientation: gtk::Orientation, before: bool) -> adw::TabView {
        let second = Pane::new();
        self.wire(&second);
        let view = second.view.clone();
        self.attach_second(second, before);
        self.set_layout(orientation);
        self.changed();
        view
    }

    /// The pointer position in the coordinates of the workspace, with its size.
    fn pointer_position(&self) -> Option<(f64, f64, f64, f64)> {
        let widget: &gtk::Widget = self.paned.upcast_ref();
        let native = widget.native()?;
        let surface = native.surface()?;
        let pointer = surface.display().default_seat()?.pointer()?;
        let (x, y, _) = surface.device_position(&pointer)?;
        let (dx, dy) = native.surface_transform();
        let point = native.upcast_ref::<gtk::Widget>().compute_point(widget, &gtk::graphene::Point::new((x - dx) as f32, (y - dy) as f32))?;
        Some((point.x() as f64, point.y() as f64, widget.width() as f64, widget.height() as f64))
    }

    /// A tab was dragged out of every tab bar and dropped on the terminal area:
    /// the pane that receives it. Over a split pane that is the pane it was
    /// dropped on; otherwise the area splits on the side nearest to the drop
    /// point (right, left, bottom or top edge).
    fn pane_for_dropped_tab(self: &Rc<Self>, from: &adw::TabView) -> Option<adw::TabView> {
        let (x, y, width, height) = self.pointer_position()?;
        if self.is_split() {
            let panes = self.panes.borrow();
            let target = panes.iter().find(|pane| {
                pane.root.compute_point(&self.paned, &gtk::graphene::Point::new(0.0, 0.0)).is_some_and(|o| {
                    let (ox, oy) = (o.x() as f64, o.y() as f64);
                    x >= ox && y >= oy && x < ox + pane.root.width() as f64 && y < oy + pane.root.height() as f64
                })
            })?;
            return (target.view != *from).then(|| target.view.clone());
        }
        if self.total_pages() < 2 || width <= 0.0 || height <= 0.0 {
            return None;
        }
        let (nx, ny) = (x / width - 0.5, y / height - 0.5);
        Some(if nx.abs() > ny.abs() {
            self.new_pane(gtk::Orientation::Horizontal, nx < 0.0)
        } else {
            self.new_pane(gtk::Orientation::Vertical, ny < 0.0)
        })
    }

    /// The pane holding `page`.
    fn view_of(&self, page: &adw::TabPage) -> Option<adw::TabView> {
        let child = page.child();
        self.panes.borrow().iter().find_map(|pane| {
            (0..pane.view.n_pages()).any(|i| pane.view.nth_page(i).child() == child).then(|| pane.view.clone())
        })
    }

    /// Puts every tab back in the first pane and removes the second.
    pub fn unsplit(self: &Rc<Self>) {
        if !self.is_split() {
            return;
        }
        self.busy.set(true);
        let second = self.panes.borrow_mut().pop().expect("two panes");
        let first = self.panes.borrow()[0].view.clone();
        while second.view.n_pages() > 0 {
            let page = second.view.nth_page(0);
            second.view.transfer_page(&page, &first, first.n_pages());
        }
        self.paned.set_end_child(None::<&gtk::Widget>);
        *self.active.borrow_mut() = first;
        self.busy.set(false);
        self.focus_selected();
        self.changed();
    }

    fn focus_selected(&self) {
        if let Some(term) = self.selected_terminal() {
            term.grab_focus();
        }
    }

    fn changed(&self) {
        let callback = self.on_change.borrow().clone();
        if let Some(callback) = callback {
            callback();
        }
    }

    /// After tabs came or went: a pane left without tabs is removed.
    fn tidy(self: &Rc<Self>) {
        if self.busy.get() {
            return;
        }
        let empty = self.panes.borrow().iter().any(|p| p.view.n_pages() == 0);
        if self.is_split() && empty {
            self.unsplit();
        } else {
            self.changed();
        }
    }

    /// Connects the signals of a new pane to this workspace.
    fn wire(self: &Rc<Self>, pane: &Pane) {
        let sessions = self.sessions.clone();
        pane.view.connect_close_page(move |view, page| {
            if let Ok(term) = page.child().downcast::<vte::Terminal>() {
                sessions.forget(&term);
            }
            view.close_page_finish(page, true);
            glib::Propagation::Stop
        });

        let weak: Weak<Workspace> = Rc::downgrade(self);
        // A tab dragged out of the tab bars and dropped on the terminal area.
        pane.view.connect_create_window({
            let weak = weak.clone();
            move |view| weak.upgrade().and_then(|ws| ws.pane_for_dropped_tab(view))
        });

        // Right click on a tab: rename it.
        let menu = gio::Menu::new();
        menu.append(Some(&tr("Rename")), Some("tab.rename"));
        menu.append(Some(&tr("Move to the right")), Some("tab.move-right"));
        menu.append(Some(&tr("Move below")), Some("tab.move-below"));
        pane.view.set_menu_model(Some(&menu));
        let clicked: Rc<RefCell<Option<adw::TabPage>>> = Rc::new(RefCell::new(None));
        {
            let clicked = clicked.clone();
            pane.view.connect_setup_menu(move |_, page| *clicked.borrow_mut() = page.cloned());
        }
        let rename = gio::SimpleAction::new("rename", None);
        {
            let root = pane.root.downgrade();
            let clicked = clicked.clone();
            rename.connect_activate(move |_, _| {
                let page = clicked.borrow().clone();
                if let (Some(page), Some(root)) = (page, root.upgrade()) {
                    rename_page(&page, &root);
                }
            });
        }
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(&rename);
        for (name, orientation) in [("move-right", gtk::Orientation::Horizontal), ("move-below", gtk::Orientation::Vertical)] {
            let action = gio::SimpleAction::new(name, None);
            let (weak, clicked, root) = (weak.clone(), clicked.clone(), pane.root.downgrade());
            action.connect_activate(move |_, _| {
                let page = clicked.borrow().clone();
                let (Some(ws), Some(page)) = (weak.upgrade(), page) else { return };
                if let Err(message) = ws.move_tab_aside(&page, orientation) {
                    if let Some(root) = root.upgrade() {
                        let _ = root.activate_action("win.toast", Some(&message.to_variant()));
                    }
                }
            });
            actions.add_action(&action);
        }
        pane.root.insert_action_group("tab", Some(&actions));

        pane.view.connect_n_pages_notify(move |_| {
            // Not inside the signal: the pages may still be moving.
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(ws) = weak.upgrade() {
                    ws.tidy();
                }
            });
        });

        // The pane where the user works is the one new sessions open in.
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(self);
        let view = pane.view.downgrade();
        focus.connect_enter(move |_| {
            if let (Some(ws), Some(view)) = (weak.upgrade(), view.upgrade()) {
                *ws.active.borrow_mut() = view;
            }
        });
        pane.root.add_controller(focus);
    }
}

/// Asks for a new title for a tab.
fn rename_page(page: &adw::TabPage, parent: &impl IsA<gtk::Widget>) {
    let entry = gtk::Entry::builder().text(page.title()).activates_default(true).build();
    let dialog = adw::AlertDialog::builder().heading(tr("Rename the tab")).build();
    dialog.set_extra_child(Some(&entry));
    dialog.add_response("cancel", &tr("Cancel"));
    dialog.add_response("rename", &tr("Rename"));
    dialog.set_response_appearance("rename", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("rename"));
    dialog.set_close_response("cancel");
    let page = page.clone();
    let field = entry.clone();
    dialog.connect_response(None, move |_, response| {
        let title = field.text().trim().to_string();
        if response == "rename" && !title.is_empty() {
            page.set_title(&title);
        }
    });
    dialog.present(Some(parent));
    entry.grab_focus();
    entry.select_region(0, -1);
}

impl Pane {
    fn new() -> Pane {
        let view = adw::TabView::new();
        view.set_vexpand(true);
        let bar = adw::TabBar::builder().view(&view).autohide(false).build();
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&bar);
        root.append(&view);
        Pane { view, root }
    }
}
