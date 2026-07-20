//! `App`: the single Model (`docs/DESIGN.md` §3.1, §6.2). Owns the whole workbench, dispatches
//! every `Msg`, and is the only place that draws a full frame.
//!
//! Per §6.2 no other work item calls into `App` (it calls into them), so its exact shape isn't
//! part of the frozen §6 contract — Phase 0 only needs it to satisfy the Phase 0 Definition of
//! Done (`docs/DESIGN.md` §10): an empty workbench with every region outlined, and `Ctrl+Q`
//! quitting cleanly. Phase 1/2 replace the placeholder drawing with real components and wire
//! `Msg::RunCommand`/`Msg::Key` through to them.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::Alignment;
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::commands::{Command, CommandId, CommandRegistry};
use crate::component::{Cmd, Msg, MsgSender};
use crate::config::Config;
use crate::focus::Focus;
use crate::keymap::{Keymap, WhenCtx};
use crate::layout::{WorkbenchLayoutOpts, compute_workbench_rects};
use crate::theme::{Theme, ThemeMode};

/// VSCode-style command id (§14 naming convention).
const CMD_QUIT: CommandId = "workbench.action.quit";

pub struct App {
    pub workspace_root: PathBuf,
    #[allow(dead_code)] // read once §6.8's extension toggles / module I settings land
    pub config: Config,
    pub theme: Theme,
    #[allow(dead_code)] // read once the command palette (module D) lists `.all()`
    pub commands: CommandRegistry,
    pub keymap: Keymap,
    pub focus: Focus,
    pub layout_opts: WorkbenchLayoutOpts,
    #[allow(dead_code)] // becomes load-bearing once Phase 1 modules spawn Cmd::Spawn jobs
    pub tx: MsgSender,
    should_quit: bool,
    needs_redraw: bool,
}

impl App {
    pub fn new(config: Config, workspace_root: PathBuf, tx: MsgSender) -> Self {
        let mut commands = CommandRegistry::new();
        commands.register(Command {
            id: CMD_QUIT,
            title: "Quit".to_string(),
            category: "Workbench".to_string(),
        });

        let mut keymap = Keymap::new();
        keymap.bind(
            KeyCode::Char('q'),
            KeyModifiers::CONTROL,
            WhenCtx::Global,
            CMD_QUIT,
        );

        // Auto/Dark both resolve to the Dark+ palette for now; OSC 11 background detection
        // (§4.5) lands with module I. Manual `mode = "light"` already works end to end.
        let theme = match config.theme.mode {
            ThemeMode::Light => Theme::light(),
            ThemeMode::Dark | ThemeMode::Auto => Theme::dark(),
        };

        App {
            workspace_root,
            config,
            theme,
            commands,
            keymap,
            focus: Focus::Editor(0),
            layout_opts: WorkbenchLayoutOpts::default(),
            tx,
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

    /// Top-level dispatch (§7.2's `App::update(Msg) -> Cmd`). Real input routing (§7.3 —
    /// overlay > global keybinding > focused component) grows here as Phase 1 components land;
    /// Phase 0 only implements enough of it to resolve `Ctrl+Q`.
    pub fn update(&mut self, msg: Msg) -> Cmd {
        match msg {
            Msg::Key(key) => self.handle_key(key),
            Msg::RunCommand(id) => self.run_command(id),
            Msg::Resize(cols, rows) => {
                // §4.3 "最小/最大をクランプ": a Side Bar width / Panel height chosen against a
                // larger terminal must not crush the editor area after a shrink.
                self.layout_opts.clamp_side_bar_width(cols);
                self.layout_opts.clamp_panel_height(rows);
                self.needs_redraw = true;
                Cmd::None
            }
            Msg::Tick => Cmd::None,
            Msg::Mouse(_)
            | Msg::FsChanged(_)
            | Msg::OpenFile(_)
            | Msg::PtyOutput { .. }
            | Msg::PtyExited { .. }
            | Msg::Custom(_) => {
                // No component owns these yet; wired in as their modules land (Phase 1/2).
                Cmd::None
            }
        }
    }

    fn handle_key(&mut self, key: crossterm::event::KeyEvent) -> Cmd {
        if key.kind == KeyEventKind::Release {
            // Only reported by terminals with the Kitty keyboard protocol enabled, which
            // Phase 0 doesn't opt into (§9's bindings should fire once per press, not per
            // press+release).
            return Cmd::None;
        }
        let when = match self.focus {
            Focus::Editor(_) => WhenCtx::Editor,
            Focus::Panel(_) => WhenCtx::Terminal,
            Focus::Overlay(_) => WhenCtx::Overlay,
            Focus::ActivityBar | Focus::SideBar(_) | Focus::Menu => WhenCtx::List,
        };
        if let Some(cmd_id) = self.keymap.resolve(&key, when) {
            // Route back through `update` rather than calling `run_command` directly: any
            // component (the future command palette, module D) triggers commands the same way,
            // by producing `Msg::RunCommand`, so this is the one true path for both.
            return self.update(Msg::RunCommand(cmd_id));
        }
        // §7.3: unconsumed keys forward to the focused component (nvim_input / PTY write /
        // list navigation). Nothing is wired up to receive them yet in Phase 0.
        Cmd::None
    }

    fn run_command(&mut self, id: CommandId) -> Cmd {
        match id {
            CMD_QUIT => {
                self.should_quit = true;
                Cmd::Quit
            }
            _ => Cmd::None,
        }
    }

    /// Draw the whole frame. Every region is a bordered placeholder in Phase 0 (`docs/DESIGN.md`
    /// §10's Definition of Done: "各領域が枠だけ描画される"); Phase 1's `workbench/*.rs` (module
    /// G) and `views/*.rs` replace these blocks with real content.
    pub fn view(&self, frame: &mut Frame) {
        let rects = compute_workbench_rects(frame.area(), &self.layout_opts);
        let theme = &self.theme;

        if let Some(menu_rect) = rects.menu_bar {
            let menu = Paragraph::new("File  Edit  Selection  View  Go  Run  Terminal  Help")
                .style(Style::default().fg(theme.fg).bg(theme.bg));
            frame.render_widget(menu, menu_rect);
        }

        let activity_focused = matches!(self.focus, Focus::ActivityBar);
        let activity_bar = Block::default()
            .borders(Borders::ALL)
            .border_style(theme.border_style(activity_focused));
        frame.render_widget(activity_bar, rects.activity_bar);

        if let Some(side_bar_rect) = rects.side_bar {
            let side_bar_focused = matches!(self.focus, Focus::SideBar(_));
            let title = match self.focus {
                Focus::SideBar(view) => format!("{view:?}").to_uppercase(),
                _ => "EXPLORER".to_string(),
            };
            let side_bar = Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(theme.border_style(side_bar_focused));
            frame.render_widget(side_bar, side_bar_rect);
        }

        let editor_focused = self.focus.is_editor();
        let editor = Block::default()
            .title("EDITOR")
            .borders(Borders::ALL)
            .border_style(theme.border_style(editor_focused));
        let editor_inner = editor.inner(rects.editor_area);
        frame.render_widget(editor, rects.editor_area);
        let welcome = Paragraph::new(vec![
            Line::from(""),
            Line::from("scrivo — Phase 0 scaffold"),
            Line::from(""),
            Line::from("Ctrl+Q to quit"),
        ])
        .alignment(Alignment::Center)
        .style(Style::default().fg(theme.dim_fg));
        frame.render_widget(welcome, editor_inner);

        if let Some(panel_rect) = rects.panel {
            let panel_focused = self.focus.is_panel();
            let panel = Block::default()
                .title("TERMINAL")
                .borders(Borders::ALL)
                .border_style(theme.border_style(panel_focused));
            frame.render_widget(panel, panel_rect);
        }

        let status = Paragraph::new(format!(" scrivo   {} ", self.workspace_root.display())).style(
            Style::default()
                .fg(theme.status_bar_fg)
                .bg(theme.status_bar_bg),
        );
        frame.render_widget(status, rects.status_bar);
    }
}
