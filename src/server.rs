//! Local HTTP server: serves the embedded UI and answers RPC calls on loopback only.
//! RPC requests must carry the per-launch token in a custom header and a loopback `Host`,
//! so other web pages (cross-site or DNS rebinding) cannot drive the backend.

use crate::rpc::{Backend, is_route};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use rust_embed::RustEmbed;
use serde_json::Value;
use std::sync::Arc;
use tokio::net::TcpListener;

const TOKEN_HEADER: &str = "x-api-tester-token";
const MAXIMUM_REQUEST_BYTES: usize = 64 * 1024 * 1024;
const INDEX: &str = "index.html";

#[derive(RustEmbed)]
#[folder = "web/dist/"]
#[allow_missing = true]
struct Assets;

pub struct AppState {
    pub backend: Backend,
    pub token: String,
    pub port: u16,
}

fn trusted(state: &AppState, headers: &HeaderMap) -> bool {
    let text = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or_default();
    let host = text(header::HOST.as_str());
    let loopback = [format!("127.0.0.1:{}", state.port), format!("localhost:{}", state.port)];
    loopback.iter().any(|allowed| allowed == host) && text(TOKEN_HEADER) == state.token
}

async fn rpc(State(state): State<Arc<AppState>>, Path(route): Path<String>, headers: HeaderMap, body: Bytes) -> Response {
    if !trusted(&state, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !is_route(&route) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let payload = if body.is_empty() { Value::Null } else { serde_json::from_slice(&body).unwrap_or(Value::Null) };
    let language = headers.get(header::ACCEPT_LANGUAGE).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    axum::Json(state.backend.call(&route, payload, &language).await).into_response()
}

async fn asset(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { INDEX } else { path };
    match Assets::get(path) {
        Some(file) => {
            let mime = file.metadata.mimetype().to_owned();
            ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "no-store".to_owned())], file.data).into_response()
        }
        None if path == INDEX => (StatusCode::NOT_FOUND, "web/dist is missing: run `npm run build` in web/ first").into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn serve(listener: TcpListener, state: AppState) -> std::io::Result<()> {
    let app = Router::new()
        .route("/rpc/{route}", post(rpc))
        .fallback(asset)
        .layer(DefaultBodyLimit::max(MAXIMUM_REQUEST_BYTES))
        .with_state(Arc::new(state));
    axum::serve(listener, app).await
}
