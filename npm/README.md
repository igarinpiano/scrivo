# scrivo (npm)

A terminal-native, VSCode-like IDE built on an embedded Neovim.

```sh
npm install -g scrivo
scrivo [path]
```

Installing runs a postinstall step that downloads the matching prebuilt binary
for your platform (macOS / Linux / Windows, x64 / arm64) from the corresponding
[GitHub release](https://github.com/igarinpiano/scrivo/releases). If no prebuilt
binary exists for your platform, install with `cargo install scrivo` or build
from source instead.

## Other package managers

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

**Requires** the `nvim` (Neovim) binary on your `PATH` at runtime.

See the [project README](https://github.com/igarinpiano/scrivo#readme) for
features, key bindings, and details.

Licensed under Apache-2.0.
