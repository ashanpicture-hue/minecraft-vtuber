use mcvt_server::{router, AppState};
use std::net::SocketAddr;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() {
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8417);

    let root = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let state = AppState::new(root, port)
        .await
        .expect("failed to initialize data directory");

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = TcpListener::bind(addr)
        .await
        .unwrap_or_else(|e| panic!("failed to bind {addr}: {e}"));

    println!("\n  Minecraft VTuber running (Rust)");
    println!("    Control page (open in Chrome/Edge):  http://localhost:{port}");
    println!("    OBS Browser Source URL:              http://localhost:{port}/overlay");
    println!("  (Ctrl+C to stop)\n");

    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("server error");
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}
