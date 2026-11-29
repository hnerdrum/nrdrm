use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::{Json, Router};
use deadpool_diesel::postgres::Pool;
use uuid::Uuid;

use super::main::AppState;
use crate::database::goal::{self, GoalStoreError};
use crate::database::phase::{self, Phase, PhaseStoreError};
use crate::domain::phase::{overlapping, PhaseDraft};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/goals/:id/phases",
            axum::routing::get(list).post(create),
        )
        .route("/api/phases/:id", axum::routing::put(update).delete(remove))
}

/// Why a phase can't be saved.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PhaseRejection {
    GoalNotFound,
    PhaseNotFound,
    Invalid(&'static str),
    Overlaps(String),
    Unavailable,
}

impl PhaseRejection {
    pub(crate) fn message(&self) -> String {
        match self {
            Self::GoalNotFound => "Goal not found".to_string(),
            Self::PhaseNotFound => "Phase not found".to_string(),
            Self::Invalid(message) => (*message).to_string(),
            Self::Overlaps(name) => format!("It overlaps the phase \"{name}\""),
            Self::Unavailable => "Couldn't reach the training log.".to_string(),
        }
    }
}

impl From<GoalStoreError> for PhaseRejection {
    fn from(err: GoalStoreError) -> Self {
        match err {
            GoalStoreError::NotFound => Self::GoalNotFound,
            GoalStoreError::Connection | GoalStoreError::Unknown => Self::Unavailable,
        }
    }
}

impl From<PhaseStoreError> for PhaseRejection {
    fn from(err: PhaseStoreError) -> Self {
        match err {
            PhaseStoreError::NotFound => Self::PhaseNotFound,
            PhaseStoreError::Connection | PhaseStoreError::Unknown => Self::Unavailable,
        }
    }
}

impl IntoResponse for PhaseRejection {
    fn into_response(self) -> axum::response::Response {
        let status = match self {
            Self::GoalNotFound | Self::PhaseNotFound => StatusCode::NOT_FOUND,
            Self::Invalid(_) | Self::Overlaps(_) => StatusCode::BAD_REQUEST,
            Self::Unavailable => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let message = match self {
            Self::Unavailable => "Internal server error".to_string(),
            other => other.message(),
        };
        (status, Json(message)).into_response()
    }
}

/// `draft` as it is stored for the goal, checked against the goal's event and
/// its other phases. `replacing` is the phase being changed, if any.
pub(crate) async fn checked(
    db: &Pool,
    goal_id: Uuid,
    draft: PhaseDraft,
    replacing: Option<Uuid>,
) -> Result<PhaseDraft, PhaseRejection> {
    let goal = goal::find(db, goal_id).await?;
    let draft = draft
        .accepted(&goal.draft)
        .map_err(PhaseRejection::Invalid)?;
    let others: Vec<Phase> = phase::list(db, goal_id)
        .await?
        .into_iter()
        .filter(|other| Some(other.id) != replacing)
        .collect();
    if let Some(other) = overlapping(&draft, &others, |other| &other.draft) {
        return Err(PhaseRejection::Overlaps(other.draft.name.clone()));
    }
    Ok(draft)
}

async fn list(
    State(state): State<AppState>,
    Path(goal_id): Path<Uuid>,
) -> Result<Json<Vec<Phase>>, PhaseRejection> {
    goal::find(&state.db, goal_id).await?;
    Ok(Json(phase::list(&state.db, goal_id).await?))
}

async fn create(
    State(state): State<AppState>,
    Path(goal_id): Path<Uuid>,
    Json(input): Json<PhaseDraft>,
) -> Result<(StatusCode, Json<Phase>), PhaseRejection> {
    let draft = checked(&state.db, goal_id, input, None).await?;
    let saved = phase::create(&state.db, goal_id, draft).await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

async fn update(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(input): Json<PhaseDraft>,
) -> Result<Json<Phase>, PhaseRejection> {
    let stored = phase::find(&state.db, id).await?;
    let draft = checked(&state.db, stored.goal_id, input, Some(id)).await?;
    Ok(Json(phase::update(&state.db, id, draft).await?))
}

async fn remove(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, PhaseRejection> {
    phase::delete(&state.db, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use crate::router::main::{init_router, test_state};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use serde_json::{json, Value};
    use tower::ServiceExt;

    async fn call(
        app: &axum::Router,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut builder = Request::builder().method(method).uri(uri);
        if body.is_some() {
            builder = builder.header("content-type", "application/json");
        }
        let response = app
            .clone()
            .oneshot(
                builder
                    .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|err| panic!("{err}: {}", String::from_utf8_lossy(&bytes)))
        };
        (status, value)
    }

    fn phase(name: &str, starts_on: &str, ends_on: &str) -> Value {
        json!({
            "name": name,
            "startsOn": starts_on,
            "endsOn": ends_on,
            "weeklyMinutes": 480,
            "hardShare": 20,
            "focus": "Long classic skis."
        })
    }

    #[tokio::test]
    async fn a_goal_keeps_phases_in_order_without_overlap() {
        let app = init_router(test_state());
        let (status, goal) = call(
            &app,
            "POST",
            "/api/goals",
            Some(json!({
                "name": "Phases test 2428",
                "eventDate": "2428-03-18",
                "sport": "ski",
                "distance": 54000,
                "targetDuration": 13500
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let goal_uri = format!("/api/goals/{}", goal["id"].as_str().unwrap());
        let phases_uri = format!("{goal_uri}/phases");

        let (status, build) = call(
            &app,
            "POST",
            &phases_uri,
            Some(phase("Build", "2428-01-03", "2428-02-13")),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{build}");
        let (status, base) = call(
            &app,
            "POST",
            &phases_uri,
            Some(phase(" Base ", "2427-11-01", "2428-01-02")),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(base["name"], "Base");
        assert_eq!(base["goalId"], goal["id"]);

        let (_, listed) = call(&app, "GET", &phases_uri, None).await;
        let names: Vec<&str> = listed
            .as_array()
            .unwrap()
            .iter()
            .map(|phase| phase["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["Base", "Build"]);

        let (status, message) = call(
            &app,
            "POST",
            &phases_uri,
            Some(phase("Taper", "2428-02-13", "2428-03-18")),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(message, "It overlaps the phase \"Build\"");
        let (status, message) = call(
            &app,
            "POST",
            &phases_uri,
            Some(phase("Taper", "2428-03-01", "2428-03-19")),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(message, "A phase ends on or before the goal's event");

        let build_uri = format!("/api/phases/{}", build["id"].as_str().unwrap());
        let (status, changed) = call(
            &app,
            "PUT",
            &build_uri,
            Some(phase("Build", "2428-01-03", "2428-02-20")),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{changed}");
        assert_eq!(changed["endsOn"], "2428-02-20");

        let (status, _) = call(&app, "DELETE", &build_uri, None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (status, message) = call(&app, "DELETE", &build_uri, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(message, "Phase not found");

        let (status, _) = call(&app, "DELETE", &goal_uri, None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (status, message) = call(&app, "GET", &phases_uri, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(message, "Goal not found");
    }
}
