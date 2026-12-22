//! Structural checks on a saved workspace, ported from `workspaceValidation.ts`.

use crate::model::{auth_kind, body_kind, key_location, limits};
use serde_json::{Map, Value};
use std::collections::HashSet;

type Check = Result<(), String>;

fn object(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

fn text(value: Option<&Value>) -> bool {
    value.and_then(Value::as_str).is_some_and(|s| s.encode_utf16().count() <= limits::IMPORT_BYTES)
}

fn optional<F: Fn(&Value) -> bool>(value: Option<&Value>, check: F) -> bool {
    value.is_none_or(check)
}

fn pairs(value: Option<&Value>) -> bool {
    value.and_then(Value::as_array).is_some_and(|items| {
        items.iter().all(|p| {
            object(p).is_some_and(|p| {
                text(p.get("name"))
                    && text(p.get("value"))
                    && p.get("enabled").is_some_and(Value::is_boolean)
                    && optional(p.get("file"), |f| text(Some(f)))
            })
        })
    })
}

fn settings(value: Option<&Value>) -> bool {
    value.and_then(Value::as_object).is_some_and(|s| {
        s.get("timeoutMs").and_then(Value::as_f64).is_some_and(|t| t.is_finite() && t > 0.0)
            && s.get("followRedirects").is_some_and(Value::is_boolean)
            && s.get("verifyTls").is_some_and(Value::is_boolean)
    })
}

fn scripts(value: Option<&Value>) -> bool {
    optional(value, |v| {
        object(v).is_some_and(|s| s.get("enabled").is_some_and(Value::is_boolean) && text(s.get("before")) && text(s.get("after")))
    })
}

fn auth(value: Option<&Value>, inherited: bool) -> bool {
    value.and_then(Value::as_object).is_some_and(|a| {
        let kind = a.get("kind").and_then(Value::as_str).unwrap_or_default();
        let location = a.get("location").and_then(Value::as_str).unwrap_or_default();
        auth_kind::ALL.contains(&kind)
            && (inherited || kind != auth_kind::INHERIT)
            && ["username", "password", "token", "key", "value"].iter().all(|k| text(a.get(*k)))
            && [key_location::HEADER, key_location::QUERY].contains(&location)
    })
}

fn request(r: &Value, ids: &mut HashSet<String>) -> bool {
    let Some(r) = object(r) else { return false };
    let Some(body) = r.get("body").and_then(Value::as_object) else { return false };
    let kind = body.get("kind").and_then(Value::as_str).unwrap_or_default();
    identifier(r.get("id"), ids)
        && text(r.get("name"))
        && text(r.get("method"))
        && text(r.get("url"))
        && pairs(r.get("params"))
        && pairs(r.get("headers"))
        && auth(r.get("auth"), true)
        && body_kind::ALL.contains(&kind)
        && text(body.get("text"))
        && text(body.get("contentType"))
        && text(body.get("file"))
        && pairs(body.get("fields"))
        && scripts(r.get("scripts"))
        && optional(r.get("settings"), |s| settings(Some(s)))
}

fn identifier(value: Option<&Value>, ids: &mut HashSet<String>) -> bool {
    match value.and_then(Value::as_str) {
        Some(id) if text(value) && !id.is_empty() => ids.insert(id.to_owned()),
        _ => false,
    }
}

fn collection(c: &Value, ids: &mut HashSet<String>) -> bool {
    let Some(c) = object(c) else { return false };
    identifier(c.get("id"), ids)
        && text(c.get("name"))
        && optional(c.get("parentId"), |p| text(Some(p)))
        && c.get("requests").is_some_and(Value::is_array)
        && optional(c.get("headers"), |h| pairs(Some(h)))
        && optional(c.get("auth"), |a| auth(Some(a), false))
        && scripts(c.get("scripts"))
        && optional(c.get("settings"), |s| settings(Some(s)))
}

fn parents(collections: &[Value]) -> Check {
    let parent_of = |id: &str| -> Option<&str> {
        collections.iter().find(|c| c["id"].as_str() == Some(id)).and_then(|c| c["parentId"].as_str())
    };
    for c in collections {
        let id = c["id"].as_str().unwrap_or_default();
        let Some(parent) = c["parentId"].as_str() else { continue };
        if parent == id || !collections.iter().any(|owner| owner["id"].as_str() == Some(parent)) {
            return Err("Invalid collection parent".into());
        }
        let mut ancestors = HashSet::from([id]);
        let mut next = Some(parent);
        while let Some(current) = next {
            if !ancestors.insert(current) {
                return Err("Cyclic collection parent".into());
            }
            next = parent_of(current);
        }
    }
    Ok(())
}

pub fn validate_workspace(value: &Value) -> Check {
    let Some(v) = object(value) else { return Err("Unsupported workspace format".into()) };
    let (Some(collections), Some(environments)) =
        (v.get("collections").and_then(Value::as_array), v.get("environments").and_then(Value::as_array))
    else {
        return Err("Unsupported workspace format".into());
    };
    if v.get("version").and_then(Value::as_u64) != Some(limits::SCHEMA_VERSION)
        || !text(v.get("environmentId"))
        || !settings(v.get("defaults"))
    {
        return Err("Unsupported workspace format".into());
    }
    let mut ids = HashSet::new();
    for c in collections {
        if !collection(c, &mut ids) {
            return Err("Invalid collection".into());
        }
        for r in c["requests"].as_array().into_iter().flatten() {
            if !request(r, &mut ids) {
                return Err("Invalid request".into());
            }
        }
    }
    parents(collections)?;
    for e in environments {
        let valid = object(e).is_some_and(|e| identifier(e.get("id"), &mut ids) && text(e.get("name")) && pairs(e.get("variables")));
        if !valid {
            return Err("Invalid environment".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn workspace(collections: Value) -> Value {
        json!({"version": 1, "collections": collections, "environments": [], "environmentId": "",
               "defaults": {"timeoutMs": 30000, "followRedirects": true, "verifyTls": true}})
    }

    #[test]
    fn accepts_empty_and_rejects_cycles() {
        assert!(validate_workspace(&workspace(json!([]))).is_ok());
        let cyclic = json!([
            {"id": "a", "name": "A", "parentId": "b", "requests": []},
            {"id": "b", "name": "B", "parentId": "a", "requests": []}
        ]);
        assert_eq!(validate_workspace(&workspace(cyclic)).unwrap_err(), "Cyclic collection parent");
    }

    #[test]
    fn rejects_duplicate_ids() {
        let duplicate = json!([{"id": "a", "name": "A", "requests": []}, {"id": "a", "name": "B", "requests": []}]);
        assert!(validate_workspace(&workspace(duplicate)).is_err());
    }
}
