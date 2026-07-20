//! Key → command resolution (`docs/DESIGN.md` §6.6, §9). Phase 0 wires just enough to resolve
//! `Ctrl+Q`; module I fills in the full §9 binding table.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::commands::CommandId;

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

#[derive(Debug, Default)]
pub struct Keymap {
    bindings: Vec<(KeyCode, KeyModifiers, WhenCtx, CommandId)>,
}

impl Keymap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bind(&mut self, code: KeyCode, modifiers: KeyModifiers, when: WhenCtx, cmd: CommandId) {
        self.bindings.push((code, modifiers, when, cmd));
    }

    /// Resolve a key press to a command id. Only `code`/`modifiers` participate in matching —
    /// `KeyEvent::kind`/`state` (repeat vs. release, keypad, ...) are deliberately ignored so a
    /// binding behaves the same whether or not the terminal reports the Kitty keyboard
    /// protocol's extra detail. `Global` bindings match under any `when`; other bindings only
    /// match their own context.
    pub fn resolve(&self, key: &KeyEvent, when: WhenCtx) -> Option<CommandId> {
        self.bindings
            .iter()
            .find(|(code, modifiers, w, _)| {
                *code == key.code
                    && *modifiers == key.modifiers
                    && (*w == when || *w == WhenCtx::Global)
            })
            .map(|(_, _, _, id)| *id)
    }
}
