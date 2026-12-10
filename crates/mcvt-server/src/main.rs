use anyhow::Context;
use mcvt_server::{router, AppState};
use std::net::SocketAddr;
use tokio::net::TcpListener;
use tracing::info;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "mcvt_server=info,tower_http=warn".into()),
        )
        .init();

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8417);

    let root = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let state = AppState::new(root, port)
        .await
        .context("failed to initialize data directory")?;

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("port {port} in use, is another copy running?"))?;

    info!("Minecraft VTuber running (Rust) on http://localhost:{port}");
    info!("OBS Browser Source URL: http://localhost:{port}/overlay");

    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("server error")?;
    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}
