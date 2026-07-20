//! Dark+/Light+ palettes (`docs/DESIGN.md` §4.5) and the vt100→ratatui style conversion shared
//! by the integrated terminal (module A) and the editor's own highlight table (module B).
//!
//! Phase 0 only ships `Theme::dark()` with the handful of colors the placeholder workbench
//! needs. `Theme::light()` and the OSC 11 background auto-detection are filled in by module I
//! (`docs/DESIGN.md` §10, row I).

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

/// The subset of VSCode Dark+/Light+ colors the workbench chrome (borders, tabs, status bar,
/// ...) draws with. Editor text itself is colored by nvim's own highlight groups (§8.3), not
/// this struct.
///
/// `mode`/`accent`/`selection_bg` aren't read by Phase 0's placeholder chrome yet — `mode` is
/// for module I's OSC 11 auto-detect comparison, `accent`/`selection_bg` for real selection/
/// highlight rendering once actual content exists.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Theme {
    pub mode: ThemeMode,
    pub bg: Color,
    pub fg: Color,
    pub border: Color,
    pub border_focused: Color,
    pub accent: Color,
    pub status_bar_bg: Color,
    pub status_bar_fg: Color,
    pub selection_bg: Color,
    pub dim_fg: Color,
}

impl Theme {
    /// VSCode Dark+-ish palette. Good enough for Phase 0's placeholder chrome; module I
    /// reconciles the exact swatch against real Dark+ values.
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
