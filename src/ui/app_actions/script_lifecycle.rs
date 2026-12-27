use std::time::{Duration, Instant};

use clickforge_sdk::KeyCode;
use tracing::warn;

use crate::engine::generate_rust_source_with_libraries;
use crate::models::validation::MAX_SCRIPT_NAME_CHARS;
use crate::models::{
    CoordinatorCommand, GameTargetRule, ScriptDocument, ScriptMode, TargetScope,
    inspect_script_validation_with_libraries,
};
use crate::ui::app::{
    ClickForgeWorkbenchApp, DeletedScriptUndoEntry, PendingRustExportConfirm, WorkbenchTab,
};
use crate::ui::app_actions::DELETE_UNDO_TOAST_DURATION_MS;
use crate::ui::app_actions::blueprints::clamp_script_name;
use crate::ui::sidebar::{NewScriptTemplateChoice, script_mode_for_template};

const RUST_EXPORT_CONFIRM_WINDOW_MS: u64 = 4_000;
const DUPLICATE_NAME_SUFFIX: &str = " (Copy)";
const MAX_TRACKED_EXPORTED_RUST_ENTRIES: usize = 64;

impl ClickForgeWorkbenchApp {
    pub(crate) fn sync_dirty_flag_against_last_synced(&mut self, script_id: &str) {
        let Some(script) = self.scripts.iter().find(|item| item.id == script_id) else {
            self.dirty_script_ids.remove(script_id);
            return;
        };
        let is_matching_synced = self
            .last_synced_scripts_by_id
            .get(script_id)
            .is_some_and(|synced| scripts_have_same_editable_content(script, synced));
        if is_matching_synced {
            self.dirty_script_ids.remove(script_id);
        } else {
            self.dirty_script_ids.insert(script_id.to_string());
        }
    }

    pub(crate) fn save_active_script(&mut self) {
        let Some(selected_id) = self.selected_script_id.clone() else {
            return;
        };
        self.save_script_by_id(&selected_id);
    }

    pub(crate) fn save_script_by_id(&mut self, script_id: &str) {
        let Some(script_index) = self.scripts.iter().position(|item| item.id == script_id) else {
            return;
        };
        self.scripts[script_index].touch_updated_timestamp();
        let script_snapshot = self.scripts[script_index].clone();

        match self.repository.save_script_with_libraries(
            &script_snapshot,
            &self.custom_blocks,
            &self.recordings,
        ) {
            Ok(_) => {
                self.dirty_script_ids.remove(&script_snapshot.id);
                self.last_synced_scripts_by_id
                    .insert(script_snapshot.id.clone(), script_snapshot.clone());
                let _ = self
                    .coordinator
                    .send_command(CoordinatorCommand::UpsertScript(script_snapshot.clone()));
                let toast_message = if script_snapshot.is_enabled {
                    format!("Saved and applied '{}'.", script_snapshot.name)
                } else {
                    format!("Saved '{}'.", script_snapshot.name)
                };
                self.show_toast(toast_message, false);
            }
            Err(storage_error) => {
                self.show_toast(format!("Save blocked: {storage_error}"), true);
            }
        }
    }

    pub(crate) fn revert_script_by_id(&mut self, script_id: &str) {
        let Some(script_index) = self.scripts.iter().position(|item| item.id == script_id) else {
            return;
        };
        let Some(saved_copy) = self
            .last_synced_scripts_by_id
            .get(script_id)
            .cloned()
            .or_else(|| self.repository.load_script(script_id).ok())
        else {
            self.show_toast("No saved version exists to revert to.", true);
            return;
        };

        let restored_name = saved_copy.name.clone();
        self.scripts[script_index] = saved_copy.clone();
        self.last_synced_scripts_by_id
            .insert(script_id.to_string(), saved_copy);
        self.dirty_script_ids.remove(script_id);
        self.visual_history_by_script_id.remove(script_id);
        if self.selected_script_id.as_deref() == Some(script_id) {
            self.cancel_active_key_capture();
            self.pending_rust_export_confirm = None;
        }
        self.show_toast(
            format!("Reverted '{restored_name}' to last saved version."),
            false,
        );
    }

    pub(crate) fn restore_last_deleted_script(&mut self) {
        let Some(deleted_entry) = self.last_deleted_script.take() else {
            return;
        };
        let restored_script = deleted_entry.script;
        let restored_id = restored_script.id.clone();
        let restored_name = restored_script.name.clone();
        let insert_index = deleted_entry.original_index.min(self.scripts.len());

        if self
            .repository
            .save_script_with_libraries(&restored_script, &self.custom_blocks, &self.recordings)
            .is_ok()
        {
            self.last_synced_scripts_by_id
                .insert(restored_id.clone(), restored_script.clone());
            let _ = self
                .coordinator
                .send_command(CoordinatorCommand::UpsertScript(restored_script.clone()));
            self.dirty_script_ids.remove(&restored_id);
        } else {
            self.mark_script_dirty(&restored_id);
        }

        self.scripts.insert(insert_index, restored_script);
        self.selected_script_id = Some(restored_id);
        self.persist_settings_quietly();
        self.show_toast(format!("Restored '{restored_name}'."), false);
    }

    pub(crate) fn export_active_script_to_rust(&mut self) {
        let Some(active_index) = self.active_script_index() else {
            return;
        };
        let script_id = self.scripts[active_index].id.clone();
        let generated_rust = generate_rust_source_with_libraries(
            &self.scripts[active_index],
            &self.custom_blocks,
            &self.recordings,
        );
        let last_exported = self.last_exported_rust_by_script_id.get(&script_id);
        let needs_overwrite_confirm = has_customized_rust_source(
            &self.scripts[active_index],
            &generated_rust,
            last_exported.map(String::as_str),
        );

        let has_active_confirm = self
            .pending_rust_export_confirm
            .as_ref()
            .is_some_and(|pending| {
                pending.script_id == script_id && Instant::now() < pending.expires_at
            });
        if needs_overwrite_confirm && !has_active_confirm {
            self.pending_rust_export_confirm = Some(PendingRustExportConfirm {
                script_id,
                expires_at: Instant::now() + Duration::from_millis(RUST_EXPORT_CONFIRM_WINDOW_MS),
            });
            return;
        }

        self.pending_rust_export_confirm = None;
        self.apply_rust_export(active_index, generated_rust);
    }

    pub(crate) fn confirm_and_execute_rust_export(&mut self) {
        self.pending_rust_export_confirm = None;
        let Some(active_index) = self.active_script_index() else {
            return;
        };
        let generated_rust = generate_rust_source_with_libraries(
            &self.scripts[active_index],
            &self.custom_blocks,
            &self.recordings,
        );
        self.apply_rust_export(active_index, generated_rust);
    }

    fn apply_rust_export(&mut self, active_index: usize, generated_rust: String) {
        let script_id = self.scripts[active_index].id.clone();
        if self.last_exported_rust_by_script_id.len() >= MAX_TRACKED_EXPORTED_RUST_ENTRIES
            && !self
                .last_exported_rust_by_script_id
                .contains_key(&script_id)
        {
            self.last_exported_rust_by_script_id
                .retain(|tracked_id, _| self.scripts.iter().any(|item| item.id == *tracked_id));
        }
        self.last_exported_rust_by_script_id
            .insert(script_id.clone(), generated_rust.clone());
        self.scripts[active_index].rust_source = generated_rust;
        self.scripts[active_index].mode = ScriptMode::AdvancedRust;
        self.sync_dirty_flag_against_last_synced(&script_id);
        self.show_toast(
            "Exported visual blocks to Rust and switched to Advanced Rust mode.",
            false,
        );
    }

    pub(crate) fn set_script_enabled_by_id(&mut self, script_id: &str, is_enabled: bool) {
        let Some(script_index) = self.scripts.iter().position(|item| item.id == script_id) else {
            return;
        };

        if !is_enabled {
            self.disable_single_script_safely(script_index);
            return;
        }

        let validation_report = inspect_script_validation_with_libraries(
            &self.scripts[script_index],
            &self.custom_blocks,
            &self.recordings,
        );
        if !validation_report.is_valid() {
            let first_reason = validation_report
                .issues
                .first()
                .map(|issue| issue.message.clone())
                .unwrap_or_else(|| "Validation failed.".to_string());
            self.show_toast(format!("Enable blocked: {first_reason}"), true);
            return;
        }

        self.scripts[script_index].is_enabled = true;
        self.scripts[script_index].touch_updated_timestamp();
        let updated_script = self.scripts[script_index].clone();

        match self.repository.save_script_with_libraries(
            &updated_script,
            &self.custom_blocks,
            &self.recordings,
        ) {
            Ok(_) => {
                self.dirty_script_ids.remove(&updated_script.id);
                self.last_synced_scripts_by_id
                    .insert(updated_script.id.clone(), updated_script.clone());
                let _ = self
                    .coordinator
                    .send_command(CoordinatorCommand::UpsertScript(updated_script));
                let _ = self
                    .coordinator
                    .send_command(CoordinatorCommand::SetScriptEnabled {
                        script_id: script_id.to_string(),
                        is_enabled: true,
                    });
            }
            Err(storage_error) => {
                self.scripts[script_index].is_enabled = false;
                self.show_toast(format!("Enable failed: {storage_error}"), true);
            }
        }
    }

    fn disable_single_script_safely(&mut self, script_index: usize) {
        let script_id = self.scripts[script_index].id.clone();
        let script_name = self.scripts[script_index].name.clone();
        let is_dirty = self.dirty_script_ids.contains(&script_id);

        self.scripts[script_index].is_enabled = false;
        if is_dirty {
            // Never commit an unfinished draft to disk or clear dirty state when turning a script OFF.
            self.persist_disabled_flag_on_synced_copy(&script_id);
            let _ = self
                .coordinator
                .send_command(CoordinatorCommand::SetScriptEnabled {
                    script_id,
                    is_enabled: false,
                });
            self.show_toast(
                format!("Disabled '{script_name}' (unsaved edits kept as draft)."),
                false,
            );
            return;
        }

        self.scripts[script_index].touch_updated_timestamp();
        let updated_script = self.scripts[script_index].clone();
        match self.repository.save_script_with_libraries(
            &updated_script,
            &self.custom_blocks,
            &self.recordings,
        ) {
            Ok(_) => {
                self.last_synced_scripts_by_id
                    .insert(updated_script.id.clone(), updated_script);
            }
            Err(save_error) => {
                warn!("Failed to persist disabled state for '{script_id}': {save_error}");
            }
        }
        let _ = self
            .coordinator
            .send_command(CoordinatorCommand::SetScriptEnabled {
                script_id,
                is_enabled: false,
            });
    }

    pub(crate) fn disable_all_scripts(&mut self) {
        let enabled_script_ids: Vec<String> = self
            .scripts
            .iter()
            .filter(|script| script.is_enabled)
            .map(|script| script.id.clone())
            .collect();

        for script_id in enabled_script_ids {
            let Some(script_index) = self.scripts.iter().position(|item| item.id == script_id)
            else {
                continue;
            };
            let is_dirty = self.dirty_script_ids.contains(&script_id);
            self.scripts[script_index].is_enabled = false;
            if is_dirty {
                self.persist_disabled_flag_on_synced_copy(&script_id);
                continue;
            }
            self.scripts[script_index].touch_updated_timestamp();
            let updated_script = self.scripts[script_index].clone();
            match self.repository.save_script_with_libraries(
                &updated_script,
                &self.custom_blocks,
                &self.recordings,
            ) {
                Ok(_) => {
                    self.last_synced_scripts_by_id
                        .insert(updated_script.id.clone(), updated_script);
                }
                Err(save_error) => {
                    warn!("Failed to persist disabled state for '{script_id}': {save_error}");
                }
            }
        }

        let _ = self
            .coordinator
            .send_command(CoordinatorCommand::DisableAllScripts);
        self.show_toast("All scripts disabled.", false);
    }

    fn persist_disabled_flag_on_synced_copy(&mut self, script_id: &str) {
        let persisted_copy = self
            .last_synced_scripts_by_id
            .get(script_id)
            .cloned()
            .or_else(|| self.repository.load_script(script_id).ok());
        let Some(mut persisted_script) = persisted_copy else {
            return;
        };
        persisted_script.is_enabled = false;
        persisted_script.touch_updated_timestamp();
        match self.repository.save_script_with_libraries(
            &persisted_script,
            &self.custom_blocks,
            &self.recordings,
        ) {
            Ok(_) => {
                self.last_synced_scripts_by_id
                    .insert(script_id.to_string(), persisted_script);
            }
            Err(save_error) => {
                warn!(
                    "Failed to persist disabled flag on saved copy of '{script_id}': {save_error}"
                );
            }
        }
    }

    pub(crate) fn create_script_from_modal(
        &mut self,
        name: String,
        is_selected_game_scope: bool,
        template_choice: NewScriptTemplateChoice,
        kill_switch_key: Option<KeyCode>,
    ) {
        let bounded_name = clamp_script_name(&name, "New Script");
        let scope = if is_selected_game_scope {
            TargetScope::SelectedGame(GameTargetRule::default())
        } else {
            TargetScope::Global
        };

        let new_script = match template_choice {
            NewScriptTemplateChoice::BuildingUpgradeTemplate => {
                let mut template_script = ScriptDocument::new_building_upgrade_template();
                template_script.id = ScriptDocument::generate_unique_id();
                template_script.name = bounded_name;
                template_script.target_scope = scope;
                template_script.kill_switch_key = kill_switch_key;
                template_script.is_enabled = false;
                template_script.touch_updated_timestamp();
                template_script
            }
            NewScriptTemplateChoice::VisualBlocks | NewScriptTemplateChoice::AdvancedRust => {
                let mut blank_script = ScriptDocument::new_blank(
                    bounded_name,
                    scope,
                    script_mode_for_template(template_choice),
                );
                blank_script.kill_switch_key = kill_switch_key;
                blank_script
            }
        };

        self.register_newly_created_script(new_script, "");
    }

    pub(crate) fn sync_target_change_for_active_script(
        &mut self,
        active_index: usize,
        toast_message: String,
    ) {
        let script_id = self.scripts[active_index].id.clone();
        let was_already_dirty = self.dirty_script_ids.contains(&script_id);
        let can_auto_save = self.active_tab == WorkbenchTab::Active
            && !was_already_dirty
            && inspect_script_validation_with_libraries(
                &self.scripts[active_index],
                &self.custom_blocks,
                &self.recordings,
            )
            .is_valid();

        if can_auto_save {
            self.scripts[active_index].touch_updated_timestamp();
            let updated_script = self.scripts[active_index].clone();
            if self
                .repository
                .save_script_with_libraries(&updated_script, &self.custom_blocks, &self.recordings)
                .is_ok()
            {
                self.dirty_script_ids.remove(&script_id);
                self.last_synced_scripts_by_id
                    .insert(script_id.clone(), updated_script.clone());
                let _ = self
                    .coordinator
                    .send_command(CoordinatorCommand::UpsertScript(updated_script));
            } else {
                self.mark_script_dirty(&script_id);
            }
        } else {
            self.sync_dirty_flag_against_last_synced(&script_id);
        }
        self.show_toast(toast_message, false);
    }

    pub(crate) fn duplicate_script_by_id(&mut self, script_id: &str) {
        self.cancel_active_key_capture();
        let Some(source_script) = self
            .scripts
            .iter()
            .find(|item| item.id == script_id)
            .cloned()
        else {
            return;
        };
        let mut duplicated_script = source_script;
        duplicated_script.id = ScriptDocument::generate_unique_id();
        duplicated_script.name = format_duplicated_script_name(&duplicated_script.name);
        duplicated_script.is_enabled = false;
        duplicated_script.touch_updated_timestamp();
        let new_script_id = duplicated_script.id.clone();

        if self
            .repository
            .save_script_with_libraries(&duplicated_script, &self.custom_blocks, &self.recordings)
            .is_ok()
        {
            self.last_synced_scripts_by_id
                .insert(new_script_id.clone(), duplicated_script.clone());
            let _ = self
                .coordinator
                .send_command(CoordinatorCommand::UpsertScript(duplicated_script.clone()));
        } else {
            self.mark_script_dirty(&new_script_id);
        }

        self.scripts.push(duplicated_script);
        self.selected_script_id = Some(new_script_id);
        self.pending_rust_export_confirm = None;
        self.persist_settings_quietly();
    }

    pub(crate) fn delete_script_by_id(&mut self, script_id: &str) {
        self.cancel_active_key_capture();
        let Some(position) = self.scripts.iter().position(|item| item.id == script_id) else {
            return;
        };
        let mut removed_script = self.scripts.remove(position);
        removed_script.is_enabled = false;
        self.dirty_script_ids.remove(script_id);
        self.last_synced_scripts_by_id.remove(script_id);
        self.visual_history_by_script_id.remove(script_id);
        self.last_exported_rust_by_script_id.remove(script_id);
        if self
            .pending_rust_export_confirm
            .as_ref()
            .is_some_and(|pending| pending.script_id == script_id)
        {
            self.pending_rust_export_confirm = None;
        }
        self.block_drag_state.active_drag = None;

        let _ = self.repository.delete_script(script_id);
        let _ = self
            .coordinator
            .send_command(CoordinatorCommand::RemoveScript {
                script_id: script_id.to_string(),
            });

        if self.selected_script_id.as_deref() == Some(script_id) {
            self.selected_script_id = self.scripts.first().map(|script| script.id.clone());
        }
        self.persist_settings_quietly();

        self.status_toast = None;
        self.last_deleted_custom_block = None;
        self.last_deleted_script = Some(DeletedScriptUndoEntry {
            script: removed_script,
            original_index: position,
            expires_at: Instant::now() + Duration::from_millis(DELETE_UNDO_TOAST_DURATION_MS),
        });
    }
}

pub(crate) fn scripts_have_same_editable_content(
    left: &ScriptDocument,
    right: &ScriptDocument,
) -> bool {
    left.name == right.name
        && left.description == right.description
        && left.mode == right.mode
        && left.is_enabled == right.is_enabled
        && left.target_scope == right.target_scope
        && left.kill_switch_key == right.kill_switch_key
        && left.arm_toggle_key == right.arm_toggle_key
        && left.intercept_trigger_input == right.intercept_trigger_input
        && left.visual_program == right.visual_program
        && left.rust_source == right.rust_source
}

pub(crate) fn format_duplicated_script_name(original_name: &str) -> String {
    let trimmed_name = original_name.trim();
    if trimmed_name.is_empty() {
        return format!("Script{DUPLICATE_NAME_SUFFIX}");
    }
    let suffix_char_count = DUPLICATE_NAME_SUFFIX.chars().count();
    let max_prefix_chars = MAX_SCRIPT_NAME_CHARS.saturating_sub(suffix_char_count);
    let truncated_prefix: String = trimmed_name.chars().take(max_prefix_chars).collect();
    format!("{}{DUPLICATE_NAME_SUFFIX}", truncated_prefix.trim_end())
}

pub(crate) fn has_customized_rust_source(
    script: &ScriptDocument,
    generated_rust: &str,
    last_exported_rust: Option<&str>,
) -> bool {
    let current_source = script.rust_source.as_str();
    if current_source.trim().is_empty() {
        return false;
    }
    if current_source == ScriptDocument::default_rust_starter_source() {
        return false;
    }
    if current_source == generated_rust {
        return false;
    }
    if last_exported_rust.is_some_and(|exported| exported == current_source) {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{
        format_duplicated_script_name, has_customized_rust_source,
        scripts_have_same_editable_content,
    };
    use crate::models::validation::MAX_SCRIPT_NAME_CHARS;
    use crate::models::{ScriptDocument, ScriptMode, TargetScope};

    #[test]
    fn duplicated_script_name_truncates_cleanly_within_max_chars() {
        assert_eq!(
            format_duplicated_script_name("Rapid Clicker"),
            "Rapid Clicker (Copy)"
        );
        let long_name = "A".repeat(MAX_SCRIPT_NAME_CHARS);
        let duplicated = format_duplicated_script_name(&long_name);
        assert_eq!(duplicated.chars().count(), MAX_SCRIPT_NAME_CHARS);
        assert!(duplicated.ends_with(" (Copy)"));

        let unicode_long_name = "⚡".repeat(MAX_SCRIPT_NAME_CHARS);
        let unicode_duplicated = format_duplicated_script_name(&unicode_long_name);
        assert_eq!(unicode_duplicated.chars().count(), MAX_SCRIPT_NAME_CHARS);
        assert!(unicode_duplicated.ends_with(" (Copy)"));
    }

    #[test]
    fn export_confirmation_detects_custom_rust_code_only_when_diverged() {
        let mut script =
            ScriptDocument::new_blank("Test", TargetScope::Global, ScriptMode::VisualBlocks);
        let generated = "pub fn run_script() { /* generated */ }";
        assert!(!has_customized_rust_source(&script, generated, None));

        script.rust_source = generated.to_string();
        assert!(!has_customized_rust_source(&script, generated, None));

        let prior_export = "pub fn run_script() { /* old generated */ }";
        script.rust_source = prior_export.to_string();
        assert!(!has_customized_rust_source(
            &script,
            generated,
            Some(prior_export)
        ));

        script.rust_source = "pub fn run_script() { /* hand-written */ }".to_string();
        assert!(has_customized_rust_source(
            &script,
            generated,
            Some(prior_export)
        ));
    }

    #[test]
    fn editable_content_equality_ignores_timestamps() {
        let original =
            ScriptDocument::new_blank("Alpha", TargetScope::Global, ScriptMode::VisualBlocks);
        let mut cloned = original.clone();
        cloned.updated_at_unix_ms = original.updated_at_unix_ms.saturating_add(9_999);
        assert!(scripts_have_same_editable_content(&original, &cloned));

        cloned.name = "Beta".to_string();
        assert!(!scripts_have_same_editable_content(&original, &cloned));
    }
}
