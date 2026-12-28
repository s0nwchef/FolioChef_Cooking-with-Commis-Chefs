//! Runtime configuration resolved from environment variables.
//!
//! | Variable         | Default            | Purpose                                   |
//! |------------------|--------------------|-------------------------------------------|
//! | `FOLIOCHEF_HOST` | `127.0.0.1`        | Bind address of the HTTP listener         |
//! | `PORT`           | `3001`             | Bind port of the HTTP listener            |
//! | `FOLIOCHEF_DATA` | `./data`           | Directory holding `tabs.json` + history    |
//! | `FOLIOCHEF_DIST` | `../client/dist`   | Static assets of the React client         |
//! | `FOLIOCHEF_TOKEN`| *(empty)*          | Optional bearer token protecting the API  |

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use anyhow::{Context, Result};

/// Default bind address: loopback only, so the server is not exposed by accident.
pub const DEFAULT_HOST: &str = "127.0.0.1";
/// Default HTTP port, identical to the legacy Node.js backend.
pub const DEFAULT_PORT: u16 = 3001;
/// Default directory for `tabs.json` and `history/<tabId>.json`.
pub const DEFAULT_DATA_DIR: &str = "./data";
/// Default directory of the built React client.
pub const DEFAULT_DIST_DIR: &str = "../client/dist";

/// Fully resolved server configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Address the HTTP listener binds to.
    pub host: IpAddr,
    /// Port the HTTP listener binds to.
    pub port: u16,
    /// Directory holding persisted tabs and terminal history.
    pub data_dir: PathBuf,
    /// Directory holding the built client assets (`index.html`, `assets/...`).
    pub dist_dir: PathBuf,
    /// Optional bearer token; `None` disables authentication entirely.
    pub token: Option<String>,
}

impl Config {
    /// Reads the configuration from the process environment.
    pub fn from_env() -> Result<Self> {
        Self::from_source(|key| std::env::var(key).ok())
    }

    /// Reads the configuration from an arbitrary key/value source.
    ///
    /// Kept separate from [`Config::from_env`] so the parsing rules can be unit
    /// tested without mutating the (process global) environment.
    pub fn from_source<F>(get: F) -> Result<Self>
    where
        F: Fn(&str) -> Option<String>,
    {
        let host_raw = non_empty(get("FOLIOCHEF_HOST")).unwrap_or_else(|| DEFAULT_HOST.to_string());
        let host: IpAddr = host_raw
            .trim()
            .parse()
            .with_context(|| format!("FOLIOCHEF_HOST is not a valid IP address: {host_raw}"))?;

        let port = match non_empty(get("PORT")) {
            Some(raw) => raw
                .trim()
                .parse::<u16>()
                .with_context(|| format!("PORT is not a valid TCP port: {raw}"))?,
            None => DEFAULT_PORT,
        };

        let data_dir = non_empty(get("FOLIOCHEF_DATA"))
            .map(PathBuf::from)
            .unwrap_or_else(default_data_dir);
        let dist_dir = non_empty(get("FOLIOCHEF_DIST"))
            .map(PathBuf::from)
            .unwrap_or_else(default_dist_dir);
        let token = non_empty(get("FOLIOCHEF_TOKEN"));

        Ok(Self {
            host,
            port,
            data_dir,
            dist_dir,
            token,
        })
    }

    /// Whether API requests have to carry a bearer token.
    pub fn requires_auth(&self) -> bool {
        self.token.is_some()
    }

    /// Socket address the HTTP listener should bind to.
    pub fn addr(&self) -> SocketAddr {
        SocketAddr::new(self.host, self.port)
    }
}

/// Returns the trimmed value of `raw`, or `None` when it is missing or blank.
fn non_empty(raw: Option<String>) -> Option<String> {
    raw.map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Best-effort location of the data directory.
///
/// The legacy Node backend stored its data next to the repository root, so we
/// prefer `<repo>/data` when the repository layout is detectable and fall back
/// to the documented `./data` default otherwise.
fn default_data_dir() -> PathBuf {
    let repo_data = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("data");
    match repo_data.parent() {
        Some(parent) if parent.exists() => repo_data,
        _ => PathBuf::from(DEFAULT_DATA_DIR),
    }
}

/// Best-effort location of the built client assets.
fn default_dist_dir() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo_dist = manifest.join("..").join("client").join("dist");
    if repo_dist.exists() {
        return repo_dist;
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("..").join("client").join("dist");
            if candidate.exists() {
                return candidate;
            }
        }
    }

    PathBuf::from(DEFAULT_DIST_DIR)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn source(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        move |key: &str| map.get(key).cloned()
    }

    #[test]
    fn defaults_are_applied_when_environment_is_empty() {
        let config = Config::from_source(source(&[])).expect("empty environment should be valid");

        assert_eq!(config.host, IpAddr::from([127, 0, 0, 1]));
        assert_eq!(config.port, DEFAULT_PORT);
        assert_eq!(config.token, None);
        assert!(!config.requires_auth());
    }

    #[test]
    fn environment_overrides_are_applied() {
        let config = Config::from_source(source(&[
            ("FOLIOCHEF_HOST", "0.0.0.0"),
            ("PORT", "8080"),
            ("FOLIOCHEF_DATA", "/tmp/foliochef"),
            ("FOLIOCHEF_DIST", "/tmp/dist"),
            ("FOLIOCHEF_TOKEN", "s3cret"),
        ]))
        .expect("valid environment should be accepted");

        assert_eq!(config.host, IpAddr::from([0, 0, 0, 0]));
        assert_eq!(config.port, 8080);
        assert_eq!(config.data_dir, PathBuf::from("/tmp/foliochef"));
        assert_eq!(config.dist_dir, PathBuf::from("/tmp/dist"));
        assert_eq!(config.token.as_deref(), Some("s3cret"));
        assert!(config.requires_auth());
    }

    #[test]
    fn blank_token_disables_authentication() {
        let config = Config::from_source(source(&[("FOLIOCHEF_TOKEN", "   ")]))
            .expect("blank token should be accepted");

        assert_eq!(config.token, None);
        assert!(!config.requires_auth());
    }

    #[test]
    fn invalid_port_is_rejected() {
        let result = Config::from_source(source(&[("PORT", "not-a-port")]));

        assert!(result.is_err());
    }

    #[test]
    fn invalid_host_is_rejected() {
        let result = Config::from_source(source(&[("FOLIOCHEF_HOST", "localhost")]));

        assert!(result.is_err());
    }
}
