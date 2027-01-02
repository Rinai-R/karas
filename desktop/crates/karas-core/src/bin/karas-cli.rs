//! Karas's commands for agents and scripts on Windows. Shells there neither wait for a program with a
//! window nor show what it says, so the commands are in one without.

use anyhow::anyhow;
use karas_core::cli::{HELP, run, tell};
use karas_core::system::window::ask;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    tell(match (run(&args), args.first().map(String::as_str)) {
        (Some(answer), _) => answer,
        (None, None) => Ok(HELP.to_string()),
        // Only the window knows what it can do.
        (None, Some("app")) => ask(&args),
        (None, Some(other)) => Err(anyhow!("unknown command {other:?}\n\n{HELP}")),
    });
}
