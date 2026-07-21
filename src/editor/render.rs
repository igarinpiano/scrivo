//! Render an ext UI grid into a ratatui rect (`docs/DESIGN.md` §8.3): resolve each cell's
//! highlight to a `Style` (nvim's own rgb colors, falling back to the scrivo `Theme`), blit the
//! text respecting double-width cells, and draw the block/beam cursor for the focused grid.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, Borders, Clear, Widget};

use crate::editor::grid::{GridId, GridModel, HlAttr, Rgb};
use crate::editor::nvim::NvimHandle;
use crate::theme::Theme;

/// Render the editor's primary (cursor) grid into `area`. Returns `false` if there's nothing to
/// draw yet (nvim still starting up), so the caller can show a placeholder.
pub fn render_editor(handle: &NvimHandle, area: Rect, buf: &mut Buffer, theme: &Theme) -> bool {
    let grids = handle.grids();
    let Ok(model) = grids.lock() else {
        return false;
    };
    let Some(grid_id) = nonzero(model.cursor_grid) else {
        return false;
    };
    if model.grid(grid_id).is_none() {
        return false;
    }
    render_grid(&model, grid_id, area, buf, theme, true);
    render_floats(&model, area, buf, theme);
    true
}

fn nonzero(g: GridId) -> Option<GridId> {
    if g == 0 { None } else { Some(g) }
}

/// Blit one grid into `area`. When `draw_cursor` and this grid holds the cursor, the cursor
/// cell is highlighted.
pub fn render_grid(
    model: &GridModel,
    grid_id: GridId,
    area: Rect,
    buf: &mut Buffer,
    theme: &Theme,
    draw_cursor: bool,
) {
    let Some(grid) = model.grid(grid_id) else {
        return;
    };
    let rows = area.height.min(grid.height);
    let cols = area.width.min(grid.width);

    for row in 0..rows {
        for col in 0..cols {
            let Some(cell) = grid.cell(row, col) else {
                continue;
            };
            if cell.text.is_empty() {
                continue; // second half of a double-width char
            }
            let Some(buf_cell) = buf.cell_mut((area.x + col, area.y + row)) else {
                continue;
            };
            buf_cell.set_symbol(&cell.text);
            buf_cell.set_style(cell_style(model, cell.hl, theme));
        }
    }

    if draw_cursor
        && model.cursor_grid == grid_id
        && model.cursor_row < rows
        && model.cursor_col < cols
        && let Some(cur) = buf.cell_mut((area.x + model.cursor_col, area.y + model.cursor_row))
    {
        cur.modifier.insert(Modifier::REVERSED);
    }
}

/// Draw floating windows (completion menu, hover, telescope) as overlays anchored within
/// `area`. Positions are taken relative to the anchor; a bordered block frames each float.
fn render_floats(model: &GridModel, area: Rect, buf: &mut Buffer, theme: &Theme) {
    // Paint in deterministic (creation-order) grid id order: `float_grids()` iterates a
    // `HashMap`, whose order is arbitrary, which would otherwise make z-order for overlapping
    // floats non-deterministic across runs.
    let mut floats: Vec<_> = model.float_grids().collect();
    floats.sort_by_key(|(grid_id, _)| *grid_id);
    for (grid_id, info) in floats {
        if model.is_hidden(grid_id) {
            continue;
        }
        let Some(grid) = model.grid(grid_id) else {
            continue;
        };
        // Clamp the float so it stays inside the editor area.
        let fx = area.x + (info.col.max(0.0) as u16).min(area.width.saturating_sub(1));
        let fy = area.y + (info.row.max(0.0) as u16).min(area.height.saturating_sub(1));
        let fw = (grid.width + 2).min(area.width.saturating_sub(fx - area.x));
        let fh = (grid.height + 2).min(area.height.saturating_sub(fy - area.y));
        if fw < 2 || fh < 2 {
            continue;
        }
        let frect = Rect::new(fx, fy, fw, fh);
        Clear.render(frect, buf);
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(theme.border_focused));
        let inner = block.inner(frect);
        block.render(frect, buf);
        render_grid(model, grid_id, inner, buf, theme, false);
    }
}

/// Resolve a highlight id to a ratatui `Style`, using nvim's rgb colors with the scrivo theme as
/// the fallback for unset fg/bg.
fn cell_style(model: &GridModel, hl_id: u64, theme: &Theme) -> Style {
    let attr = model.hl_attr(hl_id);
    let default = HlAttr::default();
    let attr = attr.unwrap_or(&default);

    let mut fg = attr.fg.or(model.default_fg);
    let mut bg = attr.bg.or(model.default_bg);
    if attr.reverse {
        std::mem::swap(&mut fg, &mut bg);
    }

    let style = Style::default()
        .fg(fg.map(to_color).unwrap_or(theme.fg))
        .bg(bg.map(to_color).unwrap_or(theme.bg));

    let mut modifiers = Modifier::empty();
    if attr.bold {
        modifiers |= Modifier::BOLD;
    }
    if attr.italic {
        modifiers |= Modifier::ITALIC;
    }
    if attr.underline || attr.undercurl {
        modifiers |= Modifier::UNDERLINED;
    }
    if attr.strikethrough {
        modifiers |= Modifier::CROSSED_OUT;
    }
    style.add_modifier(modifiers)
}

fn to_color((r, g, b): Rgb) -> Color {
    Color::Rgb(r, g, b)
}
