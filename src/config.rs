//! Reader for `~/.gcm/gcm.conf`, the INI file used by the original GCM.
//!
//! Layout (same as the Python version, so existing files keep working):
//! - `[options]` and `[window]`: global settings, all optional;
//! - `[host N]`: one saved connection, the password is encrypted (see [`crate::crypto`]);
//! - `[shortcuts]`: ignored for now.

use std::fmt;
use std::path::{Path, PathBuf};

use configparser::ini::Ini;

use crate::crypto;

/// Key-file name inside the config directory (`~/.gcm/.gcm.key`).
pub const KEY_FILE_NAME: &str = ".gcm.key";
/// Config file name inside the config directory (`~/.gcm/gcm.conf`).
pub const CONFIG_FILE_NAME: &str = "gcm.conf";

/// Value of `Vte.EraseBinding.AUTO` in the original code.
pub const ERASE_BINDING_AUTO: i32 = 0;

#[derive(Debug)]
pub enum ConfigError {
    Io(std::io::Error),
    Parse(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Io(e) => write!(f, "I/O error: {e}"),
            ConfigError::Parse(e) => write!(f, "invalid configuration: {e}"),
        }
    }
}

impl std::error::Error for ConfigError {}

/// `[options]` section. `None` means "not set in the file".
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Options {
    pub word_separators: Option<String>,
    pub buffer_lines: Option<i64>,
    pub confirm_exit: Option<bool>,
    pub font: Option<String>,
    pub font_color: Option<String>,
    pub back_color: Option<String>,
    pub transparency: Option<i64>,
    pub paste_right_click: Option<bool>,
    pub confirm_close_tab: Option<bool>,
    pub confirm_close_tab_middle: Option<bool>,
    pub check_updates: Option<bool>,
    pub hide_donate: Option<bool>,
    pub disable_hosts_stripes: Option<bool>,
    pub auto_copy_selection: Option<bool>,
    pub log_path: Option<String>,
    pub version: Option<String>,
    pub auto_close_tab: Option<i64>,
    pub cycle_tabs: Option<bool>,
    pub startup_local: Option<bool>,
    pub log_local: Option<bool>,
    pub term: Option<String>,
    pub update_title: Option<bool>,
    pub app_title: Option<String>,
}

/// Defaults used when an option is not set in the file.
pub const DEFAULT_FONT: &str = "Monospace 10";
pub const DEFAULT_SCROLLBACK: i64 = 10_000;
pub const DEFAULT_TERM: &str = "xterm-256color";

impl Options {
    /// Pango font description for the terminals.
    pub fn font_or_default(&self) -> String {
        self.font.clone().filter(|f| !f.trim().is_empty()).unwrap_or_else(|| DEFAULT_FONT.to_owned())
    }

    /// Number of scrollback lines, kept within a sane range.
    pub fn scrollback_or_default(&self) -> i64 {
        self.buffer_lines.unwrap_or(DEFAULT_SCROLLBACK).clamp(100, 1_000_000)
    }

    /// Terminal type (TERM) for connections that do not set their own.
    pub fn term_or_default(&self) -> String {
        self.term.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| DEFAULT_TERM.to_owned())
    }
}

/// `[window]` section.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Window {
    pub collapsed_folders: Vec<String>,
    pub left_panel_width: Option<i64>,
    pub window_width: Option<i64>,
    pub window_height: Option<i64>,
    pub show_panel: Option<bool>,
    pub show_toolbar: Option<bool>,
}

/// One saved connection (`[host N]`).
#[derive(Debug, Clone, PartialEq)]
pub struct Host {
    pub group: String,
    pub name: String,
    pub description: String,
    pub host: String,
    pub user: String,
    /// Decrypted password. Empty when absent or when decryption failed.
    pub password: String,
    /// The encrypted password as it is in the file, kept when it could not be
    /// decrypted (wrong key file or user name), so that saving does not erase it.
    pub stored_pass: Option<String>,
    pub private_key: String,
    pub port: String,
    pub tunnel: Vec<String>,
    /// `ssh` or `telnet`.
    pub kind: String,
    pub commands: String,
    pub keepalive: String,
    pub font_color: String,
    pub back_color: String,
    pub x11: bool,
    pub agent: bool,
    pub compression: bool,
    pub compression_level: String,
    pub extra_params: String,
    pub log: bool,
    pub backspace_key: i32,
    pub delete_key: i32,
    pub term: String,
}

/// Settings shared by the connections of a group and of its subgroups (`[group N]`):
/// the terminal colors, used by the connections that have none of their own, and
/// variables that connections use as `${NAME}`.
/// The original GCM ignores these sections.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GroupSettings {
    /// Full group path, e.g. `prod/web`.
    pub path: String,
    pub font_color: String,
    pub back_color: String,
    /// `(name, value)` in the order they were written.
    pub variables: Vec<(String, String)>,
}

impl GroupSettings {
    /// True when nothing is set: there is no need to keep or write it.
    pub fn is_empty(&self) -> bool {
        self.font_color.is_empty() && self.back_color.is_empty() && self.variables.is_empty()
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Config {
    pub options: Options,
    pub window: Window,
    /// Hosts in file order (`[host 1]`, `[host 2]`, ...).
    pub hosts: Vec<Host>,
    /// Settings of groups (`[group 1]`, ...), in file order.
    pub groups: Vec<GroupSettings>,
    /// Sections this crate does not interpret yet (e.g. `[shortcuts]`), kept
    /// verbatim so that saving the file does not lose them.
    pub extra_sections: Vec<(String, Vec<(String, String)>)>,
    /// Keys of `[options]` this crate does not know, kept so that they are written back.
    pub extra_options: Vec<(String, String)>,
    /// Keys of `[window]` this crate does not know, kept so that they are written back.
    pub extra_window: Vec<(String, String)>,
}

/// Keys of `[options]` and `[window]` that this crate reads and writes.
const KNOWN_OPTIONS: &[&str] = &[
    "word-separators", "buffer-lines", "confirm-exit", "font", "font-color", "back-color",
    "transparency", "paste-right-click", "confirm-close-tab", "confirm-close-tab-middle",
    "check-updates", "donate", "disable-hosts-stripes", "auto-copy-selection", "log-path",
    "version", "auto-close-tab", "cycle-tabs", "startup-local", "log-local", "term",
    "update-title", "app-title",
];
const KNOWN_WINDOW: &[&str] = &[
    "collapsed-folders", "left-panel-width", "window-width", "window-height", "show-panel", "show-toolbar",
];

/// Pairs of a section whose keys are not in `known`, sorted by key.
fn unknown_pairs(ini: &Ini, section: &str, known: &[&str]) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = ini
        .get_map_ref()
        .get(section)
        .map(|kv| {
            kv.iter()
                .filter(|(k, _)| !known.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone().unwrap_or_default()))
                .collect()
        })
        .unwrap_or_default();
    pairs.sort();
    pairs
}

impl Default for Host {
    /// A new, empty connection with the same defaults as the original GCM.
    fn default() -> Self {
        Host {
            group: String::new(),
            name: String::new(),
            description: String::new(),
            host: String::new(),
            user: String::new(),
            password: String::new(),
            stored_pass: None,
            private_key: String::new(),
            port: "22".to_owned(),
            tunnel: Vec::new(),
            kind: "ssh".to_owned(),
            commands: String::new(),
            keepalive: String::new(),
            font_color: String::new(),
            back_color: String::new(),
            x11: false,
            agent: false,
            compression: false,
            compression_level: String::new(),
            extra_params: String::new(),
            log: false,
            backspace_key: ERASE_BINDING_AUTO,
            delete_key: ERASE_BINDING_AUTO,
            term: String::new(),
        }
    }
}

/// Password used to decrypt host passwords: the user name followed by the
/// content of the key file, as in the original `get_password()`.
pub fn key_material(user: &str, key_file_content: &str) -> String {
    format!("{user}{key_file_content}")
}

/// `~/.gcm` for the current user.
pub fn default_config_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".gcm"))
}

/// Current user name, from `USER`, `LOGNAME` or `USERNAME`.
pub fn current_user() -> String {
    ["USER", "LOGNAME", "USERNAME"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()))
        .unwrap_or_default()
}

/// Loads `gcm.conf` from `path`, decrypting host passwords with `key`
/// (see [`key_material`]). A missing file yields an empty configuration.
pub fn load(path: &Path, key: &str) -> Result<Config, ConfigError> {
    if !path.exists() {
        return Ok(Config::default());
    }
    let mut ini = new_ini();
    ini.load(path).map_err(ConfigError::Parse)?;
    Ok(from_ini(&ini, key))
}

/// An INI reader that reads like Python's RawConfigParser, which wrote the
/// file: only a line that starts with `#` or `;` is a comment, so a value
/// such as `#00ff00` or `##D=500` is kept whole.
pub fn new_ini() -> Ini {
    let mut ini = Ini::new();
    ini.set_inline_comment_symbols(Some(&[]));
    ini
}

/// Parses an already-loaded INI document.
pub fn from_ini(ini: &Ini, key: &str) -> Config {
    let options = Options {
        word_separators: get_str(ini, "options", "word-separators"),
        buffer_lines: get_int(ini, "options", "buffer-lines"),
        confirm_exit: get_bool(ini, "options", "confirm-exit"),
        font: get_str(ini, "options", "font"),
        font_color: get_str(ini, "options", "font-color"),
        back_color: get_str(ini, "options", "back-color"),
        transparency: get_int(ini, "options", "transparency"),
        paste_right_click: get_bool(ini, "options", "paste-right-click"),
        confirm_close_tab: get_bool(ini, "options", "confirm-close-tab"),
        confirm_close_tab_middle: get_bool(ini, "options", "confirm-close-tab-middle"),
        check_updates: get_bool(ini, "options", "check-updates"),
        hide_donate: get_bool(ini, "options", "donate"),
        disable_hosts_stripes: get_bool(ini, "options", "disable-hosts-stripes"),
        auto_copy_selection: get_bool(ini, "options", "auto-copy-selection"),
        log_path: get_str(ini, "options", "log-path"),
        version: get_str(ini, "options", "version"),
        auto_close_tab: get_int(ini, "options", "auto-close-tab"),
        cycle_tabs: get_bool(ini, "options", "cycle-tabs"),
        startup_local: get_bool(ini, "options", "startup-local"),
        log_local: get_bool(ini, "options", "log-local"),
        term: get_str(ini, "options", "term"),
        update_title: get_bool(ini, "options", "update-title"),
        app_title: get_str(ini, "options", "app-title"),
    };

    let window = Window {
        collapsed_folders: get_str(ini, "window", "collapsed-folders")
            .map(|s| s.split(',').filter(|p| !p.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default(),
        left_panel_width: get_int(ini, "window", "left-panel-width"),
        window_width: get_int(ini, "window", "window-width"),
        window_height: get_int(ini, "window", "window-height"),
        show_panel: get_bool(ini, "window", "show-panel"),
        show_toolbar: get_bool(ini, "window", "show-toolbar"),
    };

    let mut hosts: Vec<(u32, Host)> = ini
        .sections()
        .into_iter()
        .filter_map(|s| {
            let index = s.strip_prefix("host ")?.trim().parse::<u32>().ok()?;
            Some((index, parse_host(ini, &s, key)))
        })
        .collect();
    hosts.sort_by_key(|(index, _)| *index);

    let mut groups: Vec<(u32, GroupSettings)> = ini
        .sections()
        .into_iter()
        .filter_map(|s| {
            let index = s.strip_prefix("group ")?.trim().parse::<u32>().ok()?;
            let g = |name: &str| get_str(ini, &s, name).unwrap_or_default();
            let path = crate::hosts::normalize_group(&g("path"));
            // One "NAME=value" per line, newlines written as "\n" like the commands of a host.
            let variables = g("variables")
                .replace('\0', "\n")
                .replace("\\n", "\n")
                .lines()
                .filter_map(|l| l.split_once('='))
                .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
                .filter(|(k, _)| crate::hosts::is_valid_variable_name(k))
                .collect();
            let settings = GroupSettings { path, font_color: g("font-color"), back_color: g("back-color"), variables };
            Some((index, settings)).filter(|(_, s)| !s.path.is_empty())
        })
        .collect();
    groups.sort_by_key(|(index, _)| *index);

    let extra_options = unknown_pairs(ini, "options", KNOWN_OPTIONS);
    let extra_window = unknown_pairs(ini, "window", KNOWN_WINDOW);

    let map = ini.get_map_ref();
    let mut extra_sections: Vec<(String, Vec<(String, String)>)> = map
        .iter()
        .filter(|(name, _)| !is_known_section(name))
        .map(|(name, kv)| {
            let mut pairs: Vec<(String, String)> = kv
                .iter()
                .map(|(k, v)| (k.clone(), v.clone().unwrap_or_default()))
                .collect();
            pairs.sort();
            (name.clone(), pairs)
        })
        .collect();
    extra_sections.sort_by(|a, b| a.0.cmp(&b.0));

    Config {
        options,
        window,
        hosts: hosts.into_iter().map(|(_, h)| h).collect(),
        groups: groups.into_iter().map(|(_, g)| g).collect(),
        extra_sections,
        extra_options,
        extra_window,
    }
}

fn is_known_section(name: &str) -> bool {
    name == "options"
        || name == "window"
        || name.strip_prefix("host ").is_some_and(|n| n.trim().parse::<u32>().is_ok())
        || name.strip_prefix("group ").is_some_and(|n| n.trim().parse::<u32>().is_ok())
}

fn parse_host(ini: &Ini, section: &str, key: &str) -> Host {
    let s = |name: &str| get_str(ini, section, name);
    let b = |name: &str| get_bool(ini, section, name).unwrap_or(false);
    let erase = |name: &str| get_int(ini, section, name).map(|v| v as i32).unwrap_or(ERASE_BINDING_AUTO);

    // Python: value.replace('\x00', '\n').replace('\\n', '\n')
    let commands = s("commands")
        .unwrap_or_default()
        .replace('\0', "\n")
        .replace("\\n", "\n");

    let (password, stored_pass) = match s("pass") {
        Some(enc) => match crypto::decrypt(key, &enc) {
            Ok(p) => (p, None),
            Err(_) => (String::new(), Some(enc)),
        },
        None => (String::new(), None),
    };

    Host {
        group: s("group").unwrap_or_default(),
        name: s("name").unwrap_or_default(),
        description: s("description").unwrap_or_default(),
        host: s("host").unwrap_or_default(),
        user: s("user").unwrap_or_default(),
        password,
        stored_pass,
        private_key: s("private_key").unwrap_or_default(),
        port: s("port").unwrap_or_else(|| "22".to_owned()),
        tunnel: s("tunnel")
            .unwrap_or_default()
            .split(',')
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect(),
        kind: s("type").unwrap_or_else(|| "ssh".to_owned()),
        commands,
        keepalive: s("keepalive").unwrap_or_default(),
        font_color: s("font-color").unwrap_or_default(),
        back_color: s("back-color").unwrap_or_default(),
        x11: b("x11"),
        agent: b("agent"),
        compression: b("compression"),
        compression_level: s("compression-level").unwrap_or_default(),
        extra_params: s("extra_params").unwrap_or_default(),
        log: b("log"),
        backspace_key: erase("backspace-key"),
        delete_key: erase("delete-key"),
        term: s("term").unwrap_or_default(),
    }
}

fn get_str(ini: &Ini, section: &str, key: &str) -> Option<String> {
    ini.get(section, key)
}

fn get_int(ini: &Ini, section: &str, key: &str) -> Option<i64> {
    get_str(ini, section, key)?.trim().parse().ok()
}

/// Accepts the same spellings as Python's `ConfigParser.getboolean`.
fn get_bool(ini: &Ini, section: &str, key: &str) -> Option<bool> {
    match get_str(ini, section, key)?.trim().to_ascii_lowercase().as_str() {
        "1" | "yes" | "true" | "on" => Some(true),
        "0" | "no" | "false" | "off" => Some(false),
        _ => None,
    }
}

impl Config {
    /// Number of connections whose saved password could not be decrypted.
    pub fn undecryptable_count(&self) -> usize {
        self.hosts.iter().filter(|h| h.stored_pass.is_some()).count()
    }

    /// Serialises the configuration in the `gcm.conf` format. Host passwords
    /// are encrypted with `key` (see [`key_material`]), so the output changes
    /// on every call because of the random IV.
    pub fn to_ini_string(&self, key: &str) -> String {
        let mut out = String::new();

        let o = &self.options;
        let mut options: Vec<(&str, Option<String>)> = vec![
            ("word-separators", o.word_separators.clone()),
            ("buffer-lines", o.buffer_lines.map(|v| v.to_string())),
            ("confirm-exit", o.confirm_exit.map(fmt_bool)),
            ("font", o.font.clone()),
            ("font-color", o.font_color.clone()),
            ("back-color", o.back_color.clone()),
            ("transparency", o.transparency.map(|v| v.to_string())),
            ("paste-right-click", o.paste_right_click.map(fmt_bool)),
            ("confirm-close-tab", o.confirm_close_tab.map(fmt_bool)),
            ("confirm-close-tab-middle", o.confirm_close_tab_middle.map(fmt_bool)),
            ("check-updates", o.check_updates.map(fmt_bool)),
            ("donate", o.hide_donate.map(fmt_bool)),
            ("disable-hosts-stripes", o.disable_hosts_stripes.map(fmt_bool)),
            ("auto-copy-selection", o.auto_copy_selection.map(fmt_bool)),
            ("log-path", o.log_path.clone()),
            // The format version is always the one this code writes.
            ("version", Some(FILE_VERSION.to_owned())),
            ("auto-close-tab", o.auto_close_tab.map(|v| v.to_string())),
            ("cycle-tabs", o.cycle_tabs.map(fmt_bool)),
            ("startup-local", o.startup_local.map(fmt_bool)),
            ("log-local", o.log_local.map(fmt_bool)),
            ("term", o.term.clone()),
            ("update-title", o.update_title.map(fmt_bool)),
            ("app-title", o.app_title.clone()),
        ];
        options.extend(self.extra_options.iter().map(|(k, v)| (k.as_str(), Some(v.clone()))));
        write_section(&mut out, "options", &options);

        let w = &self.window;
        let mut window: Vec<(&str, Option<String>)> = vec![
            ("collapsed-folders", Some(w.collapsed_folders.join(","))),
            ("left-panel-width", w.left_panel_width.map(|v| v.to_string())),
            ("window-width", w.window_width.map(|v| v.to_string())),
            ("window-height", w.window_height.map(|v| v.to_string())),
            ("show-panel", w.show_panel.map(fmt_bool)),
            ("show-toolbar", w.show_toolbar.map(fmt_bool)),
        ];
        window.extend(self.extra_window.iter().map(|(k, v)| (k.as_str(), Some(v.clone()))));
        write_section(&mut out, "window", &window);

        for (i, h) in self.hosts.iter().enumerate() {
            let pairs = host_pairs(h, key, true);
            write_section(&mut out, &format!("host {}", i + 1), &pairs);
        }

        for (i, g) in self.groups.iter().filter(|g| !g.is_empty()).enumerate() {
            let pairs: Vec<(&str, Option<String>)> = vec![
                ("path", Some(g.path.clone())),
                ("font-color", Some(g.font_color.clone())),
                ("back-color", Some(g.back_color.clone())),
                ("variables", Some(g.variables.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("\\n")).filter(|v| !v.is_empty())),
            ];
            write_section(&mut out, &format!("group {}", i + 1), &pairs);
        }

        for (name, pairs) in &self.extra_sections {
            let kv: Vec<(&str, Option<String>)> = pairs
                .iter()
                .map(|(k, v)| (k.as_str(), Some(v.clone())))
                .collect();
            write_section(&mut out, name, &kv);
        }
        out
    }

    /// Writes the configuration to `path`, atomically (temporary file then
    /// rename) and with mode 0600 because it contains encrypted passwords.
    pub fn save(&self, path: &Path, key: &str) -> std::io::Result<()> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;

        let tmp = path.with_extension("conf.tmp");
        {
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&tmp)?;
            f.write_all(self.to_ini_string(key).as_bytes())?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, path)
    }
}

/// Version written in `[options] version`, as in the original code.
pub const FILE_VERSION: &str = "1";

pub(crate) fn fmt_bool(v: bool) -> String {
    if v { "True" } else { "False" }.to_owned()
}

pub(crate) fn write_section(out: &mut String, name: &str, pairs: &[(&str, Option<String>)]) {
    if pairs.iter().all(|(_, v)| v.is_none()) {
        return;
    }
    out.push_str(&format!("[{name}]\n"));
    for (k, v) in pairs.iter() {
        if let Some(v) = v {
            out.push_str(&format!("{k} = {v}\n"));
        }
    }
    out.push('\n');
}

/// Fields of one `[host N]` section. With `keep_stored`, a password that
/// could not be decrypted is written back as it was; otherwise it is
/// encrypted from the (empty) password.
pub(crate) fn host_pairs(h: &Host, key: &str, keep_stored: bool) -> Vec<(&'static str, Option<String>)> {
    let pass = match &h.stored_pass {
        Some(enc) if keep_stored && h.password.is_empty() => enc.clone(),
        _ => crypto::encrypt(key, &h.password),
    };
    vec![
        ("group", Some(h.group.clone())),
        ("name", Some(h.name.clone())),
        ("description", Some(h.description.clone())),
        ("host", Some(h.host.clone())),
        ("user", Some(h.user.clone())),
        ("pass", Some(pass)),
        ("private_key", Some(h.private_key.clone())),
        ("port", Some(h.port.clone())),
        ("tunnel", Some(h.tunnel.join(","))),
        ("type", Some(h.kind.clone())),
        ("commands", Some(h.commands.replace('\n', "\\n"))),
        ("keepalive", Some(h.keepalive.clone())),
        ("font-color", Some(h.font_color.clone())),
        ("back-color", Some(h.back_color.clone())),
        ("x11", Some(fmt_bool(h.x11))),
        ("agent", Some(fmt_bool(h.agent))),
        ("compression", Some(fmt_bool(h.compression))),
        ("compression-level", Some(h.compression_level.clone())),
        ("extra_params", Some(h.extra_params.clone())),
        ("log", Some(fmt_bool(h.log))),
        ("backspace-key", Some(h.backspace_key.to_string())),
        ("delete-key", Some(h.delete_key.to_string())),
        ("term", Some(h.term.clone())),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Config {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/sample_gcm.conf");
        load(&path, "alicedeadbeef1234").unwrap()
    }

    #[test]
    fn reads_options_and_window() {
        let c = sample();
        assert_eq!(c.options.version.as_deref(), Some("1"));
        assert_eq!(c.options.buffer_lines, Some(10000));
        assert_eq!(c.options.confirm_exit, Some(true));
        assert_eq!(c.options.cycle_tabs, Some(false));
        assert_eq!(c.options.font.as_deref(), Some("Monospace 10"));
        assert_eq!(c.options.app_title, None);
        assert_eq!(c.window.collapsed_folders, vec!["prod", "labo"]);
        assert_eq!(c.window.window_width, Some(1200));
        assert_eq!(c.window.show_panel, Some(true));
    }

    #[test]
    fn reads_hosts_in_order_and_decrypts_passwords() {
        let c = sample();
        assert_eq!(c.hosts.len(), 2);
        let web = &c.hosts[0];
        assert_eq!(web.name, "web01");
        assert_eq!(web.host, "10.0.0.5");
        assert_eq!(web.port, "2222");
        assert_eq!(web.password, "secret-pw é");
        assert!(web.compression);
        assert!(!web.x11);
        assert_eq!(web.delete_key, 3);
        assert_eq!(web.keepalive, "60");
        assert_eq!(web.tunnel, Vec::<String>::new());
    }

    #[test]
    fn applies_python_defaults_and_unescapes_commands() {
        let c = sample();
        let web = &c.hosts[0];
        assert_eq!(web.commands, "cd /var/log\nls -l");
        let sw = &c.hosts[1];
        assert_eq!(sw.kind, "telnet");
        assert_eq!(sw.port, "22");
        assert_eq!(sw.password, "");
        assert_eq!(sw.backspace_key, ERASE_BINDING_AUTO);
    }

    #[test]
    fn wrong_key_gives_empty_password_instead_of_failing() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/sample_gcm.conf");
        let c = load(&path, "wrong-key").unwrap();
        assert_eq!(c.hosts[0].password, "");
        assert_eq!(c.hosts[0].name, "web01");
    }

    #[test]
    fn group_settings_roundtrip_and_are_not_extra_sections() {
        let mut c = Config::default();
        c.groups.push(GroupSettings {
            path: "prod/web".into(),
            font_color: "#ffffff".into(),
            back_color: "#400000".into(),
            variables: vec![("DOMAIN".into(), "example.org".into()), ("USER".into(), "bob".into())],
        });
        c.groups.push(GroupSettings { path: "empty".into(), ..GroupSettings::default() });
        let text = c.to_ini_string("k");
        assert!(text.contains("[group 1]\npath = prod/web\nfont-color = #ffffff\nback-color = #400000\nvariables = DOMAIN=example.org\\nUSER=bob\n"));
        assert!(!text.contains("empty"));
        let mut ini = new_ini();
        ini.read(text).unwrap();
        let back = from_ini(&ini, "k");
        assert_eq!(back.groups, vec![c.groups[0].clone()]);
        assert!(back.extra_sections.is_empty());
    }

    #[test]
    fn save_then_load_roundtrip_keeps_hosts_and_extra_sections() {
        let key = "alicedeadbeef1234";
        let original = sample();
        let text = original.to_ini_string(key);
        let mut ini = new_ini();
        let dir = std::env::temp_dir().join(format!("gcm-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("gcm.conf");
        original.save(&path, key).unwrap();
        ini.load(&path).unwrap();
        let reloaded = from_ini(&ini, key);
        assert_eq!(reloaded.hosts, original.hosts);
        assert_eq!(reloaded.window, original.window);
        assert_eq!(reloaded.options.font, original.options.font);
        assert_eq!(reloaded.extra_sections, original.extra_sections);
        assert_eq!(reloaded.extra_sections[0].0, "shortcuts");
        assert!(text.find("[group").is_none(), "no empty group section is written");
        assert!(text.contains("commands = cd /var/log\\nls -l"));
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn options_fall_back_to_defaults() {
        let empty = Options::default();
        assert_eq!(empty.font_or_default(), DEFAULT_FONT);
        assert_eq!(empty.scrollback_or_default(), DEFAULT_SCROLLBACK);
        assert_eq!(empty.term_or_default(), DEFAULT_TERM);
        let blank = Options { font: Some("  ".into()), term: Some("".into()), ..Options::default() };
        assert_eq!(blank.font_or_default(), DEFAULT_FONT);
        assert_eq!(blank.term_or_default(), DEFAULT_TERM);
        let set = Options { buffer_lines: Some(5), font: Some("Mono 12".into()), ..Options::default() };
        assert_eq!(set.scrollback_or_default(), 100, "too small values are raised");
        assert_eq!(set.font_or_default(), "Mono 12");
    }

    #[test]
    fn undecryptable_passwords_survive_a_save() {
        let right = "alicedeadbeef1234";
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/sample_gcm.conf");
        // Loaded with a wrong key: the password is unknown, but the ciphertext is kept.
        let wrong = load(&path, "some-other-key").unwrap();
        assert_eq!(wrong.hosts[0].password, "");
        assert_eq!(wrong.undecryptable_count(), 2, "both hosts have ciphertext the wrong key cannot read");
        // Saving does not erase it: reading the saved file with the right key gets it back.
        let text = wrong.to_ini_string(right);
        let mut ini = new_ini();
        ini.read(text).unwrap();
        let again = from_ini(&ini, right);
        assert_eq!(again.hosts[0].password, "secret-pw é");
        assert_eq!(again.undecryptable_count(), 0);
    }

    #[test]
    fn a_password_typed_again_replaces_the_stored_one() {
        let mut h = Host { stored_pass: Some("not-decryptable".into()), ..Host::default() };
        h.password = "new".into();
        let pairs = host_pairs(&h, "k", true);
        let pass = pairs.iter().find(|(k, _)| *k == "pass").unwrap().1.clone().unwrap();
        assert_eq!(crypto::decrypt("k", &pass).unwrap(), "new");
    }

    #[test]
    fn unknown_option_and_window_keys_survive_a_save() {
        let text = "[options]\nversion = 1\nfont = Mono 9\nfuture-option = yes\n\n\
                    [window]\nwindow-width = 900\nfuture-layout = grid\n";
        let mut ini = new_ini();
        ini.read(text.to_owned()).unwrap();
        let config = from_ini(&ini, "k");
        assert_eq!(config.extra_options, vec![("future-option".to_owned(), "yes".to_owned())]);
        assert_eq!(config.extra_window, vec![("future-layout".to_owned(), "grid".to_owned())]);

        let saved = config.to_ini_string("k");
        let mut again = new_ini();
        again.read(saved).unwrap();
        assert_eq!(again.get("options", "future-option").as_deref(), Some("yes"));
        assert_eq!(again.get("window", "future-layout").as_deref(), Some("grid"));
        assert_eq!(again.get("options", "font").as_deref(), Some("Mono 9"));
        assert_eq!(again.get("window", "window-width").as_deref(), Some("900"));
    }

    #[test]
    fn hash_inside_a_value_is_not_a_comment() {
        let text = "# a comment line\n[options]\nfont-color = #00ff00\nback-color = #112244 ; kept\n\n\
                    [host 1]\nname = web #1\nhost = h\ncommands = ls\\n##D=500\\npwd\nfont-color = #abcdef\n";
        let dir = std::env::temp_dir().join(format!("gcm-hash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("gcm.conf");
        std::fs::write(&path, text).unwrap();
        let c = load(&path, "k").unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(c.options.font_color.as_deref(), Some("#00ff00"));
        assert_eq!(c.options.back_color.as_deref(), Some("#112244 ; kept"));
        assert_eq!(c.hosts[0].name, "web #1");
        assert_eq!(c.hosts[0].commands, "ls\n##D=500\npwd");
        assert_eq!(c.hosts[0].font_color, "#abcdef");
    }

    #[test]
    fn missing_file_is_an_empty_config() {
        let c = load(Path::new("/nonexistent/gcm.conf"), "k").unwrap();
        assert_eq!(c, Config::default());
    }
}

