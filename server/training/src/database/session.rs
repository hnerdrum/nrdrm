use std::collections::{HashMap, HashSet};

use chrono::{DateTime, NaiveDate, Utc};
use deadpool_diesel::postgres::Pool;
use diesel::prelude::*;
use diesel::result::DatabaseErrorKind;
use diesel::PgConnection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::{debug, error};
use uuid::Uuid;

use super::schema::{training_session as session, training_session_source as session_source};
use crate::domain::effort::Effort;
use crate::domain::import::PlannedSession;
use crate::domain::session::{SessionBody, Sport};
use crate::domain::source::{ActivityProvider, ActivitySource, Measures};

#[derive(Debug)]
pub enum SessionStoreError {
    NotFound,
    Connection,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: Uuid,
    pub on_date: NaiveDate,
    pub body: SessionBody,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub source: Option<ActivitySource>,
    /// What the watch recorded, for an imported session that has any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measures: Option<Measures>,
}

#[derive(Debug, Queryable, Selectable)]
#[diesel(table_name = session)]
#[diesel(check_for_backend(diesel::pg::Pg))]
struct SessionRow {
    id: Uuid,
    on_date: NaiveDate,
    body: Value,
    effort: Option<i16>,
    note: Option<String>,
}

#[derive(Debug, Queryable, Selectable)]
#[diesel(table_name = session_source)]
#[diesel(check_for_backend(diesel::pg::Pg))]
struct SourceRow {
    session_id: Uuid,
    provider: ActivityProvider,
    activity_id: String,
    average_heart_rate: Option<i16>,
    max_heart_rate: Option<i16>,
    elevation_gain: Option<i32>,
}

/// An imported session's source and what the watch recorded.
type Imported = (ActivitySource, Measures);

/// How a session felt, as stored next to its body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Feel {
    pub effort: Option<Effort>,
    pub note: Option<String>,
}

pub async fn create(
    pool: &Pool,
    on_date: NaiveDate,
    body: SessionBody,
    feel: Feel,
) -> Result<Session, SessionStoreError> {
    let body = to_json(body)?;
    run(pool, move |conn| {
        diesel::insert_into(session::table)
            .values((
                session::on_date.eq(on_date),
                session::body.eq(body),
                session::effort.eq(feel.effort.map(stored_effort)),
                session::note.eq(feel.note),
            ))
            .returning(SessionRow::as_returning())
            .get_result(conn)
            .map_err(store_err)
            .and_then(|row| from_row(row, None))
    })
    .await
}

pub async fn list(
    pool: &Pool,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Session>, SessionStoreError> {
    run(pool, move |conn| {
        session::table
            .filter(session::deleted_at.is_null())
            .filter(session::on_date.ge(from))
            .filter(session::on_date.le(to))
            .order((session::on_date.asc(), session::id.asc()))
            .select(SessionRow::as_select())
            .load(conn)
            .map_err(store_err)
            .and_then(|rows| attach_sources(conn, rows))
    })
    .await
}

pub async fn latest(
    pool: &Pool,
    sport: Sport,
    through: NaiveDate,
) -> Result<Option<Session>, SessionStoreError> {
    let sport = sport.as_str();
    run(pool, move |conn| {
        let row = session::table
            .filter(session::deleted_at.is_null())
            .filter(session::on_date.le(through))
            .filter(session::body.retrieve_as_text("sport").eq(sport))
            .order((session::on_date.desc(), session::id.desc()))
            .select(SessionRow::as_select())
            .first(conn)
            .optional()
            .map_err(store_err)?;
        row.map(|row| one(conn, row)).transpose()
    })
    .await
}

pub async fn find(pool: &Pool, id: Uuid) -> Result<Session, SessionStoreError> {
    run(pool, move |conn| {
        session::table
            .filter(session::deleted_at.is_null())
            .filter(session::id.eq(id))
            .select(SessionRow::as_select())
            .first(conn)
            .map_err(store_err)
            .and_then(|row| one(conn, row))
    })
    .await
}

pub async fn update(
    pool: &Pool,
    id: Uuid,
    on_date: NaiveDate,
    body: SessionBody,
    feel: Feel,
) -> Result<Session, SessionStoreError> {
    let body = to_json(body)?;
    run(pool, move |conn| {
        diesel::update(
            session::table
                .filter(session::deleted_at.is_null())
                .filter(session::id.eq(id)),
        )
        .set((
            session::on_date.eq(on_date),
            session::body.eq(body),
            session::effort.eq(feel.effort.map(stored_effort)),
            session::note.eq(feel.note),
        ))
        .returning(SessionRow::as_returning())
        .get_result(conn)
        .map_err(store_err)
        .and_then(|row| one(conn, row))
    })
    .await
}

/// Set how a session felt, leaving its date and body.
pub async fn rate(pool: &Pool, id: Uuid, feel: Feel) -> Result<Session, SessionStoreError> {
    run(pool, move |conn| {
        diesel::update(
            session::table
                .filter(session::deleted_at.is_null())
                .filter(session::id.eq(id)),
        )
        .set((
            session::effort.eq(feel.effort.map(stored_effort)),
            session::note.eq(feel.note),
        ))
        .returning(SessionRow::as_returning())
        .get_result(conn)
        .map_err(store_err)
        .and_then(|row| one(conn, row))
    })
    .await
}

pub async fn stored_sources(pool: &Pool) -> Result<HashSet<ActivitySource>, SessionStoreError> {
    run(pool, |conn| {
        let rows: Vec<(ActivityProvider, String)> = session_source::table
            .select((session_source::provider, session_source::activity_id))
            .load(conn)
            .map_err(store_err)?;
        rows.into_iter()
            .map(|(provider, activity_id)| source_from(provider, activity_id))
            .collect()
    })
    .await
}

pub async fn insert_imported(
    pool: &Pool,
    planned: Vec<PlannedSession>,
) -> Result<Vec<Session>, SessionStoreError> {
    if planned.is_empty() {
        return Ok(Vec::new());
    }
    run(pool, move |conn| {
        let mut saved = Vec::with_capacity(planned.len());
        for item in planned {
            let body = to_json(item.body)?;
            let source = item.source;
            let measures = item.measures;
            let activity_id = source.activity_id.clone();
            let inserted = conn.transaction(|conn| {
                let row = diesel::insert_into(session::table)
                    .values((session::on_date.eq(item.on_date), session::body.eq(&body)))
                    .returning(SessionRow::as_returning())
                    .get_result(conn)?;
                diesel::insert_into(session_source::table)
                    .values((
                        session_source::session_id.eq(row.id),
                        session_source::provider.eq(source.provider),
                        session_source::activity_id.eq(&activity_id),
                        session_source::average_heart_rate.eq(beats(measures.average_heart_rate)),
                        session_source::max_heart_rate.eq(beats(measures.max_heart_rate)),
                        session_source::elevation_gain.eq(metres(measures.elevation_gain)),
                    ))
                    .execute(conn)?;
                Ok(row)
            });
            match inserted {
                Ok(row) => saved.push(from_row(row, Some((source, measures)))?),
                Err(diesel::result::Error::DatabaseError(
                    DatabaseErrorKind::UniqueViolation,
                    _,
                )) => {
                    debug!(
                        "activity {}/{activity_id} is already stored",
                        source.provider.as_str()
                    );
                }
                Err(err) => return Err(store_err(err)),
            }
        }
        Ok(saved)
    })
    .await
}

/// Fill in what the watch recorded on sources that have no measures yet.
/// Sources that already have some, and the sessions, stay as they are.
/// Returns how many sources changed.
pub async fn fill_measures(
    pool: &Pool,
    measures: Vec<(ActivitySource, Measures)>,
) -> Result<usize, SessionStoreError> {
    if measures.is_empty() {
        return Ok(0);
    }
    run(pool, move |conn| {
        let mut changed = 0;
        for (source, measures) in measures {
            changed += diesel::update(
                session_source::table
                    .filter(session_source::provider.eq(source.provider))
                    .filter(session_source::activity_id.eq(source.activity_id))
                    .filter(session_source::average_heart_rate.is_null())
                    .filter(session_source::max_heart_rate.is_null())
                    .filter(session_source::elevation_gain.is_null()),
            )
            .set((
                session_source::average_heart_rate.eq(beats(measures.average_heart_rate)),
                session_source::max_heart_rate.eq(beats(measures.max_heart_rate)),
                session_source::elevation_gain.eq(metres(measures.elevation_gain)),
            ))
            .execute(conn)
            .map_err(store_err)?;
        }
        Ok(changed)
    })
    .await
}

fn beats(value: Option<u16>) -> Option<i16> {
    value.and_then(|value| i16::try_from(value).ok())
}

fn metres(value: Option<u32>) -> Option<i32> {
    value.and_then(|value| i32::try_from(value).ok())
}

pub async fn delete(pool: &Pool, id: Uuid) -> Result<(), SessionStoreError> {
    let now: DateTime<Utc> = Utc::now();
    run(pool, move |conn| {
        let deleted = diesel::update(
            session::table
                .filter(session::deleted_at.is_null())
                .filter(session::id.eq(id)),
        )
        .set(session::deleted_at.eq(now))
        .execute(conn)
        .map_err(store_err)?;
        if deleted == 0 {
            Err(SessionStoreError::NotFound)
        } else {
            Ok(())
        }
    })
    .await
}

async fn run<T, F>(pool: &Pool, f: F) -> Result<T, SessionStoreError>
where
    T: Send + 'static,
    F: FnOnce(&mut PgConnection) -> Result<T, SessionStoreError> + Send + 'static,
{
    let conn = pool.get().await.map_err(|err| {
        error!("session connection failed: {err:?}");
        SessionStoreError::Connection
    })?;
    conn.interact(f).await.map_err(|err| {
        error!("session query failed: {err:?}");
        SessionStoreError::Unknown
    })?
}

fn to_json(body: SessionBody) -> Result<Value, SessionStoreError> {
    serde_json::to_value(body).map_err(|err| {
        error!("session body failed to serialize: {err}");
        SessionStoreError::Unknown
    })
}

fn one(conn: &mut PgConnection, row: SessionRow) -> Result<Session, SessionStoreError> {
    let id = row.id;
    let source = sources_for(conn, &[id])?.remove(&id);
    from_row(row, source)
}

fn attach_sources(
    conn: &mut PgConnection,
    rows: Vec<SessionRow>,
) -> Result<Vec<Session>, SessionStoreError> {
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let mut sources = sources_for(conn, &ids)?;
    rows.into_iter()
        .map(|row| {
            let source = sources.remove(&row.id);
            from_row(row, source)
        })
        .collect()
}

fn sources_for(
    conn: &mut PgConnection,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Imported>, SessionStoreError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<SourceRow> = session_source::table
        .filter(session_source::session_id.eq_any(ids))
        .select(SourceRow::as_select())
        .load(conn)
        .map_err(store_err)?;
    rows.into_iter()
        .map(|row| {
            let measures = Measures {
                average_heart_rate: row
                    .average_heart_rate
                    .and_then(|value| u16::try_from(value).ok()),
                max_heart_rate: row
                    .max_heart_rate
                    .and_then(|value| u16::try_from(value).ok()),
                elevation_gain: row
                    .elevation_gain
                    .and_then(|value| u32::try_from(value).ok()),
            };
            source_from(row.provider, row.activity_id)
                .map(|source| (row.session_id, (source, measures)))
        })
        .collect()
}

fn from_row(row: SessionRow, imported: Option<Imported>) -> Result<Session, SessionStoreError> {
    let body = serde_json::from_value(row.body).map_err(|err| {
        error!("stored session {} has an unreadable body: {err}", row.id);
        SessionStoreError::Unknown
    })?;
    let effort = row
        .effort
        .map(|value| {
            u8::try_from(value)
                .map_err(|_| "out of range")
                .and_then(Effort::new)
                .map_err(|err| {
                    error!("stored session {} has an unreadable effort: {err}", row.id);
                    SessionStoreError::Unknown
                })
        })
        .transpose()?;
    Ok(Session {
        id: row.id,
        on_date: row.on_date,
        body,
        effort,
        note: row.note,
        measures: imported
            .as_ref()
            .map(|(_, measures)| *measures)
            .filter(|measures| !measures.is_empty()),
        source: imported.map(|(source, _)| source),
    })
}

fn stored_effort(effort: Effort) -> i16 {
    i16::from(effort.value())
}

fn source_from(
    provider: ActivityProvider,
    activity_id: String,
) -> Result<ActivitySource, SessionStoreError> {
    if activity_id.is_empty() {
        error!("stored activity id is empty");
        return Err(SessionStoreError::Unknown);
    }
    Ok(ActivitySource {
        provider,
        activity_id,
    })
}

fn store_err(err: diesel::result::Error) -> SessionStoreError {
    match err {
        diesel::result::Error::NotFound => SessionStoreError::NotFound,
        other => {
            error!("session query failed: {other:?}");
            SessionStoreError::Unknown
        }
    }
}
