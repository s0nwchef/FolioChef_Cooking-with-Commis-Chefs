//! Safe, atomic persistence for tabs and per-tab terminal history.
//!
//! The on-disk format is byte-for-byte compatible with the legacy Node.js
//! backend:
//!
//! * `tabs.json` – pretty printed JSON array of `{ id, name, command, cwd }`
//! * `history/<tabId>.json` – compact JSON array of output chunks
//!
//! Every write is atomic (write to `<file>.tmp` next to the target, then
//! rename) and every tab id is validated as a UUID before it is used to build
//! a path, so a malicious id can never escape the history directory.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::error::AppError;

/// Name of the directory holding one JSON file per tab.
pub const HISTORY_DIR_NAME: &str = "history";
/// Name of the file holding the list of tabs.
pub const TABS_FILE_NAME: &str = "tabs.json";

/// A terminal tab as exposed by the REST API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    /// UUID identifying the tab.
    #[serde(default)]
    pub id: String,
    /// Human readable tab title.
    #[serde(default)]
    pub name: String,
    /// Command executed inside the pseudo terminal.
    #[serde(default)]
    pub command: String,
    /// Working directory of the pseudo terminal.
    #[serde(default)]
    pub cwd: String,
}

impl Tab {
    /// Creates a tab with the given values.
    pub fn new(id: impl Into<String>, name: impl Into<String>, command: impl Into<String>, cwd: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            command: command.into(),
            cwd: cwd.into(),
        }
    }
}

/// Reads and writes `tabs.json` plus the per-tab history files.
#[derive(Debug, Clone)]
pub struct HistoryStore {
    data_dir: PathBuf,
    history_dir: PathBuf,
    tabs_file: PathBuf,
}

impl HistoryStore {
    /// Creates the store and ensures the data directories exist.
    pub async fn new(data_dir: &Path) -> Result<Self, AppError> {
        let history_dir = data_dir.join(HISTORY_DIR_NAME);
        tokio::fs::create_dir_all(&history_dir).await?;
        tokio::fs::create_dir_all(data_dir).await?;

        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            history_dir,
            tabs_file: data_dir.join(TABS_FILE_NAME),
        })
    }

    /// Directory holding the history files.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Directory holding the per-tab history files.
    pub fn history_dir(&self) -> &Path {
        &self.history_dir
    }

    /// Validates that `tab_id` is a UUID and returns its canonical form.
    ///
    /// The canonical (hyphenated, lower case) representation is used to build
    /// the file name, so ids such as `urn:uuid:...` or `{...}` cannot be used
    /// to smuggle path separators into the file system.
    pub fn canonical_tab_id(tab_id: &str) -> Result<String, AppError> {
        let parsed =
            Uuid::parse_str(tab_id).map_err(|_| AppError::InvalidTabId(tab_id.to_string()))?;
        Ok(parsed.hyphenated().to_string())
    }

    /// Absolute path of the history file belonging to `tab_id`.
    pub fn history_path(&self, tab_id: &str) -> Result<PathBuf, AppError> {
        let canonical = Self::canonical_tab_id(tab_id)?;
        Ok(self.history_dir.join(format!("{canonical}.json")))
    }

    /// Persists the output chunks of a tab.
    pub async fn save_history(&self, tab_id: &str, chunks: &[String]) -> Result<(), AppError> {
        let path = self.history_path(tab_id)?;
        let payload = serde_json::to_string(chunks)?;
        atomic_write(&path, payload.as_bytes()).await
    }

    /// Loads the persisted output chunks of a tab.
    ///
    /// A missing file yields an empty history; a corrupted file is reported
    /// and treated as empty so a broken file never breaks the server.
    pub async fn load_history(&self, tab_id: &str) -> Result<Vec<String>, AppError> {
        let path = self.history_path(tab_id)?;
        let raw = match tokio::fs::read_to_string(&path).await {
            Ok(raw) => raw,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };

        match serde_json::from_str::<Vec<String>>(&raw) {
            Ok(chunks) => Ok(chunks),
            Err(err) => {
                tracing::warn!(tab = tab_id, error = %err, "ignoring corrupted history file");
                Ok(Vec::new())
            }
        }
    }

    /// Removes the persisted output chunks of a tab.
    pub async fn delete_history(&self, tab_id: &str) -> Result<(), AppError> {
        let path = self.history_path(tab_id)?;
        match tokio::fs::remove_file(&path).await {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    /// Persists the list of tabs.
    pub async fn save_tabs(&self, tabs: &[Tab]) -> Result<(), AppError> {
        let payload = serde_json::to_string_pretty(tabs)?;
        atomic_write(&self.tabs_file, payload.as_bytes()).await
    }

    /// Loads the list of tabs.
    pub async fn load_tabs(&self) -> Result<Vec<Tab>, AppError> {
        let raw = match tokio::fs::read_to_string(&self.tabs_file).await {
            Ok(raw) => raw,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };

        match serde_json::from_str::<Vec<Tab>>(&raw) {
            Ok(tabs) => Ok(tabs),
            Err(err) => {
                tracing::warn!(error = %err, "ignoring corrupted tabs file");
                Ok(Vec::new())
            }
        }
    }
}

/// Writes `bytes` to `path` atomically.
///
/// The payload is written to a sibling `.tmp` file, flushed to disk and finally
/// renamed over the destination, so readers never observe a half written file.
async fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "foliochef".to_string());
    let tmp_path = path.with_file_name(format!("{file_name}.tmp"));

    let mut file = tokio::fs::File::create(&tmp_path).await?;
    if let Err(err) = file.write_all(bytes).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(err.into());
    }
    if let Err(err) = file.sync_all().await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(err.into());
    }
    drop(file);

    if let Err(err) = tokio::fs::rename(&tmp_path, path).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(err.into());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    async fn store(dir: &TempDir) -> HistoryStore {
        HistoryStore::new(&dir.path().join("data"))
            .await
            .expect("store should be created")
    }

    #[tokio::test]
    async fn canonical_tab_id_accepts_uuid_v4() {
        let id = Uuid::new_v4().to_string();
        let canonical = HistoryStore::canonical_tab_id(&id).expect("uuid should be accepted");

        assert_eq!(canonical, id);
    }

    #[tokio::test]
    async fn canonical_tab_id_rejects_path_traversal() {
        for candidate in [
            "../../etc/passwd",
            "..\\..\\windows\\system32",
            "not-a-uuid",
            "",
            "id/../../secret",
        ] {
            assert!(
                HistoryStore::canonical_tab_id(candidate).is_err(),
                "expected {candidate:?} to be rejected"
            );
        }
    }

    #[tokio::test]
    async fn canonical_tab_id_normalizes_non_hyphenated_form() {
        let id = Uuid::new_v4().simple().to_string();
        let canonical = HistoryStore::canonical_tab_id(&id).expect("uuid should be accepted");

        assert_eq!(canonical.len(), 36);
        assert!(canonical.contains('-'));
    }

    #[tokio::test]
    async fn history_round_trips_through_disk() {
        let dir = TempDir::new().expect("temp dir");
        let store = store(&dir).await;
        let id = Uuid::new_v4().to_string();
        let chunks = vec!["first".to_string(), "second".to_string()];

        store.save_history(&id, &chunks).await.expect("save should work");
        let loaded = store.load_history(&id).await.expect("load should work");

        assert_eq!(loaded, chunks);
    }

    #[tokio::test]
    async fn loading_unknown_history_returns_empty_list() {
        let dir = TempDir::new().expect("temp dir");
        let store = store(&dir).await;

        let loaded = store
            .load_history(&Uuid::new_v4().to_string())
            .await
            .expect("load should work");

        assert!(loaded.is_empty());
    }

    #[tokio::test]
    async fn deleting_history_removes_the_file() {
        let dir = TempDir::new().expect("temp dir");
        let store = store(&dir).await;
        let id = Uuid::new_v4().to_string();

        store
            .save_history(&id, &["chunk".to_string()])
            .await
            .expect("save should work");
        store.delete_history(&id).await.expect("delete should work");

        let path = store.history_path(&id).expect("valid id");
        assert!(!path.exists());
        assert!(store.load_history(&id).await.expect("load").is_empty());
    }

    #[tokio::test]
    async fn deleting_unknown_history_is_not_an_error() {
        let dir = TempDir::new().expect("temp dir");
        let store = store(&dir).await;

        store
            .delete_history(&Uuid::new_v4().to_string())
            .await
            .expect("delete of unknown tab should succeed");
    }

    #[tokio::test]
    async fn invalid_tab_id_cannot_touch_the_file_system() {
        let dir = TempDir::new().expect("temp dir");
        let store = store(&dir).await;

        assert!(store.save_history("../escape", &[]).await.is_err());
        assert!(store.load_history("../escape").await.is_err());
        assert!(store.delete_history("../escape").await.is_err());
    }

    #[tokio::test]
    async fn tabs_round_trip_through_disk() {
        let dir = TempDir::new().expect("temp dir");
        let store = store(&dir).await;
        let tabs = vec![
            Tab::new(
                Uuid::new_v4().to_string(),
                "Terminal",
                "npm run dev",
                "/tmp",
            ),
            Tab::new(Uuid::new_v4().to_string(), "", "", ""),
        ];

        store.save_tabs(&tabs).await.expect("save should work");
        let loaded = store.load_tabs().await.expect("load should work");

        assert_eq!(loaded, tabs);
    }

    #[tokio::test]
    async fn loading_missing_tabs_file_returns_empty_list() {
        let dir = TempDir::new().expect("temp dir");
        let store = store(&dir).await;

        assert!(store.load_tabs().await.expect("load should work").is_empty());
    }

    #[tokio::test]
    async fn writing_tabs_leaves_no_temporary_file_behind() {
        let dir = TempDir::new().expect("temp dir");
        let store = store(&dir).await;

        store
            .save_tabs(&[Tab::new(Uuid::new_v4().to_string(), "a", "", "")])
            .await
            .expect("save should work");

        let leftovers: Vec<_> = std::fs::read_dir(store.data_dir())
            .expect("data dir")
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();

        assert!(leftovers.is_empty());
    }

    #[tokio::test]
    async fn corrupted_files_are_treated_as_empty() {
        let dir = TempDir::new().expect("temp dir");
        let store = store(&dir).await;
        let id = Uuid::new_v4().to_string();

        tokio::fs::write(store.history_path(&id).expect("valid id"), "{not json")
            .await
            .expect("write should work");

        assert!(store.load_history(&id).await.expect("load").is_empty());
    }
}
