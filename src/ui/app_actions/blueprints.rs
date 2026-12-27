use clickforge_sdk::KeyCode;

use crate::models::validation::MAX_SCRIPT_NAME_CHARS;
use crate::models::{
    CoordinatorCommand, ScriptDocument, ScriptMode, StatementKind, TargetScope,
    all_rust_code_snippets, all_starter_custom_tiles, all_visual_script_blueprints,
    inspect_script_validation_with_libraries,
};
use crate::ui::app::{ClickForgeWorkbenchApp, WorkbenchTab};
use crate::ui::blueprints_modal::{BlueprintsModalAction, BlueprintsModalTab};
use crate::ui::rust_editor_panel::insert_rust_snippet_into_editor;

impl ClickForgeWorkbenchApp {
    pub(crate) fn open_blueprints_modal(&mut self, tab: BlueprintsModalTab) {
        self.cancel_active_key_capture();
        self.pending_rust_export_confirm = None;
        self.blueprints_modal_state.open(tab);
    }

    pub(crate) fn apply_blueprints_modal_actions(
        &mut self,
        egui_context: &egui::Context,
        actions: Vec<BlueprintsModalAction>,
    ) {
        for action in actions {
            match action {
                BlueprintsModalAction::CreateVisualBlueprint {
                    blueprint_id,
                    name,
                    target_scope,
                    kill_switch_key,
                } => {
                    self.create_visual_blueprint_script(
                        &blueprint_id,
                        &name,
                        target_scope,
                        kill_switch_key,
                    );
                }
                BlueprintsModalAction::AddStarterCustomTile {
                    tile_id,
                    should_insert_into_active_script,
                } => {
                    self.add_starter_custom_tile(&tile_id, should_insert_into_active_script);
                }
                BlueprintsModalAction::InsertRustSnippet {
                    snippet_id,
                    is_full_script,
                } => {
                    self.insert_rust_snippet(egui_context, &snippet_id, is_full_script);
                }
                BlueprintsModalAction::CreateRustBlueprintScript {
                    snippet_id,
                    name,
                    target_scope,
                    kill_switch_key,
                } => {
                    self.create_rust_blueprint_script(
                        &snippet_id,
                        &name,
                        target_scope,
                        kill_switch_key,
                    );
                }
            }
        }
    }

    fn create_visual_blueprint_script(
        &mut self,
        blueprint_id: &str,
        custom_name: &str,
        target_scope: TargetScope,
        kill_switch_key: Option<KeyCode>,
    ) {
        let Some(blueprint) = all_visual_script_blueprints()
            .iter()
            .find(|candidate| candidate.id == blueprint_id)
        else {
            self.show_toast("Selected Visual Blueprint was not found.", true);
            return;
        };

        let bounded_name = clamp_script_name(custom_name, blueprint.name);
        let new_script = blueprint.instantiate_script(&bounded_name, target_scope, kill_switch_key);
        self.register_newly_created_script(new_script, "from blueprint");
    }

    fn add_starter_custom_tile(&mut self, tile_id: &str, should_insert_into_active_script: bool) {
        if !self.ensure_custom_block_capacity() {
            return;
        }
        let Some(starter_tile) = all_starter_custom_tiles()
            .iter()
            .find(|candidate| candidate.id == tile_id)
        else {
            self.show_toast("Selected starter custom tile was not found.", true);
            return;
        };

        let definition = starter_tile.instantiate_definition();
        let tile_id_value = definition.id.clone();
        let tile_name = definition.name.clone();
        match self.custom_block_repository.upsert(&definition) {
            Ok(updated_library) => {
                self.custom_blocks = updated_library;
                let _ = self
                    .coordinator
                    .send_command(CoordinatorCommand::SyncCustomBlocks(
                        self.custom_blocks.clone(),
                    ));
            }
            Err(storage_error) => {
                self.show_toast(format!("Add starter tile failed: {storage_error}"), true);
                return;
            }
        }

        if should_insert_into_active_script
            && let Some(active_index) = self.active_script_index()
            && self.scripts[active_index].mode == ScriptMode::VisualBlocks
        {
            let script_id = self.scripts[active_index].id.clone();
            let before_program = self.scripts[active_index].visual_program.clone();
            self.scripts[active_index].visual_program.append_root_block(
                StatementKind::RunCustomBlock {
                    custom_block_id: tile_id_value,
                    cached_name: tile_name.clone(),
                },
            );
            let current_block_count = self.scripts[active_index]
                .visual_program
                .total_block_count();
            self.record_visual_program_undo_snapshot(
                &script_id,
                before_program,
                current_block_count,
                false,
            );
            self.sync_dirty_flag_against_last_synced(&script_id);
            self.show_toast(
                format!("Added '{tile_name}' to My Blocks and inserted into script."),
                false,
            );
            return;
        }

        self.show_toast(
            format!("Added starter tile '{tile_name}' to My Blocks."),
            false,
        );
    }

    fn insert_rust_snippet(
        &mut self,
        egui_context: &egui::Context,
        snippet_id: &str,
        is_full_script: bool,
    ) {
        let Some(snippet) = all_rust_code_snippets()
            .iter()
            .find(|candidate| candidate.id == snippet_id)
        else {
            self.show_toast("Selected Rust snippet was not found.", true);
            return;
        };
        let Some(active_index) = self.active_script_index() else {
            self.show_toast("Select an Advanced Rust script first.", true);
            return;
        };
        if self.scripts[active_index].mode != ScriptMode::AdvancedRust {
            self.show_toast(
                "Switch the active script to Advanced Rust to insert Rust snippets.",
                true,
            );
            return;
        }

        let did_modify = insert_rust_snippet_into_editor(
            egui_context,
            &mut self.scripts[active_index],
            snippet.source_code,
            is_full_script,
        );
        if !did_modify {
            return;
        }
        let script_id = self.scripts[active_index].id.clone();
        self.sync_dirty_flag_against_last_synced(&script_id);
        let toast_message = if is_full_script {
            format!("Loaded Rust blueprint '{}' into editor.", snippet.name)
        } else {
            format!("Inserted Rust snippet '{}'.", snippet.name)
        };
        self.show_toast(toast_message, false);
    }

    fn create_rust_blueprint_script(
        &mut self,
        snippet_id: &str,
        custom_name: &str,
        target_scope: TargetScope,
        kill_switch_key: Option<KeyCode>,
    ) {
        let Some(snippet) = all_rust_code_snippets()
            .iter()
            .find(|candidate| candidate.id == snippet_id)
        else {
            self.show_toast("Selected Rust blueprint was not found.", true);
            return;
        };

        let bounded_name = clamp_script_name(custom_name, snippet.name);
        let mut new_script =
            ScriptDocument::new_blank(bounded_name, target_scope, ScriptMode::AdvancedRust);
        new_script.description = snippet.summary.to_string();
        new_script.rust_source = snippet.source_code.to_string();
        new_script.kill_switch_key = kill_switch_key;
        self.register_newly_created_script(new_script, "from Rust blueprint");
    }

    pub(super) fn register_newly_created_script(
        &mut self,
        mut new_script: ScriptDocument,
        origin_label: &str,
    ) {
        let new_script_id = new_script.id.clone();
        let new_script_name = new_script.name.clone();
        let can_persist_now = inspect_script_validation_with_libraries(
            &new_script,
            &self.custom_blocks,
            &self.recordings,
        )
        .is_valid();

        if can_persist_now
            && self
                .repository
                .save_script_with_libraries(&new_script, &self.custom_blocks, &self.recordings)
                .is_ok()
        {
            self.last_synced_scripts_by_id
                .insert(new_script_id.clone(), new_script.clone());
            let _ = self
                .coordinator
                .send_command(CoordinatorCommand::UpsertScript(new_script.clone()));
            let message = if origin_label.is_empty() {
                format!("Created '{new_script_name}'.")
            } else {
                format!("Created '{new_script_name}' {origin_label}.")
            };
            self.show_toast(message, false);
        } else {
            new_script.is_enabled = false;
            self.mark_script_dirty(&new_script_id);
            self.show_toast(
                format!(
                    "Created '{new_script_name}' draft. Bind a Kill-Switch and Target before saving."
                ),
                false,
            );
        }

        self.scripts.push(new_script);
        self.selected_script_id = Some(new_script_id);
        self.pending_rust_export_confirm = None;
        self.switch_workbench_tab(WorkbenchTab::Editor);
        self.persist_settings_quietly();
    }
}

pub(super) fn clamp_script_name(requested_name: &str, fallback_name: &str) -> String {
    let trimmed = requested_name.trim();
    let source = if trimmed.is_empty() {
        fallback_name.trim()
    } else {
        trimmed
    };
    source.chars().take(MAX_SCRIPT_NAME_CHARS).collect()
}
