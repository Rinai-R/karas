# Karas for macOS

The Karas desktop app, written in Rust with GPUI and `libghostty-vt`.

## Requirements

- A Mac with the Xcode Command Line Tools
- [rustup](https://rustup.rs), which installs the toolchain pinned in [`rust-toolchain.toml`](rust-toolchain.toml)
- `herdr-core` from [Herdr](https://herdr.dev), running. Check it with `hc server status`.

The first build downloads a prebuilt `libghostty-vt` and checks its hash. To link your own copy instead, set `GHOSTTY_VT_LIB_DIR` to the directory containing `libghostty-vt.a`.

## Build

```bash
cargo run --release --bin Karas             # run from source
cargo test -p karas-core -p karas-gpui      # test
./package-macos.sh                          # build dist/Karas.app and a zip
```

The packaged app is ad-hoc signed and not notarized.

## Settings

Karas reads `~/.config/karas/settings.jsonc` and applies changes when the file is saved. If the file has an error, the last working settings stay in use. Previous versions can be restored from the settings page.

```jsonc
{
  "language": "system", // system, en, zh
  "appearance": "dark", // system, light, dark
  "theme": "herdr",
  "window": { "material": "none", "opacity": 0.78 }, // none, sidebar, frosted, glass, glass-clear
  "ui": { "font": "System", "fontSize": 13 },
  "chat": {
    "fontSize": 13,
    "expand": { "thinking": false, "read": false, "edit": false, "bash": false, "other": false }
  },
  "sidebar": { "width": 266 },
  "terminal": { "font": "JetBrains Mono", "fontSize": 14, "lineHeight": 1.25, "fontWeight": 400 },
  "paneGap": 8, // 0, 4, 8, 12
  "voice": { "enabled": false, "language": "zh-CN", "mode": "hold" } // hold, toggle
}
```

| Variable             | Purpose                                                                              |
| -------------------- | ------------------------------------------------------------------------------------ |
| `KARAS_CONFIG_HOME`  | Keep settings, bots and workspaces in another directory                              |
| `HC_TERMINAL_SOCKET` | `herdr-core` socket. The default is `~/.local/state/herdr-core/default/default.sock` |

## Workspaces from the command line

Sessions and scripts can arrange the sidebar with the app's own binary:

```bash
dist/Karas.app/Contents/MacOS/Karas workspace help
```

## Layout

- `crates/karas-core`: `herdr-core` client, transcripts, settings, bots and workspaces
- `crates/karas-gpui`: the app's windows and views
