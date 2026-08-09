# scrivo

**A terminal-native, VSCode-like IDE built on an embedded Neovim.**

[![crates.io](https://img.shields.io/crates/v/scrivo.svg)](https://crates.io/crates/scrivo)
[![npm](https://img.shields.io/npm/v/scrivo.svg)](https://www.npmjs.com/package/scrivo)
[![license](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

scrivo is a TUI workbench — an activity bar, a side bar, tabbed editor groups, an
integrated terminal, a status bar, and a command palette — that drives a **real
Neovim instance** (`nvim --embed` with multigrid) as its text editor. You get
Neovim's editing model and plugins inside a familiar IDE shell, entirely in your
terminal.

> **Status:** early (0.x). Interfaces and keybindings may still change.

## Features

- **Real embedded Neovim** (ext_multigrid) as the editor core — your `init`,
  your plugins, your muscle memory.
- **VSCode-style workbench:** activity bar, side bar, tabbed editor groups,
  bottom panel, and a status bar.
- **Command palette** (`Ctrl+Shift+P`) and **quick open** (`Ctrl+P`).
- **Integrated terminal** (``Ctrl+` ``) with scrollback.
- **Git tools:** branches / remotes / stashes, file history, and a **commit
  graph** with branch/merge connectors, plus per-commit diffs — opened as
  scrollable tabs, not overlays.
- **Theme** that follows your terminal's light/dark background.

## Requirements

- **Neovim** (`nvim`) on your `PATH`. scrivo bundles its own config and plugins
  but spawns your installed `nvim` binary. Neovim 0.10+ is recommended.
- A terminal with 256-color / truecolor support.

## Install

### Prebuilt binary (GitHub Releases)

Download the binary for your platform from the
[latest release](https://github.com/igarinpiano/scrivo/releases/latest), then:

```sh
chmod +x scrivo-*
mv scrivo-* /usr/local/bin/scrivo
```

### npm

```sh
npm install -g scrivo
```

The install step downloads the matching prebuilt binary for your platform from
the corresponding GitHub release.

<details>
<summary>Other package managers</summary>

scrivo is published to the npm registry, so any npm-compatible package manager
works the same way — the matching prebuilt binary is downloaded from the
corresponding GitHub release.

**yarn:**

```sh
yarn global add scrivo
```

**pnpm:**

```sh
pnpm add -g scrivo
```

**bun:**

```sh
bun add -g scrivo
```

**deno** (npm compatibility):

```sh
deno install -g npm:scrivo
```

Don't want a global install? You can also run it directly without installing:

```sh
npx -y scrivo     # or: bunx scrivo
```

</details>

### Cargo (crates.io)

```sh
cargo install scrivo
```

### From source

```sh
git clone https://github.com/igarinpiano/scrivo
cd scrivo
cargo build --release
./target/release/scrivo [path]
```

## Usage

```sh
scrivo [path]     # open a file or directory (defaults to the current directory)
```

Key bindings:

| Key            | Action           |
| -------------- | ---------------- |
| `Ctrl+P`       | Go to file       |
| `Ctrl+Shift+P` | Command palette  |
| ``Ctrl+` ``    | Toggle terminal  |
| `Ctrl+W`       | Close tab        |
| `Ctrl+Q`       | Quit             |

## License

Licensed under the Apache License, Version 2.0 — see [LICENSE](LICENSE).

scrivo bundles third-party components (including vendored Neovim plugins under
`assets/nvim/`); their licenses and attributions are listed in [NOTICE](NOTICE).
