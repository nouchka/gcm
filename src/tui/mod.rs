//! Terminal user interface: the connection tree on the left and, on its right,
//! one or two panes, each with its tabs above the active session's terminal.

mod input;
mod keys;
mod local;
mod session;
mod sidebar;

use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Tabs};
use ratatui::Frame;

use crate::config::{self, Config, Host};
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

/// The two parts of the sidebar: the user's configuration and the project's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SidebarSection {
    User,
    Project,
}

impl SidebarSection {
    fn from_index(index: usize) -> Self {
        if index == 0 {
            SidebarSection::User
        } else {
            SidebarSection::Project
        }
    }
}

struct Project {
    dir: PathBuf,
    /// Folder name shown as the title of the project's sidebar section.
    name: String,
    config: Config,
    sidebar: sidebar::Sidebar,
}

struct Tab {
    title: String,
    /// The connection this tab was opened for, to reconnect it later.
    host: Host,
    session: session::PtySession,
    closed: bool,
    /// Whether this tab is a shell on this machine, which has a folder.
    local: bool,
    /// Folder of a local shell opened from the project configuration.
    work_dir: Option<PathBuf>,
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

#[derive(Debug, Clone, Copy)]
struct TabHit {
    pane: usize,
    tab: usize,
    area: Rect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitAction {
    Action(Action),
    SplitMenu,
}

#[derive(Debug, Clone, Copy)]
struct ButtonHit {
    area: Rect,
    action: HitAction,
}

#[derive(Debug, Clone, Copy)]
struct FooterHit {
    area: Rect,
    action: Action,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Drag {
    ResizeSidebar,
    ResizeSidebarSplit,
    ResizePane,
    Tab {
        pane: usize,
        tab: usize,
        start_column: u16,
        start_row: u16,
        moved: bool,
    },
}

struct App {
    conf_dir: PathBuf,
    keys_path: PathBuf,
    /// Directory in which the terminal application was started.
    launch_dir: Option<PathBuf>,
    store: Store,
    sidebar: sidebar::Sidebar,
    /// Configuration read from `.gcm.conf` in the launch directory.
    project: Option<Project>,
    /// Sidebar part that receives keyboard input and the highlight.
    sidebar_section: SidebarSection,
    /// Share of the sidebar height given to the user's configuration.
    sidebar_split_ratio: f32,
    /// One pane, or two when the area is split.
    panes: [Pane; 2],
    /// The pane that has the keyboard.
    pane: usize,
    split: Option<Split>,
    /// Share of the space given to the first pane, dragged with the mouse.
    split_ratio: f32,
    /// Width of the sidebar when the user dragged its edge.
    sidebar_cols: Option<u16>,
    drag: Option<Drag>,
    focus: Focus,
    keys: Keymap,
    quit: bool,
    /// Size of each pane's terminal, as last drawn, in rows and columns.
    term_size: [(u16, u16); 2],
    /// Areas of the last frame, for mouse hit testing.
    sidebar_areas: [Option<Rect>; 2],
    sidebar_divider: Option<Rect>,
    sidebar_split_area: Option<Rect>,
    body_area: Option<Rect>,
    workspace_area: Option<Rect>,
    divider_area: Option<Rect>,
    pane_areas: [Option<Rect>; 2],
    tab_hits: Vec<TabHit>,
    button_hits: Vec<ButtonHit>,
    footer_hits: Vec<FooterHit>,
    split_button_area: Option<Rect>,
    menu_hits: Vec<ButtonHit>,
    split_menu: bool,
    last_click: Option<(Instant, u16, u16)>,
    status: Option<String>,
}

pub fn run() -> io::Result<()> {
    let conf_dir = config::default_config_dir()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
    let keys_path = keys::default_path().unwrap_or_else(|| conf_dir.join(keys::FILE_NAME));
    let store = Store::open(&conf_dir).map_err(io::Error::other)?;
    let mut terminal = ratatui::try_init()?;
    if let Err(error) = execute!(io::stdout(), EnableMouseCapture) {
        ratatui::restore();
        return Err(error);
    }
    let launch_dir = std::env::current_dir().ok();
    let result = App::new(conf_dir, keys_path, store, launch_dir).run(&mut terminal);
    let _ = execute!(io::stdout(), DisableMouseCapture);
    ratatui::restore();
    result
}

impl App {
    fn new(
        conf_dir: PathBuf,
        keys_path: PathBuf,
        store: Store,
        launch_dir: Option<PathBuf>,
    ) -> Self {
        let sidebar = sidebar::Sidebar::new(&store.config);
        let keys = Keymap::load(&keys_path);
        let mut app = App {
            conf_dir,
            keys_path,
            launch_dir,
            store,
            sidebar,
            project: None,
            sidebar_section: SidebarSection::User,
            sidebar_split_ratio: 0.5,
            panes: [Pane::default(), Pane::default()],
            pane: 0,
            split: None,
            split_ratio: 0.5,
            sidebar_cols: None,
            drag: None,
            focus: Focus::Sidebar,
            keys,
            quit: false,
            term_size: [(24, 80), (24, 80)],
            sidebar_areas: [None, None],
            sidebar_divider: None,
            sidebar_split_area: None,
            body_area: None,
            workspace_area: None,
            divider_area: None,
            pane_areas: [None, None],
            tab_hits: Vec::new(),
            button_hits: Vec::new(),
            footer_hits: Vec::new(),
            split_button_area: None,
            menu_hits: Vec::new(),
            split_menu: false,
            last_click: None,
            status: None,
        };
        if let Err(error) = app.load_local() {
            app.status = Some(tr_args("Could not load the local configuration: {error}", &[("error", &error)]));
        }
        app.sidebar.rebuild(&app.store.config);
        app
    }

    /// Loads `.gcm.conf` from the launch directory, when there is one, for the
    /// bottom part of the sidebar.
    fn load_local(&mut self) -> Result<(), String> {
        self.project = None;
        if self.sidebar_section == SidebarSection::Project {
            self.sidebar_section = SidebarSection::User;
        }
        let Some(dir) = self.launch_dir.clone() else { return Ok(()) };
        let path = dir.join(local::FILE_NAME);
        if !path.exists() {
            return Ok(());
        }
        let config = self.store.load_config(&path).map_err(|error| error.to_string())?;
        if config.hosts.is_empty() {
            return Ok(());
        }
        let sidebar = sidebar::Sidebar::new(&config);
        let name = local::folder_name(&dir);
        self.project = Some(Project { dir, name, config, sidebar });
        Ok(())
    }

    fn run(mut self, terminal: &mut Terminal) -> io::Result<()> {
        loop {
            self.pump();
            terminal.draw(|frame| self.draw(frame))?;
            if event::poll(Duration::from_millis(50))? {
                match event::read()? {
                    Event::Key(key) if key.kind != KeyEventKind::Release => self.handle_key(key),
                    Event::Mouse(mouse) => self.handle_mouse(mouse),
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
        if self.split_menu {
            self.split_menu = false;
            if key.code == KeyCode::Esc {
                return;
            }
        }
        if let Some(action) = self.keys.action_for(key) {
            self.run_action(action);
            return;
        }

        match self.focus {
            Focus::Sidebar => self.handle_sidebar_key(key),
            Focus::Terminal => self.handle_terminal_key(key),
        }
    }

    fn run_action(&mut self, action: Action) {
        match action {
            Action::Quit => self.quit = true,
            Action::Connect => self.connect_selected(),
            Action::Reconnect => self.reconnect(),
            Action::NewLocal => self.open_local(),
            Action::CloseTab => self.close_tab(),
            Action::NextTab => self.cycle_tab(1),
            Action::PreviousTab => self.cycle_tab(-1),
            Action::SelectTab(n) => {
                let index = n as usize - 1;
                let pane = &mut self.panes[self.pane];
                if index < pane.tabs.len() {
                    pane.active = index;
                    self.focus = Focus::Terminal;
                }
            }
            Action::ToggleSidebar => self.toggle_focus(),
            Action::Reload => self.reload(),
            Action::SplitSideBySide => self.split(Split::SideBySide),
            Action::SplitStacked => self.split(Split::Stacked),
            Action::Unsplit => self.unsplit(),
            Action::FocusPanePrevious => self.focus_pane(-1),
            Action::FocusPaneNext => self.focus_pane(1),
        }
    }

    fn handle_mouse(&mut self, mouse: MouseEvent) {
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let now = Instant::now();
                let double = self.last_click.is_some_and(|(at, column, row)| {
                    column == mouse.column
                        && row == mouse.row
                        && now.duration_since(at) < Duration::from_millis(400)
                });
                self.last_click = Some((now, mouse.column, mouse.row));
                self.drag = None;
                self.click_at(mouse.column, mouse.row, double);
            }
            MouseEventKind::Drag(MouseButton::Left) => self.drag_at(mouse.column, mouse.row),
            MouseEventKind::Up(MouseButton::Left) => self.release_at(mouse.column, mouse.row),
            MouseEventKind::ScrollUp => self.scroll_at(mouse.column, mouse.row, 3),
            MouseEventKind::ScrollDown => self.scroll_at(mouse.column, mouse.row, -3),
            _ => {}
        }
    }

    fn click_at(&mut self, column: u16, row: u16, double: bool) {
        if self.split_menu {
            if let Some(hit) =
                self.menu_hits.iter().find(|hit| contains(hit.area, column, row)).copied()
            {
                self.split_menu = false;
                if let HitAction::Action(action) = hit.action {
                    self.run_action(action);
                }
                return;
            }
            self.split_menu = false;
            if self.button_hits.iter().any(|hit| {
                hit.action == HitAction::SplitMenu && contains(hit.area, column, row)
            }) {
                return;
            }
        }
        if let Some(hit) =
            self.footer_hits.iter().find(|hit| contains(hit.area, column, row)).copied()
        {
            self.run_action(hit.action);
            return;
        }
        if let Some(hit) =
            self.button_hits.iter().find(|hit| contains(hit.area, column, row)).copied()
        {
            match hit.action {
                HitAction::Action(action) => self.run_action(action),
                HitAction::SplitMenu => self.split_menu = !self.split_menu,
            }
            return;
        }
        if let Some(divider) = self.sidebar_divider {
            if near_vertical_line(divider, column, row) {
                self.drag = Some(Drag::ResizeSidebar);
                return;
            }
        }
        if let Some(divider) = self.sidebar_split_area {
            if contains(divider, column, row) {
                self.drag = Some(Drag::ResizeSidebarSplit);
                return;
            }
        }
        if let Some(divider) = self.divider_area {
            if near_divider(divider, column, row) {
                self.drag = Some(Drag::ResizePane);
                return;
            }
        }
        for index in 0..2 {
            if index == 1 && self.project.is_none() {
                continue;
            }
            let Some(area) = self.sidebar_areas[index] else { continue };
            if contains(area, column, row)
                && column > area.x
                && column + 1 < area.x.saturating_add(area.width)
                && row > area.y
                && row + 1 < area.y.saturating_add(area.height)
            {
                let section = SidebarSection::from_index(index);
                let row_index = (row - area.y - 1) as usize;
                let mut selected = None;
                {
                    let sidebar = self.sidebar_mut(section);
                    let target = sidebar.state.offset() + row_index;
                    if target < sidebar.rows.len() {
                        sidebar.selected = target;
                        selected = Some(());
                    }
                }
                if selected.is_some() {
                    self.sidebar_section = section;
                    self.focus = Focus::Sidebar;
                    self.status = None;
                    if double {
                        self.activate();
                    }
                }
                return;
            }
        }
        if let Some(hit) = self
            .tab_hits
            .iter()
            .find(|hit| contains(hit.area, column, row))
            .copied()
        {
            self.pane = hit.pane;
            self.panes[hit.pane].active = hit.tab;
            self.focus = Focus::Terminal;
            self.status = None;
            self.drag = Some(Drag::Tab {
                pane: hit.pane,
                tab: hit.tab,
                start_column: column,
                start_row: row,
                moved: false,
            });
            return;
        }
        for index in 0..2 {
            if index == 1 && self.split.is_none() {
                continue;
            }
            let Some(area) = self.pane_areas[index] else { continue };
            if contains(area, column, row) {
                self.pane = index;
                self.focus = Focus::Terminal;
                self.status = None;
                return;
            }
        }
    }

    fn drag_at(&mut self, column: u16, row: u16) {
        match self.drag {
            Some(Drag::ResizeSidebar) => {
                if let Some(body) = self.body_area {
                    let max = body.width.saturating_sub(11).max(1);
                    let min = 10.min(max).max(1);
                    let desired = column.saturating_sub(body.x).clamp(min, max);
                    self.sidebar_cols = Some(desired);
                }
            }
            Some(Drag::ResizeSidebarSplit) => {
                if let (Some(top), Some(bottom)) = (self.sidebar_areas[0], self.sidebar_areas[1]) {
                    let available = top
                        .height
                        .saturating_add(1)
                        .saturating_add(bottom.height)
                        .saturating_sub(1);
                    if available > 1 {
                        let position = row.saturating_sub(top.y).min(available);
                        self.sidebar_split_ratio =
                            (f32::from(position) / f32::from(available)).clamp(0.1, 0.9);
                    }
                }
            }
            Some(Drag::ResizePane) => {
                if let (Some(split), Some(area)) = (self.split, self.workspace_area) {
                    let (position, span) = match split {
                        Split::SideBySide => (column.saturating_sub(area.x), area.width.saturating_sub(1)),
                        Split::Stacked => (row.saturating_sub(area.y), area.height.saturating_sub(1)),
                    };
                    if span > 0 {
                        self.split_ratio = (f32::from(position) / f32::from(span)).clamp(0.1, 0.9);
                    }
                }
            }
            Some(Drag::Tab { .. }) => {
                if let Some(Drag::Tab { start_column, start_row, moved, .. }) = self.drag.as_mut() {
                    if column != *start_column || row != *start_row {
                        *moved = true;
                    }
                }
            }
            None => {}
        }
    }

    fn release_at(&mut self, column: u16, row: u16) {
        if let Some(Drag::Tab { pane, tab, moved: true, .. }) = self.drag.take() {
            self.drop_tab(pane, tab, column, row);
        } else {
            self.drag = None;
        }
    }

    /// Moves a dragged tab before the tab under the pointer, or at the end of
    /// the pane under it. Dropping the last tab of a pane merges the panes.
    fn drop_tab(&mut self, from_pane: usize, from_tab: usize, column: u16, row: u16) {
        let target = if let Some(hit) =
            self.tab_hits.iter().find(|hit| contains(hit.area, column, row)).copied()
        {
            Some((hit.pane, hit.tab))
        } else {
            (0..2).find_map(|index| {
                if index == 1 && self.split.is_none() {
                    return None;
                }
                let area = self.pane_areas[index]?;
                contains(area, column, row).then_some((index, self.panes[index].tabs.len()))
            })
        };
        let Some((to_pane, to_tab)) = target else { return };
        if from_tab >= self.panes[from_pane].tabs.len() {
            return;
        }
        if from_pane == to_pane {
            let len = self.panes[from_pane].tabs.len();
            let to = to_tab.min(len);
            if from_tab == to {
                return;
            }
            let insert = if from_tab < to { to - 1 } else { to };
            if insert == from_tab {
                return;
            }
            let tab = self.panes[from_pane].tabs.remove(from_tab);
            self.panes[from_pane].tabs.insert(insert, tab);
            self.panes[from_pane].active = insert;
            self.pane = from_pane;
            self.focus = Focus::Terminal;
            self.status = None;
            return;
        }
        let tab = self.panes[from_pane].tabs.remove(from_tab);
        let source = &mut self.panes[from_pane];
        if source.active >= source.tabs.len() {
            source.active = source.tabs.len().saturating_sub(1);
        }
        let dest_len = self.panes[to_pane].tabs.len();
        let index = to_tab.min(dest_len);
        self.panes[to_pane].tabs.insert(index, tab);
        self.panes[to_pane].active = index;
        self.pane = to_pane;
        self.focus = Focus::Terminal;
        self.status = None;
        if self.panes[from_pane].tabs.is_empty() {
            self.unsplit();
        }
    }

    fn scroll_at(&mut self, column: u16, row: u16, delta: isize) {
        for index in 0..2 {
            if index == 1 && self.project.is_none() {
                continue;
            }
            let Some(area) = self.sidebar_areas[index] else { continue };
            if contains(area, column, row) {
                let section = SidebarSection::from_index(index);
                self.sidebar_section = section;
                self.sidebar_mut(section).move_selection(-delta);
                return;
            }
        }
        for index in 0..2 {
            if index == 1 && self.split.is_none() {
                continue;
            }
            let Some(area) = self.pane_areas[index] else { continue };
            if contains(area, column, row) {
                let pane = &mut self.panes[index];
                if let Some(tab) = pane.tabs.get_mut(pane.active) {
                    tab.session.scroll(delta);
                }
                return;
            }
        }
    }

    fn sidebar_for(&self, section: SidebarSection) -> &sidebar::Sidebar {
        match section {
            SidebarSection::Project => match &self.project {
                Some(project) => &project.sidebar,
                None => &self.sidebar,
            },
            SidebarSection::User => &self.sidebar,
        }
    }

    fn sidebar_mut(&mut self, section: SidebarSection) -> &mut sidebar::Sidebar {
        match section {
            SidebarSection::Project => match self.project.as_mut() {
                Some(project) => &mut project.sidebar,
                None => &mut self.sidebar,
            },
            SidebarSection::User => &mut self.sidebar,
        }
    }

    fn active_sidebar_mut(&mut self) -> &mut sidebar::Sidebar {
        let section = self.sidebar_section;
        self.sidebar_mut(section)
    }

    /// Moves within the active sidebar section, crossing into the other one
    /// when going past its end.
    fn move_sidebar_selection(&mut self, delta: isize) {
        if delta == 1 && self.sidebar_section == SidebarSection::User {
            let at_end = self.sidebar.rows.is_empty()
                || self.sidebar.selected + 1 >= self.sidebar.rows.len();
            if at_end && self.project.is_some() {
                self.sidebar_section = SidebarSection::Project;
                if let Some(project) = self.project.as_mut() {
                    project.sidebar.select_first();
                }
                return;
            }
        } else if delta == -1 && self.sidebar_section == SidebarSection::Project {
            let at_start = self.project.as_ref().is_some_and(|p| p.sidebar.selected == 0);
            if at_start {
                self.sidebar_section = SidebarSection::User;
                self.sidebar.select_last();
                return;
            }
        }
        self.active_sidebar_mut().move_selection(delta);
    }

    fn handle_sidebar_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => self.move_sidebar_selection(-1),
            KeyCode::Down => self.move_sidebar_selection(1),
            KeyCode::PageUp => self.active_sidebar_mut().move_selection(-10),
            KeyCode::PageDown => self.active_sidebar_mut().move_selection(10),
            KeyCode::Home => self.active_sidebar_mut().select_first(),
            KeyCode::End => self.active_sidebar_mut().select_last(),
            KeyCode::Enter => self.activate(),
            KeyCode::Right | KeyCode::Char('l') => self.active_sidebar_mut().fold_selected(false),
            KeyCode::Left | KeyCode::Char('h') => self.active_sidebar_mut().fold_selected(true),
            KeyCode::Tab if !self.panes[self.pane].tabs.is_empty() => self.focus = Focus::Terminal,
            _ => {}
        }
    }

    fn handle_terminal_key(&mut self, key: KeyEvent) {
        let pane = &mut self.panes[self.pane];
        if key.modifiers.contains(KeyModifiers::SHIFT) {
            let delta = match key.code {
                KeyCode::PageUp => Some(10),
                KeyCode::PageDown => Some(-10),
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
        let section = self.sidebar_section;
        let Some(row) = self.sidebar_for(section).selected_row().cloned() else { return };
        match row.kind {
            NodeKind::Group => self.sidebar_mut(section).toggle(&row.path),
            NodeKind::Host(index) => match section {
                SidebarSection::User => self.open_host(index),
                SidebarSection::Project => self.open_project_host(index),
            },
        }
    }

    fn open_host(&mut self, index: usize) {
        let Some(host) = self.store.config.hosts.get(index).cloned() else { return };
        self.open_host_value(self.store.config.expanded_host(&host), None);
    }

    /// Opens a connection of the project's `.gcm.conf`, in its folder.
    fn open_project_host(&mut self, index: usize) {
        let Some(project) = self.project.as_ref() else { return };
        let Some(host) = project.config.hosts.get(index).cloned() else { return };
        let host = project.config.expanded_host(&host);
        let dir = project.dir.clone();
        self.open_host_value(host, Some(dir));
    }

    /// Connects the connection selected in the sidebar, as the GUI's Connect button.
    fn connect_selected(&mut self) {
        let section = self.sidebar_section;
        let Some(row) = self.sidebar_for(section).selected_row().cloned() else { return };
        if let NodeKind::Host(index) = row.kind {
            match section {
                SidebarSection::User => self.open_host(index),
                SidebarSection::Project => self.open_project_host(index),
            }
        }
    }

    fn reconnect(&mut self) {
        let index = self.pane;
        let tab_index = self.panes[index].active;
        let Some(tab) = self.panes[index].tabs.get(tab_index) else { return };
        if tab.session.running {
            self.status = Some(tr("The session is still running"));
            return;
        }
        let host = tab.host.clone();
        let local = tab.local;
        let term = if host.term.trim().is_empty() {
            self.store.config.options.term_or_default()
        } else {
            host.term.clone()
        };
        let scrollback = self.store.config.options.scrollback_or_default().max(100) as usize;
        let (rows, cols) = self.term_size[index];
        let work_dir = tab.work_dir.clone().filter(|dir| dir.is_dir());
        let start_dir = if local {
            work_dir.clone().or_else(|| self.local_start_dir())
        } else {
            None
        };
        let name = host.name.clone();
        match session::PtySession::spawn(
            &host,
            &term,
            scrollback,
            rows.max(1),
            cols.max(1),
            start_dir.as_deref(),
        ) {
            Ok(session) => {
                let tab = &mut self.panes[index].tabs[tab_index];
                tab.session = session;
                tab.title = name;
                tab.closed = false;
                self.focus = Focus::Terminal;
                self.status = None;
            }
            Err(error) => {
                self.status = Some(tr_args("Could not open {name}: {error}", &[
                    ("name", &name),
                    ("error", &error.to_string()),
                ]));
            }
        }
    }

    fn open_local(&mut self) {
        self.open_host_value(
            Host {
                name: tr("Local terminal"),
                kind: LOCAL_KIND.to_owned(),
                ..Host::default()
            },
            None,
        );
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

    fn open_host_value(&mut self, host: Host, project_dir: Option<PathBuf>) {
        let term = if host.term.trim().is_empty() {
            self.store.config.options.term_or_default()
        } else {
            host.term.clone()
        };
        let scrollback = self.store.config.options.scrollback_or_default().max(100) as usize;
        let index = self.focused_pane();
        let (rows, cols) = self.term_size[index];
        let local = host.kind == LOCAL_KIND;
        let project_dir = project_dir.filter(|dir| dir.is_dir());
        let start_dir = if local {
            project_dir.clone().or_else(|| self.local_start_dir())
        } else {
            None
        };
        let name = host.name.clone();
        match session::PtySession::spawn(&host, &term, scrollback, rows.max(1), cols.max(1), start_dir.as_deref())
        {
            Ok(session) => {
                let pane = &mut self.panes[index];
                pane.tabs.push(Tab {
                    title: name,
                    host,
                    session,
                    closed: false,
                    local,
                    work_dir: if local { project_dir } else { None },
                });
                pane.active = pane.tabs.len() - 1;
                self.focus = Focus::Terminal;
                self.status = None;
            }
            Err(e) => {
                self.status = Some(tr_args("Could not open {name}: {error}", &[
                    ("name", &name),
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
                let local_error = self.load_local().err();
                self.sidebar.rebuild(&self.store.config);
                self.status = Some(match local_error {
                    Some(error) => tr_args("Could not load the local configuration: {error}", &[("error", &error)]),
                    None => tr("Configuration reloaded"),
                });
            }
            Err(e) => {
                self.status =
                    Some(tr_args("Could not reload the configuration: {error}", &[("error", &e.to_string())]));
            }
        }
    }

    fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        self.sidebar_areas = [None, None];
        self.sidebar_divider = None;
        self.sidebar_split_area = None;
        self.body_area = None;
        self.workspace_area = None;
        self.divider_area = None;
        self.pane_areas = [None, None];
        self.tab_hits.clear();
        self.button_hits.clear();
        self.footer_hits.clear();
        self.menu_hits.clear();
        self.split_button_area = None;

        let rows = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).split(area);
        let max_sidebar = area.width.saturating_sub(11).max(1);
        let sidebar = self
            .sidebar_cols
            .map(|cols| cols.clamp(1, max_sidebar))
            .unwrap_or_else(|| sidebar_width(area.width).min(max_sidebar));
        // The sidebar spans the whole height; the buttons, tabs and panes are on
        // its right.
        let body = Layout::horizontal([
            Constraint::Length(sidebar),
            Constraint::Length(1),
            Constraint::Min(10),
        ])
        .split(rows[0]);
        self.body_area = Some(rows[0]);
        self.sidebar_divider = Some(body[1]);
        self.draw_sidebar(frame, body[0]);

        let workspace = Layout::vertical([
            Constraint::Length(3),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .split(body[2]);
        self.draw_toolbar(frame, workspace[0]);
        let pane_area = workspace[2];
        self.workspace_area = Some(pane_area);
        match self.split {
            None => self.draw_pane(frame, 0, pane_area),
            Some(Split::SideBySide) => {
                let available = pane_area.width.saturating_sub(1);
                let min = 10.min(available / 2);
                let left = ((f32::from(available) * self.split_ratio).round() as u16)
                    .clamp(min, available.saturating_sub(10).max(min));
                let columns = Layout::horizontal([
                    Constraint::Length(left),
                    Constraint::Length(1),
                    Constraint::Min(1),
                ])
                .split(pane_area);
                self.divider_area = Some(columns[1]);
                self.draw_pane(frame, 0, columns[0]);
                self.draw_pane(frame, 1, columns[2]);
            }
            Some(Split::Stacked) => {
                let available = pane_area.height.saturating_sub(1);
                let top = ((f32::from(available) * self.split_ratio).round() as u16)
                    .clamp(1.min(available), available.saturating_sub(1).max(1.min(available)));
                let halves = Layout::vertical([
                    Constraint::Length(top),
                    Constraint::Length(1),
                    Constraint::Min(1),
                ])
                .split(pane_area);
                self.divider_area = Some(halves[1]);
                self.draw_pane(frame, 0, halves[0]);
                self.draw_pane(frame, 1, halves[2]);
            }
        }
        self.draw_footer(frame, rows[1]);
        if self.split_menu {
            self.draw_split_menu(frame);
        }
    }

    /// Draws the row of buttons above the panes, like the GUI header.
    fn draw_toolbar(&mut self, frame: &mut Frame, area: Rect) {
        let buttons = [
            (tr("Connect"), HitAction::Action(Action::Connect)),
            (tr("Reconnect"), HitAction::Action(Action::Reconnect)),
            (tr("Local terminal"), HitAction::Action(Action::NewLocal)),
            (tr("Split"), HitAction::SplitMenu),
        ];
        let block = Block::bordered()
            .title(tr("Actions"))
            .border_style(Style::default().fg(Color::DarkGray));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let right = inner.x.saturating_add(inner.width);
        let mut x = inner.x;
        for (index, (label, action)) in buttons.iter().enumerate() {
            if index > 0 {
                x = x.saturating_add(1);
            }
            if x >= right {
                break;
            }
            let text = format!(" {label} ");
            let width = Span::raw(text.as_str()).width() as u16;
            let shown = width.min(right - x);
            if shown == 0 {
                break;
            }
            let style = if *action == HitAction::SplitMenu && self.split_menu {
                Style::default().fg(Color::Black).bg(Color::Yellow).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD)
            };
            let rect = Rect::new(x, inner.y, shown, 1);
            frame.render_widget(Paragraph::new(Span::styled(text, style)), rect);
            let hit = ButtonHit { area: rect, action: *action };
            self.button_hits.push(hit);
            if *action == HitAction::SplitMenu {
                self.split_button_area = Some(rect);
            }
            x = x.saturating_add(width);
        }
    }

    /// Draws the popup opened by the Split button.
    fn draw_split_menu(&mut self, frame: &mut Frame) {
        let entries = [
            (tr("Split top and bottom"), HitAction::Action(Action::SplitStacked)),
            (tr("Split side by side"), HitAction::Action(Action::SplitSideBySide)),
            (tr("Merge panes"), HitAction::Action(Action::Unsplit)),
        ];
        let screen = frame.area();
        let width = entries
            .iter()
            .map(|(label, _)| Span::raw(label.as_str()).width() as u16)
            .max()
            .unwrap_or(10)
            .saturating_add(4)
            .min(screen.width);
        let height = (entries.len() as u16).saturating_add(2).min(screen.height);
        let (ax, ay) = self
            .split_button_area
            .map(|rect| (rect.x, rect.y.saturating_add(1)))
            .unwrap_or((screen.x, screen.y));
        let x = ax.min(screen.x.saturating_add(screen.width.saturating_sub(width)));
        let y = if ay.saturating_add(height) <= screen.y.saturating_add(screen.height) {
            ay
        } else {
            screen.y
        };
        let menu = Rect::new(x, y, width, height);
        frame.render_widget(Clear, menu);
        let block = Block::bordered()
            .style(Style::default().bg(Color::Black))
            .border_style(Style::default().fg(Color::Cyan));
        let inner = block.inner(menu);
        frame.render_widget(block, menu);
        for (index, (label, action)) in entries.iter().enumerate() {
            let row = inner.y.saturating_add(index as u16);
            if row >= inner.y.saturating_add(inner.height) {
                break;
            }
            let rect = Rect::new(inner.x, row, inner.width, 1);
            frame.render_widget(
                Paragraph::new(Span::styled(
                    label.as_str(),
                    Style::default().fg(Color::White).bg(Color::Black),
                )),
                rect,
            );
            self.menu_hits.push(ButtonHit { area: rect, action: *action });
        }
    }

    /// Draws one pane inside a border: its tab bar, then its terminal, sized
    /// to fit.
    fn draw_pane(&mut self, frame: &mut Frame, index: usize, area: ratatui::layout::Rect) {
        let border = if self.focus == Focus::Terminal && index == self.pane {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        let block = Block::bordered()
            .title(tr("Terminal"))
            .border_style(border);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        self.pane_areas[index] = Some(area);
        if inner.width == 0 || inner.height == 0 {
            return;
        }
        let tabs_height = 1.min(inner.height);
        let tabs_area = Rect::new(inner.x, inner.y, inner.width, tabs_height);
        let term_area = Rect::new(
            inner.x,
            inner.y.saturating_add(tabs_height),
            inner.width,
            inner.height.saturating_sub(tabs_height),
        );
        let (rows, cols) = (term_area.height, term_area.width);
        for tab in &mut self.panes[index].tabs {
            tab.session.resize(rows, cols);
        }
        self.term_size[index] = (rows, cols);
        self.draw_tabs(frame, index, tabs_area);
        self.draw_terminal(frame, index, term_area);
    }

    fn draw_tabs(&mut self, frame: &mut Frame, index: usize, area: ratatui::layout::Rect) {
        let (titles, active) = {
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
                .map(|(tab_index, tab)| {
                    Line::from(vec![
                        Span::styled(format!(" {} ", tab_index + 1), Style::default().fg(Color::DarkGray)),
                        Span::styled(format!("{} ", tab.title), Style::default().fg(Color::Gray)),
                    ])
                })
                .collect();
            (titles, pane.active)
        };
        let right = area.x.saturating_add(area.width);
        let mut x = area.x;
        for (tab_index, title) in titles.iter().enumerate() {
            if x >= right {
                break;
            }
            let start = x;
            // `Tabs` pads each title with one space on both sides.
            let title_start = x.saturating_add(1);
            let title_width = title.width() as u16;
            let mut end = title_start.saturating_add(title_width).saturating_add(1).min(right);
            if tab_index + 1 < titles.len() {
                end = end.min(right);
            }
            if end > start {
                self.tab_hits.push(TabHit {
                    pane: index,
                    tab: tab_index,
                    area: Rect::new(start, area.y, end - start, 1),
                });
            }
            x = end;
            if x < right && tab_index + 1 < titles.len() {
                x = x.saturating_add(1); // divider
            }
        }
        // The other pane's tabs stay dim when it does not have the keyboard.
        let highlight = if index == self.pane {
            Style::default().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White).bg(Color::DarkGray)
        };
        let tabs = Tabs::new(titles)
            .select(active)
            .divider(Span::styled("│", Style::default().fg(Color::DarkGray)))
            .highlight_style(highlight);
        frame.render_widget(tabs, area);
    }

    fn draw_sidebar(&mut self, frame: &mut Frame, area: ratatui::layout::Rect) {
        let has_project = self.project.is_some();
        if has_project && area.height >= 3 {
            let available = area.height.saturating_sub(1);
            let top = ((f32::from(available) * self.sidebar_split_ratio).round() as u16)
                .clamp(1.min(available), available.saturating_sub(1).max(1.min(available)));
            let halves = Layout::vertical([
                Constraint::Length(top),
                Constraint::Length(1),
                Constraint::Min(1),
            ])
            .split(area);
            self.sidebar_split_area = Some(halves[1]);
            let user_border = if self.focus == Focus::Sidebar
                && self.sidebar_section == SidebarSection::User
            {
                Color::Cyan
            } else {
                Color::DarkGray
            };
            self.sidebar.draw(
                frame,
                halves[0],
                &tr("Connections"),
                Style::default().fg(user_border),
            );
            self.sidebar_areas[0] = Some(halves[0]);
            let project_border = if self.focus == Focus::Sidebar
                && self.sidebar_section == SidebarSection::Project
            {
                Color::Cyan
            } else {
                Color::DarkGray
            };
            if let Some(project) = self.project.as_mut() {
                let title = project.name.clone();
                project.sidebar.draw(
                    frame,
                    halves[2],
                    &title,
                    Style::default().fg(project_border),
                );
            }
            self.sidebar_areas[1] = Some(halves[2]);
            return;
        }
        let border = if self.focus == Focus::Sidebar {
            Color::Cyan
        } else {
            Color::DarkGray
        };
        self.sidebar.draw(frame, area, &tr("Connections"), Style::default().fg(border));
        self.sidebar_areas[0] = Some(area);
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

    fn draw_footer(&mut self, frame: &mut Frame, area: ratatui::layout::Rect) {
        let mut segments: Vec<(String, Option<Action>)> = Vec::new();
        match &self.status {
            Some(status) => segments.push((status.clone(), None)),
            None if self.focus == Focus::Sidebar => {
                segments.push((tr("Arrows move · Enter open · h/l fold"), None));
                let terminal = self.keys.label(Action::ToggleSidebar);
                segments.push((
                    tr_args("{key} terminal", &[("key", &terminal)]),
                    Some(Action::ToggleSidebar),
                ));
                let quit = self.keys.label(Action::Quit);
                segments.push((
                    tr_args("{key} quit", &[("key", &quit)]),
                    Some(Action::Quit),
                ));
            }
            None if self.split.is_some() => {
                let top_bottom = self.keys.label(Action::SplitStacked);
                segments.push((
                    tr_args("{key} top/bottom", &[("key", &top_bottom)]),
                    Some(Action::SplitStacked),
                ));
                let side_by_side = self.keys.label(Action::SplitSideBySide);
                segments.push((
                    tr_args("{key} side by side", &[("key", &side_by_side)]),
                    Some(Action::SplitSideBySide),
                ));
                let merge = self.keys.label(Action::Unsplit);
                segments.push((
                    tr_args("{key} merge", &[("key", &merge)]),
                    Some(Action::Unsplit),
                ));
                let pane = format!(
                    "{}/{}",
                    self.keys.label(Action::FocusPanePrevious),
                    self.keys.label(Action::FocusPaneNext)
                );
                segments.push((
                    tr_args("{key} pane", &[("key", &pane)]),
                    Some(Action::FocusPaneNext),
                ));
                let quit = self.keys.label(Action::Quit);
                segments.push((
                    tr_args("{key} quit", &[("key", &quit)]),
                    Some(Action::Quit),
                ));
            }
            None => {
                let sidebar = self.keys.label(Action::ToggleSidebar);
                segments.push((
                    tr_args("{key} sidebar", &[("key", &sidebar)]),
                    Some(Action::ToggleSidebar),
                ));
                let local = self.keys.label(Action::NewLocal);
                segments.push((
                    tr_args("{key} local", &[("key", &local)]),
                    Some(Action::NewLocal),
                ));
                let split = self.keys.label(Action::SplitStacked);
                segments.push((
                    tr_args("{key} split", &[("key", &split)]),
                    Some(Action::SplitStacked),
                ));
                let next = self.keys.label(Action::NextTab);
                segments.push((
                    tr_args("{key} next", &[("key", &next)]),
                    Some(Action::NextTab),
                ));
                let close = self.keys.label(Action::CloseTab);
                segments.push((
                    tr_args("{key} close", &[("key", &close)]),
                    Some(Action::CloseTab),
                ));
                let quit = self.keys.label(Action::Quit);
                segments.push((
                    tr_args("{key} quit", &[("key", &quit)]),
                    Some(Action::Quit),
                ));
            }
        }
        let right = area.x.saturating_add(area.width);
        let mut x = area.x;
        let mut spans = Vec::new();
        for (index, (text, action)) in segments.iter().enumerate() {
            if index > 0 {
                let separator = " · ";
                let width = Span::raw(separator).width() as u16;
                if x.saturating_add(width) > right {
                    break;
                }
                spans.push(Span::styled(separator, Style::default().fg(Color::DarkGray)));
                x = x.saturating_add(width);
            }
            if x >= right {
                break;
            }
            let width = Span::raw(text.as_str()).width() as u16;
            let shown = width.min(right - x);
            if shown == 0 {
                break;
            }
            let style = if action.is_some() {
                Style::default().fg(Color::Cyan)
            } else {
                Style::default().fg(Color::DarkGray)
            };
            if let Some(action) = action {
                self.footer_hits.push(FooterHit {
                    area: Rect::new(x, area.y, shown, 1),
                    action: *action,
                });
            }
            spans.push(Span::styled(text.clone(), style));
            x = x.saturating_add(width);
        }
        frame.render_widget(Paragraph::new(Line::from(spans)), area);
    }

}

fn contains(area: Rect, column: u16, row: u16) -> bool {
    column >= area.x
        && column < area.x.saturating_add(area.width)
        && row >= area.y
        && row < area.y.saturating_add(area.height)
}

fn near_vertical_line(area: Rect, column: u16, row: u16) -> bool {
    contains(area, column, row)
}

fn near_divider(area: Rect, column: u16, row: u16) -> bool {
    contains(area, column, row)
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
        App::new(dir, keys_path, store, None)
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
        Tab {
            title: host.name.clone(),
            host,
            session,
            closed: false,
            local: true,
            work_dir: None,
        }
    }

    fn app_with_project(project_name: &str) -> (App, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "gcm-tui-project-test-{}-{:?}-{project_name}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let conf_dir = root.join("home/.gcm");
        let project = root.join(project_name);
        std::fs::create_dir_all(&conf_dir).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(
            conf_dir.join(crate::config::CONFIG_FILE_NAME),
            "[options]\nversion = 1\nterm = xterm-256color\n\n[host 1]\ngroup = home\nname = server\ntype = ssh\n",
        )
        .unwrap();
        std::fs::write(
            project.join(local::FILE_NAME),
            "[host 1]\ngroup = build\nname = build\ntype = local\ncommands = make build\n",
        )
        .unwrap();

        let keys_path = root.join(keys::FILE_NAME);
        let store = Store::open(&conf_dir).expect("a configuration");
        let app = App::new(conf_dir, keys_path, store, Some(project.clone()));
        (app, root, project)
    }

    #[test]
    fn the_sidebar_starts_at_the_top_and_the_tabs_sit_on_its_right() {
        let mut app = app();
        let content = screen(&mut app, 80, 20);
        let lines: Vec<&str> = content.lines().collect();
        // The sidebar's frame: it leaves no empty row above.
        let first = lines[0];
        assert!(first.starts_with('┌'), "the sidebar does not start at the top: {first:?}");
        assert!(first.contains("Connections"), "{first:?}");
        // The actions box sits on its right, with the buttons inside it.
        let corner = first.find('┐').expect("the sidebar's right corner");
        let actions = first[corner..]
            .find(&tr("Actions"))
            .map(|index| index + corner)
            .expect("the Actions box");
        assert!(corner < actions, "the actions are not on the right of the sidebar: {first:?}");
        let connect = lines[1].find(&tr("Connect")).expect("the Connect button");
        let corner_column = first[..corner].chars().count();
        let connect_column = lines[1][..connect].chars().count();
        assert!(
            corner_column < connect_column,
            "the Connect button is not on the right of the sidebar: {:?}",
            lines[1]
        );
        // The tab bar sits below the actions, to the right of the sidebar.
        let tabs_line = lines
            .iter()
            .find(|line| line.contains(&tr("No open session")))
            .expect("the empty tab bar");
        let tabs = tabs_line.find(&tr("No open session")).expect("the empty tab bar");
        let screen_divider = tabs_line[..tabs]
            .rfind('│')
            .expect("the pane's left border");
        assert!(screen_divider < tabs, "the tab bar is not on the right of the sidebar: {tabs_line:?}");
    }

    #[test]
    fn the_actions_and_terminals_are_bordered() {
        let mut app = app();
        let content = screen(&mut app, 80, 20);
        let lines: Vec<&str> = content.lines().collect();
        assert!(lines[0].contains(&tr("Actions")), "missing the Actions frame: {:?}", lines[0]);
        let terminal = lines
            .iter()
            .find(|line| line.contains(&tr("Terminal")))
            .expect("the Terminal frame");
        assert!(terminal.contains('┌'), "the terminal frame is not drawn: {terminal:?}");
    }

    #[test]
    fn the_selected_tab_stands_out() {
        let mut app = app();
        app.panes[0].tabs = vec![local_tab("shell"), local_tab("web")];
        app.panes[0].active = 1;
        let terminal = drawing(&mut app, 80, 12);
        let buffer = terminal.backend().buffer();
        let row = app
            .tab_hits
            .iter()
            .find(|hit| hit.pane == 0 && hit.tab == 0)
            .expect("the first tab")
            .area
            .y;
        let column = |needle: &str| {
            let width = needle.chars().count() as u16;
            (0..80u16)
                .find(|&x| {
                    let text: String =
                        (x..x + width).map(|x| buffer[(x, row)].symbol()).collect();
                    text == needle
                })
                .unwrap_or_else(|| panic!("{needle:?} is not in the tab bar"))
        };
        let shell = column("shell");
        let web = column("web");
        assert_eq!(buffer[(web, row)].bg, Color::Cyan, "the selected tab is not highlighted");
        assert_eq!(buffer[(shell, row)].bg, Color::Reset, "an unselected tab is highlighted");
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
    fn a_project_config_is_loaded_in_a_section_named_after_its_folder() {
        let (mut app, root, project_dir) = app_with_project("project");

        let labels: Vec<String> =
            app.sidebar.rows.iter().map(|row| row.label.clone()).collect();
        assert_eq!(labels, ["home", "server"]);
        let project = app.project.as_ref().expect("the project section");
        assert_eq!(project.name, "project");
        let labels: Vec<String> =
            project.sidebar.rows.iter().map(|row| row.label.clone()).collect();
        assert_eq!(labels, ["build", "build"]);
        let build = project
            .sidebar
            .rows
            .iter()
            .find(|row| row.label == "build" && matches!(row.kind, NodeKind::Host(_)))
            .expect("the local build connection");
        let NodeKind::Host(index) = build.kind else { unreachable!() };
        assert_eq!(project.config.hosts[index].commands, "make build");

        app.open_project_host(index);
        let tab = app.panes[0].tabs.last().expect("the build tab");
        assert_eq!(tab.work_dir.as_deref(), Some(project_dir.as_path()));
        let mut cwd = None;
        for _ in 0..50 {
            cwd = tab.session.cwd();
            if cwd.as_deref() == Some(project_dir.as_path()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(cwd.as_deref(), Some(project_dir.as_path()));
        drop(app);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_sidebar_is_split_into_the_user_and_project_parts() {
        let (mut app, root, project_dir) = app_with_project("monprojet");
        let content = screen(&mut app, 100, 24);
        let lines: Vec<&str> = content.lines().collect();
        let top_title = lines
            .iter()
            .position(|line| line.contains(&tr("Connections")))
            .expect("the user section");
        let project_title = lines
            .iter()
            .position(|line| line.contains("monprojet"))
            .expect("the project section");
        assert!(top_title < project_title, "the project section is not below: {content}");
        let top = app.sidebar_areas[0].expect("the user sidebar");
        let bottom = app.sidebar_areas[1].expect("the project sidebar");
        assert!(top.y < bottom.y);
        assert!(app.sidebar_split_area.is_some());

        // Keyboard moves through the top section then into the bottom one.
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.sidebar.selected, 1);
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.sidebar_section, SidebarSection::Project);
        assert_eq!(
            app.project.as_ref().unwrap().sidebar.selected_row().map(|row| row.label.as_str()),
            Some("build")
        );

        // Double-clicking the build connection opens it in the project folder.
        let column = bottom.x + 2;
        let row = bottom.y + 2;
        click(&mut app, column, row);
        click(&mut app, column, row);
        let tab = app.panes[0].tabs.last().expect("the build tab");
        assert_eq!(tab.title, "build");
        assert_eq!(tab.work_dir.as_deref(), Some(project_dir.as_path()));
        assert_eq!(app.focus, Focus::Terminal);
        drop(app);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn both_panes_are_drawn_side_by_side() {
        let mut app = app();
        app.panes[0].tabs = vec![local_tab("shell"), local_tab("web")];
        // The selected tab ("shell") moves into the right pane.
        app.split(Split::SideBySide);
        let content = screen(&mut app, 80, 12);
        let row = content
            .lines()
            .find(|line| line.contains("web") && line.contains("shell"))
            .expect("the tab row");
        let web = row.find("web").expect("the left pane's tab");
        let shell = row.find("shell").expect("the right pane's tab");
        assert!(web < shell, "the panes are not side by side: {row:?}");
    }

    fn click(app: &mut App, column: u16, row: u16) {
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        });
    }

    fn click_center(app: &mut App, area: Rect) {
        click(app, area.x + area.width / 2, area.y + area.height / 2);
    }

    #[test]
    fn clicking_a_tab_selects_it_and_its_pane() {
        let mut app = app();
        app.panes[0].tabs = vec![local_tab("shell"), local_tab("web")];
        app.split(Split::SideBySide);
        drawing(&mut app, 100, 12);
        assert_eq!(app.pane, 1, "splitting gives the keyboard to the new pane");
        let left = app
            .tab_hits
            .iter()
            .find(|hit| hit.pane == 0 && hit.tab == 0)
            .copied()
            .expect("the left pane's tab");
        let right = app
            .tab_hits
            .iter()
            .find(|hit| hit.pane == 1 && hit.tab == 0)
            .copied()
            .expect("the right pane's tab");
        click_center(&mut app, left.area);
        assert_eq!(app.pane, 0);
        assert_eq!(app.focus, Focus::Terminal);
        click_center(&mut app, right.area);
        assert_eq!(app.pane, 1);
        assert_eq!(app.focus, Focus::Terminal);
    }

    #[test]
    fn clicking_a_sidebar_row_selects_it_and_a_double_click_opens_it() {
        let mut app = app();
        app.store.config.hosts = vec![
            Host { name: "first".into(), kind: LOCAL_KIND.into(), ..Host::default() },
            Host { name: "second".into(), kind: LOCAL_KIND.into(), ..Host::default() },
        ];
        app.sidebar = sidebar::Sidebar::new(&app.store.config);
        drawing(&mut app, 80, 20);
        let area = app.sidebar_areas[0].expect("the sidebar was drawn");
        let column = area.x + 2;
        // The first row is under the top border, the second one just below it.
        let row = area.y + 2;
        click(&mut app, column, row);
        assert_eq!(app.sidebar.selected, 1);
        assert_eq!(app.focus, Focus::Sidebar);
        assert!(app.panes[0].tabs.is_empty());
        click(&mut app, column, row);
        assert_eq!(app.panes[0].tabs.len(), 1);
        assert_eq!(app.panes[0].tabs[0].title, "second");
        assert_eq!(app.focus, Focus::Terminal);
    }

    #[test]
    fn the_wheel_moves_in_the_sidebar_and_focuses_a_pane() {
        let mut app = app();
        app.store.config.hosts = vec![
            Host { name: "first".into(), ..Host::default() },
            Host { name: "second".into(), ..Host::default() },
            Host { name: "third".into(), ..Host::default() },
        ];
        app.sidebar = sidebar::Sidebar::new(&app.store.config);
        app.panes[0].tabs = vec![local_tab("shell"), local_tab("web")];
        app.split(Split::SideBySide);
        drawing(&mut app, 100, 12);
        let area = app.sidebar_areas[0].expect("the sidebar was drawn");
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: area.x + 2,
            row: area.y + 2,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(app.sidebar.selected, 2);
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: area.x + 2,
            row: area.y + 2,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(app.sidebar.selected, 0);
        let left = app.pane_areas[0].expect("the left pane was drawn");
        click_center(&mut app, left);
        assert_eq!(app.focus, Focus::Terminal);
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: left.x + 2,
            row: left.y + 2,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(app.pane, 0);
    }

    #[test]
    fn the_wheel_scrolls_the_session() {
        let mut app = app();
        app.panes[0].tabs = vec![local_tab("shell")];
        app.panes[0].tabs[0].session.send(b"seq 1 100\n");
        let deadline = Instant::now() + Duration::from_secs(3);
        while !app.panes[0].tabs[0]
            .session
            .screen()
            .contents()
            .lines()
            .any(|line| line.trim() == "100")
        {
            app.panes[0].tabs[0].session.pump();
            assert!(Instant::now() < deadline, "the shell did not print its output");
            std::thread::sleep(Duration::from_millis(20));
        }
        drawing(&mut app, 80, 12);
        let area = app.pane_areas[0].expect("the pane was drawn");
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: area.x + 2,
            row: area.y + 2,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(app.panes[0].tabs[0].session.screen().scrollback(), 3);
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: area.x + 2,
            row: area.y + 2,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(app.panes[0].tabs[0].session.screen().scrollback(), 0);
    }
    fn mouse_event(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent { kind, column, row, modifiers: KeyModifiers::NONE }
    }

    fn drag(app: &mut App, column: u16, row: u16) {
        app.handle_mouse(mouse_event(MouseEventKind::Drag(MouseButton::Left), column, row));
    }

    fn release(app: &mut App, column: u16, row: u16) {
        app.handle_mouse(mouse_event(MouseEventKind::Up(MouseButton::Left), column, row));
    }

    #[test]
    fn the_default_split_is_top_and_bottom() {
        let mut app = app();
        app.panes[0].tabs = vec![local_tab("shell"), local_tab("web")];
        app.handle_key(KeyEvent::new(KeyCode::F(7), KeyModifiers::NONE));
        assert_eq!(app.split, Some(Split::Stacked));
        let content = screen(&mut app, 80, 20);
        let lines: Vec<&str> = content.lines().collect();
        let web = lines.iter().position(|line| line.contains("web")).expect("the top tab");
        let shell = lines.iter().position(|line| line.contains("shell")).expect("the bottom tab");
        assert!(web < shell, "the panes are not one above the other");
    }

    #[test]
    fn the_toolbar_split_menu_splits_and_merges_panes() {
        let mut app = app();
        app.panes[0].tabs = vec![local_tab("shell"), local_tab("web")];
        drawing(&mut app, 100, 20);
        let split_button = app
            .button_hits
            .iter()
            .find(|hit| hit.action == HitAction::SplitMenu)
            .copied()
            .expect("the Split button");
        click_center(&mut app, split_button.area);
        assert!(app.split_menu);
        drawing(&mut app, 100, 20);
        let top_bottom = app
            .menu_hits
            .iter()
            .find(|hit| hit.action == HitAction::Action(Action::SplitStacked))
            .copied()
            .expect("the top and bottom menu entry");
        click_center(&mut app, top_bottom.area);
        assert!(!app.split_menu);
        assert_eq!(app.split, Some(Split::Stacked));

        drawing(&mut app, 100, 20);
        click_center(&mut app, split_button.area);
        drawing(&mut app, 100, 20);
        let merge = app
            .menu_hits
            .iter()
            .find(|hit| hit.action == HitAction::Action(Action::Unsplit))
            .copied()
            .expect("the Merge menu entry");
        click_center(&mut app, merge.area);
        assert_eq!(app.split, None);
    }

    #[test]
    fn footer_shortcuts_are_clickable() {
        let mut app = app();
        app.panes[0].tabs = vec![local_tab("shell"), local_tab("web")];
        app.focus = Focus::Terminal;
        drawing(&mut app, 120, 20);
        let split = app
            .footer_hits
            .iter()
            .find(|hit| hit.action == Action::SplitStacked)
            .copied()
            .expect("the split shortcut in the footer");
        click_center(&mut app, split.area);
        assert_eq!(app.split, Some(Split::Stacked));

        drawing(&mut app, 120, 20);
        let merge = app
            .footer_hits
            .iter()
            .find(|hit| hit.action == Action::Unsplit)
            .copied()
            .expect("the merge shortcut in the footer");
        click_center(&mut app, merge.area);
        assert_eq!(app.split, None);
    }

    #[test]
    fn dragging_the_divider_resizes_the_panes() {
        let mut app = app();
        app.panes[0].tabs = vec![local_tab("shell"), local_tab("web")];
        app.handle_key(KeyEvent::new(KeyCode::F(7), KeyModifiers::NONE));
        drawing(&mut app, 80, 24);
        let before = app.pane_areas[0].expect("the first pane").height;
        let divider = app.divider_area.expect("the divider");
        let column = divider.x;
        let row = divider.y;
        click(&mut app, column, row);
        drag(&mut app, column, row + 3);
        release(&mut app, column, row + 3);
        assert!(app.split_ratio > 0.5);
        drawing(&mut app, 80, 24);
        let after = app.pane_areas[0].expect("the first pane").height;
        assert!(after > before, "the first pane did not grow: {before} -> {after}");
    }

    #[test]
    fn dragging_a_tab_to_the_other_pane_moves_it() {
        let mut app = app();
        app.panes[0].tabs = vec![local_tab("shell"), local_tab("web")];
        app.split(Split::SideBySide);
        drawing(&mut app, 100, 20);
        let tab = app
            .tab_hits
            .iter()
            .find(|hit| hit.pane == 1 && hit.tab == 0)
            .copied()
            .expect("the second pane's tab");
        let target = app.pane_areas[0].expect("the first pane");
        click_center(&mut app, tab.area);
        drag(&mut app, target.x + 2, target.y + 2);
        release(&mut app, target.x + 2, target.y + 2);
        assert_eq!(app.split, None);
        let titles: Vec<&str> =
            app.panes[0].tabs.iter().map(|tab| tab.title.as_str()).collect();
        assert_eq!(titles, ["web", "shell"]);
    }

}

