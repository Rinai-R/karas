pub mod activity;
pub mod config;
pub mod herdr;
pub mod i18n;
pub mod models;
pub mod openui;
pub mod prompt;
pub mod skills;
pub mod topic;
pub mod topic_cli;
pub mod transcript;
pub mod workspace;
pub mod workspace_cli;
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
