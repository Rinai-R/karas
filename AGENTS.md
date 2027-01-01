# Karas

A native macOS app in Rust and GPUI. All code is in `desktop`:

- `crates/karas-core`: `herdr-core` client, transcripts, settings, bots and workspaces. No UI.
- `crates/karas-gpui`: windows and views.

Modules are in directories by what they are about, listed in `desktop/README.md` under Layout. A new module goes into one of them, not beside `lib.rs` or `main.rs`, and its directory's `mod.rs` declares it.

Sessions and terminals live in `herdr-core`, reached over its Unix socket. Karas starts, installs and updates it with its own tools (`core_setup.rs`), but never bundles one or starts another terminal backend.

# Checks

From `desktop`:

- `cargo test -p karas-core -p karas-gpui`
- `./package-macos.sh` builds `dist/Karas.app`, `./package-macos.sh dev` builds `dist/Karas Dev.app`

Only the packaged Karas uses `~/.config/karas`. Every other build is Karas Dev, with `~/.config/karas-dev`. Run `./package-macos.sh install`, which replaces the Karas the user works in, only when they ask for it.

The end-to-end tests in `crates/karas-gpui/src/app/e2e` work the real app with mouse and keyboard in an offscreen window, against a fake `herdr-core` on a real socket. Each leaves a screenshot in `target/e2e`. Give elements a test points at their id with `.key(…)`.

Verify UI changes in the running app, not only with tests. Set `KARAS_CONFIG_HOME` to a temporary directory so a test run doesn't touch real settings. Never quit or restart the Karas window the user has open: unsent drafts exist only in memory.

# Rules

- A bug the user reported gets an end-to-end test. Other tests are the exception. Add one for parsers, persistence, and logic where a silent regression is costly.
- Comments explain why, in one line where possible.
- Interface text needs English and Simplified Chinese through `tr`.
- Screenshots use demo data only, never real conversations.
- Follow the rules in [`docs/design.md`](docs/design.md) for anything the user sees. A new view, layout, set of icons or motion is designed and reviewed across as it says, and the owner picks, before it is built.
- A pull request that changes what the user sees, on the desktop or the phone, must show it before and after, as [`CONTRIBUTING.md`](.github/CONTRIBUTING.md#screenshots) says. Take the "before" ahead of the change. Without both, don't open it or call it ready.
