use std::env;

use besu_observation_collector::{AppState, CollectorConfig, app};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let listen_addr = env::var("COLLECTOR_LISTEN_ADDR").unwrap_or_else(|_| "localhost:9080".into());
    let config = CollectorConfig {
        history_capacity: env_usize("COLLECTOR_HISTORY_CAPACITY", 10_000)?,
        dedupe_capacity: env_usize("COLLECTOR_DEDUPE_CAPACITY", 50_000)?,
        max_batch_size: env_usize("COLLECTOR_MAX_BATCH_SIZE", 500)?,
    };
    let listener = TcpListener::bind(&listen_addr).await?;
    tracing::info!(%listen_addr, "Besu observation collector listening");
    axum::serve(listener, app(AppState::new(config)))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

fn env_usize(name: &str, default: usize) -> Result<usize, Box<dyn std::error::Error>> {
    let value = env::var(name).map_or(Ok(default), |value| value.parse::<usize>())?;
    if value == 0 {
        return Err(format!("{name} must be positive").into());
    }
    Ok(value)
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}
