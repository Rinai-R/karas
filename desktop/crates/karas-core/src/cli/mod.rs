//! The commands that agents and scripts run, as `Karas workspace`.

pub mod memory_cli;
pub mod topic_cli;
pub mod workspace_cli;

pub const HELP: &str = "\
Karas shows and starts sessions of coding agents. Without a command it opens its window.

Usage: Karas <command>

  workspace   arrange the sidebar's workspaces, and start sessions in one
  topic       group chats of agents
  memory      what a bot keeps between its sessions
  trigger     wake a bot from a script
  skill       what agents can learn about Karas
  app         tell the open window to do something

`Karas <command> help` has the rest.";

/// Runs the command these arguments begin with and gives what it prints. `None` if it is none of
/// those that do without the window.
pub fn run(args: &[String]) -> Option<anyhow::Result<String>> {
    let (command, rest) = args.split_first()?;
    Some(match command.as_str() {
        "workspace" => workspace_cli::run(rest),
        "topic" => topic_cli::run(rest),
        "memory" => memory_cli::run(rest),
        "trigger" => crate::bots::triggers::run(rest),
        "skill" => crate::agents::skills::run(rest),
        "help" | "--help" | "-h" => Ok(HELP.to_string()),
        _ => return None,
    })
}

/// Prints what a command gave. Ends the program if it failed.
pub fn tell(answer: anyhow::Result<String>) {
    match answer {
        Ok(text) => println!("{text}"),
        Err(err) => {
            eprintln!("{err:#}");
            std::process::exit(crate::bots::triggers::exit_code(&err));
        }
    }
}
