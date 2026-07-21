//! ext UI grid state model (`docs/DESIGN.md` §8.3): applies the `redraw` event batch to a set
//! of per-grid cell arrays, a highlight table, and the window↔grid mapping. Rendered by
//! `editor/render.rs`.
//!
//! Updated on the nvim-rs io task (inside the Handler) and read on the main task at draw time,
//! so the whole model lives behind an `Arc<Mutex<..>>` owned by `NvimHandle` (the Neovide/gnvim
//! pattern; §3.4 permits the mutex for this reader/renderer sharing).

use std::collections::HashMap;

use rmpv::Value;

pub type GridId = i64;
pub type WinId = i64;

pub type Rgb = (u8, u8, u8);

/// A resolved highlight definition from `hl_attr_define` (rgb attributes).
#[derive(Debug, Clone, Default)]
pub struct HlAttr {
    pub fg: Option<Rgb>,
    pub bg: Option<Rgb>,
    pub sp: Option<Rgb>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub undercurl: bool,
    pub strikethrough: bool,
    pub reverse: bool,
}

#[derive(Debug, Clone, Default)]
pub struct GridCell {
    /// The cell's text. Empty string marks the second half of a double-width char (skip it).
    pub text: String,
    pub hl: u64,
}

#[derive(Debug, Clone)]
pub struct Grid {
    pub width: u16,
    pub height: u16,
    cells: Vec<GridCell>,
}

impl Grid {
    fn new(width: u16, height: u16) -> Self {
        Grid {
            width,
            height,
            cells: vec![GridCell::default(); width as usize * height as usize],
        }
    }

    fn idx(&self, row: u16, col: u16) -> usize {
        row as usize * self.width as usize + col as usize
    }

    pub fn cell(&self, row: u16, col: u16) -> Option<&GridCell> {
        if row < self.height && col < self.width {
            self.cells.get(self.idx(row, col))
        } else {
            None
        }
    }

    fn resize(&mut self, width: u16, height: u16) {
        let mut new = vec![GridCell::default(); width as usize * height as usize];
        // Preserve the overlapping top-left region so a resize doesn't blank the screen.
        for row in 0..height.min(self.height) {
            for col in 0..width.min(self.width) {
                new[row as usize * width as usize + col as usize] =
                    self.cells[self.idx(row, col)].clone();
            }
        }
        self.cells = new;
        self.width = width;
        self.height = height;
    }

    fn clear(&mut self) {
        for c in &mut self.cells {
            *c = GridCell::default();
        }
    }

    /// Vertical scroll of a region (`grid_scroll`): move rows within [top,bot)×[left,right) by
    /// `rows` (positive = up).
    fn scroll(&mut self, top: u16, bot: u16, left: u16, right: u16, rows: i64) {
        if rows == 0 {
            return;
        }
        let top = top.min(self.height);
        let bot = bot.min(self.height);
        let width = self.width;
        let copy_row = |cells: &mut Vec<GridCell>, from: u16, to: u16| {
            for col in left..right.min(width) {
                let src = from as usize * width as usize + col as usize;
                let dst = to as usize * width as usize + col as usize;
                cells[dst] = cells[src].clone();
            }
        };
        if rows > 0 {
            let rows = rows as u16;
            let mut r = top;
            while r + rows < bot {
                copy_row(&mut self.cells, r + rows, r);
                r += 1;
            }
        } else {
            let rows = (-rows) as u16;
            if bot >= 1 {
                let mut r = bot - 1;
                while r >= top + rows {
                    copy_row(&mut self.cells, r - rows, r);
                    if r == 0 {
                        break;
                    }
                    r -= 1;
                }
            }
        }
    }
}

/// Position of a floating window (completion/hover/telescope) relative to an anchor grid
/// (`win_float_pos`, §8.3). scrivo overlays these itself. `anchor_grid`/`anchor` are consumed by
/// module H to place a float against the right pane; the single-window renderer positions
/// against the editor area directly.
#[derive(Debug, Clone)]
pub struct FloatInfo {
    #[allow(dead_code)]
    pub anchor_grid: GridId,
    #[allow(dead_code)]
    pub anchor: String,
    pub row: f64,
    pub col: f64,
}

#[derive(Debug, Default)]
pub struct GridModel {
    grids: HashMap<GridId, Grid>,
    hl: HashMap<u64, HlAttr>,
    pub default_fg: Option<Rgb>,
    pub default_bg: Option<Rgb>,
    pub default_sp: Option<Rgb>,
    win_grid: HashMap<WinId, GridId>,
    grid_win: HashMap<GridId, WinId>,
    floats: HashMap<GridId, FloatInfo>,
    hidden: HashMap<GridId, bool>,
    pub cursor_grid: GridId,
    pub cursor_row: u16,
    pub cursor_col: u16,
}

impl GridModel {
    pub fn grid(&self, id: GridId) -> Option<&Grid> {
        self.grids.get(&id)
    }

    /// Test helper: does any grid contain `needle` in its (row-joined) text?
    #[cfg(test)]
    pub fn contains_text(&self, needle: &str) -> bool {
        self.grids.values().any(|g| {
            let joined: String = g.cells.iter().map(|c| c.text.as_str()).collect();
            joined.contains(needle)
        })
    }

    pub fn hl_attr(&self, id: u64) -> Option<&HlAttr> {
        self.hl.get(&id)
    }

    #[allow(dead_code)] // module H resolves per-pane grids by window id
    pub fn grid_for_win(&self, win: WinId) -> Option<GridId> {
        self.win_grid.get(&win).copied()
    }

    pub fn is_hidden(&self, grid: GridId) -> bool {
        self.hidden.get(&grid).copied().unwrap_or(false)
    }

    #[allow(dead_code)] // module H queries a specific float by grid
    pub fn float(&self, grid: GridId) -> Option<&FloatInfo> {
        self.floats.get(&grid)
    }

    /// The grids currently backing floating windows (completion/hover), for overlay drawing.
    pub fn float_grids(&self) -> impl Iterator<Item = (GridId, &FloatInfo)> {
        self.floats.iter().map(|(g, f)| (*g, f))
    }

    /// Apply one `redraw` batch (`docs/DESIGN.md` §8.3). Each element is `[name, inst1, inst2,
    /// ...]` where each `instN` is one call's parameters. Unknown events are ignored.
    pub fn apply_redraw(&mut self, batch: &[Value]) {
        for entry in batch {
            let Some(arr) = entry.as_array() else {
                continue;
            };
            let Some(name) = arr.first().and_then(Value::as_str) else {
                continue;
            };
            for inst in &arr[1..] {
                let Some(params) = inst.as_array() else {
                    continue;
                };
                self.apply_event(name, params);
            }
        }
    }

    fn apply_event(&mut self, name: &str, p: &[Value]) {
        match name {
            "grid_resize" => {
                if let (Some(g), Some(w), Some(h)) = (int(p, 0), int(p, 1), int(p, 2)) {
                    let grid = self
                        .grids
                        .entry(g)
                        .or_insert_with(|| Grid::new(w as u16, h as u16));
                    grid.resize(w as u16, h as u16);
                }
            }
            "grid_clear" => {
                if let Some(g) = int(p, 0)
                    && let Some(grid) = self.grids.get_mut(&g)
                {
                    grid.clear();
                }
            }
            "grid_destroy" => {
                if let Some(g) = int(p, 0) {
                    self.grids.remove(&g);
                    if let Some(win) = self.grid_win.remove(&g) {
                        self.win_grid.remove(&win);
                    }
                    self.floats.remove(&g);
                    self.hidden.remove(&g);
                }
            }
            "grid_cursor_goto" => {
                if let (Some(g), Some(r), Some(c)) = (int(p, 0), int(p, 1), int(p, 2)) {
                    self.cursor_grid = g;
                    self.cursor_row = r as u16;
                    self.cursor_col = c as u16;
                }
            }
            "grid_scroll" => self.apply_scroll(p),
            "grid_line" => self.apply_grid_line(p),
            "hl_attr_define" => self.apply_hl_attr_define(p),
            "default_colors_set" => {
                self.default_fg = rgb(int(p, 0));
                self.default_bg = rgb(int(p, 1));
                self.default_sp = rgb(int(p, 2));
            }
            "win_pos" => {
                if let (Some(g), Some(w)) = (int(p, 0), win_id(p, 1)) {
                    self.win_grid.insert(w, g);
                    self.grid_win.insert(g, w);
                    self.floats.remove(&g);
                    self.hidden.insert(g, false);
                }
            }
            "win_float_pos" => self.apply_win_float_pos(p),
            "win_hide" => {
                if let Some(g) = int(p, 0) {
                    self.hidden.insert(g, true);
                }
            }
            "win_close" => {
                if let Some(g) = int(p, 0) {
                    self.floats.remove(&g);
                    if let Some(win) = self.grid_win.remove(&g) {
                        self.win_grid.remove(&win);
                    }
                }
            }
            _ => {}
        }
    }

    fn apply_scroll(&mut self, p: &[Value]) {
        if let (Some(g), Some(top), Some(bot), Some(left), Some(right), Some(rows)) = (
            int(p, 0),
            int(p, 1),
            int(p, 2),
            int(p, 3),
            int(p, 4),
            int(p, 5),
        ) && let Some(grid) = self.grids.get_mut(&g)
        {
            grid.scroll(top as u16, bot as u16, left as u16, right as u16, rows);
        }
    }

    fn apply_grid_line(&mut self, p: &[Value]) {
        let (Some(g), Some(row), Some(col_start)) = (int(p, 0), int(p, 1), int(p, 2)) else {
            return;
        };
        let Some(cells) = p.get(3).and_then(Value::as_array) else {
            return;
        };
        let Some(grid) = self.grids.get_mut(&g) else {
            return;
        };
        let row = row as u16;
        if row >= grid.height {
            return;
        }
        let mut col = col_start as u16;
        let mut last_hl: u64 = 0;
        for cell in cells {
            let Some(parts) = cell.as_array() else {
                continue;
            };
            let text = parts.first().and_then(Value::as_str).unwrap_or("");
            if let Some(hl) = parts.get(1).and_then(Value::as_u64) {
                last_hl = hl;
            }
            let repeat = parts.get(2).and_then(Value::as_u64).unwrap_or(1).max(1);
            for _ in 0..repeat {
                if col >= grid.width {
                    break;
                }
                let idx = grid.idx(row, col);
                grid.cells[idx] = GridCell {
                    text: text.to_string(),
                    hl: last_hl,
                };
                col += 1;
            }
        }
    }

    fn apply_hl_attr_define(&mut self, p: &[Value]) {
        let Some(id) = p.first().and_then(Value::as_u64) else {
            return;
        };
        let Some(map) = p.get(1).and_then(Value::as_map) else {
            return;
        };
        let mut attr = HlAttr::default();
        for (k, v) in map {
            match k.as_str() {
                Some("foreground") => attr.fg = rgb(v.as_u64().map(|n| n as i64)),
                Some("background") => attr.bg = rgb(v.as_u64().map(|n| n as i64)),
                Some("special") => attr.sp = rgb(v.as_u64().map(|n| n as i64)),
                Some("bold") => attr.bold = v.as_bool().unwrap_or(false),
                Some("italic") => attr.italic = v.as_bool().unwrap_or(false),
                Some("underline") => attr.underline = v.as_bool().unwrap_or(false),
                Some("undercurl") => attr.undercurl = v.as_bool().unwrap_or(false),
                Some("strikethrough") => attr.strikethrough = v.as_bool().unwrap_or(false),
                Some("reverse") => attr.reverse = v.as_bool().unwrap_or(false),
                _ => {}
            }
        }
        self.hl.insert(id, attr);
    }

    fn apply_win_float_pos(&mut self, p: &[Value]) {
        if let (Some(g), Some(anchor), Some(anchor_grid), Some(row), Some(col)) = (
            int(p, 0),
            p.get(2).and_then(Value::as_str),
            int(p, 3),
            p.get(4).and_then(as_f64),
            p.get(5).and_then(as_f64),
        ) {
            self.floats.insert(
                g,
                FloatInfo {
                    anchor_grid,
                    anchor: anchor.to_string(),
                    row,
                    col,
                },
            );
            self.hidden.insert(g, false);
        }
    }
}

fn int(p: &[Value], i: usize) -> Option<i64> {
    p.get(i).and_then(Value::as_i64)
}

/// Window ids arrive as ext-type values (`Value::Ext`) carrying a packed int handle, or as a
/// plain integer depending on the call; accept either.
fn win_id(p: &[Value], i: usize) -> Option<WinId> {
    let v = p.get(i)?;
    if let Some(n) = v.as_i64() {
        return Some(n);
    }
    // Ext type: (type_id, data) — the data is a msgpack-encoded int.
    if let Value::Ext(_, data) = v {
        return rmpv::decode::read_value(&mut data.as_slice())
            .ok()
            .and_then(|d| d.as_i64());
    }
    None
}

fn as_f64(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_i64().map(|n| n as f64))
}

/// Convert nvim's packed 24-bit color integer into an RGB triple.
fn rgb(n: Option<i64>) -> Option<Rgb> {
    let n = n?;
    if n < 0 {
        return None;
    }
    let n = n as u32;
    Some((
        ((n >> 16) & 0xff) as u8,
        ((n >> 8) & 0xff) as u8,
        (n & 0xff) as u8,
    ))
}
