//! A terminal tab: a VTE terminal running ssh or telnet, with the stored
//! credentials answered at the login prompts, the host's commands sent after
//! login, optional logging, and reconnection in the same tab.

use crate::i18n::{tr, tr_args};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::gio;
use gtk::glib;
use vte::prelude::*;

use crate::cluster;
use crate::config::Host;
use crate::session::{build_command, command_schedule, detect_prompt, last_nonempty_line, AutoLogin};
use crate::session_log;
use crate::ui::workspace::Workspace;

/// How long after the start the prompts are watched for auto-login.
const AUTOLOGIN_WINDOW: Duration = Duration::from_secs(60);
/// Delay before the first batch of commands, as in the original (3 s).
const COMMAND_FIRST_DELAY_MS: u32 = 3000;

/// Appearance and defaults of the terminals, from the preferences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalSettings {
    /// Pango font description, e.g. "Monospace 10".
    pub font: String,
    pub scrollback: i64,
    /// TERM for connections that do not set their own.
    pub term: String,
    /// Colors ("#rrggbb", "" for none) of connections that do not set their own.
    pub text_color: String,
    pub back_color: String,
}

/// The text and background colors of a connection: its own when both are set,
/// else the preferences' when both are set, else None (the terminal default).
pub fn choose_colors(host: &Host, settings: &TerminalSettings) -> Option<(gtk::gdk::RGBA, gtk::gdk::RGBA)> {
    use crate::ui::colors::parse;
    parse(&host.font_color)
        .zip(parse(&host.back_color))
        .or_else(|| parse(&settings.text_color).zip(parse(&settings.back_color)))
}

/// What the registry remembers about one tab.
struct Entry {
    term: vte::Terminal,
    host: Host,
    term_default: String,
    running: Rc<Cell<bool>>,
    /// Process id of the child (0 until it has started).
    pid: Rc<Cell<i32>>,
    autologin: RefCell<Option<glib::SignalHandlerId>>,
}

/// Open terminal sessions, used to reconnect a tab with the same host.
#[derive(Default)]
pub struct Sessions {
    entries: RefCell<Vec<Entry>>,
}

impl Sessions {
    pub fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }

    /// Removes the tab's entry when the tab is closed.
    pub fn forget(&self, term: &vte::Terminal) {
        self.entries.borrow_mut().retain(|e| e.term != *term);
    }
}

/// Opens a tab connecting to `host` in the active pane and selects it. When
/// the host has logging enabled, the session is logged under `log_dir`.
pub fn open(
    ws: &Rc<Workspace>,
    host: &Host,
    settings: &TerminalSettings,
    log_dir: &Path,
    start_dir: Option<&Path>,
) -> adw::TabPage {
    let term = vte::Terminal::new();
    term.set_hexpand(true);
    term.set_vexpand(true);
    term.set_scrollback_lines(settings.scrollback);
    term.set_font(Some(&gtk::pango::FontDescription::from_string(&settings.font)));
    if let Some((text, back)) = choose_colors(host, settings) {
        term.set_color_foreground(&text);
        term.set_color_background(&back);
    }

    let tabs = ws.active_view();
    let page = tabs.append(&term);
    page.set_title(&host.name);
    if host.kind == crate::session::LOCAL_KIND {
        page.set_tooltip(&crate::session::local_shell());
    } else {
        page.set_tooltip(&format!("{}@{}:{}", host.user, host.host, host.port));
    }
    tabs.set_selected_page(&page);

    let running = Rc::new(Cell::new(false));
    let autologin = install_autologin(&term, host);

    if host.log {
        let now = chrono::Local::now();
        let day = now.format("%Y%m%d").to_string();
        let when = now.format("%Y-%m-%d %H:%M:%S").to_string();
        let path = session_log::log_file_path(log_dir, &host.name, &day);
        if let Err(e) = session_log::attach(&term, &path, &host.name, &when) {
            eprintln!("gcm: cannot log to {}: {e}", path.display());
        }
    }

    {
        let ws = Rc::downgrade(ws);
        let running = running.clone();
        term.connect_child_exited(move |t, _status| {
            running.set(false);
            if let Some(ws) = ws.upgrade() {
                if let Some(page) = ws.page_of(t) {
                    page.set_title(&format!("{} {}", page.title(), tr("(closed)")));
                }
            }
        });
    }

    let pid = Rc::new(Cell::new(0));
    spawn(ws, &term, host, &settings.term, running.clone(), pid.clone(), start_dir);
    for step in command_schedule(&host.commands, COMMAND_FIRST_DELAY_MS) {
        let t = term.clone();
        glib::timeout_add_local_once(Duration::from_millis(u64::from(step.delay_ms)), move || {
            t.feed_child(cluster::payload(&step.text).as_bytes());
        });
    }

    ws.sessions().entries.borrow_mut().push(Entry {
        term,
        host: host.clone(),
        term_default: settings.term.clone(),
        running,
        pid,
        autologin: RefCell::new(Some(autologin)),
    });
    page
}

/// Folder in which a new local terminal should start: the current folder of the
/// local shell in the selected tab, else of the most recently opened local
/// shell that still runs. None when no local terminal is open.
pub fn local_shell_dir(ws: &Rc<Workspace>) -> Option<PathBuf> {
    let selected = ws.active_view().selected_page().map(|p| p.child());
    let entries = ws.sessions().entries.borrow();
    let cwd = |e: &Entry| {
        let pid = e.pid.get();
        (pid > 0 && e.running.get()).then(|| std::fs::read_link(format!("/proc/{pid}/cwd")).ok()).flatten()
    };
    let is_local = |e: &&Entry| e.host.kind == crate::session::LOCAL_KIND;
    entries
        .iter()
        .filter(is_local)
        .filter(|e| selected.as_ref().is_some_and(|s| s == e.term.upcast_ref::<gtk::Widget>()))
        .find_map(cwd)
        .or_else(|| entries.iter().filter(is_local).rev().find_map(cwd))
}

/// Starts the connection again in the same tab. Only possible once the
/// previous connection has ended. Returns a message when it cannot.
pub fn reconnect(ws: &Rc<Workspace>, term: &vte::Terminal) -> Result<(), String> {
    let sessions = ws.sessions();
    let (host, term_default, running, pid, autologin_slot) = {
        let entries = sessions.entries.borrow();
        let entry = entries
            .iter()
            .find(|e| e.term == *term)
            .ok_or_else(|| tr("This tab has no connection to reopen"))?;
        if entry.running.get() {
            return Err(tr("The session is still running"));
        }
        let previous = entry.autologin.borrow_mut().take();
        (entry.host.clone(), entry.term_default.clone(), entry.running.clone(), entry.pid.clone(), previous)
    };
    if let Some(id) = autologin_slot {
        term.disconnect(id);
    }
    let id = install_autologin(term, &host);
    if let Some(entry) = sessions.entries.borrow().iter().find(|e| e.term == *term) {
        *entry.autologin.borrow_mut() = Some(id);
    }
    if let Some(page) = ws.page_of(term) {
        page.set_title(&host.name);
    }
    spawn(ws, term, &host, &term_default, running, pid, None);
    Ok(())
}

/// Starts the ssh or telnet command in `term`.
fn spawn(
    ws: &Rc<Workspace>,
    term: &vte::Terminal,
    host: &Host,
    term_default: &str,
    running: Rc<Cell<bool>>,
    pid: Rc<Cell<i32>>,
    start_dir: Option<&Path>,
) {
    let argv = build_command(host);
    let argv_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
    let term_name = if host.term.is_empty() { term_default } else { host.term.as_str() };
    let mut env: Vec<String> = std::env::vars()
        .filter(|(k, _)| k != "TERM")
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    env.push(format!("TERM={term_name}"));
    let env_refs: Vec<&str> = env.iter().map(String::as_str).collect();

    // A local shell starts in the given folder, else in the home folder, not where
    // the application was launched.
    let home = (host.kind == crate::session::LOCAL_KIND)
        .then(|| start_dir.filter(|d| d.is_dir()).map(|d| d.to_string_lossy().into_owned()).or_else(|| std::env::var("HOME").ok()))
        .flatten();
    running.set(true);
    let ws_weak = Rc::downgrade(ws);
    let term_for_title = term.clone();
    term.spawn_async(
        vte::PtyFlags::DEFAULT,
        home.as_deref(),
        &argv_refs,
        &env_refs,
        glib::SpawnFlags::DEFAULT,
        || {},
        -1,
        None::<&gio::Cancellable>,
        move |result| {
            if let Ok(child) = &result {
                pid.set(child.0);
            }
            if let Err(e) = result {
                running.set(false);
                if let Some(ws) = ws_weak.upgrade() {
                    if let Some(page) = ws.page_of(&term_for_title) {
                        page.set_title(&tr_args("{title} (failed: {error})", &[("title", &page.title()), ("error", &e.to_string())]));
                    }
                }
            }
        },
    );
}

/// Watches the terminal output and answers host-key, login and password
/// prompts once each, for a limited time after the connection starts.
/// Returns the handler id so that a reconnection can replace it.
fn install_autologin(term: &vte::Terminal, host: &Host) -> glib::SignalHandlerId {
    let auto = Rc::new(RefCell::new(AutoLogin::new(host.user.clone(), host.password.clone())));
    let started = Instant::now();
    term.connect_contents_changed(move |t| {
        if auto.borrow().finished() || started.elapsed() > AUTOLOGIN_WINDOW {
            return;
        }
        let Some(text) = t.text_format(vte::Format::Text) else { return };
        let Some(line) = last_nonempty_line(&text) else { return };
        let Some(prompt) = detect_prompt(line) else { return };
        let answer = auto.borrow_mut().answer(prompt);
        if let Some(answer) = answer {
            t.feed_child(answer.as_bytes());
        }
    })
}

#[cfg(test)]
mod color_tests {
    use super::*;
    use crate::ui::colors::to_hex;

    fn settings(text: &str, back: &str) -> TerminalSettings {
        TerminalSettings {
            font: String::new(),
            scrollback: 100,
            term: String::new(),
            text_color: text.into(),
            back_color: back.into(),
        }
    }

    fn host(text: &str, back: &str) -> Host {
        Host { font_color: text.into(), back_color: back.into(), ..Host::default() }
    }

    fn hexes(colors: Option<(gtk::gdk::RGBA, gtk::gdk::RGBA)>) -> Option<(String, String)> {
        colors.map(|(t, b)| (to_hex(&t), to_hex(&b)))
    }

    #[test]
    fn the_connection_colors_win_when_both_are_set() {
        let got = hexes(choose_colors(&host("#112233", "#445566"), &settings("#ffffff", "#000000")));
        assert_eq!(got, Some(("#112233".into(), "#445566".into())));
    }

    #[test]
    fn the_preferences_colors_apply_otherwise() {
        let global = settings("#ffffff", "#000000");
        let expected = Some(("#ffffff".to_owned(), "#000000".to_owned()));
        assert_eq!(hexes(choose_colors(&host("", ""), &global)), expected);
        // One color alone is not enough, as in the original.
        assert_eq!(hexes(choose_colors(&host("#112233", ""), &global)), expected);
        assert_eq!(hexes(choose_colors(&host("garbage", "#445566"), &global)), expected);
    }

    #[test]
    fn no_colors_means_the_terminal_default() {
        assert_eq!(hexes(choose_colors(&host("", ""), &settings("", ""))), None);
        assert_eq!(hexes(choose_colors(&host("", ""), &settings("#ffffff", ""))), None);
    }
}

#[cfg(test)]
mod e2e {
    //! End-to-end check against a real VTE terminal and a fake telnet server.
    //! Needs a display: run with `xvfb-run cargo test -- --ignored`.

    use super::*;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};

    const PORT: u16 = 23_479;
    const PASSWORD: &str = "s3cret";

    /// Starts the fake server and waits for its "READY" line on stdout.
    fn start_server() -> Child {
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake_telnet_server.py");
        let mut child = Command::new("python3")
            .arg(script)
            .arg(PORT.to_string())
            .arg(PASSWORD)
            .stdout(Stdio::piped())
            .spawn()
            .expect("python3 is required");
        let mut line = String::new();
        BufReader::new(child.stdout.take().expect("piped stdout"))
            .read_line(&mut line)
            .expect("read server output");
        assert_eq!(line.trim(), "READY", "fake server did not start");
        child
    }

    fn screen_text(term: &vte::Terminal) -> String {
        term.text_format(vte::Format::Text).map(|s| s.to_string()).unwrap_or_default()
    }

    /// Runs the main loop until `done` holds or the timeout passes.
    fn pump_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + timeout;
        let ctx = gtk::glib::MainContext::default();
        while Instant::now() < deadline {
            ctx.iteration(false);
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    #[test]
    #[ignore = "needs a display (xvfb-run)"]
    fn telnet_login_is_answered_automatically_and_logged() {
        adw::init().expect("GTK must initialise (run under xvfb-run)");
        let mut server = start_server();

        let log_dir = std::env::temp_dir().join(format!("gcm-e2e-logs-{}", std::process::id()));
        let host = Host {
            name: "fake".into(),
            host: "127.0.0.1".into(),
            port: PORT.to_string(),
            kind: "telnet".into(),
            user: "alice".into(),
            password: PASSWORD.into(),
            log: true,
            // Sent after login: the fake server echoes nothing, so this only checks the timer runs.
            commands: "".into(),
            ..Host::default()
        };

        // VTE only processes the pty output of a realised terminal, so show it.
        let ws = Workspace::new();
        let window = gtk::Window::builder().default_width(800).default_height(500).build();
        window.set_child(Some(ws.widget()));
        window.present();
        let settings = TerminalSettings {
            font: "Monospace 10".into(),
            scrollback: 10_000,
            term: "xterm-256color".into(),
            text_color: String::new(),
            back_color: String::new(),
        };
        let page = open(&ws, &host, &settings, &log_dir, None);
        let term = page.child().downcast::<vte::Terminal>().expect("tab holds a terminal");

        let logged_in = pump_until(Duration::from_secs(20), || screen_text(&term).contains("WELCOME-OK"));
        let text = screen_text(&term);
        assert!(logged_in, "login was not answered; screen was:\n{text}");

        // Reconnecting while the session runs is refused.
        assert!(reconnect(&ws, &term).is_err());

        // Stop the server: the client gets the disconnection and the tab is marked closed.
        let _ = server.kill();
        let _ = server.wait();
        let closed = pump_until(Duration::from_secs(10), || ws.page_of(&term).is_some_and(|p| p.title().contains("(closed)")));
        assert!(closed, "tab was not marked closed");

        // Start a new server and reconnect the same tab: the login is answered again.
        let mut server = start_server();
        reconnect(&ws, &term).expect("reconnect after the session ended");
        let again = pump_until(Duration::from_secs(20), || {
            screen_text(&term).matches("WELCOME-OK").count() == 2
        });
        let _ = server.kill();
        let _ = server.wait();
        assert!(again, "reconnected session was not logged in; screen:\n{}", screen_text(&term));

        // A local terminal starts where the open local shell is: no local shell yet, so None.
        assert_eq!(local_shell_dir(&ws), None);
        let local = Host { name: "Local".into(), kind: crate::session::LOCAL_KIND.into(), ..Host::default() };
        let first = open(&ws, &local, &settings, &log_dir, Some(Path::new("/tmp")));
        let first = first.child().downcast::<vte::Terminal>().expect("tab holds a terminal");
        let in_tmp = pump_until(Duration::from_secs(10), || local_shell_dir(&ws).as_deref() == Some(Path::new("/tmp")));
        assert!(in_tmp, "the local shell did not start in /tmp: {:?}", local_shell_dir(&ws));
        // It follows the shell when it changes folder.
        first.feed_child(b"cd /usr\n");
        let in_usr = pump_until(Duration::from_secs(10), || local_shell_dir(&ws).as_deref() == Some(Path::new("/usr")));
        assert!(in_usr, "the folder did not follow cd: {:?}", local_shell_dir(&ws));
        window.close();

        // The session log holds the header and the text printed after login.
        let logs: Vec<_> = std::fs::read_dir(&log_dir).unwrap().flatten().collect();
        assert_eq!(logs.len(), 1, "one log file expected");
        let logged = std::fs::read_to_string(logs[0].path()).unwrap();
        assert!(logged.contains("Session 'fake' opened at"), "header missing: {logged}");
        assert!(logged.contains("WELCOME-OK"), "login text not logged: {logged}");
        std::fs::remove_dir_all(&log_dir).unwrap();
    }
}
