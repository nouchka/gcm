//! The tree of connections shown in the left pane: groups that fold and
//! unfold (and nest, with "/" in the group name), and drag and drop to move a
//! connection or a whole group to another group.
//!
//! Rows are kept in one flat list. Folding only hides rows, so the selection
//! and the scroll position survive. Rows carry their identity as widget name:
//! `host-N` (index in the configuration) or `group-<path>`.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};

use crate::config::Config;
use crate::hosts::{is_same_or_inside, normalize_group, NodeKind, TreeRow};

/// Something picked up with the mouse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dragged {
    Host(usize),
    Group(String),
}

impl Dragged {
    fn encode(&self) -> String {
        match self {
            Dragged::Host(i) => format!("host:{i}"),
            Dragged::Group(path) => format!("group:{path}"),
        }
    }

    fn decode(text: &str) -> Option<Dragged> {
        let (kind, rest) = text.split_once(':')?;
        match kind {
            "host" => rest.parse().ok().map(Dragged::Host),
            "group" if !rest.is_empty() => Some(Dragged::Group(rest.to_owned())),
            _ => None,
        }
    }
}

/// Called when something is dropped; the group is the destination ("" for the top level).
pub type DropHandler = Rc<dyn Fn(Dragged, String)>;
/// Called with the folded groups whenever the user folds or unfolds one.
pub type FoldHandler = Rc<dyn Fn(Vec<String>)>;

// Compact rows: the sidebar style gives each row a tall minimum height and padding.
const CSS: &str = ".gcm-drop-hover { background-color: alpha(@accent_bg_color, 0.3); }
.gcm-tree > row { min-height: 0; padding-top: 0; padding-bottom: 0; }
.gcm-tree > row button { min-height: 0; min-width: 0; padding: 0 4px; }";
const INDENT: i32 = 16;

pub struct Tree {
    scroller: gtk::ScrolledWindow,
    list: gtk::ListBox,
    rows: RefCell<Vec<TreeRow>>,
    arrows: RefCell<Vec<Option<gtk::Image>>>,
    folded: RefCell<HashSet<String>>,
    on_fold: RefCell<Option<FoldHandler>>,
    on_drop: RefCell<Option<DropHandler>>,
}

impl Tree {
    pub fn new() -> Rc<Tree> {
        install_css();
        let list = gtk::ListBox::new();
        list.add_css_class("navigation-sidebar");
        list.add_css_class("gcm-tree");
        list.set_selection_mode(gtk::SelectionMode::Single);
        // A click selects; double-click or Enter connects (or folds a group).
        list.set_activate_on_single_click(false);
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&list)
            .build();
        let tree = Rc::new(Tree {
            scroller,
            list,
            rows: RefCell::new(Vec::new()),
            arrows: RefCell::new(Vec::new()),
            folded: RefCell::new(HashSet::new()),
            on_fold: RefCell::new(None),
            on_drop: RefCell::new(None),
        });

        // Dropping on the empty part of the pane moves to the top level.
        tree.add_drop_target(tree.scroller.upcast_ref(), String::new(), false);

        // Left folds and Right unfolds the selected group.
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(&tree);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(tree) = weak.upgrade() else { return glib::Propagation::Proceed };
            let Some(path) = tree.selected_group() else { return glib::Propagation::Proceed };
            match key {
                gdk::Key::Right => tree.set_folded(&path, false),
                gdk::Key::Left => tree.set_folded(&path, true),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        tree.list.add_controller(keys);
        tree
    }

    pub fn widget(&self) -> &gtk::ScrolledWindow {
        &self.scroller
    }

    pub fn list(&self) -> &gtk::ListBox {
        &self.list
    }

    pub fn set_handlers(&self, on_fold: FoldHandler, on_drop: DropHandler) {
        *self.on_fold.borrow_mut() = Some(on_fold);
        *self.on_drop.borrow_mut() = Some(on_drop);
    }

    /// Group path of a row, None for a connection row.
    pub fn group_of(row: &gtk::ListBoxRow) -> Option<String> {
        row.widget_name().as_str().strip_prefix("group-").map(str::to_owned)
    }

    /// Index in the configuration of a connection row, None for a group row.
    pub fn host_of(row: &gtk::ListBoxRow) -> Option<usize> {
        row.widget_name().as_str().strip_prefix("host-")?.parse().ok()
    }

    pub fn host_key(index: usize) -> String {
        format!("host-{index}")
    }

    pub fn group_key(path: &str) -> String {
        format!("group-{path}")
    }

    fn selected_group(&self) -> Option<String> {
        self.list.selected_row().and_then(|r| Tree::group_of(&r))
    }

    /// Selects the row with this widget name, if there is one.
    pub fn select(&self, key: &str) {
        let mut i = 0;
        while let Some(row) = self.list.row_at_index(i) {
            if row.widget_name() == key {
                self.list.select_row(Some(&row));
                row.grab_focus();
                return;
            }
            i += 1;
        }
    }

    /// Rebuilds every row from the configuration. The folded groups are read
    /// from `config.window.collapsed_folders`.
    pub fn rebuild(self: &Rc<Self>, config: &Config) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        let rows = config.tree_rows();
        *self.folded.borrow_mut() = config
            .window
            .collapsed_folders
            .iter()
            .map(|p| normalize_group(p))
            .filter(|p| !p.is_empty())
            .collect();

        let mut arrows = Vec::with_capacity(rows.len());
        for row in &rows {
            let (widget, arrow) = self.make_row(row, config);
            self.list.append(&widget);
            arrows.push(arrow);
        }
        *self.rows.borrow_mut() = rows;
        *self.arrows.borrow_mut() = arrows;
        self.refresh_folds();
    }

    pub fn toggle(self: &Rc<Self>, path: &str) {
        let folded = self.folded.borrow().contains(path);
        self.set_folded(path, !folded);
    }

    pub fn set_folded(self: &Rc<Self>, path: &str, folded: bool) {
        let changed = if folded {
            self.folded.borrow_mut().insert(path.to_owned())
        } else {
            self.folded.borrow_mut().remove(path)
        };
        if !changed {
            return;
        }
        self.refresh_folds();
        let handler = self.on_fold.borrow().clone();
        if let Some(handler) = handler {
            handler(self.folded_groups());
        }
    }

    /// Folded groups that still exist, sorted.
    fn folded_groups(&self) -> Vec<String> {
        let rows = self.rows.borrow();
        let mut groups: Vec<String> = self
            .folded
            .borrow()
            .iter()
            .filter(|p| rows.iter().any(|r| r.kind == NodeKind::Group && &r.path == *p))
            .cloned()
            .collect();
        groups.sort();
        groups
    }

    /// Shows or hides the rows and turns the arrows to match the folded groups.
    fn refresh_folds(&self) {
        let folded = self.folded.borrow();
        let rows = self.rows.borrow();
        let arrows = self.arrows.borrow();
        for (i, info) in rows.iter().enumerate() {
            let Some(row) = self.list.row_at_index(i as i32) else { continue };
            let hidden = folded.iter().any(|f| match info.kind {
                NodeKind::Group => *f != info.path && is_same_or_inside(&info.path, f),
                NodeKind::Host(_) => is_same_or_inside(&info.path, f),
            });
            row.set_visible(!hidden);
            if let Some(Some(arrow)) = arrows.get(i) {
                arrow.set_icon_name(Some(if folded.contains(&info.path) { "pan-end-symbolic" } else { "pan-down-symbolic" }));
            }
        }
    }

    fn make_row(self: &Rc<Self>, info: &TreeRow, config: &Config) -> (gtk::ListBoxRow, Option<gtk::Image>) {
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        content.set_margin_top(1);
        content.set_margin_bottom(1);
        content.set_margin_end(8);
        content.set_margin_start(4 + INDENT * info.depth as i32);

        let row = gtk::ListBoxRow::new();
        let (dragged, drop_group, arrow) = match info.kind {
            NodeKind::Group => {
                let arrow = gtk::Image::from_icon_name("pan-down-symbolic");
                let button = gtk::Button::builder().child(&arrow).has_frame(false).focusable(false).build();
                button.add_css_class("flat");
                let weak = Rc::downgrade(self);
                let path = info.path.clone();
                button.connect_clicked(move |_| {
                    if let Some(tree) = weak.upgrade() {
                        tree.toggle(&path);
                    }
                });
                content.append(&button);
                content.append(&gtk::Image::from_icon_name("folder-symbolic"));
                let name = gtk::Label::builder().label(&info.label).xalign(0.0).hexpand(true).build();
                name.add_css_class("heading");
                content.append(&name);
                content.append(&gtk::Label::builder().label(info.count.to_string()).css_classes(vec!["dim-label".to_owned()]).build());
                row.set_widget_name(&Tree::group_key(&info.path));
                (Dragged::Group(info.path.clone()), info.path.clone(), Some(arrow))
            }
            NodeKind::Host(i) => {
                let h = &config.hosts[i];
                // Same width as the arrow button of a group, so names line up.
                let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                spacer.set_size_request(28, -1);
                content.append(&spacer);
                // One line: the name; the details are in the tooltip.
                let name = gtk::Label::builder().label(&h.name).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
                content.append(&name);
                row.set_tooltip_text(Some(&format!("{}@{}:{} · {}", h.user, h.host, h.port, h.kind)));
                row.set_widget_name(&Tree::host_key(i));
                (Dragged::Host(i), info.path.clone(), None)
            }
        };
        row.set_child(Some(&content));
        self.add_drag_source(&row, &dragged);
        self.add_drop_target(row.upcast_ref(), drop_group, true);
        (row, arrow)
    }

    fn add_drag_source(&self, row: &gtk::ListBoxRow, dragged: &Dragged) {
        let source = gtk::DragSource::builder().actions(gdk::DragAction::MOVE).build();
        let payload = dragged.encode();
        source.connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&payload.to_value())));
        let row_weak = row.downgrade();
        source.connect_drag_begin(move |source, _| {
            if let Some(row) = row_weak.upgrade() {
                let paintable = gtk::WidgetPaintable::new(Some(&row));
                source.set_icon(Some(&paintable), 0, 0);
            }
        });
        row.add_controller(source);
    }

    /// Makes `widget` accept drops that move something into `group`. With
    /// `highlight` the widget is tinted while something is over it.
    fn add_drop_target(self: &Rc<Self>, widget: &gtk::Widget, group: String, highlight: bool) {
        let target = gtk::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
        let widget_weak = widget.downgrade();
        target.connect_enter(move |_, _, _| {
            if let Some(w) = widget_weak.upgrade().filter(|_| highlight) {
                w.add_css_class("gcm-drop-hover");
            }
            gdk::DragAction::MOVE
        });
        let widget_weak = widget.downgrade();
        target.connect_leave(move |_| {
            if let Some(w) = widget_weak.upgrade() {
                w.remove_css_class("gcm-drop-hover");
            }
        });
        let widget_weak = widget.downgrade();
        let tree_weak = Rc::downgrade(self);
        target.connect_drop(move |_, value, _, _| {
            if let Some(w) = widget_weak.upgrade() {
                w.remove_css_class("gcm-drop-hover");
            }
            let Ok(text) = value.get::<String>() else { return false };
            let Some(dragged) = Dragged::decode(&text) else { return false };
            let Some(tree) = tree_weak.upgrade() else { return false };
            let handler = tree.on_drop.borrow().clone();
            match handler {
                Some(handler) => {
                    handler(dragged, group.clone());
                    true
                }
                None => false,
            }
        });
        widget.add_controller(target);
    }
}

fn install_css() {
    let provider = gtk::CssProvider::new();
    #[allow(deprecated)]
    provider.load_from_data(CSS);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragged_items_survive_the_round_trip() {
        for d in [Dragged::Host(7), Dragged::Group("prod/web".into()), Dragged::Group("a:b".into())] {
            assert_eq!(Dragged::decode(&d.encode()), Some(d));
        }
        assert_eq!(Dragged::decode("host:x"), None);
        assert_eq!(Dragged::decode("group:"), None);
        assert_eq!(Dragged::decode("other:1"), None);
        assert_eq!(Dragged::decode("text"), None);
    }
}
