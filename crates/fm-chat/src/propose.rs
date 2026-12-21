//! Proposals: the Chat's agent never writes; it calls `chat_propose` with a write tool and its
//! arguments, and the window shows the proposal as a card the user can open in the Manage view,
//! where saving goes through the usual preview and write gate.
//!
//! The proposal is read from the call's result, not its input: Antigravity's `rawInput` holds
//! only a summary, while all three agents forward the result text.

pub use fm_mcp::chat_propose::{NAME, Proposal, parse_result};
