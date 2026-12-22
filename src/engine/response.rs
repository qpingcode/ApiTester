//! Response handling: content decoding, binary detection, text decoding and error classification.

use crate::error::{AppError, AppResult};
use crate::model::{ErrorKind, Failure, limits, mime};
use regex::Regex;
use std::io::Read;
use std::sync::LazyLock;

static CHARSET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)charset\s*=\s*["']?([^\s;"']+)"#).unwrap());
static TEXTUAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(text/|application/(json|.*\+json|xml|.*\+xml|javascript|x-www-form-urlencoded))").unwrap()
});
static BINARY_MEDIA: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:image|audio|video)/|^application/pdf(?:;|$)").unwrap());

/// Undoes `Content-Encoding`, enforcing the body size limit on the decoded bytes.
pub fn decode_content(bytes: Vec<u8>, encoding: Option<&str>) -> AppResult<Vec<u8>> {
    let mut reader: Box<dyn Read> = match encoding {
        Some("gzip") => Box::new(flate2::read::GzDecoder::new(bytes.as_slice())),
        Some("deflate") => Box::new(flate2::read::ZlibDecoder::new(bytes.as_slice())),
        Some("br") => Box::new(brotli::Decompressor::new(bytes.as_slice(), 4096)),
        _ => return Ok(bytes),
    };
    let mut decoded = Vec::new();
    (&mut reader)
        .take(limits::BODY_BYTES as u64 + 1)
        .read_to_end(&mut decoded)
        .map_err(|e| AppError::detail(ErrorKind::Connection, "", e.to_string()))?;
    if decoded.len() > limits::BODY_BYTES {
        return Err(AppError::new(ErrorKind::BodyLimit));
    }
    Ok(decoded)
}

pub fn is_binary(content_type: &str, bytes: &[u8]) -> bool {
    (!TEXTUAL.is_match(content_type) && bytes.contains(&0))
        || BINARY_MEDIA.is_match(content_type)
        || content_type.starts_with(mime::BINARY)
}

/// Decodes text with the declared charset (UTF-8 by default). Invalid bytes give a decode
/// failure plus a lossy UTF-8 rendering, like the original fatal `TextDecoder` fallback.
pub fn decode_text(content_type: &str, bytes: &[u8]) -> (String, Option<Failure>) {
    let label = CHARSET.captures(content_type).map(|c| c[1].to_owned()).unwrap_or_else(|| "utf-8".into());
    let lossy = || String::from_utf8_lossy(bytes).into_owned();
    let Some(encoding) = encoding_rs::Encoding::for_label(label.as_bytes()) else {
        return (lossy(), Some(Failure::with_detail(ErrorKind::Decode, format!("The \"{label}\" encoding is not supported"))));
    };
    let without_bom = match encoding_rs::Encoding::for_bom(bytes) {
        Some((bom_encoding, length)) if bom_encoding == encoding => &bytes[length..],
        _ => bytes,
    };
    match encoding.decode_without_bom_handling_and_without_replacement(without_bom) {
        Some(text) => (text.into_owned(), None),
        None => (
            lossy(),
            Some(Failure::with_detail(ErrorKind::Decode, format!("The encoded data was not valid for encoding {}", encoding.name()))),
        ),
    }
}

/// Maps a transport error to the UI's error kinds by inspecting its cause chain.
pub fn classify(error: &reqwest::Error) -> AppError {
    let mut messages = vec![error.to_string()];
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        messages.push(cause.to_string());
        source = cause.source();
    }
    let detail = messages.join(": ");
    let lower = detail.to_lowercase();
    let kind = if ["dns error", "failed to lookup address", "no such host", "name or service not known"].iter().any(|s| lower.contains(s)) {
        ErrorKind::Dns
    } else if ["certificate", "tls", "ssl", "handshake"].iter().any(|s| lower.contains(s)) {
        ErrorKind::Tls
    } else {
        ErrorKind::Connection
    };
    AppError::detail(kind, "", detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn detects_binary_and_decodes_charsets() {
        assert!(is_binary("image/png", b"x"));
        assert!(is_binary("", b"a\0b"));
        assert!(!is_binary("application/json", b"a\0b"));
        assert_eq!(decode_text("text/plain; charset=gbk", &[0xc4, 0xe3]).0, "你");
        assert!(decode_text("text/plain", &[0xff, 0xfe, 0x41]).1.is_some());
        assert_eq!(decode_text("", "\u{feff}ok".as_bytes()).0, "ok");
    }

    #[test]
    fn decodes_gzip() {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(b"hello").unwrap();
        assert_eq!(decode_content(encoder.finish().unwrap(), Some("gzip")).unwrap(), b"hello");
    }
}
