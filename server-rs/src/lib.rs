//! FolioChef headless terminal backend.
//!
//! This crate replaces the legacy Node.js/Electron backend (`server/`) with a
//! single headless Rust binary that keeps the exact same HTTP + WebSocket
//! contract, so the existing React client keeps working unchanged.
//!
//! * [`config`] – environment driven configuration
//! * [`history_store`] – atomic persistence of tabs and terminal history
//! * [`pty_manager`] – `portable-pty` wrapper
//! * [`session_manager`] – live sessions, ring buffer and output fan-out
//! * [`routes`] – REST endpoints and optional bearer token middleware
//! * [`workspace`] – file browsing, git status and host information
//! * [`ws`] – WebSocket bridge to the pseudo terminal

pub mod config;
pub mod error;
pub mod history_store;
pub mod pty_manager;
pub mod routes;
pub mod session_manager;
pub mod workspace;
pub mod ws;

use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::routing::{any, get, patch, post};
use axum::{middleware, Router};
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

pub use config::Config;
pub use error::AppError;
pub use history_store::{HistoryStore, Tab};
pub use session_manager::{ServerMessage, Session, SessionManager};

/// Shared application state handed to every axum handler.
#[derive(Clone, Debug)]
pub struct AppState {
    /// Runtime configuration resolved from the environment.
    pub config: Config,
    /// On-disk persistence for tabs and per-tab output history.
    pub store: Arc<HistoryStore>,
    /// In-memory registry of live terminal sessions.
    pub sessions: Arc<SessionManager>,
}

impl AppState {
    /// Builds the shared state for a given configuration.
    pub async fn new(config: Config) -> anyhow::Result<Self> {
        let store = Arc::new(HistoryStore::new(&config.data_dir).await?);
        let sessions = Arc::new(SessionManager::new(store.clone()));
        Ok(Self {
            config,
            store,
            sessions,
        })
    }
}

/// Builds the complete application router.
///
/// * `/api/*` – REST API, protected by the optional bearer token
/// * `/ws` – WebSocket bridge, protected by the optional bearer token
/// * everything else – the built React client with an SPA fallback
pub fn build_router(state: AppState) -> Router {
    let dist = state.config.dist_dir.clone();
    let index = dist.join("index.html");

    let static_files =
        ServeDir::new(dist).fallback(any(move || routes::spa_fallback(index.clone())));

    let api = Router::new()
        .route("/tabs", get(routes::list_tabs).post(routes::create_tab))
        .route(
            "/tabs/{id}",
            patch(routes::patch_tab).delete(routes::delete_tab),
        )
        .route("/tabs/{id}/restart", post(routes::restart_tab))
        .route(
            "/paste-image",
            post(routes::paste_image).layer(DefaultBodyLimit::max(15 * 1024 * 1024)),
        )
        .route(
            "/history/{id}",
            get(routes::get_history).delete(routes::delete_history),
        )
        .route("/fs/list", get(workspace::list_directory))
        .route("/fs/read", get(workspace::read_file))
        .route("/git/status", get(workspace::git_status))
        .route("/system/info", get(workspace::system_info))
        .fallback(routes::api_not_found)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            routes::auth_middleware,
        ));

    Router::new()
        .nest("/api", api)
        .route(
            "/ws",
            get(ws::ws_handler).layer(middleware::from_fn_with_state(
                state.clone(),
                routes::auth_middleware,
            )),
        )
        .layer(TraceLayer::new_for_http())
        .fallback_service(static_files)
        .with_state(state)
}
