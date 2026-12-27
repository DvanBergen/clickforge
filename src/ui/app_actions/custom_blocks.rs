use std::time::{Duration, Instant};

use crate::models::{
    CoordinatorCommand, CustomBlockDefinition, MAX_CUSTOM_BLOCKS, StatementBlock, StatementKind,
    inspect_script_validation_with_libraries, lookup_custom_block,
};
use crate::ui::app::{ClickForgeWorkbenchApp, DeletedCustomBlockUndoEntry};
use crate::ui::app_actions::DELETE_UNDO_TOAST_DURATION_MS;
use crate::ui::custom_block_modal::CustomBlockModalAction;

impl ClickForgeWorkbenchApp {
    pub(crate) fn apply_custom_block_modal_actions(
        &mut self,
        actions: Vec<CustomBlockModalAction>,
    ) {
        for action in actions {
            match action {
                CustomBlockModalAction::SaveCustomBlock(definition) => {
                    self.save_custom_block_definition(definition);
                }
            }
        }
    }

    pub(crate) fn open_custom_block_modal_for_new(&mut self) {
        if !self.ensure_custom_block_capacity() {
            return;
        }
        self.cancel_active_key_capture();
        self.custom_block_modal_state
            .open_new_blank(self.custom_blocks.len());
    }

    pub(crate) fn open_custom_block_modal_for_edit(&mut self, custom_block_id: &str) {
        let Some(definition) = lookup_custom_block(&self.custom_blocks, custom_block_id).cloned()
        else {
            self.show_toast("Custom tile no longer exists.", true);
            return;
        };
        self.cancel_active_key_capture();
        self.custom_block_modal_state.open_edit(&definition);
    }

    pub(crate) fn open_custom_block_modal_for_statements(
        &mut self,
        suggested_name: String,
        statements: Vec<StatementBlock>,
    ) {
        if !self.ensure_custom_block_capacity() {
            return;
        }
        if statements.is_empty() {
            self.show_toast(
                "Add at least one block before saving as a custom tile.",
                true,
            );
            return;
        }
        self.cancel_active_key_capture();
        self.custom_block_modal_state
            .open_from_statements(suggested_name, statements);
    }

    pub(crate) fn ensure_custom_block_capacity(&mut self) -> bool {
        if self.custom_blocks.len() < MAX_CUSTOM_BLOCKS {
            return true;
        }
        self.show_toast(
            format!(
                "Custom tile library limit ({MAX_CUSTOM_BLOCKS}) reached. Delete a tile before creating another."
            ),
            true,
        );
        false
    }

    pub(crate) fn save_custom_block_definition(&mut self, definition: CustomBlockDefinition) {
        let tile_id = definition.id.clone();
        let tile_name = definition.name.clone();
        match self.custom_block_repository.upsert(&definition) {
            Ok(updated_library) => {
                self.custom_blocks = updated_library;
                self.refresh_cached_custom_block_names_in_custom_blocks(&tile_id, &tile_name);
                self.refresh_cached_custom_block_names_in_scripts(&tile_id, &tile_name);
                let _ = self
                    .coordinator
                    .send_command(CoordinatorCommand::SyncCustomBlocks(
                        self.custom_blocks.clone(),
                    ));
                self.show_toast(format!("Saved custom tile '{tile_name}'."), false);
            }
            Err(storage_error) => {
                self.show_toast(format!("Save tile failed: {storage_error}"), true);
            }
        }
    }

    pub(crate) fn delete_custom_block_by_id(&mut self, custom_block_id: &str) {
        let Some(original_index) = self
            .custom_blocks
            .iter()
            .position(|definition| definition.id == custom_block_id)
        else {
            return;
        };
        let removed_definition = self.custom_blocks[original_index].clone();
        let tile_name = removed_definition.name.clone();
        let dependent_tile_names: Vec<String> = self
            .custom_blocks
            .iter()
            .filter(|entry| entry.id != custom_block_id)
            .filter(|entry| {
                entry
                    .referenced_custom_block_ids()
                    .iter()
                    .any(|referenced_id| referenced_id == custom_block_id)
            })
            .map(|entry| entry.name.clone())
            .collect();

        match self.custom_block_repository.delete(custom_block_id) {
            Ok(updated_library) => {
                self.custom_blocks = updated_library;
                let _ = self
                    .coordinator
                    .send_command(CoordinatorCommand::SyncCustomBlocks(
                        self.custom_blocks.clone(),
                    ));
                let affected_script_count = self
                    .scripts
                    .iter()
                    .filter(|script| {
                        script
                            .visual_program
                            .referenced_custom_block_ids()
                            .iter()
                            .any(|referenced_id| referenced_id == custom_block_id)
                    })
                    .count();
                self.status_toast = None;
                self.last_deleted_script = None;
                self.last_deleted_custom_block = Some(DeletedCustomBlockUndoEntry {
                    definition: removed_definition,
                    original_index,
                    affected_script_count,
                    expires_at: Instant::now()
                        + Duration::from_millis(DELETE_UNDO_TOAST_DURATION_MS),
                });
            }
            Err(storage_error) => {
                if !dependent_tile_names.is_empty() {
                    self.show_toast(
                        format!(
                            "Cannot delete '{tile_name}': still used by tile(s) {}.",
                            dependent_tile_names.join(", ")
                        ),
                        true,
                    );
                } else {
                    self.show_toast(format!("Delete tile failed: {storage_error}"), true);
                }
            }
        }
    }

    pub(crate) fn restore_last_deleted_custom_block(&mut self) {
        let Some(deleted_entry) = self.last_deleted_custom_block.take() else {
            return;
        };
        let restored_definition = deleted_entry.definition;
        let restored_name = restored_definition.name.clone();
        let insert_index = deleted_entry.original_index.min(self.custom_blocks.len());

        let mut candidate_library = self.custom_blocks.clone();
        candidate_library.insert(insert_index, restored_definition.clone());
        match self.custom_block_repository.save_all(&candidate_library) {
            Ok(()) => {
                self.custom_blocks = candidate_library;
                let _ = self
                    .coordinator
                    .send_command(CoordinatorCommand::SyncCustomBlocks(
                        self.custom_blocks.clone(),
                    ));
                self.show_toast(format!("Restored custom tile '{restored_name}'."), false);
            }
            Err(_) => match self.custom_block_repository.upsert(&restored_definition) {
                Ok(updated_library) => {
                    self.custom_blocks = updated_library;
                    let _ = self
                        .coordinator
                        .send_command(CoordinatorCommand::SyncCustomBlocks(
                            self.custom_blocks.clone(),
                        ));
                    self.show_toast(format!("Restored custom tile '{restored_name}'."), false);
                }
                Err(storage_error) => {
                    self.show_toast(format!("Restore custom tile failed: {storage_error}"), true);
                }
            },
        }
    }

    fn refresh_cached_custom_block_names_in_custom_blocks(
        &mut self,
        custom_block_id: &str,
        updated_name: &str,
    ) {
        let did_any_tile_change = propagate_cached_name_in_custom_blocks(
            &mut self.custom_blocks,
            custom_block_id,
            updated_name,
        );
        if did_any_tile_change {
            let _ = self.custom_block_repository.save_all(&self.custom_blocks);
        }
    }

    fn refresh_cached_custom_block_names_in_scripts(
        &mut self,
        custom_block_id: &str,
        updated_name: &str,
    ) {
        let custom_blocks_snapshot = self.custom_blocks.clone();
        let recordings_snapshot = self.recordings.clone();
        for script in &mut self.scripts {
            let did_rename = update_cached_custom_block_name_in_slice(
                &mut script.visual_program.statements,
                custom_block_id,
                updated_name,
            );
            if !did_rename {
                continue;
            }
            let is_clean_and_valid = !self.dirty_script_ids.contains(&script.id)
                && inspect_script_validation_with_libraries(
                    script,
                    &custom_blocks_snapshot,
                    &recordings_snapshot,
                )
                .is_valid();
            if is_clean_and_valid {
                script.touch_updated_timestamp();
                if self
                    .repository
                    .save_script_with_libraries(
                        script,
                        &custom_blocks_snapshot,
                        &recordings_snapshot,
                    )
                    .is_ok()
                {
                    self.last_synced_scripts_by_id
                        .insert(script.id.clone(), script.clone());
                    let _ = self
                        .coordinator
                        .send_command(CoordinatorCommand::UpsertScript(script.clone()));
                }
            }
        }
    }
}

pub(crate) fn propagate_cached_name_in_custom_blocks(
    custom_blocks: &mut [CustomBlockDefinition],
    target_custom_block_id: &str,
    updated_name: &str,
) -> bool {
    let mut did_any_tile_change = false;
    for definition in custom_blocks {
        if definition.id == target_custom_block_id {
            continue;
        }
        let did_tile_change = update_cached_custom_block_name_in_slice(
            &mut definition.statements,
            target_custom_block_id,
            updated_name,
        );
        if did_tile_change {
            definition.touch_updated_timestamp();
            did_any_tile_change = true;
        }
    }
    did_any_tile_change
}

fn update_cached_custom_block_name_in_slice(
    statements: &mut [StatementBlock],
    target_custom_block_id: &str,
    updated_name: &str,
) -> bool {
    let mut did_change = false;
    for block in statements {
        match &mut block.kind {
            StatementKind::RunCustomBlock {
                custom_block_id,
                cached_name,
            } if custom_block_id == target_custom_block_id && cached_name != updated_name => {
                *cached_name = updated_name.to_string();
                did_change = true;
            }
            StatementKind::IfThen { then_blocks, .. } => {
                did_change |= update_cached_custom_block_name_in_slice(
                    then_blocks,
                    target_custom_block_id,
                    updated_name,
                );
            }
            StatementKind::IfThenElse {
                then_blocks,
                else_blocks,
                ..
            } => {
                did_change |= update_cached_custom_block_name_in_slice(
                    then_blocks,
                    target_custom_block_id,
                    updated_name,
                );
                did_change |= update_cached_custom_block_name_in_slice(
                    else_blocks,
                    target_custom_block_id,
                    updated_name,
                );
            }
            StatementKind::WhileCondition { body_blocks, .. }
            | StatementKind::RepeatCount { body_blocks, .. } => {
                did_change |= update_cached_custom_block_name_in_slice(
                    body_blocks,
                    target_custom_block_id,
                    updated_name,
                );
            }
            _ => {}
        }
    }
    did_change
}

#[cfg(test)]
mod tests {
    use clickforge_sdk::{InputTrigger, MouseButton};

    use super::{propagate_cached_name_in_custom_blocks, update_cached_custom_block_name_in_slice};
    use crate::models::{
        BlockId, ConditionExpr, CustomBlockColor, CustomBlockDefinition, StatementBlock,
        StatementKind,
    };

    #[test]
    fn update_cached_custom_block_name_updates_nested_references_recursively() {
        let mut statements = vec![StatementBlock {
            id: BlockId(1),
            kind: StatementKind::IfThenElse {
                condition: ConditionExpr::IsInputPressed {
                    input: InputTrigger::Mouse(MouseButton::Left),
                },
                then_blocks: vec![StatementBlock {
                    id: BlockId(2),
                    kind: StatementKind::RunCustomBlock {
                        custom_block_id: "tile-1".to_string(),
                        cached_name: "Old Name".to_string(),
                    },
                }],
                else_blocks: vec![StatementBlock {
                    id: BlockId(3),
                    kind: StatementKind::RunCustomBlock {
                        custom_block_id: "tile-other".to_string(),
                        cached_name: "Unchanged".to_string(),
                    },
                }],
            },
        }];

        let did_change =
            update_cached_custom_block_name_in_slice(&mut statements, "tile-1", "New Name");
        assert!(did_change);

        if let StatementKind::IfThenElse {
            then_blocks,
            else_blocks,
            ..
        } = &statements[0].kind
        {
            assert!(matches!(
                &then_blocks[0].kind,
                StatementKind::RunCustomBlock { cached_name, .. } if cached_name == "New Name"
            ));
            assert!(matches!(
                &else_blocks[0].kind,
                StatementKind::RunCustomBlock { cached_name, .. } if cached_name == "Unchanged"
            ));
        } else {
            panic!("expected IfThenElse container");
        }
    }

    #[test]
    fn propagate_cached_name_updates_other_custom_tiles_that_call_renamed_tile() {
        let mut leaf_tile = CustomBlockDefinition::from_statements(
            "Renamed Leaf",
            "",
            CustomBlockColor::Coral,
            vec![StatementBlock {
                id: BlockId(1),
                kind: StatementKind::DoNothing,
            }],
        );
        leaf_tile.id = "tile-leaf".to_string();

        let mut parent_tile = CustomBlockDefinition::from_statements(
            "Parent Combo",
            "",
            CustomBlockColor::Blue,
            vec![StatementBlock {
                id: BlockId(1),
                kind: StatementKind::RunCustomBlock {
                    custom_block_id: "tile-leaf".to_string(),
                    cached_name: "Old Leaf".to_string(),
                },
            }],
        );
        parent_tile.id = "tile-parent".to_string();

        let mut library = vec![leaf_tile, parent_tile];
        let did_change =
            propagate_cached_name_in_custom_blocks(&mut library, "tile-leaf", "Renamed Leaf");
        assert!(did_change);
        assert!(matches!(
            &library[1].statements[0].kind,
            StatementKind::RunCustomBlock { cached_name, .. } if cached_name == "Renamed Leaf"
        ));
    }
}
