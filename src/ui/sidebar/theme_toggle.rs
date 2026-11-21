//! Compact 3-theme tactile switcher pill: Roast Mocha, Meadow Grove, and Autumn Hearth.

use egui::{
    CornerRadius, CursorIcon, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

use crate::models::AppTheme;
use crate::ui::glyphs::{GlyphKind, default_stroke_width_px, paint_glyph};
use crate::ui::theme::{active_theme, palette};

use super::SidebarAction;

const TRACK_WIDTH_PX: f32 = 76.0;
const TRACK_HEIGHT_PX: f32 = 24.0;
const TRACK_CORNER_RADIUS_PX: u8 = 12;
const KNOB_WIDTH_PX: f32 = 24.0;
const KNOB_HEIGHT_PX: f32 = 20.0;
const KNOB_CORNER_RADIUS_PX: u8 = 10;
const KNOB_INSET_PX: f32 = 2.0;
const KNOB_SLIDE_SECONDS: f32 = 0.16;
const GLYPH_SIZE_PX: f32 = 13.0;
const STROKE_WIDTH_PX: f32 = 1.0;
const SEGMENT_COUNT: usize = 3;

struct ThemeSegmentSpec {
    theme: AppTheme,
    glyph_kind: GlyphKind,
    tooltip_label: &'static str,
    id_salt: &'static str,
}

const THEME_SEGMENTS: [ThemeSegmentSpec; SEGMENT_COUNT] = [
    ThemeSegmentSpec {
        theme: AppTheme::MochaDark,
        glyph_kind: GlyphKind::CoffeeCup,
        tooltip_label: "Roast Mocha (Dark)",
        id_salt: "clickforge_theme_seg_mocha",
    },
    ThemeSegmentSpec {
        theme: AppTheme::NatureLight,
        glyph_kind: GlyphKind::BotanicalLeaf,
        tooltip_label: "Meadow Grove (Nature Light)",
        id_salt: "clickforge_theme_seg_meadow",
    },
    ThemeSegmentSpec {
        theme: AppTheme::AutumnHearth,
        glyph_kind: GlyphKind::HearthFlame,
        tooltip_label: "Autumn Hearth (Terracotta Dark)",
        id_salt: "clickforge_theme_seg_hearth",
    },
];

/// Renders the 3-segment theme switcher pill and emits `SidebarAction::SetTheme` on click.
pub(super) fn render_theme_toggle_pill(ui: &mut Ui, emitted_actions: &mut Vec<SidebarAction>) {
    let current_theme = active_theme();
    let (_allocated_id, track_rect) = ui.allocate_space(vec2(TRACK_WIDTH_PX, TRACK_HEIGHT_PX));
    let segment_rects = compute_segment_hit_rects(track_rect);

    let mut hovered_flags = [false; SEGMENT_COUNT];
    let mut clicked_theme: Option<AppTheme> = None;

    for segment_index in 0..SEGMENT_COUNT {
        let segment = &THEME_SEGMENTS[segment_index];
        let segment_id = ui.scope_id().with(segment.id_salt);
        let response = ui.interact(segment_rects[segment_index], segment_id, Sense::click());
        let is_selected = segment.theme == current_theme;
        response.widget_info(|| {
            WidgetInfo::selected(Role::RadioButton, true, is_selected, segment.tooltip_label)
        });
        let is_hovered = response.hovered();
        hovered_flags[segment_index] = is_hovered;
        if is_hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let response = response.on_hover_text(segment.tooltip_label);
        if response.clicked() && !is_selected {
            clicked_theme = Some(segment.theme);
        }
    }

    let is_any_hovered = hovered_flags.iter().any(|&is_hovered| is_hovered);
    paint_theme_pill(ui, track_rect, current_theme, hovered_flags, is_any_hovered);

    if let Some(target_theme) = clicked_theme {
        emitted_actions.push(SidebarAction::SetTheme(target_theme));
    }
}

fn paint_theme_pill(
    ui: &Ui,
    track_rect: Rect,
    current_theme: AppTheme,
    hovered_flags: [bool; SEGMENT_COUNT],
    is_any_hovered: bool,
) {
    let theme_palette = palette();
    let painter = ui.painter();
    let track_border = if is_any_hovered {
        theme_palette.border_strong
    } else {
        theme_palette.border_subtle
    };
    painter.rect(
        track_rect,
        CornerRadius::same(TRACK_CORNER_RADIUS_PX),
        theme_palette.bg_canvas,
        Stroke::new(STROKE_WIDTH_PX, track_border),
        StrokeKind::Inside,
    );

    let knob_target_progress = theme_stop_progress(current_theme);
    let knob_progress = ui.ctx().animate_value_with_time(
        egui::Id::unique("clickforge_theme_toggle_knob"),
        knob_target_progress,
        KNOB_SLIDE_SECONDS,
    );
    let knob_travel_px = TRACK_WIDTH_PX - KNOB_WIDTH_PX - KNOB_INSET_PX * 2.0;
    let knob_left_px = track_rect.left() + KNOB_INSET_PX + knob_travel_px * knob_progress;
    let knob_rect = Rect::from_min_size(
        pos2(knob_left_px, track_rect.center().y - KNOB_HEIGHT_PX * 0.5),
        vec2(KNOB_WIDTH_PX, KNOB_HEIGHT_PX),
    );
    painter.rect(
        knob_rect,
        CornerRadius::same(KNOB_CORNER_RADIUS_PX),
        theme_palette.accent_tint,
        Stroke::new(STROKE_WIDTH_PX, theme_palette.accent_primary),
        StrokeKind::Inside,
    );

    let glyph_size = vec2(GLYPH_SIZE_PX, GLYPH_SIZE_PX);
    let glyph_stroke_px = default_stroke_width_px(GLYPH_SIZE_PX);
    for segment_index in 0..SEGMENT_COUNT {
        let segment = &THEME_SEGMENTS[segment_index];
        let glyph_center_x_px =
            track_rect.left() + KNOB_INSET_PX + KNOB_WIDTH_PX * (segment_index as f32 + 0.5);
        let glyph_center = pos2(glyph_center_x_px, track_rect.center().y);
        let glyph_color = if segment.theme == current_theme {
            theme_palette.accent_primary
        } else if hovered_flags[segment_index] {
            theme_palette.text_primary
        } else {
            theme_palette.text_muted
        };
        paint_glyph(
            painter,
            Rect::from_center_size(glyph_center, glyph_size),
            segment.glyph_kind,
            glyph_color,
            glyph_stroke_px,
        );
    }
}

fn theme_stop_progress(theme: AppTheme) -> f32 {
    match theme {
        AppTheme::MochaDark => 0.0,
        AppTheme::NatureLight => 0.5,
        AppTheme::AutumnHearth => 1.0,
    }
}

fn compute_segment_hit_rects(track_rect: Rect) -> [Rect; SEGMENT_COUNT] {
    let first_divider_x_px = track_rect.left() + KNOB_INSET_PX + KNOB_WIDTH_PX;
    let second_divider_x_px = first_divider_x_px + KNOB_WIDTH_PX;
    [
        Rect::from_min_max(
            track_rect.min,
            pos2(first_divider_x_px, track_rect.bottom()),
        ),
        Rect::from_min_max(
            pos2(first_divider_x_px, track_rect.top()),
            pos2(second_divider_x_px, track_rect.bottom()),
        ),
        Rect::from_min_max(pos2(second_divider_x_px, track_rect.top()), track_rect.max),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_segment_pill_geometry_tiles_track_without_gaps() {
        let track_rect =
            Rect::from_min_size(pos2(10.0, 20.0), vec2(TRACK_WIDTH_PX, TRACK_HEIGHT_PX));
        let hit_rects = compute_segment_hit_rects(track_rect);
        assert_eq!(hit_rects[0].left(), track_rect.left());
        assert_eq!(hit_rects[0].right(), hit_rects[1].left());
        assert_eq!(hit_rects[1].right(), hit_rects[2].left());
        assert_eq!(hit_rects[2].right(), track_rect.right());
        let total_width_px: f32 = hit_rects.iter().map(Rect::width).sum();
        assert!((total_width_px - TRACK_WIDTH_PX).abs() < f32::EPSILON);

        let knob_travel_px = TRACK_WIDTH_PX - KNOB_WIDTH_PX - KNOB_INSET_PX * 2.0;
        let expected_stops_px = [12.0_f32, 36.0_f32, 60.0_f32];
        for (stop_index, theme) in AppTheme::all_themes().into_iter().enumerate() {
            let knob_left_px =
                track_rect.left() + KNOB_INSET_PX + knob_travel_px * theme_stop_progress(theme);
            assert!((knob_left_px - expected_stops_px[stop_index]).abs() < f32::EPSILON);
        }
    }
}
