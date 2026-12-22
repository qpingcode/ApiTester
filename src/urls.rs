//! URL and query helpers that mirror the UI's `model.ts` so both sides agree on encoding.

use crate::error::{AppError, AppResult};
use crate::model::{ErrorKind, Pair, RawQuery, Variables};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use regex::Regex;
use std::sync::LazyLock;

/// The characters `encodeURIComponent` leaves alone.
const URI_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

static VARIABLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{([^{}]+)\}\}").unwrap());
static SCHEME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^[a-z][a-z\d+.-]*:").unwrap());
static PORT_AFTER_COLON: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+(?:[/?#]|$)").unwrap());

pub fn encode_component(value: &str) -> String {
    utf8_percent_encode(value, URI_COMPONENT).to_string()
}

fn decode_component(value: &str) -> String {
    percent_decode_str(&value.replace('+', " ")).decode_utf8_lossy().into_owned()
}

/// Replaces `{{name}}` with a variable; a missing variable is an error on `field`.
pub fn substitute(value: &str, variables: &Variables, field: &str) -> AppResult<String> {
    let mut output = String::with_capacity(value.len());
    let mut last = 0;
    for capture in VARIABLE.captures_iter(value) {
        let whole = capture.get(0).unwrap();
        let name = &capture[1];
        let replacement = variables.get(name).ok_or_else(|| AppError::detail(ErrorKind::Variable, field, name))?;
        output.push_str(&value[last..whole.start()]);
        output.push_str(replacement);
        last = whole.end();
    }
    output.push_str(&value[last..]);
    Ok(output)
}

/// Adds `https://` to a URL typed without a scheme; `host:8080` is not mistaken for a scheme.
pub fn url_for_sending(url: &str) -> String {
    let trimmed = url.trim();
    let has_scheme = SCHEME.find(trimmed).is_some_and(|scheme| !PORT_AFTER_COLON.is_match(&trimmed[scheme.end()..]));
    if trimmed.is_empty() || has_scheme {
        trimmed.to_owned()
    } else if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else {
        format!("https://{trimmed}")
    }
}

pub fn parse_query(url: &str) -> Vec<Pair> {
    let before_hash = url.split('#').next().unwrap_or_default();
    let Some((_, query)) = before_hash.split_once('?') else { return Vec::new() };
    if query.is_empty() {
        return Vec::new();
    }
    query
        .split('&')
        .map(|part| {
            let (name, value, no_equals) = match part.split_once('=') {
                Some((name, value)) => (decode_component(name), decode_component(value), false),
                None => (decode_component(part), String::new(), true),
            };
            Pair {
                raw_query: Some(RawQuery { encoded: part.to_owned(), name: name.clone(), value: value.clone(), no_equals }),
                no_equals: Some(no_equals),
                ..Pair::new(name, value)
            }
        })
        .collect()
}

/// Rebuilds the query from enabled params, keeping each param's original encoding when unchanged.
pub fn query_url(url: &str, params: &[Pair]) -> String {
    let (before_hash, hash) = match url.split_once('#') {
        Some((before, hash)) => (before, Some(hash)),
        None => (url, None),
    };
    let base = before_hash.split('?').next().unwrap_or_default();
    let query = params
        .iter()
        .filter(|p| p.enabled)
        .map(|p| {
            let no_equals = p.no_equals.unwrap_or(false);
            match &p.raw_query {
                Some(raw) if raw.name == p.name && raw.value == p.value && raw.no_equals == no_equals => raw.encoded.clone(),
                _ if no_equals => encode_component(&p.name),
                _ => format!("{}={}", encode_component(&p.name), encode_component(&p.value)),
            }
        })
        .collect::<Vec<_>>()
        .join("&");
    let mut result = base.to_owned();
    if !query.is_empty() {
        result.push('?');
        result.push_str(&query);
    }
    if let Some(hash) = hash {
        result.push('#');
        result.push_str(hash);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_https_only_when_scheme_is_missing() {
        assert_eq!(url_for_sending(" example.com/a "), "https://example.com/a");
        assert_eq!(url_for_sending("localhost:8080/a"), "https://localhost:8080/a");
        assert_eq!(url_for_sending("//cdn.test/x"), "https://cdn.test/x");
        assert_eq!(url_for_sending("http://a.test"), "http://a.test");
    }

    #[test]
    fn query_round_trip_keeps_raw_encoding() {
        let params = parse_query("http://a.test/p?x=%7e&flag&y=a+b#frag");
        assert_eq!(params[0].value, "~");
        assert_eq!(params[1].no_equals, Some(true));
        assert_eq!(params[2].value, "a b");
        assert_eq!(query_url("http://a.test/p?old#frag", &params), "http://a.test/p?x=%7e&flag&y=a+b#frag");
        let changed = vec![Pair::new("q", "a b&c")];
        assert_eq!(query_url("http://a.test/p", &changed), "http://a.test/p?q=a%20b%26c");
    }

    #[test]
    fn substitutes_variables_or_reports_missing() {
        let variables = Variables::from([("host".to_owned(), "a.test".to_owned())]);
        assert_eq!(substitute("http://{{host}}/x", &variables, "url").unwrap(), "http://a.test/x");
        let error = substitute("{{missing}}", &variables, "url").unwrap_err();
        assert_eq!((error.kind, error.field.as_str(), error.detail.as_str()), (ErrorKind::Variable, "url", "missing"));
    }
}
