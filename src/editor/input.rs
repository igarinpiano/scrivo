//! Encode crossterm input into Neovim's notation (`docs/DESIGN.md` §8.5, §7.3): keys become the
//! `nvim_input` string form (`<C-a>` / `<Up>` / `<CR>` / `<lt>` …), mouse events become the
//! `(button, action, modifier)` triple for `nvim_input_mouse`.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

/// Convert a key press into an `nvim_input` string, or `None` for keys with no nvim form (bare
/// modifiers). §9's "stolen" keys are filtered out by the caller before this is reached.
pub fn to_nvim_keys(key: &KeyEvent) -> Option<String> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);

    // The base token for the key, and whether it's a "special" (bracketed) key.
    let (base, special) = match key.code {
        KeyCode::Char(c) => (char_token(c), false),
        KeyCode::Enter => ("CR".to_string(), true),
        KeyCode::Esc => ("Esc".to_string(), true),
        KeyCode::Tab => ("Tab".to_string(), true),
        KeyCode::BackTab => ("Tab".to_string(), true), // shift added below
        KeyCode::Backspace => ("BS".to_string(), true),
        KeyCode::Up => ("Up".to_string(), true),
        KeyCode::Down => ("Down".to_string(), true),
        KeyCode::Left => ("Left".to_string(), true),
        KeyCode::Right => ("Right".to_string(), true),
        KeyCode::Home => ("Home".to_string(), true),
        KeyCode::End => ("End".to_string(), true),
        KeyCode::PageUp => ("PageUp".to_string(), true),
        KeyCode::PageDown => ("PageDown".to_string(), true),
        KeyCode::Insert => ("Insert".to_string(), true),
        KeyCode::Delete => ("Del".to_string(), true),
        KeyCode::F(n) => (format!("F{n}"), true),
        _ => return None,
    };

    // For a bare printable char with no ctrl/alt, emit it directly (uppercase already encodes
    // shift); `<` is the one char that must always be bracketed as `<lt>` (handled in
    // char_token, which returns a bracketed token). Detect that by the token starting with '<'.
    let bracketed_char = base.starts_with('<');

    if !special && !ctrl && !alt && !bracketed_char {
        return Some(base);
    }

    // Build a `<mods-key>` token. Shift is only meaningful for special keys and BackTab; for a
    // plain char it's already reflected in the char's case.
    let want_shift = shift && (special || matches!(key.code, KeyCode::BackTab));
    let mut mods = String::new();
    if ctrl {
        mods.push_str("C-");
    }
    if alt {
        mods.push_str("A-");
    }
    if want_shift || matches!(key.code, KeyCode::BackTab) {
        mods.push_str("S-");
    }

    // `char_token` may already return a `<lt>`-style bracketed token; unwrap its inner name.
    let inner = base.trim_start_matches('<').trim_end_matches('>');
    Some(format!("<{mods}{inner}>"))
}

/// The token for a character: the raw char, except specials that must be escaped inside nvim
/// notation (`<` → `<lt>`, `\` → `<Bslash>`, space → `<Space>`).
fn char_token(c: char) -> String {
    match c {
        '<' => "<lt>".to_string(),
        '\\' => "<Bslash>".to_string(),
        ' ' => "<Space>".to_string(),
        _ => c.to_string(),
    }
}

/// Map a crossterm mouse event to `(button, action, modifier)` for `nvim_input_mouse`. The
/// caller supplies grid/row/col from the pane rect. Returns `None` for events nvim doesn't take
/// (e.g. moves without a button). Consumed by module H (editor mouse → nvim).
#[allow(dead_code)]
pub fn to_nvim_mouse(ev: &MouseEvent) -> Option<(&'static str, &'static str, String)> {
    let modifier = mouse_modifier(ev.modifiers);
    let (button, action) = match ev.kind {
        MouseEventKind::Down(b) => (mouse_button(b)?, "press"),
        MouseEventKind::Up(b) => (mouse_button(b)?, "release"),
        MouseEventKind::Drag(b) => (mouse_button(b)?, "drag"),
        MouseEventKind::ScrollUp => ("wheel", "up"),
        MouseEventKind::ScrollDown => ("wheel", "down"),
        MouseEventKind::ScrollLeft => ("wheel", "left"),
        MouseEventKind::ScrollRight => ("wheel", "right"),
        MouseEventKind::Moved => return None,
    };
    Some((button, action, modifier))
}

#[allow(dead_code)] // only reached via to_nvim_mouse (module H)
fn mouse_button(b: MouseButton) -> Option<&'static str> {
    match b {
        MouseButton::Left => Some("left"),
        MouseButton::Right => Some("right"),
        MouseButton::Middle => Some("middle"),
    }
}

#[allow(dead_code)] // only reached via to_nvim_mouse (module H)
fn mouse_modifier(mods: KeyModifiers) -> String {
    let mut s = String::new();
    if mods.contains(KeyModifiers::CONTROL) {
        s.push('C');
    }
    if mods.contains(KeyModifiers::SHIFT) {
        s.push('S');
    }
    if mods.contains(KeyModifiers::ALT) {
        s.push('A');
    }
    s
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
            to_nvim_keys(&k(KeyCode::Char('a'), KeyModifiers::NONE)),
            Some("a".to_string())
        );
    }

    #[test]
    fn uppercase_char_is_literal() {
        // Shift is encoded by the uppercase char itself, no `<S-...>` wrapper.
        assert_eq!(
            to_nvim_keys(&k(KeyCode::Char('A'), KeyModifiers::SHIFT)),
            Some("A".to_string())
        );
    }

    #[test]
    fn ctrl_and_alt() {
        assert_eq!(
            to_nvim_keys(&k(KeyCode::Char('a'), KeyModifiers::CONTROL)),
            Some("<C-a>".to_string())
        );
        assert_eq!(
            to_nvim_keys(&k(KeyCode::Char('x'), KeyModifiers::ALT)),
            Some("<A-x>".to_string())
        );
    }

    #[test]
    fn specials() {
        assert_eq!(
            to_nvim_keys(&k(KeyCode::Enter, KeyModifiers::NONE)),
            Some("<CR>".to_string())
        );
        assert_eq!(
            to_nvim_keys(&k(KeyCode::Up, KeyModifiers::CONTROL)),
            Some("<C-Up>".to_string())
        );
        assert_eq!(
            to_nvim_keys(&k(KeyCode::F(1), KeyModifiers::NONE)),
            Some("<F1>".to_string())
        );
    }

    #[test]
    fn escaped_chars() {
        assert_eq!(
            to_nvim_keys(&k(KeyCode::Char('<'), KeyModifiers::NONE)),
            Some("<lt>".to_string())
        );
        assert_eq!(
            to_nvim_keys(&k(KeyCode::Char('\\'), KeyModifiers::NONE)),
            Some("<Bslash>".to_string())
        );
    }
}
