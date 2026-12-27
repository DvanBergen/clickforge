//! Result types, statistics, and cache signature for the rhythm simulator.

use std::fmt::{self, Write as _};
use std::hash::{DefaultHasher, Hasher};

use crate::models::{BlockId, CustomBlockDefinition, RecordedClip, VisualProgram};

const MILLISECONDS_PER_SECOND: f64 = 1_000.0;
const PERCENTILE_LOW_FRACTION: f64 = 0.05;
const PERCENTILE_MEDIAN_FRACTION: f64 = 0.5;
const PERCENTILE_HIGH_FRACTION: f64 = 0.95;

/// Visual lane category of one simulated action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeatCategory {
    MouseClick,
    MouseHold,
    MouseMove,
    MouseScroll,
    KeyAction,
    TypeText,
}

/// One simulated input action placed on the virtual timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct SimulatedBeatEvent {
    pub timestamp_ms: f64,
    pub category: BeatCategory,
    pub label: String,
    pub block_id: BlockId,
    pub duration_ms: f64,
}

/// Result of one dry run, bounded to `SIMULATION_WINDOW_MS` and `MAX_SIMULATED_BEATS`.
#[derive(Debug, Clone, PartialEq)]
pub struct RhythmSimulationTimeline {
    pub beats: Vec<SimulatedBeatEvent>,
    pub actions_per_second: f64,
    pub gap_p5_ms: f64,
    pub gap_median_ms: f64,
    pub gap_p95_ms: f64,
    pub has_variable_jitter: bool,
    pub is_single_pass: bool,
    pub simulated_span_ms: f64,
}

impl RhythmSimulationTimeline {
    /// Builds the timeline and its gap statistics from the simulated beats.
    pub(super) fn from_beats(
        beats: Vec<SimulatedBeatEvent>,
        simulated_span_ms: f64,
        is_single_pass: bool,
        has_variable_jitter: bool,
    ) -> Self {
        let mut sorted_gaps_ms: Vec<f64> = beats
            .windows(2)
            .map(|beat_pair| beat_pair[1].timestamp_ms - beat_pair[0].timestamp_ms)
            .collect();
        sorted_gaps_ms.sort_by(f64::total_cmp);
        Self {
            actions_per_second: beats.len() as f64 * MILLISECONDS_PER_SECOND / simulated_span_ms,
            gap_p5_ms: percentile_of_sorted(&sorted_gaps_ms, PERCENTILE_LOW_FRACTION),
            gap_median_ms: percentile_of_sorted(&sorted_gaps_ms, PERCENTILE_MEDIAN_FRACTION),
            gap_p95_ms: percentile_of_sorted(&sorted_gaps_ms, PERCENTILE_HIGH_FRACTION),
            has_variable_jitter,
            is_single_pass,
            simulated_span_ms,
            beats,
        }
    }
}

impl RhythmSimulationTimeline {
    /// Formats the stats line shown next to the rhythm lane.
    pub fn summary_line(&self) -> String {
        if self.beats.is_empty() {
            return "No actions in the simulated window".to_string();
        }
        if self.is_single_pass {
            return format!(
                "Single pass  |  {} actions in {:.0} ms",
                self.beats.len(),
                self.simulated_span_ms
            );
        }
        let low_gap_ms = self.gap_p5_ms.round();
        let high_gap_ms = self.gap_p95_ms.round();
        if (low_gap_ms - high_gap_ms).abs() < f64::EPSILON {
            return format!(
                "{:.1} actions/s  |  gap {low_gap_ms:.0} ms (p5-p95)",
                self.actions_per_second
            );
        }
        format!(
            "{:.1} actions/s  |  gap {low_gap_ms:.0}-{high_gap_ms:.0} ms (p5-p95)",
            self.actions_per_second
        )
    }
}

/// Hashes everything the simulation depends on, so the canvas can cache a timeline per frame.
#[cfg(test)]
pub fn compute_program_signature(
    program: &VisualProgram,
    custom_blocks: &[CustomBlockDefinition],
) -> u64 {
    compute_program_signature_with_recordings(program, custom_blocks, &[])
}

/// Hashes the visual program, custom tiles, and recordings library for rhythm preview caching.
pub fn compute_program_signature_with_recordings(
    program: &VisualProgram,
    custom_blocks: &[CustomBlockDefinition],
    recordings: &[RecordedClip],
) -> u64 {
    let mut hasher = DefaultHasher::new();
    let mut hash_writer = HasherWriter(&mut hasher);
    let _ = write!(hash_writer, "{:?}{:?}", program.trigger, program.statements);
    for definition in custom_blocks {
        let _ = write!(hash_writer, "{}{:?}", definition.id, definition.statements);
    }
    for clip in recordings {
        let _ = write!(
            hash_writer,
            "{}:{}:{}",
            clip.id,
            clip.updated_at_epoch_ms,
            clip.events.len()
        );
    }
    hasher.finish()
}

struct HasherWriter<'hasher>(&'hasher mut DefaultHasher);

impl fmt::Write for HasherWriter<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.write(text.as_bytes());
        Ok(())
    }
}

/// Linear-interpolated percentile of an ascending slice; `0.0` for an empty slice.
fn percentile_of_sorted(sorted_values: &[f64], fraction: f64) -> f64 {
    let Some(last_index) = sorted_values.len().checked_sub(1) else {
        return 0.0;
    };
    let exact_position = fraction.clamp(0.0, 1.0) * last_index as f64;
    let lower_index = exact_position.floor() as usize;
    let upper_index = (lower_index + 1).min(last_index);
    let blend_fraction = exact_position - lower_index as f64;
    sorted_values[lower_index] * (1.0 - blend_fraction)
        + sorted_values[upper_index] * blend_fraction
}
