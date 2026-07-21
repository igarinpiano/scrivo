//! Key → command resolution (`docs/DESIGN.md` §6.6, §9). `default_keymap` installs the full §9
//! binding table; `resolve` maps a key press (in a given `when` context) to a command id.
//!
//! Terminals disagree on how they report `Ctrl+Shift+<letter>` (some send `Char('P')+CTRL`,
//! some `Char('p')+CTRL+SHIFT`, some `Char('P')+CTRL+SHIFT`), so both sides of a comparison are
//! run through [`normalize`] first: letters are lowercased and an uppercase letter contributes
//! an implied `SHIFT`. `KeyEvent::kind`/`state` are ignored (see `App::handle_key`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::commands::{CommandId, ids};

/// The `when` context a key was pressed in, used to disambiguate bindings that only apply in
/// certain focus states (§7.3's routing priority: overlay > global > focused component).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WhenCtx {
    /// Matches regardless of focus — global workbench shortcuts (§9).
    Global,
    Editor,
    Terminal,
    Overlay,
    /// Tree/list-driven Side Bar views (Explorer, Search results, ...).
    List,
}

/// Normalize a key into a terminal-independent `(code, modifiers)` for matching (see module
/// docs). Symbols keep their `SHIFT` as reported; only ASCII letters get the case→shift
/// treatment, because that's where the cross-terminal disagreement actually bites.
fn normalize(code: KeyCode, modifiers: KeyModifiers) -> (KeyCode, KeyModifiers) {
    match code {
        KeyCode::Char(c) if c.is_ascii_uppercase() => (
            KeyCode::Char(c.to_ascii_lowercase()),
            modifiers | KeyModifiers::SHIFT,
        ),
        KeyCode::Char(c) if c.is_ascii_lowercase() => (KeyCode::Char(c), modifiers),
        other => (other, modifiers),
    }
}

#[derive(Debug, Default)]
pub struct Keymap {
    bindings: Vec<(KeyCode, KeyModifiers, WhenCtx, CommandId)>,
}

impl Keymap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bind(&mut self, code: KeyCode, modifiers: KeyModifiers, when: WhenCtx, cmd: CommandId) {
        let (code, modifiers) = normalize(code, modifiers);
        self.bindings.push((code, modifiers, when, cmd));
    }

    /// Resolve a key press to a command id. `Global` bindings match under any `when`; other
    /// bindings only match their own context. First match wins, so more specific (non-`Global`)
    /// bindings should be registered before `Global` ones when they'd otherwise collide.
    pub fn resolve(&self, key: &KeyEvent, when: WhenCtx) -> Option<CommandId> {
        let (code, modifiers) = normalize(key.code, key.modifiers);
        self.bindings
            .iter()
            .find(|(c, m, w, _)| {
                *c == code && *m == modifiers && (*w == when || *w == WhenCtx::Global)
            })
            .map(|(_, _, _, id)| *id)
    }
}

/// The default §9 binding table. `when` is `Global` for workbench shortcuts that scrivo "steals"
/// even from the editor (the ✔ column in §9's table), `Overlay` for the overlay-only `Esc`.
pub fn default_keymap() -> Keymap {
    use KeyCode::*;
    let ctrl = KeyModifiers::CONTROL;
    let ctrl_shift = KeyModifiers::CONTROL | KeyModifiers::SHIFT;

    let mut km = Keymap::new();
    let mut g = |code, mods, id| km.bind(code, mods, WhenCtx::Global, id);

    // Overlays / palettes.
    g(Char('p'), ctrl_shift, ids::COMMAND_PALETTE);
    g(F(1), KeyModifiers::NONE, ids::COMMAND_PALETTE);
    g(Char('p'), ctrl, ids::QUICK_OPEN);

    // Layout toggles.
    g(Char('b'), ctrl, ids::TOGGLE_SIDEBAR);
    g(Char('j'), ctrl, ids::TOGGLE_PANEL);
    g(Char('`'), ctrl, ids::TOGGLE_TERMINAL);
    g(Char('`'), ctrl_shift, ids::TERMINAL_NEW);
    g(PageDown, ctrl_shift, ids::TERMINAL_FOCUS_NEXT);
    g(PageUp, ctrl_shift, ids::TERMINAL_FOCUS_PREVIOUS);

    // Side Bar views.
    g(Char('e'), ctrl_shift, ids::VIEW_EXPLORER);
    g(Char('f'), ctrl_shift, ids::VIEW_SEARCH);
    g(Char('g'), ctrl_shift, ids::VIEW_SCM);

    // Editor group / tabs / splits.
    g(Char('\\'), ctrl, ids::SPLIT_EDITOR);
    g(Char('w'), ctrl, ids::CLOSE_TAB);
    g(PageUp, ctrl, ids::PREV_TAB);
    g(PageDown, ctrl, ids::NEXT_TAB);
    g(Char('1'), ctrl, ids::FOCUS_GROUP_1);
    g(Char('2'), ctrl, ids::FOCUS_GROUP_2);
    g(Char('3'), ctrl, ids::FOCUS_GROUP_3);
    g(Char('0'), ctrl, ids::FOCUS_SIDEBAR);

    // Files.
    g(Char('s'), ctrl, ids::SAVE);

    // Lifecycle.
    g(Char('q'), ctrl, ids::QUIT);

    // Overlay-only: Esc closes whatever overlay is open (§9: "開いている時のみ").
    km.bind(
        Esc,
        KeyModifiers::NONE,
        WhenCtx::Overlay,
        ids::CLOSE_OVERLAY,
    );

    km
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    #[test]
    fn ctrl_q_resolves_to_quit_from_editor() {
        let km = default_keymap();
        let resolved = km.resolve(
            &key(KeyCode::Char('q'), KeyModifiers::CONTROL),
            WhenCtx::Editor,
        );
        assert_eq!(resolved, Some(ids::QUIT));
    }

    #[test]
    fn ctrl_shift_p_normalizes_across_terminal_reportings() {
        let km = default_keymap();
        // Terminal A: uppercase char, ctrl only.
        let a = km.resolve(
            &key(KeyCode::Char('P'), KeyModifiers::CONTROL),
            WhenCtx::Editor,
        );
        // Terminal B: lowercase char, ctrl+shift.
        let b = km.resolve(
            &key(
                KeyCode::Char('p'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            ),
            WhenCtx::Editor,
        );
        assert_eq!(a, Some(ids::COMMAND_PALETTE));
        assert_eq!(b, Some(ids::COMMAND_PALETTE));
    }

    #[test]
    fn ctrl_p_and_ctrl_shift_p_are_distinct() {
        let km = default_keymap();
        let quick = km.resolve(
            &key(KeyCode::Char('p'), KeyModifiers::CONTROL),
            WhenCtx::Editor,
        );
        assert_eq!(quick, Some(ids::QUICK_OPEN));
    }

    #[test]
    fn esc_only_resolves_in_overlay_context() {
        let km = default_keymap();
        assert_eq!(
            km.resolve(&key(KeyCode::Esc, KeyModifiers::NONE), WhenCtx::Overlay),
            Some(ids::CLOSE_OVERLAY)
        );
        assert_eq!(
            km.resolve(&key(KeyCode::Esc, KeyModifiers::NONE), WhenCtx::Editor),
            None
        );
    }
}
