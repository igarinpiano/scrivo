//! Central command registry (`docs/DESIGN.md` §6.6). Commands are looked up by id from both
//! the keymap and the command palette (module D), so they must be registered in one place
//! rather than scattered across modules.
//!
//! `ids` holds every command id in one catalog; `register_builtin` populates a registry with
//! titles/categories for the palette; `keymap::default_keymap` (module I) binds the §9 subset
//! that has keyboard shortcuts. Modules that add commands append their ids here so the palette
//! and keymap share one source of truth.

/// VSCode-style dotted id, e.g. `"workbench.action.quit"`.
pub type CommandId = &'static str;

/// The command id catalog (§14: VSCode-compatible ids). Grouped by area; each module's
/// commands live under its own namespace.
pub mod ids {
    use super::CommandId;

    // --- workbench / focus / layout (module G, I) ---
    pub const QUIT: CommandId = "workbench.action.quit";
    pub const COMMAND_PALETTE: CommandId = "workbench.action.showCommands";
    pub const QUICK_OPEN: CommandId = "workbench.action.quickOpen";
    pub const TOGGLE_SIDEBAR: CommandId = "workbench.action.toggleSidebarVisibility";
    pub const TOGGLE_PANEL: CommandId = "workbench.action.togglePanel";
    pub const TOGGLE_TERMINAL: CommandId = "workbench.action.terminal.toggleTerminal";
    pub const TERMINAL_NEW: CommandId = "workbench.action.terminal.new";
    pub const TERMINAL_FOCUS_NEXT: CommandId = "workbench.action.terminal.focusNext";
    pub const TERMINAL_FOCUS_PREVIOUS: CommandId = "workbench.action.terminal.focusPrevious";
    pub const VIEW_EXPLORER: CommandId = "workbench.view.explorer";
    pub const VIEW_SEARCH: CommandId = "workbench.view.search";
    pub const VIEW_SCM: CommandId = "workbench.view.scm";
    pub const TOGGLE_MENU_BAR: CommandId = "workbench.action.toggleMenuBar";
    pub const TOGGLE_LIGHT_DARK: CommandId = "workbench.action.toggleLightDarkTheme";
    pub const CLOSE_OVERLAY: CommandId = "workbench.action.closeQuickOpen";

    // --- editor group / tabs / splits (module H) ---
    pub const SPLIT_EDITOR: CommandId = "workbench.action.splitEditor";
    pub const SPLIT_EDITOR_DOWN: CommandId = "workbench.action.splitEditorDown";
    pub const CLOSE_TAB: CommandId = "workbench.action.closeActiveEditor";
    pub const NEXT_TAB: CommandId = "workbench.action.nextEditorInGroup";
    pub const PREV_TAB: CommandId = "workbench.action.previousEditorInGroup";
    pub const FOCUS_GROUP_1: CommandId = "workbench.action.focusFirstEditorGroup";
    pub const FOCUS_GROUP_2: CommandId = "workbench.action.focusSecondEditorGroup";
    pub const FOCUS_GROUP_3: CommandId = "workbench.action.focusThirdEditorGroup";
    pub const FOCUS_SIDEBAR: CommandId = "workbench.action.focusSideBar";

    // --- files / editor (module B, H) ---
    pub const SAVE: CommandId = "workbench.action.files.save";
    pub const SAVE_ALL: CommandId = "workbench.action.files.saveAll";

    // --- source control (module E) ---
    pub const SCM_REFRESH: CommandId = "scm.refresh";
    pub const SCM_STAGE: CommandId = "scm.stageSelected";
    pub const SCM_UNSTAGE: CommandId = "scm.unstageSelected";

    // --- GitLens-equivalent (module J/K, §16.8) ---
    pub const GITLENS_FILE_HISTORY: CommandId = "gitlens.showFileHistory";
    pub const GITLENS_LINE_HISTORY: CommandId = "gitlens.showLineHistory";
    pub const GITLENS_TOGGLE_LINE_BLAME: CommandId = "gitlens.toggleLineBlame";
    pub const GITLENS_STAGE_HUNK: CommandId = "gitlens.stageHunk";
    pub const GITLENS_RESET_HUNK: CommandId = "gitlens.resetHunk";
    pub const GITLENS_PREVIEW_HUNK: CommandId = "gitlens.previewHunk";
    pub const GITLENS_OPEN_COMMIT_GRAPH: CommandId = "gitlens.openCommitGraph";
    pub const GITLENS_COMPARE_WITH: CommandId = "gitlens.compareWith";
    pub const GITLENS_OPEN_WORKTREE: CommandId = "gitlens.openWorktree";

    // --- extensions (module L/M, §17) ---
    pub const TOGGLE_ERROR_LENS: CommandId = "extensions.toggleErrorLens";
    pub const VIEW_TODO: CommandId = "extensions.view.todo";
    pub const VIEW_BOOKMARKS: CommandId = "extensions.view.bookmarks";
    pub const BOOKMARK_TOGGLE: CommandId = "extensions.bookmarks.toggle";
    pub const VIEW_INSIGHTS: CommandId = "extensions.view.projectInsights";
    pub const INSIGHTS_SHOW_IMPACT: CommandId = "insights.showImpact";
}

#[derive(Debug, Clone)]
pub struct Command {
    pub id: CommandId,
    // Read by the command palette (module D) for display; not consumed yet.
    #[allow(dead_code)]
    pub title: String,
    #[allow(dead_code)]
    pub category: String,
}

impl Command {
    fn new(id: CommandId, category: &str, title: &str) -> Self {
        Command {
            id,
            title: title.to_string(),
            category: category.to_string(),
        }
    }
}

/// `id -> Command`. Execution itself is *not* done here: resolving a key or a palette pick
/// produces `Msg::RunCommand(id)`, and `App::update` is the only place that interprets ids
/// (§6.6 — "commands are centralized").
#[derive(Debug, Default)]
pub struct CommandRegistry {
    commands: Vec<Command>,
}

impl CommandRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// A registry preloaded with every built-in command (`register_builtin`).
    pub fn with_builtins() -> Self {
        let mut registry = Self::new();
        register_builtin(&mut registry);
        registry
    }

    /// Register a command. Skips duplicate ids (idempotent) so a module re-registering its own
    /// command, or two calls to `register_builtin`, can't panic in front of a user; the debug
    /// assert still flags the mistake during development.
    pub fn register(&mut self, cmd: Command) {
        if self.commands.iter().any(|c| c.id == cmd.id) {
            debug_assert!(false, "duplicate command id registered: {}", cmd.id);
            return;
        }
        self.commands.push(cmd);
    }

    /// All registered commands, in registration order. The command palette (module D) is the
    /// primary consumer, via `nucleo` fuzzy filtering.
    #[allow(dead_code)] // consumed by the command palette (module D)
    pub fn all(&self) -> impl Iterator<Item = &Command> {
        self.commands.iter()
    }

    #[allow(dead_code)]
    pub fn get(&self, id: CommandId) -> Option<&Command> {
        self.commands.iter().find(|c| c.id == id)
    }

    #[allow(dead_code)]
    pub fn contains(&self, id: CommandId) -> bool {
        self.commands.iter().any(|c| c.id == id)
    }
}

/// Register the full built-in command catalog with palette-facing titles/categories. Kept next
/// to `ids` so adding a command is a two-line change in one file.
pub fn register_builtin(reg: &mut CommandRegistry) {
    use ids::*;
    let entries: &[(CommandId, &str, &str)] = &[
        (QUIT, "Workbench", "Quit"),
        (COMMAND_PALETTE, "Workbench", "Show All Commands"),
        (QUICK_OPEN, "Go", "Go to File..."),
        (TOGGLE_SIDEBAR, "View", "Toggle Side Bar Visibility"),
        (TOGGLE_PANEL, "View", "Toggle Panel"),
        (TOGGLE_TERMINAL, "Terminal", "Toggle Integrated Terminal"),
        (TERMINAL_NEW, "Terminal", "Create New Terminal"),
        (TERMINAL_FOCUS_NEXT, "Terminal", "Focus Next Terminal"),
        (TERMINAL_FOCUS_PREVIOUS, "Terminal", "Focus Previous Terminal"),
        (VIEW_EXPLORER, "View", "Show Explorer"),
        (VIEW_SEARCH, "View", "Show Search"),
        (VIEW_SCM, "View", "Show Source Control"),
        (TOGGLE_MENU_BAR, "View", "Toggle Menu Bar"),
        (TOGGLE_LIGHT_DARK, "Preferences", "Toggle Light/Dark Theme"),
        (SPLIT_EDITOR, "View", "Split Editor Right"),
        (SPLIT_EDITOR_DOWN, "View", "Split Editor Down"),
        (CLOSE_TAB, "View", "Close Editor"),
        (NEXT_TAB, "View", "Open Next Editor in Group"),
        (PREV_TAB, "View", "Open Previous Editor in Group"),
        (FOCUS_GROUP_1, "View", "Focus First Editor Group"),
        (FOCUS_GROUP_2, "View", "Focus Second Editor Group"),
        (FOCUS_GROUP_3, "View", "Focus Third Editor Group"),
        (FOCUS_SIDEBAR, "View", "Focus Side Bar"),
        (SAVE, "File", "Save"),
        (SAVE_ALL, "File", "Save All"),
        (SCM_REFRESH, "Source Control", "Refresh"),
        (SCM_STAGE, "Source Control", "Stage Changes"),
        (SCM_UNSTAGE, "Source Control", "Unstage Changes"),
        (GITLENS_FILE_HISTORY, "GitLens", "Show File History"),
        (GITLENS_LINE_HISTORY, "GitLens", "Show Line History"),
        (GITLENS_TOGGLE_LINE_BLAME, "GitLens", "Toggle Line Blame"),
        (GITLENS_STAGE_HUNK, "GitLens", "Stage Hunk"),
        (GITLENS_RESET_HUNK, "GitLens", "Reset Hunk"),
        (GITLENS_PREVIEW_HUNK, "GitLens", "Preview Hunk"),
        (GITLENS_OPEN_COMMIT_GRAPH, "GitLens", "Open Commit Graph"),
        (GITLENS_COMPARE_WITH, "GitLens", "Compare References..."),
        (GITLENS_OPEN_WORKTREE, "GitLens", "Open Worktree"),
        (TOGGLE_ERROR_LENS, "Error Lens", "Toggle Error Lens"),
        (VIEW_TODO, "View", "Show Todo Tree"),
        (VIEW_BOOKMARKS, "View", "Show Bookmarks"),
        (BOOKMARK_TOGGLE, "Bookmarks", "Toggle Bookmark"),
        (VIEW_INSIGHTS, "View", "Show Project Insights"),
        (
            INSIGHTS_SHOW_IMPACT,
            "Project Insights",
            "Show Impact of Current File",
        ),
    ];
    for (id, category, title) in entries {
        reg.register(Command::new(id, category, title));
    }
}
