//! `App`: the single Model (`docs/DESIGN.md` §3.1, §6.2). Owns the whole workbench, dispatches
//! every `Msg`, and is the only place that draws a full frame.
//!
//! Per §6.2 no other work item calls into `App` (it calls into them). `App` is where Phase 1
//! modules get wired: it owns the workbench chrome (module G) directly and routes input per
//! §7.3 (overlay → menu → global keybinding → focused component). The editor/terminal panes
//! (modules B/A/H) are still placeholder-drawn until those modules land.

use std::path::PathBuf;

use crossterm::event::{KeyEvent, KeyEventKind, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Paragraph, Widget};

use crate::commands::{CommandId, CommandRegistry, ids};
use crate::component::{Cmd, Ctx, Msg, MsgSender, RenderCtx};
use crate::config::Config;
use crate::focus::{Focus, SideBarView};
use crate::keymap::{Keymap, WhenCtx, default_keymap};
use crate::layout::{WorkbenchLayoutOpts, WorkbenchRects, compute_workbench_rects};
use crate::terminal::input::encode_key;
use crate::terminal::manager::TerminalManager;
use crate::theme::{Theme, ThemeMode};
use crate::workbench::activity_bar::ActivityBar;
use crate::workbench::menu_bar::{MenuBar, MenuKeyResult};
use crate::workbench::panel::{Panel, PanelTab};
use crate::workbench::side_bar::SideBar;
use crate::workbench::status_bar::StatusBar;

pub struct App {
    pub workspace_root: PathBuf,
    pub config: Config,
    pub theme: Theme,
    pub commands: CommandRegistry,
    pub keymap: Keymap,
    pub focus: Focus,
    pub layout_opts: WorkbenchLayoutOpts,
    pub tx: MsgSender,

    // Workbench chrome (module G).
    menu_bar: MenuBar,
    activity_bar: ActivityBar,
    side_bar: SideBar,
    status_bar: StatusBar,
    panel: Panel,

    // Integrated terminals shown under the Panel's TERMINAL tab (module A).
    terminals: TerminalManager,

    /// Focus to restore when the Side Bar is toggled back on / a view is re-focused.
    last_side_bar_focus: SideBarView,
    /// Last known full-screen rect, kept so mouse hit-testing can recompute region rects
    /// outside of `view` (updated on `Resize` and on every `view`).
    screen: Rect,

    should_quit: bool,
    needs_redraw: bool,
}

impl App {
    /// `theme_mode` is the already-resolved (never `Auto`) mode from `theme::detect_mode`,
    /// computed in `main` before the alternate screen is entered (§4.5, §7.1).
    pub fn new(
        config: Config,
        workspace_root: PathBuf,
        theme_mode: ThemeMode,
        tx: MsgSender,
    ) -> Self {
        let terminals = TerminalManager::rooted_at(&workspace_root, tx.clone());
        App {
            workspace_root,
            config,
            theme: Theme::from_mode(theme_mode),
            commands: CommandRegistry::with_builtins(),
            keymap: default_keymap(),
            focus: Focus::Editor(0),
            layout_opts: WorkbenchLayoutOpts::default(),
            tx,
            menu_bar: MenuBar::new(),
            activity_bar: ActivityBar::default(),
            side_bar: SideBar::with_placeholders(),
            status_bar: StatusBar::default(),
            panel: Panel::default(),
            terminals,
            last_side_bar_focus: SideBarView::Explorer,
            screen: Rect::new(0, 0, 0, 0),
            should_quit: false,
            needs_redraw: true,
        }
    }

    pub fn should_quit(&self) -> bool {
        self.should_quit
    }

    pub fn needs_redraw(&self) -> bool {
        self.needs_redraw
    }

    pub fn clear_redraw(&mut self) {
        self.needs_redraw = false;
    }

    /// Give a module (Phase 1) its real Side Bar view in place of the placeholder. Called from
    /// Phase 2 wiring as each view module lands.
    #[allow(dead_code)]
    pub fn register_view(&mut self, view: Box<dyn crate::views::View>) {
        self.side_bar.register(view);
    }

    /// Build the shared-services bundle handed to `Component::update` (§6.1).
    fn ctx<'a>(
        commands: &'a CommandRegistry,
        keymap: &'a Keymap,
        config: &'a Config,
        tx: &'a MsgSender,
        workspace_root: &'a std::path::Path,
        focus: &'a mut Focus,
    ) -> Ctx<'a> {
        Ctx {
            commands,
            keymap,
            config,
            tx,
            workspace_root,
            focus,
        }
    }

    /// Top-level dispatch (§7.2's `App::update(Msg) -> Cmd`), routing input per §7.3.
    pub fn update(&mut self, msg: Msg) -> Cmd {
        match msg {
            Msg::Key(key) => self.handle_key(key),
            Msg::Mouse(mouse) => self.handle_mouse(mouse),
            Msg::RunCommand(id) => self.run_command(id),
            Msg::Resize(cols, rows) => {
                self.screen = Rect::new(0, 0, cols, rows);
                // §4.3 "最小/最大をクランプ": a Side Bar width / Panel height chosen against a
                // larger terminal must not crush the editor area after a shrink.
                self.layout_opts.clamp_side_bar_width(cols);
                self.layout_opts.clamp_panel_height(rows);
                self.needs_redraw = true;
                Cmd::None
            }
            Msg::Tick => Cmd::None,
            Msg::OpenFile(_) => {
                // Module B/H wire this to the editor; nothing hosts it yet.
                Cmd::None
            }
            Msg::FsChanged(ref _paths) => {
                // Explorer (module C) reacts once registered; forward to the active view.
                self.forward_to_active_view(&msg)
            }
            Msg::PtyOutput { id, ref bytes } => {
                self.terminals.feed(id, bytes);
                self.needs_redraw = true;
                Cmd::None
            }
            Msg::PtyExited { id, .. } => {
                self.terminals.handle_exit(id);
                self.needs_redraw = true;
                Cmd::None
            }
            Msg::Custom(_) => Cmd::None,
        }
    }

    fn forward_to_active_view(&mut self, msg: &Msg) -> Cmd {
        let App {
            commands,
            keymap,
            config,
            tx,
            workspace_root,
            focus,
            side_bar,
            ..
        } = self;
        let mut ctx = Self::ctx(commands, keymap, config, tx, workspace_root, focus);
        let cmd = side_bar.update_active(msg, &mut ctx);
        self.needs_redraw = true;
        cmd
    }

    fn handle_key(&mut self, key: KeyEvent) -> Cmd {
        if key.kind == KeyEventKind::Release {
            // Only reported under the Kitty keyboard protocol, which scrivo doesn't opt into;
            // §9 bindings fire once per press, not per press+release.
            return Cmd::None;
        }

        // §7.3 priority 1a: an open menu grabs navigation keys.
        if self.menu_bar.is_open() {
            match self.menu_bar.handle_key(key.code) {
                MenuKeyResult::Consumed(Some(cmd)) => return self.update(Msg::RunCommand(cmd)),
                MenuKeyResult::Consumed(None) => {
                    self.needs_redraw = true;
                    return Cmd::None;
                }
                MenuKeyResult::Ignored => {}
            }
        }

        // §7.3 priority 2: global/overlay keybindings resolved against the focus context.
        let when = self.when_ctx();
        if let Some(cmd_id) = self.keymap.resolve(&key, when) {
            // Route back through `update`: any component triggers commands the same way (via
            // Msg::RunCommand), so this is the one true path (§6.6).
            return self.update(Msg::RunCommand(cmd_id));
        }

        // §7.3 priority 3: delegate to the focused component.
        match self.focus {
            Focus::SideBar(_) => self.forward_to_active_view(&Msg::Key(key)),
            Focus::Panel(_) => {
                // Encode the key to raw bytes and write to the active shell (§7.3).
                if let Some(bytes) = encode_key(&key) {
                    self.terminals.write_input(&bytes);
                    self.needs_redraw = true;
                }
                Cmd::None
            }
            // Editor forwarding (nvim_input) lands with module B.
            _ => Cmd::None,
        }
    }

    fn when_ctx(&self) -> WhenCtx {
        match self.focus {
            Focus::Editor(_) => WhenCtx::Editor,
            Focus::Panel(_) => WhenCtx::Terminal,
            Focus::Overlay(_) => WhenCtx::Overlay,
            Focus::ActivityBar | Focus::SideBar(_) | Focus::Menu => WhenCtx::List,
        }
    }

    fn handle_mouse(&mut self, mouse: MouseEvent) -> Cmd {
        // Only act on primary-button presses for now (§7.4 click routing); wheel/drag land with
        // the components that scroll/resize (modules B/A/H, boundary drag).
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return Cmd::None;
        }
        let rects = compute_workbench_rects(self.screen, &self.layout_opts);
        let (x, y) = (mouse.column, mouse.row);

        // Menu bar click toggles a dropdown.
        if let Some(menu_rect) = rects.menu_bar
            && contains(menu_rect, x, y)
            && self.menu_bar.click_label(menu_rect, x)
        {
            self.needs_redraw = true;
            return Cmd::None;
        }

        // Activity Bar click switches the Side Bar view.
        if contains(rects.activity_bar, x, y)
            && let Some(view) = self
                .activity_bar
                .item_at(&self.config, rects.activity_bar, y)
        {
            self.activate_view(view);
            return Cmd::None;
        }

        // Panel tab click switches tabs; body click focuses the panel (and starts a shell if
        // the TERMINAL tab is empty — clicking the empty terminal gives you one).
        if let Some(panel_rect) = rects.panel
            && contains(panel_rect, x, y)
        {
            if let Some(tab) = Panel::tab_at(panel_rect, x, y) {
                self.panel.set_active(tab);
            }
            self.focus = Focus::Panel(0);
            if self.panel.active() == PanelTab::Terminal {
                self.ensure_terminal_started();
            }
            self.needs_redraw = true;
            return Cmd::None;
        }

        // Side Bar / editor clicks move focus.
        if let Some(side_rect) = rects.side_bar
            && contains(side_rect, x, y)
        {
            self.focus = Focus::SideBar(self.side_bar.active());
            self.needs_redraw = true;
            return Cmd::None;
        }
        if contains(rects.editor_area, x, y) {
            self.focus = Focus::Editor(0);
            self.needs_redraw = true;
            return Cmd::None;
        }

        Cmd::None
    }

    /// Switch the active Side Bar view: sync activity bar + side bar, reveal the Side Bar, and
    /// focus it.
    fn activate_view(&mut self, view: SideBarView) {
        self.activity_bar.set_active(view);
        self.side_bar.set_active(view);
        self.last_side_bar_focus = view;
        self.layout_opts.side_bar_visible = true;
        self.focus = Focus::SideBar(view);
        self.needs_redraw = true;
    }

    /// Spawn the first terminal (sized to the current panel content area) if none exist yet.
    /// Only called on an explicit reveal (`Ctrl+``), never from `view`, so a shell that exits
    /// leaves the panel empty rather than immediately respawning.
    fn ensure_terminal_started(&mut self) {
        if !self.terminals.is_empty() {
            return;
        }
        let rects = compute_workbench_rects(self.screen, &self.layout_opts);
        if let Some(panel_rect) = rects.panel
            && let Some(inner) = Panel::content_inner(panel_rect)
        {
            self.terminals.ensure_started(inner.width, inner.height);
        }
    }

    fn run_command(&mut self, id: CommandId) -> Cmd {
        self.needs_redraw = true;
        match id {
            ids::QUIT => {
                self.should_quit = true;
                return Cmd::Quit;
            }
            ids::TOGGLE_LIGHT_DARK => {
                // Flip palettes, ignoring auto-detection (§4.5: the command "自動検出を無視して固定").
                let next = match self.theme.mode {
                    ThemeMode::Light => ThemeMode::Dark,
                    _ => ThemeMode::Light,
                };
                self.theme = Theme::from_mode(next);
            }
            ids::TOGGLE_SIDEBAR => {
                self.layout_opts.side_bar_visible = !self.layout_opts.side_bar_visible;
                if !self.layout_opts.side_bar_visible && matches!(self.focus, Focus::SideBar(_)) {
                    self.focus = Focus::Editor(0);
                }
            }
            ids::TOGGLE_PANEL => {
                self.layout_opts.panel_visible = !self.layout_opts.panel_visible;
                if !self.layout_opts.panel_visible && self.focus.is_panel() {
                    self.focus = Focus::Editor(0);
                }
            }
            ids::TOGGLE_TERMINAL => {
                // Reveal + focus the panel's TERMINAL tab, spawning a shell on first use.
                self.layout_opts.panel_visible = true;
                self.panel.set_active(PanelTab::Terminal);
                self.focus = Focus::Panel(0);
                self.ensure_terminal_started();
            }
            ids::TOGGLE_MENU_BAR => {
                self.layout_opts.menu_bar_visible = !self.layout_opts.menu_bar_visible;
            }
            ids::VIEW_EXPLORER => self.activate_view(SideBarView::Explorer),
            ids::VIEW_SEARCH => self.activate_view(SideBarView::Search),
            ids::VIEW_SCM => self.activate_view(SideBarView::Scm),
            ids::VIEW_TODO => self.activate_view(SideBarView::Todo),
            ids::VIEW_BOOKMARKS => self.activate_view(SideBarView::Bookmarks),
            ids::VIEW_INSIGHTS => self.activate_view(SideBarView::Insights),
            ids::FOCUS_SIDEBAR => {
                self.layout_opts.side_bar_visible = true;
                self.focus = Focus::SideBar(self.side_bar.active());
            }
            ids::FOCUS_GROUP_1 | ids::FOCUS_GROUP_2 | ids::FOCUS_GROUP_3 => {
                self.focus = Focus::Editor(0);
            }
            // Everything else: no handler yet; its owning module (Phase 1/2) adds an arm.
            _ => {}
        }
        Cmd::None
    }

    pub fn view(&mut self, frame: &mut Frame) {
        let area = frame.area();
        self.screen = area;
        let rects = compute_workbench_rects(area, &self.layout_opts);

        // Keep the active terminal's PTY/grid sized to its visible content area (§3.2 resize
        // propagation) before drawing. Only resizes an existing terminal — never spawns one.
        if let Some(panel_rect) = rects.panel
            && self.panel.active() == PanelTab::Terminal
            && let Some(inner) = Panel::content_inner(panel_rect)
        {
            self.terminals.resize_active(inner.width, inner.height);
        }

        let buf = frame.buffer_mut();
        self.render_workbench(rects, buf);
    }

    fn render_workbench(&self, rects: WorkbenchRects, buf: &mut Buffer) {
        let theme = &self.theme;

        if let Some(menu_rect) = rects.menu_bar {
            self.menu_bar.render_bar(menu_rect, buf, theme);
        }

        self.activity_bar
            .render(rects.activity_bar, buf, theme, &self.config);

        if let Some(side_rect) = rects.side_bar {
            let rc = RenderCtx {
                theme,
                focused: matches!(self.focus, Focus::SideBar(_)),
            };
            self.side_bar.render(side_rect, buf, &rc);
        }

        self.render_editor_placeholder(rects.editor_area, buf);

        if let Some(panel_rect) = rects.panel {
            let panel_focused = self.focus.is_panel();
            self.panel.render(panel_rect, buf, theme, panel_focused);
            // Draw the active terminal inside the panel's content frame (TERMINAL tab only).
            if self.panel.active() == PanelTab::Terminal
                && let Some(inner) = Panel::content_inner(panel_rect)
            {
                self.terminals.render(inner, buf, theme, panel_focused);
            }
        }

        self.status_bar.render(rects.status_bar, buf, theme);

        // The menu dropdown floats above everything else it overlaps.
        if let Some(menu_rect) = rects.menu_bar {
            self.menu_bar.render_dropdown(menu_rect, buf, theme);
        }
    }

    /// Editor area placeholder until modules B/H host real nvim windows + tabs.
    fn render_editor_placeholder(&self, area: Rect, buf: &mut Buffer) {
        let theme = &self.theme;
        let editor = Block::default()
            .title("EDITOR")
            .borders(Borders::ALL)
            .border_style(theme.border_style(self.focus.is_editor()));
        let inner = editor.inner(area);
        editor.render(area, buf);
        let welcome = Paragraph::new(vec![
            Line::from(""),
            Line::from("scrivo"),
            Line::from(""),
            Line::from("Ctrl+Shift+P — Command Palette"),
            Line::from("Ctrl+P — Go to File"),
            Line::from("Ctrl+Q — Quit"),
        ])
        .alignment(Alignment::Center)
        .style(Style::default().fg(theme.dim_fg));
        welcome.render(inner, buf);
    }
}

fn contains(rect: Rect, x: u16, y: u16) -> bool {
    x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height
}
