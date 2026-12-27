use std::sync::atomic::Ordering;
use std::time::Duration;

use egui::ViewportCommand;

use crate::models::{CoordinatorCommand, ScriptExecutionPhase, TrayUiEvent};
use crate::ui::app::ClickForgeWorkbenchApp;
use crate::ui::recorder_modal::RecorderPhase;

const ACTIVE_REPAINT_INTERVAL_MS: u64 = 50;
const SELF_ACTIVE_REPAINT_INTERVAL_MS: u64 = 100;
const IDLE_REPAINT_INTERVAL_MS: u64 = 250;
const HIDDEN_REPAINT_INTERVAL_MS: u64 = 250;
const WAYLAND_DISPLAY_ENV_VAR: &str = "WAYLAND_DISPLAY";

impl ClickForgeWorkbenchApp {
    pub(super) fn handle_tray_events(&mut self, egui_context: &egui::Context) {
        while let Ok(tray_event) = self.tray_event_receiver.try_recv() {
            match tray_event {
                TrayUiEvent::ShowMainWindow => {
                    self.is_window_hidden_to_tray = false;
                    egui_context.send_viewport_cmd(ViewportCommand::Visible(true));
                    egui_context.send_viewport_cmd(ViewportCommand::Focus);
                }
                TrayUiEvent::ToggleMainWindow => {
                    if is_wayland_display_session() {
                        self.is_window_hidden_to_tray = false;
                        egui_context.send_viewport_cmd(ViewportCommand::Visible(true));
                        egui_context.send_viewport_cmd(ViewportCommand::Focus);
                        continue;
                    }
                    self.is_window_hidden_to_tray = !self.is_window_hidden_to_tray;
                    egui_context.send_viewport_cmd(ViewportCommand::Visible(
                        !self.is_window_hidden_to_tray,
                    ));
                    if !self.is_window_hidden_to_tray {
                        egui_context.send_viewport_cmd(ViewportCommand::Focus);
                    }
                }
                TrayUiEvent::EmergencyStopAll => {
                    let _ = self
                        .coordinator
                        .send_command(CoordinatorCommand::EmergencyStopAll {
                            reason: "Tray Emergency Stop".to_string(),
                        });
                }
                TrayUiEvent::DisableAllScripts => {
                    self.disable_all_scripts();
                }
                TrayUiEvent::QuitApplication => {
                    self.request_clean_quit(egui_context);
                }
            }
        }
    }

    pub(super) fn handle_close_request(&mut self, egui_context: &egui::Context) {
        let is_close_requested =
            egui_context.input(|input_state| input_state.viewport().close_requested());
        if !is_close_requested || self.should_allow_window_close {
            return;
        }
        if should_intercept_close_to_tray(
            is_wayland_display_session(),
            self.settings.minimize_to_tray_on_close,
            self.tray_handle.is_some(),
        ) {
            egui_context.send_viewport_cmd(ViewportCommand::CancelClose);
            egui_context.send_viewport_cmd(ViewportCommand::Visible(false));
            self.is_window_hidden_to_tray = true;
        }
    }

    pub(super) fn refresh_self_window_active_guard(&mut self, egui_context: &egui::Context) {
        let (is_minimized_or_occluded, has_keyboard_focus) = egui_context.input(|input_state| {
            let viewport_info = input_state.viewport();
            (
                viewport_info.minimized == Some(true) || viewport_info.occluded == Some(true),
                viewport_info.focused == Some(true),
            )
        });
        if self.is_window_hidden_to_tray || is_minimized_or_occluded {
            self.is_pointer_inside_window = false;
            self.self_window_active_flag.store(false, Ordering::Release);
            return;
        }
        let is_self_active = self.is_pointer_inside_window || has_keyboard_focus;
        self.self_window_active_flag
            .store(is_self_active, Ordering::Release);
    }

    pub(super) fn schedule_repaint_pacing(&self, egui_context: &egui::Context) {
        let has_active_execution = self.latest_snapshot.script_statuses.iter().any(|status| {
            matches!(
                status.phase,
                ScriptExecutionPhase::Running | ScriptExecutionPhase::Compiling
            )
        });
        let repaint_interval_ms = if self.is_window_hidden_to_tray {
            HIDDEN_REPAINT_INTERVAL_MS
        } else if has_active_execution
            || self.active_key_capture.is_some()
            || self.block_drag_state.active_drag.is_some()
            || self.screen_pick_state.is_active()
            || matches!(
                self.recorder_modal_state.phase,
                RecorderPhase::Recording | RecorderPhase::Countdown { .. }
            )
        {
            ACTIVE_REPAINT_INTERVAL_MS
        } else if self.self_window_active_flag.load(Ordering::Acquire) {
            SELF_ACTIVE_REPAINT_INTERVAL_MS
        } else {
            IDLE_REPAINT_INTERVAL_MS
        };
        egui_context.request_repaint_after(Duration::from_millis(repaint_interval_ms));
    }
}

/// Returns `true` when the active session runs on a Wayland display server.
pub(crate) fn is_wayland_display_session() -> bool {
    std::env::var_os(WAYLAND_DISPLAY_ENV_VAR).is_some_and(|display_name| !display_name.is_empty())
}

pub(super) fn should_intercept_close_to_tray(
    is_wayland_session: bool,
    minimize_to_tray_on_close: bool,
    has_system_tray: bool,
) -> bool {
    !is_wayland_session && minimize_to_tray_on_close && has_system_tray
}

#[cfg(test)]
mod tests {
    use super::should_intercept_close_to_tray;

    #[test]
    fn wayland_never_intercepts_window_close_even_when_minimize_setting_is_true() {
        assert!(!should_intercept_close_to_tray(true, true, true));
        assert!(!should_intercept_close_to_tray(true, false, true));
        assert!(!should_intercept_close_to_tray(true, true, false));
    }

    #[test]
    fn x11_intercepts_window_close_only_when_tray_and_setting_are_enabled() {
        assert!(should_intercept_close_to_tray(false, true, true));
        assert!(!should_intercept_close_to_tray(false, false, true));
        assert!(!should_intercept_close_to_tray(false, true, false));
    }
}
