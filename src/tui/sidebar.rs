//! The sidebar tree of the terminal application: groups that fold and unfold,
//! and connections, in the same order as the GTK window.

use std::collections::HashSet;

use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, List, ListItem, ListState};
use ratatui::Frame;

use crate::config::Config;
use crate::hosts::{normalize_group, NodeKind, TreeRow};

pub struct Sidebar {
    all: Vec<TreeRow>,
    pub rows: Vec<TreeRow>,
    pub selected: usize,
    folded: HashSet<String>,
    pub state: ListState,
}

impl Sidebar {
    pub fn new(config: &Config) -> Self {
        let folded = config
            .window
            .collapsed_folders
            .iter()
            .map(|p| normalize_group(p))
            .filter(|p| !p.is_empty())
            .collect();
        let all = config.tree_rows();
        let rows = visible_rows(&all, &folded);
        Sidebar { all, rows, selected: 0, folded, state: ListState::default() }
    }

    pub fn rebuild(&mut self, config: &Config) {
        let selected = self.selected_row().map(|r| (r.kind.clone(), r.path.clone(), r.label.clone()));
        self.all = config.tree_rows();
        self.rows = visible_rows(&self.all, &self.folded);
        if let Some((kind, path, label)) = selected {
            if let Some(i) = self
                .rows
                .iter()
                .position(|r| r.kind == kind && r.path == path && r.label == label)
            {
                self.selected = i;
            }
        }
        self.clamp();
    }

    /// Draws this tree inside a bordered list, highlighting the active row.
    pub fn draw(&mut self, frame: &mut Frame, area: Rect, title: &str, border: Style) {
        let items: Vec<ListItem> = self
            .rows
            .iter()
            .map(|row| {
                let indent = "  ".repeat(row.depth);
                match row.kind {
                    NodeKind::Group => {
                        let arrow = if self.is_folded(&row.path) { "▸" } else { "▾" };
                        ListItem::new(Line::from(vec![
                            Span::raw(indent),
                            Span::styled(format!("{arrow} "), Style::default().fg(Color::Cyan)),
                            Span::styled(row.label.clone(), Style::default().add_modifier(Modifier::BOLD)),
                            Span::styled(
                                format!(" ({})", row.count),
                                Style::default().fg(Color::DarkGray),
                            ),
                        ]))
                    }
                    NodeKind::Host(_) => ListItem::new(Line::from(vec![
                        Span::raw(indent),
                        Span::raw("  "),
                        Span::raw(row.label.clone()),
                    ])),
                }
            })
            .collect();
        self.state.select(if self.rows.is_empty() { None } else { Some(self.selected) });
        let list = List::new(items)
            .block(Block::bordered().title(title).border_style(border))
            .highlight_style(Style::default().add_modifier(Modifier::REVERSED));
        frame.render_stateful_widget(list, area, &mut self.state);
    }

    pub fn selected_row(&self) -> Option<&TreeRow> {
        self.rows.get(self.selected)
    }

    pub fn is_folded(&self, path: &str) -> bool {
        self.folded.contains(path)
    }

    pub fn toggle(&mut self, path: &str) {
        let folded = self.folded.contains(path);
        self.set_folded(path, !folded);
    }

    pub fn set_folded(&mut self, path: &str, folded: bool) {
        let changed = if folded {
            self.folded.insert(path.to_owned())
        } else {
            self.folded.remove(path)
        };
        if !changed {
            return;
        }
        self.rows = visible_rows(&self.all, &self.folded);
        if let Some(i) = self.rows.iter().position(|r| r.kind == NodeKind::Group && r.path == path) {
            self.selected = i;
        }
        self.clamp();
    }

    /// Folds the selected group, or unfolds it when `fold` is false.
    pub fn fold_selected(&mut self, fold: bool) {
        let Some(path) = self.selected_group() else { return };
        self.set_folded(&path, fold);
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.rows.is_empty() {
            self.selected = 0;
            return;
        }
        let last = self.rows.len() as isize - 1;
        self.selected = (self.selected as isize + delta).clamp(0, last) as usize;
    }

    pub fn select_first(&mut self) {
        self.selected = 0;
    }

    pub fn select_last(&mut self) {
        self.selected = self.rows.len().saturating_sub(1);
    }

    fn selected_group(&self) -> Option<String> {
        self.selected_row()
            .filter(|r| r.kind == NodeKind::Group)
            .map(|r| r.path.clone())
    }

    fn clamp(&mut self) {
        if self.rows.is_empty() {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(self.rows.len() - 1);
        }
    }
}

/// Rows of `all` whose parent groups are not folded.
fn visible_rows(all: &[TreeRow], folded: &HashSet<String>) -> Vec<TreeRow> {
    let mut ancestors: Vec<&str> = Vec::new();
    let mut visible = Vec::new();
    for row in all {
        ancestors.truncate(row.depth);
        let hidden = ancestors.iter().any(|p| folded.contains(*p));
        if row.kind == NodeKind::Group {
            ancestors.push(&row.path);
        }
        if !hidden {
            visible.push(row.clone());
        }
    }
    visible
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Host;

    fn host(name: &str, group: &str) -> Host {
        Host { name: name.to_owned(), group: group.to_owned(), ..Host::default() }
    }

    fn config() -> Config {
        Config {
            hosts: vec![host("web", "prod"), host("db", "prod/web"), host("ci", "staging")],
            ..Config::default()
        }
    }

    fn labels(rows: &[TreeRow]) -> Vec<&str> {
        rows.iter().map(|r| r.label.as_str()).collect()
    }

    #[test]
    fn folding_a_group_hides_its_subgroups_and_connections() {
        let c = config();
        let all = c.tree_rows();
        let mut folded = HashSet::new();
        folded.insert("prod".to_owned());
        let rows = visible_rows(&all, &folded);
        assert_eq!(labels(&rows), vec!["prod", "staging", "ci"]);
    }

    #[test]
    fn folding_a_subgroup_keeps_the_rest_of_its_parent() {
        let c = config();
        let all = c.tree_rows();
        let mut folded = HashSet::new();
        folded.insert("prod/web".to_owned());
        let rows = visible_rows(&all, &folded);
        // prod/web is folded, so its connection db is hidden; prod's own web stays.
        assert_eq!(labels(&rows), vec!["prod", "web", "web", "staging", "ci"]);
    }

    #[test]
    fn toggling_and_navigating_keep_the_selection_in_range() {
        let c = config();
        let mut sidebar = Sidebar::new(&c);
        assert_eq!(sidebar.selected_row().map(|r| r.label.as_str()), Some("prod"));
        sidebar.move_selection(1);
        assert_eq!(sidebar.selected_row().map(|r| r.kind.clone()), Some(NodeKind::Group));
        sidebar.toggle("prod");
        assert_eq!(sidebar.selected_row().map(|r| r.path.as_str()), Some("prod"));
        assert!(!sidebar.rows.iter().any(|r| r.label == "db"));
        sidebar.move_selection(100);
        assert_eq!(sidebar.selected, sidebar.rows.len() - 1);
        sidebar.move_selection(-100);
        assert_eq!(sidebar.selected, 0);
    }
}
