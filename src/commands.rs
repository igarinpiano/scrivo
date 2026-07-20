//! Central command registry (`docs/DESIGN.md` §6.6). Commands are looked up by id from both
//! the keymap and the command palette (module D), so they must be registered in one place
//! rather than scattered across modules.

/// VSCode-style dotted id, e.g. `"workbench.action.quit"`.
pub type CommandId = &'static str;

/// `title`/`category` aren't read yet — they exist for the command palette (module D) to
/// display, and Phase 0 only ever registers/runs a command by id.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Command {
    pub id: CommandId,
    pub title: String,
    pub category: String,
}

/// `id -> Command`. Execution itself is *not* done here: resolving a key or a palette pick
/// produces `Msg::RunCommand(id)`, and `App::update` is the only place that interprets ids
/// (§6.6 — "commands are centralized").
#[derive(Debug, Default)]
pub struct CommandRegistry {
    commands: Vec<Command>,
}

impl CommandRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a command. Panics on duplicate ids in debug builds — a collision means two
    /// modules picked the same id, which should be caught during development, not at runtime
    /// in front of a user.
    pub fn register(&mut self, cmd: Command) {
        debug_assert!(
            self.commands.iter().all(|c| c.id != cmd.id),
            "duplicate command id registered: {}",
            cmd.id
        );
        self.commands.push(cmd);
    }

    /// All registered commands, in registration order. The command palette (module D) is the
    /// primary consumer, via `nucleo` fuzzy filtering.
    #[allow(dead_code)]
    pub fn all(&self) -> impl Iterator<Item = &Command> {
        self.commands.iter()
    }

    #[allow(dead_code)]
    pub fn get(&self, id: CommandId) -> Option<&Command> {
        self.commands.iter().find(|c| c.id == id)
    }
}
