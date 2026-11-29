use chrono::{NaiveDate, Utc};
use deadpool_diesel::postgres::Pool;
use diesel::prelude::*;
use diesel::PgConnection;
use serde::Serialize;
use tracing::error;
use uuid::Uuid;

use super::schema::training_phase as phase;
use crate::domain::phase::PhaseDraft;

#[derive(Debug, PartialEq, Eq)]
pub enum PhaseStoreError {
    NotFound,
    Connection,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Phase {
    pub id: Uuid,
    pub goal_id: Uuid,
    #[serde(flatten)]
    pub draft: PhaseDraft,
}

#[derive(Debug, Queryable, Selectable)]
#[diesel(table_name = phase)]
#[diesel(check_for_backend(diesel::pg::Pg))]
struct PhaseRow {
    id: Uuid,
    goal_id: Uuid,
    name: String,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    weekly_minutes: i32,
    hard_share: i16,
    focus: Option<String>,
}

pub async fn create(
    pool: &Pool,
    goal_id: Uuid,
    draft: PhaseDraft,
) -> Result<Phase, PhaseStoreError> {
    let weekly_minutes = minutes(draft.weekly_minutes)?;
    run(pool, move |conn| {
        diesel::insert_into(phase::table)
            .values((
                phase::goal_id.eq(goal_id),
                phase::name.eq(draft.name),
                phase::starts_on.eq(draft.starts_on),
                phase::ends_on.eq(draft.ends_on),
                phase::weekly_minutes.eq(weekly_minutes),
                phase::hard_share.eq(i16::from(draft.hard_share)),
                phase::focus.eq(draft.focus),
            ))
            .returning(PhaseRow::as_returning())
            .get_result(conn)
            .map_err(store_err)
            .and_then(from_row)
    })
    .await
}

/// The phases of one goal, in order.
pub async fn list(pool: &Pool, goal_id: Uuid) -> Result<Vec<Phase>, PhaseStoreError> {
    run(pool, move |conn| {
        phase::table
            .filter(phase::goal_id.eq(goal_id))
            .order((phase::starts_on.asc(), phase::id.asc()))
            .select(PhaseRow::as_select())
            .load(conn)
            .map_err(store_err)?
            .into_iter()
            .map(from_row)
            .collect()
    })
    .await
}

pub async fn find(pool: &Pool, id: Uuid) -> Result<Phase, PhaseStoreError> {
    run(pool, move |conn| {
        phase::table
            .filter(phase::id.eq(id))
            .select(PhaseRow::as_select())
            .first(conn)
            .map_err(store_err)
            .and_then(from_row)
    })
    .await
}

pub async fn update(pool: &Pool, id: Uuid, draft: PhaseDraft) -> Result<Phase, PhaseStoreError> {
    let weekly_minutes = minutes(draft.weekly_minutes)?;
    let now = Utc::now();
    run(pool, move |conn| {
        diesel::update(phase::table.filter(phase::id.eq(id)))
            .set((
                phase::name.eq(draft.name),
                phase::starts_on.eq(draft.starts_on),
                phase::ends_on.eq(draft.ends_on),
                phase::weekly_minutes.eq(weekly_minutes),
                phase::hard_share.eq(i16::from(draft.hard_share)),
                phase::focus.eq(draft.focus),
                phase::updated_at.eq(now),
            ))
            .returning(PhaseRow::as_returning())
            .get_result(conn)
            .map_err(store_err)
            .and_then(from_row)
    })
    .await
}

pub async fn delete(pool: &Pool, id: Uuid) -> Result<(), PhaseStoreError> {
    run(pool, move |conn| {
        let deleted = diesel::delete(phase::table.filter(phase::id.eq(id)))
            .execute(conn)
            .map_err(store_err)?;
        if deleted == 0 {
            Err(PhaseStoreError::NotFound)
        } else {
            Ok(())
        }
    })
    .await
}

fn minutes(value: u32) -> Result<i32, PhaseStoreError> {
    i32::try_from(value).map_err(|_| {
        error!("phase minutes are too big to store");
        PhaseStoreError::Unknown
    })
}

async fn run<T, F>(pool: &Pool, f: F) -> Result<T, PhaseStoreError>
where
    T: Send + 'static,
    F: FnOnce(&mut PgConnection) -> Result<T, PhaseStoreError> + Send + 'static,
{
    let conn = pool.get().await.map_err(|err| {
        error!("phase connection failed: {err:?}");
        PhaseStoreError::Connection
    })?;
    conn.interact(f).await.map_err(|err| {
        error!("phase query failed: {err:?}");
        PhaseStoreError::Unknown
    })?
}

fn from_row(row: PhaseRow) -> Result<Phase, PhaseStoreError> {
    let unreadable = |what: &str| {
        error!("stored phase {} has an unreadable {what}", row.id);
        PhaseStoreError::Unknown
    };
    Ok(Phase {
        id: row.id,
        goal_id: row.goal_id,
        draft: PhaseDraft {
            name: row.name.clone(),
            starts_on: row.starts_on,
            ends_on: row.ends_on,
            weekly_minutes: u32::try_from(row.weekly_minutes).map_err(|_| unreadable("target"))?,
            hard_share: u8::try_from(row.hard_share).map_err(|_| unreadable("hard share"))?,
            focus: row.focus.clone(),
        },
    })
}

fn store_err(err: diesel::result::Error) -> PhaseStoreError {
    match err {
        diesel::result::Error::NotFound => PhaseStoreError::NotFound,
        other => {
            error!("phase query failed: {other:?}");
            PhaseStoreError::Unknown
        }
    }
}
