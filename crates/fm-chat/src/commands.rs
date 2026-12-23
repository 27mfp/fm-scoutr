//! The `/` menu: Scoutr's own commands, which expand to a question, and the few of the agent's
//! own commands the Chat passes on.
//!
//! Claude advertises about a hundred commands and Codex about a hundred and fifty; some change
//! permissions, the mode or the working directory. So only the agent commands named here are
//! offered, never "all but a few".

use super::acp::AvailableCommand;

/// The agent commands the Chat offers when the agent advertises them: they only manage the
/// conversation's own context.
pub const AGENT_COMMANDS: &[&str] = &["compact", "context", "usage", "cost"];

/// A Scoutr command: `/name` sends `prompt` (in the window's language) as the question.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ScoutrCommand {
    pub name: &'static str,
    pub label_en: &'static str,
    pub label_pt: &'static str,
    pub prompt_en: &'static str,
    pub prompt_pt: &'static str,
}

pub const SCOUTR_COMMANDS: &[ScoutrCommand] = &[
    ScoutrCommand {
        name: "squad",
        label_en: "Squad summary",
        label_pt: "Resumo do plantel",
        prompt_en: "Summarise my squad: strengths, weak positions, contracts ending soon and injuries.",
        prompt_pt: "Resume o meu plantel: pontos fortes, posições fracas, contratos a acabar e lesões.",
    },
    ScoutrCommand {
        name: "opponent",
        label_en: "Next opponent",
        label_pt: "Próximo adversário",
        prompt_en: "Brief me on my next opponent: their form, likely line-up and how to set up against them.",
        prompt_pt: "Faz-me o briefing do próximo adversário: forma, provável onze e como jogar contra ele.",
    },
    ScoutrCommand {
        name: "renew",
        label_en: "Who to renew",
        label_pt: "Quem renovar",
        prompt_en: "Which contracts should I renew first, and which players should I let go?",
        prompt_pt: "Que contratos devo renovar primeiro, e que jogadores devo deixar sair?",
    },
    ScoutrCommand {
        name: "finances",
        label_en: "Finances",
        label_pt: "Finanças",
        prompt_en: "How are the club's finances, and how much can I spend on transfers and wages?",
        prompt_pt: "Como estão as finanças do clube, e quanto posso gastar em transferências e salários?",
    },
];

/// The agent's advertised commands that the Chat passes on.
pub fn allowed_agent_commands(advertised: &[AvailableCommand]) -> Vec<AvailableCommand> {
    advertised
        .iter()
        .filter(|command| AGENT_COMMANDS.contains(&command.name.as_str()))
        .cloned()
        .collect()
}

/// The commands whose name starts with what follows the `/` the user typed.
pub fn matching<'a>(typed: &str, agent: &'a [AvailableCommand]) -> Vec<Match<'a>> {
    let typed = typed.trim_start_matches('/').to_lowercase();
    let scoutr = SCOUTR_COMMANDS
        .iter()
        .filter(|command| command.name.starts_with(&typed))
        .map(Match::Scoutr);
    let own = agent
        .iter()
        .filter(|command| command.name.to_lowercase().starts_with(&typed))
        .map(Match::Agent);
    scoutr.chain(own).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Match<'a> {
    Scoutr(&'static ScoutrCommand),
    Agent(&'a AvailableCommand),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(name: &str) -> AvailableCommand {
        AvailableCommand::new(name, "")
    }

    #[test]
    fn only_listed_agent_commands_pass() {
        let advertised: Vec<_> = [
            "compact",
            "permissions",
            "plan",
            "add-dir",
            "context",
            "init",
        ]
        .into_iter()
        .map(command)
        .collect();
        let names: Vec<_> = allowed_agent_commands(&advertised)
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(names, ["compact", "context"]);
    }

    #[test]
    fn typing_narrows_both_lists() {
        let agent = vec![command("compact"), command("context")];
        assert_eq!(matching("/", &agent).len(), SCOUTR_COMMANDS.len() + 2);
        assert_eq!(
            matching("/co", &agent),
            [Match::Agent(&agent[0]), Match::Agent(&agent[1])]
        );
        assert_eq!(
            matching("squ", &agent),
            [Match::Scoutr(&SCOUTR_COMMANDS[0])]
        );
    }
}
