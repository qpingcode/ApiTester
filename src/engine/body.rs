//! Builds the request body bytes and content type for each body kind.

use crate::error::{AppError, AppResult};
use crate::model::{ApiRequest, ErrorKind, body_kind, mime};
use crate::urls::encode_component;
use std::path::Path;

const MULTIPART_BOUNDARY_PREFIX: &str = "api-tester-";

pub struct PreparedBody {
    pub content_type: String,
    pub bytes: Vec<u8>,
}

type Replace<'a> = dyn Fn(&str, &str) -> AppResult<String> + Sync + 'a;

fn literal(text: String, content_type: &str) -> PreparedBody {
    PreparedBody { content_type: content_type.to_owned(), bytes: text.into_bytes() }
}

fn or_default<'a>(configured: &'a str, fallback: &'a str) -> &'a str {
    if configured.is_empty() { fallback } else { configured }
}

async fn read_file(file: &str) -> AppResult<Vec<u8>> {
    let failure = |e: &dyn std::fmt::Display| AppError::detail(ErrorKind::File, file, e.to_string());
    let info = tokio::fs::metadata(file).await.map_err(|e| failure(&e))?;
    if !info.is_file() {
        return Err(failure(&"Not a regular file"));
    }
    tokio::fs::read(file).await.map_err(|e| failure(&e))
}

fn disposition(value: &str) -> String {
    value.replace(['\r', '\n'], "").replace('\\', "\\\\").replace('"', "\\\"")
}

pub async fn prepare_body(request: &ApiRequest, replace: &Replace<'_>) -> AppResult<Option<PreparedBody>> {
    let body = &request.body;
    let prepared = match body.kind.as_str() {
        body_kind::NONE => return Ok(None),
        body_kind::JSON => {
            let text = replace(&body.text, "body")?;
            serde_json::from_str::<serde_json::Value>(&text)
                .map_err(|e| AppError::detail(ErrorKind::Configuration, "body", e.to_string()))?;
            literal(text, or_default(&body.content_type, mime::JSON))
        }
        body_kind::TEXT => literal(replace(&body.text, "body")?, or_default(&body.content_type, mime::TEXT)),
        body_kind::FORM => {
            let mut parts = Vec::new();
            for field in body.fields.iter().filter(|f| f.enabled) {
                parts.push(format!(
                    "{}={}",
                    encode_component(&replace(&field.name, "body")?),
                    encode_component(&replace(&field.value, "body")?)
                ));
            }
            literal(parts.join("&"), mime::FORM)
        }
        body_kind::BINARY => PreparedBody {
            bytes: read_file(&body.file).await?,
            content_type: or_default(&body.content_type, mime::BINARY).to_owned(),
        },
        body_kind::MULTIPART => multipart(request, replace).await?,
        _ => return Err(AppError::field(ErrorKind::Configuration, "body")),
    };
    Ok(Some(prepared))
}

async fn multipart(request: &ApiRequest, replace: &Replace<'_>) -> AppResult<PreparedBody> {
    let boundary = format!("{MULTIPART_BOUNDARY_PREFIX}{}", uuid::Uuid::new_v4());
    let mut bytes = Vec::new();
    for field in request.body.fields.iter().filter(|f| f.enabled) {
        let file = field.file_path();
        let content = match file {
            Some(file) => read_file(file).await?,
            None => replace(&field.value, "body")?.into_bytes(),
        };
        let default_type = if file.is_some() { mime::BINARY } else { mime::TEXT };
        let content_type = or_default(field.content_type.as_deref().unwrap_or_default(), default_type);
        if content_type.contains(['\r', '\n']) {
            return Err(AppError::field(ErrorKind::Configuration, "body.contentType"));
        }
        let filename = file
            .map(|f| Path::new(f).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
            .map(|name| format!("; filename=\"{}\"", disposition(&name)))
            .unwrap_or_default();
        let name = disposition(&replace(&field.name, "body")?);
        bytes.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"{filename}\r\nContent-Type: {content_type}\r\n\r\n")
                .as_bytes(),
        );
        bytes.extend_from_slice(&content);
        bytes.extend_from_slice(b"\r\n");
    }
    bytes.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok(PreparedBody { content_type: format!("{}; boundary={boundary}", mime::MULTIPART), bytes })
}
