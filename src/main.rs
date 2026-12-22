#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! API Tester: debug HTTP requests and run simple API tests.
//!
//! The Vue UI (web/) is embedded and served on a loopback port; a WebView2 window shows it.
//! `--serve` skips the window and prints the URL, for use in a browser.

mod curl;
mod engine;
mod error;
mod model;
mod rpc;
mod runner;
mod script;
mod server;
mod storage;
mod urls;
mod window;
mod window_state;

use anyhow::{Context, bail};
use std::path::PathBuf;
use std::sync::Arc;

const APP_DIRECTORY: &str = "ApiTester";
const USAGE: &str = "Usage: api-tester [--serve] [--port <port>] [--data-dir <directory>]";

struct Options {
    serve_only: bool,
    port: u16,
    data_dir: PathBuf,
}

fn default_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(APP_DIRECTORY)
}

fn parse_options() -> anyhow::Result<Options> {
    let mut options = Options { serve_only: false, port: 0, data_dir: default_data_dir() };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--serve" => options.serve_only = true,
            "--port" => options.port = args.next().context(USAGE)?.parse().context("invalid --port")?,
            "--data-dir" => options.data_dir = PathBuf::from(args.next().context(USAGE)?),
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            other => bail!("unknown argument {other}\n{USAGE}"),
        }
    }
    Ok(options)
}

fn main() -> anyhow::Result<()> {
    let options = parse_options()?;
    std::fs::create_dir_all(&options.data_dir).with_context(|| format!("cannot create {}", options.data_dir.display()))?;
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let listener = runtime.block_on(tokio::net::TcpListener::bind(("127.0.0.1", options.port)))?;
    let port = listener.local_addr()?.port();
    let token = uuid::Uuid::new_v4().simple().to_string();
    let url = format!("http://127.0.0.1:{port}/?token={token}");
    let storage = Arc::new(storage::Storage::new(options.data_dir.clone()));
    let backend = rpc::Backend { runner: runner::Runner::new(storage.clone()), storage };
    let state = server::AppState { backend, token, port };
    let server = runtime.spawn(server::serve(listener, state));

    if options.serve_only {
        println!("API Tester is running at {url}");
        runtime.block_on(server)??;
        return Ok(());
    }
    window::run(&url, &options.data_dir)
}
