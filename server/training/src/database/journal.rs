use chrono::{DateTime, NaiveDate, Utc};
use deadpool_diesel::postgres::Pool;
use diesel::prelude::*;
use diesel::upsert::excluded;
use diesel::PgConnection;
use serde::Serialize;
use tracing::error;
use uuid::Uuid;

use super::schema::{training_athlete_profile as profile, training_journal_entry as entry};
use crate::domain::journal::{Author, EntryDraft, Kind};

#[derive(Debug, PartialEq, Eq)]
pub enum JournalStoreError {
    NotFound,
    Connection,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub text: String,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: Uuid,
    pub written_on: NaiveDate,
    pub author: Author,
    pub kind: Kind,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_on: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_at: Option<DateTime<Utc>>,
}

impl Entry {
    pub fn draft(&self) -> EntryDraft {
        EntryDraft {
            written_on: self.written_on,
            author: self.author,
            kind: self.kind,
            text: self.text.clone(),
            review_on: self.review_on,
        }
    }
}

#[derive(Debug, Queryable, Selectable)]
#[diesel(table_name = entry)]
#[diesel(check_for_backend(diesel::pg::Pg))]
struct EntryRow {
    id: Uuid,
    written_on: NaiveDate,
    author: Author,
    kind: Kind,
    text: String,
    review_on: Option<NaiveDate>,
    resolved_at: Option<DateTime<Utc>>,
}

impl From<EntryRow> for Entry {
    fn from(row: EntryRow) -> Self {
        Self {
            id: row.id,
            written_on: row.written_on,
            author: row.author,
            kind: row.kind,
            text: row.text,
            review_on: row.review_on,
            resolved_at: row.resolved_at,
        }
    }
}

/// The profile, empty until someone writes it.
pub async fn profile(pool: &Pool) -> Result<Profile, JournalStoreError> {
    run(pool, |conn| {
        let row: Option<(String, DateTime<Utc>)> = profile::table
            .select((profile::text, profile::updated_at))
            .first(conn)
            .optional()
            .map_err(store_err)?;
        Ok(match row {
            Some((text, updated_at)) => Profile {
                text,
                updated_at: Some(updated_at),
            },
            None => Profile {
                text: String::new(),
                updated_at: None,
            },
        })
    })
    .await
}

pub async fn set_profile(pool: &Pool, text: String) -> Result<Profile, JournalStoreError> {
    let now = Utc::now();
    run(pool, move |conn| {
        let (text, updated_at) = diesel::insert_into(profile::table)
            .values((
                profile::id.eq(1),
                profile::text.eq(text),
                profile::updated_at.eq(now),
            ))
            .on_conflict(profile::id)
            .do_update()
            .set((
                profile::text.eq(excluded(profile::text)),
                profile::updated_at.eq(excluded(profile::updated_at)),
            ))
            .returning((profile::text, profile::updated_at))
            .get_result::<(String, DateTime<Utc>)>(conn)
            .map_err(store_err)?;
        Ok(Profile {
            text,
            updated_at: Some(updated_at),
        })
    })
    .await
}

pub async fn create(pool: &Pool, draft: EntryDraft) -> Result<Entry, JournalStoreError> {
    run(pool, move |conn| {
        diesel::insert_into(entry::table)
            .values((
                entry::written_on.eq(draft.written_on),
                entry::author.eq(draft.author),
                entry::kind.eq(draft.kind),
                entry::text.eq(draft.text),
                entry::review_on.eq(draft.review_on),
            ))
            .returning(EntryRow::as_returning())
            .get_result(conn)
            .map(Entry::from)
            .map_err(store_err)
    })
    .await
}

/// Every open entry, oldest first, then the `resolved` most recently
/// resolved ones, newest first.
pub async fn list(pool: &Pool, resolved: i64) -> Result<Vec<Entry>, JournalStoreError> {
    run(pool, move |conn| {
        let mut entries: Vec<Entry> = entry::table
            .filter(entry::resolved_at.is_null())
            .order((entry::written_on.asc(), entry::created_at.asc()))
            .select(EntryRow::as_select())
            .load(conn)
            .map_err(store_err)?
            .into_iter()
            .map(Entry::from)
            .collect();
        if resolved > 0 {
            let done = entry::table
                .filter(entry::resolved_at.is_not_null())
                .order(entry::resolved_at.desc())
                .limit(resolved)
                .select(EntryRow::as_select())
                .load(conn)
                .map_err(store_err)?;
            entries.extend(done.into_iter().map(Entry::from));
        }
        Ok(entries)
    })
    .await
}

pub async fn find(pool: &Pool, id: Uuid) -> Result<Entry, JournalStoreError> {
    run(pool, move |conn| {
        entry::table
            .filter(entry::id.eq(id))
            .select(EntryRow::as_select())
            .first(conn)
            .map(Entry::from)
            .map_err(store_err)
    })
    .await
}

/// Change an entry's kind, text and review date, and resolve or reopen it.
/// Who wrote it and when stay.
pub async fn update(
    pool: &Pool,
    id: Uuid,
    draft: EntryDraft,
    resolved: bool,
) -> Result<Entry, JournalStoreError> {
    let now = Utc::now();
    run(pool, move |conn| {
        let stored: Option<DateTime<Utc>> = entry::table
            .filter(entry::id.eq(id))
            .select(entry::resolved_at)
            .first(conn)
            .map_err(store_err)?;
        let resolved_at = match (resolved, stored) {
            (true, Some(at)) => Some(at),
            (true, None) => Some(now),
            (false, _) => None,
        };
        diesel::update(entry::table.filter(entry::id.eq(id)))
            .set((
                entry::kind.eq(draft.kind),
                entry::text.eq(draft.text),
                entry::review_on.eq(draft.review_on),
                entry::resolved_at.eq(resolved_at),
            ))
            .returning(EntryRow::as_returning())
            .get_result(conn)
            .map(Entry::from)
            .map_err(store_err)
    })
    .await
}

pub async fn delete(pool: &Pool, id: Uuid) -> Result<(), JournalStoreError> {
    run(pool, move |conn| {
        let deleted = diesel::delete(entry::table.filter(entry::id.eq(id)))
            .execute(conn)
            .map_err(store_err)?;
        if deleted == 0 {
            Err(JournalStoreError::NotFound)
        } else {
            Ok(())
        }
    })
    .await
}

async fn run<T, F>(pool: &Pool, f: F) -> Result<T, JournalStoreError>
where
    T: Send + 'static,
    F: FnOnce(&mut PgConnection) -> Result<T, JournalStoreError> + Send + 'static,
{
    let conn = pool.get().await.map_err(|err| {
        error!("journal connection failed: {err:?}");
        JournalStoreError::Connection
    })?;
    conn.interact(f).await.map_err(|err| {
        error!("journal query failed: {err:?}");
        JournalStoreError::Unknown
    })?
}

fn store_err(err: diesel::result::Error) -> JournalStoreError {
    match err {
        diesel::result::Error::NotFound => JournalStoreError::NotFound,
        other => {
            error!("journal query failed: {other:?}");
            JournalStoreError::Unknown
        }
    }
}
