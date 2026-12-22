//! A cookie jar per environment, shared by the requests of one run.

use crate::model::CookieRecord;
use chrono::{DateTime, SecondsFormat};
use cookie_store::{CookieDomain, CookieExpiration, CookieStore};
use std::sync::{Arc, Mutex};
use url::Url;

const DEFAULT_PATH: &str = "/";

#[derive(Clone, Default)]
pub struct Jar(Arc<Mutex<CookieStore>>);

impl Jar {
    pub fn new() -> Self {
        Self::default()
    }

    /// The `Cookie` header value for a request to `url`, if any cookie matches.
    pub fn header_for(&self, url: &Url) -> Option<String> {
        let store = self.0.lock().unwrap();
        let header = store
            .get_request_values(url)
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ");
        (!header.is_empty()).then_some(header)
    }

    /// Stores `Set-Cookie` values, ignoring invalid ones like the original `ignoreError` option.
    pub fn store<'a>(&self, values: impl Iterator<Item = &'a str>, url: &Url) {
        let mut store = self.0.lock().unwrap();
        for value in values {
            let _ = store.parse(value, url);
        }
    }

    pub fn list(&self) -> Vec<CookieRecord> {
        let store = self.0.lock().unwrap();
        let mut records: Vec<CookieRecord> = store.iter_unexpired().map(record).collect();
        records.sort_by(|a, b| a.domain.cmp(&b.domain).then_with(|| a.name.cmp(&b.name)).then_with(|| a.path.cmp(&b.path)));
        records
    }
}

fn record(cookie: &cookie_store::Cookie<'_>) -> CookieRecord {
    let (domain, host_only) = match &cookie.domain {
        CookieDomain::HostOnly(domain) => (domain.clone(), true),
        CookieDomain::Suffix(domain) => (domain.clone(), false),
        _ => (String::new(), false),
    };
    let path = String::from(&cookie.path);
    let expires = match &cookie.expires {
        CookieExpiration::AtUtc(at) => {
            let nanos = at.unix_timestamp_nanos();
            DateTime::from_timestamp((nanos.div_euclid(1_000_000_000)) as i64, nanos.rem_euclid(1_000_000_000) as u32)
                .map(|at| at.to_rfc3339_opts(SecondsFormat::Millis, true))
                .unwrap_or_default()
        }
        CookieExpiration::SessionEnd => String::new(),
    };
    CookieRecord {
        name: cookie.name().to_owned(),
        value: cookie.value().to_owned(),
        domain,
        path: if path.is_empty() { DEFAULT_PATH.into() } else { path },
        expires,
        http_only: cookie.http_only().unwrap_or(false),
        secure: cookie.secure().unwrap_or(false),
        host_only,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_and_sends_matching_cookies() {
        let jar = Jar::new();
        let url = Url::parse("http://a.test/api/x").unwrap();
        jar.store(["sid=1; Path=/; HttpOnly", "bad"].into_iter(), &url);
        assert_eq!(jar.header_for(&url).as_deref(), Some("sid=1"));
        assert_eq!(jar.header_for(&Url::parse("http://b.test/").unwrap()), None);
        let listed = jar.list();
        assert_eq!((listed[0].domain.as_str(), listed[0].http_only, listed[0].host_only), ("a.test", true, true));
    }
}
