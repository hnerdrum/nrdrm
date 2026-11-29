//! The coach's memory: one athlete profile, and a journal of dated
//! observations, decisions and questions written by the owner or the coach.

use std::io::Write;

use chrono::NaiveDate;
use diesel::deserialize::{self, FromSql, FromSqlRow};
use diesel::expression::AsExpression;
use diesel::pg::{Pg, PgValue};
use diesel::serialize::{self, IsNull, Output, ToSql};
use serde::{Deserialize, Serialize};

use crate::database::schema::sql_types;

/// The longest profile, in characters.
pub const PROFILE_LIMIT: usize = 5000;
/// The longest journal entry, in characters.
pub const TEXT_LIMIT: usize = 2000;

const PROFILE_TOO_LONG: &str = "The profile is at most 5000 characters";
const TEXT: &str = "Write the entry";
const TEXT_TOO_LONG: &str = "A journal entry is at most 2000 characters";
const REVIEW_BEFORE_WRITTEN: &str = "A review date can't be before the entry was written";

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, AsExpression, FromSqlRow, Serialize, Deserialize,
)]
#[diesel(sql_type = sql_types::JournalAuthor)]
#[serde(rename_all = "lowercase")]
pub enum Author {
    Owner,
    Coach,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, AsExpression, FromSqlRow, Serialize, Deserialize,
)]
#[diesel(sql_type = sql_types::JournalKind)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Observation,
    Decision,
    Question,
}

impl Author {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Coach => "coach",
        }
    }
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Observation => "observation",
            Self::Decision => "decision",
            Self::Question => "question",
        }
    }
}

/// A journal entry's text and dates, as stored. An entry is open until it
/// is resolved; an open entry is due once its review date has come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryDraft {
    pub written_on: NaiveDate,
    pub author: Author,
    pub kind: Kind,
    pub text: String,
    pub review_on: Option<NaiveDate>,
}

impl EntryDraft {
    /// The draft as it is stored, with its text trimmed.
    pub fn accepted(self) -> Result<Self, &'static str> {
        let text = self.text.trim();
        if text.is_empty() {
            return Err(TEXT);
        }
        if text.chars().count() > TEXT_LIMIT {
            return Err(TEXT_TOO_LONG);
        }
        if self
            .review_on
            .is_some_and(|review_on| review_on < self.written_on)
        {
            return Err(REVIEW_BEFORE_WRITTEN);
        }
        Ok(Self {
            text: text.to_string(),
            ..self
        })
    }

    /// Whether an open entry should be looked at again by `today`.
    pub fn due(&self, today: NaiveDate) -> bool {
        self.review_on.is_some_and(|review_on| review_on <= today)
    }
}

/// The profile as it is stored: trimmed.
pub fn profile_text(text: &str) -> Result<String, &'static str> {
    let trimmed = text.trim();
    if trimmed.chars().count() > PROFILE_LIMIT {
        return Err(PROFILE_TOO_LONG);
    }
    Ok(trimmed.to_string())
}

impl ToSql<sql_types::JournalAuthor, Pg> for Author {
    fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Pg>) -> serialize::Result {
        out.write_all(self.as_str().as_bytes())?;
        Ok(IsNull::No)
    }
}

impl FromSql<sql_types::JournalAuthor, Pg> for Author {
    fn from_sql(value: PgValue<'_>) -> deserialize::Result<Self> {
        match value.as_bytes() {
            b"owner" => Ok(Self::Owner),
            b"coach" => Ok(Self::Coach),
            other => Err(format!("unrecognized author: {}", String::from_utf8_lossy(other)).into()),
        }
    }
}

impl ToSql<sql_types::JournalKind, Pg> for Kind {
    fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Pg>) -> serialize::Result {
        out.write_all(self.as_str().as_bytes())?;
        Ok(IsNull::No)
    }
}

impl FromSql<sql_types::JournalKind, Pg> for Kind {
    fn from_sql(value: PgValue<'_>) -> deserialize::Result<Self> {
        match value.as_bytes() {
            b"observation" => Ok(Self::Observation),
            b"decision" => Ok(Self::Decision),
            b"question" => Ok(Self::Question),
            other => Err(format!("unrecognized kind: {}", String::from_utf8_lossy(other)).into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn decision() -> EntryDraft {
        EntryDraft {
            written_on: date(2026, 11, 29),
            author: Author::Coach,
            kind: Kind::Decision,
            text: "  Cut volume 20% for the calf.  ".into(),
            review_on: Some(date(2026, 12, 13)),
        }
    }

    #[test]
    fn an_entry_is_trimmed_and_needs_text() {
        assert_eq!(
            decision().accepted().unwrap().text,
            "Cut volume 20% for the calf."
        );
        assert_eq!(
            EntryDraft {
                text: "  ".into(),
                ..decision()
            }
            .accepted(),
            Err(TEXT)
        );
        assert_eq!(
            EntryDraft {
                text: "x".repeat(2001),
                ..decision()
            }
            .accepted(),
            Err(TEXT_TOO_LONG)
        );
    }

    #[test]
    fn a_review_date_is_not_before_the_entry() {
        let early = EntryDraft {
            review_on: Some(date(2026, 11, 28)),
            ..decision()
        };
        assert_eq!(early.accepted(), Err(REVIEW_BEFORE_WRITTEN));
        let same_day = EntryDraft {
            review_on: Some(date(2026, 11, 29)),
            ..decision()
        };
        assert!(same_day.accepted().is_ok());
    }

    #[test]
    fn an_entry_is_due_on_its_review_date() {
        assert!(!decision().due(date(2026, 12, 12)));
        assert!(decision().due(date(2026, 12, 13)));
        assert!(!EntryDraft {
            review_on: None,
            ..decision()
        }
        .due(date(2030, 1, 1)));
    }

    #[test]
    fn the_profile_is_trimmed_and_limited() {
        assert_eq!(
            profile_text("  Calf flares up past 80 km a week. \n"),
            Ok("Calf flares up past 80 km a week.".into())
        );
        assert_eq!(profile_text(&"x".repeat(5001)), Err(PROFILE_TOO_LONG));
        assert_eq!(profile_text("   "), Ok(String::new()));
    }

    #[test]
    fn authors_and_kinds_are_lowercase() {
        assert_eq!(serde_json::to_value(Author::Coach).unwrap(), "coach");
        assert_eq!(serde_json::to_value(Kind::Question).unwrap(), "question");
        assert_eq!(
            serde_json::from_value::<Kind>("decision".into()).unwrap(),
            Kind::Decision
        );
    }
}
