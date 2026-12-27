mod input_events;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use clickforge_sdk::KeyCode;

use crate::engine::coordinator::{CoordinatorStartConfig, KeyCaptureState, WindowSnapshotProvider};
use crate::engine::coordinator_intercept::{InterceptCandidate, InterceptCoordinator};
use crate::engine::coordinator_telemetry::CoordinatorTelemetryStore;
use crate::engine::rust_compiler::compute_text_hash;
use crate::engine::rust_script_runner::default_script_build_cache_dir;
use crate::engine::worker_supervisor::{
    RustWorkerLaunchOutcome, ScriptWorkerSupervisor, WorkerLifecycleEvent, WorkerTelemetryEvent,
    compute_custom_blocks_hash, compute_recordings_hash, compute_script_revision_hash,
};
use crate::models::{
    ActiveWindowSnapshot, CompileResultSnapshot, CoordinatorCommand, CoordinatorSnapshot,
    CustomBlockDefinition, InputSink, PhysicalInputReader, RecordedClip, ScriptDocument,
    ScriptExecutionPhase, ScriptMode, TelemetryLevel, TriggerInterceptSpec,
    validate_script_with_libraries,
};

const MAX_WORKER_TELEMETRY_QUEUE_CAPACITY: usize = 512;
const COORDINATOR_TICK_INTERVAL_MS: u64 = 10;
const WINDOW_REFRESH_INTERVAL_MS: u64 = 750;

pub(crate) struct CoordinatorLoop {
    scripts: Vec<ScriptDocument>,
    custom_blocks: Arc<Vec<CustomBlockDefinition>>,
    custom_blocks_hash: u64,
    recordings: Arc<Vec<RecordedClip>>,
    recordings_hash: u64,
    arm_toggle_by_id: HashMap<String, bool>,
    self_stopped_revision_by_id: HashMap<String, u64>,
    polled_arm_key_state: HashMap<KeyCode, bool>,
    supervisor: ScriptWorkerSupervisor,
    telemetry: CoordinatorTelemetryStore,
    intercept_coordinator: InterceptCoordinator,
    input_sink: Arc<dyn InputSink>,
    physical_input: Arc<dyn PhysicalInputReader>,
    window_snapshot_provider: WindowSnapshotProvider,
    focus_event_receiver: Option<Receiver<ActiveWindowSnapshot>>,
    command_receiver: Receiver<CoordinatorCommand>,
    worker_lifecycle_receiver: Receiver<WorkerLifecycleEvent>,
    worker_telemetry_receiver: Receiver<WorkerTelemetryEvent>,
    shutdown_flag: Arc<AtomicBool>,
    self_window_active_flag: Arc<AtomicBool>,
    key_capture: Arc<KeyCaptureState>,
}

impl CoordinatorLoop {
    pub(crate) fn new(
        config: CoordinatorStartConfig,
        command_receiver: Receiver<CoordinatorCommand>,
        shared_snapshot: Arc<RwLock<CoordinatorSnapshot>>,
        shared_compile_results: Arc<RwLock<HashMap<String, CompileResultSnapshot>>>,
        key_capture: Arc<KeyCaptureState>,
    ) -> Self {
        let (worker_lifecycle_sender, worker_lifecycle_receiver) =
            mpsc::channel::<WorkerLifecycleEvent>();
        let (worker_telemetry_sender, worker_telemetry_receiver) =
            mpsc::sync_channel::<WorkerTelemetryEvent>(MAX_WORKER_TELEMETRY_QUEUE_CAPACITY);
        let cache_dir = config
            .script_build_cache_dir
            .unwrap_or_else(default_script_build_cache_dir);
        let supervisor = ScriptWorkerSupervisor::new(
            cache_dir,
            worker_lifecycle_sender,
            worker_telemetry_sender,
        );
        let telemetry = CoordinatorTelemetryStore::new(
            config.input_status,
            shared_snapshot,
            shared_compile_results,
            config.on_tray_state_changed,
            config.on_ui_repaint_needed,
        );
        let intercept_coordinator = InterceptCoordinator::new(config.trigger_intercept);

        let initial_custom_blocks_hash = compute_custom_blocks_hash(&config.initial_custom_blocks);
        let initial_recordings_hash = compute_recordings_hash(&config.initial_recordings);
        let mut coordinator = Self {
            scripts: Vec::new(),
            custom_blocks: Arc::new(config.initial_custom_blocks),
            custom_blocks_hash: initial_custom_blocks_hash,
            recordings: Arc::new(config.initial_recordings),
            recordings_hash: initial_recordings_hash,
            arm_toggle_by_id: HashMap::new(),
            self_stopped_revision_by_id: HashMap::new(),
            polled_arm_key_state: HashMap::new(),
            supervisor,
            telemetry,
            intercept_coordinator,
            input_sink: config.input_sink,
            physical_input: config.physical_input,
            window_snapshot_provider: config.window_snapshot_provider,
            focus_event_receiver: config.focus_event_receiver,
            command_receiver,
            worker_lifecycle_receiver,
            worker_telemetry_receiver,
            shutdown_flag: config.shutdown_flag,
            self_window_active_flag: config.self_window_active_flag,
            key_capture,
        };
        coordinator.apply_sync_scripts(config.initial_scripts);
        coordinator.refresh_window_and_process_snapshot();
        coordinator
    }

    pub(crate) fn run(&mut self) {
        let mut last_window_refresh = Instant::now();
        self.reconcile_all_scripts();
        self.telemetry.publish_if_dirty(&self.scripts);

        while !self.shutdown_flag.load(Ordering::SeqCst) {
            if !self.drain_commands() {
                break;
            }
            self.drain_input_events();
            self.poll_physical_key_fallbacks();
            self.drain_focus_events();
            self.drain_worker_events();

            if last_window_refresh.elapsed() >= Duration::from_millis(WINDOW_REFRESH_INTERVAL_MS) {
                self.refresh_window_and_process_snapshot();
                last_window_refresh = Instant::now();
            }

            self.reconcile_all_scripts();
            self.telemetry.publish_if_dirty(&self.scripts);
            thread::sleep(Duration::from_millis(COORDINATOR_TICK_INTERVAL_MS));
        }

        self.stop_all_workers_and_release_inputs();
        self.telemetry.publish_if_dirty(&self.scripts);
    }

    fn drain_commands(&mut self) -> bool {
        loop {
            match self.command_receiver.try_recv() {
                Ok(CoordinatorCommand::Shutdown) => return false,
                Ok(command) => self.handle_command(command),
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }

    fn handle_command(&mut self, command: CoordinatorCommand) {
        match command {
            CoordinatorCommand::SyncScripts(incoming) => self.apply_sync_scripts(incoming),
            CoordinatorCommand::SyncCustomBlocks(updated_custom_blocks) => {
                self.apply_sync_custom_blocks(updated_custom_blocks);
            }
            CoordinatorCommand::SyncRecordings(updated_recordings) => {
                self.apply_sync_recordings(updated_recordings);
            }
            CoordinatorCommand::UpsertScript(script) => self.apply_upsert_script(script),
            CoordinatorCommand::RemoveScript { script_id } => self.apply_remove_script(&script_id),
            CoordinatorCommand::SetScriptEnabled {
                script_id,
                is_enabled,
            } => self.apply_set_script_enabled(&script_id, is_enabled),
            CoordinatorCommand::CompileRustScript(script) => self.apply_compile_rust_script(script),
            CoordinatorCommand::EmergencyStopAll { reason } => self.trigger_emergency_stop(&reason),
            CoordinatorCommand::DisableAllScripts => {
                for script in &mut self.scripts {
                    script.is_enabled = false;
                }
                self.telemetry.clear_emergency_stop();
                self.stop_all_workers_and_release_inputs();
                self.telemetry.record_log(
                    TelemetryLevel::Info,
                    None,
                    "All scripts disabled.".to_string(),
                );
            }
            CoordinatorCommand::ClearEmergencyStop => {
                self.telemetry.clear_emergency_stop();
                self.self_stopped_revision_by_id.clear();
                self.intercept_coordinator.clear_failed_attempt();
                self.telemetry.record_log(
                    TelemetryLevel::Info,
                    None,
                    "Emergency stop cleared; valid enabled scripts may re-arm.".to_string(),
                );
            }
            CoordinatorCommand::RefreshWindowsAndProcesses => {
                self.refresh_window_and_process_snapshot();
            }
            CoordinatorCommand::Shutdown => {}
        }
        self.telemetry.mark_dirty();
    }

    fn apply_compile_rust_script(&mut self, script: ScriptDocument) {
        let draft_source_hash = compute_text_hash(&script.rust_source);
        self.supervisor
            .clear_failed_compile_if_matching(&script.id, draft_source_hash);

        let is_unsaved_check_against_running_worker = self
            .supervisor
            .has_running_worker(&script.id)
            && self
                .scripts
                .iter()
                .find(|existing| existing.id == script.id)
                .is_some_and(|saved| compute_text_hash(&saved.rust_source) != draft_source_hash);

        if !is_unsaved_check_against_running_worker {
            self.telemetry.set_status_fields(
                &script.id,
                ScriptExecutionPhase::Compiling,
                false,
                false,
                None,
            );
        }
        self.supervisor.spawn_background_compile(script);
    }

    fn apply_sync_scripts(&mut self, incoming_scripts: Vec<ScriptDocument>) {
        self.intercept_coordinator.clear_failed_attempt();
        let incoming_ids: Vec<String> = incoming_scripts
            .iter()
            .map(|item| item.id.clone())
            .collect();
        let removed_ids: Vec<String> = self
            .scripts
            .iter()
            .filter(|existing| !incoming_ids.contains(&existing.id))
            .map(|existing| existing.id.clone())
            .collect();
        for removed_id in removed_ids {
            self.supervisor.clear_script_cache(&removed_id);
            self.telemetry.remove_script_entry(&removed_id);
            self.arm_toggle_by_id.remove(&removed_id);
            self.self_stopped_revision_by_id.remove(&removed_id);
        }

        self.scripts = incoming_scripts;
        for script in &self.scripts {
            self.telemetry.ensure_script_entry(&script.id);
            self.arm_toggle_by_id
                .entry(script.id.clone())
                .or_insert(true);
        }
    }

    fn apply_sync_custom_blocks(&mut self, updated_custom_blocks: Vec<CustomBlockDefinition>) {
        let tile_count = updated_custom_blocks.len();
        self.custom_blocks_hash = compute_custom_blocks_hash(&updated_custom_blocks);
        self.custom_blocks = Arc::new(updated_custom_blocks);
        self.self_stopped_revision_by_id.clear();
        self.intercept_coordinator.clear_failed_attempt();
        self.telemetry.record_log(
            TelemetryLevel::Info,
            None,
            format!("Synced {tile_count} custom tile(s)."),
        );
    }

    fn apply_sync_recordings(&mut self, updated_recordings: Vec<RecordedClip>) {
        let clip_count = updated_recordings.len();
        self.recordings_hash = compute_recordings_hash(&updated_recordings);
        self.recordings = Arc::new(updated_recordings);
        self.self_stopped_revision_by_id.clear();
        self.intercept_coordinator.clear_failed_attempt();
        self.telemetry.record_log(
            TelemetryLevel::Info,
            None,
            format!("Synced {clip_count} recording clip(s)."),
        );
    }

    fn apply_upsert_script(&mut self, script: ScriptDocument) {
        let script_id = script.id.clone();
        self.self_stopped_revision_by_id.remove(&script_id);
        if let Some(existing) = self.scripts.iter_mut().find(|item| item.id == script_id) {
            *existing = script;
        } else {
            self.scripts.push(script);
        }
        self.telemetry.ensure_script_entry(&script_id);
        self.arm_toggle_by_id.entry(script_id).or_insert(true);
    }

    fn apply_remove_script(&mut self, script_id: &str) {
        self.supervisor.clear_script_cache(script_id);
        self.scripts.retain(|script| script.id != script_id);
        self.telemetry.remove_script_entry(script_id);
        self.arm_toggle_by_id.remove(script_id);
        self.self_stopped_revision_by_id.remove(script_id);
    }

    fn apply_set_script_enabled(&mut self, script_id: &str, is_enabled: bool) {
        let Some(script_index) = self.scripts.iter().position(|item| item.id == script_id) else {
            return;
        };
        if !is_enabled {
            self.scripts[script_index].is_enabled = false;
            self.supervisor.stop_worker_for_script(script_id);
            self.self_stopped_revision_by_id.remove(script_id);
            return;
        }
        if let Err(validation_error) = validate_script_with_libraries(
            &self.scripts[script_index],
            &self.custom_blocks,
            &self.recordings,
        ) {
            let error_message = validation_error.to_string();
            self.scripts[script_index].is_enabled = false;
            self.telemetry
                .set_script_error(script_id, error_message.clone());
            self.telemetry.record_log(
                TelemetryLevel::Warning,
                Some(script_id.to_string()),
                format!("Blocked enabling invalid script: {error_message}"),
            );
            return;
        }
        self.scripts[script_index].is_enabled = true;
        self.arm_toggle_by_id.insert(script_id.to_string(), true);
        self.self_stopped_revision_by_id.remove(script_id);
    }

    fn drain_focus_events(&mut self) {
        let mut latest_window: Option<ActiveWindowSnapshot> = None;
        if let Some(receiver) = self.focus_event_receiver.as_ref() {
            while let Ok(window_snapshot) = receiver.try_recv() {
                latest_window = Some(window_snapshot);
            }
        }
        let Some(window_snapshot) = latest_window else {
            return;
        };
        let next_focused =
            (!window_snapshot.is_empty() && window_snapshot.is_focused).then_some(window_snapshot);
        self.telemetry.set_focused_window(next_focused);
    }

    fn refresh_window_and_process_snapshot(&mut self) {
        let (focused_window, open_windows, running_processes) = (self.window_snapshot_provider)();
        self.telemetry
            .set_windows_and_processes(focused_window, open_windows, running_processes);
    }

    fn drain_worker_events(&mut self) {
        // Always drain non-droppable lifecycle events first before telemetry events.
        while let Ok(lifecycle_event) = self.worker_lifecycle_receiver.try_recv() {
            self.handle_worker_lifecycle_event(lifecycle_event);
        }
        while let Ok(telemetry_event) = self.worker_telemetry_receiver.try_recv() {
            self.handle_worker_telemetry_event(telemetry_event);
        }
    }

    fn handle_worker_lifecycle_event(&mut self, lifecycle_event: WorkerLifecycleEvent) {
        match lifecycle_event {
            WorkerLifecycleEvent::WorkerExited {
                script_id,
                revision_hash,
                stopped_by_block,
                error_message,
            } => {
                if self
                    .supervisor
                    .is_running_revision(&script_id, revision_hash)
                {
                    self.supervisor.stop_worker_for_script(&script_id);
                }
                if let Some(error_text) = error_message {
                    self.self_stopped_revision_by_id
                        .insert(script_id.clone(), revision_hash);
                    self.telemetry
                        .set_script_error(&script_id, error_text.clone());
                    self.telemetry
                        .record_log(TelemetryLevel::Error, Some(script_id), error_text);
                    return;
                }
                if stopped_by_block {
                    self.self_stopped_revision_by_id
                        .insert(script_id.clone(), revision_hash);
                    self.telemetry.set_status_fields(
                        &script_id,
                        ScriptExecutionPhase::Disabled,
                        false,
                        false,
                        None,
                    );
                    let is_rust_mode = self
                        .scripts
                        .iter()
                        .find(|script| script.id == script_id)
                        .is_some_and(|script| script.mode == ScriptMode::AdvancedRust);
                    let halt_message = if is_rust_mode {
                        "Rust script exited cleanly."
                    } else {
                        "Script halted cleanly via Stop Script block."
                    };
                    self.telemetry.record_log(
                        TelemetryLevel::Info,
                        Some(script_id),
                        halt_message.to_string(),
                    );
                }
            }
            WorkerLifecycleEvent::CompileFinished {
                script_id,
                source_hash,
                result,
            } => {
                let saved_source_hash = self
                    .scripts
                    .iter()
                    .find(|script| script.id == script_id)
                    .map(|script| compute_text_hash(&script.rust_source));
                let is_known_script = saved_source_hash.is_some();
                if !self.supervisor.record_compile_outcome(
                    &script_id,
                    source_hash,
                    &result,
                    is_known_script,
                ) {
                    return;
                }
                let is_unsaved_check_while_running_saved =
                    self.supervisor.has_running_worker(&script_id)
                        && saved_source_hash != Some(source_hash);
                let should_update_phase = !is_unsaved_check_while_running_saved;
                self.telemetry
                    .record_compile_result(&script_id, result, should_update_phase);
            }
        }
    }

    fn handle_worker_telemetry_event(&mut self, telemetry_event: WorkerTelemetryEvent) {
        match telemetry_event {
            WorkerTelemetryEvent::ActiveBlockChanged {
                script_id,
                block_id,
            } => self.telemetry.record_active_block(&script_id, block_id),
            WorkerTelemetryEvent::DelaySampled {
                script_id,
                delay_ms,
            } => self.telemetry.record_delay_sample(&script_id, delay_ms),
            WorkerTelemetryEvent::ActionExecuted { script_id } => {
                self.telemetry.record_action_executed(&script_id);
            }
            WorkerTelemetryEvent::LogMessage { script_id, message } => {
                self.telemetry
                    .record_log(TelemetryLevel::Info, Some(script_id), message);
            }
        }
    }

    fn reconcile_all_scripts(&mut self) {
        let is_self_window_active = self.self_window_active_flag.load(Ordering::Acquire);
        self.telemetry
            .set_paused_for_self_window(is_self_window_active);

        let scripts_snapshot = self.scripts.clone();
        let mut intercept_candidates = Vec::new();

        for script in &scripts_snapshot {
            let Some(intercept_spec) = self.reconcile_single_script(script, is_self_window_active)
            else {
                continue;
            };
            intercept_candidates.push(InterceptCandidate {
                script_id: script.id.clone(),
                script_name: script.name.clone(),
                is_global: script.target_scope.is_global(),
                spec: intercept_spec,
            });
        }

        self.intercept_coordinator.apply_candidates(
            &intercept_candidates,
            is_self_window_active,
            &mut self.telemetry,
        );
    }

    fn reconcile_single_script(
        &mut self,
        script: &ScriptDocument,
        is_self_window_active: bool,
    ) -> Option<TriggerInterceptSpec> {
        let script_id = &script.id;
        if !script.is_enabled {
            self.supervisor.stop_worker_for_script(script_id);
            if self.supervisor.is_compiling(script_id) {
                self.telemetry.set_status_fields(
                    script_id,
                    ScriptExecutionPhase::Compiling,
                    false,
                    false,
                    None,
                );
            } else if script.mode == ScriptMode::AdvancedRust
                && self
                    .supervisor
                    .is_failed_compile_hash(script_id, compute_text_hash(&script.rust_source))
                && self.telemetry.is_script_in_error(script_id)
            {
                // Keep manual compile error diagnostics visible on disabled Rust scripts.
            } else {
                self.telemetry.set_status_fields(
                    script_id,
                    ScriptExecutionPhase::Disabled,
                    false,
                    false,
                    None,
                );
            }
            return None;
        }
        if self.telemetry.is_emergency_stopped() {
            self.supervisor.stop_worker_for_script(script_id);
            self.telemetry.set_status_fields(
                script_id,
                ScriptExecutionPhase::StoppedByKillSwitch,
                false,
                false,
                None,
            );
            return None;
        }
        if let Err(validation_error) =
            validate_script_with_libraries(script, &self.custom_blocks, &self.recordings)
        {
            self.supervisor.stop_worker_for_script(script_id);
            self.telemetry
                .set_script_error(script_id, validation_error.to_string());
            return None;
        }

        let is_focus_matched = if is_self_window_active {
            false
        } else {
            script.target_scope.matches_focused_window(
                self.telemetry.focused_window(),
                self.telemetry.running_processes(),
            )
        };
        let is_armed_by_toggle = script.arm_toggle_key.is_none()
            || self
                .arm_toggle_by_id
                .get(script_id)
                .copied()
                .unwrap_or(true);
        if !is_focus_matched {
            self.supervisor.stop_worker_for_script(script_id);
            self.self_stopped_revision_by_id.remove(script_id);
            let phase = if self.supervisor.is_compiling(script_id) {
                ScriptExecutionPhase::Compiling
            } else {
                ScriptExecutionPhase::WaitingForFocus
            };
            self.telemetry
                .set_status_fields(script_id, phase, false, is_armed_by_toggle, None);
            return None;
        }
        if !is_armed_by_toggle {
            self.supervisor.stop_worker_for_script(script_id);
            let phase = if self.supervisor.is_compiling(script_id) {
                ScriptExecutionPhase::Compiling
            } else {
                ScriptExecutionPhase::Disabled
            };
            self.telemetry
                .set_status_fields(script_id, phase, true, false, None);
            return None;
        }

        let revision_hash =
            compute_script_revision_hash(script, self.custom_blocks_hash, self.recordings_hash);
        if self.self_stopped_revision_by_id.get(script_id) == Some(&revision_hash) {
            if !self.telemetry.is_script_in_error(script_id) {
                self.telemetry.set_status_fields(
                    script_id,
                    ScriptExecutionPhase::Disabled,
                    false,
                    false,
                    None,
                );
            }
            return None;
        }
        if !self.ensure_script_worker_running(script, revision_hash) {
            return None;
        }
        script
            .intercept_trigger_input
            .then(|| script.effective_trigger_input())
            .flatten()
            .map(|trigger_input| {
                TriggerInterceptSpec::new(
                    trigger_input,
                    script.visual_program.trigger.additional_held_inputs(),
                )
            })
    }

    fn ensure_script_worker_running(
        &mut self,
        script: &ScriptDocument,
        revision_hash: u64,
    ) -> bool {
        if script.mode == ScriptMode::VisualBlocks {
            if !self
                .supervisor
                .is_running_revision(&script.id, revision_hash)
            {
                self.supervisor.spawn_visual_worker(
                    script,
                    revision_hash,
                    Arc::clone(&self.custom_blocks),
                    Arc::clone(&self.recordings),
                    Arc::clone(&self.input_sink),
                    Arc::clone(&self.physical_input),
                );
                self.telemetry.set_status_fields(
                    &script.id,
                    ScriptExecutionPhase::Armed,
                    true,
                    true,
                    None,
                );
            }
            return true;
        }

        match self.supervisor.ensure_rust_worker(
            script,
            revision_hash,
            Arc::clone(&self.input_sink),
            Arc::clone(&self.physical_input),
        ) {
            RustWorkerLaunchOutcome::AlreadyRunning => true,
            RustWorkerLaunchOutcome::Spawned => {
                self.telemetry.set_status_fields(
                    &script.id,
                    ScriptExecutionPhase::Running,
                    true,
                    true,
                    None,
                );
                true
            }
            RustWorkerLaunchOutcome::CompileStarted
            | RustWorkerLaunchOutcome::CompilingInProgress => {
                self.telemetry.set_status_fields(
                    &script.id,
                    ScriptExecutionPhase::Compiling,
                    true,
                    true,
                    None,
                );
                false
            }
            RustWorkerLaunchOutcome::CompileFailed => false,
        }
    }

    fn trigger_emergency_stop(&mut self, reason: &str) {
        self.stop_all_workers_and_release_inputs();
        let enabled_ids: Vec<String> = self
            .scripts
            .iter()
            .filter(|script| script.is_enabled)
            .map(|script| script.id.clone())
            .collect();
        self.telemetry.mark_emergency_stopped(&enabled_ids, reason);
    }

    fn stop_all_workers_and_release_inputs(&mut self) {
        self.supervisor.signal_abort_all();
        self.intercept_coordinator
            .apply_trigger_intercept(None, None, &mut self.telemetry);
        let _ = self.input_sink.release_all_pressed();
        self.supervisor.join_all_running();
        let _ = self.input_sink.release_all_pressed();
        self.supervisor.clear_input_ownership();
    }
}
