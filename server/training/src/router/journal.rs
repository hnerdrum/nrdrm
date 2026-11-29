use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::{Json, Router};
use chrono::NaiveDate;
use serde::Deserialize;
use uuid::Uuid;

use super::main::AppState;
use crate::database::journal::{self, Entry, JournalStoreError, Profile};
use crate::domain::journal::{profile_text, Author, EntryDraft, Kind};

/// How many resolved entries the journal lists after the open ones.
const RESOLVED_SHOWN: i64 = 20;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/profile",
            axum::routing::get(read_profile).put(write_profile),
        )
        .route("/api/journal", axum::routing::get(list).post(create))
        .route(
            "/api/journal/:id",
            axum::routing::put(update).delete(remove),
        )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileInput {
    text: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EntryInput {
    kind: Kind,
    text: String,
    #[serde(default)]
    review_on: Option<NaiveDate>,
    #[serde(default)]
    author: Option<Author>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EntryChange {
    kind: Kind,
    text: String,
    #[serde(default)]
    review_on: Option<NaiveDate>,
    #[serde(default)]
    resolved: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListQuery {
    #[serde(default)]
    open: bool,
}

enum ApiError {
    NotFound,
    BadRequest(&'static str),
    Unavailable,
}

impl From<JournalStoreError> for ApiError {
    fn from(err: JournalStoreError) -> Self {
        match err {
            JournalStoreError::NotFound => Self::NotFound,
            JournalStoreError::Connection | JournalStoreError::Unknown => Self::Unavailable,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        let (status, message) = match self {
            Self::NotFound => (StatusCode::NOT_FOUND, "Journal entry not found"),
            Self::BadRequest(message) => (StatusCode::BAD_REQUEST, message),
            Self::Unavailable => (StatusCode::INTERNAL_SERVER_ERROR, "Internal server error"),
        };
        (status, Json(message)).into_response()
    }
}

async fn read_profile(State(state): State<AppState>) -> Result<Json<Profile>, ApiError> {
    Ok(Json(journal::profile(&state.db).await?))
}

async fn write_profile(
    State(state): State<AppState>,
    Json(input): Json<ProfileInput>,
) -> Result<Json<Profile>, ApiError> {
    let text = profile_text(&input.text).map_err(ApiError::BadRequest)?;
    Ok(Json(journal::set_profile(&state.db, text).await?))
}

async fn list(
    State(state): State<AppState>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Vec<Entry>>, ApiError> {
    let resolved = if query.open { 0 } else { RESOLVED_SHOWN };
    Ok(Json(journal::list(&state.db, resolved).await?))
}

async fn create(
    State(state): State<AppState>,
    Json(input): Json<EntryInput>,
) -> Result<(StatusCode, Json<Entry>), ApiError> {
    let draft = EntryDraft {
        written_on: state.clock.today(),
        author: input.author.unwrap_or(Author::Owner),
        kind: input.kind,
        text: input.text,
        review_on: input.review_on,
    }
    .accepted()
    .map_err(ApiError::BadRequest)?;
    Ok((
        StatusCode::CREATED,
        Json(journal::create(&state.db, draft).await?),
    ))
}

async fn update(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(input): Json<EntryChange>,
) -> Result<Json<Entry>, ApiError> {
    let stored = journal::find(&state.db, id).await?;
    let draft = EntryDraft {
        kind: input.kind,
        text: input.text,
        review_on: input.review_on,
        ..stored.draft()
    }
    .accepted()
    .map_err(ApiError::BadRequest)?;
    Ok(Json(
        journal::update(&state.db, id, draft, input.resolved).await?,
    ))
}

async fn remove(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    journal::delete(&state.db, id).await?;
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
    use uuid::Uuid;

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

    #[tokio::test]
    async fn an_entry_is_written_resolved_reopened_and_deleted() {
        let app = init_router(test_state());
        let text = format!("Long ski every Saturday {}", Uuid::new_v4().simple());
        let (status, created) = call(
            &app,
            "POST",
            "/api/journal",
            Some(json!({ "kind": "decision", "text": format!("  {text} "), "reviewOn": "2026-11-22" })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        assert_eq!(created["text"], text.as_str());
        assert_eq!(created["author"], "owner");
        assert_eq!(created["writtenOn"], "2026-11-08");
        assert!(created.get("resolvedAt").is_none());
        let uri = format!("/api/journal/{}", created["id"].as_str().unwrap());

        let (_, open) = call(&app, "GET", "/api/journal?open=true", None).await;
        assert!(open
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["id"] == created["id"]));

        let (status, resolved) = call(
            &app,
            "PUT",
            &uri,
            Some(json!({ "kind": "observation", "text": text, "resolved": true })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(resolved["kind"], "observation");
        assert!(resolved["resolvedAt"].is_string());
        assert!(resolved.get("reviewOn").is_none());

        let (_, open) = call(&app, "GET", "/api/journal?open=true", None).await;
        assert!(!open
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["id"] == created["id"]));
        let (_, all) = call(&app, "GET", "/api/journal", None).await;
        assert!(all
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["id"] == created["id"]));

        let (_, reopened) = call(
            &app,
            "PUT",
            &uri,
            Some(json!({ "kind": "observation", "text": text })),
        )
        .await;
        assert!(reopened.get("resolvedAt").is_none(), "{reopened}");

        let (status, message) = call(
            &app,
            "PUT",
            &uri,
            Some(json!({ "kind": "question", "text": text, "reviewOn": "2026-11-01" })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            message,
            "A review date can't be before the entry was written"
        );

        let (status, _) = call(&app, "DELETE", &uri, None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (status, message) = call(&app, "DELETE", &uri, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(message, "Journal entry not found");
    }

    #[tokio::test]
    async fn the_profile_is_one_text() {
        let _held = crate::router::main::PROFILE_LOCK.lock().await;
        let app = init_router(test_state());
        let (status, before) = call(&app, "GET", "/api/profile", None).await;
        assert_eq!(status, StatusCode::OK);
        let (status, saved) = call(
            &app,
            "PUT",
            "/api/profile",
            Some(json!({ "text": "  Classic skier. " })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(saved["text"], "Classic skier.");
        assert!(saved["updatedAt"].is_string());
        let (_, read) = call(&app, "GET", "/api/profile", None).await;
        assert_eq!(read["text"], "Classic skier.");

        let (status, message) = call(
            &app,
            "PUT",
            "/api/profile",
            Some(json!({ "text": "x".repeat(5001) })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(message, "The profile is at most 5000 characters");

        call(
            &app,
            "PUT",
            "/api/profile",
            Some(json!({ "text": before["text"] })),
        )
        .await;
    }
}
