//! Command line entry point.

use std::io::Write;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};

use mocksmith::fake::{self, Rng};
use mocksmith::openapi::Document;
use mocksmith::server;

#[derive(Parser)]
#[command(
    name = "mocksmith",
    version,
    about = "Stateful mock REST server from an OpenAPI spec, with fake data and chaos latency"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the mock server
    Serve {
        /// OpenAPI document (JSON or YAML)
        #[arg(long)]
        spec: PathBuf,
        /// Address to listen on
        #[arg(long, default_value = "127.0.0.1:8080")]
        listen: SocketAddr,
        /// Fixed delay added to every response, in milliseconds
        #[arg(long, default_value_t = 0)]
        latency_ms: u64,
        /// Extra uniform delay on top of --latency-ms, in milliseconds
        #[arg(long, default_value_t = 0)]
        jitter_ms: u64,
        /// Seed for generated data
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Items to put in each collection at startup
        #[arg(long, default_value_t = 3)]
        items: usize,
    },
    /// List the routes the server would build
    Routes {
        /// OpenAPI document (JSON or YAML)
        #[arg(long)]
        spec: PathBuf,
    },
    /// Check a JSON body against the schema the spec documents for a path
    Validate {
        /// OpenAPI document (JSON or YAML)
        #[arg(long)]
        spec: PathBuf,
        /// Path the body belongs to, as written in the spec
        #[arg(long)]
        path: String,
        /// File holding the JSON body (`-` reads stdin)
        #[arg(long)]
        body: String,
    },
    /// Print generated data for one path, without starting a server
    Sample {
        /// OpenAPI document (JSON or YAML)
        #[arg(long)]
        spec: PathBuf,
        /// Path to generate data for, as written in the spec
        #[arg(long)]
        path: String,
        /// How many objects
        #[arg(long, default_value_t = 1)]
        count: usize,
        /// Seed for generated data
        #[arg(long, default_value_t = 1)]
        seed: u64,
    },
}

/// Print a line, ignoring a closed pipe: piping into `head` is not an error.
fn say(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{text}");
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("mocksmith: {err:#}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Serve {
            spec,
            listen,
            latency_ms,
            jitter_ms,
            seed,
            items,
        } => {
            let document = Document::load(&spec)?;
            let routes = document.operations.len();
            let options = server::Options {
                latency_ms,
                jitter_ms,
                seed,
                items,
            };
            let router = server::router(&document, options);
            let runtime = tokio::runtime::Runtime::new().context("starting the runtime")?;
            runtime.block_on(async move {
                let listener = tokio::net::TcpListener::bind(listen)
                    .await
                    .with_context(|| format!("binding {listen}"))?;
                say(&format!(
                    "listening on http://{listen} with {routes} routes"
                ));
                axum::serve(listener, router).await.context("serving")?;
                Ok::<(), anyhow::Error>(())
            })?;
            Ok(())
        }
        Command::Routes { spec } => {
            let document = Document::load(&spec)?;
            for operation in &document.operations {
                say(&format!(
                    "{:6} {}  ->  {}",
                    operation.method,
                    operation.path,
                    if operation.path_parameter.is_some() {
                        "one item"
                    } else if operation.method == "POST" {
                        "create"
                    } else {
                        "collection"
                    }
                ));
            }
            Ok(())
        }
        Command::Validate { spec, path, body } => {
            let document = Document::load(&spec)?;
            let Some(operation) = document
                .for_path(&path)
                .into_iter()
                .find(|operation| operation.response.is_some())
            else {
                bail!("no documented response body for {path}");
            };
            let Some(schema) = &operation.response else {
                bail!("no documented response body for {path}");
            };
            let text = if body == "-" {
                let mut buffer = String::new();
                std::io::Read::read_to_string(&mut std::io::stdin(), &mut buffer)?;
                buffer
            } else {
                std::fs::read_to_string(&body).with_context(|| format!("reading {body}"))?
            };
            let value: serde_json::Value =
                serde_json::from_str(&text).context("parsing the body")?;
            let item = schema
                .get("type")
                .and_then(serde_json::Value::as_str)
                .filter(|kind| *kind == "array")
                .and_then(|_| schema.get("items"))
                .cloned()
                .unwrap_or_else(|| schema.clone());
            let target = if value.is_array() {
                value.clone()
            } else {
                serde_json::Value::Array(vec![value.clone()])
            };
            let mut problems = Vec::new();
            for entry in target.as_array().cloned().unwrap_or_default() {
                problems.extend(mocksmith::validate::errors(&item, &entry));
            }
            if problems.is_empty() {
                say("ok: the body matches the documented schema");
                Ok(())
            } else {
                for problem in &problems {
                    eprintln!("mismatch: {problem}");
                }
                bail!("{} mismatch(es)", problems.len());
            }
        }
        Command::Sample {
            spec,
            path,
            count,
            seed,
        } => {
            let document = Document::load(&spec)?;
            let operations = document.for_path(&path);
            let Some(operation) = operations
                .iter()
                .find(|operation| operation.method == "GET" && operation.path_parameter.is_none())
                .or_else(|| operations.first())
            else {
                bail!("no operation for path {path} in {}", spec.display());
            };
            let Some(schema) = &operation.response else {
                bail!("the operation for {path} documents no JSON response body");
            };
            let item = schema
                .get("type")
                .and_then(serde_json::Value::as_str)
                .filter(|kind| *kind == "array")
                .and_then(|_| schema.get("items"))
                .cloned()
                .unwrap_or_else(|| schema.clone());
            let mut rng = Rng::new(seed);
            let values: Vec<serde_json::Value> =
                (0..count).map(|_| fake::value(&item, &mut rng)).collect();
            say(&serde_json::to_string_pretty(&values)?);
            Ok(())
        }
    }
}
