use std::time::{Duration, Instant};

use crate::linux::RecordingStopReason;
use crate::models::validation::MAX_BLOCKS_PER_SCRIPT;
use crate::models::{
    BlockId, CoordinatorCommand, RecordedClip, StatementBlock, StatementKind,
    convert_events_to_statements, lookup_recorded_clip,
};
use crate::ui::app::ClickForgeWorkbenchApp;
use crate::ui::recorder_modal::{
    RECORDER_COUNTDOWN_SECS, RecorderModalAction, RecorderOutputMode, RecorderPhase,
};
use crate::ui::screen_pick_overlay::ScreenPickOutcome;

impl ClickForgeWorkbenchApp {
    pub(crate) fn open_recorder_modal(&mut self) {
        self.cancel_active_key_capture();
        let kill_switch = self
            .active_script_index()
            .and_then(|index| self.scripts[index].kill_switch_key);
        self.recorder_modal_state
            .open_for_new_recording(self.recordings.len(), kill_switch);
    }

    pub(crate) fn poll_recorder_lifecycle(&mut self) {
        if matches!(
            self.recorder_modal_state.phase,
            RecorderPhase::Countdown { ends_at } if Instant::now() >= ends_at
        ) {
            self.begin_evdev_recording_now();
            return;
        }
        if matches!(self.recorder_modal_state.phase, RecorderPhase::Recording)
            && let Some(_stop_reason) = self.input_recorder.pending_auto_stop_reason()
        {
            self.finish_evdev_recording();
        }
    }

    pub(crate) fn apply_recorder_modal_actions(&mut self, actions: Vec<RecorderModalAction>) {
        for action in actions {
            match action {
                RecorderModalAction::StartRequested => {
                    self.recorder_modal_state.last_error = None;
                    if self.recorder_modal_state.use_countdown {
                        self.recorder_modal_state.phase = RecorderPhase::Countdown {
                            ends_at: Instant::now() + Duration::from_secs(RECORDER_COUNTDOWN_SECS),
                        };
                    } else {
                        self.begin_evdev_recording_now();
                    }
                }
                RecorderModalAction::StopRequested => {
                    self.finish_evdev_recording();
                }
                RecorderModalAction::DiscardCaptured => {
                    if self.input_recorder.is_recording() {
                        let _ = self.input_recorder.stop_and_drain();
                    }
                    self.recorder_modal_state.phase = RecorderPhase::Setup;
                    self.recorder_modal_state.last_error = None;
                }
                RecorderModalAction::SaveAndInsert {
                    name,
                    events,
                    output_mode,
                } => {
                    self.save_and_insert_recording(name, events, output_mode);
                }
                RecorderModalAction::InsertSavedClip(recording_id) => {
                    self.insert_saved_recording_clip(&recording_id);
                }
                RecorderModalAction::UnpackSavedClip(recording_id) => {
                    self.unpack_saved_recording_as_blocks(&recording_id);
                }
                RecorderModalAction::DeleteSavedClip(recording_id) => {
                    self.delete_saved_recording(&recording_id);
                }
                RecorderModalAction::CloseModal => {
                    if !matches!(self.recorder_modal_state.phase, RecorderPhase::Recording) {
                        self.recorder_modal_state.is_open = false;
                        self.recorder_modal_state.phase = RecorderPhase::Setup;
                        self.recorder_modal_state.last_error = None;
                    }
                }
            }
        }
    }

    fn begin_evdev_recording_now(&mut self) {
        let kill_switch = self
            .active_script_index()
            .and_then(|index| self.scripts[index].kill_switch_key);
        let options = self.recorder_modal_state.options;
        let stop_key = self.recorder_modal_state.stop_key;
        self.input_recorder
            .start(options, Some(stop_key), kill_switch);
        self.recorder_modal_state.phase = RecorderPhase::Recording;
        self.recorder_modal_state.last_error = None;
    }

    fn finish_evdev_recording(&mut self) {
        let (events, stop_reason) = self.input_recorder.stop_and_drain();
        if events.is_empty() {
            self.recorder_modal_state.phase = RecorderPhase::Setup;
            self.recorder_modal_state.last_error =
                Some("No physical input events were captured.".to_string());
            if stop_reason == RecordingStopReason::KillSwitch {
                self.show_toast("Recording aborted via Kill-Switch.", true);
            }
            return;
        }
        self.recorder_modal_state.phase = RecorderPhase::Review {
            events,
            stop_reason,
        };
        self.recorder_modal_state.last_error = None;
    }

    fn save_and_insert_recording(
        &mut self,
        name: String,
        events: Vec<clickforge_sdk::RecordedInputEvent>,
        output_mode: RecorderOutputMode,
    ) {
        if output_mode == RecorderOutputMode::EditableBlocks {
            self.insert_events_as_editable_blocks(&name, &events);
            self.recorder_modal_state.is_open = false;
            self.recorder_modal_state.phase = RecorderPhase::Setup;
            return;
        }

        let clip = RecordedClip::from_events(name.clone(), String::new(), events);
        match self.recording_repository.upsert(&clip) {
            Ok(updated_recordings) => {
                self.recordings = updated_recordings.clone();
                let _ = self
                    .coordinator
                    .send_command(CoordinatorCommand::SyncRecordings(updated_recordings));
                self.insert_saved_recording_clip(&clip.id);
                self.recorder_modal_state.is_open = false;
                self.recorder_modal_state.phase = RecorderPhase::Setup;
                self.show_toast(
                    format!("Saved recording '{name}' ({} events).", clip.events.len()),
                    false,
                );
            }
            Err(storage_error) => {
                self.recorder_modal_state.last_error =
                    Some(format!("Failed saving recording: {storage_error}"));
            }
        }
    }

    fn insert_saved_recording_clip(&mut self, recording_id: &str) {
        let Some(active_index) = self.active_script_index() else {
            self.show_toast("Select a script before inserting a recording.", true);
            return;
        };
        let Some(clip) = lookup_recorded_clip(&self.recordings, recording_id).cloned() else {
            self.show_toast("Recording clip was not found.", true);
            return;
        };
        let script = &mut self.scripts[active_index];
        let before_program = script.visual_program.clone();
        script
            .visual_program
            .append_root_block(clip.to_statement_kind());
        let script_id = script.id.clone();
        let current_count = script.visual_program.total_block_count();
        self.record_visual_program_undo_snapshot(&script_id, before_program, current_count, false);
        self.sync_dirty_flag_against_last_synced(&script_id);
        self.show_toast(format!("Inserted recording '{}'.", clip.name), false);
    }

    fn unpack_saved_recording_as_blocks(&mut self, recording_id: &str) {
        let Some(clip) = lookup_recorded_clip(&self.recordings, recording_id).cloned() else {
            self.show_toast("Recording clip was not found.", true);
            return;
        };
        self.insert_events_as_editable_blocks(&clip.name, &clip.events);
    }

    fn insert_events_as_editable_blocks(
        &mut self,
        label: &str,
        events: &[clickforge_sdk::RecordedInputEvent],
    ) {
        let Some(active_index) = self.active_script_index() else {
            self.show_toast("Select a script before converting a recording.", true);
            return;
        };
        let script = &mut self.scripts[active_index];
        let before_program = script.visual_program.clone();
        let remaining_budget =
            MAX_BLOCKS_PER_SCRIPT.saturating_sub(script.visual_program.total_block_count());
        let mut next_id = script.visual_program.next_block_id;
        let (converted_blocks, was_truncated) =
            convert_events_to_statements(events, remaining_budget, &mut next_id);
        script.visual_program.next_block_id = next_id;
        let inserted_count = converted_blocks.len();
        script.visual_program.statements.extend(converted_blocks);
        let script_id = script.id.clone();
        let current_count = script.visual_program.total_block_count();
        self.record_visual_program_undo_snapshot(&script_id, before_program, current_count, false);
        self.sync_dirty_flag_against_last_synced(&script_id);
        let suffix = if was_truncated {
            " (truncated at 500-block script limit)"
        } else {
            ""
        };
        self.show_toast(
            format!("Converted '{label}' into {inserted_count} block(s){suffix}."),
            was_truncated,
        );
    }

    pub(crate) fn unpack_recording_block_in_place(
        &mut self,
        block_id: BlockId,
        recording_id: &str,
    ) {
        let Some(active_index) = self.active_script_index() else {
            return;
        };
        let Some(clip) = lookup_recorded_clip(&self.recordings, recording_id).cloned() else {
            self.show_toast("Recording clip was not found.", true);
            return;
        };
        let script = &mut self.scripts[active_index];
        let before_program = script.visual_program.clone();
        let remaining_budget = MAX_BLOCKS_PER_SCRIPT
            .saturating_sub(script.visual_program.total_block_count())
            .saturating_add(1);
        let mut next_id = script.visual_program.next_block_id;
        let (converted_blocks, was_truncated) =
            convert_events_to_statements(&clip.events, remaining_budget, &mut next_id);
        script.visual_program.next_block_id = next_id;
        let unpacked_count = converted_blocks.len();
        if replace_block_inline(
            &mut script.visual_program.statements,
            block_id,
            converted_blocks,
        ) {
            let script_id = script.id.clone();
            let current_count = script.visual_program.total_block_count();
            self.record_visual_program_undo_snapshot(
                &script_id,
                before_program,
                current_count,
                false,
            );
            self.sync_dirty_flag_against_last_synced(&script_id);
            let suffix = if was_truncated {
                " (truncated at 500-block limit)"
            } else {
                ""
            };
            self.show_toast(
                format!(
                    "Unpacked '{}' into {unpacked_count} editable block(s){suffix}.",
                    clip.name
                ),
                was_truncated,
            );
        }
    }

    fn delete_saved_recording(&mut self, recording_id: &str) {
        match self.recording_repository.delete(recording_id) {
            Ok(updated_recordings) => {
                self.recordings = updated_recordings.clone();
                let _ = self
                    .coordinator
                    .send_command(CoordinatorCommand::SyncRecordings(updated_recordings));
                self.show_toast("Deleted recording clip.", false);
            }
            Err(storage_error) => {
                self.recorder_modal_state.last_error =
                    Some(format!("Failed deleting recording: {storage_error}"));
            }
        }
    }

    pub(crate) fn apply_screen_pick_outcome(&mut self, outcome: ScreenPickOutcome) {
        match outcome {
            ScreenPickOutcome::Cancelled => {
                self.show_toast("Screen position pick cancelled.", false);
            }
            ScreenPickOutcome::Failed(error_text) => {
                self.show_toast(format!("Pick failed: {error_text}"), true);
            }
            ScreenPickOutcome::Picked {
                block_id,
                x_px,
                y_px,
            } => {
                let Some(active_index) = self.active_script_index() else {
                    return;
                };
                let script = &mut self.scripts[active_index];
                let before_program = script.visual_program.clone();
                let Some(block) = script.visual_program.find_block_mut(block_id) else {
                    return;
                };
                let did_apply = match &mut block.kind {
                    StatementKind::MouseMoveTo {
                        x_px: dst_x,
                        y_px: dst_y,
                    }
                    | StatementKind::MouseClickAt {
                        x_px: dst_x,
                        y_px: dst_y,
                        ..
                    }
                    | StatementKind::HoldInputAndClickAt {
                        x_px: dst_x,
                        y_px: dst_y,
                        ..
                    } => {
                        *dst_x = x_px;
                        *dst_y = y_px;
                        true
                    }
                    _ => false,
                };
                if did_apply {
                    let script_id = script.id.clone();
                    let current_count = script.visual_program.total_block_count();
                    self.record_visual_program_undo_snapshot(
                        &script_id,
                        before_program,
                        current_count,
                        false,
                    );
                    self.sync_dirty_flag_against_last_synced(&script_id);
                    self.show_toast(format!("Picked screen position ({x_px}, {y_px})."), false);
                }
            }
        }
    }
}

fn replace_block_inline(
    statements: &mut Vec<StatementBlock>,
    target_block_id: BlockId,
    replacement_blocks: Vec<StatementBlock>,
) -> bool {
    if let Some(pos) = statements
        .iter()
        .position(|block| block.id == target_block_id)
    {
        statements.splice(pos..=pos, replacement_blocks);
        return true;
    }
    for block in statements {
        let replaced = match &mut block.kind {
            StatementKind::IfThen { then_blocks, .. } => {
                replace_block_inline(then_blocks, target_block_id, replacement_blocks.clone())
            }
            StatementKind::IfThenElse {
                then_blocks,
                else_blocks,
                ..
            } => {
                replace_block_inline(then_blocks, target_block_id, replacement_blocks.clone())
                    || replace_block_inline(
                        else_blocks,
                        target_block_id,
                        replacement_blocks.clone(),
                    )
            }
            StatementKind::WhileCondition { body_blocks, .. }
            | StatementKind::RepeatCount { body_blocks, .. } => {
                replace_block_inline(body_blocks, target_block_id, replacement_blocks.clone())
            }
            _ => false,
        };
        if replaced {
            return true;
        }
    }
    false
}
