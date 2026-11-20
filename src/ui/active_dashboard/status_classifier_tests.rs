use std::collections::{HashMap, HashSet};

use clickforge_sdk::{InputTrigger, KeyCode, MouseButton};

use super::*;
use crate::models::{GameTargetRule, StatementKind, TargetMatchMode, inspect_script_validation};

fn make_valid_enabled_script() -> ScriptDocument {
    let mut script = ScriptDocument::new_building_upgrade_template();
    script.is_enabled = true;
    script
}

fn make_snapshot_with_status(
    status: ScriptRuntimeStatus,
    is_emergency_stopped: bool,
    is_uinput_ready: bool,
) -> CoordinatorSnapshot {
    let mut snapshot = CoordinatorSnapshot {
        is_emergency_stopped,
        script_statuses: vec![status],
        ..CoordinatorSnapshot::default()
    };
    snapshot.input_status.is_uinput_ready = is_uinput_ready;
    snapshot
}

#[test]
fn classifies_running_armed_waiting_arm_toggle_off_and_emergency_stop() {
    let mut script = make_valid_enabled_script();
    let validation = inspect_script_validation(&script);

    let mut running_status = ScriptRuntimeStatus::disabled(&script.id);
    running_status.phase = ScriptExecutionPhase::Running;
    running_status.is_focus_matched = true;
    running_status.is_armed_by_toggle = true;
    running_status.total_actions_emitted = 14;
    running_status.last_sampled_delay_ms = Some(58);
    let running_snapshot = make_snapshot_with_status(running_status, false, true);
    let running_info =
        classify_script_live_status(&script, None, false, &validation, &running_snapshot);
    assert_eq!(running_info.card_label, "RUNNING");
    assert_eq!(running_info.compact_label, "RUNNING");
    assert!(running_info.explanation.contains("14 actions sent"));
    assert!(running_info.explanation.contains("58 ms"));

    let mut armed_status = ScriptRuntimeStatus::disabled(&script.id);
    armed_status.phase = ScriptExecutionPhase::Armed;
    armed_status.is_focus_matched = true;
    armed_status.is_armed_by_toggle = true;
    armed_status.is_intercept_grab_active = true;
    let armed_snapshot = make_snapshot_with_status(armed_status, false, true);
    let armed_info =
        classify_script_live_status(&script, None, false, &validation, &armed_snapshot);
    assert_eq!(armed_info.card_label, "ARMED & READY");
    assert_eq!(armed_info.compact_label, "ARMED");
    assert!(armed_info.explanation.contains("Intercept ON"));

    script.visual_program.trigger = TriggerBlock::WhileInputHeld {
        trigger_input: InputTrigger::Mouse(MouseButton::Left),
        additional_held_inputs: vec![InputTrigger::Key(KeyCode::LeftShift)],
    };
    let chord_armed_info =
        classify_script_live_status(&script, None, false, &validation, &armed_snapshot);
    assert!(
        chord_armed_info
            .explanation
            .contains("Hold Left Mouse + Left Shift to fire")
    );

    let mut disarmed_status = ScriptRuntimeStatus::disabled(&script.id);
    disarmed_status.phase = ScriptExecutionPhase::Disabled;
    disarmed_status.is_focus_matched = true;
    disarmed_status.is_armed_by_toggle = false;
    let disarmed_snapshot = make_snapshot_with_status(disarmed_status, false, true);
    let disarmed_info =
        classify_script_live_status(&script, None, false, &validation, &disarmed_snapshot);
    assert_eq!(disarmed_info.card_label, "ARM TOGGLE OFF");
    assert_eq!(disarmed_info.compact_label, "ARM OFF");
    assert!(disarmed_info.explanation.contains("F6"));

    script.target_scope = TargetScope::SelectedGame(GameTargetRule {
        display_name: "Here Comes the Horde".to_string(),
        match_mode: TargetMatchMode::PersistentAppAndTitle,
        window_title_contains: Some("Here Comes the Horde".to_string()),
        ..GameTargetRule::default()
    });
    let game_validation = inspect_script_validation(&script);
    let mut waiting_status = ScriptRuntimeStatus::disabled(&script.id);
    waiting_status.phase = ScriptExecutionPhase::WaitingForFocus;
    let waiting_snapshot = make_snapshot_with_status(waiting_status, false, true);
    let waiting_info =
        classify_script_live_status(&script, None, false, &game_validation, &waiting_snapshot);
    assert_eq!(waiting_info.card_label, "WAITING FOR GAME");
    assert_eq!(waiting_info.compact_label, "WAIT GAME");
    assert!(waiting_info.explanation.contains("Here Comes the Horde"));

    let stopped_snapshot =
        make_snapshot_with_status(ScriptRuntimeStatus::disabled(&script.id), true, true);
    let stopped_info =
        classify_script_live_status(&script, None, false, &game_validation, &stopped_snapshot);
    assert_eq!(stopped_info.card_label, "EMERGENCY STOPPED");
    assert_eq!(stopped_info.compact_label, "STOPPED");
}

#[test]
fn classifies_global_hero_headline_priorities() {
    let synced_map = HashMap::new();
    let dirty_ids = HashSet::new();

    let mut script = make_valid_enabled_script();
    script.is_enabled = false;
    let empty_snapshot = CoordinatorSnapshot::default();
    assert_eq!(
        classify_global_engine_state(&[script.clone()], &synced_map, &dirty_ids, &empty_snapshot)
            .headline,
        "ALL SCRIPTS OFF"
    );

    script.is_enabled = true;
    let mut waiting_status = ScriptRuntimeStatus::disabled(&script.id);
    waiting_status.phase = ScriptExecutionPhase::WaitingForFocus;
    let waiting_snapshot = make_snapshot_with_status(waiting_status, false, true);
    assert_eq!(
        classify_global_engine_state(
            &[script.clone()],
            &synced_map,
            &dirty_ids,
            &waiting_snapshot
        )
        .headline,
        "WAITING FOR TARGET GAME"
    );

    let mut armed_status = ScriptRuntimeStatus::disabled(&script.id);
    armed_status.phase = ScriptExecutionPhase::Armed;
    let armed_snapshot = make_snapshot_with_status(armed_status, false, true);
    assert_eq!(
        classify_global_engine_state(&[script.clone()], &synced_map, &dirty_ids, &armed_snapshot)
            .headline,
        "ARMED & READY"
    );

    let mut running_status = ScriptRuntimeStatus::disabled(&script.id);
    running_status.phase = ScriptExecutionPhase::Running;
    let running_snapshot = make_snapshot_with_status(running_status, false, true);
    assert_eq!(
        classify_global_engine_state(
            &[script.clone()],
            &synced_map,
            &dirty_ids,
            &running_snapshot
        )
        .headline,
        "CLICKING LIVE"
    );

    let stopped_snapshot =
        make_snapshot_with_status(ScriptRuntimeStatus::disabled(&script.id), true, true);
    assert_eq!(
        classify_global_engine_state(&[script], &synced_map, &dirty_ids, &stopped_snapshot)
            .headline,
        "EMERGENCY STOPPED"
    );
}

#[test]
fn setup_needed_overrides_disabled_when_kill_switch_is_missing() {
    let mut script =
        ScriptDocument::new_blank("Draft", TargetScope::Global, ScriptMode::VisualBlocks);
    script.kill_switch_key = None;
    let validation = inspect_script_validation(&script);
    let snapshot = CoordinatorSnapshot::default();
    let status_info = classify_script_live_status(&script, None, false, &validation, &snapshot);
    assert_eq!(status_info.card_label, "SETUP NEEDED");
    assert_eq!(status_info.compact_label, "SETUP");

    script.kill_switch_key = Some(KeyCode::F8);
    let valid_report = inspect_script_validation(&script);
    let off_info = classify_script_live_status(&script, None, false, &valid_report, &snapshot);
    assert_eq!(off_info.card_label, "OFF");
}

#[test]
fn invalid_unsaved_draft_never_masks_running_or_armed_live_script() {
    let saved_script = make_valid_enabled_script();
    let mut dirty_draft = saved_script.clone();
    dirty_draft
        .visual_program
        .append_root_block(StatementKind::WaitRandomUniform {
            min_delay_ms: 500,
            max_delay_ms: 100,
        });
    dirty_draft.visual_program.trigger = TriggerBlock::OnInputPressed {
        trigger_input: InputTrigger::Key(KeyCode::E),
        additional_held_inputs: Vec::new(),
    };
    let draft_validation = inspect_script_validation(&dirty_draft);
    assert!(!draft_validation.is_valid());

    let mut running_status = ScriptRuntimeStatus::disabled(&dirty_draft.id);
    running_status.phase = ScriptExecutionPhase::Running;
    running_status.total_actions_emitted = 9;
    let running_snapshot = make_snapshot_with_status(running_status, false, true);
    let running_info = classify_script_live_status(
        &dirty_draft,
        Some(&saved_script),
        true,
        &draft_validation,
        &running_snapshot,
    );
    assert_eq!(running_info.card_label, "RUNNING");
    assert_eq!(running_info.compact_label, "RUNNING");

    let mut armed_status = ScriptRuntimeStatus::disabled(&dirty_draft.id);
    armed_status.phase = ScriptExecutionPhase::Armed;
    let armed_snapshot = make_snapshot_with_status(armed_status, false, true);
    let armed_info = classify_script_live_status(
        &dirty_draft,
        Some(&saved_script),
        true,
        &draft_validation,
        &armed_snapshot,
    );
    assert_eq!(armed_info.card_label, "ARMED & READY");
    assert!(
        armed_info.explanation.contains("Hold Left Mouse to fire"),
        "expected live saved trigger metadata, got: {}",
        armed_info.explanation
    );
    assert!(!armed_info.explanation.contains("Press E"));
}

#[test]
fn hero_subline_reports_self_window_pause_for_selected_game_and_global_scripts() {
    let synced_map = HashMap::new();
    let dirty_ids = HashSet::new();

    let mut selected_game_script = make_valid_enabled_script();
    selected_game_script.target_scope = TargetScope::SelectedGame(GameTargetRule {
        display_name: "Here Comes the Horde".to_string(),
        match_mode: TargetMatchMode::PersistentAppAndTitle,
        window_title_contains: Some("Here Comes the Horde".to_string()),
        ..GameTargetRule::default()
    });
    let mut waiting_status = ScriptRuntimeStatus::disabled(&selected_game_script.id);
    waiting_status.phase = ScriptExecutionPhase::WaitingForFocus;
    let mut snapshot = make_snapshot_with_status(waiting_status, false, true);
    snapshot.is_paused_for_self_window = true;

    let summary = classify_global_engine_state(
        &[selected_game_script.clone()],
        &synced_map,
        &dirty_ids,
        &snapshot,
    );
    assert_eq!(summary.headline, "WAITING FOR TARGET GAME");
    assert_eq!(summary.subline, SELF_WINDOW_PAUSE_NOTE);

    let validation = inspect_script_validation(&selected_game_script);
    let card_info =
        classify_script_live_status(&selected_game_script, None, false, &validation, &snapshot);
    assert!(card_info.explanation.contains("ClickForge is active"));

    let global_script = make_valid_enabled_script();
    let mut global_waiting = ScriptRuntimeStatus::disabled(&global_script.id);
    global_waiting.phase = ScriptExecutionPhase::WaitingForFocus;
    let mut global_snapshot = make_snapshot_with_status(global_waiting, false, true);
    global_snapshot.is_paused_for_self_window = true;
    let global_summary = classify_global_engine_state(
        std::slice::from_ref(&global_script),
        &synced_map,
        &dirty_ids,
        &global_snapshot,
    );
    assert_eq!(global_summary.headline, "PAUSED (CLICKFORGE)");
    assert_eq!(global_summary.subline, SELF_WINDOW_PAUSE_NOTE);

    let global_validation = inspect_script_validation(&global_script);
    let global_card_info = classify_script_live_status(
        &global_script,
        None,
        false,
        &global_validation,
        &global_snapshot,
    );
    assert_eq!(global_card_info.card_label, "PAUSED (CLICKFORGE)");
    assert!(global_card_info.explanation.contains("leaving ClickForge"));
}
