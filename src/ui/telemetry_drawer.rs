mod histogram;

use egui::{
    Align, Button, Color32, CornerRadius, FontId, Frame, Layout, Margin, RichText, ScrollArea,
    Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::engine::timing::compute_gaussian_histogram_buckets;
use crate::models::{
    ActiveWindowSnapshot, CoordinatorSnapshot, CustomBlockDefinition, InputSubsystemStatus,
    ScriptDocument, ScriptRuntimeStatus, TelemetryLevel, TelemetryLogEntry,
};
use crate::ui::glyphs::{GlyphKind, allocate_and_paint_glyph};
use crate::ui::theme::{
    CORNER_RADIUS_PILL_PX, CORNER_RADIUS_SM_PX, FONT_SIZE_SMALL_PX, font_family_semibold,
    paint_card_top_highlight, palette, rich_mono, rich_mono_bold, rich_semibold,
    truncate_display_text,
};

const DRAWER_HEADER_GLYPH_SIZE_PX: f32 = 13.0;

const MIN_DRAWER_BODY_HEIGHT_PX: f32 = 138.0;
const HISTOGRAM_WIDTH_RATIO: f32 = 0.36;
const HISTOGRAM_MIN_WIDTH_PX: f32 = 280.0;
const HISTOGRAM_MAX_WIDTH_PX: f32 = 420.0;
const HISTOGRAM_SAMPLE_COUNT: usize = 2_000;
const HISTOGRAM_BUCKET_COUNT: usize = 20;
const LOGS_HEADER_HEIGHT_PX: f32 = 52.0;
const COMPACT_HEADER_WIDTH_PX: f32 = 860.0;
const WIDE_HEADER_FIXED_OVERHEAD_PX: f32 = 620.0;
const COMPACT_HEADER_FIXED_OVERHEAD_PX: f32 = 340.0;
const FOCUS_CHAR_ESTIMATE_PX: f32 = 7.4;
const MIN_FOCUS_CHARS: usize = 10;
const MAX_FOCUS_CHARS_WIDE: usize = 34;
const MAX_FOCUS_CHARS_COMPACT: usize = 28;
const MAX_COMPOSITOR_CHARS: usize = 14;
const BADGE_HEIGHT_PX: f32 = 21.0;

/// Cached Gaussian histogram buckets and drawer view preferences (hidden toggle, cleared log cutoff).
#[derive(Debug, Default, Clone)]
pub struct GaussianHistogramCache {
    cached_key: Option<(u64, u64, u64, u64)>,
    buckets: Vec<u32>,
    pub(super) is_histogram_hidden: bool,
    cleared_log_cutoff_timestamp_ms: u64,
    cleared_log_cutoff_sequence_number: u64,
}

impl GaussianHistogramCache {
    /// Returns cached histogram buckets for the supplied Gaussian offset parameters.
    pub fn buckets_for(
        &mut self,
        min_offset_ms: f64,
        max_offset_ms: f64,
        mean_offset_ms: f64,
        std_dev_ms: f64,
    ) -> &[u32] {
        let parameter_key = (
            min_offset_ms.to_bits(),
            max_offset_ms.to_bits(),
            mean_offset_ms.to_bits(),
            std_dev_ms.to_bits(),
        );
        if self.cached_key != Some(parameter_key) {
            self.buckets = compute_gaussian_histogram_buckets(
                min_offset_ms,
                max_offset_ms,
                mean_offset_ms,
                std_dev_ms,
                HISTOGRAM_SAMPLE_COUNT,
                HISTOGRAM_BUCKET_COUNT,
            );
            self.cached_key = Some(parameter_key);
        }
        &self.buckets
    }

    fn clear_logs_up_to(&mut self, telemetry_logs: &[TelemetryLogEntry]) {
        if let Some(latest_ms) = telemetry_logs
            .iter()
            .map(|entry| entry.timestamp_unix_ms)
            .max()
        {
            self.cleared_log_cutoff_timestamp_ms =
                self.cleared_log_cutoff_timestamp_ms.max(latest_ms);
        }
        if let Some(latest_number) = telemetry_logs
            .iter()
            .map(|entry| entry.sequence_number)
            .max()
        {
            self.cleared_log_cutoff_sequence_number =
                self.cleared_log_cutoff_sequence_number.max(latest_number);
        }
    }

    fn is_log_visible(&self, entry: &TelemetryLogEntry) -> bool {
        (self.cleared_log_cutoff_timestamp_ms == 0 && self.cleared_log_cutoff_sequence_number == 0)
            || entry.sequence_number > self.cleared_log_cutoff_sequence_number
            || entry.timestamp_unix_ms > self.cleared_log_cutoff_timestamp_ms
    }
}

/// Renders the collapsible bottom telemetry bar, subsystem badges, Gaussian histogram, and logs.
pub fn render_telemetry_drawer(
    ui: &mut Ui,
    is_expanded: &mut bool,
    expanded_height_px: f32,
    active_script: Option<&ScriptDocument>,
    custom_blocks: &[CustomBlockDefinition],
    snapshot: &CoordinatorSnapshot,
    histogram_cache: &mut GaussianHistogramCache,
) -> bool {
    let active_status = active_script.and_then(|script| snapshot.status_for_script(&script.id));
    let has_selected_script = active_script.is_some();
    let did_toggle = render_header_strip(
        ui,
        is_expanded,
        has_selected_script,
        active_status,
        snapshot,
    );
    if !*is_expanded {
        return did_toggle;
    }

    ui.add_space(6.0);
    ui.separator();
    ui.add_space(6.0);

    let body_height_px = expanded_height_px.max(MIN_DRAWER_BODY_HEIGHT_PX);
    let total_width_px = ui.available_width();
    let row_size = vec2(total_width_px, body_height_px);
    ui.allocate_ui_with_layout(row_size, Layout::left_to_right(Align::Min), |ui| {
        if !histogram_cache.is_histogram_hidden {
            let column_width_px = (total_width_px * HISTOGRAM_WIDTH_RATIO)
                .clamp(HISTOGRAM_MIN_WIDTH_PX, HISTOGRAM_MAX_WIDTH_PX)
                .min((total_width_px * 0.48).max(200.0));
            let column_size = vec2(column_width_px, body_height_px);
            ui.allocate_ui_with_layout(column_size, Layout::top_down(Align::Min), |ui| {
                histogram::render_histogram_column(
                    ui,
                    active_script,
                    custom_blocks,
                    active_status,
                    &snapshot.recent_delay_samples_ms,
                    histogram_cache,
                    body_height_px,
                );
            });
            ui.separator();
        }
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            render_log_viewer(
                ui,
                &snapshot.telemetry_logs,
                histogram_cache,
                body_height_px,
            );
        });
    });

    did_toggle
}

fn render_header_strip(
    ui: &mut Ui,
    is_expanded: &mut bool,
    has_selected_script: bool,
    active_status: Option<&ScriptRuntimeStatus>,
    snapshot: &CoordinatorSnapshot,
) -> bool {
    let available_width_px = ui.available_width();
    if available_width_px < COMPACT_HEADER_WIDTH_PX {
        return render_compact_two_row_header(
            ui,
            is_expanded,
            has_selected_script,
            active_status,
            snapshot,
            available_width_px,
        );
    }

    let max_focus_chars = (((available_width_px - WIDE_HEADER_FIXED_OVERHEAD_PX)
        / FOCUS_CHAR_ESTIMATE_PX)
        .floor() as usize)
        .clamp(MIN_FOCUS_CHARS, MAX_FOCUS_CHARS_WIDE);

    let mut did_toggle = false;
    ui.horizontal(|ui| {
        did_toggle = render_drawer_toggle_button(ui, is_expanded);
        ui.separator();
        render_focus_summary(ui, snapshot.focused_window.as_ref(), max_focus_chars);
        ui.separator();
        render_subsystem_badges(ui, &snapshot.input_status);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            render_header_metrics(ui, has_selected_script, active_status, snapshot);
        });
    });
    did_toggle
}

fn render_compact_two_row_header(
    ui: &mut Ui,
    is_expanded: &mut bool,
    has_selected_script: bool,
    active_status: Option<&ScriptRuntimeStatus>,
    snapshot: &CoordinatorSnapshot,
    available_width_px: f32,
) -> bool {
    let max_focus_chars = (((available_width_px - COMPACT_HEADER_FIXED_OVERHEAD_PX)
        / FOCUS_CHAR_ESTIMATE_PX)
        .floor() as usize)
        .clamp(MIN_FOCUS_CHARS, MAX_FOCUS_CHARS_COMPACT);

    let mut did_toggle = false;
    ui.horizontal(|ui| {
        did_toggle = render_drawer_toggle_button(ui, is_expanded);
        ui.separator();
        render_focus_summary(ui, snapshot.focused_window.as_ref(), max_focus_chars);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            render_header_metrics(ui, has_selected_script, active_status, snapshot);
        });
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        render_subsystem_badges(ui, &snapshot.input_status);
    });
    did_toggle
}

fn render_drawer_toggle_button(ui: &mut Ui, is_expanded: &mut bool) -> bool {
    let toggle_text = if *is_expanded {
        "▾ Telemetry"
    } else {
        "▸ Telemetry"
    };
    let toggle_tooltip = if *is_expanded {
        "Collapse telemetry and runtime logs"
    } else {
        "Expand telemetry, Gaussian histogram, and runtime logs"
    };
    let toggle_button = Button::new(rich_semibold(
        toggle_text,
        FONT_SIZE_SMALL_PX,
        palette().text_primary,
    ))
    .fill(palette().surface_elevated)
    .stroke(Stroke::new(1.0, palette().border_subtle));
    if ui
        .add(toggle_button)
        .on_hover_text(toggle_tooltip)
        .clicked()
    {
        *is_expanded = !*is_expanded;
        return true;
    }
    false
}

fn render_header_metrics(
    ui: &mut Ui,
    has_selected_script: bool,
    active_status: Option<&ScriptRuntimeStatus>,
    snapshot: &CoordinatorSnapshot,
) {
    let last_delay_ms = resolve_header_last_delay_ms(has_selected_script, active_status, snapshot);
    let last_delay_label = last_delay_ms
        .map(|delay_ms| format!("{delay_ms} ms"))
        .unwrap_or_else(|| "-".to_string());
    let total_actions = active_status
        .map(|status| status.total_actions_emitted)
        .unwrap_or(0);
    let metrics_text = format!("Actions: {total_actions}  |  Last: {last_delay_label}");
    let response = ui.label(rich_mono(
        metrics_text,
        FONT_SIZE_SMALL_PX,
        palette().text_primary,
    ));

    if has_selected_script && last_delay_ms.is_none() {
        response.on_hover_text("No delay samples recorded for the selected script yet.");
        return;
    }
    if let Some(tooltip) = format_delay_stats_tooltip(&snapshot.recent_delay_samples_ms) {
        response.on_hover_text(tooltip);
    }
}

fn resolve_header_last_delay_ms(
    has_selected_script: bool,
    active_status: Option<&ScriptRuntimeStatus>,
    snapshot: &CoordinatorSnapshot,
) -> Option<u64> {
    if has_selected_script {
        return active_status.and_then(|status| status.last_sampled_delay_ms);
    }
    snapshot.recent_delay_samples_ms.last().copied()
}

fn render_focus_summary(
    ui: &mut Ui,
    focused_window: Option<&ActiveWindowSnapshot>,
    max_focus_chars: usize,
) {
    let Some(window) = focused_window else {
        ui.label(rich_mono(
            "Focus: None",
            FONT_SIZE_SMALL_PX,
            palette().text_muted,
        ));
        return;
    };
    let full_title = non_empty_or(&window.title, "(untitled)");
    let app_id = non_empty_or(&window.app_id, "none");
    let pid_text = window
        .pid
        .map(|pid| pid.to_string())
        .unwrap_or_else(|| "-".to_string());
    let compositor = non_empty_or(&window.compositor_name, "unknown");
    let short_title = truncate_display_text(full_title, max_focus_chars);
    let tooltip =
        format!("Title: {full_title}\napp_id: {app_id}\nPID: {pid_text}\nCompositor: {compositor}");
    ui.label(rich_mono(
        format!("Focus: {short_title}"),
        FONT_SIZE_SMALL_PX,
        palette().text_muted,
    ))
    .on_hover_text(tooltip);
}

fn render_subsystem_badges(ui: &mut Ui, input_status: &InputSubsystemStatus) {
    let uinput_tooltip = if input_status.is_uinput_ready {
        "uinput: Ready (/dev/uinput virtual injection active)".to_string()
    } else {
        let detail = input_status
            .uinput_error
            .as_deref()
            .unwrap_or("Virtual input unavailable");
        format!("uinput: Offline\n{detail}")
    };
    render_ready_pill(ui, "uinput", input_status.is_uinput_ready, &uinput_tooltip);

    let evdev_tooltip = if input_status.is_evdev_ready {
        format!(
            "evdev: Ready ({} monitored input device(s))",
            input_status.monitored_device_count
        )
    } else {
        let detail = input_status
            .evdev_error
            .as_deref()
            .unwrap_or("Input monitor unavailable");
        format!("evdev: Offline\n{detail}")
    };
    render_ready_pill(ui, "evdev", input_status.is_evdev_ready, &evdev_tooltip);

    if input_status.is_trigger_intercept_active {
        let grab_tooltip =
            "Trigger Interception (EVIOCGRAB) is actively suppressing trigger passthrough";
        paint_status_pill(
            ui,
            "GRAB",
            palette().accent_tint,
            palette().accent_primary,
            true,
            grab_tooltip,
        );
    }
    let compositor = input_status.compositor_name.trim();
    if !compositor.is_empty() {
        let short_name = truncate_display_text(compositor, MAX_COMPOSITOR_CHARS);
        let compositor_tooltip = format!("Compositor watcher: {compositor}");
        paint_status_pill(
            ui,
            &short_name,
            palette().surface_elevated,
            palette().text_muted,
            false,
            &compositor_tooltip,
        );
    }
}

fn render_ready_pill(ui: &mut Ui, label: &str, is_ready: bool, tooltip: &str) {
    let (fill, ink) = if is_ready {
        (palette().status_running_tint, palette().status_running_ink)
    } else {
        (palette().status_danger_tint, palette().status_danger_ink)
    };
    paint_status_pill(ui, label, fill, ink, true, tooltip);
}

fn paint_status_pill(
    ui: &mut Ui,
    label_text: &str,
    fill: Color32,
    ink: Color32,
    has_dot: bool,
    tooltip: &str,
) {
    let font = FontId::new(FONT_SIZE_SMALL_PX - 0.5, font_family_semibold());
    let galley = ui
        .painter()
        .layout_no_wrap(label_text.to_string(), font, ink);
    let dot_span_px = if has_dot { 11.0 } else { 0.0 };
    let size = vec2(14.0 + dot_span_px + galley.size().x, BADGE_HEIGHT_PX);
    let (pill_rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let border = if has_dot {
        ink
    } else {
        palette().border_subtle
    };
    let radius = CornerRadius::same(CORNER_RADIUS_PILL_PX);
    let painter = ui.painter();
    painter.rect(
        pill_rect,
        radius,
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );

    let mut content_x_px = pill_rect.min.x + 7.0;
    let center_y_px = pill_rect.center().y;
    if has_dot {
        painter.circle_filled(pos2(content_x_px + 3.0, center_y_px), 3.0, ink);
        content_x_px += dot_span_px;
    }
    painter.galley(
        pos2(content_x_px, center_y_px - galley.size().y * 0.5),
        galley,
        ink,
    );
    response.on_hover_text(tooltip);
}

pub(super) fn compute_delay_sample_stats(samples_ms: &[u64]) -> Option<(usize, f64, u64, u64)> {
    if samples_ms.is_empty() {
        return None;
    }
    let sample_count = samples_ms.len();
    let sum_ms: u128 = samples_ms
        .iter()
        .map(|sample_ms| u128::from(*sample_ms))
        .sum();
    let average_ms = (sum_ms as f64) / (sample_count as f64);
    let min_ms = samples_ms.iter().copied().min().unwrap_or(0);
    let max_ms = samples_ms.iter().copied().max().unwrap_or(0);
    Some((sample_count, average_ms, min_ms, max_ms))
}

pub(super) fn format_delay_stats_tooltip(samples_ms: &[u64]) -> Option<String> {
    let (count, average_ms, min_ms, max_ms) = compute_delay_sample_stats(samples_ms)?;
    Some(format!(
        "Recent Samples: {count}\nAverage Delay: {average_ms:.1} ms\nObserved Range: {min_ms} .. {max_ms} ms"
    ))
}

pub(super) fn render_small_button(
    ui: &mut Ui,
    label: &str,
    is_enabled: bool,
    fill: Color32,
    ink: Color32,
) -> egui::Response {
    let text = RichText::new(label)
        .size(FONT_SIZE_SMALL_PX - 0.5)
        .color(ink);
    ui.add_enabled(
        is_enabled,
        Button::new(text)
            .fill(fill)
            .stroke(Stroke::new(1.0, palette().border_subtle)),
    )
}

fn render_log_viewer(
    ui: &mut Ui,
    telemetry_logs: &[TelemetryLogEntry],
    histogram_cache: &mut GaussianHistogramCache,
    body_height_px: f32,
) {
    let visible_entries: Vec<&TelemetryLogEntry> = telemetry_logs
        .iter()
        .filter(|entry| histogram_cache.is_log_visible(entry))
        .collect();
    let visible_count = visible_entries.len();

    ui.horizontal(|ui| {
        allocate_and_paint_glyph(
            ui,
            DRAWER_HEADER_GLYPH_SIZE_PX,
            GlyphKind::Sliders,
            palette().text_muted,
        );
        ui.label(rich_semibold(
            "Runtime & Compiler Logs",
            FONT_SIZE_SMALL_PX,
            palette().text_primary,
        ));
        ui.label(rich_mono(
            format!("({visible_count})"),
            FONT_SIZE_SMALL_PX,
            palette().text_muted,
        ));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let clear_ink = if visible_count > 0 {
                palette().text_primary
            } else {
                palette().text_muted
            };
            let clear = render_small_button(
                ui,
                "Clear",
                visible_count > 0,
                Color32::TRANSPARENT,
                clear_ink,
            );
            if clear
                .on_hover_text("Hide current runtime logs until newer events arrive")
                .clicked()
            {
                histogram_cache.clear_logs_up_to(telemetry_logs);
            }
            if histogram_cache.is_histogram_hidden {
                let show = render_small_button(
                    ui,
                    "Show Histogram",
                    true,
                    palette().surface_elevated,
                    palette().text_primary,
                );
                if show.clicked() {
                    histogram_cache.is_histogram_hidden = false;
                }
            }
        });
    });
    ui.add_space(4.0);

    let log_frame_response = Frame::NONE
        .fill(palette().surface_code)
        .stroke(Stroke::new(1.0, palette().border_subtle))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("telemetry_logs_scroll")
                .max_height((body_height_px - LOGS_HEADER_HEIGHT_PX).max(60.0))
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if visible_entries.is_empty() {
                        let empty = if telemetry_logs.is_empty() {
                            "No runtime events recorded yet."
                        } else {
                            "Logs cleared. Newer runtime events will appear here."
                        };
                        ui.label(rich_mono(empty, FONT_SIZE_SMALL_PX, palette().text_muted));
                        return;
                    }
                    for entry in visible_entries {
                        render_single_log_row(ui, entry);
                    }
                });
        });
    paint_card_top_highlight(ui.painter(), log_frame_response.response.rect);
}

fn render_single_log_row(ui: &mut Ui, entry: &TelemetryLogEntry) {
    let (level_tag, level_color) = match entry.level {
        TelemetryLevel::Info => ("INFO", palette().status_info_ink),
        TelemetryLevel::Warning => ("WARN", palette().accent_primary),
        TelemetryLevel::Error => ("ERR ", palette().status_danger_ink),
        TelemetryLevel::Action => ("ACT ", palette().status_running_ink),
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let sequence_text = format!("#{:04}", entry.sequence_number);
        ui.label(rich_mono(
            sequence_text,
            FONT_SIZE_SMALL_PX,
            palette().text_muted,
        ));
        ui.label(rich_mono_bold(level_tag, FONT_SIZE_SMALL_PX, level_color));
        ui.label(rich_mono(
            &entry.message,
            FONT_SIZE_SMALL_PX,
            palette().text_primary,
        ));
    });
}

fn non_empty_or<'text>(raw_text: &'text str, fallback: &'text str) -> &'text str {
    if raw_text.trim().is_empty() {
        fallback
    } else {
        raw_text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_last_delay_prefers_selected_script_and_falls_back_only_when_unselected() {
        let mut snapshot = CoordinatorSnapshot::default();
        snapshot.recent_delay_samples_ms.push(64);
        let idle_status = ScriptRuntimeStatus::disabled("script-off");

        assert_eq!(
            resolve_header_last_delay_ms(true, Some(&idle_status), &snapshot),
            None
        );
        assert_eq!(resolve_header_last_delay_ms(true, None, &snapshot), None);
        assert_eq!(
            resolve_header_last_delay_ms(false, None, &snapshot),
            Some(64)
        );

        let mut active_status = ScriptRuntimeStatus::disabled("script-on");
        active_status.last_sampled_delay_ms = Some(52);
        assert_eq!(
            resolve_header_last_delay_ms(true, Some(&active_status), &snapshot),
            Some(52)
        );
    }
}
