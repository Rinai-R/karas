//! Karas's commands for agents and scripts on Windows. Shells there neither wait for a program with a
//! window nor show what it says, so the commands are in one without.

use anyhow::anyhow;
use karas_core::cli::{HELP, run, tell};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    tell(match (run(&args), args.first().map(String::as_str)) {
        (Some(answer), _) => answer,
        (None, None) => Ok(HELP.to_string()),
        (None, Some("app")) => Err(anyhow!("on Windows the window can't be told what to do yet")),
        (None, Some(other)) => Err(anyhow!("unknown command {other:?}\n\n{HELP}")),
    });
}
