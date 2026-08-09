-- scrivo embedded-Neovim init (docs/DESIGN.md §8.2).
--
-- Two-stage: first load the user's own nvim config so their LSP/completion/
-- colorscheme/keymaps work inside scrivo (§8.2, §1.2 — scrivo never speaks LSP
-- itself), then layer scrivo-specific settings on top.

-- Stage 1: the user's normal config, if present. Guarded so a broken user config
-- can't take the whole editor down.
do
  local user_init = vim.fn.stdpath("config") .. "/init.lua"
  if vim.uv and vim.uv.fs_stat(user_init) or vim.loop.fs_stat(user_init) then
    local ok, err = pcall(dofile, user_init)
    if not ok then
      vim.schedule(function()
        vim.notify("scrivo: error loading user init.lua: " .. tostring(err), vim.log.levels.WARN)
      end)
    end
  end
end

-- Stage 2: scrivo overrides. These win over the user's config on conflict
-- (mouse, tabline, etc.) because scrivo owns the surrounding chrome.
local o = vim.opt
o.mouse = "a" -- scrivo forwards mouse via nvim_input_mouse
o.clipboard = "unnamedplus" -- share the system clipboard
o.showtabline = 0 -- scrivo draws tabs
o.laststatus = 0 -- scrivo draws the status bar
o.ruler = false
o.showmode = false
o.number = true
o.signcolumn = "yes" -- keep width stable for gitsigns/bookmarks signs

-- Match the editor's dark/light to scrivo's detected theme (§4.5, §8.2 step 4). Set here,
-- AFTER the user's config, so scrivo wins the conflict — a colorscheme loaded above that reads
-- `background` re-evaluates to the right variant. `SCRIVO_BACKGROUND` is exported by scrivo.
do
  local bg = os.getenv("SCRIVO_BACKGROUND")
  if bg == "dark" or bg == "light" then
    o.background = bg
  end
end

-- Diagnostics view (§17.1): inline diagnostics as end-of-line virtual text.
-- Pure built-in vim.diagnostic config; no extra plugin. Toggling is done from
-- scrivo via nvim_command (see keymap/commands).
pcall(function()
  vim.diagnostic.config({
    virtual_text = { spacing = 2, prefix = "●" },
    underline = true,
    update_in_insert = false,
    severity_sort = true,
  })
end)

-- Forward the editor events scrivo needs for tab/status/outline sync (§8.6) to
-- the RPC channel as a single "scrivo_event" notification with a payload table.
local group = vim.api.nvim_create_augroup("scrivo", { clear = true })
local function notify(kind, data)
  data = data or {}
  data.kind = kind
  -- channel 0 = the embedding process (scrivo) on the --embed RPC socket.
  pcall(vim.rpcnotify, 0, "scrivo_event", data)
end

vim.api.nvim_create_autocmd("BufEnter", {
  group = group,
  callback = function(a)
    notify("BufEnter", {
      buf = a.buf,
      win = vim.api.nvim_get_current_win(),
      path = vim.api.nvim_buf_get_name(a.buf),
    })
  end,
})

vim.api.nvim_create_autocmd({ "BufModifiedSet", "BufWritePost" }, {
  group = group,
  callback = function(a)
    notify("Modified", {
      buf = a.buf,
      dirty = vim.bo[a.buf].modified,
    })
  end,
})

vim.api.nvim_create_autocmd("ModeChanged", {
  group = group,
  callback = function()
    notify("ModeChanged", { mode = vim.api.nvim_get_mode().mode })
  end,
})

vim.api.nvim_create_autocmd("DirChanged", {
  group = group,
  callback = function()
    notify("DirChanged", { cwd = vim.fn.getcwd() })
  end,
})

vim.api.nvim_create_autocmd("CursorMoved", {
  group = group,
  callback = function()
    local pos = vim.api.nvim_win_get_cursor(0)
    notify("CursorMoved", {
      win = vim.api.nvim_get_current_win(),
      line = pos[1],
      col = pos[2] + 1,
    })
  end,
})

vim.api.nvim_create_autocmd({ "WinNew", "WinClosed" }, {
  group = group,
  callback = function()
    notify("WinLayout", {})
  end,
})

vim.api.nvim_create_autocmd({ "BufDelete", "BufWipeout" }, {
  group = group,
  callback = function(a)
    notify("BufClosed", { buf = a.buf })
  end,
})

-- Bookmarks (§17.3): a sign scrivo places/unplaces in the gutter. The list + persistence
-- live on the scrivo side (.scrivo/bookmarks.json); this is just the visual marker.
pcall(function()
  vim.fn.sign_define("ScrivoBookmark", { text = "🔖", texthl = "Todo" })
end)

-- Diagnostics toggle helper (§17.1): flip diagnostic virtual_text on/off. Called from scrivo
-- via nvim_command as `lua ScrivoToggleDiagnostics()`.
_G.ScrivoDiagnosticsOn = true
function _G.ScrivoToggleDiagnostics()
  _G.ScrivoDiagnosticsOn = not _G.ScrivoDiagnosticsOn
  vim.diagnostic.config({ virtual_text = _G.ScrivoDiagnosticsOn and { spacing = 2, prefix = "●" } or false })
end

-- gitsigns.nvim (§8.9, §16): loaded from the vendored pack when present. Wrapped
-- in pcall so a missing/failed plugin degrades to "no gutter signs" rather than
-- breaking the editor (§13).
pcall(function()
  vim.cmd("packadd gitsigns.nvim")
  require("gitsigns").setup({ current_line_blame = true })
end)

-- Signal scrivo that init finished (so it can proceed past attach if it waits).
notify("Ready", {})
