mod compositor_queries;

use std::env;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use tracing::{debug, warn};

use crate::linux::niri_ipc::{
    self, NIRI_COMPOSITOR_NAME, NiriEventStream, NiriStreamEvent, NiriWorkspaceState,
};
use crate::linux::process_scanner;
use crate::models::target::{ActiveWindowSnapshot, RunningProcessEntry};

use compositor_queries::{
    HYPRLAND_COMPOSITOR_NAME, SWAY_COMPOSITOR_NAME, X11_COMPOSITOR_NAME, query_hyprland_windows,
    query_sway_windows, query_x11_active_window,
};

const FOCUS_EVENT_CHANNEL_CAPACITY: usize = 64;
pub(super) const MAX_TRACKED_WINDOWS: usize = 512;
const MAX_TRACKED_WORKSPACES: usize = 64;
const PROCESS_REFRESH_INTERVAL_MS: u64 = 2_000;
const NIRI_FOCUS_SYNC_INTERVAL_MS: u64 = 1_000;
const FALLBACK_POLL_INTERVAL_MS: u64 = 250;
const RECONNECT_BACKOFF_MS: u64 = 1_000;
const UNKNOWN_COMPOSITOR_NAME: &str = "unknown";

#[derive(Debug, Clone)]
enum CompositorBackend {
    Niri { socket_path: String },
    Hyprland { socket_path: PathBuf },
    Sway { socket_path: String },
    X11,
    Unknown,
}

impl CompositorBackend {
    fn compositor_name(&self) -> &'static str {
        match self {
            Self::Niri { .. } => NIRI_COMPOSITOR_NAME,
            Self::Hyprland { .. } => HYPRLAND_COMPOSITOR_NAME,
            Self::Sway { .. } => SWAY_COMPOSITOR_NAME,
            Self::X11 => X11_COMPOSITOR_NAME,
            Self::Unknown => UNKNOWN_COMPOSITOR_NAME,
        }
    }
}

#[derive(Debug, Default)]
struct WatcherSharedState {
    focused_window: Option<ActiveWindowSnapshot>,
    open_windows: Vec<ActiveWindowSnapshot>,
    workspaces: Vec<NiriWorkspaceState>,
    running_processes: Vec<RunningProcessEntry>,
}

/// Live Wayland/X11 window focus watcher and `/proc` process cache.
pub struct WindowWatcher {
    backend: CompositorBackend,
    shared_state: Arc<RwLock<WatcherSharedState>>,
    focus_event_sender: SyncSender<ActiveWindowSnapshot>,
    shutdown_flag: Arc<AtomicBool>,
}

impl WindowWatcher {
    /// Detects the active Linux compositor, loads initial snapshots, and starts the watcher thread.
    pub fn start(shutdown_flag: Arc<AtomicBool>) -> (Arc<Self>, Receiver<ActiveWindowSnapshot>) {
        let backend = detect_compositor_backend();
        let (focus_event_sender, focus_event_receiver) =
            mpsc::sync_channel(FOCUS_EVENT_CHANNEL_CAPACITY);
        let shared_state = Arc::new(RwLock::new(WatcherSharedState::default()));

        let watcher = Arc::new(Self {
            backend,
            shared_state,
            focus_event_sender,
            shutdown_flag,
        });

        watcher.refresh_now();
        let watcher_for_thread = Arc::clone(&watcher);
        let spawn_result = thread::Builder::new()
            .name("clickforge-window-watcher".to_string())
            .spawn(move || watcher_for_thread.run_watcher_loop());
        if let Err(spawn_error) = spawn_result {
            warn!("Failed to spawn window watcher thread: {spawn_error}");
        }

        (watcher, focus_event_receiver)
    }

    /// Returns the name of the detected compositor or windowing backend.
    pub fn compositor_name(&self) -> &str {
        self.backend.compositor_name()
    }

    /// Returns the latest focused desktop window snapshot, if any.
    pub fn snapshot_focused_window(&self) -> Option<ActiveWindowSnapshot> {
        let state_guard = self
            .shared_state
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state_guard.focused_window.clone()
    }

    /// Returns the latest list of open desktop windows reported by the compositor.
    pub fn snapshot_open_windows(&self) -> Vec<ActiveWindowSnapshot> {
        let state_guard = self
            .shared_state
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state_guard.open_windows.clone()
    }

    /// Returns the latest `/proc` snapshot of running Linux processes.
    pub fn snapshot_running_processes(&self) -> Vec<RunningProcessEntry> {
        let state_guard = self
            .shared_state
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state_guard.running_processes.clone()
    }

    /// Synchronously refreshes `/proc` processes and live compositor windows immediately.
    pub fn refresh_now(&self) {
        let running_processes = process_scanner::scan_running_processes();
        let (mut open_windows, mut focused_window) = query_windows_for_backend(&self.backend);

        enrich_windows_with_processes(&mut open_windows, &running_processes);
        if let Some(ref mut focused_snapshot) = focused_window {
            enrich_single_window_with_processes(focused_snapshot, &running_processes);
        }

        let focus_update = {
            let mut state_guard = self
                .shared_state
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let previous_focused = state_guard.focused_window.clone();
            state_guard.running_processes = running_processes;
            state_guard.open_windows = open_windows;
            state_guard.focused_window = focused_window.clone();
            compute_focus_change_notification(
                previous_focused.as_ref(),
                focused_window.as_ref(),
                self.compositor_name(),
            )
        };

        if let Some(changed_snapshot) = focus_update {
            self.emit_focus_snapshot(changed_snapshot);
        }
    }

    fn run_watcher_loop(&self) {
        match &self.backend {
            CompositorBackend::Niri { socket_path } => self.run_niri_event_loop(socket_path),
            _ => self.run_polling_loop(),
        }
    }

    fn run_niri_event_loop(&self, socket_path: &str) {
        let process_refresh_interval = Duration::from_millis(PROCESS_REFRESH_INTERVAL_MS);
        let focus_sync_interval = Duration::from_millis(NIRI_FOCUS_SYNC_INTERVAL_MS);
        let mut last_process_refresh = Instant::now();
        let mut last_focus_sync = Instant::now();

        while !self.shutdown_flag.load(Ordering::Acquire) {
            let mut event_stream = match NiriEventStream::connect(socket_path) {
                Ok(stream) => stream,
                Err(connect_error) => {
                    debug!("niri EventStream reconnect pending: {connect_error}");
                    self.sleep_interruptible_ms(RECONNECT_BACKOFF_MS);
                    continue;
                }
            };

            while !self.shutdown_flag.load(Ordering::Acquire) {
                if last_process_refresh.elapsed() >= process_refresh_interval {
                    self.refresh_processes_only();
                    last_process_refresh = Instant::now();
                }
                if last_focus_sync.elapsed() >= focus_sync_interval {
                    self.reconcile_niri_focused_window(socket_path);
                    last_focus_sync = Instant::now();
                }

                match event_stream.read_next_event() {
                    Ok(Some(stream_event)) => self.apply_niri_stream_event(stream_event),
                    Ok(None) => continue,
                    Err(stream_error) => {
                        debug!("niri EventStream interrupted: {stream_error}");
                        break;
                    }
                }
            }
        }
    }

    fn reconcile_niri_focused_window(&self, socket_path: &str) {
        let Ok(live_focused_window) = niri_ipc::query_focused_window(socket_path) else {
            return;
        };
        let live_window_id = live_focused_window
            .as_ref()
            .and_then(|window| window.window_id);
        let cached_window_id = self
            .snapshot_focused_window()
            .and_then(|window| window.window_id);
        if live_window_id == cached_window_id {
            return;
        }
        debug!(
            "niri focused window drifted (cached={cached_window_id:?}, live={live_window_id:?}); resyncing"
        );
        self.refresh_windows_only();
    }

    fn run_polling_loop(&self) {
        let process_refresh_interval = Duration::from_millis(PROCESS_REFRESH_INTERVAL_MS);
        let mut last_process_refresh = Instant::now();

        while !self.shutdown_flag.load(Ordering::Acquire) {
            self.sleep_interruptible_ms(FALLBACK_POLL_INTERVAL_MS);
            if self.shutdown_flag.load(Ordering::Acquire) {
                break;
            }

            let should_refresh_processes =
                last_process_refresh.elapsed() >= process_refresh_interval;
            if should_refresh_processes {
                self.refresh_now();
                last_process_refresh = Instant::now();
            } else {
                self.refresh_windows_only();
            }
        }
    }

    fn refresh_processes_only(&self) {
        let running_processes = process_scanner::scan_running_processes();
        let mut state_guard = self
            .shared_state
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state_guard.running_processes = running_processes;
    }

    fn refresh_windows_only(&self) {
        let (mut open_windows, mut focused_window) = query_windows_for_backend(&self.backend);
        let focus_update = {
            let mut state_guard = self
                .shared_state
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let processes_snapshot = state_guard.running_processes.clone();
            enrich_windows_with_processes(&mut open_windows, &processes_snapshot);
            if let Some(ref mut focused_snapshot) = focused_window {
                enrich_single_window_with_processes(focused_snapshot, &processes_snapshot);
            }
            let previous_focused = state_guard.focused_window.clone();
            state_guard.open_windows = open_windows;
            state_guard.focused_window = focused_window.clone();
            compute_focus_change_notification(
                previous_focused.as_ref(),
                focused_window.as_ref(),
                self.compositor_name(),
            )
        };

        if let Some(changed_snapshot) = focus_update {
            self.emit_focus_snapshot(changed_snapshot);
        }
    }

    fn apply_niri_stream_event(&self, stream_event: NiriStreamEvent) {
        if matches!(stream_event, NiriStreamEvent::Ignored) {
            return;
        }

        let (focus_update, needs_socket_resync) = {
            let mut state_guard = self
                .shared_state
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let previous_focused = state_guard.focused_window.clone();
            let needs_resync = apply_niri_event_to_state(&mut state_guard, stream_event);
            let change_notification = if needs_resync {
                None
            } else {
                compute_focus_change_notification(
                    previous_focused.as_ref(),
                    state_guard.focused_window.as_ref(),
                    NIRI_COMPOSITOR_NAME,
                )
            };
            (change_notification, needs_resync)
        };

        if needs_socket_resync {
            self.refresh_windows_only();
            return;
        }
        if let Some(changed_snapshot) = focus_update {
            self.emit_focus_snapshot(changed_snapshot);
        }
    }

    fn emit_focus_snapshot(&self, snapshot: ActiveWindowSnapshot) {
        let _ = self.focus_event_sender.try_send(snapshot);
    }

    fn sleep_interruptible_ms(&self, total_delay_ms: u64) {
        let slice_ms = 50u64;
        let mut remaining_ms = total_delay_ms;
        while remaining_ms > 0 && !self.shutdown_flag.load(Ordering::Acquire) {
            let sleep_step_ms = remaining_ms.min(slice_ms);
            thread::sleep(Duration::from_millis(sleep_step_ms));
            remaining_ms = remaining_ms.saturating_sub(sleep_step_ms);
        }
    }
}

fn apply_niri_event_to_state(
    state: &mut WatcherSharedState,
    stream_event: NiriStreamEvent,
) -> bool {
    match stream_event {
        NiriStreamEvent::WindowsChanged(mut windows) => {
            windows.truncate(MAX_TRACKED_WINDOWS);
            enrich_windows_with_processes(&mut windows, &state.running_processes);
            state.focused_window = windows.iter().find(|window| window.is_focused).cloned();
            state.open_windows = windows;
            false
        }
        NiriStreamEvent::WindowOpenedOrChanged(mut updated_window) => {
            enrich_single_window_with_processes(&mut updated_window, &state.running_processes);
            apply_window_opened_or_changed(state, updated_window);
            false
        }
        NiriStreamEvent::WindowClosed { window_id } => {
            state
                .open_windows
                .retain(|window| window.window_id != Some(window_id));
            for workspace in &mut state.workspaces {
                if workspace.active_window_id == Some(window_id) {
                    workspace.active_window_id = None;
                }
            }
            if state
                .focused_window
                .as_ref()
                .is_some_and(|focused| focused.window_id == Some(window_id))
            {
                state.focused_window = None;
            }
            false
        }
        NiriStreamEvent::WindowFocusChanged { focused_window_id } => {
            apply_focused_window_id(state, focused_window_id)
        }
        NiriStreamEvent::WorkspacesChanged(mut workspaces) => {
            workspaces.truncate(MAX_TRACKED_WORKSPACES);
            let focused_active_window_id = workspaces
                .iter()
                .find(|workspace| workspace.is_focused)
                .map(|workspace| workspace.active_window_id);
            state.workspaces = workspaces;
            if let Some(active_window_id) = focused_active_window_id {
                return apply_focused_window_id(state, active_window_id);
            }
            false
        }
        NiriStreamEvent::WorkspaceActivated {
            workspace_id,
            is_focused,
        } => apply_workspace_activated(state, workspace_id, is_focused),
        NiriStreamEvent::WorkspaceActiveWindowChanged {
            workspace_id,
            active_window_id,
        } => apply_workspace_active_window_changed(state, workspace_id, active_window_id),
        NiriStreamEvent::Ignored => false,
    }
}

fn apply_window_opened_or_changed(
    state: &mut WatcherSharedState,
    updated_window: ActiveWindowSnapshot,
) {
    if updated_window.is_focused {
        for existing_window in &mut state.open_windows {
            existing_window.is_focused = existing_window.window_id == updated_window.window_id;
        }
    }
    if let Some(existing) = state
        .open_windows
        .iter_mut()
        .find(|window| window.window_id == updated_window.window_id)
    {
        *existing = updated_window.clone();
    } else if state.open_windows.len() < MAX_TRACKED_WINDOWS {
        state.open_windows.push(updated_window.clone());
    }
    if updated_window.is_focused {
        state.focused_window = Some(updated_window);
    } else if state
        .focused_window
        .as_ref()
        .is_some_and(|focused| focused.window_id == updated_window.window_id)
    {
        state.focused_window = None;
    }
}

fn apply_workspace_activated(
    state: &mut WatcherSharedState,
    workspace_id: u64,
    is_focused: bool,
) -> bool {
    if !is_focused {
        return false;
    }
    let mut activated_window_id: Option<Option<u64>> = None;
    for workspace in &mut state.workspaces {
        let is_target_workspace = workspace.workspace_id == workspace_id;
        workspace.is_focused = is_target_workspace;
        if is_target_workspace {
            activated_window_id = Some(workspace.active_window_id);
        }
    }
    let Some(target_window_id) = activated_window_id else {
        return true;
    };
    apply_focused_window_id(state, target_window_id)
}

fn apply_workspace_active_window_changed(
    state: &mut WatcherSharedState,
    workspace_id: u64,
    active_window_id: Option<u64>,
) -> bool {
    let mut did_find_workspace = false;
    let mut is_focused_workspace = false;
    for workspace in &mut state.workspaces {
        if workspace.workspace_id == workspace_id {
            workspace.active_window_id = active_window_id;
            is_focused_workspace = workspace.is_focused;
            did_find_workspace = true;
            break;
        }
    }
    if !did_find_workspace {
        return true;
    }
    if is_focused_workspace {
        return apply_focused_window_id(state, active_window_id);
    }
    false
}

fn apply_focused_window_id(state: &mut WatcherSharedState, target_window_id: Option<u64>) -> bool {
    let Some(expected_window_id) = target_window_id else {
        for window in &mut state.open_windows {
            window.is_focused = false;
        }
        state.focused_window = None;
        return false;
    };

    let has_matching_window = state
        .open_windows
        .iter()
        .any(|window| window.window_id == Some(expected_window_id));
    if !has_matching_window {
        return true;
    }

    let mut matched_window = None;
    for window in &mut state.open_windows {
        let is_now_focused = window.window_id == Some(expected_window_id);
        window.is_focused = is_now_focused;
        if is_now_focused {
            matched_window = Some(window.clone());
        }
    }
    state.focused_window = matched_window;
    false
}

fn compute_focus_change_notification(
    previous_focused: Option<&ActiveWindowSnapshot>,
    current_focused: Option<&ActiveWindowSnapshot>,
    compositor_name: &str,
) -> Option<ActiveWindowSnapshot> {
    if previous_focused == current_focused {
        return None;
    }
    if let Some(active_snapshot) = current_focused {
        return Some(active_snapshot.clone());
    }
    Some(ActiveWindowSnapshot {
        window_id: None,
        title: String::new(),
        app_id: String::new(),
        pid: None,
        is_focused: false,
        compositor_name: compositor_name.to_string(),
    })
}

fn enrich_windows_with_processes(
    windows: &mut [ActiveWindowSnapshot],
    running_processes: &[RunningProcessEntry],
) {
    for window in windows {
        enrich_single_window_with_processes(window, running_processes);
    }
}

fn enrich_single_window_with_processes(
    window: &mut ActiveWindowSnapshot,
    running_processes: &[RunningProcessEntry],
) {
    if !window.app_id.trim().is_empty() {
        return;
    }
    let Some(window_pid) = window.pid else {
        return;
    };
    let Some(direct_process) = running_processes
        .iter()
        .find(|entry| entry.pid == window_pid && !entry.is_xwayland_proxy())
    else {
        return;
    };
    if let Some(steam_app_id) = &direct_process.steam_app_id {
        window.app_id = format!("steam_app_{steam_app_id}");
    } else if !direct_process.executable_name.trim().is_empty() {
        window.app_id = direct_process.executable_name.clone();
    }
}

fn detect_compositor_backend() -> CompositorBackend {
    if let Some(socket_path) = niri_ipc::detect_niri_socket_path() {
        return CompositorBackend::Niri { socket_path };
    }
    if let Some(socket_path) = detect_hyprland_socket_path() {
        return CompositorBackend::Hyprland { socket_path };
    }
    if let Ok(sway_socket) = env::var("SWAYSOCK")
        && !sway_socket.trim().is_empty()
    {
        return CompositorBackend::Sway {
            socket_path: sway_socket.trim().to_string(),
        };
    }
    let is_x11_session = env::var("XDG_SESSION_TYPE")
        .map(|session_type| session_type.eq_ignore_ascii_case("x11"))
        .unwrap_or(false);
    let has_display = env::var("DISPLAY")
        .map(|display| !display.trim().is_empty())
        .unwrap_or(false);
    if is_x11_session || (has_display && env::var("WAYLAND_DISPLAY").is_err()) {
        return CompositorBackend::X11;
    }
    CompositorBackend::Unknown
}

fn detect_hyprland_socket_path() -> Option<PathBuf> {
    let instance_signature = env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let trimmed_signature = instance_signature.trim();
    if trimmed_signature.is_empty() {
        return None;
    }
    if let Ok(runtime_directory) = env::var("XDG_RUNTIME_DIR") {
        let runtime_socket = PathBuf::from(runtime_directory)
            .join("hypr")
            .join(trimmed_signature)
            .join(".socket.sock");
        if runtime_socket.exists() {
            return Some(runtime_socket);
        }
    }
    let fallback_socket = PathBuf::from("/tmp/hypr")
        .join(trimmed_signature)
        .join(".socket.sock");
    Some(fallback_socket)
}

fn query_windows_for_backend(
    backend: &CompositorBackend,
) -> (Vec<ActiveWindowSnapshot>, Option<ActiveWindowSnapshot>) {
    match backend {
        CompositorBackend::Niri { socket_path } => query_niri_windows(socket_path),
        CompositorBackend::Hyprland { socket_path } => query_hyprland_windows(socket_path),
        CompositorBackend::Sway { socket_path } => query_sway_windows(socket_path),
        CompositorBackend::X11 => query_x11_active_window(),
        CompositorBackend::Unknown => (Vec::new(), None),
    }
}

fn query_niri_windows(
    socket_path: &str,
) -> (Vec<ActiveWindowSnapshot>, Option<ActiveWindowSnapshot>) {
    let mut open_windows = niri_ipc::query_open_windows(socket_path).unwrap_or_default();
    open_windows.truncate(MAX_TRACKED_WINDOWS);
    let focused_window = niri_ipc::query_focused_window(socket_path)
        .ok()
        .flatten()
        .or_else(|| {
            open_windows
                .iter()
                .find(|window| window.is_focused)
                .cloned()
        });
    (open_windows, focused_window)
}

#[cfg(test)]
mod tests;
