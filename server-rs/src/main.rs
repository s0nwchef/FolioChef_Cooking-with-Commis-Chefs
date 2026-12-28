//! Entry point of the FolioChef headless terminal backend.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::signal;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

use foliochef_server::session_manager::SessionManager;
use foliochef_server::{build_router, AppState, Config};

/// Interval of the background task that persists dirty sessions.
const FLUSH_INTERVAL: Duration = Duration::from_secs(5);

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();

    let config = Config::from_env().context("invalid configuration")?;
    let state = AppState::new(config).await?;

    let addr = state.config.addr();
    let app = build_router(state.clone());

    let flusher = tokio::spawn(flush_loop(state.sessions.clone()));

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("unable to bind {addr}"))?;

    tracing::info!(%addr, "foliochef-server is listening");
    tracing::info!(
        data = %state.config.data_dir.display(),
        dist = %state.config.dist_dir.display(),
        "configuration"
    );
    if state.config.requires_auth() {
        tracing::info!("bearer token authentication is enabled");
    }

    let result = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await;

    tracing::info!("shutting down, persisting pending output");
    state.sessions.flush_dirty().await?;
    state.sessions.shutdown().await;
    flusher.abort();

    result.context("server error")?;
    Ok(())
}

/// Initializes the tracing subscriber.
fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("foliochef_server=info,tower_http=info,warn"));

    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .init();
}

/// Resolves as soon as the process is asked to terminate.
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = signal::ctrl_c().await {
            tracing::error!(error = %err, "unable to install the ctrl+c handler");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match signal::unix::signal(signal::unix::SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
            }
            Err(err) => tracing::error!(error = %err, "unable to install the terminate handler"),
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }

    tracing::info!("shutdown signal received");
}

/// Periodically persists the output of every session that changed.
async fn flush_loop(sessions: Arc<SessionManager>) {
    let mut ticker = tokio::time::interval(FLUSH_INTERVAL);

    loop {
        ticker.tick().await;

        if let Err(err) = sessions.flush_dirty().await {
            tracing::error!(error = %err, "unable to persist the terminal history");
        }
    }
}
