//! Dark+/Light+ palettes (`docs/DESIGN.md` §4.5) and the vt100→ratatui style conversion shared
//! by the integrated terminal (module A) and the editor's own highlight table (module B).
//!
//! Background auto-detection (§4.5): at startup `detect_mode` queries the terminal's background
//! via OSC 11 (`terminal-light`), falling back to `COLORFGBG` then Dark, unless `theme.mode`
//! forces a fixed palette.

use ratatui::style::{Color, Modifier, Style};

/// How the active theme was/should be chosen. Mirrors `settings.toml`'s `theme.mode`
/// (`"auto" | "dark" | "light"`, §4.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Auto,
    Dark,
    Light,
}

/// Resolve the configured `theme.mode` into a concrete Dark/Light choice (§4.5).
///
/// `Dark`/`Light` are honored verbatim (manual override wins, and skips the terminal query
/// entirely). `Auto` runs the detection ladder: OSC 11 luma via `terminal-light` (short
/// timeout — plenty of terminals/multiplexers never answer) → `COLORFGBG` → Dark.
///
/// Must be called *before* raw mode / the alternate screen are entered: `terminal-light` does
/// its own transient raw-mode round-trip on the real tty, which would fight scrivo's once the
/// `TerminalGuard` is up (§7.1 orders this ahead of terminal setup).
pub fn detect_mode(configured: ThemeMode) -> ThemeMode {
    match configured {
        ThemeMode::Dark => ThemeMode::Dark,
        ThemeMode::Light => ThemeMode::Light,
        ThemeMode::Auto => detect_auto(),
    }
}

fn detect_auto() -> ThemeMode {
    // `terminal_light::luma` runs an OSC 11 query with an internal ~100ms timeout (matching
    // §4.5's "短いタイムアウト（〜100ms）") and already consults `COLORFGBG` as its own env
    // fallback. 0.6 is the crate's recommended dark/light pivot.
    match terminal_light::luma() {
        Ok(luma) if luma > 0.6 => ThemeMode::Light,
        Ok(_) => ThemeMode::Dark,
        // Belt-and-suspenders: re-check COLORFGBG ourselves (§4.5's fallback ladder) in case
        // the query failed for a reason unrelated to the env var.
        Err(_) => colorfgbg_mode().unwrap_or(ThemeMode::Dark),
    }
}

/// `COLORFGBG` fallback (§4.5): set by rxvt/konsole/etc. as `"<fg>;<bg>"` (sometimes
/// `"<fg>;<default>;<bg>"`). A background index of 0–6 or 8 is dark; 7 or 9–15 is light.
fn colorfgbg_mode() -> Option<ThemeMode> {
    let raw = std::env::var("COLORFGBG").ok()?;
    let bg = raw.split(';').next_back()?.trim();
    let bg: u8 = bg.parse().ok()?;
    Some(match bg {
        0..=6 | 8 => ThemeMode::Dark,
        _ => ThemeMode::Light,
    })
}

/// The subset of VSCode Dark+/Light+ colors the workbench chrome (borders, tabs, status bar,
/// ...) draws with. Editor text itself is colored by nvim's own highlight groups (§8.3), not
/// this struct.
#[derive(Debug, Clone)]
pub struct Theme {
    pub mode: ThemeMode,
    pub bg: Color,
    pub fg: Color,
    pub border: Color,
    pub border_focused: Color,
    pub accent: Color,
    pub status_bar_bg: Color,
    pub status_bar_fg: Color,
    /// Selection/active-item highlight; consumed once views render real selected rows.
    #[allow(dead_code)]
    pub selection_bg: Color,
    pub dim_fg: Color,
}

impl Theme {
    /// Build the palette for a resolved (never `Auto`) mode. Callers pass the output of
    /// [`detect_mode`].
    pub fn from_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Theme::light(),
            // `Auto` should have been resolved by `detect_mode` already; treat it as Dark
            // rather than panicking if a caller forgets.
            ThemeMode::Dark | ThemeMode::Auto => Theme::dark(),
        }
    }

    /// VSCode Dark+-ish palette.
    pub fn dark() -> Self {
        Theme {
            mode: ThemeMode::Dark,
            bg: Color::Rgb(0x1e, 0x1e, 0x1e),
            fg: Color::Rgb(0xd4, 0xd4, 0xd4),
            border: Color::Rgb(0x3c, 0x3c, 0x3c),
            border_focused: Color::Rgb(0x00, 0x7a, 0xcc),
            accent: Color::Rgb(0x00, 0x7a, 0xcc),
            status_bar_bg: Color::Rgb(0x00, 0x7a, 0xcc),
            status_bar_fg: Color::Rgb(0xff, 0xff, 0xff),
            selection_bg: Color::Rgb(0x26, 0x4f, 0x78),
            dim_fg: Color::Rgb(0x85, 0x85, 0x85),
        }
    }

    /// VSCode Light+-ish palette. Placeholder identical in shape to `dark()`; module I is
    /// responsible for tuning the actual swatch (§4.5, §10 row I).
    pub fn light() -> Self {
        Theme {
            mode: ThemeMode::Light,
            bg: Color::Rgb(0xff, 0xff, 0xff),
            fg: Color::Rgb(0x00, 0x00, 0x00),
            border: Color::Rgb(0xd4, 0xd4, 0xd4),
            border_focused: Color::Rgb(0x00, 0x5f, 0xb8),
            accent: Color::Rgb(0x00, 0x5f, 0xb8),
            status_bar_bg: Color::Rgb(0x00, 0x5f, 0xb8),
            status_bar_fg: Color::Rgb(0xff, 0xff, 0xff),
            selection_bg: Color::Rgb(0xad, 0xd6, 0xff),
            dim_fg: Color::Rgb(0x6e, 0x6e, 0x6e),
        }
    }

    pub fn border_style(&self, focused: bool) -> Style {
        Style::default().fg(if focused {
            self.border_focused
        } else {
            self.border
        })
    }

    /// Value for nvim's `background` option (§8.2 step 4, §4.5): keeps the embedded editor's
    /// dark/light in sync with scrivo's chrome. Consumed by module B at attach time.
    #[allow(dead_code)]
    pub fn nvim_background(&self) -> &'static str {
        match self.mode {
            ThemeMode::Light => "light",
            _ => "dark",
        }
    }
}

/// Convert a vt100 cell's color into a ratatui color. Used only by the integrated terminal
/// (`terminal/*.rs`, module A) — the editor never sees `vt100` types (§8 uses ext UI grids
/// instead).
#[allow(dead_code)]
pub fn vt100_color(c: vt100::Color) -> Color {
    match c {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(i) => Color::Indexed(i),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

/// Convert a single vt100 screen cell into a ratatui `Style` (colors + bold/italic/underline).
#[allow(dead_code)]
pub fn vt100_cell_style(cell: &vt100::Cell) -> Style {
    let mut style = Style::default()
        .fg(vt100_color(cell.fgcolor()))
        .bg(vt100_color(cell.bgcolor()));

    let mut modifiers = Modifier::empty();
    if cell.bold() {
        modifiers |= Modifier::BOLD;
    }
    if cell.italic() {
        modifiers |= Modifier::ITALIC;
    }
    if cell.underline() {
        modifiers |= Modifier::UNDERLINED;
    }
    if cell.inverse() {
        modifiers |= Modifier::REVERSED;
    }
    style = style.add_modifier(modifiers);
    style
}
