//! WebSocket endpoint that bridges a browser terminal with a pseudo terminal.
//!
//! Wire protocol (identical to the legacy Node.js backend):
//!
//! * server → client: `{"type":"output","data":"..."}`, `{"type":"exit","exitCode":0}`,
//!   `{"type":"restarted"}`
//! * client → server: `{"type":"input","data":"..."}`, `{"type":"resize","cols":80,"rows":24}`
//!
//! Closing the socket does **not** terminate the pseudo terminal: the reader
//! task keeps draining the output into the ring buffer of the session, so a
//! reconnecting client attaches to a still running terminal.

use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;

use crate::error::AppError;
use crate::history_store::HistoryStore;
use crate::session_manager::{spawn_terminal, start_output_tasks, ServerMessage, Session};
use crate::AppState;

/// Query parameters accepted by the `/ws` endpoint.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct WsParams {
    /// Identifier of the tab the terminal belongs to.
    #[serde(rename = "tabId", default)]
    pub tab_id: Option<String>,
    /// Number of columns requested by the client.
    #[serde(default)]
    pub cols: Option<u16>,
    /// Number of rows requested by the client.
    #[serde(default)]
    pub rows: Option<u16>,
    /// Command that should run inside the terminal.
    #[serde(default)]
    pub command: Option<String>,
    /// Working directory of the terminal.
    #[serde(default)]
    pub cwd: Option<String>,
    /// Optional bearer token (only relevant when `FOLIOCHEF_TOKEN` is set).
    #[serde(default)]
    pub token: Option<String>,
    /// Set to `1` to replay the buffered output to the client.
    #[serde(default)]
    pub replay: Option<String>,
}

/// Messages accepted from the client.
#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
enum ClientMessage {
    /// Keystrokes that have to be forwarded to the terminal.
    #[serde(rename = "input")]
    Input {
        /// The raw input of the user.
        data: String,
    },
    /// A new window size.
    #[serde(rename = "resize")]
    Resize {
        /// Number of columns.
        cols: u16,
        /// Number of rows.
        rows: u16,
    },
}

/// Upgrades an HTTP request to a WebSocket session.
pub async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Query(params): Query<WsParams>,
) -> Result<Response, AppError> {
    let raw_id = params
        .tab_id
        .clone()
        .ok_or_else(|| AppError::InvalidTabId("missing tabId parameter".to_string()))?;
    let tab_id = HistoryStore::canonical_tab_id(&raw_id)?;

    Ok(ws.on_upgrade(move |socket| handle_socket(socket, state, tab_id, params)))
}

/// Serves a single WebSocket connection.
async fn handle_socket(socket: WebSocket, state: AppState, tab_id: String, params: WsParams) {
    let session = state
        .sessions
        .get_or_create_session(
            &tab_id,
            "Terminal",
            params.command.as_deref().unwrap_or_default(),
            params.cwd.as_deref().unwrap_or_default(),
        )
        .await;

    session.update_meta(
        None,
        params.command.as_deref(),
        params.cwd.as_deref(),
        params.cols,
        params.rows,
    );

    // Subscribe before the terminal is spawned so no output is lost.
    let mut events = session.subscribe();

    match spawn_terminal(&session, false).await {
        Ok(Some((handle, reader, generation))) => {
            start_output_tasks(&session, handle, reader, generation);
        }
        Ok(None) => {
            tracing::debug!(tab = %tab_id, "attaching to the running terminal");
        }
        Err(err) => {
            tracing::error!(tab = %tab_id, error = %err, "unable to spawn the terminal");
        }
    }

    let (mut sender, mut incoming) = socket.split();

    if wants_replay(&params) {
        for chunk in session.buffer_snapshot() {
            let payload = encode_output(chunk);
            if sender.send(Message::Text(payload.into())).await.is_err() {
                return;
            }
        }
    }

    loop {
        tokio::select! {
            frame = incoming.next() => {
                match frame {
                    Some(Ok(Message::Text(text))) => {
                        handle_client_message(&text, &session).await;
                    }
                    Some(Ok(Message::Binary(_))) | Some(Ok(Message::Ping(_))) | Some(Ok(Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(err)) => {
                        tracing::debug!(tab = %tab_id, error = %err, "websocket error");
                        break;
                    }
                }
            }
            event = events.recv() => {
                match event {
                    Ok(message) => {
                        let payload = encode_message(&message);
                        if sender.send(Message::Text(payload.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(missed)) => {
                        tracing::warn!(tab = %tab_id, missed, "client could not keep up with the output");
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }

    // The pseudo terminal intentionally survives the disconnect.
    tracing::debug!(tab = %tab_id, "websocket closed, terminal stays alive");
}

/// Handles a single message sent by the client.
async fn handle_client_message(text: &str, session: &Arc<Session>) {
    let message = match serde_json::from_str::<ClientMessage>(text) {
        Ok(message) => message,
        Err(err) => {
            tracing::debug!(error = %err, "ignoring malformed client message");
            return;
        }
    };

    match message {
        ClientMessage::Input { data } => {
            let session = session.clone();
            let _ = tokio::task::spawn_blocking(move || {
                match session.pty_handle() {
                    Some(handle) => {
                        if let Err(err) = handle.write(data.as_bytes()) {
                            tracing::debug!(error = %err, "unable to write to the terminal");
                        }
                    }
                    None => {
                        tracing::debug!(tab = %session.id(), "no terminal attached, input dropped");
                    }
                }
            })
            .await;
        }
        ClientMessage::Resize { cols, rows } => {
            session.update_meta(None, None, None, Some(cols), Some(rows));
            let session = session.clone();
            let _ = tokio::task::spawn_blocking(move || {
                if let Some(handle) = session.pty_handle() {
                    if let Err(err) = handle.resize(cols, rows) {
                        tracing::debug!(error = %err, "unable to resize the terminal");
                    }
                }
            })
            .await;
        }
    }
}

/// Whether the client asked for a replay of the buffered output.
fn wants_replay(params: &WsParams) -> bool {
    match params.replay.as_deref() {
        Some(value) => value.eq_ignore_ascii_case("1") || value.eq_ignore_ascii_case("true"),
        None => false,
    }
}

/// Serializes an output chunk.
fn encode_output(data: String) -> String {
    serde_json::to_string(&ServerMessage::Output { data }).unwrap_or_else(|_| {
        r#"{"type":"output","data":""}"#.to_string()
    })
}

/// Serializes a server message.
fn encode_message(message: &ServerMessage) -> String {
    serde_json::to_string(message).unwrap_or_else(|_| r#"{"type":"output","data":""}"#.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_messages_use_the_legacy_wire_format() {
        let input = serde_json::from_str::<ClientMessage>(r#"{"type":"input","data":"ls\n"}"#)
            .expect("input should be parsed");
        let resize =
            serde_json::from_str::<ClientMessage>(r#"{"type":"resize","cols":100,"rows":40}"#)
                .expect("resize should be parsed");

        assert!(matches!(input, ClientMessage::Input { data } if data == "ls\n"));
        assert!(matches!(
            resize,
            ClientMessage::Resize { cols, rows } if cols == 100 && rows == 40
        ));
    }

    #[test]
    fn unknown_client_messages_are_ignored() {
        assert!(serde_json::from_str::<ClientMessage>(r#"{"type":"nope"}"#).is_err());
    }

    #[test]
    fn replay_is_only_requested_explicitly() {
        let mut params = WsParams::default();
        assert!(!wants_replay(&params));

        params.replay = Some("1".to_string());
        assert!(wants_replay(&params));

        params.replay = Some("true".to_string());
        assert!(wants_replay(&params));

        params.replay = Some("0".to_string());
        assert!(!wants_replay(&params));
    }

    #[test]
    fn output_chunks_are_encoded_as_output_messages() {
        let encoded = encode_output("hello".to_string());

        assert_eq!(encoded, r#"{"type":"output","data":"hello"}"#);
    }

    #[test]
    fn ws_params_accept_the_legacy_query_string() {
        let params: WsParams = serde_urlencoded::from_str(
            "tabId=2b7f1f6e-1c9e-4a3e-9b5f-7d2b1f0a9c11&cols=100&rows=30&command=ls&cwd=%2Ftmp",
        )
        .expect("query should be parsed");

        assert_eq!(
            params.tab_id.as_deref(),
            Some("2b7f1f6e-1c9e-4a3e-9b5f-7d2b1f0a9c11")
        );
        assert_eq!(params.cols, Some(100));
        assert_eq!(params.rows, Some(30));
        assert_eq!(params.command.as_deref(), Some("ls"));
        assert_eq!(params.cwd.as_deref(), Some("/tmp"));
    }
}
