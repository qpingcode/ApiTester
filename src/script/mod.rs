//! Before-request and after-response scripts: a subset of the Postman `pm` API running in an
//! isolated QuickJS runtime with time, memory and output limits.

use crate::model::{ApiRequest, AssertionResult, RequestResult, ScriptLog, Variables, limits};
use rquickjs::{CatchResultExt, Context, Runtime};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

const BOOTSTRAP: &str = include_str!("bootstrap.js");
const USER_SCRIPT_MARKER: &str = "/*__USER_SCRIPT__*/";
const STACK_BYTES: usize = 1024 * 1024;

pub mod phase {
    pub const BEFORE: &str = "before";
    pub const AFTER: &str = "after";
}

#[derive(Debug, Deserialize)]
pub struct ScriptOutput {
    pub request: ApiRequest,
    pub variables: Variables,
    pub logs: Vec<ScriptLog>,
    pub tests: Vec<AssertionResult>,
    pub error: Option<String>,
}

/// A failed script. `output` is present when the user's code threw, so its logs and tests survive.
#[derive(Debug)]
pub struct ScriptFailure {
    pub message: String,
    pub output: Option<ScriptOutput>,
}

impl ScriptFailure {
    fn plain(message: impl Into<String>) -> Self {
        Self { message: message.into(), output: None }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ScriptInput<'a> {
    request: &'a ApiRequest,
    variables: &'a Variables,
    phase: &'a str,
    response: Option<&'a RequestResult>,
    response_text: &'a str,
    log_limit: usize,
    log_chars: usize,
    test_limit: usize,
}

pub struct ScriptContext<'a> {
    pub phase: &'a str,
    pub request: &'a ApiRequest,
    pub variables: &'a Variables,
    pub response: Option<&'a RequestResult>,
    pub response_text: &'a str,
}

pub async fn run_script(source: &str, context: ScriptContext<'_>, cancel: &CancellationToken) -> Result<ScriptOutput, ScriptFailure> {
    if source.trim().is_empty() {
        return Ok(ScriptOutput {
            request: context.request.clone(),
            variables: context.variables.clone(),
            logs: Vec::new(),
            tests: Vec::new(),
            error: None,
        });
    }
    if source.len() > limits::SCRIPT_OUTPUT_BYTES {
        return Err(ScriptFailure::plain("Script too large"));
    }
    let input = serde_json::to_string(&ScriptInput {
        request: context.request,
        variables: context.variables,
        phase: context.phase,
        response: context.response,
        response_text: context.response_text,
        log_limit: limits::SCRIPT_LOG_ENTRIES,
        log_chars: limits::SCRIPT_LOG_CHARS,
        test_limit: limits::SCRIPT_TESTS,
    })
    .map_err(|e| ScriptFailure::plain(e.to_string()))?;
    let program = BOOTSTRAP.replace(USER_SCRIPT_MARKER, source);
    let cancel = cancel.clone();
    let output = tokio::task::spawn_blocking(move || evaluate(&program, input, &cancel))
        .await
        .map_err(|e| ScriptFailure::plain(e.to_string()))??;
    if output.len() > limits::SCRIPT_OUTPUT_BYTES {
        return Err(ScriptFailure::plain("Script output too large"));
    }
    let output: ScriptOutput = serde_json::from_str(&output).map_err(|e| ScriptFailure::plain(e.to_string()))?;
    match output.error.clone() {
        Some(message) => Err(ScriptFailure { message, output: Some(output) }),
        None => Ok(output),
    }
}

/// Runs the program to completion, draining promise jobs, and returns `__output`.
fn evaluate(program: &str, input: String, cancel: &CancellationToken) -> Result<String, ScriptFailure> {
    let deadline = Instant::now() + Duration::from_millis(limits::SCRIPT_TIMEOUT_MS);
    let stop_reason = {
        let cancel = cancel.clone();
        move || {
            if cancel.is_cancelled() {
                Some("Script cancelled")
            } else if Instant::now() >= deadline {
                Some("Script execution timed out")
            } else {
                None
            }
        }
    };
    let runtime = Runtime::new().map_err(|e| ScriptFailure::plain(e.to_string()))?;
    runtime.set_memory_limit(limits::SCRIPT_MEMORY_BYTES);
    runtime.set_max_stack_size(STACK_BYTES);
    let interrupt = stop_reason.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || interrupt().is_some())));
    let context = Context::full(&runtime).map_err(|e| ScriptFailure::plain(e.to_string()))?;
    let failure = |message: String| ScriptFailure::plain(stop_reason().map(str::to_owned).unwrap_or(message));

    context.with(|ctx| -> Result<(), ScriptFailure> {
        ctx.globals().set("__input", input).map_err(|e| failure(e.to_string()))?;
        ctx.eval::<(), _>(program).catch(&ctx).map_err(|e| failure(e.to_string()))
    })?;
    while runtime.is_job_pending() {
        runtime.execute_pending_job().map_err(|e| failure(format!("{e:?}")))?;
    }
    context.with(|ctx| {
        let globals = ctx.globals();
        if let Ok(Some(message)) = globals.get::<_, Option<String>>("__failure") {
            return Err(failure(message));
        }
        match globals.get::<_, Option<String>>("__output") {
            Ok(Some(output)) => Ok(output),
            _ => Err(failure("Script did not complete".into())),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(source: &str, variables: &[(&str, &str)]) -> Result<ScriptOutput, ScriptFailure> {
        let request = ApiRequest { url: "http://a.test".into(), ..ApiRequest::default() };
        let variables: Variables = variables.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let context = ScriptContext { phase: phase::BEFORE, request: &request, variables: &variables, response: None, response_text: "" };
        tokio::runtime::Runtime::new().unwrap().block_on(run_script(source, context, &CancellationToken::new()))
    }

    #[test]
    fn sets_variables_headers_and_tests() {
        let output = run(
            "pm.variables.set('token', pm.crypto.sha256('abc')); pm.request.headers.add({key:'X-A', value: 1}); \
             console.log('hi', {a: 1}); pm.test('ok', () => pm.expect(1).to.equal(1)); await Promise.resolve();",
            &[("keep", "1")],
        )
        .unwrap();
        assert_eq!(output.variables["token"], "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(output.variables["keep"], "1");
        assert_eq!(output.request.headers[0].name, "X-A");
        assert_eq!(output.logs[0].text, "hi {\"a\":1}");
        assert!(output.tests[0].passed);
    }

    #[test]
    fn thrown_errors_keep_logs_and_loops_time_out() {
        let failure = run("console.log('before'); throw new Error('boom');", &[]).unwrap_err();
        assert_eq!(failure.message, "boom");
        assert_eq!(failure.output.unwrap().logs.len(), 1);
        assert_eq!(run("while (true) {}", &[]).unwrap_err().message, "Script execution timed out");
        assert!(run("this is not javascript", &[]).is_err());
    }
}
