//! Registry of live terminal sessions.
//!
//! A session owns
//!
//! * the metadata of a tab (name, command, working directory, window size),
//! * a ring buffer with the most recent output chunks,
//! * a *dirty* flag that marks the buffer as changed since the last flush,
//! * the pseudo terminal (if one is currently running) and
//! * a broadcast channel used to fan out live output to every connected client.
//!
//! Closing a WebSocket never terminates the pseudo terminal: the reader task
//! keeps draining the output into the ring buffer, so a reconnecting client
//! still sees a living session.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::{broadcast, RwLock};

use crate::error::AppError;
use crate::history_store::HistoryStore;
use crate::pty_manager::{spawn_pty, PtyHandle, DEFAULT_COLS, DEFAULT_ROWS};

/// Maximum number of output chunks kept in the ring buffer of a session.
pub const MAX_BUFFER_CHUNKS: usize = 5_000;
/// Interval of the background flush task.
pub const FLUSH_INTERVAL: Duration = Duration::from_secs(5);
/// Capacity of the broadcast channel used to fan out live output.
pub const BROADCAST_CAPACITY: usize = 1024;

/// A freshly spawned pseudo terminal: the handle, its reader and the
/// generation of the terminal.
pub type SpawnedTerminal = (PtyHandle, Box<dyn std::io::Read + Send>, u64);

/// Messages sent from the server to the client over the WebSocket.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "type")]
pub enum ServerMessage {
    /// A chunk of terminal output.
    #[serde(rename = "output")]
    Output {
        /// The raw output of the terminal.
        data: String,
    },
    /// The process running inside the terminal exited.
    #[serde(rename = "exit")]
    Exit {
        /// Exit code of the process.
        #[serde(rename = "exitCode")]
        exit_code: i32,
    },
    /// The terminal was restarted.
    #[serde(rename = "restarted")]
    Restarted,
}

/// Mutable metadata of a session.
#[derive(Debug, Clone)]
pub struct SessionMeta {
    name: String,
    command: String,
    cwd: String,
    cols: u16,
    rows: u16,
}

impl Default for SessionMeta {
    fn default() -> Self {
        Self {
            name: "Terminal".to_string(),
            command: String::new(),
            cwd: String::new(),
            cols: DEFAULT_COLS,
            rows: DEFAULT_ROWS,
        }
    }
}

/// A live terminal session.
pub struct Session {
    id: String,
    meta: Mutex<SessionMeta>,
    buffer: Mutex<VecDeque<String>>,
    dirty: AtomicBool,
    pty: Mutex<Option<Arc<PtyHandle>>>,
    spawn_lock: Mutex<()>,
    generation: AtomicU64,
    tx: broadcast::Sender<ServerMessage>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("id", &self.id)
            .field("meta", &self.meta_snapshot())
            .field("buffered_chunks", &self.buffer_snapshot().len())
            .field("dirty", &self.is_dirty())
            .finish()
    }
}

impl Session {
    /// Creates a session, pre-filling the ring buffer with persisted output.
    fn new(id: &str, name: &str, command: &str, cwd: &str, history: Vec<String>) -> Self {
        let (tx, _rx) = broadcast::channel(BROADCAST_CAPACITY);
        let meta = SessionMeta {
            name: if name.trim().is_empty() {
                "Terminal".to_string()
            } else {
                name.to_string()
            },
            command: command.to_string(),
            cwd: cwd.to_string(),
            cols: DEFAULT_COLS,
            rows: DEFAULT_ROWS,
        };

        let mut buffer = VecDeque::new();
        for chunk in history {
            if buffer.len() >= MAX_BUFFER_CHUNKS {
                buffer.pop_front();
            }
            buffer.push_back(chunk);
        }

        Self {
            id: id.to_string(),
            meta: Mutex::new(meta),
            buffer: Mutex::new(buffer),
            dirty: AtomicBool::new(false),
            pty: Mutex::new(None),
            spawn_lock: Mutex::new(()),
            generation: AtomicU64::new(0),
            tx,
        }
    }

    /// Identifier of the session (always a canonical UUID).
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Subscribes to the live output of this session.
    pub fn subscribe(&self) -> broadcast::Receiver<ServerMessage> {
        self.tx.subscribe()
    }

    /// Fans a message out to every connected client.
    pub fn publish(&self, message: ServerMessage) {
        let _ = self.tx.send(message);
    }

    /// Appends an output chunk to the ring buffer and marks it dirty.
    pub fn append_output(&self, chunk: &str) {
        {
            let mut buffer = lock(&self.buffer);
            if buffer.len() >= MAX_BUFFER_CHUNKS {
                buffer.pop_front();
            }
            buffer.push_back(chunk.to_string());
        }
        self.dirty.store(true, Ordering::Release);
    }

    /// Returns a copy of the current ring buffer.
    pub fn buffer_snapshot(&self) -> Vec<String> {
        lock(&self.buffer).iter().cloned().collect()
    }

    /// Drops every buffered chunk.
    pub fn clear_buffer(&self) {
        lock(&self.buffer).clear();
        self.dirty.store(false, Ordering::Release);
    }

    /// Whether the buffer changed since the last successful flush.
    pub fn is_dirty(&self) -> bool {
        self.dirty.load(Ordering::Acquire)
    }

    /// Marks the buffer as persisted.
    pub fn mark_clean(&self) {
        self.dirty.store(false, Ordering::Release);
    }

    /// Marks the buffer as needing another flush attempt.
    pub fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Release);
    }

    /// Current metadata of the session.
    pub fn meta_snapshot(&self) -> SessionMeta {
        lock(&self.meta).clone()
    }

    /// Updates the metadata of the session.
    ///
    /// Empty values never overwrite an existing command or working directory,
    /// so a client that connects without parameters cannot wipe the
    /// configuration of a tab.
    pub fn update_meta(
        &self,
        name: Option<&str>,
        command: Option<&str>,
        cwd: Option<&str>,
        cols: Option<u16>,
        rows: Option<u16>,
    ) {
        let mut meta = lock(&self.meta);
        if let Some(name) = name {
            if !name.trim().is_empty() {
                meta.name = name.to_string();
            }
        }
        if let Some(command) = command {
            if !command.trim().is_empty() {
                meta.command = command.to_string();
            }
        }
        if let Some(cwd) = cwd {
            if !cwd.trim().is_empty() {
                meta.cwd = cwd.to_string();
            }
        }
        if let Some(cols) = cols {
            if cols > 0 {
                meta.cols = cols;
            }
        }
        if let Some(rows) = rows {
            if rows > 0 {
                meta.rows = rows;
            }
        }
    }

    /// Applies an explicit update of the tab metadata.
    ///
    /// Unlike [`Session::update_meta`] the values are applied as they are, so
    /// clearing the command of a tab also clears it in the live session.
    pub fn set_meta(&self, name: Option<&str>, command: Option<&str>, cwd: Option<&str>) {
        let mut meta = lock(&self.meta);
        if let Some(name) = name {
            meta.name = name.to_string();
        }
        if let Some(command) = command {
            meta.command = command.to_string();
        }
        if let Some(cwd) = cwd {
            meta.cwd = cwd.to_string();
        }
    }

    /// Whether a pseudo terminal is currently attached to this session.
    pub fn has_pty(&self) -> bool {
        lock(&self.pty).is_some()
    }

    /// Attaches a pseudo terminal to this session.
    pub fn set_pty(&self, handle: Arc<PtyHandle>) {
        *lock(&self.pty) = Some(handle);
    }

    /// Returns the pseudo terminal of this session, if one is running.
    pub fn pty_handle(&self) -> Option<Arc<PtyHandle>> {
        lock(&self.pty).clone()
    }

    /// Detaches and returns the pseudo terminal of this session.
    pub fn take_pty(&self) -> Option<Arc<PtyHandle>> {
        lock(&self.pty).take()
    }

    /// Increments and returns the generation counter of this session.
    ///
    /// The generation identifies a concrete pseudo terminal: output and exit
    /// notifications of an outdated generation are dropped, which keeps a
    /// restarted terminal from reporting the exit of its predecessor.
    pub fn next_generation(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Whether `generation` still refers to the current pseudo terminal.
    pub fn is_current_generation(&self, generation: u64) -> bool {
        self.generation.load(Ordering::Acquire) == generation
    }
}

/// Registry of all live sessions.
pub struct SessionManager {
    sessions: RwLock<HashMap<String, Arc<Session>>>,
    store: Arc<HistoryStore>,
}

impl std::fmt::Debug for SessionManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionManager")
            .field("sessions", &self.sessions)
            .finish()
    }
}

impl SessionManager {
    /// Creates an empty session registry.
    pub fn new(store: Arc<HistoryStore>) -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
            store,
        }
    }

    /// Registers a new session and restores its persisted history.
    pub async fn create_session(
        &self,
        id: &str,
        name: &str,
        command: &str,
        cwd: &str,
    ) -> Arc<Session> {
        let history = self.store.load_history(id).await.unwrap_or_default();
        let session = Arc::new(Session::new(id, name, command, cwd, history));

        let mut sessions = self.sessions.write().await;
        sessions.insert(id.to_string(), session.clone());
        session
    }

    /// Returns the session with the given id, if it exists.
    pub async fn get_session(&self, id: &str) -> Option<Arc<Session>> {
        let sessions = self.sessions.read().await;
        sessions.get(id).cloned()
    }

    /// Returns the session with the given id, creating it when missing.
    pub async fn get_or_create_session(
        &self,
        id: &str,
        name: &str,
        command: &str,
        cwd: &str,
    ) -> Arc<Session> {
        if let Some(session) = self.get_session(id).await {
            return session;
        }

        self.create_session(id, name, command, cwd).await
    }

    /// Removes a session and terminates its pseudo terminal.
    pub async fn remove_session(&self, id: &str) -> Option<Arc<Session>> {
        let removed = {
            let mut sessions = self.sessions.write().await;
            sessions.remove(id)
        };

        if let Some(session) = &removed {
            terminate(&session.take_pty());
        }

        removed
    }

    /// Returns every registered session.
    pub async fn all_sessions(&self) -> Vec<Arc<Session>> {
        let sessions = self.sessions.read().await;
        sessions.values().cloned().collect()
    }

    /// Persists the output of every session that changed since the last flush.
    pub async fn flush_dirty(&self) -> Result<(), AppError> {
        for session in self.all_sessions().await {
            if !session.is_dirty() {
                continue;
            }

            session.mark_clean();
            let chunks = session.buffer_snapshot();
            if let Err(err) = self.store.save_history(session.id(), &chunks).await {
                session.mark_dirty();
                tracing::warn!(tab = session.id(), error = %err, "failed to persist history");
            }
        }

        Ok(())
    }

    /// Restarts the pseudo terminal of a session.
    ///
    /// The old terminal is killed, a fresh one is spawned with the current
    /// command and working directory and every client is notified with a
    /// `restarted` message.
    pub async fn restart_session(&self, session: &Arc<Session>) -> Result<(), AppError> {
        // Invalidate the generation of the running terminal first, so its
        // waiter task cannot report the exit of the old process.
        session.next_generation();

        if let Some(old) = session.take_pty() {
            terminate(&Some(old));
        }

        let (handle, reader, generation) =
            spawn_terminal(session, true).await?.ok_or_else(|| {
                AppError::Internal("unable to spawn a new pseudo terminal".to_string())
            })?;

        // The notification is published before the reader task starts, so the
        // clients always see `restarted` before the output of the new terminal.
        session.publish(ServerMessage::Restarted);
        start_output_tasks(session, handle, reader, generation);

        Ok(())
    }

    /// Terminates every pseudo terminal of every session.
    pub async fn shutdown(&self) {
        for session in self.all_sessions().await {
            terminate(&session.take_pty());
        }
    }
}

/// Spawns a pseudo terminal for `session` when it has none.
///
/// Returns `None` when the session already runs a terminal.
pub async fn spawn_terminal(
    session: &Arc<Session>,
    force: bool,
) -> Result<Option<SpawnedTerminal>, AppError> {
    let session = session.clone();
    tokio::task::spawn_blocking(move || spawn_terminal_blocking(&session, force))
        .await
        .map_err(|err| AppError::Internal(format!("pty spawn task failed: {err}")))?
}

/// Blocking part of [`spawn_terminal`].
fn spawn_terminal_blocking(
    session: &Session,
    force: bool,
) -> Result<Option<SpawnedTerminal>, AppError> {
    let _guard = lock(&session.spawn_lock);

    if !force && session.has_pty() {
        return Ok(None);
    }

    // A new terminal gets a new generation, which invalidates the tasks of the
    // terminal it replaces.
    let generation = session.next_generation();
    let meta = session.meta_snapshot();
    let (handle, reader) = spawn_pty(&meta.command, meta.cols, meta.rows, &meta.cwd)?;
    session.set_pty(Arc::new(handle.clone()));

    Ok(Some((handle, reader, generation)))
}

/// Starts the reader and waiter tasks of a pseudo terminal.
///
/// The reader task keeps running after the client disconnects, which is what
/// makes detaching a pseudo terminal possible.
pub fn start_output_tasks(
    session: &Arc<Session>,
    handle: PtyHandle,
    reader: Box<dyn std::io::Read + Send>,
    generation: u64,
) {
    let reader_session = session.clone();
    tokio::task::spawn_blocking(move || {
        let mut reader = reader;
        let mut decoder = Utf8Decoder::default();
        let mut buffer = [0_u8; 8192];

        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    // The terminal was replaced in the meantime: its output
                    // belongs to a previous generation and is dropped.
                    if !reader_session.is_current_generation(generation) {
                        break;
                    }

                    if let Some(chunk) = decoder.push(&buffer[..read]) {
                        reader_session.append_output(&chunk);
                        reader_session.publish(ServerMessage::Output { data: chunk });
                    }
                }
                Err(err) => {
                    tracing::debug!(tab = reader_session.id(), error = %err, "pty reader stopped");
                    break;
                }
            }
        }
    });

    let waiter_session = session.clone();
    tokio::spawn(async move {
        loop {
            match handle.try_exit_code() {
                Some(exit_code) => {
                    if waiter_session.is_current_generation(generation) {
                        waiter_session.publish(ServerMessage::Exit { exit_code });
                        // The terminal is dead now: detaching it makes the next
                        // client connection spawn a fresh terminal.
                        waiter_session.take_pty();
                    }
                    return;
                }
                None => tokio::time::sleep(Duration::from_millis(150)).await,
            }
        }
    });
}

/// Terminates a pseudo terminal, ignoring failures.
fn terminate(handle: &Option<Arc<PtyHandle>>) {
    if let Some(handle) = handle {
        if let Err(err) = handle.kill() {
            tracing::debug!(error = %err, "failed to terminate pseudo terminal");
        }
    }
}

/// Incremental UTF-8 decoder.
///
/// Terminal output is a byte stream that may split multi byte characters
/// across two reads; buffering the incomplete tail keeps non-ASCII output
/// readable.
#[derive(Debug, Default)]
struct Utf8Decoder {
    pending: Vec<u8>,
}

impl Utf8Decoder {
    /// Feeds raw bytes into the decoder and returns the decodable text.
    fn push(&mut self, bytes: &[u8]) -> Option<String> {
        self.pending.extend_from_slice(bytes);

        match std::str::from_utf8(&self.pending) {
            Ok(text) => {
                let text = text.to_string();
                self.pending.clear();
                if text.is_empty() {
                    None
                } else {
                    Some(text)
                }
            }
            Err(err) => {
                let valid = err.valid_up_to();
                let text = String::from_utf8_lossy(&self.pending[..valid]).into_owned();
                match err.error_len() {
                    // The tail is an incomplete character: keep it for the next read.
                    None => {
                        self.pending.drain(..valid);
                    }
                    // The tail contains invalid bytes: drop them.
                    Some(len) => {
                        self.pending.drain(..valid + len);
                    }
                }

                if text.is_empty() {
                    None
                } else {
                    Some(text)
                }
            }
        }
    }
}

/// Locks a mutex, turning a poisoned lock into an application error.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use uuid::Uuid;

    async fn manager(dir: &TempDir) -> SessionManager {
        let store = Arc::new(
            HistoryStore::new(&dir.path().join("data"))
                .await
                .expect("store should be created"),
        );
        SessionManager::new(store)
    }

    #[tokio::test]
    async fn created_session_starts_clean_and_empty() {
        let dir = TempDir::new().expect("temp dir");
        let manager = manager(&dir).await;
        let id = Uuid::new_v4().to_string();

        let session = manager.create_session(&id, "Terminal", "", "").await;

        assert!(session.buffer_snapshot().is_empty());
        assert!(!session.is_dirty());
        assert!(!session.has_pty());
    }

    #[tokio::test]
    async fn appended_output_marks_the_session_dirty() {
        let dir = TempDir::new().expect("temp dir");
        let manager = manager(&dir).await;
        let id = Uuid::new_v4().to_string();
        let session = manager.create_session(&id, "Terminal", "", "").await;

        session.append_output("hello");

        assert!(session.is_dirty());
        assert_eq!(session.buffer_snapshot(), vec!["hello".to_string()]);
    }

    #[tokio::test]
    async fn ring_buffer_is_capped_at_the_configured_limit() {
        let dir = TempDir::new().expect("temp dir");
        let manager = manager(&dir).await;
        let id = Uuid::new_v4().to_string();
        let session = manager.create_session(&id, "Terminal", "", "").await;

        for index in 0..(MAX_BUFFER_CHUNKS + 250) {
            session.append_output(&format!("chunk-{index}"));
        }

        let buffer = session.buffer_snapshot();
        assert_eq!(buffer.len(), MAX_BUFFER_CHUNKS);
        assert_eq!(
            buffer.last().map(String::as_str),
            Some("chunk-5249"),
            "the newest chunk has to be kept"
        );
        assert!(
            !buffer.contains(&"chunk-0".to_string()),
            "the oldest chunk has to be dropped"
        );
    }

    #[tokio::test]
    async fn clearing_the_buffer_resets_the_dirty_flag() {
        let dir = TempDir::new().expect("temp dir");
        let manager = manager(&dir).await;
        let id = Uuid::new_v4().to_string();
        let session = manager.create_session(&id, "Terminal", "", "").await;

        session.append_output("hello");
        session.clear_buffer();

        assert!(session.buffer_snapshot().is_empty());
        assert!(!session.is_dirty());
    }

    #[tokio::test]
    async fn flushing_persists_dirty_sessions_only() {
        let dir = TempDir::new().expect("temp dir");
        let manager = manager(&dir).await;
        let dirty_id = Uuid::new_v4().to_string();
        let clean_id = Uuid::new_v4().to_string();

        let dirty = manager.create_session(&dirty_id, "Terminal", "", "").await;
        let clean = manager.create_session(&clean_id, "Terminal", "", "").await;
        dirty.append_output("persisted");

        manager.flush_dirty().await.expect("flush should work");

        assert!(!dirty.is_dirty());
        assert!(!clean.is_dirty());

        let store = HistoryStore::new(&dir.path().join("data"))
            .await
            .expect("store should be created");
        assert_eq!(
            store.load_history(&dirty_id).await.expect("load"),
            vec!["persisted".to_string()]
        );
        assert!(store.load_history(&clean_id).await.expect("load").is_empty());
    }

    #[tokio::test]
    async fn sessions_are_restored_from_the_persisted_history() {
        let dir = TempDir::new().expect("temp dir");
        let manager = manager(&dir).await;
        let id = Uuid::new_v4().to_string();

        let session = manager.create_session(&id, "Terminal", "", "").await;
        session.append_output("old output");
        manager.flush_dirty().await.expect("flush should work");

        let restored = manager.create_session(&id, "Terminal", "", "").await;

        assert_eq!(restored.buffer_snapshot(), vec!["old output".to_string()]);
    }

    #[tokio::test]
    async fn removing_a_session_drops_it_from_the_registry() {
        let dir = TempDir::new().expect("temp dir");
        let manager = manager(&dir).await;
        let id = Uuid::new_v4().to_string();

        manager.create_session(&id, "Terminal", "", "").await;
        manager.remove_session(&id).await;

        assert!(manager.get_session(&id).await.is_none());
    }

    #[tokio::test]
    async fn metadata_updates_never_wipe_a_configured_command() {
        let dir = TempDir::new().expect("temp dir");
        let manager = manager(&dir).await;
        let id = Uuid::new_v4().to_string();
        let session = manager.create_session(&id, "Terminal", "npm run dev", "/tmp").await;

        session.update_meta(None, Some(""), Some(""), Some(120), Some(40));

        let meta = session.meta_snapshot();
        assert_eq!(meta.command, "npm run dev");
        assert_eq!(meta.cwd, "/tmp");
        assert_eq!(meta.cols, 120);
        assert_eq!(meta.rows, 40);
    }

    #[tokio::test]
    async fn explicit_updates_overwrite_the_configuration() {
        let dir = TempDir::new().expect("temp dir");
        let manager = manager(&dir).await;
        let id = Uuid::new_v4().to_string();
        let session = manager.create_session(&id, "Terminal", "npm run dev", "/tmp").await;

        session.set_meta(Some("Renamed"), Some(""), Some(""));

        let meta = session.meta_snapshot();
        assert_eq!(meta.name, "Renamed");
        assert_eq!(meta.command, "");
        assert_eq!(meta.cwd, "");
    }

    #[tokio::test]
    async fn generation_counter_invalidates_outdated_terminals() {
        let dir = TempDir::new().expect("temp dir");
        let manager = manager(&dir).await;
        let id = Uuid::new_v4().to_string();
        let session = manager.create_session(&id, "Terminal", "", "").await;

        let first = session.next_generation();
        assert!(session.is_current_generation(first));

        let second = session.next_generation();
        assert!(!session.is_current_generation(first));
        assert!(session.is_current_generation(second));
    }

    #[test]
    fn utf8_decoder_keeps_incomplete_characters() {
        let mut decoder = Utf8Decoder::default();
        let bytes = "héllo".as_bytes();

        let first = decoder.push(&bytes[..2]);
        assert_eq!(first.as_deref(), Some("h"));

        let second = decoder.push(&bytes[2..]);
        assert_eq!(second.as_deref(), Some("éllo"));
    }

    #[test]
    fn utf8_decoder_drops_invalid_bytes() {
        let mut decoder = Utf8Decoder::default();

        let chunk = decoder.push(&[b'a', 0xFF, b'b']);

        assert_eq!(chunk.as_deref(), Some("a"));
    }

    #[test]
    fn server_messages_use_the_legacy_wire_format() {
        let output = serde_json::to_string(&ServerMessage::Output {
            data: "hi".to_string(),
        })
        .expect("serialization should work");
        let exit = serde_json::to_string(&ServerMessage::Exit { exit_code: 7 }).expect("serialization");
        let restarted = serde_json::to_string(&ServerMessage::Restarted).expect("serialization");

        assert_eq!(output, r#"{"type":"output","data":"hi"}"#);
        assert_eq!(exit, r#"{"type":"exit","exitCode":7}"#);
        assert_eq!(restarted, r#"{"type":"restarted"}"#);
    }
}
