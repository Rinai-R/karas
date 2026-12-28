# Karas

A native macOS app in Rust and GPUI. All code is in `native/karas-gpui`:

- `crates/karas-core`: `herdr-core` client, transcripts, settings, bots and workspaces. No UI.
- `crates/karas-gpui`: windows and views.

Sessions and terminals live in `herdr-core`, reached over its Unix socket. Karas never starts its own terminal backend.

# Checks

From `native/karas-gpui`:

- `cargo test -p karas-core -p karas-gpui`
- `./package-macos.sh` builds `dist/Karas.app`

Verify UI changes in the running app, not only with tests. Set `KARAS_CONFIG_HOME` to a temporary directory so a test run doesn't touch real settings. Never quit or restart the Karas window the user has open: unsent drafts exist only in memory.

# Rules

- Tests are the exception. Add one for parsers, persistence, and logic where a silent regression is costly.
- Comments explain why, in one line where possible.
- Interface text needs English and Simplified Chinese through `tr`.
- Screenshots use demo data only, never real conversations.
