use super::*;

fn build_window_snapshot(
    window_id: u64,
    title: &str,
    app_id: &str,
    is_focused: bool,
) -> ActiveWindowSnapshot {
    ActiveWindowSnapshot {
        window_id: Some(window_id),
        title: title.to_string(),
        app_id: app_id.to_string(),
        pid: Some(1000),
        is_focused,
        compositor_name: NIRI_COMPOSITOR_NAME.to_string(),
    }
}

#[test]
fn workspace_activated_switches_focused_window_across_dual_monitors() {
    let mut watcher_state = WatcherSharedState::default();
    let game_window = build_window_snapshot(11, "Here Comes the Horde", "steam_app_5066010", true);
    let clickforge_window = build_window_snapshot(16, "ClickForge", "clickforge", false);

    assert!(!apply_niri_event_to_state(
        &mut watcher_state,
        NiriStreamEvent::WindowsChanged(vec![game_window, clickforge_window]),
    ));
    assert!(!apply_niri_event_to_state(
        &mut watcher_state,
        NiriStreamEvent::WorkspacesChanged(vec![
            NiriWorkspaceState {
                workspace_id: 1,
                is_focused: false,
                active_window_id: Some(16),
            },
            NiriWorkspaceState {
                workspace_id: 2,
                is_focused: true,
                active_window_id: Some(11),
            },
        ]),
    ));
    assert_eq!(
        watcher_state
            .focused_window
            .as_ref()
            .and_then(|window| window.window_id),
        Some(11)
    );

    let needs_resync = apply_niri_event_to_state(
        &mut watcher_state,
        NiriStreamEvent::WorkspaceActivated {
            workspace_id: 1,
            is_focused: true,
        },
    );
    assert!(!needs_resync);
    assert_eq!(
        watcher_state
            .focused_window
            .as_ref()
            .and_then(|window| window.window_id),
        Some(16)
    );
    assert_eq!(
        watcher_state
            .focused_window
            .as_ref()
            .map(|window| window.title.as_str()),
        Some("ClickForge")
    );

    // Unfocused workspace activation on another monitor must not change keyboard focus.
    assert!(!apply_niri_event_to_state(
        &mut watcher_state,
        NiriStreamEvent::WorkspaceActivated {
            workspace_id: 2,
            is_focused: false,
        },
    ));
    assert_eq!(
        watcher_state
            .focused_window
            .as_ref()
            .and_then(|window| window.window_id),
        Some(16)
    );

    // Unknown window ID in WindowFocusChanged requests a socket resync without clearing focus.
    assert!(apply_niri_event_to_state(
        &mut watcher_state,
        NiriStreamEvent::WindowFocusChanged {
            focused_window_id: Some(999),
        },
    ));
    assert_eq!(
        watcher_state
            .focused_window
            .as_ref()
            .and_then(|window| window.window_id),
        Some(16)
    );

    // Clearing the focused workspace's active window clears global focus cleanly.
    assert!(!apply_niri_event_to_state(
        &mut watcher_state,
        NiriStreamEvent::WorkspaceActiveWindowChanged {
            workspace_id: 1,
            active_window_id: None,
        },
    ));
    assert_eq!(watcher_state.focused_window, None);
}

#[test]
fn window_focus_changed_before_workspace_activated_preserves_other_monitor_active_window() {
    let mut watcher_state = WatcherSharedState::default();
    let game_window = build_window_snapshot(11, "Here Comes the Horde", "steam_app_5066010", true);
    let clickforge_window = build_window_snapshot(16, "ClickForge", "clickforge", false);

    assert!(!apply_niri_event_to_state(
        &mut watcher_state,
        NiriStreamEvent::WindowsChanged(vec![game_window, clickforge_window]),
    ));
    assert!(!apply_niri_event_to_state(
        &mut watcher_state,
        NiriStreamEvent::WorkspacesChanged(vec![
            NiriWorkspaceState {
                workspace_id: 1,
                is_focused: false,
                active_window_id: Some(16),
            },
            NiriWorkspaceState {
                workspace_id: 2,
                is_focused: true,
                active_window_id: Some(11),
            },
        ]),
    ));

    // WindowFocusChanged for DP-1 arrives before WorkspaceActivated for DP-1.
    assert!(!apply_niri_event_to_state(
        &mut watcher_state,
        NiriStreamEvent::WindowFocusChanged {
            focused_window_id: Some(16),
        },
    ));
    assert!(!apply_niri_event_to_state(
        &mut watcher_state,
        NiriStreamEvent::WorkspaceActivated {
            workspace_id: 1,
            is_focused: true,
        },
    ));
    assert_eq!(
        watcher_state
            .focused_window
            .as_ref()
            .and_then(|window| window.window_id),
        Some(16)
    );

    // Switching back to DP-2 must restore focus to window 11 (Here Comes the Horde).
    assert!(!apply_niri_event_to_state(
        &mut watcher_state,
        NiriStreamEvent::WorkspaceActivated {
            workspace_id: 2,
            is_focused: true,
        },
    ));
    assert_eq!(
        watcher_state
            .focused_window
            .as_ref()
            .and_then(|window| window.window_id),
        Some(11)
    );
}
