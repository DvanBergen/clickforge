use std::ffi::c_void;
use std::fs::{self, Permissions};
use std::io::{ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::ChildStderr;
use std::thread::{self, JoinHandle};

use rand::RngExt;

use crate::models::ScriptDocument;

const PRIVATE_DIR_PERMISSIONS_MODE: u32 = 0o700;
const PRIVATE_SOCKET_PERMISSIONS_MODE: u32 = 0o600;
const STDERR_READ_CHUNK_BYTES: usize = 1_024;
const LINUX_SOL_SOCKET: i32 = 1;
const LINUX_SO_PEERCRED: i32 = 17;

#[repr(C)]
struct LinuxUnixPeerCred {
    pid: i32,
    uid: u32,
    gid: u32,
}

unsafe extern "C" {
    fn geteuid() -> u32;
    fn getsockopt(
        socket_fd: i32,
        level: i32,
        option_name: i32,
        option_value: *mut c_void,
        option_len: *mut u32,
    ) -> i32;
}

/// RAII guard that removes the bound Unix domain socket file on every return path.
pub(super) struct SocketFileGuard {
    socket_path: PathBuf,
}

impl SocketFileGuard {
    pub(super) fn path(&self) -> &Path {
        &self.socket_path
    }
}

impl Drop for SocketFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.socket_path);
    }
}

/// Returns the effective Unix user identifier of the current ClickForge host process.
pub(super) fn current_effective_uid() -> u32 {
    // SAFETY: `geteuid` is thread-safe and has no preconditions.
    unsafe { geteuid() }
}

/// Creates a private `0700` IPC directory, binds a `0600` nonblocking Unix socket, and guards cleanup.
pub(super) fn bind_private_ipc_listener() -> Result<(UnixListener, SocketFileGuard), String> {
    let host_uid = current_effective_uid();
    let ipc_directory = ensure_private_ipc_directory(host_uid)?;
    let socket_path = build_unique_socket_path(&ipc_directory);

    let listener = UnixListener::bind(&socket_path).map_err(|bind_error| {
        format!(
            "Failed to bind IPC Unix socket '{}': {bind_error}",
            socket_path.display()
        )
    })?;
    let socket_guard = SocketFileGuard { socket_path };

    fs::set_permissions(
        socket_guard.path(),
        Permissions::from_mode(PRIVATE_SOCKET_PERMISSIONS_MODE),
    )
    .map_err(|perm_error| {
        format!(
            "Failed to lock down IPC socket permissions on '{}': {perm_error}",
            socket_guard.path().display()
        )
    })?;

    listener.set_nonblocking(true).map_err(|config_error| {
        format!("Failed to set nonblocking IPC listener: {config_error}")
    })?;

    Ok((listener, socket_guard))
}

/// Verifies via Linux `SO_PEERCRED` that the connected Unix socket peer matches our spawned child.
pub(super) fn verify_peer_credentials(
    stream: &UnixStream,
    expected_uid: u32,
    expected_pid: u32,
) -> Result<(), String> {
    let mut credentials = LinuxUnixPeerCred {
        pid: -1,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let expected_size_bytes = u32::try_from(std::mem::size_of::<LinuxUnixPeerCred>())
        .map_err(|_| "Invalid ucred struct size".to_string())?;
    let mut actual_size_bytes = expected_size_bytes;

    // SAFETY: `credentials` is valid writable memory of size `actual_size_bytes` for `SO_PEERCRED`.
    let status_code = unsafe {
        getsockopt(
            stream.as_raw_fd(),
            LINUX_SOL_SOCKET,
            LINUX_SO_PEERCRED,
            (&mut credentials as *mut LinuxUnixPeerCred).cast::<c_void>(),
            &mut actual_size_bytes,
        )
    };
    if status_code != 0 || actual_size_bytes != expected_size_bytes {
        return Err(format!(
            "Failed to query SO_PEERCRED on IPC socket: {}",
            std::io::Error::last_os_error()
        ));
    }

    let expected_pid_i32 = i32::try_from(expected_pid)
        .map_err(|_| "Spawned child PID out of i32 range".to_string())?;
    if credentials.uid != expected_uid || credentials.pid != expected_pid_i32 {
        return Err(format!(
            "Rejected unauthorized IPC peer (uid={}, pid={}; expected uid={expected_uid}, pid={expected_pid_i32})",
            credentials.uid, credentials.pid
        ));
    }
    Ok(())
}

/// Spawns a bounded reader thread that continuously drains `child.stderr` so the pipe never fills.
pub(super) fn spawn_stderr_drain_thread(
    stderr_pipe: Option<ChildStderr>,
    limit_bytes: usize,
) -> Option<JoinHandle<String>> {
    let mut pipe = stderr_pipe?;
    let handle = thread::spawn(move || {
        let mut captured_bytes = Vec::with_capacity(limit_bytes.min(STDERR_READ_CHUNK_BYTES));
        let mut read_buffer = [0_u8; STDERR_READ_CHUNK_BYTES];

        loop {
            match pipe.read(&mut read_buffer) {
                Ok(0) => break,
                Ok(bytes_read) => {
                    let remaining_capacity = limit_bytes.saturating_sub(captured_bytes.len());
                    if remaining_capacity > 0 {
                        let copy_len = bytes_read.min(remaining_capacity);
                        captured_bytes.extend_from_slice(&read_buffer[..copy_len]);
                    }
                }
                Err(read_error) if read_error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        String::from_utf8_lossy(&captured_bytes).trim().to_string()
    });
    Some(handle)
}

fn ensure_private_ipc_directory(host_uid: u32) -> Result<PathBuf, String> {
    let ipc_directory = resolve_private_ipc_directory(host_uid);
    fs::create_dir_all(&ipc_directory).map_err(|io_error| {
        format!(
            "Failed to create private IPC directory '{}': {io_error}",
            ipc_directory.display()
        )
    })?;

    let metadata = fs::symlink_metadata(&ipc_directory).map_err(|io_error| {
        format!(
            "Failed to inspect private IPC directory '{}': {io_error}",
            ipc_directory.display()
        )
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!(
            "Refusing to use non-directory or symlink IPC path '{}'",
            ipc_directory.display()
        ));
    }
    if metadata.uid() != host_uid {
        return Err(format!(
            "Refusing to use IPC directory '{}' owned by uid {} instead of {}",
            ipc_directory.display(),
            metadata.uid(),
            host_uid
        ));
    }

    fs::set_permissions(
        &ipc_directory,
        Permissions::from_mode(PRIVATE_DIR_PERMISSIONS_MODE),
    )
    .map_err(|perm_error| {
        format!(
            "Failed to set 0700 permissions on IPC directory '{}': {perm_error}",
            ipc_directory.display()
        )
    })?;
    Ok(ipc_directory)
}

fn resolve_private_ipc_directory(host_uid: u32) -> PathBuf {
    if let Some(runtime_directory) = dirs::runtime_dir() {
        return runtime_directory.join("clickforge-ipc");
    }
    std::env::temp_dir().join(format!("clickforge-ipc-{host_uid}"))
}

fn build_unique_socket_path(ipc_directory: &Path) -> PathBuf {
    let timestamp_ms = ScriptDocument::current_unix_timestamp_ms();
    let random_suffix: u32 = rand::rng().random();
    let process_id = std::process::id();
    ipc_directory.join(format!(
        "clickforge-ipc-{process_id}-{timestamp_ms}-{random_suffix:08x}.sock"
    ))
}
