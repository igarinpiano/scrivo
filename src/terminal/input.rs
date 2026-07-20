//! Encode crossterm key events into the raw byte sequences a shell expects on its PTY stdin
//! (`docs/DESIGN.md` §7.3: "Terminal は PTY へ生バイト転送"). This is the terminal counterpart to
//! the editor's `to_nvim_keys` (module B).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Encode a key press into bytes for the shell, or `None` if it has no terminal representation
/// (e.g. a bare modifier). Covers text, control chars (`Ctrl+A`..`Ctrl+Z`), and the common
/// special/navigation keys with their ANSI escape sequences.
pub fn encode_key(key: &KeyEvent) -> Option<Vec<u8>> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);

    let mut bytes: Vec<u8> = match key.code {
        KeyCode::Char(c) => {
            if ctrl {
                // Map Ctrl+<char> to its C0 control code: Ctrl+A=0x01 .. Ctrl+Z=0x1a, plus the
                // usual Ctrl+@ / [ / \ / ] / ^ / _ punctuation.
                encode_ctrl_char(c)?
            } else {
                let mut b = [0u8; 4];
                c.encode_utf8(&mut b).as_bytes().to_vec()
            }
        }
        KeyCode::Enter => vec![b'\r'],
        KeyCode::Tab => vec![b'\t'],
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
        KeyCode::F(n) => encode_function_key(n)?,
        _ => return None,
    };

    // Alt/Meta prefixes the sequence with ESC (the standard "meta sends escape" convention).
    if alt {
        let mut out = Vec::with_capacity(bytes.len() + 1);
        out.push(0x1b);
        out.append(&mut bytes);
        return Some(out);
    }
    Some(bytes)
}

fn encode_ctrl_char(c: char) -> Option<Vec<u8>> {
    let b = match c.to_ascii_lowercase() {
        c @ 'a'..='z' => (c as u8) - b'a' + 1, // Ctrl+A = 0x01
        ' ' | '@' => 0x00,
        '[' => 0x1b,
        '\\' => 0x1c,
        ']' => 0x1d,
        '^' => 0x1e,
        '_' | '/' => 0x1f,
        _ => return None,
    };
    Some(vec![b])
}

fn encode_function_key(n: u8) -> Option<Vec<u8>> {
    // xterm-style sequences for F1..F12.
    let seq: &[u8] = match n {
        1 => b"\x1bOP",
        2 => b"\x1bOQ",
        3 => b"\x1bOR",
        4 => b"\x1bOS",
        5 => b"\x1b[15~",
        6 => b"\x1b[17~",
        7 => b"\x1b[18~",
        8 => b"\x1b[19~",
        9 => b"\x1b[20~",
        10 => b"\x1b[21~",
        11 => b"\x1b[23~",
        12 => b"\x1b[24~",
        _ => return None,
    };
    Some(seq.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    #[test]
    fn plain_char() {
        assert_eq!(
            encode_key(&k(KeyCode::Char('a'), KeyModifiers::NONE)),
            Some(vec![b'a'])
        );
    }

    #[test]
    fn ctrl_c_is_etx() {
        assert_eq!(
            encode_key(&k(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(vec![0x03])
        );
    }

    #[test]
    fn enter_and_arrows() {
        assert_eq!(
            encode_key(&k(KeyCode::Enter, KeyModifiers::NONE)),
            Some(vec![b'\r'])
        );
        assert_eq!(
            encode_key(&k(KeyCode::Up, KeyModifiers::NONE)),
            Some(b"\x1b[A".to_vec())
        );
    }

    #[test]
    fn alt_prefixes_escape() {
        assert_eq!(
            encode_key(&k(KeyCode::Char('x'), KeyModifiers::ALT)),
            Some(vec![0x1b, b'x'])
        );
    }
}
