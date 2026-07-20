//! `settings.toml` loading/saving (`docs/DESIGN.md` §1.3, §6.8). Phase 0 ships the type and a
//! working load/save round-trip; module I (theme/keymap/config) adds the remaining settings as
//! other modules need them (each field lands with the module that reads it).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::theme::ThemeMode;

/// `[theme]` table.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub mode: ThemeMode,
}

/// `[extensions]` table (§6.8): one flag per optional built-in feature, all defaulting to
/// enabled. This is the single source of truth `Ctx` reads to decide whether to draw a given
/// Activity Bar icon / Side Bar section (§6.8's principle).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtensionsConfig {
    /// GitLens-equivalent panels (§16).
    pub git_lens: bool,
    /// Inline diagnostics via `vim.diagnostic` virtual_text (§17.1).
    pub error_lens: bool,
    /// TODO/FIXME panel (§17.2).
    pub todo_tree: bool,
    /// Line bookmarks (§17.3).
    pub bookmarks: bool,
    /// dirlens-backed Project Insights panel (§17.4). Hidden regardless of this flag when
    /// `dirlens` itself isn't installed.
    pub project_insights: bool,
}

impl Default for ExtensionsConfig {
    fn default() -> Self {
        ExtensionsConfig {
            git_lens: true,
            error_lens: true,
            todo_tree: true,
            bookmarks: true,
            project_insights: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: ThemeConfig,
    pub extensions: ExtensionsConfig,
}

impl Config {
    /// `${XDG_CONFIG_HOME:-~/.config}/scrivo/` (§1.3), resolved by hand rather than via
    /// `dirs::config_dir()` — that call follows the platform convention (e.g. `~/Library/
    /// Application Support` on macOS) instead of the XDG path every other terminal tool in
    /// scrivo's ecosystem (nvim, git, ripgrep, starship, ...) uses on all platforms. See
    /// `docs/DECISIONS.md`.
    pub fn config_dir() -> PathBuf {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(xdg).join("scrivo");
        }
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".config")
            .join("scrivo")
    }

    pub fn settings_path() -> PathBuf {
        Self::config_dir().join("settings.toml")
    }

    /// Load `settings.toml`, writing out defaults on first run. A malformed file is reported
    /// rather than silently discarded — unlike e.g. bookmarks (§13), losing a user's settings
    /// edits without a word would be surprising.
    pub fn load() -> anyhow::Result<Self> {
        let path = Self::settings_path();
        if !path.exists() {
            let cfg = Config::default();
            cfg.save()?;
            return Ok(cfg);
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|e| anyhow::anyhow!("reading {}: {e}", path.display()))?;
        let cfg: Config = toml::from_str(&text)
            .map_err(|e| anyhow::anyhow!("parsing {}: {e}", path.display()))?;
        Ok(cfg)
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::settings_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string_pretty(self)?;
        std::fs::write(&path, text)?;
        Ok(())
    }
}
