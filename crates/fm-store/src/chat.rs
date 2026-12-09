//! The Chat's conversations, kept per career in the catalog.
//!
//! A conversation is one thread with a chat agent. The catalog stores the agent's own session id
//! so the thread can be resumed, and the window's entries as an opaque JSON string it owns. The
//! `chat_conversations` table is created when a catalog is opened for write, so these methods work
//! on a catalog that predates it; a read-only open of such a catalog has no table to read.

use rusqlite::{OptionalExtension, Row, params};

use crate::{Catalog, Result};

/// The columns of a [`ConversationSummary`], in the order [`summary_row`] reads them.
const SUMMARY_COLUMNS: &str =
    "id, career, source, agent, session_id, title, created_at, updated_at";

/// One conversation, with its entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversation {
    pub id: i64,
    /// The Career name the conversation belongs to.
    pub career: String,
    /// The canonical path of the save it was started on, when it had one.
    pub source: Option<String>,
    /// The chat agent that holds the thread.
    pub agent: String,
    /// The agent's own id for the thread, used to resume it.
    pub session_id: Option<String>,
    pub title: String,
    /// The window's entries as JSON. The catalog does not read them.
    pub entries: String,
    /// The rules text last sent to the agent in this session, for detecting changes on resume.
    pub instructions: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// A conversation without its entries, for a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationSummary {
    pub id: i64,
    pub career: String,
    pub source: Option<String>,
    pub agent: String,
    pub session_id: Option<String>,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
}

fn summary_row(row: &Row<'_>) -> rusqlite::Result<ConversationSummary> {
    Ok(ConversationSummary {
        id: row.get(0)?,
        career: row.get(1)?,
        source: row.get(2)?,
        agent: row.get(3)?,
        session_id: row.get(4)?,
        title: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

impl Catalog {
    /// Start an empty conversation and return its id.
    pub fn create_conversation(
        &self,
        career: &str,
        source: Option<&str>,
        agent: &str,
    ) -> Result<i64> {
        self.connection.execute(
            "INSERT INTO chat_conversations (career, source, agent) VALUES (?1, ?2, ?3)",
            params![career, source, agent],
        )?;
        Ok(self.connection.last_insert_rowid())
    }

    /// Replace a conversation's session id, title, entries and last sent instructions, and touch
    /// `updated_at`. Returns `false` when no conversation with `id` exists (for example, it was
    /// deleted with its save).
    pub fn save_conversation(
        &self,
        id: i64,
        session_id: Option<&str>,
        title: &str,
        entries: &str,
        instructions: Option<&str>,
    ) -> Result<bool> {
        let updated = self.connection.execute(
            "UPDATE chat_conversations
             SET session_id = ?2, title = ?3, entries = ?4, instructions = ?5,
                 updated_at = CURRENT_TIMESTAMP
             WHERE id = ?1",
            params![id, session_id, title, entries, instructions],
        )?;
        Ok(updated > 0)
    }

    /// The conversations of one career, most recently updated first.
    pub fn conversations(&self, career: &str) -> Result<Vec<ConversationSummary>> {
        let mut statement = self.connection.prepare(&format!(
            "SELECT {SUMMARY_COLUMNS} FROM chat_conversations WHERE career = ?1
             ORDER BY updated_at DESC, id DESC"
        ))?;
        let rows = statement.query_map([career], summary_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// One conversation with its entries, or `None` when it was deleted.
    pub fn conversation(&self, id: i64) -> Result<Option<Conversation>> {
        Ok(self
            .connection
            .query_row(
                &format!(
                    "SELECT {SUMMARY_COLUMNS}, entries, instructions FROM chat_conversations WHERE id = ?1"
                ),
                [id],
                |row| {
                    let summary = summary_row(row)?;
                    Ok(Conversation {
                        id: summary.id,
                        career: summary.career,
                        source: summary.source,
                        agent: summary.agent,
                        session_id: summary.session_id,
                        title: summary.title,
                        entries: row.get(8)?,
                        instructions: row.get(9)?,
                        created_at: summary.created_at,
                        updated_at: summary.updated_at,
                    })
                },
            )
            .optional()?)
    }

    /// Delete one conversation. Deleting one that is gone is not an error.
    pub fn delete_conversation(&self, id: i64) -> Result<()> {
        self.connection
            .execute("DELETE FROM chat_conversations WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Delete every conversation started on `source`, for when that save file is removed.
    /// Returns how many were deleted.
    pub fn delete_conversations_for_source(&self, source: &str) -> Result<usize> {
        Ok(self
            .connection
            .execute("DELETE FROM chat_conversations WHERE source = ?1", [source])?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A catalog file in a fresh temp folder; the folder is removed with the guard.
    struct Folder(std::path::PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn catalog() -> (Folder, std::path::PathBuf, Catalog) {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let folder = std::env::temp_dir().join(format!(
            "fm-scoutr-chat-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("catalog.db");
        let catalog = Catalog::open(&path).unwrap();
        (Folder(folder), path, catalog)
    }

    #[test]
    fn a_conversation_round_trips() {
        let (_dir, _path, catalog) = catalog();
        let id = catalog
            .create_conversation("Career A", Some("/saves/a.fm"), "claude")
            .unwrap();
        let fresh = catalog.conversation(id).unwrap().unwrap();
        assert_eq!(fresh.entries, "[]");
        assert_eq!(fresh.title, "");
        assert_eq!(fresh.session_id, None);
        assert_eq!(fresh.instructions, None);
        assert!(
            catalog
                .save_conversation(
                    id,
                    Some("s-1"),
                    "Scouting",
                    r#"[{"k":1}]"#,
                    Some("Fog of war is on."),
                )
                .unwrap()
        );
        let other = catalog
            .create_conversation("Career A", None, "codex")
            .unwrap();
        catalog
            .create_conversation("Career B", None, "codex")
            .unwrap();
        let loaded = catalog.conversation(id).unwrap().unwrap();
        assert_eq!(loaded.session_id.as_deref(), Some("s-1"));
        assert_eq!(loaded.title, "Scouting");
        assert_eq!(loaded.entries, r#"[{"k":1}]"#);
        assert_eq!(loaded.instructions.as_deref(), Some("Fog of war is on."));
        assert_eq!(loaded.source.as_deref(), Some("/saves/a.fm"));
        let listed = catalog.conversations("Career A").unwrap();
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().any(|summary| summary.id == other));
        catalog.delete_conversation(id).unwrap();
        assert!(catalog.conversation(id).unwrap().is_none());
        assert_eq!(catalog.conversations("Career A").unwrap().len(), 1);
    }

    #[test]
    fn conversations_list_newest_first() {
        let (_dir, _path, catalog) = catalog();
        let first = catalog.create_conversation("C", None, "claude").unwrap();
        let second = catalog.create_conversation("C", None, "claude").unwrap();
        let ids: Vec<i64> = catalog
            .conversations("C")
            .unwrap()
            .iter()
            .map(|summary| summary.id)
            .collect();
        assert_eq!(ids, [second, first]);
    }

    #[test]
    fn deleting_by_source_removes_only_that_save() {
        let (_dir, _path, catalog) = catalog();
        catalog
            .create_conversation("C", Some("/a.fm"), "claude")
            .unwrap();
        catalog
            .create_conversation("C", Some("/a.fm"), "claude")
            .unwrap();
        let kept = catalog
            .create_conversation("C", Some("/b.fm"), "claude")
            .unwrap();
        assert_eq!(catalog.delete_conversations_for_source("/a.fm").unwrap(), 2);
        let left = catalog.conversations("C").unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, kept);
    }

    #[test]
    fn the_table_survives_a_reopen() {
        let (_dir, path, catalog) = catalog();
        let id = catalog.create_conversation("C", None, "claude").unwrap();
        drop(catalog);
        let reopened = Catalog::open(&path).unwrap();
        assert!(reopened.conversation(id).unwrap().is_some());
        let read_only = Catalog::open_read_only(&path).unwrap();
        assert_eq!(read_only.conversations("C").unwrap().len(), 1);
    }

    #[test]
    fn an_older_catalog_gains_the_table_on_open() {
        let (_dir, path, catalog) = catalog();
        drop(catalog);
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection
            .execute_batch("DROP TABLE chat_conversations;")
            .unwrap();
        drop(connection);
        let catalog = Catalog::open(&path).unwrap();
        let id = catalog.create_conversation("C", None, "claude").unwrap();
        assert!(catalog.conversation(id).unwrap().is_some());
    }

    #[test]
    fn saving_a_deleted_conversation_reports_false() {
        let (_dir, _path, catalog) = catalog();
        let id = catalog
            .create_conversation("C", Some("/a.fm"), "claude")
            .unwrap();
        assert!(
            catalog
                .save_conversation(id, Some("s-1"), "Title", "[]", None)
                .unwrap()
        );
        assert_eq!(catalog.delete_conversations_for_source("/a.fm").unwrap(), 1);
        assert!(
            !catalog
                .save_conversation(id, Some("s-1"), "Title", r#"[{"k":2}]"#, None)
                .unwrap()
        );
    }

    #[test]
    fn an_older_chat_table_gains_the_instructions_column_on_open() {
        let (_dir, path, catalog) = catalog();
        drop(catalog);
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "DROP TABLE chat_conversations;
                 CREATE TABLE chat_conversations (
                     id INTEGER PRIMARY KEY,
                     career TEXT NOT NULL,
                     source TEXT,
                     agent TEXT NOT NULL,
                     session_id TEXT,
                     title TEXT NOT NULL DEFAULT '',
                     entries TEXT NOT NULL DEFAULT '[]',
                     created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                     updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
                 ) STRICT;",
            )
            .unwrap();
        drop(connection);
        let catalog = Catalog::open(&path).unwrap();
        let id = catalog.create_conversation("C", None, "claude").unwrap();
        assert!(
            catalog
                .save_conversation(id, Some("s"), "T", "[]", Some("rules"))
                .unwrap()
        );
        assert_eq!(
            catalog
                .conversation(id)
                .unwrap()
                .unwrap()
                .instructions
                .as_deref(),
            Some("rules")
        );
    }
}
