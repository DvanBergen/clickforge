use std::collections::{HashMap, HashSet};

use egui::Color32;

use crate::models::{
    ActiveWindowSnapshot, CoordinatorSnapshot, ScriptDocument, ScriptExecutionPhase, ScriptMode,
    ScriptRuntimeStatus, TargetScope, TriggerBlock, ValidationReport,
};
use crate::ui::theme::{
    ACCENT_PRIMARY, ACCENT_PRIMARY_TINT, BG_CANVAS, BORDER_STRONG, BORDER_SUBTLE, STATUS_DANGER,
    STATUS_DANGER_INK, STATUS_DANGER_SOLID, STATUS_DANGER_TINT, STATUS_INFO_INK, STATUS_RUNNING,
    STATUS_RUNNING_INK, STATUS_RUNNING_TINT, SURFACE_PANEL, TEXT_MUTED, truncate_display_text,
};

pub(crate) const DEFAULT_UINPUT_OFFLINE_HINT: &str = "Unable to open /dev/uinput. Run 'sudo modprobe uinput' or 'sudo scripts/install_udev_rules.sh', then restart ClickForge.";
pub(crate) const SELF_WINDOW_PAUSE_NOTE: &str =
    "All scripts and Trigger Grab pause automatically while pointer or focus is inside ClickForge.";
pub(crate) const MAX_FOCUSED_TITLE_CHARS: usize = 42;
const MAX_ERROR_DETAIL_CHARS: usize = 160;

type StatusPalette = (Color32, Color32, Color32, Color32);

const PALETTE_RUNNING: StatusPalette = (
    STATUS_RUNNING_TINT,
    STATUS_RUNNING_INK,
    STATUS_RUNNING,
    STATUS_RUNNING,
);
const PALETTE_WARNING: StatusPalette = (
    ACCENT_PRIMARY_TINT,
    ACCENT_PRIMARY,
    ACCENT_PRIMARY,
    ACCENT_PRIMARY,
);
const PALETTE_DANGER: StatusPalette = (
    STATUS_DANGER_TINT,
    STATUS_DANGER_INK,
    STATUS_DANGER,
    STATUS_DANGER_SOLID,
);
const PALETTE_INFO: StatusPalette = (
    SURFACE_PANEL,
    STATUS_INFO_INK,
    BORDER_STRONG,
    STATUS_INFO_INK,
);
const PALETTE_OFF: StatusPalette = (BG_CANVAS, TEXT_MUTED, BORDER_SUBTLE, BORDER_SUBTLE);

/// Resolved presentation descriptor for a single script's live execution state.
#[derive(Debug, Clone)]
pub(crate) struct ScriptLiveStatusInfo {
    pub card_label: &'static str,
    pub compact_label: &'static str,
    pub fill_color: Color32,
    pub ink_color: Color32,
    pub border_color: Color32,
    pub bar_color: Color32,
    pub explanation: String,
    pub is_prominent: bool,
}

impl ScriptLiveStatusInfo {
    fn from_palette(
        card_label: &'static str,
        compact_label: &'static str,
        (fill_color, ink_color, border_color, bar_color): StatusPalette,
        explanation: String,
        is_prominent: bool,
    ) -> Self {
        Self {
            card_label,
            compact_label,
            fill_color,
            ink_color,
            border_color,
            bar_color,
            explanation,
            is_prominent,
        }
    }
}

/// Top-level summary displayed inside the Active tab's global engine status hero card.
#[derive(Debug, Clone)]
pub(crate) struct GlobalEngineSummary {
    pub headline: &'static str,
    pub subline: String,
    pub bar_color: Color32,
    pub headline_color: Color32,
    pub border_color: Color32,
    pub enabled_count: usize,
}

/// Returns the script document currently active in the coordinator when an enabled script has unsaved edits.
pub(crate) fn resolve_effective_live_script<'script>(
    draft_script: &'script ScriptDocument,
    live_synced_script: Option<&'script ScriptDocument>,
    is_dirty: bool,
) -> &'script ScriptDocument {
    if draft_script.is_enabled && is_dirty {
        return live_synced_script.unwrap_or(draft_script);
    }
    draft_script
}

/// Classifies a script's live runtime status into labels, palette tokens, and a plain-English reason.
///
/// Live execution phases (`Running`, `Armed`, `Compiling`, `Error`, `WaitingForFocus`) are evaluated
/// before draft validation so unsaved invalid edits never mask an actively running script as `SETUP NEEDED`.
pub(crate) fn classify_script_live_status(
    draft_script: &ScriptDocument,
    live_synced_script: Option<&ScriptDocument>,
    is_dirty: bool,
    draft_validation_report: &ValidationReport,
    snapshot: &CoordinatorSnapshot,
) -> ScriptLiveStatusInfo {
    let effective_live_script =
        resolve_effective_live_script(draft_script, live_synced_script, is_dirty);
    let runtime_status = snapshot.status_for_script(&draft_script.id);
    let phase = runtime_status
        .map(|status| status.phase)
        .unwrap_or(ScriptExecutionPhase::Disabled);

    if (snapshot.is_emergency_stopped && draft_script.is_enabled)
        || phase == ScriptExecutionPhase::StoppedByKillSwitch
    {
        return ScriptLiveStatusInfo::from_palette(
            "EMERGENCY STOPPED",
            "STOPPED",
            PALETTE_DANGER,
            "Halted by Kill-Switch or STOP ALL. Click Resume Armed Scripts to re-arm.".to_string(),
            true,
        );
    }

    if phase == ScriptExecutionPhase::Running {
        return classify_running_status(runtime_status);
    }

    if phase == ScriptExecutionPhase::Armed {
        return ScriptLiveStatusInfo::from_palette(
            "ARMED & READY",
            "ARMED",
            PALETTE_RUNNING,
            build_armed_explanation(
                effective_live_script,
                runtime_status,
                snapshot.input_status.is_uinput_ready,
            ),
            true,
        );
    }

    if phase == ScriptExecutionPhase::Compiling {
        return ScriptLiveStatusInfo::from_palette(
            "COMPILING",
            "BUILD",
            PALETTE_INFO,
            "Compiling Advanced Rust script in background build cache...".to_string(),
            true,
        );
    }

    if phase == ScriptExecutionPhase::Error {
        return classify_error_status(effective_live_script, runtime_status);
    }

    if draft_script.is_enabled && phase == ScriptExecutionPhase::WaitingForFocus {
        return classify_waiting_for_focus_status(
            effective_live_script,
            snapshot.is_paused_for_self_window,
        );
    }

    let is_live_synced_enabled = draft_script.is_enabled
        && is_dirty
        && live_synced_script.is_some_and(|synced| synced.is_enabled);
    if !draft_validation_report.is_valid() && !is_live_synced_enabled {
        let first_issue = draft_validation_report
            .issues
            .first()
            .map(|issue| issue.message.clone())
            .unwrap_or_else(|| "Complete script setup in Editor before enabling.".to_string());
        return ScriptLiveStatusInfo::from_palette(
            "SETUP NEEDED",
            "SETUP",
            PALETTE_WARNING,
            first_issue,
            false,
        );
    }

    if !draft_script.is_enabled {
        return ScriptLiveStatusInfo::from_palette(
            "OFF",
            "OFF",
            PALETTE_OFF,
            "Turn ON to arm this script.".to_string(),
            false,
        );
    }

    classify_enabled_script_status(effective_live_script, runtime_status, phase, snapshot)
}

fn classify_running_status(runtime_status: Option<&ScriptRuntimeStatus>) -> ScriptLiveStatusInfo {
    let actions_count = runtime_status
        .map(|status| status.total_actions_emitted)
        .unwrap_or(0);
    let explanation = match runtime_status.and_then(|status| status.last_sampled_delay_ms) {
        Some(delay_ms) => {
            format!("Actively executing ({actions_count} actions sent, last delay {delay_ms} ms)")
        }
        None => format!("Actively executing ({actions_count} actions sent)"),
    };
    ScriptLiveStatusInfo::from_palette("RUNNING", "RUNNING", PALETTE_RUNNING, explanation, true)
}

fn classify_error_status(
    effective_live_script: &ScriptDocument,
    runtime_status: Option<&ScriptRuntimeStatus>,
) -> ScriptLiveStatusInfo {
    let card_label = if effective_live_script.mode == ScriptMode::AdvancedRust {
        "COMPILE ERROR"
    } else {
        "ERROR"
    };
    let detail = runtime_status
        .and_then(|status| status.last_error.as_deref())
        .map(|error_text| truncate_display_text(error_text, MAX_ERROR_DETAIL_CHARS))
        .unwrap_or_else(|| {
            "Script stopped with an error. Inspect Telemetry logs for details.".to_string()
        });
    ScriptLiveStatusInfo::from_palette(card_label, "ERROR", PALETTE_DANGER, detail, true)
}

fn classify_waiting_for_focus_status(
    effective_live_script: &ScriptDocument,
    is_paused_for_self_window: bool,
) -> ScriptLiveStatusInfo {
    let (card_label, compact_label) =
        if is_paused_for_self_window && effective_live_script.target_scope.is_global() {
            ("PAUSED (CLICKFORGE)", "PAUSED")
        } else {
            ("WAITING FOR GAME", "WAIT GAME")
        };
    ScriptLiveStatusInfo::from_palette(
        card_label,
        compact_label,
        PALETTE_WARNING,
        build_waiting_for_game_explanation(effective_live_script, is_paused_for_self_window),
        true,
    )
}

fn classify_enabled_script_status(
    script: &ScriptDocument,
    runtime_status: Option<&ScriptRuntimeStatus>,
    phase: ScriptExecutionPhase,
    snapshot: &CoordinatorSnapshot,
) -> ScriptLiveStatusInfo {
    match phase {
        ScriptExecutionPhase::Running => classify_running_status(runtime_status),
        ScriptExecutionPhase::Armed => ScriptLiveStatusInfo::from_palette(
            "ARMED & READY",
            "ARMED",
            PALETTE_RUNNING,
            build_armed_explanation(
                script,
                runtime_status,
                snapshot.input_status.is_uinput_ready,
            ),
            true,
        ),
        ScriptExecutionPhase::WaitingForFocus => {
            classify_waiting_for_focus_status(script, snapshot.is_paused_for_self_window)
        }
        ScriptExecutionPhase::Disabled => {
            if let Some(arm_key) = script.arm_toggle_key
                && runtime_status.is_some_and(|status| !status.is_armed_by_toggle)
            {
                return ScriptLiveStatusInfo::from_palette(
                    "ARM TOGGLE OFF",
                    "ARM OFF",
                    PALETTE_WARNING,
                    format!("Press {} to arm this script.", arm_key.display_label()),
                    true,
                );
            }
            if matches!(script.target_scope, TargetScope::SelectedGame(_))
                || snapshot.is_paused_for_self_window
            {
                return classify_waiting_for_focus_status(
                    script,
                    snapshot.is_paused_for_self_window,
                );
            }
            ScriptLiveStatusInfo::from_palette(
                "ARMED & READY",
                "ARMED",
                PALETTE_RUNNING,
                build_armed_explanation(
                    script,
                    runtime_status,
                    snapshot.input_status.is_uinput_ready,
                ),
                true,
            )
        }
        ScriptExecutionPhase::Compiling
        | ScriptExecutionPhase::StoppedByKillSwitch
        | ScriptExecutionPhase::Error => ScriptLiveStatusInfo::from_palette(
            "OFF",
            "OFF",
            PALETTE_OFF,
            "Turn ON to arm this script.".to_string(),
            false,
        ),
    }
}

/// Computes the top-level engine state displayed in the Active hero card.
pub(crate) fn classify_global_engine_state(
    scripts: &[ScriptDocument],
    last_synced_scripts_by_id: &HashMap<String, ScriptDocument>,
    dirty_script_ids: &HashSet<String>,
    snapshot: &CoordinatorSnapshot,
) -> GlobalEngineSummary {
    let enabled_live_scripts: Vec<&ScriptDocument> = scripts
        .iter()
        .filter(|script| script.is_enabled)
        .map(|script| {
            let is_dirty = dirty_script_ids.contains(&script.id);
            resolve_effective_live_script(
                script,
                last_synced_scripts_by_id.get(&script.id),
                is_dirty,
            )
        })
        .collect();
    let enabled_count = enabled_live_scripts.len();

    if snapshot.is_emergency_stopped {
        return GlobalEngineSummary {
            headline: "EMERGENCY STOPPED",
            subline: format!(
                "All scripts halted and virtual inputs released (stop count: {}). Click Resume Armed Scripts to re-arm {} enabled script(s).",
                snapshot.emergency_stop_count, enabled_count
            ),
            bar_color: STATUS_DANGER_SOLID,
            headline_color: STATUS_DANGER_INK,
            border_color: STATUS_DANGER,
            enabled_count,
        };
    }

    if enabled_count == 0 {
        return GlobalEngineSummary {
            headline: "ALL SCRIPTS OFF",
            subline: "Zero scripts are enabled. Turn ON a script below to arm it.".to_string(),
            bar_color: BORDER_STRONG,
            headline_color: TEXT_MUTED,
            border_color: BORDER_SUBTLE,
            enabled_count,
        };
    }

    let counts = tally_enabled_script_phases(&enabled_live_scripts, snapshot);
    let focused_label = resolve_focused_window_label(snapshot.focused_window.as_ref());

    if counts.running_count > 0 {
        let suffix = plural_suffix(counts.running_count);
        let subline = match focused_label {
            Some(window_name) => format!(
                "{} script{suffix} actively executing ({} actions sent). Focused window: {window_name}.",
                counts.running_count, counts.total_running_actions
            ),
            None => format!(
                "{} script{suffix} actively executing ({} actions sent).",
                counts.running_count, counts.total_running_actions
            ),
        };
        return GlobalEngineSummary {
            headline: "CLICKING LIVE",
            subline,
            bar_color: STATUS_RUNNING,
            headline_color: STATUS_RUNNING_INK,
            border_color: STATUS_RUNNING,
            enabled_count,
        };
    }

    if counts.armed_count > 0 {
        let suffix = plural_suffix(counts.armed_count);
        let subline = match focused_label {
            Some(window_name) => format!(
                "Focused window: {window_name} (matched {} armed script{suffix}).",
                counts.armed_count
            ),
            None => format!(
                "{} global script{suffix} armed and ready for your trigger input.",
                counts.armed_count
            ),
        };
        return GlobalEngineSummary {
            headline: "ARMED & READY",
            subline,
            bar_color: STATUS_RUNNING,
            headline_color: STATUS_RUNNING_INK,
            border_color: BORDER_STRONG,
            enabled_count,
        };
    }

    if counts.waiting_count > 0 {
        let has_selected_game = enabled_live_scripts
            .iter()
            .any(|script| !script.target_scope.is_global());
        let (headline, subline) = if snapshot.is_paused_for_self_window {
            let resolved_headline = if has_selected_game {
                "WAITING FOR TARGET GAME"
            } else {
                "PAUSED (CLICKFORGE)"
            };
            (resolved_headline, SELF_WINDOW_PAUSE_NOTE.to_string())
        } else {
            let resolved_subline = match focused_label {
                Some(window_name) => format!(
                    "Focused window '{window_name}' does not match any enabled game target. Alt-Tab into your game to activate."
                ),
                None => {
                    "No game target is focused. Alt-Tab into your game to activate.".to_string()
                }
            };
            ("WAITING FOR TARGET GAME", resolved_subline)
        };
        return GlobalEngineSummary {
            headline,
            subline,
            bar_color: ACCENT_PRIMARY,
            headline_color: ACCENT_PRIMARY,
            border_color: BORDER_STRONG,
            enabled_count,
        };
    }

    if counts.arm_toggle_off_count > 0 {
        return GlobalEngineSummary {
            headline: "ARM TOGGLE OFF",
            subline: "Enabled scripts are disarmed by their Arm Toggle key. Press the bound Arm key to arm."
                .to_string(),
            bar_color: ACCENT_PRIMARY,
            headline_color: ACCENT_PRIMARY,
            border_color: BORDER_STRONG,
            enabled_count,
        };
    }

    if counts.compiling_count > 0 {
        return GlobalEngineSummary {
            headline: "COMPILING SCRIPT",
            subline: "Building Advanced Rust binary in background cache.".to_string(),
            bar_color: STATUS_INFO_INK,
            headline_color: STATUS_INFO_INK,
            border_color: BORDER_STRONG,
            enabled_count,
        };
    }

    if counts.error_count > 0 {
        return GlobalEngineSummary {
            headline: "SCRIPT ERROR",
            subline: "One or more enabled scripts stopped with an error. Inspect details below."
                .to_string(),
            bar_color: STATUS_DANGER,
            headline_color: STATUS_DANGER_INK,
            border_color: STATUS_DANGER,
            enabled_count,
        };
    }

    GlobalEngineSummary {
        headline: "ALL SCRIPTS OFF",
        subline: "No scripts are currently armed.".to_string(),
        bar_color: BORDER_STRONG,
        headline_color: TEXT_MUTED,
        border_color: BORDER_SUBTLE,
        enabled_count,
    }
}

#[derive(Default)]
struct EnabledPhaseTally {
    running_count: usize,
    armed_count: usize,
    waiting_count: usize,
    compiling_count: usize,
    error_count: usize,
    arm_toggle_off_count: usize,
    total_running_actions: u64,
}

fn tally_enabled_script_phases(
    enabled_scripts: &[&ScriptDocument],
    snapshot: &CoordinatorSnapshot,
) -> EnabledPhaseTally {
    let mut tally = EnabledPhaseTally::default();
    for script in enabled_scripts {
        let status = snapshot.status_for_script(&script.id);
        match status.map(|entry| entry.phase) {
            Some(ScriptExecutionPhase::Running) => {
                tally.running_count = tally.running_count.saturating_add(1);
                tally.total_running_actions = tally
                    .total_running_actions
                    .saturating_add(status.map(|entry| entry.total_actions_emitted).unwrap_or(0));
            }
            Some(ScriptExecutionPhase::Armed) => {
                tally.armed_count = tally.armed_count.saturating_add(1);
            }
            Some(ScriptExecutionPhase::WaitingForFocus) => {
                tally.waiting_count = tally.waiting_count.saturating_add(1);
            }
            Some(ScriptExecutionPhase::Compiling) => {
                tally.compiling_count = tally.compiling_count.saturating_add(1);
            }
            Some(ScriptExecutionPhase::Error) => {
                tally.error_count = tally.error_count.saturating_add(1);
            }
            Some(ScriptExecutionPhase::Disabled)
                if script.arm_toggle_key.is_some()
                    && status.is_some_and(|entry| !entry.is_armed_by_toggle) =>
            {
                tally.arm_toggle_off_count = tally.arm_toggle_off_count.saturating_add(1);
            }
            _ if matches!(script.target_scope, TargetScope::SelectedGame(_))
                || snapshot.is_paused_for_self_window =>
            {
                tally.waiting_count = tally.waiting_count.saturating_add(1);
            }
            _ => {
                tally.armed_count = tally.armed_count.saturating_add(1);
            }
        }
    }
    tally
}

fn build_armed_explanation(
    script: &ScriptDocument,
    runtime_status: Option<&ScriptRuntimeStatus>,
    is_uinput_ready: bool,
) -> String {
    let trigger_instruction = match script.mode {
        ScriptMode::VisualBlocks => describe_trigger_action(&script.visual_program.trigger),
        ScriptMode::AdvancedRust => "Advanced Rust worker active and awaiting input".to_string(),
    };

    let intercept_note = if !is_uinput_ready {
        " (uinput offline)"
    } else if !script.intercept_trigger_input {
        ""
    } else if runtime_status.is_some_and(|status| status.is_intercept_grab_active) {
        " (Intercept ON)"
    } else {
        " (Intercept armed)"
    };

    format!("Ready: {trigger_instruction}{intercept_note}")
}

fn describe_trigger_action(trigger: &TriggerBlock) -> String {
    let chord_label = trigger.chord_display_label().unwrap_or_default();
    match trigger {
        TriggerBlock::WhileInputHeld { .. } => format!("Hold {chord_label} to fire"),
        TriggerBlock::OnInputToggle { .. } => format!("Press {chord_label} to toggle firing"),
        TriggerBlock::OnInputPressed { .. } => format!("Press {chord_label} to run once"),
        TriggerBlock::LoopWhileActive => "Looping continuously while focused".to_string(),
    }
}

fn build_waiting_for_game_explanation(
    script: &ScriptDocument,
    is_paused_for_self_window: bool,
) -> String {
    if is_paused_for_self_window {
        if script.target_scope.is_global() {
            return "Standing down while ClickForge is active; resumes when leaving ClickForge."
                .to_string();
        }
        let target_name = resolve_target_display_name(script);
        return format!(
            "Standing down while ClickForge is active; resumes when returning to '{target_name}'."
        );
    }
    let target_name = resolve_target_display_name(script);
    format!("Paused until '{target_name}' is the focused window.")
}

fn resolve_target_display_name(script: &ScriptDocument) -> &str {
    match &script.target_scope {
        TargetScope::SelectedGame(rule) if !rule.display_name.trim().is_empty() => {
            rule.display_name.trim()
        }
        TargetScope::SelectedGame(_) => "target game",
        TargetScope::Global => "Global",
    }
}

fn resolve_focused_window_label(focused_window: Option<&ActiveWindowSnapshot>) -> Option<String> {
    let window = focused_window.filter(|entry| !entry.is_empty())?;
    let raw_label = if !window.title.trim().is_empty() {
        window.title.trim()
    } else {
        window.app_id.trim()
    };
    if raw_label.is_empty() {
        return None;
    }
    Some(truncate_display_text(raw_label, MAX_FOCUSED_TITLE_CHARS))
}

fn plural_suffix(item_count: usize) -> &'static str {
    if item_count == 1 { "" } else { "s" }
}

#[cfg(test)]
#[path = "status_classifier_tests.rs"]
mod tests;
