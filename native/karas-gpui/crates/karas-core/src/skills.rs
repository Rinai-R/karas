//! What Karas teaches the agents it starts. An agent is only told that a skill exists; it reads
//! the text with `Karas skill <name>` when it needs it. Nothing is written to the agents' own
//! skill folders.

use anyhow::{Result, bail};

use crate::config::{SkillsConfig, load_config};
use crate::{topic_cli, workspace_cli};

pub struct Skill {
    pub id: &'static str,
    /// When an agent should read it.
    about: &'static str,
    text: &'static str,
    enabled: fn(&SkillsConfig) -> bool,
}

pub const SKILLS: &[Skill] = &[
    Skill {
        id: "openui",
        about: "show cards, tables, charts and forms the user can fill in, right in your answer",
        text: include_str!("../skills/openui.md"),
        enabled: |s| s.openui,
    },
    Skill {
        id: "diagrams",
        about: "draw Mermaid diagrams, SVG, formulas and pictures in your answer",
        text: include_str!("../skills/diagrams.md"),
        enabled: |s| s.diagrams,
    },
    Skill {
        id: "workspace",
        about: "create and arrange the sidebar's workspaces, start sessions in one, or open and \
                close parts of the window for the user",
        text: workspace_cli::HELP,
        enabled: |s| s.workspace,
    },
    Skill {
        id: "topic",
        about: "group chats for jobs in which several agents have to know what the others found",
        text: topic_cli::HELP,
        enabled: |s| s.topic,
    },
];

/// What an agent started by Karas is told, `None` if every skill is off. Only bots and those they
/// brought into a topic have a use for topics.
pub fn agent_note(on: &SkillsConfig, topics: bool) -> Option<String> {
    let karas = workspace_cli::own_command()?;
    let list: Vec<String> = SKILLS
        .iter()
        .filter(|s| (s.enabled)(on) && (topics || s.id != "topic"))
        .map(|s| format!("- {}: {}", s.id, s.about))
        .collect();
    (!list.is_empty()).then(|| {
        format!(
            "You run inside Karas, a desktop app that shows this conversation. It has skills for \
             you. Before using one, read it with `{karas} skill <name>`. Where a skill says \
             `Karas`, run {karas}.\n{}",
            list.join("\n")
        )
    })
}

/// Runs the command with the arguments after `skill` and returns what it prints.
pub fn run(args: &[String]) -> Result<String> {
    show(args, &load_config().0.skills)
}

fn show(args: &[String], on: &SkillsConfig) -> Result<String> {
    let Some(id) = args.first().filter(|a| !matches!(a.as_str(), "help" | "--help" | "-h")) else {
        let list = SKILLS.iter().map(|s| {
            let off = if (s.enabled)(on) { "" } else { " (off)" };
            format!("{}{off}: {}", s.id, s.about)
        });
        return Ok(format!("Usage: Karas skill <name>\n\n{}", list.collect::<Vec<_>>().join("\n")));
    };
    match SKILLS.iter().find(|s| s.id == *id) {
        Some(skill) if (skill.enabled)(on) => Ok(skill.text.trim_end().to_string()),
        Some(_) => bail!("the user turned the skill {id:?} off"),
        None => bail!("there is no skill {id:?}; run `skill` for the list"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::openui::parse_openui;

    #[test]
    fn agents_only_hear_of_skills_that_are_on() {
        let mut on = SkillsConfig { openui: false, ..Default::default() };
        let note = agent_note(&on, true).unwrap();
        assert!(!note.contains("- openui") && note.contains("- diagrams") && note.contains("- topic"));
        assert!(!agent_note(&on, false).unwrap().contains("- topic"));
        assert!(show(&["openui".to_string()], &on).is_err());
        assert!(show(&["diagrams".to_string()], &on).unwrap().contains("flowchart"));
        on = SkillsConfig { openui: false, diagrams: false, workspace: false, topic: false };
        assert_eq!(agent_note(&on, true), None);
    }

    #[test]
    fn the_examples_agents_copy_are_valid() {
        let text = include_str!("../skills/openui.md");
        let blocks: Vec<&str> =
            text.split("```openui\n").skip(1).map(|b| b.split("```").next().unwrap()).collect();
        assert_eq!(blocks.len(), 2);
        for block in blocks {
            parse_openui(block).unwrap();
        }
    }
}
