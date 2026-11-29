//! The coach's memory over MCP: the athlete profile and the journal.

use chrono::NaiveDate;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::{tool, tool_router, Json};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::database::journal::{self, Entry, JournalStoreError};
use crate::domain::journal::{profile_text, Author, EntryDraft, Kind};

use super::goals::NoInput;
use super::tools::TrainingTools;

/// How many resolved entries `list_journal` shows when not told.
const RESOLVED_SHOWN: u32 = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct ProfileInput {
    /// The whole profile. It replaces the old one.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct JournalQuery {
    /// How many resolved entries to show after the open ones; default 10.
    #[serde(default)]
    pub resolved: Option<u32>,
}

/// `observation`, `decision` or `question`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum KindName {
    #[default]
    Observation,
    Decision,
    Question,
}

/// `coach` or `owner`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum AuthorName {
    #[default]
    Coach,
    Owner,
}

/// A new journal entry, written today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct EntryInput {
    pub kind: KindName,
    /// One observation, decision or question, with the reason.
    pub text: String,
    /// When to look at it again, if ever.
    #[serde(default)]
    pub review_on: Option<NaiveDate>,
    /// Who it is from; `coach` when omitted. Use `owner` for what the
    /// owner said in their own words.
    #[serde(default)]
    pub author: Option<AuthorName>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct EntryIdQuery {
    pub id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RenderedProfile {
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RenderedEntry {
    pub id: Uuid,
    pub written_on: NaiveDate,
    pub author: String,
    pub kind: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_on: Option<NaiveDate>,
    pub resolved: bool,
    /// Open, with a review date that has come.
    pub due: bool,
    pub line: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct JournalList {
    entries: Vec<RenderedEntry>,
    text: String,
}

#[tool_router(router = journal_router, vis = "pub(crate)")]
impl TrainingTools {
    #[tool(
        description = "The athlete profile: one text the owner and the coach keep about the owner, such as injuries, available days, equipment, technique and what has worked. Read it at the start of every review.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn get_profile(
        &self,
        Parameters(_): Parameters<NoInput>,
    ) -> Result<Json<RenderedProfile>, String> {
        let stored = journal::profile(&self.db).await.map_err(explain)?;
        Ok(Json(RenderedProfile {
            text: if stored.text.is_empty() {
                "The profile is empty.".to_string()
            } else {
                stored.text
            },
        }))
    }

    #[tool(
        description = "Replace the athlete profile with a new text, at most 5000 characters. Read it with get_profile first and keep what still holds; write only what is durable about the owner, and put dated decisions in the journal instead.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn set_profile(
        &self,
        Parameters(input): Parameters<ProfileInput>,
    ) -> Result<Json<RenderedProfile>, String> {
        let text = profile_text(&input.text).map_err(str::to_string)?;
        let saved = journal::set_profile(&self.db, text)
            .await
            .map_err(explain)?;
        Ok(Json(RenderedProfile { text: saved.text }))
    }

    #[tool(
        description = "The journal: every open observation, decision and question, oldest first and marked when its review date has come, then the most recently resolved ones. Read it at the start of every review to know what was decided before and what to check.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn list_journal(
        &self,
        Parameters(query): Parameters<JournalQuery>,
    ) -> Result<Json<JournalList>, String> {
        let today = self.clock.today();
        let resolved = i64::from(query.resolved.unwrap_or(RESOLVED_SHOWN).min(100));
        let stored = journal::list(&self.db, resolved).await.map_err(explain)?;
        let entries: Vec<RenderedEntry> = stored
            .iter()
            .map(|entry| render_entry(entry, today))
            .collect();
        let text = describe_journal(&entries);
        Ok(Json(JournalList { entries, text }))
    }

    #[tool(
        description = "Write one journal entry, dated today: an observation (what the training shows), a decision (what to change and why) or a question (what to find out). Give a review_on date when it should be checked again. One idea per entry.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn add_journal_entry(
        &self,
        Parameters(input): Parameters<EntryInput>,
    ) -> Result<Json<RenderedEntry>, String> {
        let today = self.clock.today();
        let draft = EntryDraft {
            written_on: today,
            author: match input.author.unwrap_or_default() {
                AuthorName::Coach => Author::Coach,
                AuthorName::Owner => Author::Owner,
            },
            kind: kind(input.kind),
            text: input.text,
            review_on: input.review_on,
        }
        .accepted()
        .map_err(str::to_string)?;
        let saved = journal::create(&self.db, draft).await.map_err(explain)?;
        Ok(Json(render_entry(&saved, today)))
    }

    #[tool(
        description = "Resolve a journal entry that no longer applies: a decision that was carried out or reversed, a question that was answered. To record the outcome, add a new entry.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn resolve_journal_entry(
        &self,
        Parameters(query): Parameters<EntryIdQuery>,
    ) -> Result<Json<RenderedEntry>, String> {
        let stored = journal::find(&self.db, query.id).await.map_err(explain)?;
        let saved = journal::update(&self.db, query.id, stored.draft(), true)
            .await
            .map_err(explain)?;
        Ok(Json(render_entry(&saved, self.clock.today())))
    }
}

fn kind(name: KindName) -> Kind {
    match name {
        KindName::Observation => Kind::Observation,
        KindName::Decision => Kind::Decision,
        KindName::Question => Kind::Question,
    }
}

pub(crate) fn render_entry(entry: &Entry, today: NaiveDate) -> RenderedEntry {
    let resolved = entry.resolved_at.is_some();
    let due = !resolved && entry.draft().due(today);
    let mut tags = vec![
        entry.written_on.to_string(),
        entry.kind.as_str().to_string(),
        format!("by {}", entry.author.as_str()),
    ];
    if let Some(review_on) = entry.review_on {
        tags.push(format!("review {review_on}"));
    }
    if due {
        tags.push("DUE".to_string());
    }
    if resolved {
        tags.push("resolved".to_string());
    }
    RenderedEntry {
        id: entry.id,
        written_on: entry.written_on,
        author: entry.author.as_str().to_string(),
        kind: entry.kind.as_str().to_string(),
        text: entry.text.clone(),
        review_on: entry.review_on,
        resolved,
        due,
        line: format!("[{}] {}", tags.join(", "), entry.text),
    }
}

fn describe_journal(entries: &[RenderedEntry]) -> String {
    let (open, done): (Vec<_>, Vec<_>) = entries.iter().partition(|entry| !entry.resolved);
    let mut text = match open.len() {
        0 => "No open journal entries.".to_string(),
        1 => "1 open journal entry:".to_string(),
        count => format!("{count} open journal entries:"),
    };
    for entry in &open {
        text.push('\n');
        text.push_str(&entry.line);
    }
    if !done.is_empty() {
        text.push_str("\nRecently resolved:");
        for entry in &done {
            text.push('\n');
            text.push_str(&entry.line);
        }
    }
    text
}

fn explain(err: JournalStoreError) -> String {
    match err {
        JournalStoreError::NotFound => "Journal entry not found".to_string(),
        JournalStoreError::Connection | JournalStoreError::Unknown => {
            "Couldn't reach the training log.".to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn entry(review_on: Option<NaiveDate>, resolved: bool) -> Entry {
        Entry {
            id: Uuid::nil(),
            written_on: date(2026, 11, 29),
            author: Author::Coach,
            kind: Kind::Decision,
            text: "Cut volume 20% for the calf.".into(),
            review_on,
            resolved_at: resolved.then(chrono::Utc::now),
        }
    }

    #[test]
    fn an_entry_reads_as_one_tagged_line() {
        let due = render_entry(&entry(Some(date(2026, 12, 13)), false), date(2026, 12, 13));
        assert!(due.due);
        assert_eq!(
            due.line,
            "[2026-11-29, decision, by coach, review 2026-12-13, DUE] Cut volume 20% for the calf."
        );
        let later = render_entry(&entry(Some(date(2026, 12, 13)), false), date(2026, 12, 1));
        assert!(!later.due);
        let done = render_entry(&entry(Some(date(2026, 12, 13)), true), date(2026, 12, 20));
        assert!(!done.due);
        assert!(done.line.contains(", resolved]"));
    }

    #[test]
    fn the_journal_text_lists_open_then_resolved() {
        let today = date(2026, 12, 1);
        let open = render_entry(&entry(None, false), today);
        let done = render_entry(&entry(None, true), today);
        assert_eq!(describe_journal(&[]), "No open journal entries.");
        let text = describe_journal(&[open, done]);
        assert!(text.starts_with("1 open journal entry:\n[2026-11-29, decision, by coach] Cut"));
        assert!(
            text.contains("\nRecently resolved:\n[2026-11-29, decision, by coach, resolved] Cut")
        );
    }
}
