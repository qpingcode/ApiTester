//! Executes one request: scripts, variable substitution, auth, redirects, cookies and body capture.

mod body;
pub mod cookies;
mod response;
mod windows_auth;

use crate::error::{AppError, AppResult};
use crate::model::{
    ApiRequest, ErrorKind, ExecutionState, Failure, Pair, RequestResult, Settings, TestState, Variables, auth_kind,
    body_kind, key_location, limits, method,
};
use crate::script::{ScriptContext, ScriptFailure, phase, run_script};
use crate::storage::truncate_utf8;
use crate::urls::{parse_query, query_url, substitute, url_for_sending};
use base64::Engine;
use body::{PreparedBody, prepare_body};
use cookies::Jar;
use reqwest::header::{HeaderName, HeaderValue};
use std::collections::HashSet;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use url::Url;
use windows_auth::Handshake;

const MAXIMUM_TIMER_MS: f64 = 2_147_483_647.0;
const WARNING_CONTENT_TYPE: &str = "contentType";

mod header {
    pub const AUTHORIZATION: &str = "authorization";
    pub const CONTENT_TYPE: &str = "content-type";
    pub const CONTENT_LENGTH: &str = "content-length";
    pub const COOKIE: &str = "cookie";
    pub const HOST: &str = "host";
    pub const CONNECTION: &str = "connection";
}

/// Everything a run needs from one execution.
pub struct Execution {
    pub result: RequestResult,
    /// The request as sent (variables resolved, auth expanded), recorded in history.
    pub sent_request: Option<ApiRequest>,
    pub body: Option<Vec<u8>>,
    pub writes: Variables,
    pub unsets: Vec<String>,
}

struct State {
    request: ApiRequest,
    variables: Variables,
    result: RequestResult,
    sent_request: Option<ApiRequest>,
    started: Option<Instant>,
    timed_out: bool,
}

fn has_header(headers: &[Pair], name: &str) -> bool {
    headers.iter().any(|h| h.name.eq_ignore_ascii_case(name))
}

fn elapsed_ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn http_url(text: &str) -> AppResult<Url> {
    let mut url = Url::parse(text).map_err(|_| AppError::field(ErrorKind::Configuration, "url"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::field(ErrorKind::Configuration, "url"));
    }
    url.set_fragment(None);
    Ok(url)
}

fn host_header(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    }
}

fn append_script_output(result: &mut RequestResult, logs: Vec<crate::model::ScriptLog>, tests: Vec<crate::model::AssertionResult>) {
    result.script_logs.get_or_insert_with(Vec::new).extend(logs);
    result.assertions.extend(tests);
}

fn script_error(result: &mut RequestResult, failure: ScriptFailure, field: &str) -> AppError {
    if let Some(output) = failure.output {
        append_script_output(result, output.logs, output.tests);
    }
    AppError::detail(ErrorKind::Script, field, failure.message)
}

/// Converts an error to the result failure, with cancellation and timeout taking precedence.
fn failure(error: AppError, cancel: &CancellationToken, timed_out: bool) -> Failure {
    if timed_out {
        Failure::new(ErrorKind::Timeout)
    } else if cancel.is_cancelled() {
        Failure::new(ErrorKind::Cancelled)
    } else {
        error.to_failure()
    }
}

pub async fn execute_request(request: ApiRequest, settings: &Settings, variables: &Variables, jar: &Jar, outer: &CancellationToken) -> Execution {
    let cancel = outer.child_token();
    let mut result = RequestResult::skipped(&request);
    result.execution = ExecutionState::Failed;
    result.test = TestState::Failed;
    result.verify_tls = settings.verify_tls;
    result.script_logs = Some(Vec::new());
    let initial = variables.clone();
    let mut state = State { request, variables: variables.clone(), result, sent_request: None, started: None, timed_out: false };

    match execute(&mut state, settings, jar, &cancel).await {
        Ok(bytes) => {
            let mut writes = Variables::new();
            for (key, value) in &state.variables {
                if initial.get(key) != Some(value) {
                    writes.insert(key.clone(), value.clone());
                }
            }
            let result = &mut state.result;
            result.test = if result.error.is_some() || result.assertions.iter().any(|a| !a.passed) {
                TestState::Failed
            } else if result.assertions.is_empty() {
                TestState::Untested
            } else {
                TestState::Passed
            };
            result.completed_at = now_iso();
            let failed = result.error.is_some();
            let unsets = initial.keys().filter(|key| !state.variables.contains_key(*key)).cloned().collect();
            Execution {
                result: state.result,
                sent_request: state.sent_request,
                body: Some(bytes),
                writes: if failed { Variables::new() } else { writes },
                unsets: if failed { Vec::new() } else { unsets },
            }
        }
        Err(error) => {
            let result = &mut state.result;
            let failure = failure(error, &cancel, state.timed_out);
            let cancelled = failure.kind == ErrorKind::Cancelled;
            result.error = Some(failure);
            result.execution = if cancelled { ExecutionState::Cancelled } else { ExecutionState::Failed };
            result.test = if cancelled { TestState::NotApplicable } else { TestState::Failed };
            result.elapsed_ms = state.started.map(elapsed_ms).unwrap_or(0.0);
            result.completed_at = now_iso();
            Execution { result: state.result, sent_request: state.sent_request, body: None, writes: Variables::new(), unsets: Vec::new() }
        }
    }
}

async fn execute(state: &mut State, settings: &Settings, jar: &Jar, cancel: &CancellationToken) -> AppResult<Vec<u8>> {
    if cancel.is_cancelled() {
        return Err(AppError::new(ErrorKind::Cancelled));
    }
    run_before_script(state, cancel).await?;
    state.sent_request = Some(state.request.clone());
    if !method::SUPPORTED.contains(&state.request.method.as_str())
        || !settings.timeout_ms.is_finite()
        || settings.timeout_ms <= 0.0
        || settings.timeout_ms > MAXIMUM_TIMER_MS
    {
        return Err(AppError::field(ErrorKind::Configuration, "settings"));
    }
    let mut prepared = prepare(state).await?;
    state.started = Some(Instant::now());
    let timeout = tokio::time::sleep(Duration::from_secs_f64(settings.timeout_ms / 1000.0));
    let exchange = exchange(&mut prepared, &mut state.result, settings, jar);
    let (bytes, content_type) = tokio::select! {
        outcome = exchange => outcome?,
        _ = cancel.cancelled() => return Err(AppError::new(ErrorKind::Cancelled)),
        _ = timeout => {
            state.timed_out = true;
            cancel.cancel();
            return Err(AppError::new(ErrorKind::Timeout));
        }
    };
    state.result.elapsed_ms = state.started.map(elapsed_ms).unwrap_or(0.0);
    let text = capture_body(&mut state.result, &bytes, &content_type);
    run_after_script(state, &text, cancel).await;
    Ok(bytes)
}

async fn run_before_script(state: &mut State, cancel: &CancellationToken) -> AppResult<()> {
    let Some(scripts) = state.request.scripts.clone().filter(|s| s.enabled && !s.before.trim().is_empty()) else { return Ok(()) };
    let context = ScriptContext {
        phase: phase::BEFORE,
        request: &state.request,
        variables: &state.variables,
        response: None,
        response_text: "",
    };
    match run_script(&scripts.before, context, cancel).await {
        Ok(mut output) => {
            if output.request.url != state.request.url {
                output.request.params = parse_query(&output.request.url);
            }
            state.request = output.request;
            state.variables = output.variables;
            append_script_output(&mut state.result, output.logs, output.tests);
            Ok(())
        }
        Err(failure) => Err(script_error(&mut state.result, failure, phase::BEFORE)),
    }
}

async fn run_after_script(state: &mut State, text: &str, cancel: &CancellationToken) {
    let Some(scripts) = state.request.scripts.clone().filter(|s| s.enabled && !s.after.trim().is_empty()) else { return };
    let context = ScriptContext {
        phase: phase::AFTER,
        request: &state.request,
        variables: &state.variables,
        response: Some(&state.result),
        response_text: text,
    };
    match run_script(&scripts.after, context, cancel).await {
        Ok(output) => {
            state.variables = output.variables;
            append_script_output(&mut state.result, output.logs, output.tests);
        }
        Err(script_failure) => {
            let error = script_error(&mut state.result, script_failure, phase::AFTER);
            state.result.error = Some(failure(error, cancel, false));
        }
    }
}

/// The resolved request, ready to send.
struct Prepared {
    url: Url,
    method: String,
    headers: Vec<Pair>,
    authentication_headers: HashSet<String>,
    /// Answer Negotiate / NTLM challenges with the signed-in Windows user.
    windows_auth: bool,
    body: Option<PreparedBody>,
}

async fn prepare(state: &mut State) -> AppResult<Prepared> {
    let request = &state.request;
    let variables = &state.variables;
    let replace = |value: &str, field: &str| substitute(value, variables, field);

    let mut params = Vec::with_capacity(request.params.len());
    for p in &request.params {
        params.push(if p.enabled {
            Pair { name: replace(&p.name, "params")?, value: replace(&p.value, "params")?, ..p.clone() }
        } else {
            p.clone()
        });
    }
    let mut url = http_url(&query_url(&url_for_sending(&replace(&request.url, "url")?), &params))?;
    let mut headers = Vec::new();
    for h in request.headers.iter().filter(|h| h.enabled) {
        headers.push(Pair { name: replace(&h.name, "headers")?, value: replace(&h.value, "headers")?, ..h.clone() });
    }
    let mut authentication_headers = HashSet::new();
    add_authentication(request, &replace, &mut headers, &mut params, &mut url, &mut authentication_headers)?;
    if headers.iter().any(|h| {
        h.name.eq_ignore_ascii_case(header::CONTENT_LENGTH)
            || (request.body.kind == body_kind::MULTIPART && h.name.eq_ignore_ascii_case(header::CONTENT_TYPE))
    }) {
        return Err(AppError::detail(ErrorKind::Configuration, "headers", "Managed header"));
    }
    let body = prepare_body(request, &replace).await?;
    if let Some(body) = &body {
        match headers.iter().find(|h| h.name.eq_ignore_ascii_case(header::CONTENT_TYPE)) {
            None => headers.push(Pair::new(header::CONTENT_TYPE, &body.content_type)),
            Some(configured) => {
                if configured.value.split(';').next() != body.content_type.split(';').next() {
                    state.result.warnings.push(WARNING_CONTENT_TYPE.into());
                }
            }
        }
        headers.push(Pair::new(header::CONTENT_LENGTH, body.bytes.len().to_string()));
    }
    state.sent_request = Some(sent_request(request, &replace, &url, params, &headers)?);
    for h in &headers {
        HeaderName::from_bytes(h.name.as_bytes())
            .map_err(|e| AppError::detail(ErrorKind::Configuration, "headers", format!("{e}: {}", h.name)))?;
        HeaderValue::from_str(&h.value)
            .map_err(|e| AppError::detail(ErrorKind::Configuration, "headers", format!("{e}: {}", h.name)))?;
    }
    let windows_auth = request.auth.kind == auth_kind::WINDOWS;
    Ok(Prepared { url, method: request.method.clone(), headers, authentication_headers, windows_auth, body })
}

fn add_authentication(
    request: &ApiRequest,
    replace: &dyn Fn(&str, &str) -> AppResult<String>,
    headers: &mut Vec<Pair>,
    params: &mut Vec<Pair>,
    url: &mut Url,
    authentication_headers: &mut HashSet<String>,
) -> AppResult<()> {
    let auth = &request.auth;
    let (name, value, location) = match auth.kind.as_str() {
        auth_kind::NONE => return Ok(()),
        // The Authorization header is produced per challenge while the request is exchanged.
        auth_kind::WINDOWS if has_header(headers, header::AUTHORIZATION) => {
            return Err(AppError::detail(ErrorKind::Configuration, "auth", "Conflicting authentication"));
        }
        auth_kind::WINDOWS => return Ok(()),
        auth_kind::BASIC => {
            let credentials = format!("{}:{}", replace(&auth.username, "auth")?, replace(&auth.password, "auth")?);
            let encoded = base64::engine::general_purpose::STANDARD.encode(credentials);
            (header::AUTHORIZATION.to_owned(), format!("Basic {encoded}"), key_location::HEADER)
        }
        auth_kind::BEARER => {
            (header::AUTHORIZATION.to_owned(), format!("Bearer {}", replace(&auth.token, "auth")?), key_location::HEADER)
        }
        auth_kind::API_KEY => (replace(&auth.key, "auth")?, replace(&auth.value, "auth")?, auth.location.as_str()),
        _ => return Err(AppError::field(ErrorKind::Configuration, "auth")),
    };
    let conflict = name.is_empty()
        || if location == key_location::HEADER {
            has_header(headers, &name)
        } else {
            params.iter().any(|p| p.enabled && p.name == name)
        };
    if conflict {
        return Err(AppError::detail(ErrorKind::Configuration, "auth", "Conflicting authentication"));
    }
    if location == key_location::HEADER {
        authentication_headers.insert(name.to_lowercase());
        headers.push(Pair::new(name, value));
    } else {
        params.push(Pair::new(name, value));
        *url = http_url(&query_url(url.as_str(), params))?;
    }
    Ok(())
}

/// The request as it will be sent, with variables resolved and scripts disabled, for history.
fn sent_request(
    request: &ApiRequest,
    replace: &dyn Fn(&str, &str) -> AppResult<String>,
    url: &Url,
    params: Vec<Pair>,
    headers: &[Pair],
) -> AppResult<ApiRequest> {
    let mut sent = request.clone();
    sent.url = url.to_string();
    sent.params = params;
    sent.headers = headers.iter().filter(|h| !h.name.eq_ignore_ascii_case(header::CONTENT_LENGTH)).cloned().collect();
    // Every other kind is already expanded into headers or parameters; Windows credentials cannot be.
    if sent.auth.kind != auth_kind::WINDOWS {
        sent.auth.kind = auth_kind::NONE.into();
    }
    match sent.body.kind.as_str() {
        body_kind::JSON | body_kind::TEXT => sent.body.text = replace(&sent.body.text, "body")?,
        body_kind::BINARY => sent.body.file = replace(&sent.body.file, "body")?,
        body_kind::FORM | body_kind::MULTIPART => {
            for field in sent.body.fields.iter_mut().filter(|f| f.enabled) {
                field.name = replace(&field.name, "body")?;
                match field.file_path().map(str::to_owned) {
                    Some(file) => field.file = Some(replace(&file, "body")?),
                    None => {
                        field.value = replace(&field.value, "body")?;
                        field.file = None;
                    }
                }
            }
        }
        _ => {}
    }
    if let Some(scripts) = &mut sent.scripts {
        scripts.enabled = false;
    }
    Ok(sent)
}

/// `keep_alive` keeps one connection open between attempts: an NTLM exchange is bound to its connection.
fn client(settings: &Settings, keep_alive: bool) -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .danger_accept_invalid_certs(!settings.verify_tls)
        .default_headers(reqwest::header::HeaderMap::new())
        .http1_title_case_headers()
        .pool_max_idle_per_host(usize::from(keep_alive))
        .no_proxy()
        .build()
        .map_err(|e| AppError::detail(ErrorKind::Connection, "", e.to_string()))
}

fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

/// Sends the request, following redirects, and reads the body. Returns bytes and content type.
async fn exchange(prepared: &mut Prepared, result: &mut RequestResult, settings: &Settings, jar: &Jar) -> AppResult<(Vec<u8>, String)> {
    let client = client(settings, prepared.windows_auth)?;
    let mut redirects = 0;
    let mut handshake = Handshake::new(prepared.windows_auth, &prepared.url);
    let response = loop {
        let mut headers = outgoing_headers(prepared, jar);
        result.request_headers = headers.clone();
        if let Some((sent, recorded)) = handshake.take_authorization() {
            result.request_headers.push(Pair::new(header::AUTHORIZATION, recorded));
            headers.push(Pair::new(header::AUTHORIZATION, sent));
        }
        result.url = Some(prepared.url.to_string());
        let mut builder = client.request(
            reqwest::Method::from_bytes(prepared.method.as_bytes()).map_err(|_| AppError::field(ErrorKind::Configuration, "settings"))?,
            prepared.url.clone(),
        );
        for h in &headers {
            builder = builder.header(h.name.as_str(), h.value.as_str());
        }
        if let Some(body) = &prepared.body {
            builder = builder.body(body.bytes.clone());
        }
        let response = builder.send().await.map_err(|e| response::classify(&e))?;
        let cookies = response.headers().get_all(reqwest::header::SET_COOKIE).iter().filter_map(|v| v.to_str().ok());
        jar.store(cookies, &prepared.url);
        let status = response.status().as_u16();
        if status == 401 {
            let challenges = response.headers().get_all(reqwest::header::WWW_AUTHENTICATE).iter().filter_map(|v| v.to_str().ok());
            if handshake.answer(&prepared.url, challenges)? {
                // Read the body to the end so the next attempt reuses this connection.
                read_limited(response).await?;
                continue;
            }
        } else {
            handshake.reset();
        }
        let location = response.headers().get(reqwest::header::LOCATION).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let Some(location) = location.filter(|_| settings.follow_redirects && is_redirect(status)) else { break response };
        if redirects >= limits::REDIRECTS {
            return Err(AppError::new(ErrorKind::RedirectLimit));
        }
        redirects += 1;
        follow_redirect(prepared, status, &location)?;
    };
    result.status = Some(response.status().as_u16());
    result.status_text = Some(response.status().canonical_reason().unwrap_or_default().to_owned());
    for (name, value) in response.headers() {
        result.headers.push(Pair::new(name.as_str(), String::from_utf8_lossy(value.as_bytes())));
    }
    let header_text =
        |name: HeaderName| response.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    let content_type = header_text(reqwest::header::CONTENT_TYPE);
    let encoding = header_text(reqwest::header::CONTENT_ENCODING);
    let raw = read_limited(response).await?;
    let bytes = if prepared.method == method::HEAD { raw } else { response::decode_content(raw, Some(encoding.as_str()))? };
    result.size = bytes.len();
    Ok((bytes, content_type))
}

fn outgoing_headers(prepared: &Prepared, jar: &Jar) -> Vec<Pair> {
    let mut headers = prepared.headers.clone();
    if !has_header(&headers, header::HOST) {
        headers.push(Pair::new(header::HOST, host_header(&prepared.url)));
    }
    if !prepared.windows_auth && !has_header(&headers, header::CONNECTION) {
        headers.push(Pair::new(header::CONNECTION, "close"));
    }
    if prepared.body.is_none() && [method::POST, method::PUT, method::PATCH].contains(&prepared.method.as_str()) {
        headers.push(Pair::new(header::CONTENT_LENGTH, "0"));
    }
    if let Some(cookie) = jar.header_for(&prepared.url).filter(|_| !has_header(&headers, header::COOKIE)) {
        headers.push(Pair::new(header::COOKIE, cookie));
    }
    headers
}

fn follow_redirect(prepared: &mut Prepared, status: u16, location: &str) -> AppResult<()> {
    let next = prepared.url.join(location).map_err(|_| AppError::field(ErrorKind::Configuration, "url"))?;
    let next = http_url(next.as_str())?;
    if next.origin() != prepared.url.origin() {
        let authentication = &prepared.authentication_headers;
        prepared.headers.retain(|h| {
            let name = h.name.to_lowercase();
            !authentication.contains(&name) && ![header::AUTHORIZATION, header::COOKIE, header::HOST].contains(&name.as_str())
        });
    }
    let method = prepared.method.as_str();
    if (status == 303 && method != method::HEAD) || (matches!(status, 301 | 302) && method == method::POST) {
        prepared.method = method::GET.into();
        prepared.body = None;
        prepared.headers.retain(|h| !h.name.eq_ignore_ascii_case(header::CONTENT_TYPE) && !h.name.eq_ignore_ascii_case(header::CONTENT_LENGTH));
    }
    prepared.url = next;
    Ok(())
}

async fn read_limited(mut response: reqwest::Response) -> AppResult<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| response::classify(&e))? {
        if bytes.len() + chunk.len() > limits::BODY_BYTES {
            return Err(AppError::new(ErrorKind::BodyLimit));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Fills the result's preview and flags; returns the decoded text for after-response scripts.
fn capture_body(result: &mut RequestResult, bytes: &[u8], content_type: &str) -> String {
    result.binary = response::is_binary(content_type, bytes);
    let mut text = String::new();
    if !result.binary {
        let (decoded, failure) = response::decode_text(content_type, bytes);
        text = decoded;
        result.error = failure;
    }
    result.execution = ExecutionState::Complete;
    result.body_available = true;
    let limit = if result.binary { limits::BINARY_PREVIEW_BYTES } else { limits::PREVIEW_BYTES };
    result.preview = if result.binary {
        base64::engine::general_purpose::STANDARD.encode(&bytes[..bytes.len().min(limit)])
    } else {
        truncate_utf8(&text, limit)
    };
    result.preview_available = Some(true);
    result.truncated = bytes.len() > limit;
    text
}
