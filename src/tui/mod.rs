//! Terminal user interface: the connection tree on the left, and on its right
//! one tab per session above the active session's terminal.

mod input;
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

struct App {
    conf_dir: PathBuf,
    store: Store,
    sidebar: sidebar::Sidebar,
    tabs: Vec<Tab>,
    active: usize,
    focus: Focus,
    quit: bool,
    /// Size of the terminal area, in rows and columns.
    term_size: (u16, u16),
    status: Option<String>,
}

pub fn run() -> io::Result<()> {
    let conf_dir = config::default_config_dir()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
    let store = Store::open(&conf_dir).map_err(io::Error::other)?;
    let mut terminal = ratatui::try_init()?;
    let result = App::new(conf_dir, store).run(&mut terminal);
    ratatui::restore();
    result
}

impl App {
    fn new(conf_dir: PathBuf, store: Store) -> Self {
        let sidebar = sidebar::Sidebar::new(&store.config);
        App {
            conf_dir,
            store,
            sidebar,
            tabs: Vec::new(),
            active: 0,
            focus: Focus::Sidebar,
            quit: false,
            term_size: (24, 80),
            status: None,
        }
    }

    fn run(mut self, terminal: &mut Terminal) -> io::Result<()> {
        loop {
            self.pump();
            let size = terminal.size()?;
            let rows = size.height.saturating_sub(2).max(1);
            let cols = size.width.saturating_sub(sidebar_width(size.width) + 1).max(1);
            self.resize_sessions(rows, cols);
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
        for tab in &mut self.tabs {
            tab.session.pump();
            if !tab.session.running && !tab.closed {
                tab.closed = true;
                tab.title = format!("{} {}", tab.title, tr("(closed)"));
            }
        }
    }

    fn resize_sessions(&mut self, rows: u16, cols: u16) {
        if (rows, cols) == self.term_size {
            return;
        }
        self.term_size = (rows, cols);
        for tab in &mut self.tabs {
            tab.session.resize(rows, cols);
        }
    }

    fn handle_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);

        match key.code {
            KeyCode::Char('q' | 'Q') if ctrl => {
                self.quit = true;
                return;
            }
            KeyCode::Char('w' | 'W') if ctrl => {
                self.close_tab();
                return;
            }
            KeyCode::Char('t' | 'T') if ctrl => {
                self.open_local();
                return;
            }
            KeyCode::Tab if ctrl => {
                self.cycle_tab(if shift { -1 } else { 1 });
                return;
            }
            KeyCode::BackTab if ctrl => {
                self.cycle_tab(-1);
                return;
            }
            KeyCode::Char(c @ '1'..='9') if alt => {
                let index = c.to_digit(10).unwrap_or(1) as usize - 1;
                if index < self.tabs.len() {
                    self.active = index;
                    self.focus = Focus::Terminal;
                }
                return;
            }
            KeyCode::F(5) => {
                self.reload();
                return;
            }
            KeyCode::F(6) => {
                self.toggle_focus();
                return;
            }
            _ => {}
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
            KeyCode::Tab if !self.tabs.is_empty() => self.focus = Focus::Terminal,
            _ => {}
        }
    }

    fn handle_terminal_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::SHIFT) {
            let delta = match key.code {
                KeyCode::PageUp => Some(-10),
                KeyCode::PageDown => Some(10),
                _ => None,
            };
            if let Some(delta) = delta {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.session.scroll(delta);
                }
                return;
            }
        }
        if let Some(bytes) = input::key_bytes(key) {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                // Typing goes back to the live screen, as in a terminal.
                tab.session.scroll_to_bottom();
                tab.session.send(&bytes);
            }
        }
    }

    fn toggle_focus(&mut self) {
        self.focus = match self.focus {
            Focus::Sidebar if !self.tabs.is_empty() => Focus::Terminal,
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
        let active = self.tabs.get(self.active).filter(|tab| tab.local).and_then(|tab| tab.session.cwd());
        active
            .or_else(|| self.tabs.iter().rev().filter(|tab| tab.local).find_map(|tab| tab.session.cwd()))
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
        let (rows, cols) = self.term_size;
        let local = host.kind == LOCAL_KIND;
        let start_dir = if local { self.local_start_dir() } else { None };
        match session::PtySession::spawn(&host, &term, scrollback, rows.max(1), cols.max(1), start_dir.as_deref())
        {
            Ok(session) => {
                self.tabs.push(Tab { title: host.name.clone(), session, closed: false, local });
                self.active = self.tabs.len() - 1;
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

    fn close_tab(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        self.tabs.remove(self.active);
        if self.tabs.is_empty() {
            self.active = 0;
            self.focus = Focus::Sidebar;
        } else {
            self.active = self.active.min(self.tabs.len() - 1);
        }
    }

    fn cycle_tab(&mut self, delta: isize) {
        let len = self.tabs.len();
        if len > 1 {
            self.active = (self.active as isize + delta).rem_euclid(len as isize) as usize;
            self.focus = Focus::Terminal;
        }
    }

    fn reload(&mut self) {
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
        // The sidebar spans the whole height; the tabs and the terminal are
        // stacked on its right.
        let body = Layout::horizontal([
            Constraint::Length(sidebar_width(area.width)),
            Constraint::Length(1),
            Constraint::Min(10),
        ])
        .split(rows[0]);
        let right = Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).split(body[2]);

        self.draw_sidebar(frame, body[0]);
        self.draw_tabs(frame, right[0]);
        self.draw_terminal(frame, right[1]);
        self.draw_footer(frame, rows[1]);
    }

    fn draw_tabs(&self, frame: &mut Frame, area: ratatui::layout::Rect) {
        if self.tabs.is_empty() {
            frame.render_widget(
                Paragraph::new(tr("No open session")).style(Style::default().fg(Color::DarkGray)),
                area,
            );
            return;
        }
        let titles: Vec<Line> = self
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
        let tabs = Tabs::new(titles)
            .select(self.active)
            .divider(Span::styled("│", Style::default().fg(Color::DarkGray)))
            .highlight_style(
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            );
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

    fn draw_terminal(&self, frame: &mut Frame, area: ratatui::layout::Rect) {
        let Some(tab) = self.tabs.get(self.active) else {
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
                tr("Arrows move · Enter open · h/l fold · F6 terminal · Ctrl+Q quit")
            }
            None => tr("F6 sidebar · Ctrl+T local · Ctrl+Tab next · Ctrl+W close · Ctrl+Q quit"),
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
        let store = Store::open(&dir).expect("a configuration");
        App::new(dir, store)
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
        app.tabs = vec![local_tab("shell"), local_tab("web")];
        app.active = 1;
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
}

