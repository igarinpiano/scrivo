//! Quick open item source (`docs/DESIGN.md` §1.1, §10 module D): workspace files (`.gitignore`-
//! aware, via `ignore`), labeled by their path relative to the root, activating
//! `OpenFile(absolute)`.

use std::path::Path;

use ignore::WalkBuilder;

use crate::palette::{PaletteAction, PaletteItem};

/// Cap the file list so a huge monorepo can't make opening quick-open slow; well past what a
/// user scrolls, and fuzzy filtering still narrows it fast.
const MAX_FILES: usize = 20_000;

pub fn file_items(root: &Path) -> Vec<PaletteItem> {
    let mut items = Vec::new();
    let walker = WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .git_global(false)
        .parents(false)
        .build();
    for entry in walker.flatten() {
        if items.len() >= MAX_FILES {
            break;
        }
        if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        let path = entry.path();
        if path.components().any(|c| c.as_os_str() == ".git") {
            continue;
        }
        let label = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned();
        items.push(PaletteItem {
            label,
            action: PaletteAction::OpenFile(path.to_path_buf()),
        });
    }
    items
}
