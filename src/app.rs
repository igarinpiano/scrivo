//! `App`: the single Model (`docs/DESIGN.md` §3.1, §6.2). Owns the whole workbench, dispatches
//! every `Msg`, and is the only place that draws a full frame.
//!
//! Per §6.2 no other work item calls into `App` (it calls into them). `App` is the integration
//! hub: it owns the workbench chrome (module G), the embedded editor (B) + tab bar (H), the
//! integrated terminals (A), the Side Bar views (C/E/F/J/K/L/M), and the palette overlay (D),
//! and routes input per §7.3 (overlay → menu → global keybinding → focused component).

use std::path::PathBuf;

use crossterm::event::{KeyEvent, KeyEventKind, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Paragraph, Widget};

use crate::commands::{CommandId, CommandRegistry, ids};
use crate::component::{Cmd, Component, Ctx, Msg, MsgSender, RenderCtx};
use crate::config::Config;
use crate::editor::input::to_nvim_keys;
use crate::editor::nvim::{NvimEvent, NvimHandle};
use crate::editor::render::render_editor;
use crate::focus::{Focus, SideBarView};
use crate::fs::watch::spawn_watch;
use crate::keymap::{Keymap, WhenCtx, default_keymap};
use crate::layout::{WorkbenchLayoutOpts, WorkbenchRects, compute_workbench_rects};
use crate::palette::{Palette, PaletteAction, PaletteItem, PaletteOutcome};
use crate::terminal::input::encode_key;
use crate::terminal::manager::TerminalManager;
use crate::theme::{Theme, ThemeMode};
use crate::views::detail::DetailView;
use crate::views::graph::GraphView;
use crate::workbench::activity_bar::ActivityBar;
use crate::workbench::editor_group::{CloseOutcome, EditorGroup, TabKind};
use crate::workbench::menu_bar::{MenuBar, MenuKeyResult};
use crate::workbench::panel::{Panel, PanelTab};
use crate::workbench::side_bar::SideBar;
use crate::workbench::status_bar::{StatusBar, StatusClick};

/// A Git Tools sidebar request to open a commit's detail in a main-area tab (module J). Carried on
/// `Msg::Custom`.
pub struct ShowCommitDetail(pub String);

/// Result of an off-thread `crate::git::commit_details` call. Carried on `Msg::Custom` — the git2
/// diff/format work runs via `spawn_blocking` instead of inline on the main loop task.
struct CommitDetailsResult {
    sha: String,
    lines: Vec<String>,
}

/// Result of an off-thread `crate::git::checkout` call. Carried on `Msg::Custom` — git2's
/// `checkout_tree` runs via `spawn_blocking` instead of inline on the main loop task.
struct CheckoutResult {
    refname: String,
    result: anyhow::Result<()>,
}

/// Result of an off-thread `crate::git::refs_for_picker` call. Carried on `Msg::Custom` — the
/// branch/tag walk runs via `spawn_blocking` instead of inline on the main loop task.
struct BranchPickerRefs(Vec<(String, String)>);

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

    // The embedded Neovim editor (module B). `None` until `attach_nvim` succeeds, or if nvim
    // failed to start (the editor area then shows an error placeholder).
    nvim: Option<NvimHandle>,
    /// Last editor-area grid size pushed to nvim, so we only issue a resize when it changes.
    editor_grid_size: (u16, u16),
    /// Editor tab bar — buffer tabs + scrivo doc tabs (module H).
    editor_group: EditorGroup,
    /// Commit Graph shown in the main area (a doc tab) and the panel (module J).
    main_graph: GraphView,
    panel_graph: GraphView,
    /// Scrollable detail doc (commit diff) shown when a Detail tab is active (module J).
    detail_view: DetailView,

    /// FS watcher feeding `Msg::FsChanged` to the Explorer (module C). Kept alive here; dropping
    /// it stops watching.
    _fs_watcher: Option<notify::RecommendedWatcher>,

    /// Command palette / quick open overlay (module D), when open.
    palette: Option<Palette>,
    /// Focus to restore when an overlay (palette) closes.
    focus_before_overlay: Focus,

    /// Line bookmarks store (module L), shared with the Bookmarks view.
    bookmarks: crate::views::bookmarks::SharedBookmarks,
    /// Current editor file/line, tracked from nvim events, for bookmark toggling + status bar.
    current_file: Option<PathBuf>,
    current_line: u32,
    /// Whether `dirlens` is installed (module M: gates Project Insights, picks todo backend).
    dirlens_available: bool,

    /// Focus to restore when the Side Bar is toggled back on / a view is re-focused.
    last_side_bar_focus: SideBarView,
    /// Last known full-screen rect, kept so mouse hit-testing can recompute region rects
    /// outside of `view` (updated on `Resize` and on every `view`).
    screen: Rect,

    /// Tick counter for throttled periodic work (external git-change polling).
    tick_count: u64,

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

        // Register the real Side Bar views over their placeholders (module C's Explorer now;
        // the rest as their modules land).
        let mut side_bar = SideBar::with_placeholders();
        side_bar.register(Box::new(crate::views::explorer::Explorer::new(
            &workspace_root,
        )));
        side_bar.register(Box::new(crate::views::scm::Scm::new()));
        side_bar.register(Box::new(crate::views::search::Search::new()));

        // Bookmarks (module L): store shared between App (toggle/persist) and the view (list).
        let bookmarks = crate::views::bookmarks::BookmarkStore::load(&workspace_root).into_shared();
        side_bar.register(Box::new(crate::views::bookmarks::BookmarksView::new(
            bookmarks.clone(),
        )));

        // Todos + Project Insights (module M). Insights is gated on dirlens being installed.
        let dirlens_available = crate::tools::dirlens::is_available();
        side_bar.register(Box::new(crate::views::todo::TodoView::new()));
        side_bar.register(Box::new(crate::views::insights::InsightsView::new(
            dirlens_available,
        )));
        // Commit Graph (module K) + Git Tools panel (module J).
        side_bar.register(Box::new(crate::views::graph::GraphView::new()));
        side_bar.register(Box::new(crate::views::git_tools::GitToolsView::new()));

        // Watch the workspace for FS changes → Msg::FsChanged (module C). Best-effort.
        let fs_watcher = spawn_watch(&workspace_root, tx.clone());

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
            side_bar,
            status_bar: StatusBar::default(),
            panel: Panel::default(),
            terminals,
            nvim: None,
            editor_grid_size: (0, 0),
            editor_group: EditorGroup::new(),
            main_graph: GraphView::new(),
            panel_graph: GraphView::new(),
            detail_view: DetailView::new(),
            _fs_watcher: fs_watcher,
            palette: None,
            focus_before_overlay: Focus::Editor(0),
            bookmarks,
            current_file: None,
            current_line: 1,
            dirlens_available,
            last_side_bar_focus: SideBarView::Explorer,
            screen: Rect::new(0, 0, 0, 0),
            tick_count: 0,
            should_quit: false,
            needs_redraw: true,
        }
    }

    /// Periodic work on the redraw tick (§3.2). Polls git status every ~2s so an *external*
    /// branch checkout (e.g. from VSCode while scrivo is open) is picked up, and asks nvim to
    /// reload any buffers whose file changed under it (`checktime`).
    fn on_tick(&mut self) -> Cmd {
        self.tick_count = self.tick_count.wrapping_add(1);
        // ~2 seconds at the 16ms tick.
        const POLL_TICKS: u64 = 125;
        if self.tick_count % POLL_TICKS == 0 {
            if let Some(nvim) = &self.nvim {
                nvim.command("silent! checktime");
            }
            return self.refresh_git_status();
        }
        Cmd::None
    }

    /// Hand the app its embedded editor once `NvimHandle::spawn` succeeds (called from `run`).
    pub fn attach_nvim(&mut self, nvim: NvimHandle) {
        self.nvim = Some(nvim);
        self.needs_redraw = true;
    }

    /// Side effects to run once at startup (called from `run`): the initial git status refresh.
    pub fn startup_cmd(&self) -> Cmd {
        self.refresh_git_status()
    }

    /// A `Cmd` that reads the repo status off-thread and returns `Msg::GitStatus` (§6.7).
    fn refresh_git_status(&self) -> Cmd {
        let root = self.workspace_root.clone();
        Cmd::Spawn(Box::pin(async move {
            let snap = tokio::task::spawn_blocking(move || crate::git::status(&root))
                .await
                .ok()?;
            Some(Msg::GitStatus(snap))
        }))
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
            Msg::Tick => self.on_tick(),
            Msg::OpenFile(path) => {
                // Open the file in the editor and focus it (§8.6). Explorer/QuickOpen emit this.
                if let Some(nvim) = &self.nvim {
                    nvim.edit(path);
                    self.focus = Focus::Editor(0);
                    self.needs_redraw = true;
                }
                Cmd::None
            }
            Msg::OpenFileAt { path, line, col } => {
                // Open then jump to the line+column (search results).
                if let Some(nvim) = &self.nvim {
                    nvim.edit(path);
                    nvim.command(&format!("call cursor({line}, {col})"));
                    self.focus = Focus::Editor(0);
                    self.needs_redraw = true;
                }
                Cmd::None
            }
            Msg::FsChanged(ref _paths) => {
                // Explorer (module C) refreshes; also re-read git status (module E).
                let view_cmd = self.forward_to_active_view(&msg);
                Cmd::batch([view_cmd, self.refresh_git_status()])
            }
            Msg::GitStatus(ref snap) => {
                // Status bar branch (§8.6) + forward to the SCM view.
                self.status_bar.branch = snap.branch.clone();
                self.forward_to_active_view(&msg)
            }
            // Deliver to the Search view's own state regardless of which Side Bar view is
            // currently active, so results aren't lost if the user switched away while the
            // search was still running.
            Msg::SearchResults(_) => self.forward_to_view(SideBarView::Search, &msg),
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
            Msg::Nvim(ev) => self.handle_nvim_event(ev),
            // Module-local async results ride Custom; deliver to the active view, and also feed
            // the App-owned graph instances (main area + panel) when it's graph data (module J).
            Msg::Custom(ref any) => {
                if let Some(data) = any.downcast_ref::<crate::views::graph::GraphData>() {
                    self.main_graph.set_rows(data.0.clone());
                    self.panel_graph.set_rows(data.0.clone());
                } else if let Some(req) = any.downcast_ref::<ShowCommitDetail>() {
                    // Git Tools sidebar picked a commit — open its diff in a main-area Detail tab.
                    return self.open_commit_detail(&req.0);
                } else if let Some(res) = any.downcast_ref::<CommitDetailsResult>() {
                    self.detail_view.set_lines(res.lines.clone());
                    self.editor_group.open_doc(
                        TabKind::Detail,
                        &format!("● {}", &res.sha[..res.sha.len().min(7)]),
                    );
                    self.focus = Focus::Editor(0);
                    self.needs_redraw = true;
                    return Cmd::None;
                } else if let Some(res) = any.downcast_ref::<CheckoutResult>() {
                    return match &res.result {
                        Ok(()) => {
                            if let Some(nvim) = &self.nvim {
                                // Reload any buffers whose on-disk file changed under the checkout.
                                nvim.command("checktime");
                            }
                            self.needs_redraw = true;
                            Cmd::batch([self.refresh_git_status(), self.graph_load_cmd()])
                        }
                        Err(e) => {
                            tracing::warn!(
                                error = %format!("{e:#}"),
                                refname = %res.refname,
                                "checkout failed"
                            );
                            Cmd::None
                        }
                    };
                } else if let Some(res) = any.downcast_ref::<BranchPickerRefs>() {
                    let items: Vec<PaletteItem> = res
                        .0
                        .iter()
                        .cloned()
                        .map(|(label, refname)| PaletteItem {
                            label,
                            action: PaletteAction::Checkout(refname),
                        })
                        .collect();
                    self.open_palette(Palette::picker("Checkout (branch / tag)", items));
                    return Cmd::None;
                }
                self.forward_to_active_view(&msg)
            }
        }
    }

    /// Open a commit's diff in a scrollable Detail tab in the main area (module J). The git2
    /// diff/format work can be expensive for a large commit, so it runs off the main loop task.
    fn open_commit_detail(&mut self, sha: &str) -> Cmd {
        let root = self.workspace_root.clone();
        let sha = sha.to_string();
        Cmd::Spawn(Box::pin(async move {
            let lines = tokio::task::spawn_blocking({
                let root = root.clone();
                let sha = sha.clone();
                move || crate::git::commit_details(&root, &sha)
            })
            .await
            .ok()?;
            Some(Msg::Custom(Box::new(CommitDetailsResult { sha, lines })))
        }))
    }

    /// Apply an editor-side event (`docs/DESIGN.md` §8.6): repaint on redraw, and update the
    /// status bar / tab state from the sync events.
    fn handle_nvim_event(&mut self, ev: NvimEvent) -> Cmd {
        match ev {
            NvimEvent::Redraw | NvimEvent::Ready | NvimEvent::WinLayout => {}
            NvimEvent::ModeChanged { mode } => {
                self.status_bar.mode = mode_label(&mode).to_string();
            }
            NvimEvent::CursorMoved { line, col, .. } => {
                self.status_bar.line = line;
                self.status_bar.col = col;
                self.current_line = line;
            }
            NvimEvent::BufEnter { path, buf, .. } => {
                self.status_bar.language = path
                    .as_deref()
                    .and_then(language_from_path)
                    .unwrap_or("Plain Text")
                    .to_string();
                self.current_file = path.clone();
                self.editor_group.on_buf_enter(buf, path.clone());
                if let Some(file) = path {
                    self.restore_bookmark_signs(&file);
                }
            }
            NvimEvent::Modified { buf, dirty } => self.editor_group.on_modified(buf, dirty),
            NvimEvent::BufClosed { buf } => self.editor_group.on_buf_closed(buf),
            NvimEvent::DirChanged { .. } => {}
            NvimEvent::Disconnected { reason } => {
                // The embedded editor died. Previously invisible (the I/O task's JoinHandle was
                // never awaited); surface it both in the log and in the status bar, since the
                // grid is now frozen and further input silently goes nowhere.
                tracing::error!(reason, "nvim disconnected");
                self.status_bar.mode = "NVIM DISCONNECTED".to_string();
            }
        }
        self.needs_redraw = true;
        Cmd::None
    }

    /// Forward a key to the embedded editor via `nvim_input` (`editor/input.rs`). Ordered
    /// through nvim's FIFO request pump so fast typing can't scramble (see `NvimReq`).
    fn forward_key_to_nvim(&self, key: &KeyEvent) -> Cmd {
        if let (Some(nvim), Some(keys)) = (self.nvim.as_ref(), to_nvim_keys(key)) {
            nvim.input(&keys);
        }
        Cmd::None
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

    /// Like `forward_to_active_view`, but targets a specific view's slot regardless of which one
    /// is currently active — for async results (e.g. search) that must update their owning view's
    /// state even while it's in the background, or the result is lost once it arrives.
    fn forward_to_view(&mut self, kind: SideBarView, msg: &Msg) -> Cmd {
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
        let cmd = side_bar.update_view(kind, msg, &mut ctx);
        self.needs_redraw = true;
        cmd
    }

    fn handle_key(&mut self, key: KeyEvent) -> Cmd {
        if key.kind == KeyEventKind::Release {
            // Only reported under the Kitty keyboard protocol, which scrivo doesn't opt into;
            // §9 bindings fire once per press, not per press+release.
            return Cmd::None;
        }

        // §7.3 priority 1: an open overlay (command palette / quick open) grabs all keys.
        if self.palette.is_some() {
            let outcome = self.palette.as_mut().unwrap().on_key(&key);
            return self.handle_palette_outcome(outcome);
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
                if self.panel.active() == PanelTab::CommitGraph {
                    // The panel shows the Commit Graph — Enter opens the selected commit's
                    // detail as a tab, same as the main-area Commit Graph tab; other keys
                    // navigate it (module J).
                    if key.code == crossterm::event::KeyCode::Enter {
                        if let Some(sha) = self.panel_graph.selected_sha() {
                            return self.open_commit_detail(&sha);
                        }
                        return Cmd::None;
                    }
                    self.panel_graph.on_key(&key);
                    self.needs_redraw = true;
                } else if self.panel.active() == PanelTab::Terminal {
                    if let Some(bytes) = encode_key(&key) {
                        // Encode the key to raw bytes and write to the active shell (§7.3).
                        self.terminals.write_input(&bytes);
                        self.needs_redraw = true;
                    }
                }
                // OUTPUT/PROBLEMS are non-interactive placeholders (module content TBD) — keys
                // are dropped rather than silently going to the hidden terminal.
                Cmd::None
            }
            Focus::Editor(_) => {
                // Route to the active tab's content: a doc tab (graph/detail) scrolls; a buffer
                // tab forwards to nvim.
                match self.editor_group.active() {
                    Some(TabKind::CommitGraph) => {
                        // Enter opens the selected commit's detail as a tab (module J).
                        if key.code == crossterm::event::KeyCode::Enter {
                            if let Some(sha) = self.main_graph.selected_sha() {
                                return self.open_commit_detail(&sha);
                            }
                            return Cmd::None;
                        }
                        self.main_graph.on_key(&key);
                        self.needs_redraw = true;
                        Cmd::None
                    }
                    Some(TabKind::Detail) => {
                        self.detail_view.on_key(&key);
                        self.needs_redraw = true;
                        Cmd::None
                    }
                    _ => self.forward_key_to_nvim(&key),
                }
            }
            _ => Cmd::None,
        }
    }

    /// Handle a status-bar button click (module J): branch picker or Commit Graph tab.
    fn handle_status_click(&mut self, click: StatusClick) -> Cmd {
        match click {
            StatusClick::Branch => self.open_branch_picker(),
            StatusClick::CommitGraph => {
                // Open the Commit Graph as a main-area tab (not covering the editor).
                self.editor_group
                    .open_doc(TabKind::CommitGraph, "Commit Graph");
                self.focus = Focus::Editor(0);
                self.needs_redraw = true;
                self.graph_load_cmd()
            }
        }
    }

    /// Open a branch/tag picker over the palette (VSCode-style branch button, module J). The
    /// branch/tag walk can be slow in a repo with many refs, so it runs off the main loop task.
    fn open_branch_picker(&mut self) -> Cmd {
        let root = self.workspace_root.clone();
        Cmd::Spawn(Box::pin(async move {
            let refs = tokio::task::spawn_blocking(move || crate::git::refs_for_picker(&root))
                .await
                .ok()?;
            Some(Msg::Custom(Box::new(BranchPickerRefs(refs))))
        }))
    }

    /// Check out a branch/tag, reload changed buffers in nvim, and refresh git status + graph.
    /// `checkout_tree` writes every changed file to disk, so it runs off the main loop task.
    fn checkout(&mut self, refname: &str) -> Cmd {
        let root = self.workspace_root.clone();
        let refname = refname.to_string();
        Cmd::Spawn(Box::pin(async move {
            let result = tokio::task::spawn_blocking({
                let root = root.clone();
                let refname = refname.clone();
                move || crate::git::checkout(&root, &refname)
            })
            .await
            .ok()?;
            Some(Msg::Custom(Box::new(CheckoutResult { refname, result })))
        }))
    }

    fn open_palette(&mut self, palette: Palette) {
        self.focus_before_overlay = self.focus;
        self.focus = Focus::Overlay(palette.kind());
        self.palette = Some(palette);
        self.needs_redraw = true;
    }

    fn close_palette(&mut self) {
        self.palette = None;
        self.focus = self.focus_before_overlay;
        self.needs_redraw = true;
    }

    fn handle_palette_outcome(&mut self, outcome: PaletteOutcome) -> Cmd {
        match outcome {
            PaletteOutcome::Consumed => {
                self.needs_redraw = true;
                Cmd::None
            }
            PaletteOutcome::Close => {
                self.close_palette();
                Cmd::None
            }
            PaletteOutcome::Activate(action) => {
                self.close_palette();
                match action {
                    PaletteAction::RunCommand(id) => self.update(Msg::RunCommand(id)),
                    PaletteAction::OpenFile(path) => self.update(Msg::OpenFile(path)),
                    PaletteAction::Checkout(refname) => self.checkout(&refname),
                }
            }
        }
    }

    fn when_ctx(&self) -> WhenCtx {
        match self.focus {
            Focus::Editor(_) => WhenCtx::Editor,
            // Only the TERMINAL tab is actually a terminal; the panel's other tabs (the Commit Graph
            // Commit Graph, and the OUTPUT/PROBLEMS placeholders) are list/chrome-like, not a
            // shell — a `WhenCtx::Terminal`-scoped binding (e.g. a raw passthrough key) must not
            // fire while one of those is showing.
            Focus::Panel(_) if self.panel.active() == PanelTab::Terminal => WhenCtx::Terminal,
            Focus::Panel(_) => WhenCtx::List,
            Focus::Overlay(_) => WhenCtx::Overlay,
            Focus::ActivityBar | Focus::SideBar(_) | Focus::Menu => WhenCtx::List,
        }
    }

    /// Mouse wheel routing (§7.4): scroll the terminal when over the panel's TERMINAL tab, or
    /// forward the wheel to nvim when over the editor so the buffer scrolls.
    fn handle_wheel(&mut self, mouse: &MouseEvent, rects: &WorkbenchRects, x: u16, y: u16) -> Cmd {
        let up = matches!(mouse.kind, MouseEventKind::ScrollUp);
        let lines = 3isize;

        let delta = if up { -lines } else { lines };

        // Panel: scroll the terminal (TERMINAL tab) or the commit graph (COMMIT GRAPH tab).
        if let Some(panel_rect) = rects.panel
            && contains(panel_rect, x, y)
        {
            match self.panel.active() {
                PanelTab::Terminal => self.terminals.scroll_active(delta),
                PanelTab::CommitGraph => self.panel_graph.scroll(delta),
                _ => {}
            }
            self.needs_redraw = true;
            return Cmd::None;
        }

        // Editor: scroll the active doc tab, or forward the wheel to nvim for a buffer tab.
        if contains(rects.editor_area, x, y) {
            match self.editor_group.active() {
                Some(TabKind::CommitGraph) => self.main_graph.scroll(delta),
                Some(TabKind::Detail) => self.detail_view.scroll(delta),
                _ => {
                    if let Some(nvim) = &self.nvim {
                        // Use the same rect the nvim grid is actually drawn/sized against
                        // (accounts for the buffer tab bar row), not just the border inset —
                        // otherwise the row nvim receives is off by one whenever tabs are shown.
                        let content = self.editor_grid_rect(rects.editor_area);
                        let (grid_row, grid_col) =
                            (y.saturating_sub(content.y), x.saturating_sub(content.x));
                        let action = if up { "up" } else { "down" };
                        nvim.input_mouse("wheel", action, "", grid_row as i64, grid_col as i64);
                    }
                }
            }
            self.needs_redraw = true;
        }
        Cmd::None
    }

    fn handle_mouse(&mut self, mouse: MouseEvent) -> Cmd {
        let rects = compute_workbench_rects(self.screen, &self.layout_opts);
        let (x, y) = (mouse.column, mouse.row);

        // Mouse wheel: scroll the terminal under the panel, or forward to nvim over the editor.
        if matches!(
            mouse.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        ) {
            return self.handle_wheel(&mouse, &rects, x, y);
        }

        // Only act on primary-button presses otherwise (§7.4 click routing); drag lands with the
        // components that resize (boundary drag).
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return Cmd::None;
        }
        // A click anywhere dismisses an open palette (like VSCode's overlay).
        if self.palette.is_some() {
            self.close_palette();
            return Cmd::None;
        }

        // With a menu open: a click on a dropdown item runs it; a click anywhere outside the menu
        // (bar + dropdown) dismisses it (VSCode-style), consuming that click.
        if self.menu_bar.is_open()
            && let Some(menu_rect) = rects.menu_bar
        {
            if let Some(cmd) = self.menu_bar.click_item(menu_rect, x, y) {
                return self.update(Msg::RunCommand(cmd));
            }
            if !self.menu_bar.contains_click(menu_rect, x, y) {
                self.menu_bar.close();
                self.needs_redraw = true;
                return Cmd::None;
            }
        }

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
            return self.activate_view(view);
        }

        // Status bar buttons: branch (picker) and Commit Graph (main-area graph), §4.2, module J.
        if let Some(click) = self.status_bar.hit(rects.status_bar, x, y) {
            return self.handle_status_click(click);
        }

        // Panel tab click switches tabs; body click focuses the panel (and starts a shell if
        // the TERMINAL tab is empty — clicking the empty terminal gives you one).
        if let Some(panel_rect) = rects.panel
            && contains(panel_rect, x, y)
        {
            let tab_clicked = Panel::tab_at(panel_rect, x, y);
            if let Some(tab) = tab_clicked {
                self.panel.set_active(tab);
            }
            self.focus = Focus::Panel(0);
            self.needs_redraw = true;
            match self.panel.active() {
                PanelTab::Terminal => self.ensure_terminal_started(),
                // Load the graph when the Commit Graph panel tab is (re)selected (module J).
                PanelTab::CommitGraph if tab_clicked.is_some() => return self.graph_load_cmd(),
                _ => {}
            }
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
            // A click on the tab row selects that tab (module H).
            let inner = editor_inner(rects.editor_area);
            let tab_row = Rect { height: 1, ..inner };
            if let Some(kind) = self.editor_group.tab_at(tab_row, x, y) {
                self.editor_group.set_active(kind.clone());
                match kind {
                    // Switching to a buffer tab points nvim at that buffer.
                    TabKind::Buffer(id) => {
                        if let Some(nvim) = &self.nvim {
                            nvim.command(&format!("buffer {id}"));
                        }
                    }
                    // Re-selecting the graph tab reloads it.
                    TabKind::CommitGraph => return self.graph_load_cmd(),
                    TabKind::Detail => {}
                }
            }
            return Cmd::None;
        }

        Cmd::None
    }

    /// Switch the active Side Bar view: sync activity bar + side bar, reveal the Side Bar, and
    /// focus it. Returns any side effect the newly-shown view needs to be current (e.g. an SCM
    /// status refresh), so keyboard and mouse activation behave identically.
    fn activate_view(&mut self, view: SideBarView) -> Cmd {
        self.activity_bar.set_active(view);
        self.side_bar.set_active(view);
        self.last_side_bar_focus = view;
        self.layout_opts.side_bar_visible = true;
        self.focus = Focus::SideBar(view);
        self.needs_redraw = true;
        match view {
            SideBarView::Scm => self.refresh_git_status(),
            SideBarView::Todo => self.todo_scan_cmd(),
            SideBarView::Insights => self.insights_cmd(),
            SideBarView::Graph => self.graph_load_cmd(),
            SideBarView::GitTools => self.git_tools_load_cmd(),
            _ => Cmd::None,
        }
    }

    /// Load Git Tools data (refs + file history of the current file + PRs via gh) →
    /// `Msg::Custom(GitToolsData)` (module J).
    fn git_tools_load_cmd(&self) -> Cmd {
        let root = self.workspace_root.clone();
        // File history follows the currently open file, made relative to the repo root.
        let file_rel = self.current_file.as_ref().map(|f| {
            f.strip_prefix(&self.workspace_root)
                .unwrap_or(f)
                .to_path_buf()
        });
        Cmd::Spawn(Box::pin(async move {
            let (refs, history, history_file) = {
                let root = root.clone();
                let file_rel = file_rel.clone();
                tokio::task::spawn_blocking(move || {
                    let refs = crate::git::refs(&root);
                    let (history, hf) = match &file_rel {
                        Some(f) => (
                            crate::git::file_history(&root, f, 50),
                            Some(f.to_string_lossy().into_owned()),
                        ),
                        None => (Vec::new(), None),
                    };
                    (refs, history, hf)
                })
                .await
                .ok()?
            };
            let prs = crate::git::pr::list(&root).await;
            Some(Msg::Custom(Box::new(
                crate::views::git_tools::GitToolsData {
                    refs,
                    history,
                    history_file,
                    prs,
                },
            )))
        }))
    }

    /// Load the commit history + lanes → `Msg::Custom(GraphData)` (module K).
    fn graph_load_cmd(&self) -> Cmd {
        let root = self.workspace_root.clone();
        Cmd::Spawn(Box::pin(async move {
            let lines = tokio::task::spawn_blocking(move || {
                let commits = crate::git::log::history(&root, 500);
                crate::git::graph::build_graph(&commits)
            })
            .await
            .ok()?;
            Some(Msg::Custom(Box::new(crate::views::graph::GraphData(lines))))
        }))
    }

    /// Scan for TODO/FIXME (dirlens or rg) → `Msg::Custom(TodoResults)` (module M).
    fn todo_scan_cmd(&self) -> Cmd {
        let root = self.workspace_root.clone();
        let available = self.dirlens_available;
        Cmd::Spawn(Box::pin(async move {
            let items = crate::tools::dirlens::todos(&root, available).await;
            Some(Msg::Custom(Box::new(crate::views::todo::TodoResults(
                items,
            ))))
        }))
    }

    /// Run the dirlens overview + impact (of the current file) → `Msg::Custom(InsightsData)`
    /// (module M). No-op cmd when dirlens isn't installed.
    fn insights_cmd(&self) -> Cmd {
        if !self.dirlens_available {
            return Cmd::None;
        }
        let root = self.workspace_root.clone();
        let file = self.current_file.clone();
        Cmd::Spawn(Box::pin(async move {
            let overview = crate::tools::dirlens::overview(&root).await;
            let impact = match &file {
                Some(f) => crate::tools::dirlens::impact(&root, f).await,
                None => None,
            };
            Some(Msg::Custom(Box::new(
                crate::views::insights::InsightsData { overview, impact },
            )))
        }))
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

    /// Reveal + focus the panel's TERMINAL tab (shared by toggle/new/focus-next/focus-previous).
    fn reveal_terminal_panel(&mut self) {
        self.layout_opts.panel_visible = true;
        self.panel.set_active(PanelTab::Terminal);
        self.focus = Focus::Panel(0);
    }

    /// Reveal the panel and open a brand new terminal, sized to the current content area.
    fn new_terminal(&mut self) {
        self.reveal_terminal_panel();
        let rects = compute_workbench_rects(self.screen, &self.layout_opts);
        if let Some(panel_rect) = rects.panel
            && let Some(inner) = Panel::content_inner(panel_rect)
        {
            self.terminals.spawn(inner.width, inner.height);
        }
    }

    /// Re-place gutter signs for all bookmarks in `file` when it's (re)opened (module L).
    fn restore_bookmark_signs(&self, file: &std::path::Path) {
        let Some(nvim) = &self.nvim else { return };
        let fname = file.to_string_lossy().replace(' ', "\\ ");
        for line in self.bookmarks.borrow().lines_for(file) {
            let id = bookmark_sign_id(file, line);
            nvim.command(&format!(
                "sign place {id} line={line} name=ScrivoBookmark file={fname}"
            ));
        }
    }

    /// Toggle a bookmark at the current editor file:line, persist it, and place/remove the nvim
    /// gutter sign (module L, §17.3).
    fn toggle_bookmark(&mut self) {
        let Some(file) = self.current_file.clone() else {
            return;
        };
        let line = self.current_line;
        let added = self.bookmarks.borrow_mut().toggle(&file, line);
        if let Some(nvim) = &self.nvim {
            // Deterministic sign id per (path,line) so unplace can target the same one.
            let id = bookmark_sign_id(&file, line);
            let fname = file.to_string_lossy().replace(' ', "\\ ");
            if added {
                nvim.command(&format!(
                    "sign place {id} line={line} name=ScrivoBookmark file={fname}"
                ));
            } else {
                nvim.command(&format!("sign unplace {id} file={fname}"));
            }
        }
    }

    /// Cycle buffer tabs via nvim (`bnext`/`bprevious`); doc tabs are switched by click (module H).
    fn cycle_tab(&mut self, next: bool) {
        if let Some(nvim) = &self.nvim {
            nvim.command(if next { "bnext" } else { "bprevious" });
        }
    }

    /// Close the active tab (`Ctrl+W` / tab ✕, module H). A buffer is deleted in nvim (which
    /// emits BufClosed to drop the tab, even for the last buffer → welcome screen); a doc tab is
    /// dropped directly.
    fn close_active_tab(&mut self) {
        match self.editor_group.close_active() {
            CloseOutcome::CloseBuffer(id) => {
                if let Some(nvim) = &self.nvim {
                    // Delete this specific buffer; nvim replaces the last one with a scratch
                    // buffer, so the tab list empties and the welcome screen shows.
                    nvim.command(&format!("bdelete {id}"));
                }
            }
            CloseOutcome::ClosedDoc | CloseOutcome::Nothing => {}
        }
        self.needs_redraw = true;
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
                self.reveal_terminal_panel();
                self.ensure_terminal_started();
            }
            ids::TERMINAL_NEW => self.new_terminal(),
            ids::TERMINAL_FOCUS_NEXT => {
                self.reveal_terminal_panel();
                self.terminals.focus_next();
            }
            ids::TERMINAL_FOCUS_PREVIOUS => {
                self.reveal_terminal_panel();
                self.terminals.focus_previous();
            }
            ids::TOGGLE_MENU_BAR => {
                self.layout_opts.menu_bar_visible = !self.layout_opts.menu_bar_visible;
            }
            ids::COMMAND_PALETTE => {
                let palette = Palette::command(&self.commands);
                self.open_palette(palette);
            }
            ids::QUICK_OPEN => {
                let palette = Palette::quick_open(&self.workspace_root);
                self.open_palette(palette);
            }
            ids::CLOSE_OVERLAY => self.close_palette(),
            ids::VIEW_EXPLORER => return self.activate_view(SideBarView::Explorer),
            ids::VIEW_SEARCH => return self.activate_view(SideBarView::Search),
            ids::VIEW_SCM => return self.activate_view(SideBarView::Scm),
            ids::VIEW_TODO => return self.activate_view(SideBarView::Todo),
            ids::VIEW_BOOKMARKS => return self.activate_view(SideBarView::Bookmarks),
            ids::VIEW_INSIGHTS => return self.activate_view(SideBarView::Insights),
            ids::GIT_OPEN_COMMIT_GRAPH => return self.activate_view(SideBarView::Graph),
            ids::GIT_FILE_HISTORY | ids::GIT_LINE_HISTORY => {
                return self.activate_view(SideBarView::GitTools);
            }
            ids::GIT_TOGGLE_LINE_BLAME => {
                if let Some(nvim) = &self.nvim {
                    nvim.command("lua require('gitsigns').toggle_current_line_blame()");
                }
            }
            ids::GIT_STAGE_HUNK => {
                if let Some(nvim) = &self.nvim {
                    nvim.command("lua require('gitsigns').stage_hunk()");
                }
            }
            ids::GIT_RESET_HUNK => {
                if let Some(nvim) = &self.nvim {
                    nvim.command("lua require('gitsigns').reset_hunk()");
                }
            }
            ids::GIT_PREVIEW_HUNK => {
                if let Some(nvim) = &self.nvim {
                    nvim.command("lua require('gitsigns').preview_hunk()");
                }
            }
            ids::FOCUS_SIDEBAR => {
                self.layout_opts.side_bar_visible = true;
                self.focus = Focus::SideBar(self.side_bar.active());
            }
            ids::FOCUS_GROUP_1 | ids::FOCUS_GROUP_2 | ids::FOCUS_GROUP_3 => {
                self.focus = Focus::Editor(0);
            }
            ids::SAVE | ids::SAVE_ALL => {
                if let Some(nvim) = &self.nvim {
                    nvim.write_all();
                }
            }
            ids::NEXT_TAB => self.cycle_tab(true),
            ids::PREV_TAB => self.cycle_tab(false),
            ids::CLOSE_TAB => self.close_active_tab(),
            ids::SPLIT_EDITOR | ids::SPLIT_EDITOR_DOWN => {
                // Editor splits (§8.4) require scrivo-owned multi-window grid layout, which
                // needs request/response nvim calls the current fire-and-forget RPC pump
                // doesn't provide yet — deferred (see docs/DECISIONS.md). No-op for now so the
                // binding doesn't produce a half-rendered split.
            }
            ids::TOGGLE_DIAGNOSTICS => {
                // Flip the diagnostic virtual_text in nvim (§17.1).
                if let Some(nvim) = &self.nvim {
                    nvim.command("lua ScrivoToggleDiagnostics()");
                }
            }
            ids::BOOKMARK_TOGGLE => self.toggle_bookmark(),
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

        // Keep the embedded editor's UI grid sized to the editor area (§8.4 — scrivo owns the
        // pane dimensions). Resize is an async RPC; fire it detached only when the size changes.
        self.sync_editor_size(self.editor_grid_rect(rects.editor_area));

        let buf = frame.buffer_mut();
        self.render_workbench(rects, buf);
    }

    /// The rect the nvim grid occupies inside the editor block — below the tab bar when tabs are
    /// present (module H).
    fn editor_grid_rect(&self, editor_area: Rect) -> Rect {
        let inner = editor_inner(editor_area);
        if self.editor_group.is_empty() || inner.height <= 1 {
            inner
        } else {
            Rect {
                y: inner.y + 1,
                height: inner.height - 1,
                ..inner
            }
        }
    }

    fn sync_editor_size(&mut self, inner: Rect) {
        let size = (inner.width, inner.height);
        if size == self.editor_grid_size || inner.width == 0 || inner.height == 0 {
            return;
        }
        if let Some(nvim) = &self.nvim {
            self.editor_grid_size = size;
            nvim.resize(inner.width, inner.height);
        }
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

        self.render_editor_area(rects.editor_area, buf);

        if let Some(panel_rect) = rects.panel {
            let panel_focused = self.focus.is_panel();
            self.panel.render(panel_rect, buf, theme, panel_focused);
            if let Some(inner) = Panel::content_inner(panel_rect) {
                match self.panel.active() {
                    // The active terminal draws inside the content frame (TERMINAL tab).
                    PanelTab::Terminal => self.terminals.render(inner, buf, theme, panel_focused),
                    // The Commit Graph draws in the panel (COMMIT GRAPH tab, module J).
                    PanelTab::CommitGraph => {
                        let rc = RenderCtx {
                            theme,
                            focused: panel_focused,
                        };
                        self.panel_graph.view(inner, buf, &rc);
                    }
                    PanelTab::Output | PanelTab::Problems => {}
                }
            }
        }

        self.status_bar.render(rects.status_bar, buf, theme);

        // The menu dropdown floats above everything else it overlaps.
        if let Some(menu_rect) = rects.menu_bar {
            self.menu_bar.render_dropdown(menu_rect, buf, theme);
        }

        // The palette floats above the entire workbench (§4.4 overlay).
        if let Some(palette) = &self.palette {
            palette.render(self.screen, buf, theme);
        }
    }

    /// Draw the editor area: the framed block with the tab bar (module H) and the active tab's
    /// content — an nvim buffer, the Commit Graph, a Detail doc, or (no tabs) the welcome screen.
    fn render_editor_area(&self, area: Rect, buf: &mut Buffer) {
        let theme = &self.theme;
        let editor = Block::default()
            .borders(Borders::ALL)
            .border_style(theme.border_style(self.focus.is_editor()));
        let inner = editor.inner(area);
        editor.render(area, buf);

        // No tabs open → welcome screen (VSCode-style empty editor).
        if self.editor_group.is_empty() {
            self.render_welcome(inner, buf);
            return;
        }

        // Tab bar on the top inner row (module H), content below.
        let content = if inner.height > 1 {
            let tab_row = Rect { height: 1, ..inner };
            self.editor_group.render(tab_row, buf, theme);
            Rect {
                y: inner.y + 1,
                height: inner.height - 1,
                ..inner
            }
        } else {
            inner
        };

        match self.editor_group.active() {
            Some(TabKind::CommitGraph) => {
                let rc = RenderCtx {
                    theme,
                    focused: self.focus.is_editor(),
                };
                self.main_graph.view(content, buf, &rc);
            }
            Some(TabKind::Detail) => self.detail_view.render(content, buf, theme),
            _ => {
                // A buffer tab: render the live nvim grid, or a "starting up" note.
                let drawn = self
                    .nvim
                    .as_ref()
                    .is_some_and(|nvim| render_editor(nvim, content, buf, theme));
                if !drawn {
                    Paragraph::new("Starting Neovim…")
                        .alignment(Alignment::Center)
                        .style(Style::default().fg(theme.dim_fg))
                        .render(content, buf);
                }
            }
        }
    }

    /// The empty-editor welcome screen shown when no tab is open (module H).
    fn render_welcome(&self, area: Rect, buf: &mut Buffer) {
        let theme = &self.theme;
        let lines = if self.nvim.is_some() {
            vec![
                Line::from(""),
                Line::from("scrivo"),
                Line::from(""),
                Line::from("Ctrl+P        Go to File"),
                Line::from("Ctrl+Shift+P  Command Palette"),
                Line::from("Ctrl+`        Toggle Terminal"),
                Line::from("Ctrl+Q        Quit"),
            ]
        } else {
            vec![
                Line::from(""),
                Line::from("Neovim is not available."),
                Line::from(""),
                Line::from("Install `nvim` and restart scrivo to edit files."),
                Line::from("The terminal, explorer, and other panels still work."),
            ]
        };
        Paragraph::new(lines)
            .alignment(Alignment::Center)
            .style(Style::default().fg(theme.dim_fg))
            .render(area, buf);
    }
}

fn contains(rect: Rect, x: u16, y: u16) -> bool {
    x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height
}

/// A stable nvim sign id for a bookmark at `path:line`, so placement and removal target the same
/// sign. Collisions across different (path,line) pairs are astronomically unlikely at TUI scale.
fn bookmark_sign_id(path: &std::path::Path, line: u32) -> u32 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    line.hash(&mut h);
    // Keep it positive and within a comfortable range for nvim sign ids.
    (h.finish() % 1_000_000_000) as u32 + 1
}

/// The area inside the EDITOR block's border.
fn editor_inner(area: Rect) -> Rect {
    Block::default().borders(Borders::ALL).inner(area)
}

/// Human-readable mode label from nvim's short mode string (`"n"`/`"i"`/`"v"` …).
fn mode_label(mode: &str) -> &'static str {
    match mode.chars().next() {
        Some('n') => "NORMAL",
        Some('i') => "INSERT",
        Some('v') | Some('V') => "VISUAL",
        Some('\u{16}') => "V-BLOCK", // Ctrl-V
        Some('R') => "REPLACE",
        Some('c') => "COMMAND",
        Some('t') => "TERMINAL",
        Some('s') | Some('S') => "SELECT",
        _ => "NORMAL",
    }
}

/// Best-effort language name from a file extension, for the status bar.
fn language_from_path(path: &std::path::Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?;
    Some(match ext {
        "rs" => "Rust",
        "lua" => "Lua",
        "py" => "Python",
        "js" | "mjs" | "cjs" => "JavaScript",
        "ts" => "TypeScript",
        "tsx" | "jsx" => "React",
        "go" => "Go",
        "c" | "h" => "C",
        "cpp" | "cc" | "hpp" => "C++",
        "java" => "Java",
        "rb" => "Ruby",
        "md" => "Markdown",
        "toml" => "TOML",
        "json" => "JSON",
        "yaml" | "yml" => "YAML",
        "sh" | "bash" | "zsh" => "Shell",
        "html" => "HTML",
        "css" => "CSS",
        _ => return None,
    })
}
