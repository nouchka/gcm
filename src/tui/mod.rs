//! Terminal user interface: the connection tree on the left and, on its right,
//! one or two panes, each with its tabs above the active session's terminal.

mod input;
mod keys;
mod session;
mod sidebar;

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Alignment, Constraint, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, List, ListItem, Paragraph, Tabs};
use ratatui::Frame;

use crate::config::{self, Host};
use crate::hosts::NodeKind;
use crate::i18n::{tr, tr_args};
use crate::session::LOCAL_KIND;
use crate::store::Store;
use keys::{Action, Keymap};

type Terminal = ratatui::DefaultTerminal;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    Sidebar,
    Terminal,
}

struct Tab {
    title: String,
    session: session::PtySession,
    closed: bool,
    /// Whether this tab is a shell on this machine, which has a folder.
    local: bool,
}

/// Two panes: side by side, or one above the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Split {
    SideBySide,
    Stacked,
}

#[derive(Default)]
struct Pane {
    tabs: Vec<Tab>,
    active: usize,
}

struct App {
    conf_dir: PathBuf,
    keys_path: PathBuf,
    store: Store,
    sidebar: sidebar::Sidebar,
    /// One pane, or two when the area is split.
    panes: [Pane; 2],
    /// The pane that has the keyboard.
    pane: usize,
    split: Option<Split>,
    focus: Focus,
    keys: Keymap,
    quit: bool,
    /// Size of each pane's terminal, as last drawn, in rows and columns.
    term_size: [(u16, u16); 2],
    status: Option<String>,
}

pub fn run() -> io::Result<()> {
    let conf_dir = config::default_config_dir()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
    let keys_path = keys::default_path().unwrap_or_else(|| conf_dir.join(keys::FILE_NAME));
    let store = Store::open(&conf_dir).map_err(io::Error::other)?;
    let mut terminal = ratatui::try_init()?;
    let result = App::new(conf_dir, keys_path, store).run(&mut terminal);
    ratatui::restore();
    result
}

impl App {
    fn new(conf_dir: PathBuf, keys_path: PathBuf, store: Store) -> Self {
        let sidebar = sidebar::Sidebar::new(&store.config);
        let keys = Keymap::load(&keys_path);
        App {
            conf_dir,
            keys_path,
            store,
            sidebar,
            panes: [Pane::default(), Pane::default()],
            pane: 0,
            split: None,
            focus: Focus::Sidebar,
            keys,
            quit: false,
            term_size: [(24, 80), (24, 80)],
            status: None,
        }
    }

    fn run(mut self, terminal: &mut Terminal) -> io::Result<()> {
        loop {
            self.pump();
            self.sidebar.state.select(
                if self.sidebar.rows.is_empty() { None } else { Some(self.sidebar.selected) },
            );
            terminal.draw(|frame| self.draw(frame))?;
            if event::poll(Duration::from_millis(50))? {
                match event::read()? {
                    Event::Key(key) if key.kind != KeyEventKind::Release => self.handle_key(key),
                    Event::Resize(..) => {}
                    _ => {}
                }
            }
            if self.quit {
                return Ok(());
            }
        }
    }

    fn pump(&mut self) {
        for pane in &mut self.panes {
            for tab in &mut pane.tabs {
                tab.session.pump();
                if !tab.session.running && !tab.closed {
                    tab.closed = true;
                    tab.title = format!("{} {}", tab.title, tr("(closed)"));
                }
            }
        }
    }

    fn handle_key(&mut self, key: KeyEvent) {
        if let Some(action) = self.keys.action_for(key) {
            match action {
                Action::Quit => {
                    self.quit = true;
                    return;
                }
                Action::NewLocal => {
                    self.open_local();
                    return;
                }
                Action::CloseTab => {
                    self.close_tab();
                    return;
                }
                Action::NextTab => {
                    self.cycle_tab(1);
                    return;
                }
                Action::PreviousTab => {
                    self.cycle_tab(-1);
                    return;
                }
                Action::SelectTab(n) => {
                    let index = n as usize - 1;
                    let pane = &mut self.panes[self.pane];
                    if index < pane.tabs.len() {
                        pane.active = index;
                        self.focus = Focus::Terminal;
                    }
                    return;
                }
                Action::ToggleSidebar => {
                    self.toggle_focus();
                    return;
                }
                Action::Reload => {
                    self.reload();
                    return;
                }
                Action::SplitSideBySide => {
                    self.split(Split::SideBySide);
                    return;
                }
                Action::SplitStacked => {
                    self.split(Split::Stacked);
                    return;
                }
                Action::Unsplit => {
                    self.unsplit();
                    return;
                }
                Action::FocusPanePrevious => {
                    self.focus_pane(-1);
                    return;
                }
                Action::FocusPaneNext => {
                    self.focus_pane(1);
                    return;
                }
            }
        }

        match self.focus {
            Focus::Sidebar => self.handle_sidebar_key(key),
            Focus::Terminal => self.handle_terminal_key(key),
        }
    }

    fn handle_sidebar_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => self.sidebar.move_selection(-1),
            KeyCode::Down => self.sidebar.move_selection(1),
            KeyCode::PageUp => self.sidebar.move_selection(-10),
            KeyCode::PageDown => self.sidebar.move_selection(10),
            KeyCode::Home => self.sidebar.select_first(),
            KeyCode::End => self.sidebar.select_last(),
            KeyCode::Enter => self.activate(),
            KeyCode::Right | KeyCode::Char('l') => self.sidebar.fold_selected(false),
            KeyCode::Left | KeyCode::Char('h') => self.sidebar.fold_selected(true),
            KeyCode::Tab if !self.panes[self.pane].tabs.is_empty() => self.focus = Focus::Terminal,
            _ => {}
        }
    }

    fn handle_terminal_key(&mut self, key: KeyEvent) {
        let pane = &mut self.panes[self.pane];
        if key.modifiers.contains(KeyModifiers::SHIFT) {
            let delta = match key.code {
                KeyCode::PageUp => Some(-10),
                KeyCode::PageDown => Some(10),
                _ => None,
            };
            if let Some(delta) = delta {
                if let Some(tab) = pane.tabs.get_mut(pane.active) {
                    tab.session.scroll(delta);
                }
                return;
            }
        }
        if let Some(bytes) = input::key_bytes(key) {
            if let Some(tab) = pane.tabs.get_mut(pane.active) {
                // Typing goes back to the live screen, as in a terminal.
                tab.session.scroll_to_bottom();
                tab.session.send(&bytes);
            }
        }
    }

    fn toggle_focus(&mut self) {
        self.focus = match self.focus {
            Focus::Sidebar if !self.panes[self.pane].tabs.is_empty() => Focus::Terminal,
            _ => Focus::Sidebar,
        };
    }

    fn activate(&mut self) {
        let Some(row) = self.sidebar.selected_row().cloned() else { return };
        match row.kind {
            NodeKind::Group => self.sidebar.toggle(&row.path),
            NodeKind::Host(index) => self.open_host(index),
        }
    }

    fn open_host(&mut self, index: usize) {
        let Some(host) = self.store.config.hosts.get(index).cloned() else { return };
        self.open_host_value(self.store.config.expanded_host(&host));
    }

    fn open_local(&mut self) {
        self.open_host_value(Host {
            name: tr("Local terminal"),
            kind: LOCAL_KIND.to_owned(),
            ..Host::default()
        });
    }

    /// Folder in which a new local shell should start: the folder of the
    /// selected local tab, else of the most recently opened local tab, else
    /// the home folder. None when none of them is usable.
    fn local_start_dir(&self) -> Option<PathBuf> {
        let pane = &self.panes[self.pane];
        let focused =
            pane.tabs.get(pane.active).filter(|tab| tab.local).and_then(|tab| tab.session.cwd());
        focused
            .or_else(|| {
                self.panes
                    .iter()
                    .flat_map(|pane| pane.tabs.iter().rev())
                    .filter(|tab| tab.local)
                    .find_map(|tab| tab.session.cwd())
            })
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .filter(|dir| dir.is_dir())
    }

    fn open_host_value(&mut self, host: Host) {
        let term = if host.term.trim().is_empty() {
            self.store.config.options.term_or_default()
        } else {
            host.term.clone()
        };
        let scrollback = self.store.config.options.scrollback_or_default().max(100) as usize;
        let index = self.focused_pane();
        let (rows, cols) = self.term_size[index];
        let local = host.kind == LOCAL_KIND;
        let start_dir = if local { self.local_start_dir() } else { None };
        match session::PtySession::spawn(&host, &term, scrollback, rows.max(1), cols.max(1), start_dir.as_deref())
        {
            Ok(session) => {
                let pane = &mut self.panes[index];
                pane.tabs.push(Tab { title: host.name.clone(), session, closed: false, local });
                pane.active = pane.tabs.len() - 1;
                self.focus = Focus::Terminal;
                self.status = None;
            }
            Err(e) => {
                self.status = Some(tr_args("Could not open {name}: {error}", &[
                    ("name", &host.name),
                    ("error", &e.to_string()),
                ]));
            }
        }
    }

    /// The pane that receives new tabs and keys: the second one only exists
    /// when the area is split.
    fn focused_pane(&self) -> usize {
        if self.split.is_some() {
            self.pane
        } else {
            0
        }
    }

    fn close_tab(&mut self) {
        let pane = &mut self.panes[self.pane];
        if pane.tabs.is_empty() {
            return;
        }
        pane.tabs.remove(pane.active);
        if pane.tabs.is_empty() {
            if self.split.is_some() {
                self.unsplit();
            } else {
                self.focus = Focus::Sidebar;
            }
        } else {
            pane.active = pane.active.min(pane.tabs.len() - 1);
        }
    }

    /// Splits the area in two panes, moving the selected tab into the new one;
    /// when it is already split, only changes the layout. Needs two sessions.
    fn split(&mut self, layout: Split) {
        if self.split.is_none() {
            let pane = &mut self.panes[0];
            if pane.tabs.len() < 2 {
                self.status = Some(tr("Open at least two sessions to split the view"));
                return;
            }
            let tab = pane.tabs.remove(pane.active);
            pane.active = pane.active.min(pane.tabs.len() - 1);
            self.panes[1] = Pane { tabs: vec![tab], active: 0 };
            self.pane = 1;
        }
        self.split = Some(layout);
        self.focus = Focus::Terminal;
        self.status = None;
    }

    /// Puts every tab back in the first pane and removes the second.
    fn unsplit(&mut self) {
        if self.split.is_none() {
            return;
        }
        let second = std::mem::take(&mut self.panes[1].tabs);
        let second_active = self.panes[1].active;
        let follow_second = self.pane == 1 || self.panes[0].tabs.is_empty();
        let offset = self.panes[0].tabs.len();
        self.panes[0].tabs.extend(second);
        if follow_second && !self.panes[0].tabs.is_empty() {
            self.panes[0].active = offset + second_active;
        }
        self.panes[0].active = self.panes[0].active.min(self.panes[0].tabs.len().saturating_sub(1));
        self.panes[1] = Pane::default();
        self.split = None;
        self.pane = 0;
    }

    fn focus_pane(&mut self, delta: isize) {
        if self.split.is_none() {
            return;
        }
        self.pane = (self.pane as isize + delta).rem_euclid(self.panes.len() as isize) as usize;
        self.focus = Focus::Terminal;
    }

    fn cycle_tab(&mut self, delta: isize) {
        let pane = &mut self.panes[self.pane];
        if pane.tabs.len() > 1 {
            pane.active = (pane.active as isize + delta).rem_euclid(pane.tabs.len() as isize) as usize;
            self.focus = Focus::Terminal;
        }
    }

    fn reload(&mut self) {
        self.keys = Keymap::load(&self.keys_path);
        match Store::open(&self.conf_dir) {
            Ok(store) => {
                self.store = store;
                self.sidebar.rebuild(&self.store.config);
                self.status = Some(tr("Configuration reloaded"));
            }
            Err(e) => {
                self.status =
                    Some(tr_args("Could not reload the configuration: {error}", &[("error", &e.to_string())]));
            }
        }
    }

    fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        let rows = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).split(area);
        // The sidebar spans the whole height; the panes are on its right.
        let body = Layout::horizontal([
            Constraint::Length(sidebar_width(area.width)),
            Constraint::Length(1),
            Constraint::Min(10),
        ])
        .split(rows[0]);
        self.draw_sidebar(frame, body[0]);

        match self.split {
            None => self.draw_pane(frame, 0, body[2]),
            Some(Split::SideBySide) => {
                let width = body[2].width.saturating_sub(1);
                let columns =
                    Layout::horizontal([Constraint::Length(width / 2), Constraint::Length(1), Constraint::Min(10)])
                        .split(body[2]);
                self.draw_pane(frame, 0, columns[0]);
                self.draw_pane(frame, 1, columns[2]);
            }
            Some(Split::Stacked) => {
                let height = body[2].height.saturating_sub(1);
                let halves =
                    Layout::vertical([Constraint::Length(height / 2), Constraint::Length(1), Constraint::Min(1)])
                        .split(body[2]);
                self.draw_pane(frame, 0, halves[0]);
                self.draw_pane(frame, 1, halves[2]);
            }
        }
        self.draw_footer(frame, rows[1]);
    }

    /// Draws one pane: its tab bar, then its terminal, sized to fit.
    fn draw_pane(&mut self, frame: &mut Frame, index: usize, area: ratatui::layout::Rect) {
        let parts = Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).split(area);
        let (rows, cols) = (parts[1].height, parts[1].width);
        for tab in &mut self.panes[index].tabs {
            tab.session.resize(rows, cols);
        }
        self.term_size[index] = (rows, cols);
        self.draw_tabs(frame, index, parts[0]);
        self.draw_terminal(frame, index, parts[1]);
    }

    fn draw_tabs(&self, frame: &mut Frame, index: usize, area: ratatui::layout::Rect) {
        let pane = &self.panes[index];
        if pane.tabs.is_empty() {
            frame.render_widget(
                Paragraph::new(tr("No open session")).style(Style::default().fg(Color::DarkGray)),
                area,
            );
            return;
        }
        let titles: Vec<Line> = pane
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                Line::from(vec![
                    Span::styled(format!(" {} ", index + 1), Style::default().fg(Color::DarkGray)),
                    Span::styled(format!("{} ", tab.title), Style::default().fg(Color::Gray)),
                ])
            })
            .collect();
        // The other pane's tabs stay dim when it does not have the keyboard.
        let highlight = if index == self.pane {
            Style::default().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White).bg(Color::DarkGray)
        };
        let tabs = Tabs::new(titles)
            .select(pane.active)
            .divider(Span::styled("│", Style::default().fg(Color::DarkGray)))
            .highlight_style(highlight);
        frame.render_widget(tabs, area);
    }

    fn draw_sidebar(&mut self, frame: &mut Frame, area: ratatui::layout::Rect) {
        let items: Vec<ListItem> = self
            .sidebar
            .rows
            .iter()
            .map(|row| {
                let indent = "  ".repeat(row.depth);
                match row.kind {
                    NodeKind::Group => {
                        let arrow = if self.sidebar.is_folded(&row.path) { "▸" } else { "▾" };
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
        let border = if self.focus == Focus::Sidebar {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        let list = List::new(items)
            .block(Block::bordered().title(tr("Connections")).border_style(border))
            .highlight_style(Style::default().add_modifier(Modifier::REVERSED));
        frame.render_stateful_widget(list, area, &mut self.sidebar.state);
    }

    fn draw_terminal(&self, frame: &mut Frame, index: usize, area: ratatui::layout::Rect) {
        let pane = &self.panes[index];
        let Some(tab) = pane.tabs.get(pane.active) else {
            frame.render_widget(
                Paragraph::new(tr("Select a connection and press Enter"))
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(Color::DarkGray)),
                area,
            );
            return;
        };
        let screen = tab.session.screen();
        draw_screen(frame, area, screen);
        if self.focus == Focus::Terminal
            && index == self.pane
            && tab.session.running
            && !screen.hide_cursor()
            && screen.scrollback() == 0
        {
            let (row, col) = screen.cursor_position();
            if col < area.width && row < area.height {
                frame.set_cursor_position((area.x + col, area.y + row));
            }
        }
    }

    fn draw_footer(&self, frame: &mut Frame, area: ratatui::layout::Rect) {
        let text = match &self.status {
            Some(status) => status.clone(),
            None if self.focus == Focus::Sidebar => {
                let terminal = self.keys.label(Action::ToggleSidebar);
                let quit = self.keys.label(Action::Quit);
                tr_args("Arrows move · Enter open · h/l fold · {terminal} terminal · {quit} quit", &[
                    ("terminal", &terminal),
                    ("quit", &quit),
                ])
            }
            None if self.split.is_some() => {
                let split = format!(
                    "{}/{}",
                    self.keys.label(Action::SplitSideBySide),
                    self.keys.label(Action::SplitStacked)
                );
                let merge = self.keys.label(Action::Unsplit);
                let pane = format!(
                    "{}/{}",
                    self.keys.label(Action::FocusPanePrevious),
                    self.keys.label(Action::FocusPaneNext)
                );
                let quit = self.keys.label(Action::Quit);
                tr_args("{split} orientation · {merge} merge · {pane} pane · {quit} quit", &[
                    ("split", &split),
                    ("merge", &merge),
                    ("pane", &pane),
                    ("quit", &quit),
                ])
            }
            None => {
                let sidebar = self.keys.label(Action::ToggleSidebar);
                let local = self.keys.label(Action::NewLocal);
                let split = self.keys.label(Action::SplitSideBySide);
                let next = self.keys.label(Action::NextTab);
                let close = self.keys.label(Action::CloseTab);
                let quit = self.keys.label(Action::Quit);
                tr_args("{sidebar} sidebar · {local} local · {split} split · {next} next · {close} close · {quit} quit", &[
                    ("sidebar", &sidebar),
                    ("local", &local),
                    ("split", &split),
                    ("next", &next),
                    ("close", &close),
                    ("quit", &quit),
                ])
            }
        };
        frame.render_widget(
            Paragraph::new(text).style(Style::default().fg(Color::DarkGray)),
            area,
        );
    }
}

fn sidebar_width(width: u16) -> u16 {
    if width < 30 {
        width / 2
    } else {
        (width / 4).clamp(20, 40)
    }
}

/// Draws the visible part of a vt100 screen into `area`, keeping colors and
/// attributes.
fn draw_screen(frame: &mut Frame, area: ratatui::layout::Rect, screen: &vt100::Screen) {
    let (screen_rows, screen_cols) = screen.size();
    let rows = area.height.min(screen_rows);
    let cols = area.width.min(screen_cols);
    let buffer = frame.buffer_mut();
    for row in 0..rows {
        for col in 0..cols {
            let Some(cell) = screen.cell(row, col) else { continue };
            let x = area.x + col;
            let y = area.y + row;
            if cell.is_wide_continuation() {
                // The wide character in the previous cell already covers it; without
                // this, the space would be printed after it and shift the row.
                buffer[(x, y)].set_skip(true);
                continue;
            }
            let mut fg = color(cell.fgcolor());
            let mut bg = color(cell.bgcolor());
            if cell.inverse() {
                std::mem::swap(&mut fg, &mut bg);
            }
            let mut style = Style::default().fg(fg).bg(bg);
            if cell.bold() {
                style = style.add_modifier(Modifier::BOLD);
            }
            if cell.italic() {
                style = style.add_modifier(Modifier::ITALIC);
            }
            if cell.underline() {
                style = style.add_modifier(Modifier::UNDERLINED);
            }
            let contents = cell.contents();
            let target = &mut buffer[(x, y)];
            target.set_symbol(if contents.is_empty() { " " } else { &contents });
            target.set_style(style);
        }
    }
}

fn color(color: vt100::Color) -> Color {
    match color {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(index) => Color::Indexed(index),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;

    fn app() -> App {
        let dir = std::env::temp_dir().join(format!(
            "gcm-tui-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let keys_path = dir.join(keys::FILE_NAME);
        let store = Store::open(&dir).expect("a configuration");
        App::new(dir, keys_path, store)
    }

    fn drawing(app: &mut App, width: u16, height: u16) -> ratatui::Terminal<TestBackend> {
        let mut terminal =
            ratatui::Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
        terminal.draw(|frame| app.draw(frame)).expect("a frame");
        terminal
    }

    fn screen(app: &mut App, width: u16, height: u16) -> String {
        let terminal = drawing(app, width, height);
        let buffer = terminal.backend().buffer();
        (0..height)
            .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn local_tab(name: &str) -> Tab {
        let host = Host { name: name.into(), kind: LOCAL_KIND.into(), ..Host::default() };
        let session = session::PtySession::spawn(&host, "xterm-256color", 100, 10, 40, None)
            .expect("a local shell");
        Tab { title: host.name.clone(), session, closed: false, local: true }
    }

    #[test]
    fn the_sidebar_starts_at_the_top_and_the_tabs_sit_on_its_right() {
        let mut app = app();
        let content = screen(&mut app, 80, 20);
        let first = content.lines().next().expect("a first line");
        // The sidebar's frame: it leaves no empty row above.
        assert!(first.starts_with('┌'), "the sidebar does not start at the top: {first:?}");
        assert!(first.contains("Connections"), "{first:?}");
        // Its right side is taken by the tab bar, not by the sidebar.
        let tabs = first.find(&tr("No open session")).expect("the empty tab bar");
        let corner = first.find('┐').expect("the sidebar's right corner");
        assert!(corner < tabs, "the tab bar is not on the right of the sidebar: {first:?}");
    }

    #[test]
    fn the_selected_tab_stands_out() {
        let mut app = app();
        app.panes[0].tabs = vec![local_tab("shell"), local_tab("web")];
        app.panes[0].active = 1;
        let terminal = drawing(&mut app, 80, 12);
        let buffer = terminal.backend().buffer();
        let column = |needle: &str| {
            let width = needle.chars().count() as u16;
            (0..80u16)
                .find(|&x| {
                    let text: String =
                        (x..x + width).map(|x| buffer[(x, 0)].symbol()).collect();
                    text == needle
                })
                .unwrap_or_else(|| panic!("{needle:?} is not in the tab bar"))
        };
        let shell = column("shell");
        let web = column("web");
        assert_eq!(buffer[(web, 0)].bg, Color::Cyan, "the selected tab is not highlighted");
        assert_eq!(buffer[(shell, 0)].bg, Color::Reset, "an unselected tab is highlighted");
    }

    #[test]
    fn a_split_needs_two_sessions() {
        let mut app = app();
        app.panes[0].tabs = vec![local_tab("shell")];
        app.split(Split::SideBySide);
        assert_eq!(app.split, None);
        assert_eq!(app.status.as_deref(), Some(tr("Open at least two sessions to split the view").as_str()));
    }

    #[test]
    fn splitting_moves_the_selected_tab_into_the_second_pane() {
        let mut app = app();
        app.panes[0].tabs = vec![local_tab("shell"), local_tab("web")];
        app.panes[0].active = 1;
        app.split(Split::SideBySide);
        assert_eq!(app.split, Some(Split::SideBySide));
        assert_eq!(app.pane, 1);
        assert_eq!(app.panes[1].tabs.len(), 1);
        assert_eq!(app.panes[1].tabs[0].title, "web");
        assert_eq!(app.panes[0].tabs.len(), 1);
        assert_eq!(app.panes[0].tabs[0].title, "shell");
        // Changing the layout keeps both panes as they are.
        app.split(Split::Stacked);
        assert_eq!(app.split, Some(Split::Stacked));
        assert_eq!(app.panes[1].tabs[0].title, "web");
    }

    #[test]
    fn merging_puts_every_tab_back_in_the_first_pane() {
        let mut app = app();
        app.panes[0].tabs = vec![local_tab("shell"), local_tab("db")];
        app.panes[0].active = 1;
        app.split(Split::SideBySide);
        app.unsplit();
        assert_eq!(app.split, None);
        assert_eq!(app.pane, 0);
        let titles: Vec<&str> = app.panes[0].tabs.iter().map(|tab| tab.title.as_str()).collect();
        assert_eq!(titles, ["shell", "db"]);
        // The tab that was selected in the second pane stays selected.
        assert_eq!(app.panes[0].active, 1);
    }

    #[test]
    fn closing_the_last_tab_of_a_pane_merges_the_other_one() {
        let mut app = app();
        app.panes[0].tabs = vec![local_tab("shell"), local_tab("web")];
        app.panes[0].active = 0;
        app.split(Split::Stacked);
        // The selected tab of the first pane ("shell") moved to the second.
        assert_eq!(app.panes[1].tabs[0].title, "shell");
        app.close_tab();
        assert_eq!(app.split, None);
        assert_eq!(app.panes[0].tabs.len(), 1);
        assert_eq!(app.panes[0].tabs[0].title, "web");
        assert_eq!(app.focus, Focus::Terminal);
    }

    #[test]
    fn shortcuts_can_be_remapped_in_tui_keys_conf() {
        let mut app = app();
        std::fs::write(&app.keys_path, "quit = F10\nclose-tab = none\nnext-tab = F3\n").unwrap();
        app.keys = Keymap::load(&app.keys_path);
        app.panes[0].tabs = vec![local_tab("shell"), local_tab("web")];
        app.handle_key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
        assert_eq!(app.panes[0].tabs.len(), 2);
        app.handle_key(KeyEvent::new(KeyCode::F(3), KeyModifiers::NONE));
        assert_eq!(app.panes[0].active, 1);
        app.handle_key(KeyEvent::new(KeyCode::F(10), KeyModifiers::NONE));
        assert!(app.quit);
        std::fs::remove_file(&app.keys_path).unwrap();
    }

    #[test]
    fn both_panes_are_drawn_side_by_side() {
        let mut app = app();
        app.panes[0].tabs = vec![local_tab("shell"), local_tab("web")];
        // The selected tab ("shell") moves into the right pane.
        app.split(Split::SideBySide);
        let content = screen(&mut app, 80, 12);
        let first = content.lines().next().expect("a first line");
        let web = first.find("web").expect("the left pane's tab");
        let shell = first.find("shell").expect("the right pane's tab");
        assert!(web < shell, "the panes are not side by side: {first:?}");
    }
}

