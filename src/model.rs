//! Wire types shared with the web UI (`web/src/shared/model.ts`). Field names follow
//! the TypeScript model so the UI talks to this backend unchanged.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub mod method {
    pub const GET: &str = "GET";
    pub const POST: &str = "POST";
    pub const PUT: &str = "PUT";
    pub const PATCH: &str = "PATCH";
    pub const HEAD: &str = "HEAD";
    pub const SUPPORTED: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
}

pub mod body_kind {
    pub const NONE: &str = "none";
    pub const JSON: &str = "json";
    pub const TEXT: &str = "text";
    pub const FORM: &str = "form";
    pub const MULTIPART: &str = "multipart";
    pub const BINARY: &str = "binary";
    pub const ALL: [&str; 6] = [NONE, JSON, TEXT, FORM, MULTIPART, BINARY];
}

pub mod auth_kind {
    pub const NONE: &str = "none";
    pub const INHERIT: &str = "inherit";
    pub const BASIC: &str = "basic";
    pub const BEARER: &str = "bearer";
    pub const API_KEY: &str = "apiKey";
    /// Windows integrated authentication with the signed-in user (Negotiate / NTLM).
    pub const WINDOWS: &str = "windows";
    pub const ALL: [&str; 6] = [NONE, INHERIT, BASIC, BEARER, API_KEY, WINDOWS];
}

pub mod key_location {
    pub const HEADER: &str = "header";
    pub const QUERY: &str = "query";
}

pub mod mime {
    pub const JSON: &str = "application/json";
    pub const TEXT: &str = "text/plain; charset=utf-8";
    pub const FORM: &str = "application/x-www-form-urlencoded";
    pub const BINARY: &str = "application/octet-stream";
    pub const MULTIPART: &str = "multipart/form-data";
}

pub mod limits {
    pub const TIMEOUT_MS: f64 = 30_000.0;
    pub const REDIRECTS: usize = 10;
    pub const PREVIEW_BYTES: usize = 1024 * 1024;
    pub const BINARY_PREVIEW_BYTES: usize = 256 * 1024;
    pub const BODY_BYTES: usize = 20 * 1024 * 1024;
    pub const CACHED_BODY_BYTES: usize = 40 * 1024 * 1024;
    pub const CACHED_PREVIEW_BYTES: usize = 8 * 1024 * 1024;
    pub const BATCH_REQUESTS: usize = 1000;
    pub const BATCH_DELAY_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
    pub const COOKIE_ENVIRONMENTS: usize = 16;
    pub const RETAINED_RUNS: usize = 8;
    pub const SCHEMA_VERSION: u64 = 1;
    pub const HISTORY_ENTRIES: usize = 100;
    pub const HISTORY_PREVIEW_BYTES: usize = 16 * 1024;
    pub const IMPORT_BYTES: usize = 8 * 1024 * 1024;
    pub const SCRIPT_TIMEOUT_MS: u64 = 2000;
    pub const SCRIPT_MEMORY_BYTES: usize = 64 * 1024 * 1024;
    pub const SCRIPT_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
    pub const SCRIPT_LOG_ENTRIES: usize = 100;
    pub const SCRIPT_LOG_CHARS: usize = 2048;
    pub const SCRIPT_TESTS: usize = 100;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    Configuration,
    Variable,
    File,
    Dns,
    Connection,
    Tls,
    Timeout,
    Cancelled,
    Decode,
    BodyLimit,
    RedirectLimit,
    Extraction,
    Storage,
    Cache,
    Script,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExecutionState {
    Complete,
    Failed,
    Cancelled,
    Skipped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TestState {
    Passed,
    Failed,
    Untested,
    NotApplicable,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RawQuery {
    pub encoded: String,
    pub name: String,
    pub value: String,
    pub no_equals: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pair {
    pub name: String,
    pub value: String,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_equals: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_query: Option<RawQuery>,
}

impl Pair {
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self { name: name.into(), value: value.into(), enabled: true, ..Self::default() }
    }

    /// A non-empty file path, as the UI leaves `file` empty or absent for text fields.
    pub fn file_path(&self) -> Option<&str> {
        self.file.as_deref().filter(|file| !file.is_empty())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub timeout_ms: f64,
    pub follow_redirects: bool,
    pub verify_tls: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { timeout_ms: limits::TIMEOUT_MS, follow_redirects: true, verify_tls: true }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RequestScripts {
    pub enabled: bool,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Auth {
    pub kind: String,
    pub username: String,
    pub password: String,
    pub token: String,
    pub key: String,
    pub value: String,
    pub location: String,
}

impl Default for Auth {
    fn default() -> Self {
        Self {
            kind: auth_kind::NONE.into(),
            username: String::new(),
            password: String::new(),
            token: String::new(),
            key: String::new(),
            value: String::new(),
            location: key_location::HEADER.into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RequestBody {
    pub kind: String,
    pub text: String,
    pub content_type: String,
    pub fields: Vec<Pair>,
    pub file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_size: Option<f64>,
}

impl Default for RequestBody {
    fn default() -> Self {
        Self {
            kind: body_kind::NONE.into(),
            text: String::new(),
            content_type: String::new(),
            fields: Vec::new(),
            file: String::new(),
            file_size: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ApiRequest {
    pub id: String,
    pub name: String,
    pub method: String,
    pub url: String,
    pub params: Vec<Pair>,
    pub headers: Vec<Pair>,
    pub auth: Auth,
    pub body: RequestBody,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Settings>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scripts: Option<RequestScripts>,
    /// Fields the UI may add later survive a round trip through history.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for ApiRequest {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            method: method::GET.into(),
            url: String::new(),
            params: Vec::new(),
            headers: Vec::new(),
            auth: Auth::default(),
            body: RequestBody::default(),
            settings: None,
            scripts: None,
            extra: Map::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Collection {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub requests: Vec<ApiRequest>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth: Option<Auth>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headers: Option<Vec<Pair>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scripts: Option<RequestScripts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Settings>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub kind: ErrorKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl Failure {
    pub fn new(kind: ErrorKind) -> Self {
        Self { kind, field: None, detail: None }
    }

    pub fn with_detail(kind: ErrorKind, detail: impl Into<String>) -> Self {
        Self { kind, field: None, detail: Some(detail.into()) }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AssertionResult {
    pub name: String,
    pub passed: bool,
    pub actual: String,
    pub expected: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual_missing: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ScriptLog {
    pub phase: String,
    pub level: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestResult {
    pub request_id: String,
    pub name: String,
    pub execution: ExecutionState,
    pub test: TestState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub elapsed_ms: f64,
    pub size: usize,
    pub completed_at: String,
    pub headers: Vec<Pair>,
    pub request_headers: Vec<Pair>,
    pub preview: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_available: Option<bool>,
    pub binary: bool,
    pub truncated: bool,
    pub body_available: bool,
    pub verify_tls: bool,
    pub assertions: Vec<AssertionResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Failure>,
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script_logs: Option<Vec<ScriptLog>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iteration: Option<usize>,
}

impl RequestResult {
    /// The result of a request that never ran.
    pub fn skipped(request: &ApiRequest) -> Self {
        Self {
            request_id: request.id.clone(),
            name: request.name.clone(),
            execution: ExecutionState::Skipped,
            test: TestState::NotApplicable,
            status: None,
            status_text: None,
            url: None,
            elapsed_ms: 0.0,
            size: 0,
            completed_at: String::new(),
            headers: Vec::new(),
            request_headers: Vec::new(),
            preview: String::new(),
            preview_available: None,
            binary: false,
            truncated: false,
            body_available: false,
            verify_tls: true,
            assertions: Vec::new(),
            error: None,
            warnings: Vec::new(),
            script_logs: None,
            iteration: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub request: ApiRequest,
    pub result: RequestResult,
    pub environment_id: String,
    pub environment_name: String,
    pub variables: Vec<Pair>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunView {
    pub id: String,
    pub done: bool,
    pub current: String,
    pub total: usize,
    pub elapsed_ms: f64,
    pub results: Vec<RequestResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evicted_bodies: Option<Vec<usize>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evicted_previews: Option<Vec<usize>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieRecord {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub expires: String,
    pub http_only: bool,
    pub secure: bool,
    pub host_only: bool,
}

/// Applies collection auth (for `inherit`) and common headers the request does not override.
pub fn effective_request(request: &ApiRequest, collection: Option<&Collection>) -> ApiRequest {
    let mut result = request.clone();
    if result.auth.kind == auth_kind::INHERIT {
        result.auth = collection.and_then(|c| c.auth.clone()).unwrap_or_default();
    }
    let overridden: Vec<String> = result.headers.iter().map(|h| h.name.to_lowercase()).collect();
    let mut headers: Vec<Pair> = collection
        .and_then(|c| c.headers.as_ref())
        .map(|common| common.iter().filter(|h| !overridden.contains(&h.name.to_lowercase())).cloned().collect())
        .unwrap_or_default();
    headers.append(&mut result.headers);
    result.headers = headers;
    result
}

/// Variables keep insertion order so history snapshots list them as they were defined.
pub type Variables = indexmap::IndexMap<String, String>;
