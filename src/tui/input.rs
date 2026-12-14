//! Key events to the bytes a shell expects on its terminal.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Bytes to write to the session's pseudo-terminal, None for a key that has
/// no terminal meaning.
pub fn key_bytes(key: KeyEvent) -> Option<Vec<u8>> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let bytes: Vec<u8> = match key.code {
        KeyCode::Char(c) if ctrl => {
            let b = match c {
                'a'..='z' => c as u8 - b'a' + 1,
                'A'..='Z' => c as u8 - b'A' + 1,
                '@' | ' ' => 0,
                '[' => 27,
                '\\' => 28,
                ']' => 29,
                '^' => 30,
                '_' => 31,
                '?' => 127,
                _ => return None,
            };
            if alt {
                vec![0x1b, b]
            } else {
                vec![b]
            }
        }
        KeyCode::Char(c) => {
            let mut bytes = Vec::with_capacity(4);
            if alt {
                bytes.push(0x1b);
            }
            let mut buf = [0u8; 4];
            bytes.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            bytes
        }
        KeyCode::Enter => b"\r".to_vec(),
        KeyCode::Tab => b"\t".to_vec(),
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Backspace => vec![0x7f],
        KeyCode::Esc => vec![0x1b],
        KeyCode::Up => b"\x1b[A".to_vec(),
        KeyCode::Down => b"\x1b[B".to_vec(),
        KeyCode::Right => b"\x1b[C".to_vec(),
        KeyCode::Left => b"\x1b[D".to_vec(),
        KeyCode::Home => b"\x1b[H".to_vec(),
        KeyCode::End => b"\x1b[F".to_vec(),
        KeyCode::PageUp => b"\x1b[5~".to_vec(),
        KeyCode::PageDown => b"\x1b[6~".to_vec(),
        KeyCode::Insert => b"\x1b[2~".to_vec(),
        KeyCode::Delete => b"\x1b[3~".to_vec(),
        KeyCode::F(n) => function_key(n)?,
        _ => return None,
    };
    Some(bytes)
}

fn function_key(n: u8) -> Option<Vec<u8>> {
    let seq = match n {
        1 => "\x1bOP",
        2 => "\x1bOQ",
        3 => "\x1bOR",
        4 => "\x1bOS",
        5 => "\x1b[15~",
        6 => "\x1b[17~",
        7 => "\x1b[18~",
        8 => "\x1b[19~",
        9 => "\x1b[20~",
        10 => "\x1b[21~",
        11 => "\x1b[23~",
        12 => "\x1b[24~",
        _ => return None,
    };
    Some(seq.as_bytes().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEventKind;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn control_letters_become_control_codes() {
        assert_eq!(key_bytes(key(KeyCode::Char('c'), KeyModifiers::CONTROL)), Some(vec![3]));
        assert_eq!(key_bytes(key(KeyCode::Char('C'), KeyModifiers::CONTROL)), Some(vec![3]));
        assert_eq!(key_bytes(key(KeyCode::Char(' '), KeyModifiers::CONTROL)), Some(vec![0]));
    }

    #[test]
    fn alt_prefixes_escape() {
        assert_eq!(key_bytes(key(KeyCode::Char('x'), KeyModifiers::ALT)), Some(b"\x1bx".to_vec()));
        assert_eq!(
            key_bytes(key(KeyCode::Char('c'), KeyModifiers::ALT | KeyModifiers::CONTROL)),
            Some(vec![0x1b, 3])
        );
    }

    #[test]
    fn special_keys_match_an_xterm() {
        assert_eq!(key_bytes(key(KeyCode::Enter, KeyModifiers::NONE)), Some(b"\r".to_vec()));
        assert_eq!(key_bytes(key(KeyCode::Backspace, KeyModifiers::NONE)), Some(vec![0x7f]));
        assert_eq!(key_bytes(key(KeyCode::KeypadBegin, KeyModifiers::NONE)), None);
        assert_eq!(key_bytes(key(KeyCode::F(5), KeyModifiers::NONE)), Some(b"\x1b[15~".to_vec()));
        let release = KeyEvent::new_with_kind(
            KeyCode::Char('a'),
            KeyModifiers::NONE,
            KeyEventKind::Release,
        );
        assert_eq!(key_bytes(release), Some(vec![b'a']), "the caller filters releases");
    }
}
