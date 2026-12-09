//! What the server tells clients during discovery or initialization, and the skill it installs.
//!
//! `instructions` is the one channel that reaches any MCP client without installing anything, so
//! the working rules live here. The skill (`skills/fm-scoutr-analysis/SKILL.md`) carries the
//! longer method; `fm-mcp setup` installs the copy compiled into this binary.

/// The MCP server's instructions for both protocol revisions.
pub const INSTRUCTIONS: &str = "\
fm-scoutr reads Football Manager saves (save_* tools: a snapshot with the database's full truth) \
and drives the running game (game_* tools: live, as the game shows it).

Working rules:
1. Fog of war: before starting an analysis, ask the user whether the fog of war \
is on (only what the game shows: game_* reads, ranges, no current or potential ability) or off \
(save_* player data as well). Pass their answer as fog_of_war on each tool that accepts it. \
In the legacy protocol, record it for the session with server_fog_of_war_set. save_squad_list, \
save_squad_analyze, save_transfers_search, save_squad_planner_read, save_staff_list, \
save_staff_search and save_youth_and_loans_list return ability and require the choice \"off\". \
With the fog on, \
save_tactics_read, save_finances_read and save_facilities_read read the managed club only: \
an explicit club argument requires fog off. Avoid generic table and catalog reads when \
analysing with the fog on, since they can expose raw saved fields.
2. Read before you assume: every claim about the user's career comes from a tool result in this \
conversation, and every change starts by reading the current value with the matching read tool.
3. Change only with agreement: show each change as current value -> new value and wait for the \
user's yes. Every writing tool (read_only: false) takes `apply` with default `false`: calling it \
without `apply: true` previews the action. Match substitutions and tactical previews can stage pending \
changes in the match panel. When a batch preview returns `planned_count`, pass it back as \
`expect` with `apply: true`. On game_inbox_open_action, dialog_accept controls the response \
to a dialog. Guarded live writes require a known non-match state. Saving, \
continuing, playing a match, spending money and ending a \
contract each need their own yes, unless the user gave a standing instruction that covers them \
(\"play on until the window closes\"); stop at the first thing it does not cover.
4. Read back: after a change, read it again and report what the game now shows.
5. Name the source: say whether a number came from the save (and its date) or the live game, and \
keep ranges and gaps as the tools returned them.

server_status reports which backends answer; `fm-mcp doctor` in a terminal explains a backend \
that does not.";

/// The tools that return or rank by current and potential ability: out of bounds with the fog of
/// war on.
pub const FULL_TRUTH_TOOLS: [&str; 7] = [
    "save_squad_list",
    "save_squad_analyze",
    "save_transfers_search",
    "save_squad_planner_read",
    "save_staff_list",
    "save_staff_search",
    "save_youth_and_loans_list",
];

/// The analysis skill as this binary was built with it.
pub const SKILL: &str = include_str!("../../../skills/fm-scoutr-analysis/SKILL.md");

/// The folder name the skill is installed under.
pub const SKILL_NAME: &str = "fm-scoutr-analysis";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::TOOLS;

    /// Every `save_*`, `game_*` or `desktop_*` word in a text.
    fn tool_names(text: &str) -> Vec<String> {
        text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|word| {
                ["save_", "game_", "desktop_"]
                    .iter()
                    .any(|prefix| word.starts_with(prefix) && word.len() > prefix.len())
            })
            .map(str::to_string)
            .collect()
    }

    fn assert_all_registered(text: &str, what: &str) {
        let missing: Vec<String> = tool_names(text)
            .into_iter()
            .filter(|name| !TOOLS.iter().any(|tool| tool.name == name))
            .collect();
        assert!(
            missing.is_empty(),
            "{what} names unknown tools: {missing:?}"
        );
    }

    #[test]
    fn initialize_sends_the_instructions() {
        let result = crate::initialize_result(&crate::Policy::default());
        assert_eq!(result["instructions"], INSTRUCTIONS);
    }

    #[test]
    fn the_instructions_name_only_registered_tools() {
        assert_all_registered(INSTRUCTIONS, "INSTRUCTIONS");
    }

    #[test]
    fn the_skill_names_only_registered_tools() {
        assert_all_registered(SKILL, "SKILL.md");
    }

    #[test]
    fn the_skill_is_named_as_it_is_installed() {
        assert!(SKILL.starts_with("---\n"));
        assert!(SKILL.contains(&format!("\nname: {SKILL_NAME}\n")));
    }

    #[test]
    fn the_server_and_the_skill_agree_on_the_full_truth_tools() {
        let fog_on_row = SKILL
            .lines()
            .find(|line| line.starts_with("| **On** |"))
            .expect("the skill's fog-on row");
        let out_of_bounds = fog_on_row.rsplit('|').nth(1).unwrap();
        for name in FULL_TRUTH_TOOLS {
            assert!(
                TOOLS.iter().any(|tool| tool.name == name),
                "{name} is not a tool"
            );
            assert!(
                INSTRUCTIONS.contains(name),
                "{name} missing from INSTRUCTIONS"
            );
            assert!(
                out_of_bounds.contains(name),
                "{name} missing from the skill's fog-on row"
            );
        }
        assert_eq!(tool_names(out_of_bounds).len(), FULL_TRUTH_TOOLS.len());
    }
}
