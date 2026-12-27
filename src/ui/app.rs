mod empty_state;
mod self_window_guard;
mod toasts;
mod window_lifecycle;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use clickforge_sdk::KeyCode;
use egui::{CentralPanel, Event, Panel, Ui, ViewportCommand};
use tracing::warn;

use crate::engine::CoordinatorHandle;
use crate::linux::{InputRecorder, WindowWatcher};
use crate::models::{
    AppTheme, CompileResultSnapshot, CoordinatorSnapshot, CustomBlockDefinition, RecordedClip,
    ScriptDocument, ScriptExecutionPhase, ScriptMode, TrayUiEvent,
    inspect_script_validation_with_libraries,
};
use crate::storage::{
    AppSettings, CustomBlockRepository, RecordingRepository, ScriptRepository, SettingsStore,
};
use crate::tray::SystemTrayHandle;
use crate::ui::active_dashboard::{
    ActiveDashboardViewModel, render_active_dashboard, render_uinput_offline_banner,
};
use crate::ui::app_actions::VisualProgramHistory;
use crate::ui::block_canvas::{BlockCanvasAction, render_block_canvas};
use crate::ui::block_palette::{
    BlockDragState, PALETTE_DEFAULT_WIDTH_PX, PALETTE_MAX_WIDTH_PX, PALETTE_MIN_WIDTH_PX,
    render_block_palette,
};
use crate::ui::blueprints_modal::{
    BlueprintsModalState, BlueprintsModalTab, render_blueprints_modal,
};
use crate::ui::custom_block_modal::{CustomBlockModalState, render_custom_block_modal};
use crate::ui::recorder_modal::{RecorderModalState, render_recorder_modal};
use crate::ui::rust_editor_panel::render_rust_editor_panel;
use crate::ui::screen_pick_overlay::ScreenPickState;
use crate::ui::script_settings_bar::{
    KeyCaptureTarget, ScriptSettingsBarState, render_script_settings_bar,
};
use crate::ui::sidebar::{
    NewScriptModalState, SIDEBAR_DEFAULT_WIDTH_PX, SIDEBAR_MAX_WIDTH_PX, SIDEBAR_MIN_WIDTH_PX,
    SidebarViewModel, render_new_script_modal, render_sidebar,
};
use crate::ui::target_picker_modal::{TargetPickerState, render_target_picker_modal};
use crate::ui::telemetry_drawer::{GaussianHistogramCache, render_telemetry_drawer};
use crate::ui::theme::{
    active_theme, build_panel_frame, map_egui_key_to_sdk_key, palette, switch_egui_theme,
};

use empty_state::{EmptyWorkbenchAction, render_empty_workbench_center};
use self_window_guard::evaluate_self_window_guard_from_raw_input;
pub(crate) use toasts::{
    DeletedCustomBlockUndoEntry, DeletedScriptUndoEntry, PendingRustExportConfirm, StatusToast,
};
pub(crate) use window_lifecycle::is_wayland_display_session;

const KEY_CAPTURE_SHORTCUT_COOLDOWN_MS: u64 = 150;

/// Startup dependency bundle passed from `main.rs` into `ClickForgeWorkbenchApp`.
pub struct WorkbenchLaunchBundle {
    pub scripts: Vec<ScriptDocument>,
    pub custom_blocks: Vec<CustomBlockDefinition>,
    pub recordings: Vec<RecordedClip>,
    pub repository: ScriptRepository,
    pub custom_block_repository: CustomBlockRepository,
    pub recording_repository: RecordingRepository,
    pub settings_store: SettingsStore,
    pub settings: AppSettings,
    pub coordinator: CoordinatorHandle,
    pub window_watcher: Arc<WindowWatcher>,
    pub input_recorder: Arc<InputRecorder>,
    pub tray_handle: Option<Arc<SystemTrayHandle>>,
    pub tray_event_receiver: Receiver<TrayUiEvent>,
    pub shutdown_flag: Arc<AtomicBool>,
    pub self_window_active_flag: Arc<AtomicBool>,
}

/// Top-level workspace tab switching between the live control center and script editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkbenchTab {
    #[default]
    Active,
    Editor,
}

/// Top-level native `eframe` application hosting the ClickForge Desktop Workbench.
pub struct ClickForgeWorkbenchApp {
    pub(crate) active_tab: WorkbenchTab,
    pub(crate) scripts: Vec<ScriptDocument>,
    pub(crate) last_synced_scripts_by_id: HashMap<String, ScriptDocument>,
    pub(crate) custom_blocks: Vec<CustomBlockDefinition>,
    pub(crate) recordings: Vec<RecordedClip>,
    pub(crate) selected_script_id: Option<String>,
    pub(crate) dirty_script_ids: HashSet<String>,
    pub(crate) repository: ScriptRepository,
    pub(crate) custom_block_repository: CustomBlockRepository,
    pub(crate) recording_repository: RecordingRepository,
    pub(crate) settings_store: SettingsStore,
    pub(crate) settings: AppSettings,
    pub(crate) coordinator: CoordinatorHandle,
    pub(crate) window_watcher: Arc<WindowWatcher>,
    pub(crate) input_recorder: Arc<InputRecorder>,
    pub(super) tray_handle: Option<Arc<SystemTrayHandle>>,
    pub(super) tray_event_receiver: Receiver<TrayUiEvent>,
    shutdown_flag: Arc<AtomicBool>,
    pub(super) self_window_active_flag: Arc<AtomicBool>,
    pub(super) latest_snapshot: CoordinatorSnapshot,
    pub(crate) active_key_capture: Option<KeyCaptureTarget>,
    pub(crate) key_capture_cooldown_until: Option<Instant>,
    pub(crate) target_picker_state: TargetPickerState,
    pub(crate) new_script_modal_state: NewScriptModalState,
    pub(crate) custom_block_modal_state: CustomBlockModalState,
    pub(crate) blueprints_modal_state: BlueprintsModalState,
    pub(crate) recorder_modal_state: RecorderModalState,
    pub(crate) screen_pick_state: ScreenPickState,
    pub(crate) block_drag_state: BlockDragState,
    histogram_cache: GaussianHistogramCache,
    pub(crate) visual_history_by_script_id: HashMap<String, VisualProgramHistory>,
    pub(crate) last_exported_rust_by_script_id: HashMap<String, String>,
    pub(crate) pending_rust_export_confirm: Option<PendingRustExportConfirm>,
    pub(crate) status_toast: Option<StatusToast>,
    /// Theme requested by the sidebar toggle or `Ctrl+Shift+T`, applied before the next sidebar paint.
    pub(crate) pending_theme: Option<AppTheme>,
    pub(crate) last_deleted_script: Option<DeletedScriptUndoEntry>,
    pub(crate) last_deleted_custom_block: Option<DeletedCustomBlockUndoEntry>,
    pub(super) is_pointer_inside_window: bool,
    pub(super) is_window_hidden_to_tray: bool,
    pub(super) should_allow_window_close: bool,
    did_apply_initial_visibility: bool,
}

impl ClickForgeWorkbenchApp {
    /// Constructs the workbench app state from initialized runtime handles and persisted scripts.
    pub fn new(bundle: WorkbenchLaunchBundle) -> Self {
        let initial_selected_id = resolve_initial_selected_script_id(
            &bundle.scripts,
            bundle.settings.last_selected_script_id.as_deref(),
        );
        let last_synced_scripts_by_id: HashMap<String, ScriptDocument> = bundle
            .scripts
            .iter()
            .map(|script| (script.id.clone(), script.clone()))
            .collect();
        let initial_snapshot = bundle.coordinator.snapshot();

        Self {
            active_tab: WorkbenchTab::Active,
            scripts: bundle.scripts,
            last_synced_scripts_by_id,
            custom_blocks: bundle.custom_blocks,
            recordings: bundle.recordings,
            selected_script_id: initial_selected_id,
            dirty_script_ids: HashSet::new(),
            repository: bundle.repository,
            custom_block_repository: bundle.custom_block_repository,
            recording_repository: bundle.recording_repository,
            settings_store: bundle.settings_store,
            settings: bundle.settings,
            coordinator: bundle.coordinator,
            window_watcher: bundle.window_watcher,
            input_recorder: bundle.input_recorder,
            tray_handle: bundle.tray_handle,
            tray_event_receiver: bundle.tray_event_receiver,
            shutdown_flag: bundle.shutdown_flag,
            self_window_active_flag: bundle.self_window_active_flag,
            latest_snapshot: initial_snapshot,
            active_key_capture: None,
            key_capture_cooldown_until: None,
            target_picker_state: TargetPickerState::default(),
            new_script_modal_state: NewScriptModalState::default(),
            custom_block_modal_state: CustomBlockModalState::default(),
            blueprints_modal_state: BlueprintsModalState::default(),
            recorder_modal_state: RecorderModalState::default(),
            screen_pick_state: ScreenPickState::default(),
            block_drag_state: BlockDragState::default(),
            histogram_cache: GaussianHistogramCache::default(),
            visual_history_by_script_id: HashMap::new(),
            last_exported_rust_by_script_id: HashMap::new(),
            pending_rust_export_confirm: None,
            status_toast: None,
            pending_theme: None,
            last_deleted_script: None,
            last_deleted_custom_block: None,
            is_pointer_inside_window: false,
            is_window_hidden_to_tray: false,
            should_allow_window_close: false,
            did_apply_initial_visibility: false,
        }
    }

    pub(crate) fn active_script_index(&self) -> Option<usize> {
        let selected_id = self.selected_script_id.as_deref()?;
        self.scripts
            .iter()
            .position(|script| script.id == selected_id)
    }

    pub(crate) fn has_any_open_modal(&self) -> bool {
        self.target_picker_state.is_open
            || self.new_script_modal_state.is_open
            || self.custom_block_modal_state.is_open
            || self.blueprints_modal_state.is_open
            || self.recorder_modal_state.is_open
            || self.screen_pick_state.is_active()
    }

    pub(crate) fn cancel_active_key_capture(&mut self) {
        if self.active_key_capture.take().is_some() {
            self.coordinator.cancel_key_capture();
        }
    }

    pub(crate) fn mark_script_dirty(&mut self, script_id: &str) {
        self.dirty_script_ids.insert(script_id.to_string());
    }

    pub(crate) fn persist_settings_quietly(&self) {
        let mut settings_snapshot = self.settings.clone();
        settings_snapshot.last_selected_script_id = self.selected_script_id.clone();
        if let Err(save_error) = self.settings_store.save(&settings_snapshot) {
            warn!("Failed to persist settings.json: {save_error}");
        }
    }

    pub(crate) fn request_clean_quit(&mut self, egui_context: &egui::Context) {
        self.should_allow_window_close = true;
        self.shutdown_flag.store(true, Ordering::SeqCst);
        if self.is_window_hidden_to_tray {
            self.is_window_hidden_to_tray = false;
            egui_context.send_viewport_cmd(ViewportCommand::Visible(true));
        }
        egui_context.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Applies a queued theme switch before any panel paints, so every frame uses one palette.
    fn apply_pending_theme(&mut self, ui: &mut Ui) {
        let Some(next_theme) = self.pending_theme.take() else {
            return;
        };
        if next_theme == active_theme() && self.settings.theme == next_theme {
            return;
        }
        let egui_context = ui.ctx().clone();
        switch_egui_theme(&egui_context, next_theme);
        ui.set_style(egui_context.global_style());
        self.settings.theme = next_theme;
        if let Some(tray_handle) = &self.tray_handle {
            tray_handle.update_theme(next_theme);
        }
        self.persist_settings_quietly();
        egui_context.request_repaint();
    }

    fn is_export_confirm_pending_for(&self, script_id: &str) -> bool {
        self.pending_rust_export_confirm
            .as_ref()
            .is_some_and(|pending| {
                pending.script_id == script_id && Instant::now() < pending.expires_at
            })
    }

    fn process_active_key_capture(&mut self, egui_context: &egui::Context) -> bool {
        let Some(capture_target) = self.active_key_capture else {
            return false;
        };
        let captured_from_evdev = self.coordinator.take_captured_key_code();
        let captured_from_egui = detect_egui_key_press(egui_context);
        let Some(captured_key) = captured_from_evdev.or(captured_from_egui) else {
            return false;
        };

        self.active_key_capture = None;
        self.coordinator.cancel_key_capture();
        self.key_capture_cooldown_until =
            Some(Instant::now() + Duration::from_millis(KEY_CAPTURE_SHORTCUT_COOLDOWN_MS));

        if captured_key == KeyCode::Escape {
            self.show_toast("Key capture cancelled.", false);
            return true;
        }

        let Some(active_index) = self.active_script_index() else {
            return true;
        };
        let script = &mut self.scripts[active_index];
        let script_id = script.id.clone();
        let toast_message = match capture_target {
            KeyCaptureTarget::KillSwitch => {
                script.kill_switch_key = Some(captured_key);
                format!(
                    "Hard Kill-Switch bound to {}.",
                    captured_key.display_label()
                )
            }
            KeyCaptureTarget::ArmToggle => {
                script.arm_toggle_key = Some(captured_key);
                format!("Arm Toggle bound to {}.", captured_key.display_label())
            }
        };
        self.sync_dirty_flag_against_last_synced(&script_id);
        self.show_toast(toast_message, false);
        true
    }

    fn latest_compile_result_for_script(&self, script_id: &str) -> Option<CompileResultSnapshot> {
        if let Some(specific_result) = self.coordinator.last_compile_result(script_id) {
            return Some(specific_result);
        }
        self.latest_snapshot
            .last_compile_result
            .as_ref()
            .filter(|result| result.script_id == script_id)
            .cloned()
    }

    fn render_active_workspace(&mut self, ui: &mut Ui) {
        let mut dashboard_actions = Vec::new();
        CentralPanel::default()
            .frame(build_panel_frame(palette().bg_canvas, 12, 10))
            .show(ui, |ui| {
                let dashboard_view = ActiveDashboardViewModel {
                    scripts: &self.scripts,
                    last_synced_scripts_by_id: &self.last_synced_scripts_by_id,
                    custom_blocks: &self.custom_blocks,
                    recordings: &self.recordings,
                    selected_script_id: self.selected_script_id.as_deref(),
                    dirty_script_ids: &self.dirty_script_ids,
                    snapshot: &self.latest_snapshot,
                };
                render_active_dashboard(ui, &dashboard_view, &mut dashboard_actions);
            });
        self.apply_active_dashboard_actions(dashboard_actions);
    }

    fn render_editor_workspace(&mut self, ui: &mut Ui, egui_context: &egui::Context) {
        let mut settings_bar_actions = Vec::new();
        let active_index = self.active_script_index();
        let active_script_id = active_index.map(|index| self.scripts[index].id.clone());
        let is_active_dirty = active_script_id
            .as_deref()
            .is_some_and(|script_id| self.dirty_script_ids.contains(script_id));
        let is_export_confirm_pending = active_script_id
            .as_deref()
            .is_some_and(|script_id| self.is_export_confirm_pending_for(script_id));
        let last_synced_script = active_script_id
            .as_deref()
            .and_then(|script_id| self.last_synced_scripts_by_id.get(script_id));

        Panel::top("script_settings_top_bar")
            .resizable(false)
            .frame(build_panel_frame(palette().surface_panel, 14, 10))
            .show(ui, |ui| {
                let active_script_mut = active_index.map(|index| &mut self.scripts[index]);
                let bar_state = ScriptSettingsBarState {
                    custom_blocks: &self.custom_blocks,
                    recordings: &self.recordings,
                    last_synced_script,
                    is_dirty: is_active_dirty,
                    is_export_confirm_pending,
                    active_key_capture: self.active_key_capture,
                    snapshot: &self.latest_snapshot,
                };
                render_script_settings_bar(
                    ui,
                    active_script_mut,
                    &bar_state,
                    &mut settings_bar_actions,
                );
            });
        self.apply_settings_bar_actions(settings_bar_actions);

        let active_index_after_chrome = self.active_script_index();
        let active_mode = active_index_after_chrome.map(|index| self.scripts[index].mode);

        if active_mode == Some(ScriptMode::VisualBlocks) {
            let mut palette_actions = Vec::new();
            Panel::left("block_palette_panel")
                .resizable(true)
                .default_size(PALETTE_DEFAULT_WIDTH_PX)
                .min_size(PALETTE_MIN_WIDTH_PX)
                .max_size(PALETTE_MAX_WIDTH_PX)
                .frame(build_panel_frame(palette().surface_panel, 10, 10))
                .show(ui, |ui| {
                    render_block_palette(
                        ui,
                        &self.custom_blocks,
                        &mut self.block_drag_state,
                        &mut palette_actions,
                    );
                });
            self.apply_palette_actions(palette_actions);
        }

        let mut canvas_actions = Vec::new();
        let mut rust_editor_actions = Vec::new();
        let mut empty_center_action = None;
        let active_compile_result = active_index_after_chrome
            .and_then(|index| self.latest_compile_result_for_script(&self.scripts[index].id));
        let pre_canvas_snapshot = active_index_after_chrome.and_then(|index| {
            (self.scripts[index].mode == ScriptMode::VisualBlocks).then(|| {
                (
                    self.scripts[index].id.clone(),
                    self.scripts[index].visual_program.clone(),
                )
            })
        });

        CentralPanel::default()
            .frame(build_panel_frame(palette().bg_canvas, 12, 10))
            .show(ui, |ui| {
                let Some(script_index) = active_index_after_chrome else {
                    empty_center_action = render_empty_workbench_center(ui);
                    return;
                };
                let script_id = self.scripts[script_index].id.clone();
                let runtime_status = self.latest_snapshot.status_for_script(&script_id);
                let active_block_id = runtime_status.and_then(|status| status.active_block_id);
                let runtime_phase = runtime_status
                    .map(|status| status.phase)
                    .unwrap_or(ScriptExecutionPhase::Disabled);
                let validation_report = inspect_script_validation_with_libraries(
                    &self.scripts[script_index],
                    &self.custom_blocks,
                    &self.recordings,
                );

                match self.scripts[script_index].mode {
                    ScriptMode::VisualBlocks => render_block_canvas(
                        ui,
                        &mut self.scripts[script_index],
                        active_block_id,
                        &validation_report,
                        &self.custom_blocks,
                        &self.recordings,
                        &mut self.block_drag_state,
                        &mut canvas_actions,
                    ),
                    ScriptMode::AdvancedRust => render_rust_editor_panel(
                        ui,
                        &mut self.scripts[script_index],
                        &validation_report,
                        runtime_phase,
                        active_compile_result.as_ref(),
                        &mut rust_editor_actions,
                    ),
                }
            });

        match empty_center_action {
            Some(EmptyWorkbenchAction::OpenNewScriptModal) => self.open_new_script_modal(),
            Some(EmptyWorkbenchAction::OpenBlueprintsModal) => {
                self.open_blueprints_modal(BlueprintsModalTab::VisualBlueprints);
            }
            None => {}
        }

        let did_canvas_mutate = canvas_actions
            .iter()
            .any(|action| matches!(action, BlockCanvasAction::MarkDirty));
        if did_canvas_mutate
            && let Some((script_id, before_program)) = pre_canvas_snapshot
            && let Some(active_script_index) = self.active_script_index()
            && self.scripts[active_script_index].id == script_id
            && self.scripts[active_script_index].visual_program != before_program
        {
            let is_continuous_edit = egui_context.input(|input| input.pointer.any_down())
                || egui_context.egui_wants_keyboard_input();
            let current_block_count = self.scripts[active_script_index]
                .visual_program
                .total_block_count();
            self.record_visual_program_undo_snapshot(
                &script_id,
                before_program,
                current_block_count,
                is_continuous_edit,
            );
        }

        self.apply_canvas_actions(canvas_actions);
        self.apply_rust_editor_actions(rust_editor_actions);
    }

    fn render_modals(&mut self, egui_context: &egui::Context) {
        let mut picker_actions = Vec::new();
        let (open_windows, running_processes) = if self.target_picker_state.is_open {
            (
                self.window_watcher.snapshot_open_windows(),
                self.window_watcher.snapshot_running_processes(),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        render_target_picker_modal(
            egui_context,
            &mut self.target_picker_state,
            &open_windows,
            &running_processes,
            &mut picker_actions,
        );
        self.apply_target_picker_actions(picker_actions);

        let mut modal_sidebar_actions = Vec::new();
        render_new_script_modal(
            egui_context,
            &mut self.new_script_modal_state,
            &mut modal_sidebar_actions,
        );
        self.apply_sidebar_actions(egui_context, modal_sidebar_actions);

        let mut custom_block_modal_actions = Vec::new();
        render_custom_block_modal(
            egui_context,
            &mut self.custom_block_modal_state,
            &self.custom_blocks,
            &mut custom_block_modal_actions,
        );
        self.apply_custom_block_modal_actions(custom_block_modal_actions);

        let mut blueprints_actions = Vec::new();
        let active_script_mode = self
            .active_script_index()
            .map(|index| self.scripts[index].mode);
        render_blueprints_modal(
            egui_context,
            &mut self.blueprints_modal_state,
            active_script_mode,
            self.custom_blocks.len(),
            &mut blueprints_actions,
        );
        self.apply_blueprints_modal_actions(egui_context, blueprints_actions);

        let mut recorder_modal_actions = Vec::new();
        let active_kill_switch = self
            .active_script_index()
            .and_then(|index| self.scripts[index].kill_switch_key);
        render_recorder_modal(
            egui_context,
            &mut self.recorder_modal_state,
            &self.recordings,
            &self.input_recorder,
            active_kill_switch,
            &mut recorder_modal_actions,
        );
        self.apply_recorder_modal_actions(recorder_modal_actions);

        if let Some(pick_outcome) = self.screen_pick_state.poll_and_render(egui_context) {
            self.apply_screen_pick_outcome(pick_outcome);
        }
        self.screen_pick_state.render_waiting_banner(egui_context);
    }
}

impl eframe::App for ClickForgeWorkbenchApp {
    fn raw_input_hook(&mut self, _egui_context: &egui::Context, raw_input: &mut egui::RawInput) {
        let (is_pointer_inside, is_self_active) = evaluate_self_window_guard_from_raw_input(
            self.is_pointer_inside_window,
            self.is_window_hidden_to_tray,
            raw_input,
        );
        self.is_pointer_inside_window = is_pointer_inside;
        self.self_window_active_flag
            .store(is_self_active, Ordering::Release);
    }

    fn logic(&mut self, egui_context: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.did_apply_initial_visibility {
            self.did_apply_initial_visibility = true;
            if !is_wayland_display_session()
                && self.settings.start_minimized_to_tray
                && self.tray_handle.is_some()
            {
                egui_context.send_viewport_cmd(ViewportCommand::Visible(false));
                self.is_window_hidden_to_tray = true;
            }
        }

        if self.shutdown_flag.load(Ordering::Relaxed) && !self.should_allow_window_close {
            self.request_clean_quit(egui_context);
        }

        self.handle_tray_events(egui_context);
        self.handle_close_request(egui_context);
        self.refresh_self_window_active_guard(egui_context);
        self.poll_recorder_lifecycle();
        self.latest_snapshot = self.coordinator.snapshot();
        self.schedule_repaint_pacing(egui_context);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let egui_context = ui.ctx().clone();
        self.is_pointer_inside_window =
            egui_context.input(|input_state| input_state.pointer.has_pointer());
        self.refresh_self_window_active_guard(&egui_context);
        let did_consume_key_capture = self.process_active_key_capture(&egui_context);
        self.process_keyboard_shortcuts(&egui_context, did_consume_key_capture);
        self.apply_pending_theme(ui);

        let mut sidebar_actions = Vec::new();
        Panel::left("scripts_sidebar_panel")
            .resizable(true)
            .default_size(SIDEBAR_DEFAULT_WIDTH_PX)
            .min_size(SIDEBAR_MIN_WIDTH_PX)
            .max_size(SIDEBAR_MAX_WIDTH_PX)
            .frame(build_panel_frame(palette().surface_panel, 10, 10))
            .show(ui, |ui| {
                let sidebar_view = SidebarViewModel {
                    active_tab: self.active_tab,
                    scripts: &self.scripts,
                    last_synced_scripts_by_id: &self.last_synced_scripts_by_id,
                    custom_blocks: &self.custom_blocks,
                    recordings: &self.recordings,
                    selected_script_id: self.selected_script_id.as_deref(),
                    dirty_script_ids: &self.dirty_script_ids,
                    snapshot: &self.latest_snapshot,
                    settings: &self.settings,
                    has_system_tray: self.tray_handle.is_some(),
                    is_wayland_session: is_wayland_display_session(),
                };
                render_sidebar(ui, &sidebar_view, &mut sidebar_actions);
            });
        self.apply_sidebar_actions(&egui_context, sidebar_actions);

        if !self.latest_snapshot.input_status.is_uinput_ready {
            Panel::top("uinput_offline_banner_panel")
                .resizable(false)
                .frame(build_panel_frame(palette().surface_panel, 14, 8))
                .show(ui, |ui| {
                    render_uinput_offline_banner(ui, &self.latest_snapshot.input_status);
                });
        }

        let active_index_for_drawer = self.active_script_index();
        let mut did_toggle_drawer = false;
        let drawer_response = Panel::bottom("telemetry_bottom_drawer")
            .resizable(false)
            .frame(build_panel_frame(palette().surface_panel, 12, 6))
            .show(ui, |ui| {
                let active_script_ref = active_index_for_drawer.map(|index| &self.scripts[index]);
                did_toggle_drawer = render_telemetry_drawer(
                    ui,
                    &mut self.settings.show_telemetry_drawer,
                    self.settings.telemetry_drawer_height_px,
                    active_script_ref,
                    &self.custom_blocks,
                    &self.latest_snapshot,
                    &mut self.histogram_cache,
                );
            });
        let rendered_drawer_height_px = drawer_response.response.rect.height();
        if did_toggle_drawer {
            self.persist_settings_quietly();
        }

        match self.active_tab {
            WorkbenchTab::Active => self.render_active_workspace(ui),
            WorkbenchTab::Editor => self.render_editor_workspace(ui, &egui_context),
        }

        self.render_modals(&egui_context);
        self.render_toasts(&egui_context, rendered_drawer_height_px);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist_settings_quietly();
        self.is_pointer_inside_window = false;
        self.self_window_active_flag.store(false, Ordering::Release);
        self.shutdown_flag.store(true, Ordering::SeqCst);
        self.coordinator.shutdown();
        if let Some(tray_handle) = &self.tray_handle {
            tray_handle.shutdown();
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        palette().bg_canvas.to_normalized_gamma_f32()
    }
}

fn resolve_initial_selected_script_id(
    scripts: &[ScriptDocument],
    preferred_id: Option<&str>,
) -> Option<String> {
    if let Some(saved_id) = preferred_id
        && scripts.iter().any(|script| script.id == saved_id)
    {
        return Some(saved_id.to_string());
    }
    scripts.first().map(|script| script.id.clone())
}

fn detect_egui_key_press(egui_context: &egui::Context) -> Option<KeyCode> {
    egui_context.input(|input_state| {
        for event in &input_state.events {
            let Event::Key {
                key,
                physical_key,
                pressed: true,
                repeat: false,
                ..
            } = event
            else {
                continue;
            };
            let resolved_key = physical_key.unwrap_or(*key);
            if let Some(sdk_key) = map_egui_key_to_sdk_key(resolved_key) {
                return Some(sdk_key);
            }
        }
        None
    })
}
