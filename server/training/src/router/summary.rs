use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::{Json, Router};
use chrono::NaiveDate;
use deadpool_diesel::postgres::Pool;
use serde::{Deserialize, Serialize};

use super::main::AppState;
use crate::database::goal::{self, Goal};
use crate::database::phase::{self, Phase};
use crate::database::session::{self, Session};
use crate::domain::goal::current;
use crate::domain::summary::{
    first_day, summarize, Summary, SummarySession, DEFAULT_WEEKS, MOST_WEEKS,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/summary", axum::routing::get(read))
}

/// The summary and what it was measured against.
pub(crate) struct Loaded {
    pub summary: Summary,
    pub goal: Option<Goal>,
    pub phases: Vec<Phase>,
    /// The sessions in the summary's weeks, oldest first.
    pub sessions: Vec<Session>,
}

pub(crate) const WEEKS: &str = "Weeks is a whole number from 1 to 52";

/// The last `weeks` weeks up to `today`, against the current goal's phases.
pub(crate) async fn load(db: &Pool, today: NaiveDate, weeks: u32) -> Result<Loaded, ()> {
    let goals = goal::list(db).await.map_err(|_| ())?;
    let goal = current(&goals, today, |goal| &goal.draft).cloned();
    let phases = match &goal {
        Some(goal) => phase::list(db, goal.id).await.map_err(|_| ())?,
        None => Vec::new(),
    };
    let sessions = session::list(db, first_day(today, weeks), today)
        .await
        .map_err(|_| ())?;
    let for_summary: Vec<SummarySession> = sessions
        .iter()
        .map(|session| SummarySession {
            on_date: session.on_date,
            body: session.body.clone(),
            effort: session.effort,
        })
        .collect();
    let drafts: Vec<_> = phases.iter().map(|phase| phase.draft.clone()).collect();
    Ok(Loaded {
        summary: summarize(&for_summary, &drafts, today, weeks),
        goal,
        phases,
        sessions,
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WeeksQuery {
    #[serde(default)]
    weeks: Option<u32>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SummaryResponse {
    #[serde(flatten)]
    summary: Summary,
    #[serde(skip_serializing_if = "Option::is_none")]
    goal: Option<Goal>,
}

async fn read(
    State(state): State<AppState>,
    Query(query): Query<WeeksQuery>,
) -> axum::response::Response {
    let weeks = query.weeks.unwrap_or(DEFAULT_WEEKS);
    if !(1..=MOST_WEEKS).contains(&weeks) {
        return (StatusCode::BAD_REQUEST, Json(WEEKS)).into_response();
    }
    match load(&state.db, state.clock.today(), weeks).await {
        Ok(loaded) => Json(SummaryResponse {
            summary: loaded.summary,
            goal: loaded.goal,
        })
        .into_response(),
        Err(()) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json("Internal server error"),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use crate::router::main::{init_router, test_state};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use serde_json::Value;
    use tower::ServiceExt;

    async fn get(app: &axum::Router, uri: &str) -> (StatusCode, Value) {
        let response = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn the_summary_has_the_weeks_asked_for() {
        let app = init_router(test_state());
        let (status, summary) = get(&app, "/api/summary?weeks=3").await;
        assert_eq!(status, StatusCode::OK, "{summary}");
        let weeks = summary["weeks"].as_array().unwrap();
        assert_eq!(weeks.len(), 3);
        // The test clock is Sunday 8 November 2026.
        assert_eq!(summary["from"], "2026-10-19");
        assert_eq!(weeks[2]["monday"], "2026-11-02");
        assert_eq!(weeks[2]["partial"], true);

        let (status, all) = get(&app, "/api/summary").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(all["weeks"].as_array().unwrap().len(), 8);

        for bad in ["0", "53"] {
            let (status, message) = get(&app, &format!("/api/summary?weeks={bad}")).await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(message, "Weeks is a whole number from 1 to 52");
        }
    }
}
