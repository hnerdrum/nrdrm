use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::{Json, Router};
use uuid::Uuid;

use super::main::AppState;
use crate::database::goal::{self, Goal, GoalStoreError};
use crate::domain::goal::GoalDraft;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/goals", axum::routing::get(list).post(create))
        .route(
            "/api/goals/:id",
            axum::routing::get(read).put(update).delete(remove),
        )
}

pub(crate) enum ApiError {
    NotFound(&'static str),
    BadRequest(&'static str),
    Unavailable,
}

impl From<GoalStoreError> for ApiError {
    fn from(err: GoalStoreError) -> Self {
        match err {
            GoalStoreError::NotFound => Self::NotFound("Goal not found"),
            GoalStoreError::Connection | GoalStoreError::Unknown => Self::Unavailable,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        let (status, message) = match self {
            Self::NotFound(message) => (StatusCode::NOT_FOUND, message),
            Self::BadRequest(message) => (StatusCode::BAD_REQUEST, message),
            Self::Unavailable => (StatusCode::INTERNAL_SERVER_ERROR, "Internal server error"),
        };
        (status, Json(message)).into_response()
    }
}

async fn create(
    State(state): State<AppState>,
    Json(input): Json<GoalDraft>,
) -> Result<(StatusCode, Json<Goal>), ApiError> {
    let draft = input.accepted().map_err(ApiError::BadRequest)?;
    let saved = goal::create(&state.db, draft).await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

async fn list(State(state): State<AppState>) -> Result<Json<Vec<Goal>>, ApiError> {
    Ok(Json(goal::list(&state.db).await?))
}

async fn read(State(state): State<AppState>, Path(id): Path<Uuid>) -> Result<Json<Goal>, ApiError> {
    Ok(Json(goal::find(&state.db, id).await?))
}

async fn update(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(input): Json<GoalDraft>,
) -> Result<Json<Goal>, ApiError> {
    let draft = input.accepted().map_err(ApiError::BadRequest)?;
    Ok(Json(goal::update(&state.db, id, draft).await?))
}

async fn remove(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    goal::delete(&state.db, id).await?;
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

    fn birken() -> Value {
        json!({
            "name": " Birkebeinerrennet 2427 ",
            "eventDate": "2427-03-20",
            "sport": "ski",
            "distance": 54000,
            "targetDuration": 13500,
            "note": "The mark was 3:45–4:00 lately."
        })
    }

    #[tokio::test]
    async fn creates_lists_changes_and_deletes_a_goal() {
        let app = init_router(test_state());
        let (status, created) = call(&app, "POST", "/api/goals", Some(birken())).await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        assert_eq!(created["name"], "Birkebeinerrennet 2427");
        assert_eq!(created["eventDate"], "2427-03-20");
        assert_eq!(created["targetDuration"], 13500);
        let uri = format!("/api/goals/{}", created["id"].as_str().unwrap());

        let (status, listed) = call(&app, "GET", "/api/goals", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(listed
            .as_array()
            .unwrap()
            .iter()
            .any(|goal| goal["id"] == created["id"]));

        let mut changed = birken();
        changed["targetDuration"] = json!(14000);
        changed["note"] = json!("  ");
        let (status, updated) = call(&app, "PUT", &uri, Some(changed)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(updated["targetDuration"], 14000);
        assert!(updated.get("note").is_none(), "{updated}");

        let (status, read) = call(&app, "GET", &uri, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(read, updated);

        let (status, _) = call(&app, "DELETE", &uri, None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (status, message) = call(&app, "GET", &uri, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(message, "Goal not found");
    }

    #[tokio::test]
    async fn rejects_a_goal_without_a_target() {
        let app = init_router(test_state());
        let mut strength = birken();
        strength["sport"] = json!("strength");
        let (status, message) = call(&app, "POST", "/api/goals", Some(strength)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(message, "A goal is a run, ride or ski");

        let mut no_target = birken();
        no_target["targetDuration"] = json!(0);
        let (status, message) = call(&app, "POST", "/api/goals", Some(no_target)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(message, "A goal needs a target time");
    }
}
