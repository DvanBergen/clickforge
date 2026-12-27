use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use clickforge_sdk::{InputTrigger, KeyCode, MouseButton};

use super::*;
use crate::models::{
    InputError, ScriptExecutionPhase, ScriptMode, StatementKind, TargetScope, TelemetryLevel,
    TriggerBlock, TriggerInterceptSpec, VisualProgram,
};

const WAIT_TIMEOUT_MS: u64 = 1_000;
const POLL_SLICE_MS: u64 = 5;

#[derive(Default)]
struct DetailedMockSink {
    mouse_downs: Mutex<Vec<MouseButton>>,
    key_downs: Mutex<Vec<KeyCode>>,
    key_ups: Mutex<Vec<KeyCode>>,
    global_release_all_count: AtomicU64,
}

impl DetailedMockSink {
    fn key_up_count(&self, target_key: KeyCode) -> usize {
        self.key_ups
            .lock()
            .map(|guard| guard.iter().filter(|key| **key == target_key).count())
            .unwrap_or(0)
    }

    fn key_down_count(&self, target_key: KeyCode) -> usize {
        self.key_downs
            .lock()
            .map(|guard| guard.iter().filter(|key| **key == target_key).count())
            .unwrap_or(0)
    }

    fn mouse_down_count(&self) -> usize {
        self.mouse_downs
            .lock()
            .map(|guard| guard.len())
            .unwrap_or(0)
    }
}

impl InputSink for DetailedMockSink {
    fn mouse_down(&self, mouse_button: MouseButton) -> Result<(), InputError> {
        if let Ok(mut guard) = self.mouse_downs.lock() {
            guard.push(mouse_button);
        }
        Ok(())
    }
    fn mouse_up(&self, _mouse_button: MouseButton) -> Result<(), InputError> {
        Ok(())
    }
    fn mouse_move_relative(&self, _delta_x_px: i32, _delta_y_px: i32) -> Result<(), InputError> {
        Ok(())
    }
    fn mouse_scroll(&self, _vertical_steps: i32) -> Result<(), InputError> {
        Ok(())
    }
    fn key_down(&self, key_code: KeyCode) -> Result<(), InputError> {
        if let Ok(mut guard) = self.key_downs.lock() {
            guard.push(key_code);
        }
        Ok(())
    }
    fn key_up(&self, key_code: KeyCode) -> Result<(), InputError> {
        if let Ok(mut guard) = self.key_ups.lock() {
            guard.push(key_code);
        }
        Ok(())
    }
    fn release_all_pressed(&self) -> Result<(), InputError> {
        self.global_release_all_count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[derive(Default)]
struct SimplePhysicalInput {
    is_left_mouse_held: AtomicBool,
}

impl PhysicalInputReader for SimplePhysicalInput {
    fn is_mouse_pressed(&self, mouse_button: MouseButton) -> bool {
        mouse_button == MouseButton::Left && self.is_left_mouse_held.load(Ordering::SeqCst)
    }
    fn is_key_pressed(&self, _key_code: KeyCode) -> bool {
        false
    }
}

#[derive(Default)]
struct DropCapableIntercept {
    active_spec: Mutex<Option<TriggerInterceptSpec>>,
    pending_error: Mutex<Option<String>>,
    set_call_count: AtomicU64,
}

impl DropCapableIntercept {
    fn simulate_unexpected_drop(&self, error_detail: &str) {
        if let Ok(mut guard) = self.active_spec.lock() {
            *guard = None;
        }
        if let Ok(mut guard) = self.pending_error.lock() {
            *guard = Some(error_detail.to_string());
        }
    }
}

impl TriggerInterceptControl for DropCapableIntercept {
    fn set_intercept(&self, spec: Option<TriggerInterceptSpec>) -> Result<(), InputError> {
        self.set_call_count.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = self.active_spec.lock() {
            *guard = spec;
        }
        Ok(())
    }
    fn is_intercept_active(&self) -> bool {
        self.active_spec
            .lock()
            .map(|guard| guard.is_some())
            .unwrap_or(false)
    }
    fn active_intercept(&self) -> Option<TriggerInterceptSpec> {
        self.active_spec.lock().ok().and_then(|guard| *guard)
    }
    fn take_last_error(&self) -> Option<String> {
        self.pending_error
            .lock()
            .ok()
            .and_then(|mut guard| guard.take())
    }
}

fn wait_until(mut predicate: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_millis(WAIT_TIMEOUT_MS);
    while Instant::now() < deadline {
        if predicate() {
            return true;
        }
        thread::sleep(Duration::from_millis(POLL_SLICE_MS));
    }
    predicate()
}

#[test]
fn telemetry_flood_never_drops_worker_exit_and_stop_script_clears_phase() {
    let mut script = ScriptDocument::new_building_upgrade_template();
    script.id = "flood-stop-script".to_string();
    script.is_enabled = true;
    script.target_scope = TargetScope::Global;
    script.intercept_trigger_input = false;
    script.visual_program = VisualProgram::new(TriggerBlock::LoopWhileActive);
    let set_var_block = script
        .visual_program
        .create_block(StatementKind::SetVariable {
            variable_name: "counter".to_string(),
            value: 1.0,
        });
    let change_var_block = script
        .visual_program
        .create_block(StatementKind::ChangeVariable {
            variable_name: "counter".to_string(),
            delta_value: 1.0,
        });
    // Generates >1000 ActiveBlockChanged events quickly before StopScript to saturate the 512-slot telemetry channel.
    script
        .visual_program
        .append_root_block(StatementKind::RepeatCount {
            repeat_count: 600,
            body_blocks: vec![set_var_block, change_var_block],
        });
    script
        .visual_program
        .append_root_block(StatementKind::StopScript);

    let handle = start_coordinator(CoordinatorStartConfig {
        initial_scripts: vec![script.clone()],
        initial_custom_blocks: Vec::new(),
        initial_recordings: Vec::new(),
        input_sink: Arc::new(DetailedMockSink::default()),
        physical_input: Arc::new(SimplePhysicalInput::default()),
        trigger_intercept: Arc::new(DropCapableIntercept::default()),
        input_status: InputSubsystemStatus::default(),
        window_snapshot_provider: Arc::new(|| (None, Vec::new(), Vec::new())),
        input_event_receiver: None,
        focus_event_receiver: None,
        on_tray_state_changed: None,
        on_ui_repaint_needed: None,
        shutdown_flag: Arc::new(AtomicBool::new(false)),
        self_window_active_flag: Arc::new(AtomicBool::new(false)),
        script_build_cache_dir: None,
    });

    assert!(wait_until(|| {
        handle
            .snapshot()
            .status_for_script(&script.id)
            .is_some_and(|status| {
                status.phase == ScriptExecutionPhase::Disabled && status.active_block_id.is_none()
            })
    }));
    handle.shutdown();
}

#[test]
fn stopping_one_worker_does_not_release_another_workers_held_keys() -> Result<(), String> {
    let mut holder_alpha = ScriptDocument::new_building_upgrade_template();
    holder_alpha.id = "worker-alpha".to_string();
    holder_alpha.is_enabled = true;
    holder_alpha.target_scope = TargetScope::Global;
    holder_alpha.intercept_trigger_input = false;
    holder_alpha.visual_program = VisualProgram::new(TriggerBlock::LoopWhileActive);
    holder_alpha
        .visual_program
        .append_root_block(StatementKind::KeyDown {
            key_code: KeyCode::W,
        });
    holder_alpha
        .visual_program
        .append_root_block(StatementKind::WaitFixed { delay_ms: 40 });

    let mut holder_beta = ScriptDocument::new_building_upgrade_template();
    holder_beta.id = "worker-beta".to_string();
    holder_beta.is_enabled = true;
    holder_beta.target_scope = TargetScope::Global;
    holder_beta.intercept_trigger_input = false;
    holder_beta.visual_program = VisualProgram::new(TriggerBlock::LoopWhileActive);
    holder_beta
        .visual_program
        .append_root_block(StatementKind::KeyDown {
            key_code: KeyCode::E,
        });
    holder_beta
        .visual_program
        .append_root_block(StatementKind::WaitFixed { delay_ms: 40 });

    let sink = Arc::new(DetailedMockSink::default());
    let handle = start_coordinator(CoordinatorStartConfig {
        initial_scripts: vec![holder_alpha.clone(), holder_beta.clone()],
        initial_custom_blocks: Vec::new(),
        initial_recordings: Vec::new(),
        input_sink: Arc::clone(&sink) as Arc<dyn InputSink>,
        physical_input: Arc::new(SimplePhysicalInput::default()),
        trigger_intercept: Arc::new(DropCapableIntercept::default()),
        input_status: InputSubsystemStatus::default(),
        window_snapshot_provider: Arc::new(|| (None, Vec::new(), Vec::new())),
        input_event_receiver: None,
        focus_event_receiver: None,
        on_tray_state_changed: None,
        on_ui_repaint_needed: None,
        shutdown_flag: Arc::new(AtomicBool::new(false)),
        self_window_active_flag: Arc::new(AtomicBool::new(false)),
        script_build_cache_dir: None,
    });

    assert!(wait_until(|| {
        sink.key_down_count(KeyCode::W) >= 1 && sink.key_down_count(KeyCode::E) >= 1
    }));

    handle.send_command(CoordinatorCommand::SetScriptEnabled {
        script_id: holder_beta.id.clone(),
        is_enabled: false,
    })?;
    assert!(wait_until(|| sink.key_up_count(KeyCode::E) >= 1));
    assert_eq!(sink.key_up_count(KeyCode::W), 0);
    assert_eq!(sink.global_release_all_count.load(Ordering::SeqCst), 0);

    handle.shutdown();
    assert!(sink.global_release_all_count.load(Ordering::SeqCst) >= 1);
    Ok(())
}

#[test]
fn intercept_conflict_warns_once_and_unexpected_drop_is_reconciled() {
    let mut left_script = ScriptDocument::new_building_upgrade_template();
    left_script.id = "left-grab".to_string();
    left_script.name = "Left Grabber".to_string();
    left_script.is_enabled = true;
    left_script.target_scope = TargetScope::Global;
    left_script.intercept_trigger_input = true;

    let mut right_script = ScriptDocument::new_building_upgrade_template();
    right_script.id = "right-grab".to_string();
    right_script.name = "Right Grabber".to_string();
    right_script.is_enabled = true;
    right_script.target_scope = TargetScope::Global;
    right_script.intercept_trigger_input = true;
    right_script.visual_program.trigger = TriggerBlock::WhileInputHeld {
        trigger_input: InputTrigger::Mouse(MouseButton::Right),
        additional_held_inputs: Vec::new(),
    };

    let intercept = Arc::new(DropCapableIntercept::default());
    let handle = start_coordinator(CoordinatorStartConfig {
        initial_scripts: vec![left_script, right_script],
        initial_custom_blocks: Vec::new(),
        initial_recordings: Vec::new(),
        input_sink: Arc::new(DetailedMockSink::default()),
        physical_input: Arc::new(SimplePhysicalInput::default()),
        trigger_intercept: Arc::clone(&intercept) as Arc<dyn TriggerInterceptControl>,
        input_status: InputSubsystemStatus::default(),
        window_snapshot_provider: Arc::new(|| (None, Vec::new(), Vec::new())),
        input_event_receiver: None,
        focus_event_receiver: None,
        on_tray_state_changed: None,
        on_ui_repaint_needed: None,
        shutdown_flag: Arc::new(AtomicBool::new(false)),
        self_window_active_flag: Arc::new(AtomicBool::new(false)),
        script_build_cache_dir: None,
    });

    assert!(wait_until(|| {
        handle.snapshot().telemetry_logs.iter().any(|entry| {
            entry.level == TelemetryLevel::Warning
                && entry.message.contains("Trigger intercept conflict")
        })
    }));
    thread::sleep(Duration::from_millis(60));
    let conflict_warning_count = handle
        .snapshot()
        .telemetry_logs
        .iter()
        .filter(|entry| entry.message.contains("Trigger intercept conflict"))
        .count();
    assert_eq!(conflict_warning_count, 1);

    intercept.simulate_unexpected_drop("device disconnected");
    assert!(wait_until(|| {
        let snapshot = handle.snapshot();
        !snapshot.input_status.is_trigger_intercept_active
            && snapshot
                .telemetry_logs
                .iter()
                .any(|entry| entry.message.contains("Trigger intercept deactivated"))
    }));

    handle.shutdown();
}

#[test]
fn self_window_pauses_global_scripts_blocks_arm_toggle_and_capture_ignores_queued_keys() {
    let mut global_script = ScriptDocument::new_building_upgrade_template();
    global_script.id = "global-clicker".to_string();
    global_script.is_enabled = true;
    global_script.target_scope = TargetScope::Global;
    global_script.arm_toggle_key = Some(KeyCode::F6);
    global_script.visual_program = VisualProgram::new(TriggerBlock::WhileInputHeld {
        trigger_input: InputTrigger::Mouse(MouseButton::Left),
        additional_held_inputs: Vec::new(),
    });
    global_script
        .visual_program
        .append_root_block(StatementKind::WaitFixed { delay_ms: 5 });
    global_script
        .visual_program
        .append_root_block(StatementKind::MouseClick {
            mouse_button: MouseButton::Left,
            hold_duration_ms: 1,
        });

    let (input_sender, input_receiver) = mpsc::sync_channel(16);
    let sink = Arc::new(DetailedMockSink::default());
    let physical = Arc::new(SimplePhysicalInput::default());
    physical.is_left_mouse_held.store(true, Ordering::SeqCst);
    let self_window_active_flag = Arc::new(AtomicBool::new(false));

    let handle = start_coordinator(CoordinatorStartConfig {
        initial_scripts: vec![global_script.clone()],
        initial_custom_blocks: Vec::new(),
        initial_recordings: Vec::new(),
        input_sink: Arc::clone(&sink) as Arc<dyn InputSink>,
        physical_input: Arc::clone(&physical) as Arc<dyn PhysicalInputReader>,
        trigger_intercept: Arc::new(DropCapableIntercept::default()),
        input_status: InputSubsystemStatus::default(),
        window_snapshot_provider: Arc::new(|| (None, Vec::new(), Vec::new())),
        input_event_receiver: Some(input_receiver),
        focus_event_receiver: None,
        on_tray_state_changed: None,
        on_ui_repaint_needed: None,
        shutdown_flag: Arc::new(AtomicBool::new(false)),
        self_window_active_flag: Arc::clone(&self_window_active_flag),
        script_build_cache_dir: None,
    });

    assert!(wait_until(|| sink.mouse_down_count() >= 1));

    // When ClickForge UI is active, Global script MUST pause clicking and F6 Arm Toggle MUST be ignored.
    self_window_active_flag.store(true, Ordering::Release);
    assert!(wait_until(|| {
        handle
            .snapshot()
            .status_for_script(&global_script.id)
            .map(|status| status.phase)
            == Some(ScriptExecutionPhase::WaitingForFocus)
    }));
    let clicks_while_paused = sink.mouse_down_count();
    let _ = input_sender.send((InputTrigger::Key(KeyCode::F6), true));
    thread::sleep(Duration::from_millis(60));
    assert_eq!(sink.mouse_down_count(), clicks_while_paused);

    // Stale queued Enter press before begin_key_capture must NOT hijack capture.
    let _ = input_sender.send((InputTrigger::Key(KeyCode::Enter), true));
    handle.begin_key_capture();
    thread::sleep(Duration::from_millis(35));
    assert_eq!(handle.take_captured_key_code(), None);

    // Fresh F9 press after begin_key_capture MUST be captured.
    let _ = input_sender.send((InputTrigger::Key(KeyCode::F9), true));
    assert!(wait_until(
        || handle.take_captured_key_code() == Some(KeyCode::F9)
    ));

    // Clearing self-window flag resumes the Global script (proving F6 while self-active did not disarm it).
    self_window_active_flag.store(false, Ordering::Release);
    assert!(wait_until(|| sink.mouse_down_count() > clicks_while_paused));

    handle.shutdown();
}

#[test]
fn disabled_rust_compile_error_persists_and_unsaved_check_preserves_running_worker()
-> Result<(), String> {
    let cache_directory = std::env::temp_dir().join(format!(
        "clickforge-coord-hardening-compile-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&cache_directory);

    let mut broken_disabled = ScriptDocument::new_building_upgrade_template();
    broken_disabled.id = "broken-disabled-rust".to_string();
    broken_disabled.is_enabled = false;
    broken_disabled.mode = ScriptMode::AdvancedRust;
    broken_disabled.rust_source =
        "pub fn run_script(_script_context: &mut clickforge_sdk::ScriptContext) -> clickforge_sdk::ScriptResult<()> { let invalid_value: u32 = \"bad\"; Ok(()) }".to_string();

    let mut live_running = ScriptDocument::new_building_upgrade_template();
    live_running.id = "live-running-rust".to_string();
    live_running.is_enabled = true;
    live_running.target_scope = TargetScope::Global;
    live_running.intercept_trigger_input = false;
    live_running.mode = ScriptMode::AdvancedRust;
    live_running.rust_source = [
        "use clickforge_sdk::{ScriptContext, ScriptResult};",
        "pub fn run_script(script_context: &mut ScriptContext) -> ScriptResult<()> {",
        "    while !script_context.should_stop() {",
        "        script_context.wait_fixed_ms(10)?;",
        "    }",
        "    Ok(())",
        "}",
    ]
    .join("\n");

    let handle = start_coordinator(CoordinatorStartConfig {
        initial_scripts: vec![broken_disabled.clone(), live_running.clone()],
        initial_custom_blocks: Vec::new(),
        initial_recordings: Vec::new(),
        input_sink: Arc::new(DetailedMockSink::default()),
        physical_input: Arc::new(SimplePhysicalInput::default()),
        trigger_intercept: Arc::new(DropCapableIntercept::default()),
        input_status: InputSubsystemStatus::default(),
        window_snapshot_provider: Arc::new(|| (None, Vec::new(), Vec::new())),
        input_event_receiver: None,
        focus_event_receiver: None,
        on_tray_state_changed: None,
        on_ui_repaint_needed: None,
        shutdown_flag: Arc::new(AtomicBool::new(false)),
        self_window_active_flag: Arc::new(AtomicBool::new(false)),
        script_build_cache_dir: Some(cache_directory.clone()),
    });

    // Wait for live_running to compile and enter Running phase.
    let compile_deadline = Instant::now() + Duration::from_secs(45);
    while Instant::now() < compile_deadline {
        if handle
            .snapshot()
            .status_for_script(&live_running.id)
            .map(|status| status.phase)
            == Some(ScriptExecutionPhase::Running)
        {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(
        handle
            .snapshot()
            .status_for_script(&live_running.id)
            .map(|status| status.phase),
        Some(ScriptExecutionPhase::Running)
    );

    // #23: Manual compile failure on a disabled Rust script must stay in Error across ticks.
    handle.send_command(CoordinatorCommand::CompileRustScript(
        broken_disabled.clone(),
    ))?;
    let broken_deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < broken_deadline {
        if handle.last_compile_result(&broken_disabled.id).is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    thread::sleep(Duration::from_millis(50));
    let broken_status = handle
        .snapshot()
        .status_for_script(&broken_disabled.id)
        .cloned();
    assert_eq!(
        broken_status.as_ref().map(|status| status.phase),
        Some(ScriptExecutionPhase::Error)
    );
    assert!(
        broken_status
            .as_ref()
            .and_then(|status| status.last_error.as_ref())
            .is_some()
    );

    // #9 + #83 #17: Unsaved broken draft check build on live_running must record diagnostics WITHOUT overwriting Running phase!
    let mut unsaved_broken_draft = live_running.clone();
    unsaved_broken_draft.rust_source =
        "pub fn run_script(_script_context: &mut clickforge_sdk::ScriptContext) -> clickforge_sdk::ScriptResult<()> { let invalid_count: usize = \"oops\"; Ok(()) }".to_string();
    handle.send_command(CoordinatorCommand::CompileRustScript(unsaved_broken_draft))?;
    let draft_deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < draft_deadline {
        if handle
            .last_compile_result(&live_running.id)
            .is_some_and(|result| !result.is_success)
        {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        handle
            .last_compile_result(&live_running.id)
            .is_some_and(|result| !result.is_success && !result.diagnostics.is_empty())
    );
    assert_eq!(
        handle
            .snapshot()
            .status_for_script(&live_running.id)
            .map(|status| status.phase),
        Some(ScriptExecutionPhase::Running)
    );

    handle.shutdown();
    let _ = std::fs::remove_dir_all(&cache_directory);
    Ok(())
}
