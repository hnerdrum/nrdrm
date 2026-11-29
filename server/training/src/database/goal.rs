use chrono::{NaiveDate, Utc};
use deadpool_diesel::postgres::Pool;
use diesel::prelude::*;
use diesel::PgConnection;
use serde::Serialize;
use tracing::error;
use uuid::Uuid;

use super::schema::training_goal as goal;
use crate::domain::goal::GoalDraft;
use crate::domain::session::Sport;

#[derive(Debug, PartialEq, Eq)]
pub enum GoalStoreError {
    NotFound,
    Connection,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub id: Uuid,
    #[serde(flatten)]
    pub draft: GoalDraft,
}

#[derive(Debug, Queryable, Selectable)]
#[diesel(table_name = goal)]
#[diesel(check_for_backend(diesel::pg::Pg))]
struct GoalRow {
    id: Uuid,
    name: String,
    event_date: NaiveDate,
    sport: String,
    distance: i32,
    target_duration: i32,
    note: Option<String>,
}

pub async fn create(pool: &Pool, draft: GoalDraft) -> Result<Goal, GoalStoreError> {
    let values = Values::from(&draft)?;
    run(pool, move |conn| {
        diesel::insert_into(goal::table)
            .values((
                goal::name.eq(values.name),
                goal::event_date.eq(values.event_date),
                goal::sport.eq(values.sport),
                goal::distance.eq(values.distance),
                goal::target_duration.eq(values.target_duration),
                goal::note.eq(values.note),
            ))
            .returning(GoalRow::as_returning())
            .get_result(conn)
            .map_err(store_err)
            .and_then(from_row)
    })
    .await
}

/// Every goal, soonest event first.
pub async fn list(pool: &Pool) -> Result<Vec<Goal>, GoalStoreError> {
    run(pool, move |conn| {
        goal::table
            .order((goal::event_date.asc(), goal::id.asc()))
            .select(GoalRow::as_select())
            .load(conn)
            .map_err(store_err)?
            .into_iter()
            .map(from_row)
            .collect()
    })
    .await
}

pub async fn find(pool: &Pool, id: Uuid) -> Result<Goal, GoalStoreError> {
    run(pool, move |conn| {
        goal::table
            .filter(goal::id.eq(id))
            .select(GoalRow::as_select())
            .first(conn)
            .map_err(store_err)
            .and_then(from_row)
    })
    .await
}

pub async fn update(pool: &Pool, id: Uuid, draft: GoalDraft) -> Result<Goal, GoalStoreError> {
    let values = Values::from(&draft)?;
    let now = Utc::now();
    run(pool, move |conn| {
        diesel::update(goal::table.filter(goal::id.eq(id)))
            .set((
                goal::name.eq(values.name),
                goal::event_date.eq(values.event_date),
                goal::sport.eq(values.sport),
                goal::distance.eq(values.distance),
                goal::target_duration.eq(values.target_duration),
                goal::note.eq(values.note),
                goal::updated_at.eq(now),
            ))
            .returning(GoalRow::as_returning())
            .get_result(conn)
            .map_err(store_err)
            .and_then(from_row)
    })
    .await
}

pub async fn delete(pool: &Pool, id: Uuid) -> Result<(), GoalStoreError> {
    run(pool, move |conn| {
        let deleted = diesel::delete(goal::table.filter(goal::id.eq(id)))
            .execute(conn)
            .map_err(store_err)?;
        if deleted == 0 {
            Err(GoalStoreError::NotFound)
        } else {
            Ok(())
        }
    })
    .await
}

/// A draft in the column types.
struct Values {
    name: String,
    event_date: NaiveDate,
    sport: &'static str,
    distance: i32,
    target_duration: i32,
    note: Option<String>,
}

impl Values {
    fn from(draft: &GoalDraft) -> Result<Self, GoalStoreError> {
        let too_big = |_| {
            error!("goal numbers are too big to store");
            GoalStoreError::Unknown
        };
        Ok(Self {
            name: draft.name.clone(),
            event_date: draft.event_date,
            sport: draft.sport.as_str(),
            distance: i32::try_from(draft.distance).map_err(too_big)?,
            target_duration: i32::try_from(draft.target_duration).map_err(too_big)?,
            note: draft.note.clone(),
        })
    }
}

async fn run<T, F>(pool: &Pool, f: F) -> Result<T, GoalStoreError>
where
    T: Send + 'static,
    F: FnOnce(&mut PgConnection) -> Result<T, GoalStoreError> + Send + 'static,
{
    let conn = pool.get().await.map_err(|err| {
        error!("goal connection failed: {err:?}");
        GoalStoreError::Connection
    })?;
    conn.interact(f).await.map_err(|err| {
        error!("goal query failed: {err:?}");
        GoalStoreError::Unknown
    })?
}

fn from_row(row: GoalRow) -> Result<Goal, GoalStoreError> {
    let unreadable = |what: &str| {
        error!("stored goal {} has an unreadable {what}", row.id);
        GoalStoreError::Unknown
    };
    let sport: Sport = serde_json::from_value(serde_json::Value::String(row.sport.clone()))
        .map_err(|_| unreadable("sport"))?;
    Ok(Goal {
        id: row.id,
        draft: GoalDraft {
            name: row.name.clone(),
            event_date: row.event_date,
            sport,
            distance: u32::try_from(row.distance).map_err(|_| unreadable("distance"))?,
            target_duration: u32::try_from(row.target_duration)
                .map_err(|_| unreadable("target"))?,
            note: row.note.clone(),
        },
    })
}

fn store_err(err: diesel::result::Error) -> GoalStoreError {
    match err {
        diesel::result::Error::NotFound => GoalStoreError::NotFound,
        other => {
            error!("goal query failed: {other:?}");
            GoalStoreError::Unknown
        }
    }
}
