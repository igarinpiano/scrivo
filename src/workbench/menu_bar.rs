//! Menu Bar: the top dropdown menu strip (`docs/DESIGN.md` §4.1, §4.2, §10 module G).
//!
//! Items map to command ids; selecting one yields that id (which `App` turns into
//! `Msg::RunCommand`, §6.6). Keeps a small open/selection state so it can be driven by keyboard
//! (Left/Right switch menus, Up/Down move, Enter select, Esc close) and mouse.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, Borders, Clear, Widget};

use crate::commands::{CommandId, ids};
use crate::theme::Theme;

struct MenuItem {
    label: &'static str,
    command: Option<CommandId>, // None => separator
}

impl MenuItem {
    fn item(label: &'static str, command: CommandId) -> Self {
        MenuItem {
            label,
            command: Some(command),
        }
    }
    fn sep() -> Self {
        MenuItem {
            label: "",
            command: None,
        }
    }
    fn is_separator(&self) -> bool {
        self.command.is_none()
    }
}

struct Menu {
    label: &'static str,
    items: Vec<MenuItem>,
}

/// The static menu structure (§4.1 mock: File/Edit/Selection/View/Go/Run/Terminal/Help). Only
/// entries backed by a real command id are wired; the rest of VSCode's menus can be filled in
/// as commands exist.
fn menus() -> Vec<Menu> {
    vec![
        Menu {
            label: "File",
            items: vec![
                MenuItem::item("Save", ids::SAVE),
                MenuItem::item("Save All", ids::SAVE_ALL),
                MenuItem::sep(),
                MenuItem::item("Quit", ids::QUIT),
            ],
        },
        Menu {
            label: "View",
            items: vec![
                MenuItem::item("Command Palette...", ids::COMMAND_PALETTE),
                MenuItem::sep(),
                MenuItem::item("Explorer", ids::VIEW_EXPLORER),
                MenuItem::item("Search", ids::VIEW_SEARCH),
                MenuItem::item("Source Control", ids::VIEW_SCM),
                MenuItem::sep(),
                MenuItem::item("Toggle Side Bar", ids::TOGGLE_SIDEBAR),
                MenuItem::item("Toggle Panel", ids::TOGGLE_PANEL),
                MenuItem::item("Toggle Menu Bar", ids::TOGGLE_MENU_BAR),
            ],
        },
        Menu {
            label: "Go",
            items: vec![MenuItem::item("Go to File...", ids::QUICK_OPEN)],
        },
        Menu {
            label: "Terminal",
            items: vec![
                MenuItem::item("Toggle Terminal", ids::TOGGLE_TERMINAL),
                MenuItem::item("Split Editor", ids::SPLIT_EDITOR),
            ],
        },
        Menu {
            label: "Preferences",
            items: vec![MenuItem::item(
                "Toggle Light/Dark Theme",
                ids::TOGGLE_LIGHT_DARK,
            )],
        },
    ]
}

#[derive(Default)]
pub struct MenuBar {
    menus: Vec<Menu>,
    /// Which top-level menu is open (dropdown showing), if any.
    open: Option<usize>,
    /// Highlighted item within the open menu.
    selected: usize,
}

impl MenuBar {
    pub fn new() -> Self {
        MenuBar {
            menus: menus(),
            open: None,
            selected: 0,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn close(&mut self) {
        self.open = None;
        self.selected = 0;
    }

    /// Open the first menu (entering the Menu focus via keyboard, e.g. `Alt`). Wired to the
    /// `Alt` key path in Phase 2.
    #[allow(dead_code)]
    pub fn open_first(&mut self) {
        self.open = Some(0);
        self.selected = self.first_selectable(0);
    }

    fn first_selectable(&self, menu: usize) -> usize {
        self.menus[menu]
            .items
            .iter()
            .position(|it| !it.is_separator())
            .unwrap_or(0)
    }

    /// Drive the open menu with a key. Returns `Some(id)` when an item is chosen. `handled`
    /// tells `App` whether to treat the key as consumed. Only meaningful while a menu is open.
    pub fn handle_key(&mut self, code: crossterm::event::KeyCode) -> MenuKeyResult {
        use crossterm::event::KeyCode::*;
        let Some(open) = self.open else {
            return MenuKeyResult::Ignored;
        };
        match code {
            Esc => {
                self.close();
                MenuKeyResult::Consumed(None)
            }
            Left => {
                let next = (open + self.menus.len() - 1) % self.menus.len();
                self.open = Some(next);
                self.selected = self.first_selectable(next);
                MenuKeyResult::Consumed(None)
            }
            Right => {
                let next = (open + 1) % self.menus.len();
                self.open = Some(next);
                self.selected = self.first_selectable(next);
                MenuKeyResult::Consumed(None)
            }
            Up => {
                self.move_selection(open, -1);
                MenuKeyResult::Consumed(None)
            }
            Down => {
                self.move_selection(open, 1);
                MenuKeyResult::Consumed(None)
            }
            Enter => {
                let cmd = self.menus[open]
                    .items
                    .get(self.selected)
                    .and_then(|it| it.command);
                self.close();
                MenuKeyResult::Consumed(cmd)
            }
            _ => MenuKeyResult::Consumed(None),
        }
    }

    fn move_selection(&mut self, menu: usize, delta: isize) {
        let items = &self.menus[menu].items;
        let n = items.len();
        if n == 0 {
            return;
        }
        let mut idx = self.selected as isize;
        for _ in 0..n {
            idx = (idx + delta).rem_euclid(n as isize);
            if !items[idx as usize].is_separator() {
                self.selected = idx as usize;
                return;
            }
        }
    }

    /// Toggle a top-level menu open/closed given a click at column `x` within the bar.
    pub fn click_label(&mut self, area: Rect, x: u16) -> bool {
        let mut cursor = area.x + 1;
        for (i, menu) in self.menus.iter().enumerate() {
            let w = menu.label.chars().count() as u16 + 2;
            if x >= cursor && x < cursor + w {
                self.open = if self.open == Some(i) { None } else { Some(i) };
                self.selected = self.first_selectable(i);
                return true;
            }
            cursor += w;
        }
        false
    }

    pub fn render_bar(&self, area: Rect, buf: &mut Buffer, theme: &Theme) {
        buf.set_style(area, Style::default().fg(theme.fg).bg(theme.bg));
        let mut x = area.x + 1;
        for (i, menu) in self.menus.iter().enumerate() {
            let label = format!(" {} ", menu.label);
            let style = if self.open == Some(i) {
                Style::default().fg(theme.status_bar_fg).bg(theme.accent)
            } else {
                Style::default().fg(theme.fg).bg(theme.bg)
            };
            buf.set_string(x, area.y, &label, style);
            x += label.chars().count() as u16;
        }
    }

    /// Draw the open dropdown, if any, as an overlay just below its menu label. `bar` is the
    /// menu bar's rect; the dropdown floats over whatever is beneath it.
    pub fn render_dropdown(&self, bar: Rect, buf: &mut Buffer, theme: &Theme) {
        let Some(open) = self.open else { return };
        // Compute the x offset of the open menu label.
        let mut x = bar.x + 1;
        for menu in self.menus.iter().take(open) {
            x += menu.label.chars().count() as u16 + 2;
        }
        let menu = &self.menus[open];
        let width = menu
            .items
            .iter()
            .map(|it| it.label.chars().count())
            .max()
            .unwrap_or(4)
            .max(10) as u16
            + 4;
        let height = menu.items.len() as u16 + 2;
        let area = Rect {
            x,
            y: bar.y + 1,
            width: width.min(bar.width.saturating_sub(x.saturating_sub(bar.x))),
            height,
        };
        Clear.render(area, buf);
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(theme.border_focused))
            .style(Style::default().bg(theme.bg));
        let inner = block.inner(area);
        block.render(area, buf);
        for (i, item) in menu.items.iter().enumerate() {
            let y = inner.y + i as u16;
            if y >= inner.y + inner.height {
                break;
            }
            if item.is_separator() {
                let sep = "─".repeat(inner.width as usize);
                buf.set_string(inner.x, y, &sep, Style::default().fg(theme.border));
                continue;
            }
            let selected = i == self.selected;
            let style = if selected {
                Style::default()
                    .fg(theme.status_bar_fg)
                    .bg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.fg).bg(theme.bg)
            };
            let text = format!(" {} ", item.label);
            buf.set_stringn(inner.x, y, &text, inner.width as usize, style);
        }
    }
}

/// Outcome of feeding a key to the menu bar.
pub enum MenuKeyResult {
    /// No menu open; `App` should handle the key normally.
    Ignored,
    /// Key consumed by the menu; `Some(id)` means an item was activated.
    Consumed(Option<CommandId>),
}
