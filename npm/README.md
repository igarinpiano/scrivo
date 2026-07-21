# scrivo (npm)

A terminal-native, VSCode-like IDE built on an embedded Neovim.

```sh
npm install -g scrivo
scrivo [path]
```

Installing runs a postinstall step that downloads the matching prebuilt binary
for your platform (macOS / Linux, x64 / arm64) from the corresponding
[GitHub release](https://github.com/igarinpiano/scrivo/releases). If no prebuilt
binary exists for your platform, install with `cargo install scrivo` or build
from source instead.

**Requires** the `nvim` (Neovim) binary on your `PATH` at runtime.

See the [project README](https://github.com/igarinpiano/scrivo#readme) for
features, key bindings, and details.

Licensed under Apache-2.0.
