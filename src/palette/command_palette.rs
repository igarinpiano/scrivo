//! Command palette item source (`docs/DESIGN.md` §6.6, §10 module D): every registered command,
//! labeled `Category: Title`, activating `RunCommand(id)`.

use crate::commands::CommandRegistry;
use crate::palette::{PaletteAction, PaletteItem};

pub fn command_items(registry: &CommandRegistry) -> Vec<PaletteItem> {
    registry
        .all()
        .map(|cmd| PaletteItem {
            label: format!("{}: {}", cmd.category, cmd.title),
            action: PaletteAction::RunCommand(cmd.id),
        })
        .collect()
}
