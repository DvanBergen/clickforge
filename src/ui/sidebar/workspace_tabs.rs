//! Active / Editor workspace tab switcher with an animated sliding selection knob.

use egui::{
    CornerRadius, CursorIcon, FontId, Frame, Margin, Rect, Shape, Stroke, StrokeKind, Ui, pos2,
    vec2,
};

use crate::models::{CoordinatorSnapshot, ScriptDocument, ScriptExecutionPhase};
use crate::ui::app::WorkbenchTab;
use crate::ui::theme::{
    CORNER_RADIUS_PILL_PX, CORNER_RADIUS_SM_PX, font_family_mono_bold, font_family_semibold,
    palette,
};

use super::{
    BadgeColors, SidebarAction, SidebarViewModel, badge_accent_colors, badge_danger_colors,
    badge_muted_colors, badge_running_colors,
};

const TAB_SEGMENT_HEIGHT_PX: f32 = 30.0;
const TAB_SEGMENT_GAP_PX: f32 = 3.0;
const TAB_TRACK_MARGIN_PX: i8 = 3;
const TAB_ACTIVE_WIDTH_RATIO: f32 = 0.60;
const TAB_ACTIVE_MIN_WIDTH_PX: f32 = 102.0;
const TAB_EDITOR_MIN_WIDTH_PX: f32 = 58.0;
const TAB_LABEL_FONT_SIZE_PX: f32 = 12.5;
const TAB_BADGE_FONT_SIZE_PX: f32 = 10.0;
const TAB_BADGE_HEIGHT_PX: f32 = 17.0;
const TAB_BADGE_PADDING_X_PX: f32 = 5.0;
const TAB_LABEL_TO_BADGE_GAP_PX: f32 = 5.0;
const TAB_CONTENT_MIN_INSET_PX: f32 = 6.0;
const TAB_INNER_RADIUS_PX: u8 = CORNER_RADIUS_PILL_PX.saturating_sub(3);
const TAB_KNOB_SLIDE_SECONDS: f32 = 0.16;
const STROKE_WIDTH_PX: f32 = 1.0;
const ACTIVE_TAB_TOOLTIP: &str = "Live Control Center showing running, armed, and waiting scripts";
const EDITOR_TAB_TOOLTIP: &str = "Edit Visual Blocks or Advanced Rust code for the selected script";

/// One segment of the tab track: its label, optional status badge, and selection state.
struct TabSegmentSpec<'label> {
    width_px: f32,
    label_text: &'label str,
    badge: Option<(&'label str, BadgeColors)>,
    is_selected: bool,
    tooltip: &'static str,
}

/// Renders the Active / Editor segmented switcher; the selection knob slides between segments.
pub(super) fn render_workspace_tab_switcher(
    ui: &mut Ui,
    view_model: &SidebarViewModel<'_>,
    emitted_actions: &mut Vec<SidebarAction>,
) {
    let (active_pill_text, active_pill_colors) =
        compute_active_tab_pill(view_model.scripts, view_model.snapshot);
    let is_active_selected = view_model.active_tab == WorkbenchTab::Active;

    Frame::NONE
        .fill(palette().bg_canvas)
        .stroke(Stroke::new(STROKE_WIDTH_PX, palette().border_subtle))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
        .inner_margin(Margin::same(TAB_TRACK_MARGIN_PX))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let inner_width_px = ui.available_width();
            let active_width_px = ((inner_width_px - TAB_SEGMENT_GAP_PX) * TAB_ACTIVE_WIDTH_RATIO)
                .max(TAB_ACTIVE_MIN_WIDTH_PX);
            let editor_width_px = (inner_width_px - TAB_SEGMENT_GAP_PX - active_width_px)
                .max(TAB_EDITOR_MIN_WIDTH_PX);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = TAB_SEGMENT_GAP_PX;
                let knob_slot = ui.painter().add(Shape::Noop);
                let active_response = render_tab_segment(
                    ui,
                    &TabSegmentSpec {
                        width_px: active_width_px,
                        label_text: "Active",
                        badge: Some((&active_pill_text, active_pill_colors)),
                        is_selected: is_active_selected,
                        tooltip: ACTIVE_TAB_TOOLTIP,
                    },
                );
                let editor_response = render_tab_segment(
                    ui,
                    &TabSegmentSpec {
                        width_px: editor_width_px,
                        label_text: "Editor",
                        badge: None,
                        is_selected: !is_active_selected,
                        tooltip: EDITOR_TAB_TOOLTIP,
                    },
                );
                let knob_shape = build_sliding_knob_shape(
                    ui,
                    active_response.rect,
                    editor_response.rect,
                    is_active_selected,
                );
                ui.painter().set(knob_slot, knob_shape);

                if active_response.clicked() && !is_active_selected {
                    emitted_actions.push(SidebarAction::SelectTab(WorkbenchTab::Active));
                }
                if editor_response.clicked() && is_active_selected {
                    emitted_actions.push(SidebarAction::SelectTab(WorkbenchTab::Editor));
                }
            });
        });
}

/// Interpolates the knob between the two segment rects with a 160 ms ease.
fn build_sliding_knob_shape(
    ui: &Ui,
    active_rect: Rect,
    editor_rect: Rect,
    is_active_selected: bool,
) -> Shape {
    let target_progress = if is_active_selected { 0.0 } else { 1.0 };
    let slide_progress = ui.ctx().animate_value_with_time(
        egui::Id::unique("clickforge_workspace_tab_knob"),
        target_progress,
        TAB_KNOB_SLIDE_SECONDS,
    );
    let knob_left_px = egui::lerp(active_rect.left()..=editor_rect.left(), slide_progress);
    let knob_right_px = egui::lerp(active_rect.right()..=editor_rect.right(), slide_progress);
    let knob_rect = Rect::from_x_y_ranges(knob_left_px..=knob_right_px, active_rect.y_range());
    Shape::Rect(egui::epaint::RectShape::new(
        knob_rect,
        CornerRadius::same(TAB_INNER_RADIUS_PX),
        palette().surface_hover,
        Stroke::new(STROKE_WIDTH_PX, palette().accent_primary),
        StrokeKind::Inside,
    ))
}

fn compute_active_tab_pill(
    scripts: &[ScriptDocument],
    snapshot: &CoordinatorSnapshot,
) -> (String, BadgeColors) {
    if snapshot.is_emergency_stopped {
        return ("STOPPED".to_string(), badge_danger_colors());
    }
    let enabled_count = scripts.iter().filter(|script| script.is_enabled).count();
    if enabled_count == 0 {
        return ("0".to_string(), badge_muted_colors());
    }
    let has_enabled_phase = |predicate: fn(ScriptExecutionPhase) -> bool| {
        scripts
            .iter()
            .filter(|script| script.is_enabled)
            .any(|script| {
                snapshot
                    .status_for_script(&script.id)
                    .is_some_and(|status| predicate(status.phase))
            })
    };
    if has_enabled_phase(|phase| {
        matches!(
            phase,
            ScriptExecutionPhase::Running | ScriptExecutionPhase::Armed
        )
    }) {
        return (format!("{enabled_count} ON"), badge_running_colors());
    }
    if has_enabled_phase(|phase| phase == ScriptExecutionPhase::Error) {
        return (format!("{enabled_count} ERR"), badge_danger_colors());
    }
    (format!("{enabled_count} ON"), badge_accent_colors())
}

fn render_tab_segment(ui: &mut Ui, segment: &TabSegmentSpec<'_>) -> egui::Response {
    let (segment_rect, response) = ui.allocate_exact_size(
        vec2(segment.width_px, TAB_SEGMENT_HEIGHT_PX),
        egui::Sense::click(),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let is_hovered_idle = response.hovered() && !segment.is_selected;
    let label_ink = if segment.is_selected || is_hovered_idle {
        palette().text_primary
    } else {
        palette().text_muted
    };

    let painter = ui.painter();
    if is_hovered_idle {
        painter.rect(
            segment_rect,
            CornerRadius::same(TAB_INNER_RADIUS_PX),
            palette().row_hover_fill,
            Stroke::new(STROKE_WIDTH_PX, palette().border_subtle),
            StrokeKind::Inside,
        );
    }

    let label_font = FontId::new(TAB_LABEL_FONT_SIZE_PX, font_family_semibold());
    let label_galley =
        painter.layout_no_wrap(segment.label_text.to_string(), label_font, label_ink);
    let center_y_px = segment_rect.center().y;

    let Some((badge_text, badge_colors)) = segment.badge else {
        let label_pos = pos2(
            segment_rect.center().x - label_galley.size().x * 0.5,
            center_y_px - label_galley.size().y * 0.5,
        );
        painter.galley(label_pos, label_galley, label_ink);
        return response.on_hover_text(segment.tooltip);
    };

    let (badge_fill, badge_ink, badge_border) = badge_colors;
    let badge_font = FontId::new(TAB_BADGE_FONT_SIZE_PX, font_family_mono_bold());
    let badge_galley = painter.layout_no_wrap(badge_text.to_string(), badge_font, badge_ink);
    let badge_width_px = badge_galley.size().x + TAB_BADGE_PADDING_X_PX * 2.0;
    let total_content_width_px = label_galley.size().x + TAB_LABEL_TO_BADGE_GAP_PX + badge_width_px;
    let content_start_x_px = (segment_rect.center().x - total_content_width_px * 0.5)
        .max(segment_rect.left() + TAB_CONTENT_MIN_INSET_PX);

    let label_pos = pos2(
        content_start_x_px,
        center_y_px - label_galley.size().y * 0.5,
    );
    let badge_left_x_px = content_start_x_px + label_galley.size().x + TAB_LABEL_TO_BADGE_GAP_PX;
    let badge_rect = Rect::from_min_size(
        pos2(badge_left_x_px, center_y_px - TAB_BADGE_HEIGHT_PX * 0.5),
        vec2(badge_width_px, TAB_BADGE_HEIGHT_PX),
    );
    let badge_text_pos = pos2(
        badge_rect.left() + TAB_BADGE_PADDING_X_PX,
        center_y_px - badge_galley.size().y * 0.5,
    );

    painter.galley(label_pos, label_galley, label_ink);
    painter.rect(
        badge_rect,
        CornerRadius::same(CORNER_RADIUS_SM_PX),
        badge_fill,
        Stroke::new(STROKE_WIDTH_PX, badge_border),
        StrokeKind::Inside,
    );
    painter.galley(badge_text_pos, badge_galley, badge_ink);
    response.on_hover_text(segment.tooltip)
}
