use std::sync::Arc;

use crate::engine::coordinator_telemetry::CoordinatorTelemetryStore;
use crate::models::{TelemetryLevel, TriggerInterceptControl, TriggerInterceptSpec};

/// Active script requesting optional `EVIOCGRAB` suppression for its physical trigger.
pub(crate) struct InterceptCandidate {
    pub(crate) script_id: String,
    pub(crate) script_name: String,
    pub(crate) is_global: bool,
    pub(crate) spec: TriggerInterceptSpec,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct InterceptConflictKey {
    owner_script_id: String,
    blocked_script_id: String,
    owner_spec: TriggerInterceptSpec,
    blocked_spec: TriggerInterceptSpec,
}

/// Coordinates hardware `EVIOCGRAB` state, conflict warnings, and unexpected ungrab reconciliation.
pub(crate) struct InterceptCoordinator {
    trigger_intercept: Arc<dyn TriggerInterceptControl>,
    current_intercept: Option<TriggerInterceptSpec>,
    had_confirmed_active_intercept: bool,
    failed_intercept_attempt: Option<TriggerInterceptSpec>,
    last_conflict_key: Option<InterceptConflictKey>,
}

impl InterceptCoordinator {
    pub(crate) fn new(trigger_intercept: Arc<dyn TriggerInterceptControl>) -> Self {
        Self {
            trigger_intercept,
            current_intercept: None,
            had_confirmed_active_intercept: false,
            failed_intercept_attempt: None,
            last_conflict_key: None,
        }
    }

    pub(crate) fn clear_failed_attempt(&mut self) {
        self.failed_intercept_attempt = None;
    }

    /// Selects the active intercept owner, warns once on multi-script conflicts, and syncs hardware state.
    pub(crate) fn apply_candidates(
        &mut self,
        candidates: &[InterceptCandidate],
        is_self_window_active: bool,
        telemetry: &mut CoordinatorTelemetryStore,
    ) {
        if is_self_window_active {
            self.last_conflict_key = None;
            self.apply_trigger_intercept(None, None, telemetry);
            return;
        }

        let chosen = candidates
            .iter()
            .find(|candidate| !candidate.is_global)
            .or_else(|| candidates.first());

        let Some(owner) = chosen else {
            self.last_conflict_key = None;
            self.apply_trigger_intercept(None, None, telemetry);
            return;
        };

        self.warn_on_intercept_conflict(owner, candidates, telemetry);
        self.apply_trigger_intercept(Some(owner.spec), Some(owner.script_id.as_str()), telemetry);
    }

    pub(crate) fn apply_trigger_intercept(
        &mut self,
        desired_intercept: Option<TriggerInterceptSpec>,
        owner_script_id: Option<&str>,
        telemetry: &mut CoordinatorTelemetryStore,
    ) {
        self.sync_with_hardware_state(desired_intercept, owner_script_id, telemetry);
        self.reconcile_trigger_intercept(desired_intercept, owner_script_id, telemetry);
        let is_grab_active = self.trigger_intercept.is_intercept_active();
        telemetry.update_intercept_flags(is_grab_active, owner_script_id);
    }

    fn warn_on_intercept_conflict(
        &mut self,
        owner: &InterceptCandidate,
        candidates: &[InterceptCandidate],
        telemetry: &mut CoordinatorTelemetryStore,
    ) {
        let conflicting_candidate = candidates.iter().find(|candidate| {
            candidate.script_id != owner.script_id && candidate.spec != owner.spec
        });
        let Some(blocked) = conflicting_candidate else {
            self.last_conflict_key = None;
            return;
        };

        let conflict_key = InterceptConflictKey {
            owner_script_id: owner.script_id.clone(),
            blocked_script_id: blocked.script_id.clone(),
            owner_spec: owner.spec,
            blocked_spec: blocked.spec,
        };
        if self.last_conflict_key.as_ref() == Some(&conflict_key) {
            return;
        }
        self.last_conflict_key = Some(conflict_key);
        telemetry.record_log(
            TelemetryLevel::Warning,
            Some(blocked.script_id.clone()),
            format!(
                "Trigger intercept conflict: '{}' holds EVIOCGRAB on {}, so '{}' cannot simultaneously intercept {}.",
                owner.script_name,
                owner.spec.trigger_input.display_label(),
                blocked.script_name,
                blocked.spec.trigger_input.display_label()
            ),
        );
    }

    fn sync_with_hardware_state(
        &mut self,
        desired_intercept: Option<TriggerInterceptSpec>,
        owner_script_id: Option<&str>,
        telemetry: &mut CoordinatorTelemetryStore,
    ) {
        if let Some(async_error) = self.trigger_intercept.take_last_error() {
            self.current_intercept = None;
            self.had_confirmed_active_intercept = false;
            self.failed_intercept_attempt = desired_intercept;
            telemetry.record_log(
                TelemetryLevel::Warning,
                owner_script_id.map(ToString::to_string),
                format!("Trigger intercept deactivated: {async_error}"),
            );
            telemetry.mark_dirty();
            return;
        }

        let observed_active = self.trigger_intercept.active_intercept();
        let is_active = self.trigger_intercept.is_intercept_active();
        if observed_active.is_some() || is_active {
            self.had_confirmed_active_intercept = true;
        }

        if let Some(active_spec) = observed_active {
            if self.current_intercept != Some(active_spec) {
                self.current_intercept = Some(active_spec);
                telemetry.mark_dirty();
            }
            return;
        }

        if !is_active && self.had_confirmed_active_intercept {
            self.current_intercept = None;
            self.had_confirmed_active_intercept = false;
            telemetry.mark_dirty();
        }
    }

    fn reconcile_trigger_intercept(
        &mut self,
        desired_intercept: Option<TriggerInterceptSpec>,
        owner_script_id: Option<&str>,
        telemetry: &mut CoordinatorTelemetryStore,
    ) {
        if desired_intercept.is_some() && desired_intercept == self.failed_intercept_attempt {
            return;
        }
        if desired_intercept != self.failed_intercept_attempt {
            self.failed_intercept_attempt = None;
        }
        if self.current_intercept == desired_intercept {
            return;
        }
        match self.trigger_intercept.set_intercept(desired_intercept) {
            Ok(()) => {
                self.current_intercept = desired_intercept;
                self.failed_intercept_attempt = None;
                self.had_confirmed_active_intercept = desired_intercept.is_some()
                    && (self.trigger_intercept.is_intercept_active()
                        || self.trigger_intercept.active_intercept().is_some());
            }
            Err(intercept_error) => {
                self.current_intercept = None;
                self.had_confirmed_active_intercept = false;
                self.failed_intercept_attempt = desired_intercept;
                telemetry.record_log(
                    TelemetryLevel::Warning,
                    owner_script_id.map(ToString::to_string),
                    format!("Trigger intercept update failed: {intercept_error}"),
                );
            }
        }
        telemetry.mark_dirty();
    }
}
