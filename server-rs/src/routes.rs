//! REST endpoints of the FolioChef backend.
//!
//! The routes mirror the legacy Express router one to one so the existing
//! React client keeps working without a single change.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use uuid::Uuid;

use crate::error::AppError;
use crate::history_store::Tab;
use crate::AppState;

/// Body accepted by `POST /api/tabs` and `PATCH /api/tabs/{id}`.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct TabPayload {
    /// New tab name.
    #[serde(default)]
    pub name: Option<String>,
    /// Command executed inside the terminal.
    #[serde(default)]
    pub command: Option<String>,
    /// Working directory of the terminal.
    #[serde(default)]
    pub cwd: Option<String>,
}

/// Response body of every mutating endpoint.
#[derive(Debug, serde::Serialize)]
pub struct OkResponse {
    /// Always `true` for a successful request.
    pub ok: bool,
}

/// Response body of `POST /api/paste-image`.
#[derive(Debug, serde::Serialize)]
pub struct PasteImageResponse {
    /// Absolute path of the stored image.
    pub path: String,
    /// Number of stored bytes.
    pub size: usize,
    /// Normalized MIME type of the stored image.
    pub mime: String,
}

/// Failure of `POST /api/paste-image`.
#[derive(Debug)]
pub enum PasteImageError {
    /// The request body is empty.
    BadRequest(&'static str),
    /// The `Content-Type` is missing or not an allowed image type.
    UnsupportedMediaType(&'static str),
    /// Filesystem failure.
    Io(std::io::Error),
}

impl From<std::io::Error> for PasteImageError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl IntoResponse for PasteImageError {
    fn into_response(self) -> Response {
        let (status, error) = match self {
            Self::BadRequest(message) => (StatusCode::BAD_REQUEST, message.to_string()),
            Self::UnsupportedMediaType(message) => {
                (StatusCode::UNSUPPORTED_MEDIA_TYPE, message.to_string())
            }
            Self::Io(err) => {
                tracing::error!(error = %err, "paste-image failed");
                (StatusCode::INTERNAL_SERVER_ERROR, format!("io error: {err}"))
            }
        };

        (status, Json(crate::error::ErrorBody { error })).into_response()
    }
}

/// `POST /api/paste-image` – stores a pasted image under `<data_dir>/uploads`.
pub async fn paste_image(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<PasteImageResponse>, PasteImageError> {
    if body.is_empty() {
        return Err(PasteImageError::BadRequest(
            "request body must not be empty",
        ));
    }

    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| {
            value
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();

    let ext = match mime.as_str() {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => {
            return Err(PasteImageError::UnsupportedMediaType(
                "unsupported Content-Type: expected image/png, image/jpeg, image/webp or image/gif",
            ))
        }
    };

    let uploads = state.config.data_dir.join("uploads");
    tokio::fs::create_dir_all(&uploads).await?;

    // The filename is generated server side; no client input reaches the path.
    let dest = uploads.join(format!("paste-{}.{}", Uuid::new_v4(), ext));
    tokio::fs::write(&dest, &body).await?;

    let path = std::fs::canonicalize(&dest).unwrap_or(dest);

    Ok(Json(PasteImageResponse {
        path: path.to_string_lossy().into_owned(),
        size: body.len(),
        mime,
    }))
}

/// `GET /api/tabs` – lists every known tab.
pub async fn list_tabs(State(state): State<AppState>) -> Result<Json<Vec<Tab>>, AppError> {
    Ok(Json(state.store.load_tabs().await?))
}

/// `POST /api/tabs` – creates a new tab and its session.
pub async fn create_tab(
    State(state): State<AppState>,
    Json(payload): Json<TabPayload>,
) -> Result<Json<Tab>, AppError> {
    let id = Uuid::new_v4().to_string();
    let name = payload
        .name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "Terminal".to_string());
    let command = payload.command.unwrap_or_default();
    let cwd = payload.cwd.unwrap_or_default();

    let tab = Tab::new(id.clone(), name.clone(), command.clone(), cwd.clone());

    let mut tabs = state.store.load_tabs().await?;
    tabs.push(tab.clone());
    state.store.save_tabs(&tabs).await?;

    state
        .sessions
        .create_session(&id, &name, &command, &cwd)
        .await;

    Ok(Json(tab))
}

/// `PATCH /api/tabs/{id}` – updates name, command or working directory.
pub async fn patch_tab(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<TabPayload>,
) -> Result<Json<OkResponse>, AppError> {
    let mut tabs = state.store.load_tabs().await?;

    let Some(index) = tabs.iter().position(|tab| tab.id == id) else {
        return Err(AppError::NotFound(format!("tab {id} not found")));
    };

    let name = payload.name.clone();
    let command = payload.command.clone();
    let cwd = payload.cwd.clone();

    {
        let tab = &mut tabs[index];
        if let Some(name) = name.as_deref() {
            tab.name = name.to_string();
        }
        if let Some(command) = command.as_deref() {
            tab.command = command.to_string();
        }
        if let Some(cwd) = cwd.as_deref() {
            tab.cwd = cwd.to_string();
        }
    }

    state.store.save_tabs(&tabs).await?;

    if let Some(session) = state.sessions.get_session(&id).await {
        session.set_meta(
            name.as_deref(),
            command.as_deref(),
            cwd.as_deref(),
        );
    }

    Ok(Json(OkResponse { ok: true }))
}

/// `DELETE /api/tabs/{id}` – removes the tab, its history and its terminal.
pub async fn delete_tab(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, AppError> {
    let mut tabs = state.store.load_tabs().await?;
    tabs.retain(|tab| tab.id != id);
    state.store.save_tabs(&tabs).await?;

    if let Err(err) = state.store.delete_history(&id).await {
        tracing::warn!(tab = %id, error = %err, "unable to remove the history file");
    }

    state.sessions.remove_session(&id).await;

    Ok(Json(OkResponse { ok: true }))
}

/// `GET /api/history/{id}` – returns the buffered output of a tab.
pub async fn get_history(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<String>>, AppError> {
    if let Some(session) = state.sessions.get_session(&id).await {
        return Ok(Json(session.buffer_snapshot()));
    }

    Ok(Json(state.store.load_history(&id).await?))
}

/// `DELETE /api/history/{id}` – clears the buffered and persisted output.
pub async fn delete_history(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, AppError> {
    state.store.delete_history(&id).await?;

    if let Some(session) = state.sessions.get_session(&id).await {
        session.clear_buffer();
    }

    Ok(Json(OkResponse { ok: true }))
}

/// `POST /api/tabs/{id}/restart` – restarts the terminal of a tab.
pub async fn restart_tab(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, AppError> {
    let Some(session) = state.sessions.get_session(&id).await else {
        return Err(AppError::NotFound(format!("session for tab {id} not found")));
    };

    state.sessions.restart_session(&session).await?;

    Ok(Json(OkResponse { ok: true }))
}

/// Fallback of the `/api` namespace.
pub async fn api_not_found() -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        Json(crate::error::ErrorBody {
            error: "API endpoint not found".to_string(),
        }),
    )
}

/// Middleware enforcing the optional bearer token.
///
/// The token can be supplied as `Authorization: Bearer <token>` or as the
/// `token` query parameter, which is the only option for WebSocket clients.
pub async fn auth_middleware(
    State(state): State<AppState>,
    request: axum::extract::Request,
    next: Next,
) -> Result<Response, AppError> {
    if let Some(expected) = state.config.token.as_deref() {
        let provided = bearer_token(request.headers())
            .or_else(|| query_param(request.uri(), "token"));

        match provided {
            Some(provided) if constant_time_eq(provided.as_bytes(), expected.as_bytes()) => {}
            _ => return Err(AppError::Unauthorized),
        }
    }

    Ok(next.run(request).await)
}

/// Extracts the token of an `Authorization: Bearer <token>` header.
fn bearer_token(headers: &axum::http::HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    let (scheme, token) = value.split_once(' ')?;

    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }

    Some(token.trim().to_string())
}

/// Reads a query parameter from the raw query string of a URI.
fn query_param(uri: &Uri, key: &str) -> Option<String> {
    let query = uri.query()?;
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        if percent_decode(name) == key {
            Some(percent_decode(value))
        } else {
            None
        }
    })
}

/// Decodes percent escapes (and `+`) of a query string component.
fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;

    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        decoded.push(byte);
                        index += 3;
                    }
                    Err(_) => {
                        decoded.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }

    String::from_utf8_lossy(&decoded).into_owned()
}

/// Compares two secrets without leaking their content through timing.
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }

    let mut difference = 0_u8;
    for (left, right) in left.iter().zip(right.iter()) {
        difference |= left ^ right;
    }

    difference == 0
}

/// Serves the built React client and falls back to `index.html` (SPA routing).
pub async fn spa_fallback(index: std::path::PathBuf) -> Response {
    match tokio::fs::read(&index).await {
        Ok(content) => Response::builder()
            .status(StatusCode::OK)
            .header(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            )
            .body(axum::body::Body::from(content))
            .unwrap_or_else(|_| fallback_response()),
        Err(_) => fallback_response(),
    }
}

/// Response used when the client has not been built yet.
fn fallback_response() -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        )
        .body(axum::body::Body::from(
            "Web Terminal Manager backend running. React client is not built yet.",
        ))
        .unwrap_or_else(|_| {
            let mut response = Response::new(axum::body::Body::empty());
            *response.status_mut() = StatusCode::OK;
            response
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_router, AppState, Config};
    use axum::body::{to_bytes, Body};
    use axum::http::{Method, Request};
    use axum::Router;
    use std::net::IpAddr;
    use tempfile::TempDir;
    use tower::ServiceExt;

    /// Builds an application backed by a temporary data directory.
    async fn test_app(dir: &TempDir, token: Option<&str>) -> (Router, AppState) {
        let config = Config {
            host: IpAddr::from([127, 0, 0, 1]),
            port: 3001,
            data_dir: dir.path().join("data"),
            dist_dir: dir.path().join("dist"),
            token: token.map(|token| token.to_string()),
        };

        let state = AppState::new(config).await.expect("state should be created");
        let app = build_router(state.clone());

        (app, state)
    }

    /// Sends a request to the application and returns the response.
    async fn call(app: &Router, request: Request<Body>) -> Response {
        app.clone()
            .oneshot(request)
            .await
            .expect("request should be answered")
    }

    /// Builds a JSON request.
    fn json_request(method: Method, uri: &str, body: serde_json::Value) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .expect("request should be valid")
    }

    /// Reads the body of a response as a string.
    async fn body_text(response: Response) -> String {
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should be readable");
        String::from_utf8_lossy(&bytes).into_owned()
    }

    #[tokio::test]
    async fn get_tabs_returns_an_empty_array_initially() {
        let dir = TempDir::new().expect("temp dir");
        let (app, _state) = test_app(&dir, None).await;

        let response = call(&app, Request::builder().uri("/api/tabs").body(Body::empty()).unwrap()).await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_text(response).await, "[]");
    }

    #[tokio::test]
    async fn post_tabs_creates_a_tab_with_a_uuid() {
        let dir = TempDir::new().expect("temp dir");
        let (app, _state) = test_app(&dir, None).await;

        let response = call(
            &app,
            json_request(
                Method::POST,
                "/api/tabs",
                serde_json::json!({ "name": "Build", "command": "npm run dev", "cwd": "/tmp" }),
            ),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let tab: serde_json::Value =
            serde_json::from_str(&body_text(response).await).expect("body should be json");
        assert_eq!(tab["name"], "Build");
        assert_eq!(tab["command"], "npm run dev");
        assert_eq!(tab["cwd"], "/tmp");
        assert!(
            Uuid::parse_str(tab["id"].as_str().unwrap_or_default()).is_ok(),
            "the tab id should be a uuid"
        );
    }

    #[tokio::test]
    async fn post_tabs_falls_back_to_the_default_name() {
        let dir = TempDir::new().expect("temp dir");
        let (app, _state) = test_app(&dir, None).await;

        let response = call(
            &app,
            json_request(Method::POST, "/api/tabs", serde_json::json!({})),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let tab: serde_json::Value =
            serde_json::from_str(&body_text(response).await).expect("body should be json");
        assert_eq!(tab["name"], "Terminal");
        assert_eq!(tab["command"], "");
        assert_eq!(tab["cwd"], "");
    }

    #[tokio::test]
    async fn created_tabs_are_listed() {
        let dir = TempDir::new().expect("temp dir");
        let (app, _state) = test_app(&dir, None).await;

        let created = call(
            &app,
            json_request(Method::POST, "/api/tabs", serde_json::json!({ "name": "One" })),
        )
        .await;
        let tab: serde_json::Value =
            serde_json::from_str(&body_text(created).await).expect("body should be json");
        let id = tab["id"].as_str().unwrap_or_default().to_string();

        let listed = call(&app, Request::builder().uri("/api/tabs").body(Body::empty()).unwrap()).await;
        let tabs: Vec<serde_json::Value> =
            serde_json::from_str(&body_text(listed).await).expect("body should be json");

        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0]["id"], id);
        assert_eq!(tabs[0]["name"], "One");
    }

    #[tokio::test]
    async fn patch_tab_updates_the_name() {
        let dir = TempDir::new().expect("temp dir");
        let (app, _state) = test_app(&dir, None).await;

        let created = call(
            &app,
            json_request(Method::POST, "/api/tabs", serde_json::json!({ "name": "Old" })),
        )
        .await;
        let tab: serde_json::Value =
            serde_json::from_str(&body_text(created).await).expect("body should be json");
        let id = tab["id"].as_str().unwrap_or_default().to_string();

        let response = call(
            &app,
            json_request(
                Method::PATCH,
                &format!("/api/tabs/{id}"),
                serde_json::json!({ "name": "New" }),
            ),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_text(response).await, r#"{"ok":true}"#);

        let listed = call(&app, Request::builder().uri("/api/tabs").body(Body::empty()).unwrap()).await;
        let tabs: Vec<serde_json::Value> =
            serde_json::from_str(&body_text(listed).await).expect("body should be json");
        assert_eq!(tabs[0]["name"], "New");
    }

    #[tokio::test]
    async fn patch_unknown_tab_returns_not_found() {
        let dir = TempDir::new().expect("temp dir");
        let (app, _state) = test_app(&dir, None).await;

        let response = call(
            &app,
            json_request(
                Method::PATCH,
                &format!("/api/tabs/{}", Uuid::new_v4()),
                serde_json::json!({ "name": "New" }),
            ),
        )
        .await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn delete_tab_removes_it_from_the_list() {
        let dir = TempDir::new().expect("temp dir");
        let (app, _state) = test_app(&dir, None).await;

        let created = call(
            &app,
            json_request(Method::POST, "/api/tabs", serde_json::json!({ "name": "Temp" })),
        )
        .await;
        let tab: serde_json::Value =
            serde_json::from_str(&body_text(created).await).expect("body should be json");
        let id = tab["id"].as_str().unwrap_or_default().to_string();

        let response = call(
            &app,
            Request::builder()
                .method(Method::DELETE)
                .uri(format!("/api/tabs/{id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_text(response).await, r#"{"ok":true}"#);

        let listed = call(&app, Request::builder().uri("/api/tabs").body(Body::empty()).unwrap()).await;
        let tabs: Vec<serde_json::Value> =
            serde_json::from_str(&body_text(listed).await).expect("body should be json");
        assert!(tabs.is_empty());
    }

    #[tokio::test]
    async fn history_of_an_unknown_tab_is_empty() {
        let dir = TempDir::new().expect("temp dir");
        let (app, _state) = test_app(&dir, None).await;

        let response = call(
            &app,
            Request::builder()
                .uri(format!("/api/history/{}", Uuid::new_v4()))
                .body(Body::empty())
                .unwrap(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_text(response).await, "[]");
    }

    #[tokio::test]
    async fn history_with_an_invalid_tab_id_is_rejected() {
        let dir = TempDir::new().expect("temp dir");
        let (app, _state) = test_app(&dir, None).await;

        let response = call(
            &app,
            Request::builder()
                .uri("/api/history/..%2F..%2Fetc%2Fpasswd")
                .body(Body::empty())
                .unwrap(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn delete_history_clears_the_buffer() {
        let dir = TempDir::new().expect("temp dir");
        let (app, state) = test_app(&dir, None).await;
        let id = Uuid::new_v4().to_string();

        let session = state
            .sessions
            .create_session(&id, "Terminal", "", "")
            .await;
        session.append_output("chunk");

        let response = call(
            &app,
            Request::builder()
                .method(Method::DELETE)
                .uri(format!("/api/history/{id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_text(response).await, r#"{"ok":true}"#);
        assert!(session.buffer_snapshot().is_empty());

        let listed = call(
            &app,
            Request::builder()
                .uri(format!("/api/history/{id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(body_text(listed).await, "[]");
    }

    #[tokio::test]
    async fn restart_of_an_unknown_tab_returns_not_found() {
        let dir = TempDir::new().expect("temp dir");
        let (app, _state) = test_app(&dir, None).await;

        let response = call(
            &app,
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/tabs/{}/restart", Uuid::new_v4()))
                .body(Body::empty())
                .unwrap(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn unknown_api_routes_return_not_found() {
        let dir = TempDir::new().expect("temp dir");
        let (app, _state) = test_app(&dir, None).await;

        let response = call(
            &app,
            Request::builder().uri("/api/nope").body(Body::empty()).unwrap(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn api_requires_the_token_when_one_is_configured() {
        let dir = TempDir::new().expect("temp dir");
        let (app, _state) = test_app(&dir, Some("s3cret")).await;

        let denied = call(&app, Request::builder().uri("/api/tabs").body(Body::empty()).unwrap()).await;
        assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);

        let allowed = call(
            &app,
            Request::builder()
                .uri("/api/tabs")
                .header(header::AUTHORIZATION, "Bearer s3cret")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(allowed.status(), StatusCode::OK);

        let wrong = call(
            &app,
            Request::builder()
                .uri("/api/tabs")
                .header(header::AUTHORIZATION, "Bearer nope")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn api_accepts_the_token_as_query_parameter() {
        let dir = TempDir::new().expect("temp dir");
        let (app, _state) = test_app(&dir, Some("s3cret")).await;

        let response = call(
            &app,
            Request::builder()
                .uri("/api/tabs?token=s3cret")
                .body(Body::empty())
                .unwrap(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn static_routes_fall_back_to_the_index_html() {
        let dir = TempDir::new().expect("temp dir");
        let dist = dir.path().join("dist");
        tokio::fs::create_dir_all(&dist).await.expect("dist should exist");
        tokio::fs::write(dist.join("index.html"), "<html>client</html>")
            .await
            .expect("index should be written");

        let (app, _state) = test_app(&dir, None).await;

        let response = call(
            &app,
            Request::builder()
                .uri("/settings")
                .body(Body::empty())
                .unwrap(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_text(response).await, "<html>client</html>");
    }

    #[tokio::test]
    async fn missing_client_reports_that_it_is_not_built_yet() {
        let dir = TempDir::new().expect("temp dir");
        let (app, _state) = test_app(&dir, None).await;

        let response = call(&app, Request::builder().uri("/").body(Body::empty()).unwrap()).await;

        assert_eq!(response.status(), StatusCode::OK);
        assert!(body_text(response).await.contains("React client is not built yet"));
    }

    #[test]
    fn bearer_tokens_are_extracted_from_the_authorization_header() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer s3cret"),
        );

        assert_eq!(bearer_token(&headers).as_deref(), Some("s3cret"));

        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Basic abc"));

        assert_eq!(bearer_token(&headers), None);
    }

    #[test]
    fn query_parameters_are_decoded() {
        let uri: Uri = "/ws?tabId=abc&token=a%20b".parse().expect("uri should be valid");

        assert_eq!(query_param(&uri, "token").as_deref(), Some("a b"));
        assert_eq!(query_param(&uri, "missing"), None);
    }

    #[test]
    fn constant_time_comparison_rejects_different_secrets() {
        assert!(constant_time_eq(b"token", b"token"));
        assert!(!constant_time_eq(b"token", b"toke"));
        assert!(!constant_time_eq(b"token", b"tokes"));
    }

    #[tokio::test]
    async fn paste_image_stores_png_under_uploads() {
        let dir = TempDir::new().expect("temp dir");
        let (app, state) = test_app(&dir, None).await;
        let payload = b"\x89PNG\r\n\x1a\nfake-png-bytes";

        let response = call(
            &app,
            Request::builder()
                .method(Method::POST)
                .uri("/api/paste-image")
                .header(header::CONTENT_TYPE, "image/png; charset=binary")
                .body(Body::from(payload.as_slice()))
                .unwrap(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let json: serde_json::Value =
            serde_json::from_str(&body_text(response).await).expect("body should be json");
        assert_eq!(json["size"], payload.len());
        assert_eq!(json["mime"], "image/png");

        let path = std::path::PathBuf::from(json["path"].as_str().expect("path should be a string"));
        let uploads = std::fs::canonicalize(state.config.data_dir.join("uploads"))
            .expect("uploads dir should exist");
        assert_eq!(path.parent(), Some(uploads.as_path()));
        let file_name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        assert!(file_name.starts_with("paste-") && file_name.ends_with(".png"));
        assert_eq!(std::fs::read(&path).expect("stored file should be readable"), payload);
    }

    #[tokio::test]
    async fn paste_image_rejects_an_empty_body() {
        let dir = TempDir::new().expect("temp dir");
        let (app, _state) = test_app(&dir, None).await;

        let response = call(
            &app,
            Request::builder()
                .method(Method::POST)
                .uri("/api/paste-image")
                .header(header::CONTENT_TYPE, "image/png")
                .body(Body::empty())
                .unwrap(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn paste_image_rejects_unsupported_content_types() {
        let dir = TempDir::new().expect("temp dir");
        let (app, state) = test_app(&dir, None).await;

        let response = call(
            &app,
            Request::builder()
                .method(Method::POST)
                .uri("/api/paste-image")
                .header(header::CONTENT_TYPE, "text/plain")
                .body(Body::from("hello"))
                .unwrap(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

        let missing = call(
            &app,
            Request::builder()
                .method(Method::POST)
                .uri("/api/paste-image")
                .body(Body::from("hello"))
                .unwrap(),
        )
        .await;
        assert_eq!(missing.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

        assert!(!state.config.data_dir.join("uploads").exists());
    }
}
