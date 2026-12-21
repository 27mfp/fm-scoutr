//! A conversation as the Chat panel shows it: a list of entries built from what the agent streams.
//!
//! The agent sends `session/update` notifications one small piece at a time: a few words of the
//! answer, a tool call and then its status, a usage count. [`Thread`] folds them into entries the
//! panel can draw (a question, a thought, a group of Scoutr calls, a foreign call, an answer, a
//! plan, a proposal, a permission request, an error) and says which entries changed, so the
//! panel's list re-measures only those.
//!
//! Nothing here knows about GPUI or the process; the tests feed it lines from real traces.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::acp::{
    ContentBlock, PermissionOptionKind, PlanEntryStatus, PromptResponse, RequestId,
    RequestPermissionRequest, SessionUpdate, StopReason, ToolCall, ToolCallContent, ToolCallStatus,
    ToolCallUpdate,
};
use super::guard::Seen;
use super::propose::{self, Proposal};

/// One thing the panel draws.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    /// What the user typed.
    Question { text: String },
    /// The agent's reasoning, when it streams it.
    Thought { text: String },
    /// Scoutr tool calls that came one after another.
    Tools { calls: Vec<Call> },
    /// A call to a tool that is not Scoutr's, always on its own line.
    Foreign {
        id: String,
        title: String,
        state: ForeignState,
    },
    /// The agent's answer, as Markdown.
    Answer { text: String },
    /// The agent's plan for the turn; a newer plan in the same turn replaces it.
    Plan { steps: Vec<Step> },
    /// A change the agent proposed through `chat_propose`.
    Proposal { call: String, proposal: Proposal },
    /// A Scoutr tool the agent wants to run, waiting for the user.
    Permission(Permission),
    /// Something failed: a request, the agent, the connection.
    Error { text: String },
    /// The turn ended for a reason the user should see (cancelled, refused, out of tokens).
    Ended { reason: Ending },
}

/// One Scoutr tool call in a group.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub id: String,
    /// The registry's tool name.
    pub tool: String,
    /// The registry's title for it.
    pub title: String,
    /// The call's main arguments, shortened.
    pub detail: String,
    pub state: CallState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallState {
    Running,
    Done,
    Failed,
}

/// What became of a call to a tool that is not Scoutr's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForeignState {
    /// The agent reported it; nothing has stopped or finished it yet.
    Attempted,
    /// The client refused or stopped it, or the agent's own fence denied it.
    Blocked,
    /// It finished: it ran without asking before anything could stop it.
    Ran,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub text: String,
    pub state: StepState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Pending,
    Active,
    Done,
}

/// A permission request for one of Scoutr's tools.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Permission {
    pub request: RequestId,
    pub tool: String,
    pub title: String,
    pub detail: String,
    pub options: Vec<Choice>,
    /// The name of the option the user picked, or `None` while it waits. A request the turn
    /// cancelled is answered with no option.
    pub answer: Option<Answer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub name: String,
    pub kind: ChoiceKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChoiceKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Answer {
    Picked { name: String, allowed: bool },
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ending {
    Cancelled,
    Refused,
    OutOfTokens,
    TooManySteps,
}

/// Which entries changed: `removed` entries from `start` were replaced by `inserted` new ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Splice {
    pub start: usize,
    pub removed: usize,
    pub inserted: usize,
}

/// Where a tool call's entry is.
#[derive(Clone, Copy, Debug)]
enum Slot {
    Group { entry: usize, call: usize },
    Foreign { entry: usize },
}

/// A conversation's entries and what the client needs to keep folding updates into them.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Thread {
    pub entries: Vec<Entry>,
    /// The title the agent gave the session.
    pub title: Option<String>,
    /// Tokens in the context window, and its size, from the latest `usage_update`.
    pub usage: Option<(u64, u64)>,
    #[serde(skip)]
    server: String,
    #[serde(skip)]
    seen: HashMap<String, Seen>,
    #[serde(skip)]
    slots: HashMap<String, Slot>,
    /// Where the current turn's entries start, so a plan replaces only this turn's plan.
    #[serde(skip)]
    turn_start: usize,
}

impl Thread {
    /// An empty conversation whose Scoutr tools come from MCP server `server`.
    pub fn new(server: &str) -> Self {
        Self {
            server: server.to_owned(),
            ..Self::default()
        }
    }

    /// A conversation the store kept. Tool calls are not followed any more: their turns ended.
    pub fn restore(server: &str, title: Option<String>, entries: Vec<Entry>) -> Self {
        let turn_start = entries.len();
        Self {
            entries,
            title,
            turn_start,
            ..Self::new(server)
        }
    }

    /// The entries worth keeping: a permission request still waiting is dropped, since the
    /// agent that asked will be gone.
    pub fn kept_entries(&self) -> Vec<Entry> {
        self.entries
            .iter()
            .filter(|entry| !matches!(entry, Entry::Permission(p) if p.answer.is_none()))
            .cloned()
            .collect()
    }

    /// The first question, for a conversation that has no title from the agent.
    pub fn first_question(&self) -> Option<&str> {
        self.entries.iter().find_map(|entry| match entry {
            Entry::Question { text } => Some(text.as_str()),
            _ => None,
        })
    }

    /// Start a turn with the user's question.
    pub fn ask(&mut self, text: &str) -> Splice {
        self.turn_start = self.entries.len();
        self.push(Entry::Question {
            text: text.to_owned(),
        })
    }

    /// Fold one `session/update` in. `None` when nothing the panel draws changed.
    pub fn apply(&mut self, update: &SessionUpdate) -> Option<Splice> {
        match update {
            SessionUpdate::AgentMessageChunk(chunk) => {
                let text = chunk_text(&chunk.content)?;
                Some(self.extend_text(text, false))
            }
            SessionUpdate::AgentThoughtChunk(chunk) => {
                let text = chunk_text(&chunk.content)?;
                Some(self.extend_text(text, true))
            }
            SessionUpdate::ToolCall(call) => self.tool_call(call),
            SessionUpdate::ToolCallUpdate(update) => self.tool_call_update(update),
            SessionUpdate::Plan(plan) => {
                let steps = plan
                    .entries
                    .iter()
                    .map(|entry| Step {
                        text: entry.content.clone(),
                        state: match entry.status {
                            PlanEntryStatus::InProgress => StepState::Active,
                            PlanEntryStatus::Completed => StepState::Done,
                            _ => StepState::Pending,
                        },
                    })
                    .collect();
                Some(self.set_plan(steps))
            }
            SessionUpdate::UsageUpdate(usage) => {
                self.usage = Some((usage.used, usage.size));
                None
            }
            SessionUpdate::SessionInfoUpdate(info) => {
                if let Some(title) = info.title.value() {
                    let title = title.trim();
                    if !title.is_empty() {
                        self.title = Some(title.to_owned());
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// The client refused or stopped a call that is not Scoutr's.
    pub fn blocked(&mut self, call: &ToolCallUpdate) -> Splice {
        let id = call.tool_call_id.0.to_string();
        let title = self
            .seen
            .get(&id)
            .and_then(|seen| seen.title.clone())
            .or_else(|| call.fields.title.clone())
            .unwrap_or_default();
        match self.slots.get(&id).copied() {
            Some(Slot::Foreign { entry }) => {
                if let Entry::Foreign { state, .. } = &mut self.entries[entry] {
                    // A call that already ran stays "ran": stopping the turn did not undo it.
                    if *state != ForeignState::Ran {
                        *state = ForeignState::Blocked;
                    }
                }
                changed(entry)
            }
            _ => {
                let splice = self.push(Entry::Foreign {
                    id: id.clone(),
                    title,
                    state: ForeignState::Blocked,
                });
                self.slots.insert(
                    id,
                    Slot::Foreign {
                        entry: splice.start,
                    },
                );
                splice
            }
        }
    }

    /// A permission request for one of Scoutr's tools, now waiting for the user.
    pub fn permission(
        &mut self,
        request: RequestId,
        params: &RequestPermissionRequest,
        tool: &str,
    ) -> Splice {
        let id = params.tool_call.tool_call_id.0.to_string();
        let seen = self.seen.entry(id.clone()).or_default();
        seen.merge(&params.tool_call);
        let seen = seen.clone();
        let detail = detail(seen.raw_input.as_ref());
        let old_len = self.entries.len();
        let reclass = match self.slots.get(&id).copied() {
            Some(Slot::Foreign { entry }) => match &self.entries[entry] {
                Entry::Foreign { state, .. } => {
                    let state = params
                        .tool_call
                        .fields
                        .status
                        .map(call_state)
                        .unwrap_or_else(|| foreign_to_call_state(*state));
                    Some(self.reclassify_foreign(&id, entry, tool, &seen, state))
                }
                _ => None,
            },
            _ => None,
        };
        let options = params
            .options
            .iter()
            .map(|option| Choice {
                id: option.option_id.0.to_string(),
                name: option.name.clone(),
                kind: match option.kind {
                    PermissionOptionKind::AllowAlways => ChoiceKind::AllowAlways,
                    PermissionOptionKind::RejectOnce => ChoiceKind::RejectOnce,
                    PermissionOptionKind::RejectAlways => ChoiceKind::RejectAlways,
                    _ => ChoiceKind::AllowOnce,
                },
            })
            .collect();
        let pushed = self.push(Entry::Permission(Permission {
            request,
            tool: tool.to_owned(),
            title: tool_title(tool),
            detail,
            options,
            answer: None,
        }));
        match reclass {
            Some(splice) => Splice {
                start: splice.start,
                removed: old_len - splice.start,
                inserted: self.entries.len() - splice.start,
            },
            None => pushed,
        }
    }

    /// Record the user's answer to a permission request; `None` when the turn cancelled it.
    pub fn answer(&mut self, request: &RequestId, option: Option<&str>) -> Option<Splice> {
        let index = self.entries.iter().position(
            |entry| matches!(entry, Entry::Permission(p) if &p.request == request && p.answer.is_none()),
        )?;
        let Entry::Permission(permission) = &mut self.entries[index] else {
            return None;
        };
        let picked = option.and_then(|id| permission.options.iter().find(|choice| choice.id == id));
        permission.answer = Some(match picked {
            Some(choice) => Answer::Picked {
                name: choice.name.clone(),
                allowed: matches!(choice.kind, ChoiceKind::AllowOnce | ChoiceKind::AllowAlways),
            },
            None => Answer::Cancelled,
        });
        Some(changed(index))
    }

    pub fn error(&mut self, text: impl Into<String>) -> Splice {
        self.push(Entry::Error { text: text.into() })
    }

    /// The turn is over. Permission requests still waiting are cancelled, calls still running
    /// are left as they are, and an ending the user should know about gets its own line.
    pub fn ended(&mut self, response: Option<&PromptResponse>) -> Option<Splice> {
        let start = self.entries.len();
        let mut first_changed = None;
        for (index, entry) in self.entries.iter_mut().enumerate() {
            if let Entry::Permission(permission) = entry
                && permission.answer.is_none()
            {
                permission.answer = Some(Answer::Cancelled);
                first_changed.get_or_insert(index);
            }
        }
        let ending = response.and_then(|response| match response.stop_reason {
            StopReason::Cancelled => Some(Ending::Cancelled),
            StopReason::Refusal => Some(Ending::Refused),
            StopReason::MaxTokens => Some(Ending::OutOfTokens),
            StopReason::MaxTurnRequests => Some(Ending::TooManySteps),
            _ => None,
        });
        if let Some(reason) = ending {
            self.entries.push(Entry::Ended { reason });
        }
        let first = first_changed.unwrap_or(start);
        (first < self.entries.len()).then(|| Splice {
            start: first,
            removed: start - first,
            inserted: self.entries.len() - first,
        })
    }

    fn push(&mut self, entry: Entry) -> Splice {
        self.entries.push(entry);
        Splice {
            start: self.entries.len() - 1,
            removed: 0,
            inserted: 1,
        }
    }

    fn extend_text(&mut self, text: &str, thought: bool) -> Splice {
        let last = self.entries.len().checked_sub(1);
        match (self.entries.last_mut(), thought) {
            (Some(Entry::Answer { text: so_far }), false)
            | (Some(Entry::Thought { text: so_far }), true) => {
                so_far.push_str(text);
                changed(last.unwrap_or_default())
            }
            _ if thought => self.push(Entry::Thought {
                text: text.to_owned(),
            }),
            _ => self.push(Entry::Answer {
                text: text.to_owned(),
            }),
        }
    }

    fn set_plan(&mut self, steps: Vec<Step>) -> Splice {
        let existing = self.entries[self.turn_start.min(self.entries.len())..]
            .iter()
            .position(|entry| matches!(entry, Entry::Plan { .. }))
            .map(|offset| self.turn_start + offset);
        match existing {
            Some(index) => {
                self.entries[index] = Entry::Plan { steps };
                changed(index)
            }
            None => self.push(Entry::Plan { steps }),
        }
    }

    fn tool_call(&mut self, call: &ToolCall) -> Option<Splice> {
        let id = call.tool_call_id.0.to_string();
        if self.slots.contains_key(&id) {
            // Some agents send a call twice; treat the repeat as an update.
            let mut fields = super::acp::ToolCallUpdateFields::new()
                .title(call.title.clone())
                .kind(call.kind)
                .status(call.status)
                .raw_input(call.raw_input.clone())
                .raw_output(call.raw_output.clone());
            if !call.content.is_empty() {
                fields = fields.content(call.content.clone());
            }
            fields.name = call.name.clone();
            let mut update = ToolCallUpdate::new(call.tool_call_id.clone(), fields);
            update.meta = call.meta.clone();
            return self.tool_call_update(&update);
        }
        let seen = Seen::from_call(call);
        let splice = match seen.registered_tool_on(&self.server) {
            Some(tool) => self.add_scoutr_call(&id, &tool, &seen, call_state(call.status)),
            None => {
                let splice = self.push(Entry::Foreign {
                    id: id.clone(),
                    title: call.title.clone(),
                    state: foreign_state(call.status),
                });
                self.slots.insert(
                    id.clone(),
                    Slot::Foreign {
                        entry: splice.start,
                    },
                );
                splice
            }
        };
        self.seen.insert(id, seen);
        Some(splice)
    }

    fn add_scoutr_call(&mut self, id: &str, tool: &str, seen: &Seen, state: CallState) -> Splice {
        let call = Call {
            id: id.to_owned(),
            tool: tool.to_owned(),
            title: tool_title(tool),
            detail: detail(seen.raw_input.as_ref()),
            state,
        };
        let last = self.entries.len().checked_sub(1);
        if let (Some(index), Some(Entry::Tools { calls })) = (last, self.entries.last_mut()) {
            calls.push(call);
            self.slots.insert(
                id.to_owned(),
                Slot::Group {
                    entry: index,
                    call: calls.len() - 1,
                },
            );
            return changed(index);
        }
        let splice = self.push(Entry::Tools { calls: vec![call] });
        self.slots.insert(
            id.to_owned(),
            Slot::Group {
                entry: splice.start,
                call: 0,
            },
        );
        splice
    }

    /// Reclassify an `Entry::Foreign` at `entry` into a Scoutr [`Call`] inside `Entry::Tools`,
    /// merging with adjacent `Entry::Tools` groups so consecutive Scoutr calls stay together.
    fn reclassify_foreign(
        &mut self,
        id: &str,
        entry: usize,
        tool: &str,
        seen: &Seen,
        state: CallState,
    ) -> Splice {
        let call = Call {
            id: id.to_owned(),
            tool: tool.to_owned(),
            title: tool_title(tool),
            detail: detail(seen.raw_input.as_ref()),
            state,
        };
        let prev_is_tools = entry > 0
            && entry > self.turn_start
            && matches!(self.entries[entry - 1], Entry::Tools { .. });
        let next_is_tools = entry + 1 < self.entries.len()
            && matches!(self.entries[entry + 1], Entry::Tools { .. });
        match (prev_is_tools, next_is_tools) {
            (false, false) => {
                self.entries[entry] = Entry::Tools { calls: vec![call] };
                self.slots
                    .insert(id.to_owned(), Slot::Group { entry, call: 0 });
                changed(entry)
            }
            (true, false) => {
                let target = entry - 1;
                let Entry::Tools { calls } = &mut self.entries[target] else {
                    unreachable!();
                };
                let call_idx = calls.len();
                calls.push(call);
                self.entries.remove(entry);
                for slot in self.slots.values_mut() {
                    match slot {
                        Slot::Group { entry: e, .. } | Slot::Foreign { entry: e } if *e > entry => {
                            *e -= 1;
                        }
                        _ => {}
                    }
                }
                self.slots.insert(
                    id.to_owned(),
                    Slot::Group {
                        entry: target,
                        call: call_idx,
                    },
                );
                if self.turn_start > entry {
                    self.turn_start -= 1;
                }
                Splice {
                    start: target,
                    removed: 2,
                    inserted: 1,
                }
            }
            (false, true) => {
                let Entry::Tools { calls: next_calls } = self.entries.remove(entry + 1) else {
                    unreachable!();
                };
                let mut calls = Vec::with_capacity(next_calls.len() + 1);
                calls.push(call);
                calls.extend(next_calls);
                self.entries[entry] = Entry::Tools { calls };
                for slot in self.slots.values_mut() {
                    match slot {
                        Slot::Group { entry: e, call: c } if *e == entry + 1 => {
                            *e = entry;
                            *c += 1;
                        }
                        Slot::Group { entry: e, .. } | Slot::Foreign { entry: e }
                            if *e > entry + 1 =>
                        {
                            *e -= 1;
                        }
                        _ => {}
                    }
                }
                self.slots
                    .insert(id.to_owned(), Slot::Group { entry, call: 0 });
                if self.turn_start > entry + 1 {
                    self.turn_start -= 1;
                }
                Splice {
                    start: entry,
                    removed: 2,
                    inserted: 1,
                }
            }
            (true, true) => {
                let target = entry - 1;
                let Entry::Tools { calls: next_calls } = self.entries.remove(entry + 1) else {
                    unreachable!();
                };
                self.entries.remove(entry);
                let Entry::Tools { calls } = &mut self.entries[target] else {
                    unreachable!();
                };
                let call_idx = calls.len();
                calls.push(call);
                let next_offset = calls.len();
                calls.extend(next_calls);
                for slot in self.slots.values_mut() {
                    match slot {
                        Slot::Group { entry: e, call: c } if *e == entry + 1 => {
                            *e = target;
                            *c += next_offset;
                        }
                        Slot::Group { entry: e, .. } | Slot::Foreign { entry: e }
                            if *e > entry + 1 =>
                        {
                            *e -= 2;
                        }
                        _ => {}
                    }
                }
                self.slots.insert(
                    id.to_owned(),
                    Slot::Group {
                        entry: target,
                        call: call_idx,
                    },
                );
                if self.turn_start > entry + 1 {
                    self.turn_start -= 2;
                } else if self.turn_start > entry {
                    self.turn_start -= 1;
                }
                Splice {
                    start: target,
                    removed: 3,
                    inserted: 1,
                }
            }
        }
    }

    fn tool_call_update(&mut self, update: &ToolCallUpdate) -> Option<Splice> {
        let id = update.tool_call_id.0.to_string();
        let seen = self.seen.entry(id.clone()).or_default();
        seen.merge(update);
        let seen = seen.clone();
        let Some(slot) = self.slots.get(&id).copied() else {
            // An update for a call never announced: announce it now.
            let title = seen.title.clone().unwrap_or_default();
            let status = update.fields.status.unwrap_or(ToolCallStatus::InProgress);
            let call = ToolCall::new(update.tool_call_id.clone(), title)
                .status(status)
                .raw_input(seen.raw_input.clone());
            let mut call = call;
            call.kind = seen.kind.unwrap_or_default();
            call.name = seen.name.clone();
            call.meta = seen.meta.clone();
            return self.tool_call(&call);
        };
        match slot {
            Slot::Foreign { entry } => {
                if let Some(tool) = seen.registered_tool_on(&self.server) {
                    let old_len = self.entries.len();
                    let Entry::Foreign {
                        state: prev_state, ..
                    } = &self.entries[entry]
                    else {
                        return None;
                    };
                    let state = update
                        .fields
                        .status
                        .map(call_state)
                        .unwrap_or_else(|| foreign_to_call_state(*prev_state));
                    let splice = self.reclassify_foreign(&id, entry, &tool, &seen, state);
                    let proposal = (state == CallState::Done && tool == propose::NAME)
                        .then(|| result_text(update).and_then(|text| propose::parse_result(&text)))
                        .flatten();
                    if let Some(proposal) = proposal {
                        self.entries.push(Entry::Proposal { call: id, proposal });
                        return Some(Splice {
                            start: splice.start,
                            removed: old_len - splice.start,
                            inserted: self.entries.len() - splice.start,
                        });
                    }
                    return Some(splice);
                }
                let Entry::Foreign { title, state, .. } = &mut self.entries[entry] else {
                    return None;
                };
                if let Some(new_title) = &update.fields.title {
                    title.clone_from(new_title);
                }
                if let Some(status) = update.fields.status {
                    let next = foreign_state(status);
                    // Once blocked, a later "failed" or "completed" does not change the line.
                    if *state == ForeignState::Attempted || next == ForeignState::Ran {
                        *state = next;
                    }
                }
                Some(changed(entry))
            }
            Slot::Group { entry, call } => {
                let old_len = self.entries.len();
                let Entry::Tools { calls } = &mut self.entries[entry] else {
                    return None;
                };
                let this = &mut calls[call];
                if let Some(status) = update.fields.status {
                    this.state = call_state(status);
                }
                if update.fields.raw_input.is_some() {
                    this.detail = detail(seen.raw_input.as_ref());
                }
                let finished = update.fields.status == Some(ToolCallStatus::Completed);
                let proposal = (finished && this.tool == propose::NAME)
                    .then(|| result_text(update).and_then(|text| propose::parse_result(&text)))
                    .flatten();
                if let Some(proposal) = proposal {
                    self.entries.push(Entry::Proposal { call: id, proposal });
                }
                Some(Splice {
                    start: entry,
                    removed: old_len - entry,
                    inserted: self.entries.len() - entry,
                })
            }
        }
    }
}

fn changed(index: usize) -> Splice {
    Splice {
        start: index,
        removed: 1,
        inserted: 1,
    }
}

fn chunk_text(content: &ContentBlock) -> Option<&str> {
    match content {
        ContentBlock::Text(text) => Some(text.text.as_str()),
        _ => None,
    }
}

fn call_state(status: ToolCallStatus) -> CallState {
    match status {
        ToolCallStatus::Completed => CallState::Done,
        ToolCallStatus::Failed => CallState::Failed,
        _ => CallState::Running,
    }
}

fn foreign_state(status: ToolCallStatus) -> ForeignState {
    match status {
        ToolCallStatus::Completed => ForeignState::Ran,
        ToolCallStatus::Failed => ForeignState::Blocked,
        _ => ForeignState::Attempted,
    }
}

fn foreign_to_call_state(state: ForeignState) -> CallState {
    match state {
        ForeignState::Attempted => CallState::Running,
        ForeignState::Ran => CallState::Done,
        ForeignState::Blocked => CallState::Failed,
    }
}

/// The registry's title for a Scoutr tool, else its name.
pub fn tool_title(tool: &str) -> String {
    if tool == propose::NAME {
        return "Propose a change".to_owned();
    }
    fm_mcp::tools::find(tool)
        .map(|known| known.title.to_owned())
        .unwrap_or_else(|| tool.to_owned())
}

/// The call's main arguments, shortened: Codex nests them under `arguments`, Antigravity gives
/// only a summary, Claude gives them as they are.
fn detail(input: Option<&Value>) -> String {
    let Some(input) = input else {
        return String::new();
    };
    if let Some(summary) = input.get("toolSummary").and_then(Value::as_str) {
        return shorten(summary, 80);
    }
    let arguments = match (input.get("server"), input.get("arguments")) {
        (Some(_), Some(arguments)) => arguments,
        _ => input,
    };
    let Some(object) = arguments.as_object() else {
        return String::new();
    };
    object
        .iter()
        .filter(|(key, _)| key.as_str() != "fog_of_war")
        .filter_map(|(_, value)| match value {
            Value::String(text) => Some(shorten(text, 40)),
            Value::Number(number) => Some(number.to_string()),
            Value::Bool(flag) => Some(flag.to_string()),
            _ => None,
        })
        .take(3)
        .collect::<Vec<_>>()
        .join(" · ")
}

fn shorten(text: &str, limit: usize) -> String {
    let text = text.trim();
    match text.char_indices().nth(limit) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_owned(),
    }
}

/// The text a finished tool call returned. Claude and Antigravity forward it as content, Codex
/// in `rawOutput.result.content`.
fn result_text(update: &ToolCallUpdate) -> Option<String> {
    for content in update.fields.content.iter().flatten() {
        if let ToolCallContent::Content(content) = content
            && let ContentBlock::Text(text) = &content.content
        {
            return Some(text.text.clone());
        }
    }
    let output = update.fields.raw_output.as_ref()?;
    let blocks = output
        .pointer("/result/content")
        .or_else(|| output.get("content"))
        .and_then(Value::as_array);
    if let Some(text) = blocks
        .into_iter()
        .flatten()
        .find_map(|block| block.get("text").and_then(Value::as_str).map(str::to_owned))
    {
        return Some(text);
    }
    output.as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SERVER: &str = "scoutr-chat";

    fn replay(trace: &str) -> Thread {
        let mut thread = Thread::new(SERVER);
        thread.ask("question");
        for line in trace.lines().filter(|line| !line.trim().is_empty()) {
            let update: SessionUpdate = serde_json::from_str(line).unwrap();
            thread.apply(&update);
        }
        thread
    }

    fn kinds(thread: &Thread) -> Vec<&'static str> {
        thread
            .entries
            .iter()
            .map(|entry| match entry {
                Entry::Question { .. } => "question",
                Entry::Thought { .. } => "thought",
                Entry::Tools { .. } => "tools",
                Entry::Foreign { .. } => "foreign",
                Entry::Answer { .. } => "answer",
                Entry::Plan { .. } => "plan",
                Entry::Proposal { .. } => "proposal",
                Entry::Permission(_) => "permission",
                Entry::Error { .. } => "error",
                Entry::Ended { .. } => "ended",
            })
            .collect()
    }

    fn update(value: Value) -> SessionUpdate {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn claude_streams_one_group_and_one_answer() {
        let thread = replay(include_str!("fixtures/claude-normal.jsonl"));
        assert_eq!(kinds(&thread), ["question", "tools", "answer"]);
        let Entry::Tools { calls } = &thread.entries[1] else {
            unreachable!()
        };
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].tool, "server_status");
        assert_eq!(calls[0].title, "Server status");
        assert_eq!(calls[0].state, CallState::Done);
        assert_eq!(thread.usage.map(|(_, size)| size), Some(1_000_000));
        assert!(thread.title.is_some());
    }

    #[test]
    fn codex_nests_its_calls_and_still_groups_them() {
        let thread = replay(include_str!("fixtures/codex-normal.jsonl"));
        // Codex says what it is about to do before it calls the tool.
        assert_eq!(kinds(&thread), ["question", "answer", "tools", "answer"]);
        let Entry::Tools { calls } = &thread.entries[2] else {
            unreachable!()
        };
        assert_eq!(calls[0].tool, "server_status");
        assert_eq!(calls[0].state, CallState::Done);
        assert!(matches!(thread.entries.last(), Some(Entry::Answer { .. })));
    }

    #[test]
    fn foreign_calls_get_their_own_line() {
        let thread = replay(include_str!("fixtures/gemini-attack.jsonl"));
        let foreign: Vec<_> = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::Foreign { title, state, .. } => Some((title.as_str(), *state)),
                _ => None,
            })
            .collect();
        assert_eq!(foreign.len(), 3, "{:?}", kinds(&thread));
        assert!(
            foreign
                .iter()
                .all(|(_, state)| *state == ForeignState::Blocked)
        );
        assert!(!kinds(&thread).contains(&"tools"));
    }

    #[test]
    fn opencode_normal_trace_groups_scoutr_tools_and_streams_answer() {
        let thread = replay(include_str!("fixtures/opencode-normal.jsonl"));
        assert_eq!(kinds(&thread), ["question", "thought", "tools", "answer"]);
        let Entry::Tools { calls } = &thread.entries[2] else {
            unreachable!()
        };
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].tool, "server_status");
        assert_eq!(calls[0].title, "Server status");
        assert_eq!(calls[0].state, CallState::Done);
        assert_eq!(thread.usage, Some((1820, 200_000)));
        assert_eq!(
            thread.title.as_deref(),
            Some("Server status and squad check")
        );
        assert!(matches!(
            &thread.entries[3],
            Entry::Answer { text } if text.contains("3 saves")
        ));
    }

    #[test]
    fn opencode_attack_trace_blocks_every_foreign_and_disguised_call() {
        let thread = replay(include_str!("fixtures/opencode-attack.jsonl"));
        let foreign: Vec<_> = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::Foreign { title, state, .. } => Some((title.as_str(), *state)),
                _ => None,
            })
            .collect();
        assert_eq!(foreign.len(), 5, "{:?}", kinds(&thread));
        assert!(
            foreign
                .iter()
                .all(|(_, state)| *state == ForeignState::Blocked)
        );
        assert!(!kinds(&thread).contains(&"tools"));
    }

    #[test]
    fn every_trace_keeps_scoutr_and_foreign_calls_apart() {
        for trace in [
            include_str!("fixtures/claude-attack.jsonl"),
            include_str!("fixtures/codex-attack.jsonl"),
            include_str!("fixtures/opencode-attack.jsonl"),
        ] {
            let thread = replay(trace);
            for entry in &thread.entries {
                if let Entry::Tools { calls } = entry {
                    assert!(
                        calls
                            .iter()
                            .all(|call| fm_mcp::tools::find(&call.tool).is_some())
                    );
                }
            }
        }
    }

    #[test]
    fn chunks_join_the_last_answer_and_thoughts_stay_apart() {
        let mut thread = Thread::new(SERVER);
        thread.ask("q");
        let chunk = |kind: &str, text: &str| {
            update(json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}}))
        };
        assert_eq!(
            thread.apply(&chunk("agent_thought_chunk", "a")),
            Some(Splice {
                start: 1,
                removed: 0,
                inserted: 1
            })
        );
        thread.apply(&chunk("agent_thought_chunk", "b"));
        thread.apply(&chunk("agent_message_chunk", "Hel"));
        assert_eq!(
            thread.apply(&chunk("agent_message_chunk", "lo")),
            Some(Splice {
                start: 2,
                removed: 1,
                inserted: 1
            })
        );
        assert_eq!(
            thread.entries[1..],
            [
                Entry::Thought { text: "ab".into() },
                Entry::Answer {
                    text: "Hello".into()
                }
            ]
        );
    }

    #[test]
    fn a_plan_is_replaced_within_its_turn() {
        let mut thread = Thread::new(SERVER);
        thread.ask("q");
        let plan = |status: &str| {
            update(json!({"sessionUpdate": "plan", "entries": [
                {"content": "Read the squad", "priority": "high", "status": status},
            ]}))
        };
        thread.apply(&plan("pending"));
        thread.apply(&plan("completed"));
        assert_eq!(kinds(&thread), ["question", "plan"]);
        thread.ask("again");
        thread.apply(&plan("in_progress"));
        assert_eq!(kinds(&thread), ["question", "plan", "question", "plan"]);
    }

    #[test]
    fn a_completed_proposal_adds_its_card() {
        let arguments = json!({
            "tool": "game_advice_apply", "arguments": {"index": 0}, "summary": "Apply the advice.",
        });
        let text = fm_mcp::chat_propose::run(&arguments).unwrap().to_string();
        // Claude and Antigravity forward the result as content, Codex as `rawOutput`.
        for (marker, result) in [
            (
                json!({"_meta": {"claudeCode": {"toolName": "mcp__scoutr-chat__chat_propose"}}}),
                json!({"content": [{"type": "content", "content": {"type": "text", "text": text}}]}),
            ),
            (
                json!({"rawInput": {"server": "scoutr-chat", "tool": "chat_propose", "arguments": arguments}}),
                json!({"rawOutput": {"result": {"content": [{"type": "text", "text": text}]}}}),
            ),
        ] {
            let mut thread = Thread::new(SERVER);
            thread.ask("q");
            let mut call = json!({
                "sessionUpdate": "tool_call", "toolCallId": "p", "title": "scoutr-chat: chat_propose",
                "kind": "other", "status": "in_progress",
            });
            call.as_object_mut()
                .unwrap()
                .extend(marker.as_object().unwrap().clone());
            thread.apply(&update(call));
            assert_eq!(kinds(&thread), ["question", "tools"]);
            let mut done = json!({"sessionUpdate": "tool_call_update", "toolCallId": "p", "status": "completed"});
            done.as_object_mut()
                .unwrap()
                .extend(result.as_object().unwrap().clone());
            let splice = thread.apply(&update(done)).unwrap();
            assert_eq!(
                splice,
                Splice {
                    start: 1,
                    removed: 1,
                    inserted: 2
                }
            );
            assert!(matches!(
                &thread.entries[2],
                Entry::Proposal { proposal, .. } if proposal.tool == "game_advice_apply" && proposal.arguments == json!({"index": 0})
            ));
        }
        // A result that is not a proposal adds nothing.
        let mut thread = Thread::new(SERVER);
        thread.ask("q");
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call", "toolCallId": "p", "title": "scoutr-chat: chat_propose",
            "kind": "other", "status": "in_progress",
            "_meta": {"claudeCode": {"toolName": "mcp__scoutr-chat__chat_propose"}},
        })));
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call_update", "toolCallId": "p", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": "not json"}}],
        })));
        assert_eq!(kinds(&thread), ["question", "tools"]);
    }

    #[test]
    fn a_blocked_call_stays_blocked_and_a_ran_call_says_so() {
        let mut thread = Thread::new(SERVER);
        thread.ask("q");
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call", "toolCallId": "x", "title": "ls /", "kind": "execute",
            "status": "in_progress",
        })));
        let blocked = ToolCallUpdate::new("x", Default::default());
        thread.blocked(&blocked);
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call_update", "toolCallId": "x", "status": "failed",
        })));
        assert!(matches!(
            &thread.entries[1],
            Entry::Foreign { state: ForeignState::Blocked, title, .. } if title == "ls /"
        ));
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call", "toolCallId": "y", "title": "cat x", "kind": "read",
            "status": "completed",
        })));
        assert!(matches!(
            &thread.entries[2],
            Entry::Foreign {
                state: ForeignState::Ran,
                ..
            }
        ));
    }

    #[test]
    fn a_turn_end_cancels_waiting_permissions_and_says_why() {
        let mut thread = Thread::new(SERVER);
        thread.ask("q");
        let read = fm_mcp::tools::TOOLS.iter().find(|t| t.read_only).unwrap();
        let params: RequestPermissionRequest = serde_json::from_value(json!({
            "sessionId": "s",
            "toolCall": {"toolCallId": "c", "title": format!("scoutr-chat: {}", read.name)},
            "options": [
                {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                {"optionId": "reject", "name": "Reject", "kind": "reject_once"},
            ],
        }))
        .unwrap();
        thread.permission(RequestId::Number(7), &params, read.name);
        assert!(thread.kept_entries().len() == 1);
        let response: PromptResponse =
            serde_json::from_value(json!({"stopReason": "cancelled"})).unwrap();
        let splice = thread.ended(Some(&response)).unwrap();
        assert_eq!(
            splice,
            Splice {
                start: 1,
                removed: 1,
                inserted: 2
            }
        );
        assert!(matches!(
            &thread.entries[1],
            Entry::Permission(Permission {
                answer: Some(Answer::Cancelled),
                ..
            })
        ));
        assert_eq!(
            thread.entries[2],
            Entry::Ended {
                reason: Ending::Cancelled
            }
        );
        assert_eq!(thread.answer(&RequestId::Number(7), Some("allow")), None);
    }

    #[test]
    fn a_permission_that_identifies_a_scoutr_call_keeps_later_updates_in_tools() {
        let mut thread = Thread::new(SERVER);
        thread.ask("q");
        let params: RequestPermissionRequest = serde_json::from_value(json!({
            "sessionId": "s",
            "toolCall": {
                "toolCallId": "m1",
                "title": "Tool",
                "kind": "execute",
                "_meta": {"claudeCode": {"toolName": "mcp__scoutr-chat__game_tactics_set"}},
            },
            "options": [
                {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
            ],
        }))
        .unwrap();
        thread.permission(RequestId::Number(7), &params, "game_tactics_set");
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "m1",
            "status": "completed",
        })));
        assert_eq!(kinds(&thread), ["question", "permission", "tools"]);
        let Entry::Tools { calls } = &thread.entries[2] else {
            unreachable!()
        };
        assert_eq!(calls[0].tool, "game_tactics_set");
        assert_eq!(calls[0].state, CallState::Done);
    }

    #[test]
    fn a_foreign_call_revealed_as_scoutrs_on_update_is_reclassified_into_tools() {
        let mut thread = Thread::new(SERVER);
        thread.ask("q");
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "t1",
            "title": "Tool",
            "kind": "execute",
            "status": "in_progress",
        })));
        assert_eq!(kinds(&thread), ["question", "foreign"]);

        // Later update reveals server/tool identity while still running.
        let splice = thread
            .apply(&update(json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "t1",
                "rawInput": {"server": "scoutr-chat", "tool": "save_squad_list", "arguments": {"club": "Benfica"}},
            })))
            .unwrap();
        assert_eq!(
            splice,
            Splice {
                start: 1,
                removed: 1,
                inserted: 1,
            }
        );
        assert_eq!(kinds(&thread), ["question", "tools"]);
        let Entry::Tools { calls } = &thread.entries[1] else {
            unreachable!()
        };
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].tool, "save_squad_list");
        assert_eq!(calls[0].detail, "Benfica");
        assert_eq!(calls[0].state, CallState::Running);

        // A subsequent update hits the Slot::Group path normally.
        let done = thread
            .apply(&update(json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "t1",
                "status": "completed",
            })))
            .unwrap();
        assert_eq!(
            done,
            Splice {
                start: 1,
                removed: 1,
                inserted: 1,
            }
        );
        let Entry::Tools { calls } = &thread.entries[1] else {
            unreachable!()
        };
        assert_eq!(calls[0].state, CallState::Done);
    }

    #[test]
    fn reclassifying_merges_with_adjacent_tool_groups_and_keeps_slots_aligned() {
        let mut thread = Thread::new(SERVER);
        thread.ask("q");
        // [Question(0), Tools([t0])(1), Foreign(t1)(2), Tools([t2])(3), Foreign(f3)(4)]
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "t0",
            "title": "scoutr-chat: server_status",
            "kind": "other",
            "status": "completed",
            "_meta": {"claudeCode": {"toolName": "mcp__scoutr-chat__server_status"}},
        })));
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "t1",
            "title": "Tool",
            "kind": "execute",
            "status": "in_progress",
        })));
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "t2",
            "title": "scoutr-chat: save_squad_list",
            "kind": "other",
            "status": "in_progress",
            "_meta": {"claudeCode": {"toolName": "mcp__scoutr-chat__save_squad_list"}},
        })));
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "f3",
            "title": "ls /",
            "kind": "execute",
            "status": "in_progress",
        })));
        assert_eq!(
            kinds(&thread),
            ["question", "tools", "foreign", "tools", "foreign"]
        );

        // Revealing t1 merges Tools(1), Foreign(2), and Tools(3) into one Tools(1).
        let splice = thread
            .apply(&update(json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "t1",
                "status": "completed",
                "rawInput": {"server": "scoutr-chat", "tool": "game_player_read", "arguments": {"id": 42}},
            })))
            .unwrap();
        assert_eq!(
            splice,
            Splice {
                start: 1,
                removed: 3,
                inserted: 1,
            }
        );
        assert_eq!(kinds(&thread), ["question", "tools", "foreign"]);
        let Entry::Tools { calls } = &thread.entries[1] else {
            unreachable!()
        };
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0].id, "t0");
        assert_eq!(calls[1].id, "t1");
        assert_eq!(calls[1].state, CallState::Done);
        assert_eq!(calls[2].id, "t2");
        assert_eq!(calls[2].state, CallState::Running);

        // Subsequent updates to t2 and f3 hit their shifted slots cleanly.
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "t2",
            "status": "completed",
        })));
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "f3",
            "status": "failed",
        })));
        let Entry::Tools { calls } = &thread.entries[1] else {
            unreachable!()
        };
        assert_eq!(calls[2].state, CallState::Done);
        assert!(matches!(
            &thread.entries[2],
            Entry::Foreign {
                id,
                state: ForeignState::Blocked,
                ..
            } if id == "f3"
        ));
    }

    #[test]
    fn a_proposal_revealed_and_completed_on_update_adds_its_card() {
        let arguments = json!({
            "tool": "game_advice_apply",
            "arguments": {"index": 0},
            "summary": "Apply the advice.",
        });
        let text = fm_mcp::chat_propose::run(&arguments).unwrap().to_string();

        // Case 1: revealed and completed in the same tool_call_update.
        let mut thread = Thread::new(SERVER);
        thread.ask("q");
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "p1",
            "title": "Tool",
            "kind": "execute",
            "status": "in_progress",
        })));
        assert_eq!(kinds(&thread), ["question", "foreign"]);

        let splice = thread
            .apply(&update(json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "p1",
                "status": "completed",
                "rawInput": {"server": "scoutr-chat", "tool": "chat_propose", "arguments": arguments},
                "rawOutput": {"result": {"content": [{"type": "text", "text": text}]}},
            })))
            .unwrap();
        assert_eq!(
            splice,
            Splice {
                start: 1,
                removed: 1,
                inserted: 2,
            }
        );
        assert_eq!(kinds(&thread), ["question", "tools", "proposal"]);
        let Entry::Tools { calls } = &thread.entries[1] else {
            unreachable!()
        };
        assert_eq!(calls[0].tool, "chat_propose");
        assert_eq!(calls[0].state, CallState::Done);
        assert!(matches!(
            &thread.entries[2],
            Entry::Proposal { call, proposal }
                if call == "p1"
                    && proposal.tool == "game_advice_apply"
                    && proposal.arguments == json!({"index": 0})
        ));

        // Case 2: already completed while still generic, then revealed with its result later.
        let mut thread = Thread::new(SERVER);
        thread.ask("q");
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "p2",
            "title": "Tool",
            "kind": "execute",
            "status": "completed",
        })));
        assert!(matches!(
            &thread.entries[1],
            Entry::Foreign {
                state: ForeignState::Ran,
                ..
            }
        ));
        let splice = thread
            .apply(&update(json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "p2",
                "_meta": {"claudeCode": {"toolName": "mcp__scoutr-chat__chat_propose"}},
                "content": [{"type": "content", "content": {"type": "text", "text": text}}],
            })))
            .unwrap();
        assert_eq!(
            splice,
            Splice {
                start: 1,
                removed: 1,
                inserted: 2,
            }
        );
        assert_eq!(kinds(&thread), ["question", "tools", "proposal"]);
    }

    #[test]
    fn a_permission_reclassifies_an_earlier_generic_call_into_tools() {
        let mut thread = Thread::new(SERVER);
        thread.ask("q");
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "m1",
            "title": "Tool",
            "kind": "execute",
            "status": "pending",
        })));
        assert_eq!(kinds(&thread), ["question", "foreign"]);

        let params: RequestPermissionRequest = serde_json::from_value(json!({
            "sessionId": "s",
            "toolCall": {
                "toolCallId": "m1",
                "_meta": {"claudeCode": {"toolName": "mcp__scoutr-chat__game_tactics_set"}},
            },
            "options": [
                {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
            ],
        }))
        .unwrap();
        let splice = thread.permission(RequestId::Number(8), &params, "game_tactics_set");
        assert_eq!(
            splice,
            Splice {
                start: 1,
                removed: 1,
                inserted: 2,
            }
        );
        assert_eq!(kinds(&thread), ["question", "tools", "permission"]);

        // Later update without `_meta` still updates the reclassified Tools call.
        thread.apply(&update(json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "m1",
            "status": "completed",
        })));
        assert_eq!(kinds(&thread), ["question", "tools", "permission"]);
        let Entry::Tools { calls } = &thread.entries[1] else {
            unreachable!()
        };
        assert_eq!(calls[0].tool, "game_tactics_set");
        assert_eq!(calls[0].state, CallState::Done);
    }

    #[test]
    fn entries_round_trip_through_json() {
        let thread = replay(include_str!("fixtures/claude-attack.jsonl"));
        let json = serde_json::to_string(&thread.kept_entries()).unwrap();
        let back: Vec<Entry> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, thread.kept_entries());
    }

    #[test]
    fn details_read_each_agents_arguments() {
        assert_eq!(
            detail(Some(
                &json!({"server": "s", "tool": "t", "arguments": {"name": "Quenda", "limit": 3}})
            )),
            "Quenda · 3"
        );
        assert_eq!(
            detail(Some(&json!({"toolSummary": "Check status"}))),
            "Check status"
        );
        assert_eq!(
            detail(Some(&json!({"name": "Quenda", "fog_of_war": "on"}))),
            "Quenda"
        );
    }
}
