//! Collapsible rhythm preview strip: a painted 2.0 s beat lane driven by the dry-run simulator.
//!
//! Nothing here emits input. The strip only reads the script, simulates on a virtual clock,
//! and paints marks plus a sweeping playhead.

use std::sync::Arc;
use std::time::Duration;

use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Label, Layout, Margin, Painter,
    Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};

use super::rhythm_simulator::{
    BeatCategory, RhythmSimulationTimeline, SIMULATION_WINDOW_MS, SimulatedBeatEvent,
    compute_program_signature_with_recordings, simulate_rhythm_with_recordings,
};
use crate::models::{BlockCategory, CustomBlockDefinition, RecordedClip, VisualProgram};
use crate::ui::theme::{
    CORNER_RADIUS_SM_PX, CardTone, FONT_SIZE_SMALL_PX, build_card_frame, paint_card_top_highlight,
    palette, rich_mono, rich_semibold, with_alpha,
};

const DEFAULT_SIMULATION_SEED: u64 = 0x0043_4C49_434B;
const SEED_STEP_MULTIPLIER: u64 = 6_364_136_223_846_793_005;
const SEED_STEP_INCREMENT: u64 = 1_442_695_040_888_963_407;
const LANE_HEIGHT_PX: f32 = 44.0;
const LANE_PADDING_X_PX: f32 = 10.0;
const LANE_PADDING_Y_PX: f32 = 6.0;
const ICON_BUTTON_SIZE_PX: f32 = 20.0;
const ICON_GLYPH_HALF_SIZE_PX: f32 = 5.0;
const PLAYBACK_REPAINT_INTERVAL_MS: u64 = 33;
const FLASH_DURATION_MS: f64 = 180.0;
const FLASH_RADIUS_BOOST: f32 = 0.5;
const PLAYING_REST_OPACITY: f32 = 0.55;
const PAUSED_OPACITY: f32 = 0.9;
const PLAYHEAD_WIDTH_PX: f32 = 1.5;
const TICK_COUNT: u32 = 3;
const CLICK_RADIUS_PX: f32 = 4.0;
const TYPED_DOT_RADIUS_PX: f32 = 2.0;
const KEY_SQUARE_SIZE_PX: f32 = 7.0;
const MOVE_DIAMOND_HALF_SIZE_PX: f32 = 4.5;
const SCROLL_BAR_SIZE_PX: egui::Vec2 = vec2(2.5, 9.0);
const HOLD_BAR_HEIGHT_PX: f32 = 6.0;
const HOLD_BAR_MIN_WIDTH_PX: f32 = 3.0;
const BEAT_HOVER_RADIUS_PX: f32 = 7.0;
const EMPTY_LANE_MESSAGE: &str = "Add an action block to preview its rhythm.";

#[derive(Clone, Copy)]
struct PreviewControls {
    is_open: bool,
    is_playing: bool,
    seed: u64,
    playback_origin_seconds: f64,
}

struct CachedTimeline {
    signature: u64,
    seed: u64,
    timeline: RhythmSimulationTimeline,
}

/// Renders the rhythm strip for one script. Expanded state and seed live in egui temp memory.
pub(super) fn render_rhythm_preview(
    ui: &mut Ui,
    script_id: &str,
    program: &VisualProgram,
    custom_blocks: &[CustomBlockDefinition],
    recordings: &[RecordedClip],
) {
    let controls_id = Id::unique(("rhythm_preview_controls", script_id));
    let cache_id = Id::unique(("rhythm_preview_timeline", script_id));
    let mut controls = ui
        .data(|data| data.get_temp::<PreviewControls>(controls_id))
        .unwrap_or(PreviewControls {
            is_open: true,
            is_playing: true,
            seed: DEFAULT_SIMULATION_SEED,
            playback_origin_seconds: 0.0,
        });
    let cached = load_cached_timeline(
        ui,
        cache_id,
        controls.seed,
        program,
        custom_blocks,
        recordings,
    );
    let timeline = &cached.timeline;

    let card = build_card_frame(CardTone::Resting)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            render_header_row(ui, &mut controls, timeline);
            if controls.is_open {
                ui.add_space(4.0);
                render_beat_lane(ui, &controls, timeline);
            }
        });
    paint_card_top_highlight(ui.painter(), card.response.rect);

    let should_animate =
        controls.is_open && controls.is_playing && ui.ctx().input(|input| input.focused);
    if should_animate {
        let repaint_delay = Duration::from_millis(PLAYBACK_REPAINT_INTERVAL_MS);
        ui.ctx().request_repaint_after(repaint_delay);
    }
    ui.data_mut(|data| data.insert_temp(controls_id, controls));
}

fn load_cached_timeline(
    ui: &Ui,
    cache_id: Id,
    seed: u64,
    program: &VisualProgram,
    custom_blocks: &[CustomBlockDefinition],
    recordings: &[RecordedClip],
) -> Arc<CachedTimeline> {
    let signature = compute_program_signature_with_recordings(program, custom_blocks, recordings);
    let existing_entry = ui.data(|data| data.get_temp::<Arc<CachedTimeline>>(cache_id));
    if let Some(entry) =
        existing_entry.filter(|entry| entry.signature == signature && entry.seed == seed)
    {
        return entry;
    }
    let fresh_entry = Arc::new(CachedTimeline {
        signature,
        seed,
        timeline: simulate_rhythm_with_recordings(program, custom_blocks, recordings, seed),
    });
    ui.data_mut(|data| data.insert_temp(cache_id, Arc::clone(&fresh_entry)));
    fresh_entry
}

fn render_header_row(
    ui: &mut Ui,
    controls: &mut PreviewControls,
    timeline: &RhythmSimulationTimeline,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let collapse_tooltip = if controls.is_open {
            "Collapse rhythm preview"
        } else {
            "Expand rhythm preview"
        };
        let is_open = controls.is_open;
        let collapse_response = paint_icon_button(ui, collapse_tooltip, |painter, rect, color| {
            paint_chevron(painter, rect, color, is_open);
        });
        if collapse_response.clicked() {
            controls.is_open = !controls.is_open;
        }
        ui.label(rich_semibold(
            "Rhythm",
            FONT_SIZE_SMALL_PX,
            palette().text_primary,
        ));
        if controls.is_open {
            render_playback_controls(ui, controls);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let summary_text = timeline.summary_line();
            ui.add(
                Label::new(rich_mono(
                    &summary_text,
                    FONT_SIZE_SMALL_PX,
                    palette().text_muted,
                ))
                .truncate(),
            )
            .on_hover_text(&summary_text);
        });
    });
}

fn render_playback_controls(ui: &mut Ui, controls: &mut PreviewControls) {
    let is_playing = controls.is_playing;
    let toggle_tooltip = if is_playing { "Pause" } else { "Play" };
    let toggle_response = paint_icon_button(ui, toggle_tooltip, |painter, rect, color| {
        if is_playing {
            paint_pause_bars(painter, rect, color);
        } else {
            paint_play_triangle(painter, rect, color);
        }
    });
    if toggle_response.clicked() {
        controls.is_playing = !controls.is_playing;
        controls.playback_origin_seconds = ui.ctx().input(|input| input.time);
    }
    let reseed_response = ui
        .small_button(rich_semibold(
            "Reseed",
            FONT_SIZE_SMALL_PX,
            palette().text_primary,
        ))
        .on_hover_text(
            "Roll a new random sample of the timing jitter. Nothing is sent to your devices.",
        );
    if reseed_response.clicked() {
        controls.seed = controls
            .seed
            .wrapping_mul(SEED_STEP_MULTIPLIER)
            .wrapping_add(SEED_STEP_INCREMENT);
    }
}

fn render_beat_lane(ui: &mut Ui, controls: &PreviewControls, timeline: &RhythmSimulationTimeline) {
    let lane_size = vec2(ui.available_width(), LANE_HEIGHT_PX);
    let (lane_rect, lane_response) = ui.allocate_exact_size(lane_size, Sense::hover());
    let painter = ui.painter_at(lane_rect);
    painter.rect(
        lane_rect,
        CornerRadius::same(CORNER_RADIUS_SM_PX),
        palette().bg_canvas,
        Stroke::new(1.0, palette().border_subtle),
        StrokeKind::Inside,
    );
    if timeline.beats.is_empty() {
        painter.text(
            lane_rect.center(),
            Align2::CENTER_CENTER,
            EMPTY_LANE_MESSAGE,
            FontId::proportional(FONT_SIZE_SMALL_PX),
            palette().text_muted,
        );
        return;
    }
    let inner_rect = lane_rect.shrink2(vec2(LANE_PADDING_X_PX, LANE_PADDING_Y_PX));
    paint_time_ticks(&painter, inner_rect);
    let playhead_ms = resolve_playhead_ms(ui, controls);
    for beat in &timeline.beats {
        paint_beat(&painter, inner_rect, beat, playhead_ms, controls.is_playing);
    }
    if let Some(playhead_ms) = playhead_ms {
        let playhead_x_px = time_to_x_px(inner_rect, playhead_ms);
        painter.line_segment(
            [
                pos2(playhead_x_px, lane_rect.top() + 2.0),
                pos2(playhead_x_px, lane_rect.bottom() - 2.0),
            ],
            Stroke::new(PLAYHEAD_WIDTH_PX, palette().accent_primary),
        );
    }
    show_hovered_beat_tooltip(&lane_response, inner_rect, timeline);
}

fn resolve_playhead_ms(ui: &Ui, controls: &PreviewControls) -> Option<f64> {
    if !controls.is_playing {
        return None;
    }
    let elapsed_seconds = ui.ctx().input(|input| input.time) - controls.playback_origin_seconds;
    Some((elapsed_seconds * 1_000.0).rem_euclid(SIMULATION_WINDOW_MS))
}

fn time_to_x_px(inner_rect: Rect, timestamp_ms: f64) -> f32 {
    let window_fraction = (timestamp_ms / SIMULATION_WINDOW_MS).clamp(0.0, 1.0) as f32;
    inner_rect.left() + window_fraction * inner_rect.width()
}

fn paint_time_ticks(painter: &Painter, inner_rect: Rect) {
    let tick_color = with_alpha(palette().border_subtle, 200);
    for tick_index in 1..=TICK_COUNT {
        let tick_ms = SIMULATION_WINDOW_MS * f64::from(tick_index) / f64::from(TICK_COUNT + 1);
        let tick_x_px = time_to_x_px(inner_rect, tick_ms);
        painter.line_segment(
            [
                pos2(tick_x_px, inner_rect.top()),
                pos2(tick_x_px, inner_rect.bottom()),
            ],
            Stroke::new(1.0, tick_color),
        );
    }
}

fn paint_beat(
    painter: &Painter,
    inner_rect: Rect,
    beat: &SimulatedBeatEvent,
    playhead_ms: Option<f64>,
    is_playing: bool,
) {
    let (opacity, scale) = resolve_beat_emphasis(beat.timestamp_ms, playhead_ms, is_playing);
    let mark_color = with_alpha(
        palette().block(BlockCategory::Action).border,
        (opacity * 255.0) as u8,
    );
    let center = pos2(
        time_to_x_px(inner_rect, beat.timestamp_ms),
        inner_rect.center().y,
    );
    match beat.category {
        BeatCategory::MouseClick => {
            painter.circle_filled(center, CLICK_RADIUS_PX * scale, mark_color);
        }
        BeatCategory::TypeText => {
            painter.circle_filled(center, TYPED_DOT_RADIUS_PX * scale, mark_color);
        }
        BeatCategory::KeyAction => {
            let square = Rect::from_center_size(
                center,
                vec2(KEY_SQUARE_SIZE_PX, KEY_SQUARE_SIZE_PX) * scale,
            );
            painter.rect_filled(square, CornerRadius::same(2), mark_color);
        }
        BeatCategory::MouseMove => paint_diamond(painter, center, scale, mark_color),
        BeatCategory::MouseScroll => {
            let bar = Rect::from_center_size(center, SCROLL_BAR_SIZE_PX * scale);
            painter.rect_filled(bar, CornerRadius::same(1), mark_color);
        }
        BeatCategory::MouseHold => {
            let hold_width_px =
                (beat.duration_ms / SIMULATION_WINDOW_MS) as f32 * inner_rect.width();
            let bar_size = vec2(hold_width_px.max(HOLD_BAR_MIN_WIDTH_PX), HOLD_BAR_HEIGHT_PX);
            let bar = Rect::from_min_size(
                pos2(center.x, center.y - HOLD_BAR_HEIGHT_PX / 2.0),
                bar_size,
            );
            painter.rect_filled(bar, CornerRadius::same(3), mark_color);
        }
    }
}

/// Returns `(opacity, radius_scale)`: a mark flashes as the playhead crosses it.
fn resolve_beat_emphasis(
    timestamp_ms: f64,
    playhead_ms: Option<f64>,
    is_playing: bool,
) -> (f32, f32) {
    if !is_playing {
        return (PAUSED_OPACITY, 1.0);
    }
    let Some(playhead_ms) = playhead_ms else {
        return (PLAYING_REST_OPACITY, 1.0);
    };
    let ms_since_crossing = (playhead_ms - timestamp_ms).rem_euclid(SIMULATION_WINDOW_MS);
    if ms_since_crossing >= FLASH_DURATION_MS {
        return (PLAYING_REST_OPACITY, 1.0);
    }
    let flash_strength = (1.0 - ms_since_crossing / FLASH_DURATION_MS) as f32;
    let opacity = PLAYING_REST_OPACITY + (1.0 - PLAYING_REST_OPACITY) * flash_strength;
    (opacity, 1.0 + FLASH_RADIUS_BOOST * flash_strength)
}

fn paint_diamond(painter: &Painter, center: Pos2, scale: f32, color: Color32) {
    let half_size_px = MOVE_DIAMOND_HALF_SIZE_PX * scale;
    let corners = vec![
        pos2(center.x, center.y - half_size_px),
        pos2(center.x + half_size_px, center.y),
        pos2(center.x, center.y + half_size_px),
        pos2(center.x - half_size_px, center.y),
    ];
    painter.add(Shape::convex_polygon(corners, color, Stroke::NONE));
}

fn show_hovered_beat_tooltip(
    lane_response: &Response,
    inner_rect: Rect,
    timeline: &RhythmSimulationTimeline,
) {
    let Some(pointer) = lane_response.hover_pos() else {
        return;
    };
    let nearest_beat = timeline
        .beats
        .iter()
        .map(|beat| {
            let horizontal_distance_px =
                (time_to_x_px(inner_rect, beat.timestamp_ms) - pointer.x).abs();
            (beat, horizontal_distance_px)
        })
        .filter(|(_, horizontal_distance_px)| *horizontal_distance_px <= BEAT_HOVER_RADIUS_PX)
        .min_by(|(_, left_distance_px), (_, right_distance_px)| {
            left_distance_px.total_cmp(right_distance_px)
        });
    let Some((beat, _)) = nearest_beat else {
        return;
    };
    lane_response
        .clone()
        .on_hover_text(format!("{} at {:.0} ms", beat.label, beat.timestamp_ms));
}

fn paint_icon_button(
    ui: &mut Ui,
    tooltip: &str,
    paint_glyph: impl FnOnce(&Painter, Rect, Color32),
) -> Response {
    let (button_rect, response) = ui.allocate_exact_size(
        vec2(ICON_BUTTON_SIZE_PX, ICON_BUTTON_SIZE_PX),
        Sense::click(),
    );
    let glyph_color = if response.hovered() {
        palette().text_primary
    } else {
        palette().text_muted
    };
    if response.hovered() {
        ui.painter().rect_filled(
            button_rect,
            CornerRadius::same(CORNER_RADIUS_SM_PX),
            palette().surface_hover,
        );
    }
    paint_glyph(ui.painter(), button_rect, glyph_color);
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

fn paint_chevron(painter: &Painter, rect: Rect, color: Color32, is_pointing_down: bool) {
    let center = rect.center();
    let half_size_px = ICON_GLYPH_HALF_SIZE_PX;
    let corners = if is_pointing_down {
        vec![
            pos2(center.x - half_size_px, center.y - half_size_px / 2.0),
            pos2(center.x + half_size_px, center.y - half_size_px / 2.0),
            pos2(center.x, center.y + half_size_px / 2.0 + 1.0),
        ]
    } else {
        vec![
            pos2(center.x - half_size_px / 2.0, center.y - half_size_px),
            pos2(center.x - half_size_px / 2.0, center.y + half_size_px),
            pos2(center.x + half_size_px / 2.0 + 1.0, center.y),
        ]
    };
    painter.add(Shape::convex_polygon(corners, color, Stroke::NONE));
}

fn paint_play_triangle(painter: &Painter, rect: Rect, color: Color32) {
    let center = rect.center();
    let half_size_px = ICON_GLYPH_HALF_SIZE_PX;
    let corners = vec![
        pos2(center.x - half_size_px / 2.0, center.y - half_size_px),
        pos2(center.x - half_size_px / 2.0, center.y + half_size_px),
        pos2(center.x + half_size_px, center.y),
    ];
    painter.add(Shape::convex_polygon(corners, color, Stroke::NONE));
}

fn paint_pause_bars(painter: &Painter, rect: Rect, color: Color32) {
    let center = rect.center();
    let bar_size = vec2(2.5, ICON_GLYPH_HALF_SIZE_PX * 2.0);
    for horizontal_offset_px in [-2.5_f32, 2.5] {
        let bar = Rect::from_center_size(pos2(center.x + horizontal_offset_px, center.y), bar_size);
        painter.rect_filled(bar, CornerRadius::same(1), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_marks_use_steady_opacity() {
        let (opacity, scale) = resolve_beat_emphasis(100.0, None, false);
        assert!((opacity - PAUSED_OPACITY).abs() < f32::EPSILON);
        assert!((scale - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn mark_flashes_at_crossing_and_settles_after_flash_window() {
        let (flash_opacity, flash_scale) = resolve_beat_emphasis(100.0, Some(100.0), true);
        assert!((flash_opacity - 1.0).abs() < 1e-6);
        assert!((flash_scale - (1.0 + FLASH_RADIUS_BOOST)).abs() < 1e-6);
        let (rest_opacity, rest_scale) =
            resolve_beat_emphasis(100.0, Some(100.0 + FLASH_DURATION_MS), true);
        assert!((rest_opacity - PLAYING_REST_OPACITY).abs() < f32::EPSILON);
        assert!((rest_scale - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn flash_wraps_around_the_window_end() {
        let (opacity, _) = resolve_beat_emphasis(1_950.0, Some(20.0), true);
        assert!(opacity > PLAYING_REST_OPACITY);
    }
}
