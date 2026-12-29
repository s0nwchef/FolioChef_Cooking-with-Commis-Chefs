//! Workspace endpoints: file browsing, git status and host information.
//!
//! Four read-only handlers are exposed here:
//!
//! * `GET /api/fs/list` – lists the entries of a directory.
//! * `GET /api/fs/read` – returns the (truncated) content of a file.
//! * `GET /api/git/status` – summarises the working tree of a git repository.
//! * `GET /api/system/info` – reports platform, memory and listening ports.
//!
//! Every blocking filesystem or process call runs inside
//! [`tokio::task::spawn_blocking`] so the async runtime is never stalled, and
//! no production code path uses `unwrap()`/`expect()`.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};

use axum::extract::Query;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::error::AppError;

/// Maximum number of entries returned by `GET /api/fs/list`.
pub const MAX_LIST_ENTRIES: usize = 500;

/// Maximum number of bytes returned by `GET /api/fs/read`.
pub const MAX_READ_BYTES: usize = 256 * 1024;

/// Query string of `GET /api/fs/list` and `GET /api/fs/read`.
#[derive(Debug, Default, Deserialize)]
pub struct PathQuery {
    /// Absolute or relative path of the directory/file; empty means "home".
    #[serde(default)]
    pub path: Option<String>,
}

/// Query string of `GET /api/git/status`.
#[derive(Debug, Default, Deserialize)]
pub struct CwdQuery {
    /// Working directory of the repository; empty means "home".
    #[serde(default)]
    pub cwd: Option<String>,
}

/// One entry of a directory listing.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirEntryInfo {
    /// File or directory name.
    pub name: String,
    /// Absolute path of the entry.
    pub path: String,
    /// Whether the entry is a directory.
    pub is_dir: bool,
    /// Size of the file in bytes (`0` for directories).
    pub size: u64,
}

/// Response body of `GET /api/fs/list`.
#[derive(Debug, Clone, Serialize)]
pub struct DirListing {
    /// Absolute path of the listed directory.
    pub path: String,
    /// Absolute path of the parent directory, `None` for a filesystem root.
    pub parent: Option<String>,
    /// Entries of the directory, directories first.
    pub entries: Vec<DirEntryInfo>,
}

/// Response body of `GET /api/fs/read`.
#[derive(Debug, Clone, Serialize)]
pub struct FileContent {
    /// Absolute path of the file.
    pub path: String,
    /// Size of the file on disk, in bytes.
    pub size: u64,
    /// Whether the file looks binary (it contains a null byte).
    pub binary: bool,
    /// Whether the content has been truncated to [`MAX_READ_BYTES`].
    pub truncated: bool,
    /// Textual content of the file, empty for binary files.
    pub content: String,
}

/// One changed path of a git working tree.
#[derive(Debug, Clone, Serialize)]
pub struct GitChange {
    /// Porcelain status code, for instance `M`, `A`, `D` or `??`.
    pub code: String,
    /// Path of the changed file, relative to the repository root.
    pub path: String,
}

/// Response body of `GET /api/git/status`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    /// Whether the directory belongs to a git repository.
    pub is_repo: bool,
    /// Name of the current branch, `None` when unknown.
    pub branch: Option<String>,
    /// Changed paths of the working tree.
    pub changes: Vec<GitChange>,
}

/// One TCP port in listening state.
#[derive(Debug, Clone, Serialize)]
pub struct ListeningPort {
    /// Port number.
    pub port: u16,
}

/// Response body of `GET /api/system/info`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    /// Operating system of the host, for instance `linux` or `windows`.
    pub platform: String,
    /// Host name of the machine.
    pub hostname: String,
    /// Used memory in megabytes, `None` when it cannot be determined.
    pub mem_used_mb: Option<u64>,
    /// Total memory in megabytes, `None` when it cannot be determined.
    pub mem_total_mb: Option<u64>,
    /// TCP ports in listening state.
    pub listening_ports: Vec<ListeningPort>,
}

/// `GET /api/fs/list` – lists the entries of a directory.
pub async fn list_directory(
    Query(query): Query<PathQuery>,
) -> Result<Json<DirListing>, AppError> {
    let listing = run_blocking(move || list_directory_blocking(query.path)).await?;
    Ok(Json(listing))
}

/// `GET /api/fs/read` – returns the content of a file.
pub async fn read_file(Query(query): Query<PathQuery>) -> Result<Json<FileContent>, AppError> {
    let content = run_blocking(move || read_file_blocking(query.path)).await?;
    Ok(Json(content))
}

/// `GET /api/git/status` – summarises the working tree of a git repository.
pub async fn git_status(Query(query): Query<CwdQuery>) -> Result<Json<GitStatus>, AppError> {
    let status = run_blocking(move || git_status_blocking(query.cwd)).await?;
    Ok(Json(status))
}

/// `GET /api/system/info` – reports platform, memory and listening ports.
pub async fn system_info() -> Result<Json<SystemInfo>, AppError> {
    let info = run_blocking(system_info_blocking).await?;
    Ok(Json(info))
}

/// Runs a blocking closure on the blocking pool of the runtime.
async fn run_blocking<T, F>(task: F) -> Result<T, AppError>
where
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
    T: Send + 'static,
{
    match tokio::task::spawn_blocking(task).await {
        Ok(result) => result,
        Err(error) => Err(AppError::Internal(format!(
            "workspace task failed: {error}"
        ))),
    }
}

/// Builds a `400 Bad Request` error.
///
/// [`AppError`] has no dedicated `BadRequest` variant and `error.rs` belongs
/// to another task, so the only variant mapped to `400 BAD_REQUEST`
/// (`InvalidTabId`) is reused with an explicit message.
fn bad_request(message: impl Into<String>) -> AppError {
    AppError::InvalidTabId(message.into())
}

/// Home directory of the current user, `None` when it cannot be determined.
fn home_dir() -> Option<PathBuf> {
    for key in ["USERPROFILE", "HOME"] {
        let Some(value) = std::env::var_os(key) else {
            continue;
        };
        if !value.is_empty() {
            return Some(PathBuf::from(value));
        }
    }

    None
}

/// Resolves a user supplied path into an existing canonical path.
fn resolve_path(raw: Option<&str>) -> Result<PathBuf, AppError> {
    let candidate = match raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => PathBuf::from(value),
        None => home_dir().unwrap_or_else(|| PathBuf::from(".")),
    };

    match std::fs::canonicalize(&candidate) {
        Ok(canonical) => Ok(canonical),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err(AppError::NotFound(format!(
                "path not found: {}",
                display_path(&candidate)
            )))
        }
        Err(error) => Err(AppError::Io(error)),
    }
}

/// Renders a path for the client, dropping the Windows verbatim prefix.
fn display_path(path: &Path) -> String {
    let raw = path.to_string_lossy().into_owned();

    #[cfg(windows)]
    {
        if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{rest}");
        }
        if let Some(rest) = raw.strip_prefix(r"\\?\") {
            return rest.to_string();
        }
    }

    raw
}

/// Lists the entries of a directory (blocking part).
fn list_directory_blocking(raw: Option<String>) -> Result<DirListing, AppError> {
    let directory = resolve_path(raw.as_deref())?;

    if !directory.is_dir() {
        return Err(bad_request(format!(
            "not a directory: {}",
            display_path(&directory)
        )));
    }

    let reader = std::fs::read_dir(&directory).map_err(AppError::Io)?;
    let mut entries: Vec<DirEntryInfo> = Vec::new();

    for entry in reader {
        let Ok(entry) = entry else {
            continue;
        };

        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();

        let metadata = match std::fs::metadata(&path) {
            Ok(metadata) => metadata,
            Err(_) => match entry.metadata() {
                Ok(metadata) => metadata,
                Err(_) => continue,
            },
        };

        let is_dir = metadata.is_dir();
        entries.push(DirEntryInfo {
            name,
            path: display_path(&path),
            is_dir,
            size: if is_dir { 0 } else { metadata.len() },
        });
    }

    sort_entries(&mut entries);
    entries.truncate(MAX_LIST_ENTRIES);

    Ok(DirListing {
        path: display_path(&directory),
        parent: directory.parent().map(display_path),
        entries,
    })
}

/// Sorts directories first, then by name in a case insensitive way.
fn sort_entries(entries: &mut [DirEntryInfo]) {
    entries.sort_by(|left, right| {
        right
            .is_dir
            .cmp(&left.is_dir)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.name.cmp(&right.name))
    });
}

/// Reads the content of a file (blocking part).
fn read_file_blocking(raw: Option<String>) -> Result<FileContent, AppError> {
    let path = resolve_path(raw.as_deref())?;
    let metadata = std::fs::metadata(&path).map_err(AppError::Io)?;

    if metadata.is_dir() {
        return Err(bad_request(format!(
            "not a file: {}",
            display_path(&path)
        )));
    }

    if !metadata.is_file() {
        return Err(bad_request(format!(
            "not a regular file: {}",
            display_path(&path)
        )));
    }

    let mut file = std::fs::File::open(&path).map_err(AppError::Io)?;
    let mut buffer = Vec::with_capacity(MAX_READ_BYTES.min(64 * 1024));
    file.by_ref()
        .take(MAX_READ_BYTES as u64)
        .read_to_end(&mut buffer)
        .map_err(AppError::Io)?;

    let truncated = (buffer.len() as u64) < metadata.len();
    let binary = buffer.contains(&0_u8);
    let content = if binary {
        String::new()
    } else {
        String::from_utf8_lossy(&buffer).into_owned()
    };

    Ok(FileContent {
        path: display_path(&path),
        size: metadata.len(),
        binary,
        truncated,
        content,
    })
}

/// Collects the git status of a directory (blocking part).
///
/// A missing `git` binary or a directory that is not a repository is not an
/// error: the endpoint answers `isRepo: false` instead.
fn git_status_blocking(raw: Option<String>) -> Result<GitStatus, AppError> {
    let directory = resolve_path(raw.as_deref())?;

    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(&directory)
        .args(["status", "--porcelain=v1", "-b"])
        .output();

    match output {
        Ok(output) if output.status.success() => Ok(parse_git_status(&String::from_utf8_lossy(
            &output.stdout,
        ))),
        _ => Ok(GitStatus {
            is_repo: false,
            branch: None,
            changes: Vec::new(),
        }),
    }
}

/// Parses the output of `git status --porcelain=v1 -b`.
fn parse_git_status(output: &str) -> GitStatus {
    let mut branch = None;
    let mut changes = Vec::new();

    for line in output.lines() {
        let line = line.trim_end_matches('\r');

        if let Some(rest) = line.strip_prefix("## ") {
            if branch.is_none() {
                branch = parse_branch(rest);
            }
            continue;
        }

        if line.trim().is_empty() {
            continue;
        }

        if let Some(change) = parse_change_line(line) {
            changes.push(change);
        }
    }

    GitStatus {
        is_repo: true,
        branch,
        changes,
    }
}

/// Extracts the branch name of the `## …` header line.
fn parse_branch(rest: &str) -> Option<String> {
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }

    if let Some(name) = rest.strip_prefix("No commits yet on ") {
        let name = name.trim();
        return (!name.is_empty()).then(|| name.to_string());
    }

    if rest.starts_with("HEAD") {
        return Some("HEAD".to_string());
    }

    let name = rest.split("...").next().unwrap_or(rest);
    let name = name.split('[').next().unwrap_or(name);
    let name = name.trim();

    (!name.is_empty()).then(|| name.to_string())
}

/// Parses one `XY path` line of the porcelain output.
fn parse_change_line(line: &str) -> Option<GitChange> {
    let mut characters = line.chars();
    let first = characters.next()?;
    let second = characters.next()?;
    let rest = characters.as_str().strip_prefix(' ')?;

    let code = format!("{first}{second}");
    let code = code.trim().to_string();

    let path = rest.trim();
    let path = match path.rsplit_once(" -> ") {
        Some((_, renamed)) => renamed.trim(),
        None => path,
    };
    let path = path.trim_matches('"').to_string();

    Some(GitChange { code, path })
}

/// Collects the host information (blocking part).
fn system_info_blocking() -> Result<SystemInfo, AppError> {
    let (mem_used_mb, mem_total_mb) = memory_snapshot();
    let listening_ports = listening_ports();

    Ok(SystemInfo {
        platform: std::env::consts::OS.to_string(),
        hostname: hostname(),
        mem_used_mb,
        mem_total_mb,
        listening_ports,
    })
}

/// Reads the used and total memory of the host, in megabytes.
fn memory_snapshot() -> (Option<u64>, Option<u64>) {
    let Ok(content) = std::fs::read_to_string("/proc/meminfo") else {
        return (None, None);
    };

    let Some((total_kb, available_kb)) = parse_meminfo(&content) else {
        return (None, None);
    };

    let total_mb = total_kb / 1024;
    let used_mb = total_kb.saturating_sub(available_kb) / 1024;

    (Some(used_mb), Some(total_mb))
}

/// Parses `/proc/meminfo` into the total and the available memory in kilobytes.
fn parse_meminfo(content: &str) -> Option<(u64, u64)> {
    let mut total_kb = None;
    let mut available_kb = None;
    let mut free_kb = None;
    let mut buffers_kb = None;
    let mut cached_kb = None;

    for line in content.lines() {
        let mut fields = line.split_whitespace();
        let Some(key) = fields.next() else {
            continue;
        };
        let Some(value) = fields.next().and_then(|value| value.parse::<u64>().ok()) else {
            continue;
        };

        match key.trim_end_matches(':') {
            "MemTotal" => total_kb = Some(value),
            "MemAvailable" => available_kb = Some(value),
            "MemFree" => free_kb = Some(value),
            "Buffers" => buffers_kb = Some(value),
            "Cached" => cached_kb = Some(value),
            _ => {}
        }
    }

    let total_kb = total_kb?;
    let available_kb = available_kb.unwrap_or_else(|| {
        free_kb.unwrap_or(0) + buffers_kb.unwrap_or(0) + cached_kb.unwrap_or(0)
    });

    Some((total_kb, available_kb))
}

/// Collects the TCP ports in listening state.
fn listening_ports() -> Vec<ListeningPort> {
    let mut ports = BTreeSet::new();

    for candidate in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(content) = std::fs::read_to_string(candidate) else {
            continue;
        };
        ports.extend(parse_listening_ports(&content));
    }

    ports
        .into_iter()
        .map(|port| ListeningPort { port })
        .collect()
}

/// Parses `/proc/net/tcp` (or `tcp6`) into the ports in listening state.
fn parse_listening_ports(content: &str) -> Vec<u16> {
    let mut ports = BTreeSet::new();

    for line in content.lines() {
        let mut fields = line.split_whitespace();

        // `sl`, `local_address`, `rem_address` and the socket state.
        let Some(_index) = fields.next() else {
            continue;
        };
        let Some(local) = fields.next() else {
            continue;
        };
        let Some(_remote) = fields.next() else {
            continue;
        };
        let Some(state) = fields.next() else {
            continue;
        };

        // `0A` is `TCP_LISTEN`.
        if state != "0A" {
            continue;
        }

        let Some(hex_port) = local.rsplit(':').next() else {
            continue;
        };
        let Ok(port) = u16::from_str_radix(hex_port, 16) else {
            continue;
        };

        if port > 0 {
            ports.insert(port);
        }
    }

    ports.into_iter().collect()
}

/// Host name of the machine.
fn hostname() -> String {
    for key in ["COMPUTERNAME", "HOSTNAME"] {
        let Some(value) = std::env::var_os(key) else {
            continue;
        };
        let value = value.to_string_lossy().trim().to_string();
        if !value.is_empty() {
            return value;
        }
    }

    if let Ok(content) = std::fs::read_to_string("/proc/sys/kernel/hostname") {
        let content = content.trim().to_string();
        if !content.is_empty() {
            return content;
        }
    }

    "unknown".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::fs;
    use std::net::IpAddr;

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::Router;
    use tempfile::TempDir;
    use tower::ServiceExt;

    use crate::{build_router, AppState, Config};

    const MEMINFO: &str = concat!(
        "MemTotal:       16384000 kB\n",
        "MemFree:         1000000 kB\n",
        "Buffers:          500000 kB\n",
        "Cached:          3000000 kB\n",
        "MemAvailable:    8192000 kB\n",
    );

    const PROC_NET_TCP: &str = concat!(
        "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n",
        "   0: 00000000:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 12345 1 0000 100 0 0 10 0\n",
        "   1: 0100007F:0BB8 0100007F:1F90 01 00000000:00000000 00:00000000 00000000     0        0 12346 1 0000 100 0 0 10 0\n",
        "   2: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 12347 1 0000 100 0 0 10 0\n",
        "   3: 00000000:0BB8 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 12348 1 0000 100 0 0 10 0\n",
    );

    const GIT_STATUS: &str = concat!(
        "## main...origin/main [ahead 1]\n",
        " M src/main.rs\n",
        "?? notes.txt\n",
        "A  added.rs\n",
    );

    /// Creates a directory with a mix of files and sub directories.
    fn sample_directory() -> TempDir {
        let dir = TempDir::new().expect("temporary directory");
        fs::write(dir.path().join("beta.txt"), "b").expect("file should be written");
        fs::write(dir.path().join("Alpha.txt"), "a").expect("file should be written");
        fs::create_dir(dir.path().join("zeta")).expect("directory should be created");
        dir
    }

    #[test]
    fn meminfo_parser_reads_total_and_available_memory() {
        let parsed = parse_meminfo(MEMINFO);
        assert_eq!(parsed, Some((16_384_000, 8_192_000)));
    }

    #[test]
    fn meminfo_parser_falls_back_to_free_buffers_and_cached() {
        let content = "MemTotal:       1000 kB\n\
                       MemFree:          100 kB\n\
                       Buffers:          200 kB\n\
                       Cached:           300 kB\n";
        assert_eq!(parse_meminfo(content), Some((1000, 600)));
    }

    #[test]
    fn meminfo_parser_returns_none_without_total() {
        assert_eq!(parse_meminfo("MemFree: 10 kB\n"), None);
    }

    #[test]
    fn proc_net_tcp_parser_keeps_listening_ports_only() {
        assert_eq!(parse_listening_ports(PROC_NET_TCP), vec![3000, 8080]);
    }

    #[test]
    fn proc_net_tcp_parser_deduplicates_ports() {
        let content = concat!(
            "   0: 00000000:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  0 0 1 1 0 0 10 0\n",
            "   1: 00000000:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  0 0 1 1 0 0 10 0\n",
        );
        assert_eq!(parse_listening_ports(content), vec![8080]);
    }

    #[test]
    fn git_status_parser_reads_branch_and_changes() {
        let status = parse_git_status(GIT_STATUS);
        assert_eq!(status.branch.as_deref(), Some("main"));
        assert!(status.is_repo);
        assert_eq!(status.changes.len(), 3);
        assert_eq!(status.changes[0].code, "M");
        assert_eq!(status.changes[0].path, "src/main.rs");
        assert_eq!(status.changes[1].code, "??");
        assert_eq!(status.changes[1].path, "notes.txt");
        assert_eq!(status.changes[2].code, "A");
        assert_eq!(status.changes[2].path, "added.rs");
    }

    #[test]
    fn git_status_parser_supports_a_repository_without_commit() {
        let status = parse_git_status("## No commits yet on main\n");
        assert_eq!(status.branch.as_deref(), Some("main"));
    }

    #[test]
    fn git_status_parser_supports_a_detached_head() {
        let status = parse_git_status("## HEAD (no branch)\n");
        assert_eq!(status.branch.as_deref(), Some("HEAD"));
    }

    #[test]
    fn listing_puts_directories_first_and_sorts_case_insensitively() {
        let dir = sample_directory();
        let listing = list_directory_blocking(Some(dir.path().to_string_lossy().into_owned()))
            .expect("listing should succeed");

        let names: Vec<&str> = listing
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(names, vec!["zeta", "Alpha.txt", "beta.txt"]);
    }

    #[test]
    fn listing_reports_the_parent_directory() {
        let dir = sample_directory();
        let listing = list_directory_blocking(Some(dir.path().to_string_lossy().into_owned()))
            .expect("listing should succeed");

        assert!(listing.parent.is_some());
        assert!(listing.entries[0].is_dir);
    }

    #[test]
    fn listing_is_capped_at_the_maximum_number_of_entries() {
        let dir = TempDir::new().expect("temporary directory");
        for index in 0..(MAX_LIST_ENTRIES + 25) {
            fs::write(dir.path().join(format!("file-{index:04}.txt")), "x")
                .expect("file should be written");
        }

        let listing = list_directory_blocking(Some(dir.path().to_string_lossy().into_owned()))
            .expect("listing should succeed");
        assert_eq!(listing.entries.len(), MAX_LIST_ENTRIES);
    }

    #[test]
    fn listing_rejects_a_file() {
        let dir = sample_directory();
        let file = dir.path().join("beta.txt");
        let result = list_directory_blocking(Some(file.to_string_lossy().into_owned()));
        assert!(result.is_err());
    }

    #[test]
    fn reading_a_text_file_returns_its_content() {
        let dir = TempDir::new().expect("temporary directory");
        let file = dir.path().join("hello.txt");
        fs::write(&file, "hello world").expect("file should be written");

        let content = read_file_blocking(Some(file.to_string_lossy().into_owned()))
            .expect("file should be read");

        assert!(!content.binary);
        assert!(!content.truncated);
        assert_eq!(content.content, "hello world");
        assert_eq!(content.size, 11);
    }

    #[test]
    fn reading_a_large_file_truncates_the_content() {
        let dir = TempDir::new().expect("temporary directory");
        let file = dir.path().join("large.txt");
        let payload = "a".repeat(MAX_READ_BYTES + 1024);
        fs::write(&file, &payload).expect("file should be written");

        let content = read_file_blocking(Some(file.to_string_lossy().into_owned()))
            .expect("file should be read");

        assert!(content.truncated);
        assert_eq!(content.content.len(), MAX_READ_BYTES);
        assert_eq!(content.size, payload.len() as u64);
    }

    #[test]
    fn reading_a_binary_file_empties_the_content() {
        let dir = TempDir::new().expect("temporary directory");
        let file = dir.path().join("binary.bin");
        fs::write(&file, [0_u8, 1_u8, 2_u8]).expect("file should be written");

        let content = read_file_blocking(Some(file.to_string_lossy().into_owned()))
            .expect("file should be read");

        assert!(content.binary);
        assert!(content.content.is_empty());
    }

    #[test]
    fn reading_an_unknown_file_returns_an_error() {
        let dir = TempDir::new().expect("temporary directory");
        let file = dir.path().join("missing.txt");

        let result = read_file_blocking(Some(file.to_string_lossy().into_owned()));
        assert!(result.is_err());
    }

    #[test]
    fn reading_a_directory_returns_an_error() {
        let dir = sample_directory();
        let result = read_file_blocking(Some(dir.path().to_string_lossy().into_owned()));
        assert!(result.is_err());
    }

    #[test]
    fn system_info_never_panics() {
        let info = system_info_blocking().expect("system info should be collected");
        assert!(!info.platform.is_empty());
        assert!(!info.hostname.is_empty());
    }

    /// Percent-encodes a value so it can be used inside a query string.
    fn encode(value: &str) -> String {
        let mut encoded = String::with_capacity(value.len());

        for byte in value.as_bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    encoded.push(*byte as char);
                }
                other => encoded.push_str(&format!("%{other:02X}")),
            }
        }

        encoded
    }

    /// Builds an application backed by a temporary data directory.
    async fn test_app(dir: &TempDir) -> Router {
        let config = Config {
            host: IpAddr::from([127, 0, 0, 1]),
            port: 3001,
            data_dir: dir.path().join("data"),
            dist_dir: dir.path().join("dist"),
            token: None,
        };

        let state = AppState::new(config).await.expect("state should be created");
        build_router(state)
    }

    /// Sends a `GET` request and returns the status and the JSON body.
    async fn get(app: &Router, uri: &str) -> (StatusCode, serde_json::Value) {
        let request = Request::builder()
            .uri(uri)
            .body(Body::empty())
            .expect("request should be valid");
        let response = app
            .clone()
            .oneshot(request)
            .await
            .expect("request should be answered");

        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should be readable");
        let body = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);

        (status, body)
    }

    #[tokio::test]
    async fn fs_list_route_returns_the_entries_of_a_directory() {
        let dir = sample_directory();
        let app = test_app(&dir).await;
        let path = encode(&dir.path().to_string_lossy());

        let (status, body) = get(&app, &format!("/api/fs/list?path={path}")).await;

        assert_eq!(status, StatusCode::OK);

        let entries = body["entries"]
            .as_array()
            .expect("entries should be an array");
        let names: Vec<String> = entries
            .iter()
            .map(|entry| entry["name"].as_str().unwrap_or_default().to_string())
            .collect();

        assert!(names.contains(&"zeta".to_string()));
        assert!(names.contains(&"Alpha.txt".to_string()));

        let last_directory = entries
            .iter()
            .rposition(|entry| entry["isDir"] == true)
            .unwrap_or(0);
        let first_file = entries
            .iter()
            .position(|entry| entry["isDir"] == false)
            .unwrap_or(entries.len());
        assert!(last_directory < first_file);
        assert!(body["parent"].is_string());
    }

    #[tokio::test]
    async fn fs_read_route_returns_the_content_of_a_file() {
        let dir = TempDir::new().expect("temporary directory");
        let file = dir.path().join("hello.txt");
        fs::write(&file, "hello world").expect("file should be written");
        let app = test_app(&dir).await;
        let path = encode(&file.to_string_lossy());

        let (status, body) = get(&app, &format!("/api/fs/read?path={path}")).await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["content"], "hello world");
        assert_eq!(body["binary"], false);
        assert_eq!(body["truncated"], false);
    }

    #[tokio::test]
    async fn fs_read_route_rejects_an_unknown_path() {
        let dir = TempDir::new().expect("temporary directory");
        let file = dir.path().join("missing.txt");
        let app = test_app(&dir).await;
        let path = encode(&file.to_string_lossy());

        let (status, _body) = get(&app, &format!("/api/fs/read?path={path}")).await;

        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn git_status_route_answers_false_outside_of_a_repository() {
        let dir = TempDir::new().expect("temporary directory");
        let app = test_app(&dir).await;
        let path = encode(&dir.path().to_string_lossy());

        let (status, body) = get(&app, &format!("/api/git/status?cwd={path}")).await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["isRepo"], false);
        assert!(body["branch"].is_null());
    }

    #[tokio::test]
    async fn system_info_route_answers_the_host_information() {
        let dir = TempDir::new().expect("temporary directory");
        let app = test_app(&dir).await;

        let (status, body) = get(&app, "/api/system/info").await;

        assert_eq!(status, StatusCode::OK);
        assert!(body["platform"].is_string());
        assert!(body["hostname"].is_string());
        assert!(body["listeningPorts"].is_array());
    }
}
