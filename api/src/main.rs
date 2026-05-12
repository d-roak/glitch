use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clap::{Parser, Subcommand};
use glitch_api::{build_router, AppState};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "glitch-api", about = "Public Glitch API gateway")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the API server (default).
    Serve {
        #[arg(long, env = "GLITCH_API_ADDR", default_value = "0.0.0.0:8080")]
        addr: SocketAddr,
    },
    /// Emit the OpenAPI spec to a file and exit.
    EmitOpenapi {
        #[arg(default_value = "docs/api/openapi.yaml")]
        path: PathBuf,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_tracing();

    let cli = Cli::parse();
    match cli.command.unwrap_or(Command::Serve {
        addr: "0.0.0.0:8080".parse().unwrap(),
    }) {
        Command::Serve { addr } => serve(addr).await,
        Command::EmitOpenapi { path } => emit_openapi(path),
    }
}

async fn serve(addr: SocketAddr) -> anyhow::Result<()> {
    let state = Arc::new(AppState::new());
    let (router, _api) = build_router(state);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    let bound = listener.local_addr()?;
    tracing::info!(%bound, "glitch-api listening");
    axum::serve(listener, router).await?;
    Ok(())
}

fn emit_openapi(path: PathBuf) -> anyhow::Result<()> {
    let state = Arc::new(AppState::new());
    let (_router, api) = build_router(state);

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let yaml = serde_yaml::to_string(&api)?;
    std::fs::write(&path, yaml)?;
    tracing::info!(path = %path.display(), "wrote OpenAPI spec");
    Ok(())
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}
