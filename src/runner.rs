//! Runs single requests and collection batches in the background; the UI polls their progress.
//! Holds per-environment runtime variables and cookie jars, and caps cached bodies and previews.

use crate::curl::{export_curl, resolve_request_variables};
use crate::engine::{cookies::Jar, execute_request};
use crate::error::{AppError, AppResult};
use crate::model::{
    ApiRequest, Collection, CookieRecord, ErrorKind, HistoryEntry, Pair, RequestResult, RequestScripts, RunView, Settings,
    TestState, Variables, effective_request, limits,
};
use crate::storage::Storage;
use crate::urls::substitute;
use base64::Engine;
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

const DEFAULT_ITERATIONS: f64 = 1.0;
const DEFAULT_DELAY_MS: f64 = 0.0;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunInput {
    pub requests: Vec<ApiRequest>,
    pub defaults: Settings,
    #[serde(default)]
    pub variables: Vec<Pair>,
    #[serde(default)]
    pub environment_id: String,
    #[serde(default)]
    pub batch: bool,
    #[serde(default)]
    pub stop_on_failure: bool,
    #[serde(default)]
    pub stop_on_error: bool,
    pub iterations: Option<f64>,
    pub delay_ms: Option<f64>,
    pub iteration_data: Option<Vec<IndexMap<String, Value>>>,
    pub persist_responses: Option<bool>,
    pub collections: Option<Vec<Collection>>,
    pub environment_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurlInput {
    pub request: ApiRequest,
    pub collection: Option<Collection>,
    #[serde(default)]
    pub variables: Vec<Pair>,
    #[serde(default)]
    pub environment_id: String,
}

struct Job {
    view: RunView,
    cancel: CancellationToken,
    started: Instant,
    bodies: IndexMap<usize, Vec<u8>>,
}

struct Inner {
    jobs: IndexMap<String, Job>,
    environment_id: String,
    generation: u64,
    variables: Variables,
    unset_variables: HashSet<String>,
    jar: Jar,
    jars: IndexMap<String, Jar>,
    body_bytes: usize,
    preview_bytes: usize,
}

#[derive(Clone)]
pub struct Runner {
    inner: Arc<Mutex<Inner>>,
    storage: Arc<Storage>,
}

fn enabled_variables(pairs: &[Pair]) -> Variables {
    pairs.iter().filter(|v| v.enabled).map(|v| (v.name.clone(), v.value.clone())).collect()
}

fn value_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn wrap_script(source: &str) -> String {
    format!("await (async () => {{\n{source}\n}})();")
}

/// Collection scripts run before the request's own scripts in both phases.
fn combined_scripts(collection: &RequestScripts, request: Option<&RequestScripts>) -> RequestScripts {
    let request = request.filter(|s| s.enabled);
    let join = |collection: &str, request: Option<&str>| {
        [collection, request.unwrap_or_default()].iter().filter(|s| !s.is_empty()).map(|s| wrap_script(s)).collect::<Vec<_>>().join("\n")
    };
    RequestScripts {
        enabled: true,
        before: join(&collection.before, request.map(|r| r.before.as_str())),
        after: join(&collection.after, request.map(|r| r.after.as_str())),
    }
}

impl Inner {
    fn switch_environment(&mut self, id: &str) {
        if id == self.environment_id {
            return;
        }
        self.environment_id = id.to_owned();
        self.generation += 1;
        self.variables.clear();
        self.unset_variables.clear();
        self.jar = self.jars.get(id).cloned().unwrap_or_default();
        self.jars.insert(id.to_owned(), self.jar.clone());
        if self.jars.len() > limits::COOKIE_ENVIRONMENTS {
            self.jars.shift_remove_index(0);
        }
    }

    fn release(&mut self, id: &str) {
        let Some(job) = self.jobs.shift_remove(id) else { return };
        job.cancel.cancel();
        self.body_bytes = self.body_bytes.saturating_sub(job.bodies.values().map(Vec::len).sum());
        self.preview_bytes = self.preview_bytes.saturating_sub(job.view.results.iter().map(|r| r.preview.len()).sum());
    }

    /// Caches a body, evicting the oldest cached bodies across runs to stay under the limit.
    fn cache_body(&mut self, id: &str, index: usize, body: Vec<u8>) {
        let fits = |used: usize| used + body.len() <= limits::CACHED_BODY_BYTES;
        'jobs: for entry in self.jobs.values_mut() {
            if fits(self.body_bytes) {
                break;
            }
            while let Some((cached_index, cached)) = entry.bodies.shift_remove_index(0) {
                self.body_bytes = self.body_bytes.saturating_sub(cached.len());
                if let Some(result) = entry.view.results.get_mut(cached_index) {
                    result.body_available = false;
                }
                if fits(self.body_bytes) {
                    break 'jobs;
                }
            }
        }
        self.body_bytes += body.len();
        if let Some(job) = self.jobs.get_mut(id) {
            job.bodies.insert(index, body);
        }
    }

    /// Accounts for a new preview, clearing the oldest previews across runs to stay under the limit.
    fn cache_preview(&mut self, id: &str, index: usize) {
        let size = self.jobs[id].view.results[index].preview.len();
        let fits = |used: usize| used + size <= limits::CACHED_PREVIEW_BYTES;
        'jobs: for (job_id, entry) in self.jobs.iter_mut() {
            if fits(self.preview_bytes) {
                break;
            }
            for (cached_index, cached) in entry.view.results.iter_mut().enumerate() {
                if job_id == id && cached_index == index {
                    continue;
                }
                self.preview_bytes = self.preview_bytes.saturating_sub(cached.preview.len());
                cached.preview.clear();
                cached.preview_available = Some(false);
                if fits(self.preview_bytes) {
                    break 'jobs;
                }
            }
        }
        self.preview_bytes += size;
    }
}

impl Runner {
    pub fn new(storage: Arc<Storage>) -> Self {
        let jar = Jar::new();
        let inner = Inner {
            jobs: IndexMap::new(),
            environment_id: String::new(),
            generation: 0,
            variables: Variables::new(),
            unset_variables: HashSet::new(),
            jars: IndexMap::from([(String::new(), jar.clone())]),
            jar,
            body_bytes: 0,
            preview_bytes: 0,
        };
        Self { inner: Arc::new(Mutex::new(inner)), storage }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn switch_environment(&self, id: &str) {
        self.lock().switch_environment(id);
    }

    pub fn clear_cookies(&self) {
        let mut inner = self.lock();
        inner.jar = Jar::new();
        let (id, jar) = (inner.environment_id.clone(), inner.jar.clone());
        inner.jars.insert(id, jar);
    }

    pub fn list_cookies(&self) -> Vec<CookieRecord> {
        self.lock().jar.list()
    }

    pub fn curl(&self, input: CurlInput) -> AppResult<String> {
        let mut variables = enabled_variables(&input.variables);
        {
            let inner = self.lock();
            if input.environment_id == inner.environment_id {
                variables.retain(|name, _| !inner.unset_variables.contains(name));
                variables.extend(inner.variables.iter().map(|(k, v)| (k.clone(), v.clone())));
            }
        }
        let effective = effective_request(&input.request, input.collection.as_ref());
        let resolved = resolve_request_variables(&effective, &|text| substitute(text, &variables, "curl"))?;
        Ok(export_curl(&resolved))
    }

    pub fn start(&self, input: RunInput) -> AppResult<String> {
        let configuration = |field: &str| AppError::field(ErrorKind::Configuration, field);
        let count = input.requests.len();
        if count == 0 || count > limits::BATCH_REQUESTS || (!input.batch && count != 1) {
            return Err(configuration("requests"));
        }
        let iterations = input.iterations.unwrap_or(DEFAULT_ITERATIONS);
        let delay_ms = input.delay_ms.unwrap_or(DEFAULT_DELAY_MS);
        if !iterations.is_finite() || iterations < DEFAULT_ITERATIONS || !delay_ms.is_finite() || delay_ms < 0.0 || delay_ms > limits::BATCH_DELAY_MS {
            return Err(configuration("runConfiguration"));
        }
        let iterations = iterations.floor() as usize;
        if iterations.saturating_mul(count) > limits::BATCH_REQUESTS {
            return Err(configuration("iterations"));
        }
        let mut inner = self.lock();
        inner.switch_environment(&input.environment_id);
        let finished: Vec<String> = inner.jobs.iter().filter(|(_, job)| job.view.done).map(|(id, _)| id.clone()).collect();
        for id in finished {
            if inner.jobs.len() >= limits::RETAINED_RUNS {
                inner.release(&id);
            }
        }
        if inner.jobs.len() >= limits::RETAINED_RUNS {
            return Err(AppError::new(ErrorKind::Cache));
        }
        let id = uuid::Uuid::new_v4().to_string();
        let cancel = CancellationToken::new();
        let view = RunView {
            id: id.clone(),
            done: false,
            current: String::new(),
            total: count * iterations,
            elapsed_ms: 0.0,
            results: Vec::new(),
            evicted_bodies: None,
            evicted_previews: None,
        };
        inner.jobs.insert(id.clone(), Job { view, cancel: cancel.clone(), started: Instant::now(), bodies: IndexMap::new() });
        let mut environment = enabled_variables(&input.variables);
        if !input.batch {
            environment.retain(|name, _| !inner.unset_variables.contains(name));
        }
        let runtime = if input.batch { Variables::new() } else { inner.variables.clone() };
        let jar = if input.batch { Jar::new() } else { inner.jar.clone() };
        let run = Run { runner: self.clone(), id: id.clone(), generation: inner.generation, cancel, jar, environment, runtime };
        drop(inner);
        tokio::spawn(run.execute(input, iterations, delay_ms.floor() as u64));
        Ok(id)
    }

    pub fn poll(&self, id: &str, from: usize) -> AppResult<RunView> {
        let inner = self.lock();
        let job = inner.jobs.get(id).ok_or_else(|| AppError::new(ErrorKind::Cache))?;
        let results = &job.view.results;
        Ok(RunView {
            elapsed_ms: if job.view.done { job.view.elapsed_ms } else { job.started.elapsed().as_secs_f64() * 1000.0 },
            results: results.iter().skip(from).cloned().collect(),
            evicted_bodies: Some(results.iter().enumerate().filter(|(_, r)| !r.body_available).map(|(i, _)| i).collect()),
            evicted_previews: Some(results.iter().enumerate().filter(|(_, r)| r.preview_available == Some(false)).map(|(i, _)| i).collect()),
            ..job.view.clone()
        })
    }

    pub fn cancel(&self, id: &str) {
        if let Some(job) = self.lock().jobs.get(id) {
            job.cancel.cancel();
        }
    }

    pub fn release(&self, id: &str) {
        self.lock().release(id);
    }

    pub fn download(&self, id: &str, index: usize) -> AppResult<String> {
        let inner = self.lock();
        let body = inner.jobs.get(id).and_then(|job| job.bodies.get(&index)).ok_or_else(|| AppError::new(ErrorKind::Cache))?;
        Ok(base64::engine::general_purpose::STANDARD.encode(body))
    }
}

/// One background run and the variable state it carries between its requests.
struct Run {
    runner: Runner,
    id: String,
    generation: u64,
    cancel: CancellationToken,
    jar: Jar,
    environment: Variables,
    runtime: Variables,
}

impl Run {
    async fn execute(mut self, input: RunInput, iterations: usize, delay_ms: u64) {
        let scheduled: Vec<(usize, &ApiRequest)> =
            (0..iterations).flat_map(|iteration| input.requests.iter().map(move |request| (iteration, request))).collect();
        let mut stopped = false;
        for (iteration, request) in scheduled {
            if !stopped && !self.cancel.is_cancelled() && delay_ms > 0 {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                    _ = self.cancel.cancelled() => {}
                }
            }
            if stopped || self.cancel.is_cancelled() {
                let mut result = RequestResult::skipped(request);
                result.iteration = Some(iteration + 1);
                self.push_skipped(result);
                continue;
            }
            match self.execute_one(&input, request, iteration).await {
                Some(result) => {
                    stopped = (input.stop_on_failure && result.test == TestState::Failed) || (input.stop_on_error && result.error.is_some());
                }
                None => return,
            }
        }
        if let Some(job) = self.runner.lock().jobs.get_mut(&self.id) {
            job.view.done = true;
            job.view.current.clear();
            job.view.elapsed_ms = job.started.elapsed().as_secs_f64() * 1000.0;
        }
    }

    fn push_skipped(&self, result: RequestResult) {
        if let Some(job) = self.runner.lock().jobs.get_mut(&self.id) {
            job.view.results.push(result);
        }
    }

    /// Executes one scheduled request. Returns `None` once the run was released.
    async fn execute_one(&mut self, input: &RunInput, request: &ApiRequest, iteration: usize) -> Option<RequestResult> {
        if let Some(job) = self.runner.lock().jobs.get_mut(&self.id) {
            job.view.current = request.name.clone();
        }
        let collection = input.collections.iter().flatten().find(|c| c.requests.iter().any(|r| r.id == request.id));
        let mut effective = effective_request(request, collection);
        if let Some(scripts) = collection.and_then(|c| c.scripts.as_ref()).filter(|s| s.enabled) {
            effective.scripts = Some(combined_scripts(scripts, request.scripts.as_ref()));
        }
        let mut variables = self.environment.clone();
        if let Some(data) = input.iteration_data.as_ref().and_then(|rows| rows.get(iteration)) {
            variables.extend(data.iter().map(|(k, v)| (k.clone(), value_text(v))));
        }
        variables.extend(self.runtime.iter().map(|(k, v)| (k.clone(), v.clone())));
        let settings = effective.settings.clone().or_else(|| collection.and_then(|c| c.settings.clone())).unwrap_or_else(|| input.defaults.clone());
        let mut output = execute_request(effective.clone(), &settings, &variables, &self.jar, &self.cancel).await;
        output.result.iteration = Some(iteration + 1);
        let persist = input.persist_responses != Some(false);
        if !persist {
            output.result.body_available = false;
            output.result.preview.clear();
            output.result.preview_available = Some(false);
        }
        let result = output.result.clone();
        {
            let mut inner = self.runner.lock();
            let index = inner.jobs.get(&self.id)?.view.results.len();
            if let (true, Some(body)) = (persist, output.body.take()) {
                inner.cache_body(&self.id, index, body);
            }
            inner.jobs.get_mut(&self.id)?.view.results.push(output.result);
            if persist {
                inner.cache_preview(&self.id, index);
            }
            if !input.batch && inner.generation == self.generation && !self.cancel.is_cancelled() {
                inner.variables.extend(output.writes.iter().map(|(k, v)| (k.clone(), v.clone())));
                for name in output.writes.keys() {
                    inner.unset_variables.remove(name);
                }
                for name in &output.unsets {
                    inner.variables.shift_remove(name);
                    inner.unset_variables.insert(name.clone());
                }
            }
        }
        self.runtime.extend(output.writes);
        for name in &output.unsets {
            self.runtime.shift_remove(name);
            self.environment.shift_remove(name);
        }
        let entry = HistoryEntry {
            id: uuid::Uuid::new_v4().to_string(),
            request: output.sent_request.unwrap_or(effective),
            result: result.clone(),
            environment_id: input.environment_id.clone(),
            environment_name: input.environment_name.clone().unwrap_or_default(),
            variables: variables.into_iter().map(|(name, value)| Pair::new(name, value)).collect(),
        };
        if let Err(error) = self.runner.storage.append_history(entry).await {
            eprintln!("Could not save request history: {error}");
        }
        Some(result)
    }
}
