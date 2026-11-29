use std::sync::Arc;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};

use super::main::AppState;
use crate::mcp::http::{self, ProtectedResource};

pub(crate) fn routes(state: &AppState) -> Router<AppState> {
    Router::new()
        .route_service(
            "/api/mcp",
            http::service(state.db.clone(), Arc::clone(&state.clock), &state.config),
        )
        .route("/api/oauth-protected-resource", get(metadata))
}

async fn metadata(State(state): State<AppState>) -> Json<ProtectedResource> {
    Json(http::protected_resource(&state.config))
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{header, HeaderMap, Request, StatusCode};
    use http_body_util::BodyExt;
    use serde_json::{json, Value};
    use tower::ServiceExt;
    use uuid::Uuid;

    use super::super::main::{init_router, test_state};

    const OWNER: &str = "ada@example.com";
    const FROM: &str = "2411-01-25";
    const TO: &str = "2411-02-15";
    const ON_DATE: &str = "2411-02-02";

    fn app() -> axum::Router {
        init_router(test_state())
    }

    async fn send(
        app: &axum::Router,
        method: &str,
        uri: &str,
        email: Option<&str>,
        origin: Option<&str>,
        body: Option<&str>,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut builder = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "localhost");
        if body.is_some() {
            builder = builder
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json, text/event-stream");
        }
        if let Some(email) = email {
            builder = builder.header("x-nrdrm-email", email);
        }
        if let Some(origin) = origin {
            builder = builder.header(header::ORIGIN, origin);
        }
        let response = app
            .clone()
            .oneshot(
                builder
                    .body(match body {
                        Some(body) => Body::from(body.to_string()),
                        None => Body::empty(),
                    })
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, headers, bytes.to_vec())
    }

    fn parse(bytes: &[u8]) -> Value {
        serde_json::from_slice(bytes)
            .unwrap_or_else(|err| panic!("{err}: {}", String::from_utf8_lossy(bytes)))
    }

    fn rpc(id: u64, method: &str, params: Value) -> String {
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        })
        .to_string()
    }

    fn initialize() -> String {
        rpc(
            1,
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "0.0.0" }
            }),
        )
    }

    async fn tool(app: &axum::Router, id: u64, name: &str, arguments: Value) -> Value {
        let (status, _, bytes) = send(
            app,
            "POST",
            "/api/mcp",
            Some(OWNER),
            None,
            Some(&rpc(
                id,
                "tools/call",
                json!({ "name": name, "arguments": arguments }),
            )),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        let body = parse(&bytes);
        assert!(
            body.get("error").is_none(),
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        body
    }

    async fn clear(app: &axum::Router) {
        let (status, _, bytes) = send(
            app,
            "GET",
            &format!("/api/sessions?from={FROM}&to={TO}"),
            None,
            None,
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        let sessions: Vec<Value> = serde_json::from_slice(&bytes).unwrap();
        for session in sessions {
            let id = session["id"].as_str().unwrap();
            let (status, _, _) = send(
                app,
                "DELETE",
                &format!("/api/sessions/{id}"),
                None,
                None,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::NO_CONTENT);
        }
    }

    #[tokio::test]
    async fn a_missing_email_is_unauthorized() {
        let (status, headers, bytes) =
            send(&app(), "POST", "/api/mcp", None, None, Some(&initialize())).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(headers.get(header::WWW_AUTHENTICATE).is_none());
        assert_eq!(bytes, b"Unauthorized");
    }

    #[tokio::test]
    async fn a_bearer_token_is_not_a_sign_in() {
        let app = app();
        let request = Request::builder()
            .method("POST")
            .uri("/api/mcp")
            .header(header::HOST, "localhost")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream")
            .header(header::AUTHORIZATION, "Bearer owner")
            .body(Body::from(initialize()))
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(response.headers().get(header::WWW_AUTHENTICATE).is_none());
    }

    #[tokio::test]
    async fn a_different_email_is_forbidden() {
        let (status, headers, _) = send(
            &app(),
            "POST",
            "/api/mcp",
            Some("other@example.com"),
            None,
            Some(&initialize()),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(headers.get(header::WWW_AUTHENTICATE).is_none());
    }

    #[tokio::test]
    async fn an_origin_that_is_not_allowed_is_forbidden() {
        let (status, headers, _) = send(
            &app(),
            "POST",
            "/api/mcp",
            Some(OWNER),
            Some("http://evil.example"),
            Some(&initialize()),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(headers.get(header::WWW_AUTHENTICATE).is_none());
    }

    #[tokio::test]
    async fn an_allowed_origin_can_initialize() {
        let (status, _, bytes) = send(
            &app(),
            "POST",
            "/api/mcp",
            Some(OWNER),
            Some("http://localhost:3000"),
            Some(&initialize()),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        let body = parse(&bytes);
        assert_eq!(body["result"]["protocolVersion"], "2025-03-26");
        assert!(body["result"]["capabilities"]["tools"].is_object());
    }

    #[tokio::test]
    async fn the_tool_list_marks_week_read_only_and_delete_destructive() {
        let (status, _, bytes) = send(
            &app(),
            "POST",
            "/api/mcp",
            Some(OWNER),
            None,
            Some(&rpc(2, "tools/list", json!({}))),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        let body = parse(&bytes);
        let tools = body["result"]["tools"].as_array().unwrap();
        let mut names: Vec<&str> = tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "add_journal_entry",
                "create_preset",
                "delete_phase",
                "delete_preset",
                "delete_session",
                "get_goal",
                "get_profile",
                "latest_session",
                "list_journal",
                "list_presets",
                "log_preset",
                "log_ride",
                "log_run",
                "log_ski",
                "log_strength",
                "rate_session",
                "resolve_journal_entry",
                "save_session_as_preset",
                "set_goal",
                "set_phase",
                "set_profile",
                "training_summary",
                "update_preset",
                "update_session",
                "week",
            ]
        );
        let list_presets = tools
            .iter()
            .find(|tool| tool["name"] == "list_presets")
            .unwrap();
        assert_eq!(list_presets["annotations"]["readOnlyHint"], true);
        let delete_preset = tools
            .iter()
            .find(|tool| tool["name"] == "delete_preset")
            .unwrap();
        assert_eq!(delete_preset["annotations"]["destructiveHint"], true);
        let create_preset = tools
            .iter()
            .find(|tool| tool["name"] == "create_preset")
            .unwrap();
        assert_eq!(create_preset["annotations"]["readOnlyHint"], false);
        let week = tools.iter().find(|tool| tool["name"] == "week").unwrap();
        assert_eq!(week["annotations"]["readOnlyHint"], true);
        let latest = tools
            .iter()
            .find(|tool| tool["name"] == "latest_session")
            .unwrap();
        assert_eq!(latest["annotations"]["readOnlyHint"], true);
        let delete = tools
            .iter()
            .find(|tool| tool["name"] == "delete_session")
            .unwrap();
        assert_eq!(delete["annotations"]["destructiveHint"], true);
        let log_run = tools.iter().find(|tool| tool["name"] == "log_run").unwrap();
        assert_eq!(log_run["annotations"]["destructiveHint"], false);
    }

    #[tokio::test]
    async fn a_logged_run_is_listed_updated_and_soft_deleted() {
        let state = test_state();
        let db = state.db.clone();
        let app = init_router(state);
        clear(&app).await;

        let logged = tool(
            &app,
            3,
            "log_run",
            json!({ "on_date": ON_DATE, "distance_km": 10, "minutes": 57 }),
        )
        .await;
        let session = &logged["result"]["structuredContent"];
        assert_eq!(
            session["text"],
            "Run on 2411-02-02, 10 km in 57 min, 5:42 /km."
        );
        let id = session["id"].as_str().unwrap().to_string();

        let (status, _, bytes) = send(
            &app,
            "GET",
            &format!("/api/sessions?from={FROM}&to={TO}"),
            None,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let listed: Vec<Value> = serde_json::from_slice(&bytes).unwrap();
        let row = listed.iter().find(|row| row["id"] == id).unwrap();
        assert_eq!(row["onDate"], ON_DATE);
        assert_eq!(row["body"]["sport"], "run");
        assert_eq!(row["body"]["distance"], 10_000);
        assert_eq!(row["body"]["duration"], 3_420);

        let week = tool(&app, 4, "week", json!({ "on_date": ON_DATE })).await;
        let week = &week["result"]["structuredContent"];
        assert_eq!(week["run_minutes"], 57.0);
        assert_eq!(week["ride_minutes"], 0.0);
        assert!(week["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|session| session["id"] == id));

        let latest = tool(
            &app,
            5,
            "latest_session",
            json!({ "sport": "run", "through": ON_DATE }),
        )
        .await;
        assert_eq!(latest["result"]["structuredContent"]["session"]["id"], id);

        let updated = tool(
            &app,
            6,
            "update_session",
            json!({ "id": id, "minutes": 58 }),
        )
        .await;
        assert_eq!(
            updated["result"]["structuredContent"]["text"],
            "Run on 2411-02-02, 10 km in 58 min, 5:48 /km."
        );

        let (status, _, bytes) = send(
            &app,
            "GET",
            &format!("/api/sessions?from={FROM}&to={TO}"),
            None,
            None,
            None,
        )
        .await;
        let listed: Vec<Value> = serde_json::from_slice(&bytes).unwrap();
        let row = listed.iter().find(|row| row["id"] == id).unwrap();
        assert_eq!(status, StatusCode::OK);
        assert_eq!(row["body"]["distance"], 10_000);
        assert_eq!(row["body"]["duration"], 3_480);

        let deleted = tool(&app, 7, "delete_session", json!({ "id": id })).await;
        let text = deleted["result"]["structuredContent"]["text"]
            .as_str()
            .unwrap();
        assert!(text.starts_with("Deleted. Run on 2411-02-02"));

        let (status, _, _) = send(
            &app,
            "GET",
            &format!("/api/sessions/{id}"),
            None,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(soft_deleted(&db, Uuid::parse_str(&id).unwrap()).await);

        forget(&db, Uuid::parse_str(&id).unwrap()).await;
    }

    /// The message of a tool call that fails as a tool error.
    async fn tool_error(app: &axum::Router, id: u64, name: &str, arguments: Value) -> String {
        let body = tool(app, id, name, arguments).await;
        assert_eq!(body["result"]["isError"], true, "{body}");
        body["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[tokio::test]
    async fn a_preset_is_created_listed_changed_and_deleted() {
        let app = app();
        let tag = Uuid::new_v4().simple().to_string();
        let name = format!("Lower body {tag}");

        let created = tool(
            &app,
            20,
            "create_preset",
            json!({
                "name": format!("  {name} "),
                "sport": "strength",
                "blocks": [
                    { "kind": "exercise", "name": "squat", "sets": [{ "reps": 5, "weight_kg": 100 }] },
                    { "kind": "exercise", "name": "plank", "sets": [{ "hold_seconds": 45 }] }
                ]
            }),
        )
        .await;
        let preset = &created["result"]["structuredContent"];
        assert_eq!(preset["name"], name);
        assert_eq!(preset["sport"], "strength");
        assert_eq!(
            preset["text"],
            format!("Preset \"{name}\", strength: squat 5 × 100 kg. plank 45s.")
        );
        let id = preset["id"].as_str().unwrap().to_string();

        let thousands = tool(
            &app,
            21,
            "create_preset",
            json!({
                "name": format!("Thousands {tag}"),
                "sport": "run",
                "blocks": [{ "kind": "repeats", "repetitions": 6, "distance_m": 1000, "seconds": 220, "recovery_seconds": 90 }]
            }),
        )
        .await;
        let thousands = &thousands["result"]["structuredContent"];
        assert_eq!(thousands["kilometres"], 6.0);
        assert_eq!(thousands["minutes"], 29.5);
        let thousands_id = thousands["id"].as_str().unwrap().to_string();

        let listed = tool(&app, 22, "list_presets", json!({ "sport": "strength" })).await;
        let listed = &listed["result"]["structuredContent"];
        let names: Vec<&str> = listed["presets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|preset| preset["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&name.as_str()), "{names:?}");
        assert!(!names.iter().any(|listed| listed.starts_with("Thousands")));
        assert!(listed["text"]
            .as_str()
            .unwrap()
            .contains(&format!("Preset \"{name}\", strength")));

        assert_eq!(
            tool_error(
                &app,
                23,
                "create_preset",
                json!({
                    "name": name.to_uppercase(),
                    "sport": "ride",
                    "distance_km": 40,
                    "minutes": 60
                }),
            )
            .await,
            format!("A preset named \"{}\" already exists", name.to_uppercase())
        );
        assert_eq!(
            tool_error(
                &app,
                24,
                "create_preset",
                json!({ "name": format!("Empty {tag}"), "sport": "strength", "blocks": [] }),
            )
            .await,
            "Name each exercise and give it a set"
        );

        let renamed = format!("Legs {tag}");
        let changed = tool(
            &app,
            25,
            "update_preset",
            json!({
                "id": id,
                "name": renamed,
                "blocks": [{ "kind": "exercise", "name": "squat", "sets": [{ "reps": 5, "weight_kg": 105 }] }]
            }),
        )
        .await;
        let changed = &changed["result"]["structuredContent"];
        assert_eq!(changed["name"], renamed);
        assert_eq!(
            changed["text"],
            format!("Preset \"{renamed}\", strength: squat 5 × 105 kg.")
        );
        assert_eq!(
            tool_error(
                &app,
                26,
                "update_preset",
                json!({ "id": id, "minutes": 30 })
            )
            .await,
            "A strength session has no distance or time"
        );

        let deleted = tool(&app, 27, "delete_preset", json!({ "id": id })).await;
        assert!(deleted["result"]["structuredContent"]["text"]
            .as_str()
            .unwrap()
            .starts_with(&format!("Deleted. Preset \"{renamed}\"")));
        assert_eq!(
            tool_error(
                &app,
                28,
                "update_preset",
                json!({ "id": id, "name": "Gone" })
            )
            .await,
            "Preset not found"
        );
        tool(&app, 29, "delete_preset", json!({ "id": thousands_id })).await;
    }

    #[tokio::test]
    async fn a_preset_is_logged_by_name_or_id_and_a_session_becomes_a_preset() {
        let state = test_state();
        let db = state.db.clone();
        let app = init_router(state);
        let tag = Uuid::new_v4().simple().to_string();
        let name = format!("Leg day {tag}");

        let created = tool(
            &app,
            40,
            "create_preset",
            json!({
                "name": name,
                "sport": "strength",
                "blocks": [{ "kind": "exercise", "name": "squat", "sets": [{ "reps": 5, "weight_kg": 100 }] }]
            }),
        )
        .await;
        let preset_id = created["result"]["structuredContent"]["id"]
            .as_str()
            .unwrap()
            .to_string();

        // By name, in another case, on today's date (the test clock's).
        let by_name = tool(
            &app,
            41,
            "log_preset",
            json!({ "name": format!("  {} ", name.to_lowercase()) }),
        )
        .await;
        let first = &by_name["result"]["structuredContent"];
        assert_eq!(first["on_date"], "2026-11-08");
        assert_eq!(
            first["text"],
            format!("Logged from preset \"{name}\". Strength on 2026-11-08: squat 5 × 100 kg.")
        );
        let first_id = Uuid::parse_str(first["id"].as_str().unwrap()).unwrap();

        // By id, on a given date.
        let by_id = tool(
            &app,
            42,
            "log_preset",
            json!({ "id": preset_id, "on_date": ON_DATE }),
        )
        .await;
        let second = &by_id["result"]["structuredContent"];
        assert_eq!(second["on_date"], ON_DATE);
        let second_id = Uuid::parse_str(second["id"].as_str().unwrap()).unwrap();

        // Changing the preset leaves the logged copies alone.
        tool(
            &app,
            43,
            "update_preset",
            json!({
                "id": preset_id,
                "blocks": [{ "kind": "exercise", "name": "squat", "sets": [{ "reps": 5, "weight_kg": 105 }] }]
            }),
        )
        .await;
        let (status, _, bytes) = send(
            &app,
            "GET",
            &format!("/api/sessions/{first_id}"),
            None,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            parse(&bytes)["body"]["blocks"][0]["sets"][0]["weight"],
            100.0
        );

        let missing = tool_error(
            &app,
            44,
            "log_preset",
            json!({ "name": format!("nope {tag}") }),
        )
        .await;
        assert!(
            missing.starts_with(&format!("Preset \"nope {tag}\" not found. Presets: ")),
            "{missing}"
        );
        assert!(missing.contains(&name), "{missing}");
        for (id, arguments) in [
            (45, json!({ "id": preset_id, "name": name })),
            (46, json!({ "on_date": ON_DATE })),
        ] {
            assert_eq!(
                tool_error(&app, id, "log_preset", arguments).await,
                "Give the preset's id or its name, not both"
            );
        }

        // A logged session becomes a preset; the session stays.
        let kept_name = format!("From the log {tag}");
        let kept = tool(
            &app,
            47,
            "save_session_as_preset",
            json!({ "session_id": second_id, "name": kept_name }),
        )
        .await;
        let kept = &kept["result"]["structuredContent"];
        assert_eq!(kept["name"], kept_name);
        assert_eq!(
            kept["text"],
            format!("Preset \"{kept_name}\", strength: squat 5 × 100 kg.")
        );
        let kept_id = kept["id"].as_str().unwrap().to_string();
        assert_eq!(
            tool_error(
                &app,
                48,
                "save_session_as_preset",
                json!({ "session_id": second_id, "name": kept_name.to_uppercase() }),
            )
            .await,
            format!(
                "A preset named \"{}\" already exists",
                kept_name.to_uppercase()
            )
        );
        assert_eq!(
            tool_error(
                &app,
                49,
                "save_session_as_preset",
                json!({ "session_id": Uuid::new_v4(), "name": format!("Ghost {tag}") }),
            )
            .await,
            "Session not found"
        );
        let (status, _, _) = send(
            &app,
            "GET",
            &format!("/api/sessions/{second_id}"),
            None,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        for id in [preset_id, kept_id] {
            tool(&app, 50, "delete_preset", json!({ "id": id })).await;
        }
        forget(&db, first_id).await;
        forget(&db, second_id).await;
    }

    #[tokio::test]
    async fn a_domain_problem_is_a_tool_error() {
        let app = app();
        let (status, _, bytes) = send(
            &app,
            "POST",
            "/api/mcp",
            Some(OWNER),
            None,
            Some(&rpc(
                8,
                "tools/call",
                json!({
                    "name": "log_run",
                    "arguments": { "on_date": ON_DATE, "distance_km": -1, "minutes": 57 }
                }),
            )),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        let body = parse(&bytes);
        assert!(body.get("error").is_none());
        assert_eq!(body["result"]["isError"], true);
        assert_eq!(
            body["result"]["content"][0]["text"],
            "A distance needs to be a number of kilometres"
        );
    }

    #[tokio::test]
    async fn the_protected_resource_document_names_the_log() {
        let (status, _, bytes) = send(
            &app(),
            "GET",
            "/api/oauth-protected-resource",
            None,
            None,
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        let body = parse(&bytes);
        assert_eq!(body["resource"], "http://localhost:8080/training/mcp");
        assert_eq!(
            body["authorization_servers"],
            json!(["http://localhost:8080/identity"])
        );
        assert_eq!(body["scopes_supported"], json!(["training"]));
        assert_eq!(body["bearer_methods_supported"], json!(["header"]));
    }

    #[tokio::test]
    async fn only_post_is_allowed_on_the_mcp_path() {
        for method in ["GET", "DELETE"] {
            let (status, headers, _) = send(&app(), method, "/api/mcp", None, None, None).await;
            assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{method}");
            assert_eq!(headers.get(header::ALLOW).unwrap(), "POST");
        }
    }

    #[tokio::test]
    async fn a_run_is_logged_and_changed_as_blocks() {
        let state = test_state();
        let db = state.db.clone();
        let app = init_router(state);
        // A week no other test logs in.
        let on_date = "2412-03-04";

        let logged = tool(
            &app,
            40,
            "log_run",
            json!({
                "on_date": on_date,
                "distance_km": 11.2,
                "minutes": 55,
                "blocks": [
                    { "kind": "steady", "name": "warmup", "minutes": 15 },
                    { "kind": "repeats", "repetitions": 5, "distance_m": 1000, "seconds": 210, "recovery_seconds": 90 },
                    { "kind": "steady", "name": "cooldown", "minutes": 10 }
                ]
            }),
        )
        .await;
        let session = &logged["result"]["structuredContent"];
        assert_eq!(
            session["text"],
            "Run on 2412-03-04, 11.2 km in 55 min, 4:55 /km. warmup 15 min; 5 × 1000 m in 3:30, 1:30 rest; cooldown 10 min."
        );
        assert_eq!(
            session["blocks"][0],
            json!({ "kind": "steady", "name": "warmup", "minutes": 15.0 })
        );
        assert_eq!(session["blocks"][1]["kind"], "repeats");
        let id = session["id"].as_str().unwrap().to_string();

        let (status, _, bytes) = send(
            &app,
            "GET",
            &format!("/api/sessions/{id}"),
            None,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let stored: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            stored["body"],
            json!({
                "sport": "run",
                "distance": 11_200,
                "duration": 3_300,
                "blocks": [
                    { "kind": "steady", "duration": 900, "name": "warmup" },
                    { "kind": "repeats", "repetitions": 5, "distance": 1000, "duration": 210, "recovery": 90 },
                    { "kind": "steady", "duration": 600, "name": "cooldown" }
                ]
            })
        );

        // The watch's totals stay when the blocks change.
        let updated = tool(
            &app,
            41,
            "update_session",
            json!({
                "id": id,
                "blocks": [
                    { "kind": "steady", "name": "warmup", "minutes": 15 },
                    { "kind": "repeats", "repetitions": 6, "distance_m": 1000, "seconds": 210, "recovery_seconds": 90 }
                ]
            }),
        )
        .await;
        let updated = &updated["result"]["structuredContent"];
        assert_eq!(updated["kilometres"], 11.2);
        assert_eq!(updated["minutes"], 55.0);
        assert_eq!(updated["blocks"].as_array().unwrap().len(), 2);

        assert_eq!(
            tool_error(
                &app,
                42,
                "update_session",
                json!({ "id": id, "minutes": 30 })
            )
            .await,
            "The blocks add up to more than the session"
        );
        assert_eq!(
            tool_error(
                &app,
                43,
                "update_session",
                json!({ "id": id, "blocks": [{ "kind": "exercise", "name": "squat", "sets": [{ "reps": 5 }] }] }),
            )
            .await,
            "Exercises belong on a strength session"
        );

        let summed = tool(
            &app,
            44,
            "log_strength",
            json!({
                "on_date": on_date,
                "blocks": [
                    { "kind": "steady", "name": "row", "minutes": 10 },
                    { "kind": "exercise", "name": "squat", "sets": [{ "reps": 5, "weight_kg": 100 }] }
                ]
            }),
        )
        .await;
        let strength = &summed["result"]["structuredContent"];
        assert_eq!(
            strength["text"],
            "Strength on 2412-03-04: row 10 min. squat 5 × 100 kg."
        );
        let strength_id = strength["id"].as_str().unwrap().to_string();

        forget(&db, Uuid::parse_str(&id).unwrap()).await;
        forget(&db, Uuid::parse_str(&strength_id).unwrap()).await;
    }

    #[tokio::test]
    async fn a_session_keeps_its_effort_load_and_note() {
        let state = test_state();
        let db = state.db.clone();
        let app = init_router(state);
        let on_date = "2413-01-07";

        let logged = tool(
            &app,
            50,
            "log_ski",
            json!({ "on_date": on_date, "distance_km": 30, "minutes": 120, "effort": 4, "note": " easy, good glide " }),
        )
        .await;
        let ski = &logged["result"]["structuredContent"];
        assert_eq!(ski["effort"], 4);
        assert_eq!(ski["load"], 480);
        assert_eq!(ski["note"], "easy, good glide");
        assert_eq!(
            ski["text"],
            "Ski on 2413-01-07, 30 km in 120 min, 4:00 /km. Effort 4, load 480. Note: \"easy, good glide\""
        );
        let id = ski["id"].as_str().unwrap().to_string();

        let rated = tool(&app, 51, "rate_session", json!({ "id": id, "effort": 7 })).await;
        let rated = &rated["result"]["structuredContent"];
        assert_eq!(rated["effort"], 7);
        assert_eq!(rated["load"], 840);
        assert_eq!(rated["note"], "easy, good glide");
        assert_eq!(rated["kilometres"], 30.0);

        let updated = tool(
            &app,
            52,
            "update_session",
            json!({ "id": id, "minutes": 110, "note": "" }),
        )
        .await;
        let updated = &updated["result"]["structuredContent"];
        assert_eq!(updated["effort"], 7);
        assert_eq!(updated["load"], 770);
        assert!(updated.get("note").is_none(), "{updated}");

        assert_eq!(
            tool_error(&app, 53, "rate_session", json!({ "id": id, "effort": 11 })).await,
            "Effort is a whole number from 1 to 10"
        );
        assert_eq!(
            tool_error(
                &app,
                54,
                "log_run",
                json!({ "on_date": on_date, "distance_km": 5, "minutes": 25, "note": "x".repeat(501) })
            )
            .await,
            "A note can't be over 500 characters"
        );

        let strength = tool(
            &app,
            55,
            "log_strength",
            json!({
                "on_date": on_date,
                "effort": 6,
                "blocks": [{ "kind": "exercise", "name": "squat", "sets": [{ "reps": 5 }] }]
            }),
        )
        .await;
        let strength = &strength["result"]["structuredContent"];
        assert_eq!(strength["effort"], 6);
        assert!(strength.get("load").is_none(), "{strength}");
        assert_eq!(
            strength["text"],
            "Strength on 2413-01-07: squat 5. Effort 6."
        );

        forget(&db, Uuid::parse_str(&id).unwrap()).await;
        forget(
            &db,
            Uuid::parse_str(strength["id"].as_str().unwrap()).unwrap(),
        )
        .await;
    }

    #[tokio::test]
    async fn a_goal_is_set_read_and_changed() {
        let app = app();
        // A run that failed halfway may have left its goal behind.
        let (_, _, bytes) = send(&app, "GET", "/api/goals", None, None, None).await;
        let goals: Vec<Value> = serde_json::from_slice(&bytes).unwrap();
        for stale in goals
            .iter()
            .filter(|goal| goal["name"] == "Birkebeinerrennet test")
        {
            let uri = format!("/api/goals/{}", stale["id"].as_str().unwrap());
            send(&app, "DELETE", &uri, None, None, None).await;
        }
        let created = tool(
            &app,
            60,
            "set_goal",
            json!({
                "name": "Birkebeinerrennet test",
                "event_date": "2026-11-09",
                "sport": "ski",
                "distance_km": 54,
                "target": "3:45:00",
                "note": "The mark was 3:45–4:00 lately."
            }),
        )
        .await;
        let goal = &created["result"]["structuredContent"];
        assert_eq!(goal["target"], "3:45:00");
        assert_eq!(goal["target_pace"], "4:10 /km");
        assert_eq!(goal["days_to_go"], 1);
        let id = goal["id"].as_str().unwrap().to_string();

        let read = tool(&app, 61, "get_goal", json!({})).await;
        let read = &read["result"]["structuredContent"];
        assert_eq!(read["goal"]["id"], id);
        assert_eq!(
            read["text"],
            "Birkebeinerrennet test, ski, 54 km on 2026-11-09, target 3:45:00 (4:10 /km), 1 day to go. Note: \"The mark was 3:45–4:00 lately.\"\nNo phases yet. Add them with set_phase."
        );

        let changed = tool(
            &app,
            62,
            "set_goal",
            json!({ "id": id, "target": "3:50", "note": "" }),
        )
        .await;
        let changed = &changed["result"]["structuredContent"];
        assert_eq!(changed["target"], "3:50:00");
        assert_eq!(changed["kilometres"], 54.0);
        assert!(changed.get("note").is_none(), "{changed}");

        assert_eq!(
            tool_error(&app, 63, "set_goal", json!({ "name": "Half" })).await,
            "A new goal needs a name, event_date, sport, distance_km and target"
        );
        assert_eq!(
            tool_error(&app, 64, "set_goal", json!({ "id": id, "target": "fast" })).await,
            "A target time is h:mm:ss or h:mm, such as 3:45:00"
        );

        let taper = tool(
            &app,
            65,
            "set_phase",
            json!({
                "name": "Taper",
                "starts_on": "2026-11-02",
                "ends_on": "2026-11-09",
                "weekly_hours": 4.5,
                "hard_percent": 10,
                "focus": "Short and sharp."
            }),
        )
        .await;
        let taper = &taper["result"]["structuredContent"];
        assert_eq!(taper["goal_id"], id);
        assert_eq!(taper["current"], true);
        assert_eq!(
            taper["text"],
            "Taper: 2026-11-02 to 2026-11-09, 4.5 h a week, 10 % hard (now). Focus: Short and sharp."
        );
        let taper_id = taper["id"].as_str().unwrap().to_string();

        assert_eq!(
            tool_error(
                &app,
                66,
                "set_phase",
                json!({ "goal_id": id, "name": "Build", "starts_on": "2026-10-01", "ends_on": "2026-11-02", "weekly_hours": 8, "hard_percent": 20 })
            )
            .await,
            "It overlaps the phase \"Taper\""
        );
        let build = tool(
            &app,
            67,
            "set_phase",
            json!({ "goal_id": id, "name": "Build", "starts_on": "2026-10-01", "ends_on": "2026-11-01", "weekly_hours": 8, "hard_percent": 20 }),
        )
        .await;
        assert_eq!(build["result"]["structuredContent"]["current"], false);

        let read = tool(&app, 68, "get_goal", json!({})).await;
        let read = &read["result"]["structuredContent"];
        assert_eq!(read["phases"].as_array().unwrap().len(), 2);
        let text = read["text"].as_str().unwrap();
        assert!(
            text.ends_with("\nPhases:\nBuild: 2026-10-01 to 2026-11-01, 8 h a week, 20 % hard.\nTaper: 2026-11-02 to 2026-11-09, 4.5 h a week, 10 % hard (now). Focus: Short and sharp."),
            "{text}"
        );

        let changed = tool(
            &app,
            69,
            "set_phase",
            json!({ "id": taper_id, "weekly_hours": 5, "focus": "" }),
        )
        .await;
        let changed = &changed["result"]["structuredContent"];
        assert_eq!(changed["weekly_hours"], 5.0);
        assert!(changed.get("focus").is_none(), "{changed}");

        let deleted = tool(&app, 70, "delete_phase", json!({ "id": taper_id })).await;
        assert!(deleted["result"]["structuredContent"]["text"]
            .as_str()
            .unwrap()
            .starts_with("Deleted. Taper"));

        let (status, _, _) = send(
            &app,
            "DELETE",
            &format!("/api/goals/{id}"),
            None,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn the_coach_keeps_a_profile_and_a_journal() {
        let _held = crate::router::main::PROFILE_LOCK.lock().await;
        let app = app();
        let before = tool(&app, 70, "get_profile", json!({})).await;
        let before = before["result"]["structuredContent"]["text"]
            .as_str()
            .unwrap()
            .to_string();

        let saved = tool(
            &app,
            71,
            "set_profile",
            json!({ "text": " Classic only. Calf flares past 80 km a week. " }),
        )
        .await;
        assert_eq!(
            saved["result"]["structuredContent"]["text"],
            "Classic only. Calf flares past 80 km a week."
        );
        let read = tool(&app, 72, "get_profile", json!({})).await;
        assert_eq!(
            read["result"]["structuredContent"]["text"],
            "Classic only. Calf flares past 80 km a week."
        );

        let marker = Uuid::new_v4().simple().to_string();
        let added = tool(
            &app,
            73,
            "add_journal_entry",
            json!({ "kind": "decision", "text": format!("Cut volume 20% {marker}"), "review_on": "2026-11-08" }),
        )
        .await;
        let added = &added["result"]["structuredContent"];
        assert_eq!(added["author"], "coach");
        assert_eq!(added["written_on"], "2026-11-08");
        assert_eq!(added["due"], true);
        let id = added["id"].as_str().unwrap().to_string();

        let listed = tool(&app, 74, "list_journal", json!({})).await;
        let text = listed["result"]["structuredContent"]["text"]
            .as_str()
            .unwrap();
        assert!(
            text.contains(&format!(
                "[2026-11-08, decision, by coach, review 2026-11-08, DUE] Cut volume 20% {marker}"
            )),
            "{text}"
        );

        let resolved = tool(&app, 75, "resolve_journal_entry", json!({ "id": id })).await;
        let resolved = &resolved["result"]["structuredContent"];
        assert_eq!(resolved["resolved"], true);
        assert_eq!(resolved["due"], false);

        assert_eq!(
            tool_error(
                &app,
                76,
                "add_journal_entry",
                json!({ "kind": "question", "text": "  " })
            )
            .await,
            "Write the entry"
        );

        let (status, _, _) = send(
            &app,
            "DELETE",
            &format!("/api/journal/{id}"),
            None,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let restore = if before == "The profile is empty." {
            String::new()
        } else {
            before
        };
        tool(&app, 77, "set_profile", json!({ "text": restore })).await;
    }

    #[tokio::test]
    async fn the_summary_reads_week_by_week() {
        let app = app();
        let read = tool(&app, 80, "training_summary", json!({ "weeks": 2 })).await;
        let summary = &read["result"]["structuredContent"];
        let weeks = summary["weeks"].as_array().unwrap();
        assert_eq!(weeks.len(), 2);
        assert_eq!(weeks[0]["week"], "2026-W44");
        assert_eq!(weeks[1]["week"], "2026-W45");
        assert_eq!(weeks[1]["partial"], true);
        let text = summary["text"].as_str().unwrap();
        assert!(
            text.contains("\n2 weeks from 2026-10-26 to 2026-11-08. Over the full week: "),
            "{text}"
        );
        assert!(text.contains("\n2026-W45  "), "{text}");
        assert!(text.contains("(so far)"), "{text}");

        assert_eq!(
            tool_error(&app, 81, "training_summary", json!({ "weeks": 0 })).await,
            "Weeks is a whole number from 1 to 52"
        );
    }

    #[tokio::test]
    async fn the_weekly_review_is_a_prompt() {
        let app = app();
        let (_, _, bytes) = send(
            &app,
            "POST",
            "/api/mcp",
            Some(OWNER),
            None,
            Some(&initialize()),
        )
        .await;
        let init = parse(&bytes);
        assert!(
            init["result"]["capabilities"]["prompts"].is_object(),
            "{init}"
        );
        assert!(init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("start from the weekly_review prompt"));

        let (status, _, bytes) = send(
            &app,
            "POST",
            "/api/mcp",
            Some(OWNER),
            None,
            Some(&rpc(90, "prompts/list", json!({}))),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let listed = parse(&bytes);
        let prompts = listed["result"]["prompts"].as_array().unwrap();
        assert_eq!(prompts.len(), 1, "{listed}");
        assert_eq!(prompts[0]["name"], "weekly_review");
        assert_eq!(prompts[0]["arguments"][0]["name"], "weeks");

        let (status, _, bytes) = send(
            &app,
            "POST",
            "/api/mcp",
            Some(OWNER),
            None,
            Some(&rpc(
                91,
                "prompts/get",
                json!({ "name": "weekly_review", "arguments": { "weeks": "12" } }),
            )),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let got = parse(&bytes);
        let text = got["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap();
        assert!(text.contains("training_summary with weeks = 12"), "{got}");
        assert!(text.contains("add_journal_entry"));
    }

    async fn soft_deleted(pool: &deadpool_diesel::postgres::Pool, id: Uuid) -> bool {
        use crate::database::schema::training_session as session;
        use diesel::prelude::*;
        pool.get()
            .await
            .expect("database connection")
            .interact(move |conn| {
                let deleted: Option<chrono::DateTime<chrono::Utc>> = session::table
                    .filter(session::id.eq(id))
                    .select(session::deleted_at)
                    .first(conn)?;
                Ok::<_, diesel::result::Error>(deleted.is_some())
            })
            .await
            .expect("query")
            .expect("row")
    }

    async fn forget(pool: &deadpool_diesel::postgres::Pool, id: Uuid) {
        use crate::database::schema::training_session as session;
        use diesel::prelude::*;
        pool.get()
            .await
            .expect("database connection")
            .interact(move |conn| {
                diesel::delete(session::table.filter(session::id.eq(id))).execute(conn)
            })
            .await
            .expect("query")
            .expect("delete");
    }
}
