//! Session logging, as in the original GCM: the text printed by a session is
//! appended to `<log dir>/<name>-<YYYYMMDD>-<NNN>.log`, after a header line.

use std::cell::Cell;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use vte::prelude::*;

/// Highest sequence number tried for one name and day; past it, the last file is appended to.
const MAX_SEQUENCE: u32 = 999;

/// Makes a session name safe to use as a file name (no separators, no leading dot).
pub fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '_' })
        .collect();
    let cleaned = cleaned.trim_start_matches('.');
    if cleaned.is_empty() { "session".to_owned() } else { cleaned.to_owned() }
}

/// First free `<name>-<day>-NNN.log` in `dir`, or the last one when all are taken.
pub fn log_file_path(dir: &Path, name: &str, day: &str) -> PathBuf {
    let prefix = format!("{}-{}", sanitize(name), day);
    for i in 1..=MAX_SEQUENCE {
        let p = dir.join(format!("{prefix}-{i:03}.log"));
        if !p.exists() {
            return p;
        }
    }
    dir.join(format!("{prefix}-{MAX_SEQUENCE:03}.log"))
}

/// Header written when a log file is opened.
pub fn header(name: &str, when: &str) -> String {
    format!("Session '{name}' opened at {when}\n{}\n", "-".repeat(80))
}

/// Opens (appending) the log file at `path`, writes the header, and starts
/// copying the terminal's text into it. The file is created with mode 0600.
///
/// Text is written when the cursor moves to another row, from the previous
/// logging position to the cursor, the same rule as the original code.
pub fn attach(term: &vte::Terminal, path: &Path, name: &str, when: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(header(name, when).as_bytes())?;
    file.flush()?;

    let file = Rc::new(std::cell::RefCell::new(file));
    let last = Rc::new(Cell::new(term.cursor_position()));
    term.connect_contents_changed(move |t| {
        let (col, row) = t.cursor_position();
        let (last_col, last_row) = last.get();
        if row == last_row {
            return;
        }
        last.set((col, row));
        let (text, _) = t.text_range_format(vte::Format::Text, last_row, last_col, row, col);
        if let Some(text) = text {
            let mut f = file.borrow_mut();
            let _ = f.write_all(text.as_bytes());
            let _ = f.flush();
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe_for_the_file_system() {
        assert_eq!(sanitize("web 01"), "web_01");
        assert_eq!(sanitize("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(sanitize("...hidden"), "hidden");
        assert_eq!(sanitize("  "), "session");
        assert!(!sanitize("a/b").contains('/'));
    }

    #[test]
    fn picks_the_first_free_sequence_number() {
        let dir = std::env::temp_dir().join(format!("gcm-log-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = log_file_path(&dir, "web", "20260101");
        assert!(first.ends_with("web-20260101-001.log"));
        std::fs::write(&first, "x").unwrap();
        let second = log_file_path(&dir, "web", "20260101");
        assert!(second.ends_with("web-20260101-002.log"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn header_matches_the_original_layout() {
        let h = header("web", "2026-01-01 10:00:00");
        assert_eq!(h, format!("Session 'web' opened at 2026-01-01 10:00:00\n{}\n", "-".repeat(80)));
    }
}
