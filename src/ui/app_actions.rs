mod blueprints;
mod custom_blocks;
mod history;
mod recording_and_picker;
mod script_lifecycle;

use std::time::Instant;

use egui::{Key, Modifiers, Popup};

use crate::models::{
    CoordinatorCommand, ScriptMode, TargetScope, inspect_script_validation_with_libraries,
};
use crate::ui::active_dashboard::ActiveDashboardAction;
use crate::ui::app::{ClickForgeWorkbenchApp, WorkbenchTab};
use crate::ui::block_canvas::BlockCanvasAction;
use crate::ui::block_palette::PaletteAction;
use crate::ui::blueprints_modal::BlueprintsModalTab;
use crate::ui::rust_editor_panel::RustEditorAction;
use crate::ui::script_settings_bar::SettingsBarAction;
use crate::ui::sidebar::SidebarAction;
use crate::ui::target_picker_modal::TargetPickerAction;
use crate::ui::theme::active_theme;

pub(crate) use history::VisualProgramHistory;

pub(super) const DELETE_UNDO_TOAST_DURATION_MS: u64 = 5_000;

impl ClickForgeWorkbenchApp {
    pub(crate) fn process_keyboard_shortcuts(
        &mut self,
        egui_context: &egui::Context,
        did_consume_key_capture: bool,
    ) {
        let is_in_capture_cooldown = self
            .key_capture_cooldown_until
            .is_some_and(|until| Instant::now() < until);
        if did_consume_key_capture
            || is_in_capture_cooldown
            || self.active_key_capture.is_some()
            || Popup::is_any_open(egui_context)
            || self.has_any_open_modal()
        {
            return;
        }

        let did_press_quit =
            egui_context.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::Q));
        if did_press_quit {
            self.request_clean_quit(egui_context);
            return;
        }

        let did_press_save =
            egui_context.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::S));
        if did_press_save {
            self.save_active_script();
            return;
        }

        let did_press_theme_toggle = egui_context
            .input_mut(|input| input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::T));
        if did_press_theme_toggle {
            self.queue_theme_toggle();
            return;
        }

        if egui_context.egui_wants_keyboard_input() {
            return;
        }

        if self.active_tab != WorkbenchTab::Editor {
            return;
        }

        let is_visual_mode = self
            .active_script_index()
            .is_some_and(|index| self.scripts[index].mode == ScriptMode::VisualBlocks);
        if !is_visual_mode {
            return;
        }

        let did_press_redo = egui_context.input_mut(|input| {
            input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                || input.consume_key(Modifiers::COMMAND, Key::Y)
        });
        if did_press_redo {
            self.redo_active_visual_edit();
            return;
        }

        let did_press_undo =
            egui_context.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::Z));
        if did_press_undo {
            self.undo_active_visual_edit();
        }
    }

    pub(crate) fn open_new_script_modal(&mut self) {
        self.cancel_active_key_capture();
        self.pending_rust_export_confirm = None;
        self.new_script_modal_state
            .open_with_defaults(self.scripts.len());
    }

    pub(crate) fn switch_workbench_tab(&mut self, target_tab: WorkbenchTab) {
        self.active_tab = target_tab;
        self.cancel_active_key_capture();
        self.block_drag_state.active_drag = None;
        self.pending_rust_export_confirm = None;
    }

    pub(crate) fn select_script_by_id(&mut self, script_id: String) {
        self.selected_script_id = Some(script_id);
        self.cancel_active_key_capture();
        self.block_drag_state.active_drag = None;
        self.pending_rust_export_confirm = None;
        self.persist_settings_quietly();
    }

    pub(crate) fn open_target_picker_dialog(&mut self) {
        self.cancel_active_key_capture();
        self.window_watcher.refresh_now();
        let _ = self
            .coordinator
            .send_command(CoordinatorCommand::RefreshWindowsAndProcesses);
        self.target_picker_state.open();
    }

    pub(crate) fn apply_sidebar_actions(
        &mut self,
        egui_context: &egui::Context,
        actions: Vec<SidebarAction>,
    ) {
        for action in actions {
            match action {
                SidebarAction::SelectTab(target_tab) => {
                    self.switch_workbench_tab(target_tab);
                }
                SidebarAction::SelectScript(script_id) => {
                    self.select_script_by_id(script_id);
                }
                SidebarAction::OpenScriptInEditor(script_id) => {
                    self.select_script_by_id(script_id);
                    self.switch_workbench_tab(WorkbenchTab::Editor);
                }
                SidebarAction::ToggleScriptEnabled {
                    script_id,
                    is_enabled,
                } => {
                    self.set_script_enabled_by_id(&script_id, is_enabled);
                }
                SidebarAction::DuplicateScript(script_id) => {
                    self.duplicate_script_by_id(&script_id);
                }
                SidebarAction::DeleteScript(script_id) => {
                    self.delete_script_by_id(&script_id);
                }
                SidebarAction::OpenNewScriptModal => {
                    self.open_new_script_modal();
                }
                SidebarAction::OpenBlueprintsModal(tab) => {
                    self.open_blueprints_modal(tab);
                }
                SidebarAction::CreateScript {
                    name,
                    is_selected_game_scope,
                    template_choice,
                    kill_switch_key,
                } => {
                    self.create_script_from_modal(
                        name,
                        is_selected_game_scope,
                        template_choice,
                        kill_switch_key,
                    );
                }
                SidebarAction::SetMinimizeToTray(is_minimizing) => {
                    self.settings.minimize_to_tray_on_close = is_minimizing;
                    self.persist_settings_quietly();
                }
                SidebarAction::QuitApplication => {
                    self.request_clean_quit(egui_context);
                }
                SidebarAction::SetTheme(next_theme) => {
                    self.pending_theme = Some(next_theme);
                    egui_context.request_repaint();
                }
            }
        }
    }

    /// Queues a switch to the next theme in the 3-theme cycle and announces it via toast.
    pub(crate) fn queue_theme_toggle(&mut self) {
        let current_theme = self.pending_theme.unwrap_or_else(active_theme);
        let next_theme = current_theme.next_theme();
        self.pending_theme = Some(next_theme);
        self.show_toast(format!("Theme: {}", next_theme.display_label()), false);
    }

    pub(crate) fn apply_active_dashboard_actions(&mut self, actions: Vec<ActiveDashboardAction>) {
        for action in actions {
            match action {
                ActiveDashboardAction::SelectScript(script_id) => {
                    self.select_script_by_id(script_id);
                }
                ActiveDashboardAction::EditScript(script_id) => {
                    self.select_script_by_id(script_id);
                    self.switch_workbench_tab(WorkbenchTab::Editor);
                }
                ActiveDashboardAction::OpenEditorTab => {
                    self.switch_workbench_tab(WorkbenchTab::Editor);
                }
                ActiveDashboardAction::OpenNewScriptModal => {
                    self.open_new_script_modal();
                }
                ActiveDashboardAction::OpenBlueprintsModal => {
                    self.open_blueprints_modal(BlueprintsModalTab::VisualBlueprints);
                }
                ActiveDashboardAction::OpenTargetPickerForScript(script_id) => {
                    self.select_script_by_id(script_id);
                    self.open_target_picker_dialog();
                }
                ActiveDashboardAction::ToggleScriptEnabled {
                    script_id,
                    is_enabled,
                } => {
                    self.set_script_enabled_by_id(&script_id, is_enabled);
                }
                ActiveDashboardAction::SaveAndApplyScript(script_id) => {
                    self.save_script_by_id(&script_id);
                }
                ActiveDashboardAction::RevertScript(script_id) => {
                    self.revert_script_by_id(&script_id);
                }
                ActiveDashboardAction::EmergencyStopAll => {
                    let _ = self
                        .coordinator
                        .send_command(CoordinatorCommand::EmergencyStopAll {
                            reason: "UI STOP ALL button".to_string(),
                        });
                    self.show_toast("Emergency stop triggered.", true);
                }
                ActiveDashboardAction::ClearEmergencyStop => {
                    let _ = self
                        .coordinator
                        .send_command(CoordinatorCommand::ClearEmergencyStop);
                    self.show_toast("Emergency stop cleared.", false);
                }
                ActiveDashboardAction::DisableAllScripts => {
                    self.disable_all_scripts();
                }
                ActiveDashboardAction::RefreshFocusedWindow => {
                    self.window_watcher.refresh_now();
                    let _ = self
                        .coordinator
                        .send_command(CoordinatorCommand::RefreshWindowsAndProcesses);
                }
            }
        }
    }

    pub(crate) fn apply_settings_bar_actions(&mut self, actions: Vec<SettingsBarAction>) {
        for action in actions {
            match action {
                SettingsBarAction::OpenTargetPicker => {
                    self.open_target_picker_dialog();
                }
                SettingsBarAction::SetScopeGlobal => {
                    if let Some(active_index) = self.active_script_index() {
                        self.scripts[active_index].target_scope = TargetScope::Global;
                        let script_id = self.scripts[active_index].id.clone();
                        self.sync_dirty_flag_against_last_synced(&script_id);
                    }
                }
                SettingsBarAction::BeginKeyCapture(target) => {
                    self.active_key_capture = Some(target);
                    self.coordinator.begin_key_capture();
                }
                SettingsBarAction::CancelKeyCapture => {
                    self.cancel_active_key_capture();
                }
                SettingsBarAction::ClearArmToggleKey => {
                    if let Some(active_index) = self.active_script_index() {
                        self.scripts[active_index].arm_toggle_key = None;
                        let script_id = self.scripts[active_index].id.clone();
                        self.sync_dirty_flag_against_last_synced(&script_id);
                    }
                }
                SettingsBarAction::SaveActiveScript => {
                    self.save_active_script();
                }
                SettingsBarAction::RevertActiveScript => {
                    if let Some(selected_id) = self.selected_script_id.clone() {
                        self.revert_script_by_id(&selected_id);
                    }
                }
                SettingsBarAction::ToggleActiveScriptEnabled(is_enabled) => {
                    if let Some(selected_id) = self.selected_script_id.clone() {
                        self.set_script_enabled_by_id(&selected_id, is_enabled);
                    }
                }
                SettingsBarAction::OpenActiveDashboard => {
                    self.switch_workbench_tab(WorkbenchTab::Active);
                }
                SettingsBarAction::EmergencyStopAll => {
                    let _ = self
                        .coordinator
                        .send_command(CoordinatorCommand::EmergencyStopAll {
                            reason: "UI STOP ALL button".to_string(),
                        });
                    self.show_toast("Emergency stop triggered.", true);
                }
                SettingsBarAction::ClearEmergencyStop => {
                    let _ = self
                        .coordinator
                        .send_command(CoordinatorCommand::ClearEmergencyStop);
                    self.show_toast("Emergency stop cleared.", false);
                }
                SettingsBarAction::MarkActiveScriptDirty => {
                    if let Some(selected_id) = self.selected_script_id.clone() {
                        self.sync_dirty_flag_against_last_synced(&selected_id);
                    }
                }
                SettingsBarAction::ExportToRust => {
                    self.export_active_script_to_rust();
                }
            }
        }
    }

    pub(crate) fn apply_target_picker_actions(&mut self, actions: Vec<TargetPickerAction>) {
        for action in actions {
            match action {
                TargetPickerAction::RefreshTargets => {
                    self.window_watcher.refresh_now();
                    let _ = self
                        .coordinator
                        .send_command(CoordinatorCommand::RefreshWindowsAndProcesses);
                }
                TargetPickerAction::AttachTargetRule(target_rule) => {
                    if let Some(active_index) = self.active_script_index() {
                        let target_name = target_rule.display_name.clone();
                        self.scripts[active_index].target_scope =
                            TargetScope::SelectedGame(target_rule);
                        self.sync_target_change_for_active_script(
                            active_index,
                            format!("Attached target: {target_name}"),
                        );
                    }
                }
                TargetPickerAction::SetScopeGlobal => {
                    if let Some(active_index) = self.active_script_index() {
                        self.scripts[active_index].target_scope = TargetScope::Global;
                        self.sync_target_change_for_active_script(
                            active_index,
                            "Switched script scope to Global.".to_string(),
                        );
                    }
                }
            }
        }
    }

    pub(crate) fn apply_palette_actions(&mut self, actions: Vec<PaletteAction>) {
        if actions.is_empty() {
            return;
        }
        let active_index = self.active_script_index();
        let before_snapshot = active_index.map(|index| {
            (
                self.scripts[index].id.clone(),
                self.scripts[index].visual_program.clone(),
            )
        });
        let mut did_modify_active_script = false;

        for action in actions {
            match action {
                PaletteAction::ApplyTrigger(new_trigger) => {
                    if let Some(index) = active_index
                        && self.scripts[index].visual_program.trigger != new_trigger
                    {
                        self.scripts[index].visual_program.trigger = new_trigger;
                        did_modify_active_script = true;
                    }
                }
                PaletteAction::AppendStatement(statement_kind) => {
                    if let Some(index) = active_index {
                        self.scripts[index]
                            .visual_program
                            .append_root_block(statement_kind);
                        did_modify_active_script = true;
                    }
                }
                PaletteAction::OpenNewCustomBlockModal => {
                    self.open_custom_block_modal_for_new();
                }
                PaletteAction::OpenStarterTilesBrowser => {
                    self.open_blueprints_modal(BlueprintsModalTab::StarterCustomTiles);
                }
                PaletteAction::EditCustomBlock(custom_block_id) => {
                    self.open_custom_block_modal_for_edit(&custom_block_id);
                }
                PaletteAction::DeleteCustomBlock(custom_block_id) => {
                    self.delete_custom_block_by_id(&custom_block_id);
                }
            }
        }
        if did_modify_active_script
            && let Some(index) = active_index
            && let Some((script_id, before_program)) = before_snapshot
        {
            let current_block_count = self.scripts[index].visual_program.total_block_count();
            self.record_visual_program_undo_snapshot(
                &script_id,
                before_program,
                current_block_count,
                false,
            );
            self.sync_dirty_flag_against_last_synced(&script_id);
        }
    }

    pub(crate) fn apply_canvas_actions(&mut self, actions: Vec<BlockCanvasAction>) {
        let active_index = self.active_script_index();
        for action in actions {
            match action {
                BlockCanvasAction::MarkDirty => {
                    if let Some(index) = active_index {
                        let script_id = self.scripts[index].id.clone();
                        self.sync_dirty_flag_against_last_synced(&script_id);
                    }
                }
                BlockCanvasAction::ExportToRust => {
                    self.export_active_script_to_rust();
                }
                BlockCanvasAction::OpenRecorderModal => {
                    self.open_recorder_modal();
                }
                BlockCanvasAction::StartPositionPick(block_id) => {
                    self.screen_pick_state.begin_pick(block_id);
                }
                BlockCanvasAction::UnpackRecording {
                    block_id,
                    recording_id,
                } => {
                    self.unpack_recording_block_in_place(block_id, &recording_id);
                }
                BlockCanvasAction::EditCustomBlock(custom_block_id) => {
                    self.open_custom_block_modal_for_edit(&custom_block_id);
                }
                BlockCanvasAction::UnpackCustomBlock {
                    tile_name,
                    unpacked_block_count,
                } => {
                    let block_word = if unpacked_block_count == 1 {
                        "block"
                    } else {
                        "blocks"
                    };
                    self.show_toast(
                        format!(
                            "Unpacked '{tile_name}' inline ({unpacked_block_count} {block_word})."
                        ),
                        false,
                    );
                }
                BlockCanvasAction::SaveBlockAsCustomTile {
                    suggested_name,
                    statements,
                } => {
                    self.open_custom_block_modal_for_statements(suggested_name, statements);
                }
            }
        }
    }

    pub(crate) fn apply_rust_editor_actions(&mut self, actions: Vec<RustEditorAction>) {
        let active_index = self.active_script_index();
        for action in actions {
            match action {
                RustEditorAction::OpenSnippetsModal => {
                    self.open_blueprints_modal(BlueprintsModalTab::RustSnippets);
                }
                RustEditorAction::MarkDirty => {
                    if let Some(index) = active_index {
                        let script_id = self.scripts[index].id.clone();
                        self.sync_dirty_flag_against_last_synced(&script_id);
                    }
                }
                RustEditorAction::CompileActiveScript => {
                    let Some(index) = active_index else {
                        continue;
                    };
                    let script_snapshot = self.scripts[index].clone();
                    let validation_report = inspect_script_validation_with_libraries(
                        &script_snapshot,
                        &self.custom_blocks,
                        &self.recordings,
                    );
                    if !validation_report.is_valid() {
                        self.show_toast(
                            "Compilation blocked until validation issues are resolved.",
                            true,
                        );
                        continue;
                    }
                    match self
                        .coordinator
                        .send_command(CoordinatorCommand::CompileRustScript(script_snapshot))
                    {
                        Ok(()) => self.show_toast("Started cargo build check...", false),
                        Err(send_error) => self.show_toast(send_error, true),
                    }
                }
            }
        }
    }
}
