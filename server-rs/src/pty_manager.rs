//! Thin wrapper around `portable-pty`.
//!
//! The wrapper owns three handles of a live pseudo terminal:
//!
//! * the *master* end, used to propagate window resizes,
//! * the *writer*, used to forward keystrokes into the shell,
//! * the *child* process, used to terminate the shell and to read its exit code.
//!
//! All blocking I/O happens on the blocking pool (`tokio::task::spawn_blocking`)
//! so the async runtime is never stalled.

use std::io::{Read, Write};
use std::sync::{Arc, Mutex, MutexGuard};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

use crate::error::AppError;

/// Default number of columns of a new terminal.
pub const DEFAULT_COLS: u16 = 80;
/// Default number of rows of a new terminal.
pub const DEFAULT_ROWS: u16 = 24;

/// A live pseudo terminal and the process running inside it.
#[derive(Clone)]
pub struct PtyHandle {
    master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Arc<Mutex<Box<dyn Child + Send + Sync>>>,
}

impl std::fmt::Debug for PtyHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PtyHandle").finish_non_exhaustive()
    }
}

impl PtyHandle {
    /// Writes user input into the terminal.
    pub fn write(&self, data: &[u8]) -> Result<(), AppError> {
        let mut writer = lock(&self.writer)?;
        writer.write_all(data)?;
        writer.flush()?;
        Ok(())
    }

    /// Propagates a new window size to the terminal.
    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), AppError> {
        let master = lock(&self.master)?;
        master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        Ok(())
    }

    /// Terminates the process running inside the terminal.
    pub fn kill(&self) -> Result<(), AppError> {
        let mut child = lock(&self.child)?;
        match child.kill() {
            Ok(()) => Ok(()),
            // The process is already gone - nothing to do.
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    /// Non blocking check whether the process already exited.
    ///
    /// Returns the exit code when the process terminated, `None` while it is
    /// still running.
    pub fn try_exit_code(&self) -> Option<i32> {
        let mut child = lock(&self.child).ok()?;
        match child.try_wait() {
            Ok(Some(status)) => Some(exit_code(&status)),
            Ok(None) => None,
            Err(err) => {
                tracing::debug!(error = %err, "unable to poll child process");
                None
            }
        }
    }
}

/// Spawns a new pseudo terminal running `command` inside `cwd`.
///
/// Returns the handle of the terminal and the readable end of the master, which
/// has to be drained by the caller to receive the output of the process.
pub fn spawn_pty(
    command: &str,
    cols: u16,
    rows: u16,
    cwd: &str,
) -> Result<(PtyHandle, Box<dyn Read + Send>), AppError> {
    let pty_system = native_pty_system();
    let pair = pty_system.openpty(PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    })?;

    let mut builder = CommandBuilder::new(default_shell());
    let trimmed = command.trim();
    if !trimmed.is_empty() {
        if cfg!(windows) {
            builder.arg("/c");
        } else {
            builder.arg("-c");
        }
        builder.arg(trimmed);
    }

    let workdir = if cwd.trim().is_empty() {
        default_working_directory()
    } else {
        cwd.to_string()
    };
    builder.cwd(workdir);

    let child = pair.slave.spawn_command(builder)?;
    drop(pair.slave);

    let writer = pair.master.take_writer()?;
    let reader = pair.master.try_clone_reader()?;

    Ok((
        PtyHandle {
            master: Arc::new(Mutex::new(pair.master)),
            writer: Arc::new(Mutex::new(writer)),
            child: Arc::new(Mutex::new(child)),
        },
        reader,
    ))
}

/// Shell used when no explicit command is configured.
fn default_shell() -> String {
    if cfg!(windows) {
        "cmd.exe".to_string()
    } else {
        "bash".to_string()
    }
}

/// Working directory used when none is configured.
fn default_working_directory() -> String {
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        return home.to_string_lossy().into_owned();
    }

    std::env::current_dir()
        .map(|dir| dir.to_string_lossy().into_owned())
        .unwrap_or_else(|_| ".".to_string())
}

/// Converts a `portable-pty` exit status into the numeric exit code used by
/// the WebSocket protocol.
pub fn exit_code(status: &portable_pty::ExitStatus) -> i32 {
    i32::try_from(status.exit_code()).unwrap_or(-1)
}

/// Locks a mutex, turning a poisoned lock into an application error.
fn lock<T>(mutex: &Mutex<T>) -> Result<MutexGuard<'_, T>, AppError> {
    mutex
        .lock()
        .map_err(|_| AppError::Internal("pty mutex poisoned".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_shell_matches_the_platform() {
        let shell = default_shell();

        if cfg!(windows) {
            assert_eq!(shell, "cmd.exe");
        } else {
            assert_eq!(shell, "bash");
        }
    }

    #[test]
    fn exit_code_is_converted_to_a_signed_integer() {
        let status = portable_pty::ExitStatus::with_exit_code(3);

        assert_eq!(exit_code(&status), 3);
    }

    #[test]
    fn spawning_a_terminal_produces_a_usable_handle() {
        let (handle, reader) =
            spawn_pty("", DEFAULT_COLS, DEFAULT_ROWS, "").expect("pty should spawn");

        handle
            .resize(DEFAULT_COLS, DEFAULT_ROWS)
            .expect("resize should succeed");

        assert!(handle.try_exit_code().is_none());
        drop(reader);
        handle.kill().expect("kill should succeed");
    }

    #[test]
    fn writing_to_a_terminal_does_not_fail() {
        let (handle, _reader) =
            spawn_pty("", DEFAULT_COLS, DEFAULT_ROWS, "").expect("pty should spawn");

        handle.write(b"echo foliochef\r\n").expect("write should succeed");
        handle.kill().expect("kill should succeed");
    }
}
