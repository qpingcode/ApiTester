//! `Copy as cURL`, ported from `exportCurl` / `resolveRequestVariables` in `interchange.ts`.

use crate::error::AppResult;
use crate::model::{ApiRequest, Pair, auth_kind, body_kind, key_location, mime};
use crate::urls::query_url;

const URL_ARGUMENT_INDEX: usize = 3;
const MILLISECONDS_PER_SECOND: f64 = 1000.0;

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn resolve_pairs(pairs: &mut [Pair], replace: &dyn Fn(&str) -> AppResult<String>) -> AppResult<()> {
    for pair in pairs.iter_mut().filter(|p| p.enabled) {
        pair.name = replace(&pair.name)?;
        match pair.file_path().map(str::to_owned) {
            Some(file) => pair.file = Some(replace(&file)?),
            None => {
                pair.value = replace(&pair.value)?;
                pair.file = None;
            }
        }
    }
    Ok(())
}

pub fn resolve_request_variables(request: &ApiRequest, replace: &dyn Fn(&str) -> AppResult<String>) -> AppResult<ApiRequest> {
    let mut r = request.clone();
    r.url = replace(&r.url)?;
    resolve_pairs(&mut r.params, replace)?;
    resolve_pairs(&mut r.headers, replace)?;
    match r.body.kind.as_str() {
        body_kind::JSON | body_kind::TEXT => r.body.text = replace(&r.body.text)?,
        body_kind::BINARY => r.body.file = replace(&r.body.file)?,
        body_kind::FORM | body_kind::MULTIPART => resolve_pairs(&mut r.body.fields, replace)?,
        _ => {}
    }
    r.body.content_type = replace(&r.body.content_type)?;
    let auth = &mut r.auth;
    let fields: Vec<&mut String> = match auth.kind.as_str() {
        auth_kind::BASIC => vec![&mut auth.username, &mut auth.password],
        auth_kind::BEARER => vec![&mut auth.token],
        auth_kind::API_KEY => vec![&mut auth.key, &mut auth.value],
        _ => Vec::new(),
    };
    for field in fields {
        *field = replace(field)?;
    }
    Ok(r)
}

pub fn export_curl(r: &ApiRequest) -> String {
    let mut args = vec!["curl".to_owned(), "--request".into(), shell_quote(&r.method), shell_quote(&query_url(&r.url, &r.params))];
    let mut push = |a: &str, b: String| {
        args.push(a.to_owned());
        args.push(b);
    };
    for h in r.headers.iter().filter(|h| h.enabled) {
        push("--header", shell_quote(&format!("{}: {}", h.name, h.value)));
    }
    let auth = &r.auth;
    match auth.kind.as_str() {
        auth_kind::BASIC => push("--user", shell_quote(&format!("{}:{}", auth.username, auth.password))),
        auth_kind::BEARER => push("--header", shell_quote(&format!("Authorization: Bearer {}", auth.token))),
        auth_kind::API_KEY if auth.location == key_location::HEADER => {
            push("--header", shell_quote(&format!("{}: {}", auth.key, auth.value)))
        }
        auth_kind::API_KEY => {
            let mut params = r.params.clone();
            params.push(Pair::new(&auth.key, &auth.value));
            args[URL_ARGUMENT_INDEX] = shell_quote(&query_url(&r.url, &params));
        }
        _ => {}
    }
    if auth.kind == auth_kind::WINDOWS {
        // An empty user makes curl use the signed-in Windows user.
        args.extend(["--negotiate".to_owned(), "--user".into(), shell_quote(":")]);
    }
    let has_content_type = r.headers.iter().any(|h| h.enabled && h.name.eq_ignore_ascii_case("content-type"));
    let content_type = || {
        let fallback = match r.body.kind.as_str() {
            body_kind::JSON => mime::JSON,
            body_kind::FORM => mime::FORM,
            body_kind::BINARY => mime::BINARY,
            _ => mime::TEXT,
        };
        let value = if r.body.content_type.is_empty() { fallback } else { r.body.content_type.as_str() };
        shell_quote(&format!("Content-Type: {value}"))
    };
    let mut push = |a: &str, b: String| {
        args.push(a.to_owned());
        args.push(b);
    };
    match r.body.kind.as_str() {
        body_kind::JSON | body_kind::TEXT => {
            if !has_content_type {
                push("--header", content_type());
            }
            push("--data-raw", shell_quote(&r.body.text));
        }
        body_kind::FORM => {
            if !has_content_type {
                push("--header", content_type());
            }
            let encoded = query_url("", &r.body.fields);
            push("--data-raw", shell_quote(encoded.strip_prefix('?').unwrap_or(&encoded)));
        }
        body_kind::MULTIPART => {
            for field in r.body.fields.iter().filter(|f| f.enabled) {
                match field.file_path() {
                    Some(file) => {
                        let kind = field.content_type.as_deref().filter(|t| !t.is_empty()).unwrap_or(mime::BINARY);
                        push("--form", shell_quote(&format!("{}=@{file};type={kind}", field.name)));
                    }
                    None => push("--form-string", shell_quote(&format!("{}={}", field.name, field.value))),
                }
            }
        }
        body_kind::BINARY => {
            if !has_content_type {
                push("--header", content_type());
            }
            push("--data-binary", shell_quote(&format!("@{}", r.body.file)));
        }
        _ => {}
    }
    if let Some(settings) = &r.settings {
        if !settings.verify_tls {
            args.push("--insecure".into());
        }
    }
    if r.settings.as_ref().is_none_or(|s| s.follow_redirects) {
        args.push("--location".into());
    }
    if let Some(settings) = &r.settings {
        args.push("--max-time".into());
        args.push(shell_quote(&format_seconds(settings.timeout_ms / MILLISECONDS_PER_SECOND)));
    }
    args.join(" ")
}

/// Formats like JavaScript's `String(number)` for the values a timeout can take.
fn format_seconds(value: f64) -> String {
    if value.fract() == 0.0 { format!("{}", value as i64) } else { value.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Settings;

    #[test]
    fn exports_headers_auth_and_json_body() {
        let mut request = ApiRequest { method: "POST".into(), url: "https://a.test/x".into(), ..ApiRequest::default() };
        request.headers.push(Pair::new("X-A", "it's"));
        request.auth.kind = auth_kind::BEARER.into();
        request.auth.token = "t".into();
        request.body.kind = body_kind::JSON.into();
        request.body.text = "{}".into();
        request.settings = Some(Settings { timeout_ms: 1500.0, follow_redirects: false, verify_tls: false });
        assert_eq!(
            export_curl(&request),
            "curl --request 'POST' 'https://a.test/x' --header 'X-A: it'\\''s' --header 'Authorization: Bearer t' \
             --header 'Content-Type: application/json' --data-raw '{}' --insecure --max-time '1.5'"
        );
    }

    #[test]
    fn exports_windows_authentication_as_negotiate() {
        let mut request = ApiRequest { method: "GET".into(), url: "https://a.test/x".into(), ..ApiRequest::default() };
        request.auth.kind = auth_kind::WINDOWS.into();
        assert_eq!(export_curl(&request), "curl --request 'GET' 'https://a.test/x' --negotiate --user ':' --location");
    }
}
