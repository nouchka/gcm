//! Remappable shortcuts of the terminal application, read from
//! `~/.config/gcm/tui-keys.conf`.

use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub const FILE_NAME: &str = "tui-keys.conf";

/// `~/.config/gcm/tui-keys.conf`, or under `$XDG_CONFIG_HOME`.
pub fn default_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("gcm").join(FILE_NAME))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Quit,
    Connect,
    Reconnect,
    NewLocal,
    CloseTab,
    NextTab,
    PreviousTab,
    SelectTab(u8),
    ToggleSidebar,
    Reload,
    SplitSideBySide,
    SplitStacked,
    Unsplit,
    FocusPanePrevious,
    FocusPaneNext,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Binding {
    code: KeyCode,
    mods: KeyModifiers,
}

pub struct Keymap {
    bindings: Vec<(Action, Vec<Binding>)>,
}

impl Default for Keymap {
    fn default() -> Self {
        let key = |code, mods| Binding { code, mods };
        let mut bindings = vec![
            (Action::Quit, vec![key(KeyCode::Char('q'), KeyModifiers::CONTROL)]),
            (Action::Reconnect, vec![key(KeyCode::Char('n'), KeyModifiers::CONTROL)]),
            (Action::NewLocal, vec![key(KeyCode::Char('t'), KeyModifiers::CONTROL)]),
            (Action::CloseTab, vec![key(KeyCode::Char('w'), KeyModifiers::CONTROL)]),
            (Action::NextTab, vec![key(KeyCode::Tab, KeyModifiers::CONTROL)]),
            (Action::PreviousTab, vec![key(KeyCode::Tab, KeyModifiers::CONTROL | KeyModifiers::SHIFT)]),
            (Action::ToggleSidebar, vec![key(KeyCode::F(6), KeyModifiers::NONE)]),
            (Action::Reload, vec![key(KeyCode::F(5), KeyModifiers::NONE)]),
            (Action::SplitStacked, vec![key(KeyCode::F(7), KeyModifiers::NONE)]),
            (Action::SplitSideBySide, vec![key(KeyCode::F(8), KeyModifiers::NONE)]),
            (Action::Unsplit, vec![key(KeyCode::F(9), KeyModifiers::NONE)]),
            (
                Action::FocusPanePrevious,
                vec![
                    key(KeyCode::Left, KeyModifiers::ALT),
                    key(KeyCode::Up, KeyModifiers::ALT),
                ],
            ),
            (
                Action::FocusPaneNext,
                vec![
                    key(KeyCode::Right, KeyModifiers::ALT),
                    key(KeyCode::Down, KeyModifiers::ALT),
                ],
            ),
        ];
        for n in 1..=9u8 {
            let digit = char::from(b'0' + n);
            bindings.push((Action::SelectTab(n), vec![key(KeyCode::Char(digit), KeyModifiers::ALT)]));
        }
        Keymap { bindings }
    }
}

impl Keymap {
    /// Reads overrides from `path`, keeping the defaults for actions it does
    /// not mention. A missing or unreadable file means the defaults.
    pub fn load(path: &Path) -> Self {
        let mut keymap = Keymap::default();
        let Ok(text) = std::fs::read_to_string(path) else {
            return keymap;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let Some((name, value)) = line.split_once('=') else { continue };
            let Some(action) = parse_action(name) else { continue };
            let value = value.split('#').next().unwrap_or("").trim();
            let parsed = if value.is_empty() || value.eq_ignore_ascii_case("none") {
                Some(Vec::new())
            } else {
                value.split(',').map(parse_binding).collect::<Option<Vec<_>>>()
            };
            if let Some(bindings) = parsed {
                keymap.set(action, bindings);
            }
        }
        keymap
    }

    fn set(&mut self, action: Action, bindings: Vec<Binding>) {
        if let Some((_, current)) = self.bindings.iter_mut().find(|(a, _)| *a == action) {
            *current = bindings;
        } else {
            self.bindings.push((action, bindings));
        }
    }

    pub fn action_for(&self, key: KeyEvent) -> Option<Action> {
        let (code, mods) = normalize(key.code, key.modifiers);
        self.bindings
            .iter()
            .find(|(_, bindings)| bindings.iter().any(|binding| binding.matches(code, mods)))
            .map(|(action, _)| *action)
    }

    /// First key bound to `action`, as shown in the footer.
    pub fn label(&self, action: Action) -> String {
        self.bindings
            .iter()
            .find(|(a, _)| *a == action)
            .and_then(|(_, bindings)| bindings.first())
            .map(|binding| binding.label())
            .unwrap_or_else(|| "—".to_owned())
    }
}

fn normalize(mut code: KeyCode, mut mods: KeyModifiers) -> (KeyCode, KeyModifiers) {
    mods &= KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT;
    match code {
        KeyCode::BackTab => {
            code = KeyCode::Tab;
            mods |= KeyModifiers::SHIFT;
        }
        KeyCode::Char(c) => {
            if c.is_uppercase() {
                mods |= KeyModifiers::SHIFT;
            }
            code = KeyCode::Char(c.to_lowercase().next().unwrap_or(c));
        }
        _ => {}
    }
    (code, mods)
}

impl Binding {
    fn matches(self, code: KeyCode, mods: KeyModifiers) -> bool {
        if self.code != code {
            return false;
        }
        let tracked = KeyModifiers::CONTROL | KeyModifiers::ALT;
        if (self.mods & tracked) != (mods & tracked) {
            return false;
        }
        // Terminals often add SHIFT to Ctrl/Alt letters; a letter binding
        // without SHIFT still matches, as the shortcuts did before.
        if matches!(self.code, KeyCode::Char(_)) && !self.mods.contains(KeyModifiers::SHIFT) {
            return true;
        }
        mods.contains(KeyModifiers::SHIFT) == self.mods.contains(KeyModifiers::SHIFT)
    }

    fn label(self) -> String {
        let mut out = String::new();
        if self.mods.contains(KeyModifiers::CONTROL) {
            out.push_str("Ctrl+");
        }
        if self.mods.contains(KeyModifiers::ALT) {
            out.push_str("Alt+");
        }
        if self.mods.contains(KeyModifiers::SHIFT) {
            out.push_str("Shift+");
        }
        let key = match self.code {
            KeyCode::Char(' ') => "Space".to_owned(),
            KeyCode::Char(c) => c.to_ascii_uppercase().to_string(),
            KeyCode::F(n) => format!("F{n}"),
            KeyCode::Tab => "Tab".to_owned(),
            KeyCode::Enter => "Enter".to_owned(),
            KeyCode::Esc => "Esc".to_owned(),
            KeyCode::Backspace => "Backspace".to_owned(),
            KeyCode::Delete => "Delete".to_owned(),
            KeyCode::Insert => "Insert".to_owned(),
            KeyCode::Home => "Home".to_owned(),
            KeyCode::End => "End".to_owned(),
            KeyCode::PageUp => "PageUp".to_owned(),
            KeyCode::PageDown => "PageDown".to_owned(),
            KeyCode::Up => "Up".to_owned(),
            KeyCode::Down => "Down".to_owned(),
            KeyCode::Left => "Left".to_owned(),
            KeyCode::Right => "Right".to_owned(),
            other => format!("{other:?}"),
        };
        out.push_str(&key);
        out
    }
}

fn parse_action(name: &str) -> Option<Action> {
    let lower = name.trim().to_ascii_lowercase();
    match lower.as_str() {
        "quit" => Some(Action::Quit),
        "connect" => Some(Action::Connect),
        "reconnect" => Some(Action::Reconnect),
        "new-local" => Some(Action::NewLocal),
        "close-tab" => Some(Action::CloseTab),
        "next-tab" => Some(Action::NextTab),
        "previous-tab" => Some(Action::PreviousTab),
        "toggle-sidebar" => Some(Action::ToggleSidebar),
        "reload" => Some(Action::Reload),
        "split" | "split-stacked" => Some(Action::SplitStacked),
        "split-side-by-side" => Some(Action::SplitSideBySide),
        "merge-panes" => Some(Action::Unsplit),
        "focus-previous-pane" => Some(Action::FocusPanePrevious),
        "focus-next-pane" => Some(Action::FocusPaneNext),
        other => other
            .strip_prefix("select-tab-")
            .and_then(|n| n.parse::<u8>().ok())
            .filter(|n| (1..=9).contains(n))
            .map(Action::SelectTab),
    }
}

fn parse_binding(text: &str) -> Option<Binding> {
    let mut mods = KeyModifiers::NONE;
    let mut code = None;
    for part in text.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= KeyModifiers::CONTROL,
            "alt" | "opt" | "option" => mods |= KeyModifiers::ALT,
            "shift" => mods |= KeyModifiers::SHIFT,
            _ => {
                if code.is_some() {
                    return None;
                }
                code = Some(parse_key(part)?);
            }
        }
    }
    let (code, mods) = normalize(code?, mods);
    Some(Binding { code, mods })
}

fn parse_key(name: &str) -> Option<KeyCode> {
    let lower = name.to_ascii_lowercase();
    let named = match lower.as_str() {
        "tab" => Some(KeyCode::Tab),
        "backtab" => Some(KeyCode::BackTab),
        "enter" | "return" => Some(KeyCode::Enter),
        "esc" | "escape" => Some(KeyCode::Esc),
        "space" => Some(KeyCode::Char(' ')),
        "backspace" => Some(KeyCode::Backspace),
        "delete" | "del" => Some(KeyCode::Delete),
        "insert" | "ins" => Some(KeyCode::Insert),
        "home" => Some(KeyCode::Home),
        "end" => Some(KeyCode::End),
        "pageup" | "pgup" => Some(KeyCode::PageUp),
        "pagedown" | "pgdn" => Some(KeyCode::PageDown),
        "up" => Some(KeyCode::Up),
        "down" => Some(KeyCode::Down),
        "left" => Some(KeyCode::Left),
        "right" => Some(KeyCode::Right),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    if let Some(number) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        if (1..=12).contains(&number) {
            return Some(KeyCode::F(number));
        }
    }
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(KeyCode::Char(c.to_lowercase().next().unwrap_or(c))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    #[test]
    fn defaults_match_their_shortcuts() {
        let keymap = Keymap::default();
        let cases = [
            (event(KeyCode::Char('q'), KeyModifiers::CONTROL), Action::Quit),
            (event(KeyCode::Char('n'), KeyModifiers::CONTROL), Action::Reconnect),
            (event(KeyCode::Char('t'), KeyModifiers::CONTROL), Action::NewLocal),
            (event(KeyCode::Char('w'), KeyModifiers::CONTROL), Action::CloseTab),
            (event(KeyCode::Tab, KeyModifiers::CONTROL), Action::NextTab),
            (event(KeyCode::BackTab, KeyModifiers::CONTROL), Action::PreviousTab),
            (event(KeyCode::F(7), KeyModifiers::NONE), Action::SplitStacked),
            (event(KeyCode::F(8), KeyModifiers::NONE), Action::SplitSideBySide),
            (event(KeyCode::Char('3'), KeyModifiers::ALT), Action::SelectTab(3)),
            (event(KeyCode::Up, KeyModifiers::ALT), Action::FocusPanePrevious),
            (event(KeyCode::Right, KeyModifiers::ALT), Action::FocusPaneNext),
        ];
        for (key, action) in cases {
            assert_eq!(keymap.action_for(key), Some(action), "{key:?}");
        }
        assert_eq!(keymap.action_for(event(KeyCode::Char('q'), KeyModifiers::NONE)), None);
    }

    #[test]
    fn keys_file_overrides_defaults_and_none_unbinds() {
        let dir = std::env::temp_dir().join(format!("gcm-tui-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(FILE_NAME),
            "# comment\nquit = F10\nnext-tab = F3, Alt+] # inline\nclose-tab = none\nbogus = F1\n",
        )
        .unwrap();
        let keymap = Keymap::load(&dir.join(FILE_NAME));
        assert_eq!(keymap.action_for(event(KeyCode::F(10), KeyModifiers::NONE)), Some(Action::Quit));
        assert_eq!(keymap.action_for(event(KeyCode::F(3), KeyModifiers::NONE)), Some(Action::NextTab));
        assert_eq!(
            keymap.action_for(event(KeyCode::Char(']'), KeyModifiers::ALT)),
            Some(Action::NextTab)
        );
        assert_eq!(keymap.action_for(event(KeyCode::Char('q'), KeyModifiers::CONTROL)), None);
        assert_eq!(keymap.action_for(event(KeyCode::Char('w'), KeyModifiers::CONTROL)), None);
        assert_eq!(keymap.label(Action::Quit), "F10");
        assert_eq!(keymap.label(Action::CloseTab), "—");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
