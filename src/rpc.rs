//! The UI's RPC routes (`Routes` in `model.ts`), answered as `{ok, value}` or `{ok: false, error}`.

use crate::error::{AppError, AppResult};
use crate::model::{ErrorKind, mime};
use crate::runner::{CurlInput, RunInput, Runner};
use crate::storage::Storage;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

pub struct Backend {
    pub storage: Arc<Storage>,
    pub runner: Runner,
}

#[derive(Deserialize)]
struct IdInput {
    #[serde(default)]
    id: String,
}

#[derive(Deserialize)]
struct PollInput {
    id: String,
    #[serde(default)]
    from: usize,
}

#[derive(Deserialize)]
struct DownloadInput {
    id: String,
    index: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClearHistoryInput {
    request_id: Option<String>,
}

fn parse<T: DeserializeOwned>(payload: Value) -> AppResult<T> {
    Ok(serde_json::from_value(payload)?)
}

fn done() -> AppResult<Value> {
    Ok(Value::Null)
}

/// Whether the route exists, so unknown routes can be answered with 404 instead of a failure.
pub fn is_route(route: &str) -> bool {
    matches!(
        route,
        "loadWorkspace"
            | "saveWorkspace"
            | "loadViewState"
            | "saveViewState"
            | "startRun"
            | "pollRun"
            | "cancelRun"
            | "releaseRun"
            | "switchEnvironment"
            | "clearCookies"
            | "listCookies"
            | "pickFile"
            | "downloadResponse"
            | "listHistory"
            | "clearHistory"
            | "exportCurl"
    )
}

impl Backend {
    pub async fn call(&self, route: &str, payload: Value, language: &str) -> Value {
        match self.dispatch(route, payload, language).await {
            Ok(value) => json!({"ok": true, "value": value}),
            Err(error) => json!({"ok": false, "error": error.to_failure()}),
        }
    }

    async fn dispatch(&self, route: &str, payload: Value, language: &str) -> AppResult<Value> {
        let runner = &self.runner;
        match route {
            "loadWorkspace" => {
                let workspace = self.storage.load_workspace().await?;
                runner.switch_environment(workspace["environmentId"].as_str().unwrap_or_default());
                Ok(workspace)
            }
            "saveWorkspace" => self.storage.save_workspace(&payload).await.map(|_| json!(true)),
            "loadViewState" => self.storage.load_view_state().await,
            "saveViewState" => self.storage.save_view_state(&payload).await.map(|_| json!(true)),
            "listHistory" => Ok(Value::Array(self.storage.list_history().await?)),
            "clearHistory" => {
                let input: ClearHistoryInput = parse(payload)?;
                self.storage.clear_history(input.request_id.as_deref().filter(|id| !id.is_empty())).await?;
                done()
            }
            "exportCurl" => Ok(json!(runner.curl(parse::<CurlInput>(payload)?)?)),
            "startRun" => Ok(json!(runner.start(parse::<RunInput>(payload)?)?)),
            "pollRun" => {
                let input: PollInput = parse(payload)?;
                Ok(serde_json::to_value(runner.poll(&input.id, input.from)?)?)
            }
            "cancelRun" => {
                runner.cancel(&parse::<IdInput>(payload)?.id);
                done()
            }
            "releaseRun" => {
                runner.release(&parse::<IdInput>(payload)?.id);
                done()
            }
            "switchEnvironment" => {
                runner.switch_environment(&parse::<IdInput>(payload)?.id);
                done()
            }
            "clearCookies" => {
                runner.clear_cookies();
                done()
            }
            "listCookies" => Ok(serde_json::to_value(runner.list_cookies())?),
            "downloadResponse" => {
                let input: DownloadInput = parse(payload)?;
                Ok(json!(runner.download(&input.id, input.index)?))
            }
            "pickFile" => pick_file(language).await,
            _ => Err(AppError::field(ErrorKind::Configuration, "route")),
        }
    }
}

async fn pick_file(language: &str) -> AppResult<Value> {
    let title = if language.starts_with("zh") { "选择文件" } else { "Select a file" };
    let Some(picked) = rfd::AsyncFileDialog::new().set_title(title).pick_file().await else { return Ok(Value::Null) };
    let path = picked.path().to_path_buf();
    let info = tokio::fs::metadata(&path).await.map_err(|e| AppError::detail(ErrorKind::File, path.display().to_string(), e.to_string()))?;
    if !info.is_file() {
        return Err(AppError::field(ErrorKind::File, path.display().to_string()));
    }
    Ok(json!({
        "path": path.display().to_string(),
        "name": Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        "size": info.len(),
        "contentType": mime::BINARY,
    }))
}
