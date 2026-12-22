//! JSON files in the data directory: workspace, view state and request history.
//! Each store serializes its writes and replaces files atomically via a `.pending` copy.

mod validation;

use crate::error::{AppError, AppResult};
use crate::model::{HistoryEntry, limits};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tokio::sync::Mutex;

const WORKSPACE_FILE: &str = "workspace.json";
const VIEW_STATE_FILE: &str = "view-state.json";
const HISTORY_FILE: &str = "history.json";

pub use validation::validate_workspace;

pub struct Storage {
    directory: PathBuf,
    workspace_lock: Mutex<()>,
    view_state_lock: Mutex<()>,
    history_lock: Mutex<()>,
}

async fn read_json(file: &Path) -> AppResult<Option<Value>> {
    match tokio::fs::read(file).await {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

async fn write_atomic(file: &Path, contents: Vec<u8>) -> AppResult<()> {
    if let Some(parent) = file.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let pending = file.with_extension("json.pending");
    tokio::fs::write(&pending, contents).await?;
    tokio::fs::rename(&pending, file).await?;
    Ok(())
}

fn empty_workspace() -> Value {
    json!({
        "version": limits::SCHEMA_VERSION,
        "collections": [],
        "environments": [],
        "environmentId": "",
        "defaults": {"timeoutMs": limits::TIMEOUT_MS, "followRedirects": true, "verifyTls": true}
    })
}

/// Cuts a string to at most `max` UTF-8 bytes without splitting a character.
pub fn truncate_utf8(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

impl Storage {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            workspace_lock: Mutex::new(()),
            view_state_lock: Mutex::new(()),
            history_lock: Mutex::new(()),
        }
    }

    pub async fn load_workspace(&self) -> AppResult<Value> {
        let _guard = self.workspace_lock.lock().await;
        let Some(value) = read_json(&self.directory.join(WORKSPACE_FILE)).await? else { return Ok(empty_workspace()) };
        validate_workspace(&value).map_err(AppError::storage)?;
        Ok(value)
    }

    pub async fn save_workspace(&self, workspace: &Value) -> AppResult<()> {
        validate_workspace(workspace).map_err(AppError::storage)?;
        let snapshot = serde_json::to_vec_pretty(workspace)?;
        let _guard = self.workspace_lock.lock().await;
        write_atomic(&self.directory.join(WORKSPACE_FILE), snapshot).await
    }

    pub async fn load_view_state(&self) -> AppResult<Value> {
        let _guard = self.view_state_lock.lock().await;
        Ok(read_json(&self.directory.join(VIEW_STATE_FILE)).await?.unwrap_or(Value::Null))
    }

    pub async fn save_view_state(&self, value: &Value) -> AppResult<()> {
        let snapshot = serde_json::to_vec(value)?;
        if snapshot.len() > limits::IMPORT_BYTES {
            return Err(AppError::storage("View state exceeds the storage limit"));
        }
        let _guard = self.view_state_lock.lock().await;
        write_atomic(&self.directory.join(VIEW_STATE_FILE), snapshot).await
    }

    async fn read_history(&self) -> AppResult<Vec<Value>> {
        match read_json(&self.directory.join(HISTORY_FILE)).await? {
            Some(Value::Array(entries)) => Ok(entries),
            Some(_) => Err(AppError::storage("Invalid history file")),
            None => Ok(Vec::new()),
        }
    }

    pub async fn list_history(&self) -> AppResult<Vec<Value>> {
        let _guard = self.history_lock.lock().await;
        self.read_history().await
    }

    async fn update_history(&self, change: impl FnOnce(Vec<Value>) -> Vec<Value>) -> AppResult<()> {
        let _guard = self.history_lock.lock().await;
        let entries = change(self.read_history().await?);
        write_atomic(&self.directory.join(HISTORY_FILE), serde_json::to_vec(&entries)?).await
    }

    /// Stores the entry with a short preview only; full bodies are never kept in history.
    pub async fn append_history(&self, mut entry: HistoryEntry) -> AppResult<()> {
        entry.result.preview = truncate_utf8(&entry.result.preview, limits::HISTORY_PREVIEW_BYTES);
        entry.result.truncated |= entry.result.size > limits::HISTORY_PREVIEW_BYTES;
        entry.result.body_available = false;
        let value = serde_json::to_value(entry)?;
        self.update_history(|entries| {
            std::iter::once(value).chain(entries).take(limits::HISTORY_ENTRIES).collect()
        })
        .await
    }

    pub async fn clear_history(&self, request_id: Option<&str>) -> AppResult<()> {
        self.update_history(|entries| match request_id {
            Some(id) => entries.into_iter().filter(|e| e["request"]["id"].as_str() != Some(id)).collect(),
            None => Vec::new(),
        })
        .await
    }
}
