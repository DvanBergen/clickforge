//! U1 theme toggle pill: Roast Mocha (coffee cup) / Meadow Grove (leaf) with a sliding knob.

use egui::{
    CornerRadius, CursorIcon, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

use crate::models::AppTheme;
use crate::ui::glyphs::{GlyphKind, default_stroke_width_px, paint_glyph};
use crate::ui::theme::{active_theme, palette};

use super::SidebarAction;

const TRACK_WIDTH_PX: f32 = 56.0;
const TRACK_HEIGHT_PX: f32 = 24.0;
const TRACK_CORNER_RADIUS_PX: u8 = 12;
const KNOB_WIDTH_PX: f32 = 26.0;
const KNOB_HEIGHT_PX: f32 = 20.0;
const KNOB_CORNER_RADIUS_PX: u8 = 10;
const KNOB_INSET_PX: f32 = 2.0;
const KNOB_SLIDE_SECONDS: f32 = 0.16;
const GLYPH_SIZE_PX: f32 = 14.0;
const STROKE_WIDTH_PX: f32 = 1.0;

/// Renders the theme toggle pill and emits `SidebarAction::SetTheme` when clicked.
pub(super) fn render_theme_toggle_pill(ui: &mut Ui, emitted_actions: &mut Vec<SidebarAction>) {
    let current_theme = active_theme();
    let next_theme = current_theme.toggled();
    let (track_rect, response) =
        ui.allocate_exact_size(vec2(TRACK_WIDTH_PX, TRACK_HEIGHT_PX), Sense::click());
    let is_dark = current_theme.is_dark();
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, is_dark, "Dark theme"));
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    paint_toggle_track(ui, track_rect, current_theme, response.hovered());

    let tooltip = format!(
        "Theme: {}. Click for {} (Ctrl+Shift+T)",
        current_theme.display_label(),
        next_theme.display_label()
    );
    if response.on_hover_text(tooltip).clicked() {
        emitted_actions.push(SidebarAction::SetTheme(next_theme));
    }
}

fn paint_toggle_track(ui: &Ui, track_rect: Rect, current_theme: AppTheme, is_hovered: bool) {
    let theme_palette = palette();
    let painter = ui.painter();
    let track_border = if is_hovered {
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

    let knob_target_progress = if current_theme.is_dark() { 0.0 } else { 1.0 };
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

    let slot_width_px = TRACK_WIDTH_PX * 0.5;
    let cup_center = pos2(
        track_rect.left() + slot_width_px * 0.5,
        track_rect.center().y,
    );
    let leaf_center = pos2(
        track_rect.right() - slot_width_px * 0.5,
        track_rect.center().y,
    );
    let glyph_size = vec2(GLYPH_SIZE_PX, GLYPH_SIZE_PX);
    let (cup_color, leaf_color) = if current_theme.is_dark() {
        (theme_palette.accent_primary, theme_palette.text_muted)
    } else {
        (theme_palette.text_muted, theme_palette.accent_primary)
    };
    let glyph_stroke_px = default_stroke_width_px(GLYPH_SIZE_PX);
    paint_glyph(
        painter,
        Rect::from_center_size(cup_center, glyph_size),
        GlyphKind::CoffeeCup,
        cup_color,
        glyph_stroke_px,
    );
    paint_glyph(
        painter,
        Rect::from_center_size(leaf_center, glyph_size),
        GlyphKind::BotanicalLeaf,
        leaf_color,
        glyph_stroke_px,
    );
}
