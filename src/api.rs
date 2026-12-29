//! Two HTTP servers: the control API (public, token protected) and the renderer's own server on
//! loopback, which only serves the host page, templates and the graphics state.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::config::Config;
use crate::graphics;
use crate::input::InputStats;
use crate::program::Program;

pub struct App {
    pub cfg: Arc<Config>,
    pub program: Arc<Program>,
    pub input: Arc<InputStats>,
    pub graphics: graphics::Control,
    pub graphics_stats: Arc<graphics::Stats>,
    pub backend: &'static str,
    pub backend_problem: Option<String>,
    /// Set by the watchdog when the program pipeline produces output.
    pub ready: std::sync::atomic::AtomicBool,
}

type Shared = State<Arc<App>>;

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn authorize(app: &App, headers: &HeaderMap) -> Result<(), Response> {
    let Some(token) = &app.cfg.control_token else {
        return Err((
            StatusCode::FORBIDDEN,
            "set CONTROL_API_TOKEN to use the control API",
        )
            .into_response());
    };
    let given = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    match given {
        Some(given) if same(given.as_bytes(), token.as_bytes()) => Ok(()),
        _ => Err(StatusCode::UNAUTHORIZED.into_response()),
    }
}

#[derive(Deserialize)]
struct Load {
    /// Name of a bundled template, or a manifest URL from an allowed origin.
    template: String,
    #[serde(default)]
    data: Value,
}

async fn load(State(app): Shared, headers: HeaderMap, Json(body): Json<Load>) -> Response {
    if let Err(r) = authorize(&app, &headers) {
        return r;
    }
    match graphics::resolve_manifest(&app.cfg, &body.template) {
        Ok(manifest) => {
            let data = if body.data.is_null() {
                json!({})
            } else {
                body.data
            };
            app.graphics.load(manifest, data);
            Json(app.graphics.state()).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
struct Update {
    data: Value,
}

async fn update(State(app): Shared, headers: HeaderMap, Json(body): Json<Update>) -> Response {
    if let Err(r) = authorize(&app, &headers) {
        return r;
    }
    app.graphics.update(body.data);
    Json(app.graphics.state()).into_response()
}

async fn action(State(app): Shared, headers: HeaderMap, Path(action): Path<String>) -> Response {
    if let Err(r) = authorize(&app, &headers) {
        return r;
    }
    match action.as_str() {
        "play" => app.graphics.set_playing(true),
        "stop" => app.graphics.set_playing(false),
        "clear" => app.graphics.clear(),
        _ => return StatusCode::NOT_FOUND.into_response(),
    }
    Json(app.graphics.state()).into_response()
}

async fn status(State(app): Shared, headers: HeaderMap) -> Response {
    if let Err(r) = authorize(&app, &headers) {
        return r;
    }
    Json(json!({
        "backend": app.backend,
        "backendProblem": app.backend_problem,
        "input": {
            "videoFrames": app.input.video_frames.load(Ordering::Relaxed),
            "audioBuffers": app.input.audio_buffers.load(Ordering::Relaxed),
            "restarts": app.input.restarts.load(Ordering::Relaxed),
        },
        "graphics": {
            "rendererRunning": app.graphics_stats.running.load(Ordering::Relaxed),
            "frames": app.graphics_stats.frames.load(Ordering::Relaxed),
            "restarts": app.graphics_stats.restarts.load(Ordering::Relaxed),
            "state": app.graphics.state(),
        },
        "outputs": app.program.outputs.iter().map(|o| o.status()).collect::<Vec<_>>(),
    }))
    .into_response()
}

pub fn control_router(app: Arc<App>) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route(
            "/ready",
            get(|State(app): Shared| async move {
                if app.ready.load(Ordering::Relaxed) {
                    (StatusCode::OK, "ready")
                } else {
                    (StatusCode::SERVICE_UNAVAILABLE, "not ready")
                }
            }),
        )
        .route(
            "/version",
            get(|| async { Json(json!({ "version": env!("CARGO_PKG_VERSION") })) }),
        )
        .route(
            "/openapi.json",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "application/json")],
                    include_str!("openapi.json"),
                )
            }),
        )
        .route("/status", get(status))
        .route("/graphics/load", post(load))
        .route("/graphics/update", post(update))
        .route("/graphics/{action}", post(action))
        .with_state(app)
}

#[derive(Deserialize)]
struct Since {
    since: Option<u64>,
}

/// Long poll: answers when the graphics state is newer than `since`.
async fn state(
    State(control): State<graphics::Control>,
    Query(q): Query<Since>,
) -> Json<graphics::State> {
    let mut rx = control.subscribe();
    if let Some(since) = q.since {
        let changed = rx.wait_for(|s| s.revision != since);
        let _ = tokio::time::timeout(Duration::from_secs(20), changed).await;
    }
    Json(control.state())
}

async fn file(State(web_dir): State<Arc<str>>, Path(path): Path<String>) -> Response {
    if path
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
        || path.contains('\\')
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let kind = match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("json") => "application/json",
        Some("css") => "text/css",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    };
    match tokio::fs::read(std::path::Path::new(web_dir.as_ref()).join(path)).await {
        Ok(body) => ([(header::CONTENT_TYPE, kind)], body).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// What the renderer page may load. Redirects are checked against this too.
fn content_security_policy(allowed_origins: &[String]) -> String {
    let origins: String = allowed_origins
        .iter()
        .filter(|o| !o.contains([';', ',', ' ']))
        .map(|o| format!(" {o}"))
        .collect();
    format!(
        "default-src 'none'; script-src 'self'{origins}; connect-src 'self'{origins}; \
         style-src 'self' 'unsafe-inline'{origins}; img-src 'self' data:{origins}; \
         media-src 'self'{origins}; font-src 'self' data:{origins}; frame-src 'none'; \
         object-src 'none'; base-uri 'none'; form-action 'none'"
    )
}

pub fn renderer_router(
    web_dir: &str,
    control: graphics::Control,
    allowed_origins: &[String],
) -> Router {
    let policy = HeaderValue::from_str(&content_security_policy(allowed_origins))
        .unwrap_or_else(|_| HeaderValue::from_static("default-src 'self'"));
    let files = Router::new()
        .route("/{*path}", get(file))
        .with_state(Arc::<str>::from(web_dir));
    Router::new()
        .route("/state", get(state))
        .with_state(control)
        .merge(files)
        .layer(axum::middleware::map_response(
            move |mut response: Response| {
                let policy = policy.clone();
                async move {
                    response
                        .headers_mut()
                        .insert(header::CONTENT_SECURITY_POLICY, policy);
                    response
                }
            },
        ))
}
