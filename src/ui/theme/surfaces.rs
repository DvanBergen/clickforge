//! Shared tactile surface helpers: cards, modals, primary buttons, and the live pulse.

use std::f64::consts::TAU;

use egui::{
    CornerRadius, Frame, Margin, Painter, Rect, Response, RichText, Shape, Stroke, Ui, Vec2, pos2,
};

use super::palette::palette;
use super::{
    CORNER_RADIUS_MD_PX, CORNER_RADIUS_SM_PX, FONT_SIZE_BODY_PX, build_styled_button, rich_semibold,
};

/// Full breathing cycle length of the live execution pulse.
pub const PULSE_PERIOD_MS: f64 = 1_400.0;

const MILLISECONDS_PER_SECOND: f64 = 1_000.0;
const CARD_MARGIN_X_PX: i8 = 14;
const CARD_MARGIN_Y_PX: i8 = 12;
const STROKE_WIDTH_PX: f32 = 1.0;
const PRIMARY_BUTTON_HOVER_EXPANSION_PX: f32 = 1.0;
const PRIMARY_BUTTON_LIFT_SHADOW_OFFSET_Y_PX: i8 = 3;
const PRIMARY_BUTTON_LIFT_ANIMATION_SECONDS: f32 = 0.12;

/// Visual emphasis level of a card surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardTone {
    /// Default card resting on a panel.
    Resting,
    /// Card the user has selected.
    Selected,
    /// Card that needs attention (running, error) without being selected.
    Prominent,
}

/// Returns a cosine-eased pulse factor from 0.0 to 1.0 for `time_seconds`.
pub fn breathing_pulse_factor(time_seconds: f64) -> f32 {
    let period_seconds = PULSE_PERIOD_MS / MILLISECONDS_PER_SECOND;
    let cycle_phase = (time_seconds / period_seconds).rem_euclid(1.0);
    (0.5 - 0.5 * (cycle_phase * TAU).cos()) as f32
}

/// Returns the pulse factor for the current frame, or a constant 1.0 when animations are off.
pub fn current_breathing_pulse_factor(egui_context: &egui::Context) -> f32 {
    let is_animation_disabled = egui_context.global_style().animation_time <= 0.0;
    if is_animation_disabled {
        return 1.0;
    }
    breathing_pulse_factor(egui_context.input(|input_state| input_state.time))
}

/// Builds a card frame with palette-driven fill, border, and drop shadow.
pub fn build_card_frame(tone: CardTone) -> Frame {
    let theme_palette = palette();
    let (fill_color, border_color) = match tone {
        CardTone::Resting => (theme_palette.surface_panel, theme_palette.border_subtle),
        CardTone::Selected => (theme_palette.surface_elevated, theme_palette.border_strong),
        CardTone::Prominent => (theme_palette.surface_panel, theme_palette.border_strong),
    };
    Frame::NONE
        .fill(fill_color)
        .stroke(Stroke::new(STROKE_WIDTH_PX, border_color))
        .shadow(theme_palette.card_shadow)
        .corner_radius(CornerRadius::same(CORNER_RADIUS_MD_PX))
        .inner_margin(Margin::symmetric(CARD_MARGIN_X_PX, CARD_MARGIN_Y_PX))
}

/// Paints a 1 px top-edge highlight inset by the card corner radius.
pub fn paint_card_top_highlight(painter: &Painter, card_rect: Rect) {
    let inset_px = f32::from(CORNER_RADIUS_MD_PX);
    let highlight_y_px = card_rect.top() + STROKE_WIDTH_PX;
    painter.line_segment(
        [
            pos2(card_rect.left() + inset_px, highlight_y_px),
            pos2(card_rect.right() - inset_px, highlight_y_px),
        ],
        Stroke::new(STROKE_WIDTH_PX, palette().card_top_highlight),
    );
}

/// Builds the shared modal frame: panel fill, strong border, window shadow, rounded corners.
pub fn build_modal_frame(inner_margin_px: i8) -> Frame {
    let theme_palette = palette();
    Frame::NONE
        .fill(theme_palette.surface_panel)
        .stroke(Stroke::new(STROKE_WIDTH_PX, theme_palette.border_strong))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_MD_PX))
        .shadow(theme_palette.window_shadow)
        .inner_margin(Margin::same(inner_margin_px))
}

/// Builds an `egui::Modal` with the shared frame and the theme backdrop tint.
pub fn build_themed_modal(modal_id: egui::Id, inner_margin_px: i8) -> egui::Modal {
    egui::Modal::new(modal_id)
        .frame(build_modal_frame(inner_margin_px))
        .backdrop_color(palette().modal_backdrop)
}

/// Adds a solid accent call-to-action button with real hover feedback and an animated
/// drop shadow that lifts the button off the surface while hovered.
pub fn add_primary_button(ui: &mut Ui, label: RichText, min_size_px: Vec2) -> Response {
    let theme_palette = palette();
    let shadow_slot = ui.painter().add(Shape::Noop);
    let response = ui
        .scope(|scoped_ui| {
            apply_primary_button_visuals(scoped_ui);
            scoped_ui.add(
                egui::Button::new(label)
                    .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
                    .min_size(min_size_px),
            )
        })
        .inner;
    let lift_factor = ui.ctx().animate_bool_with_time(
        response.id.with("primary_button_lift"),
        response.hovered() && response.enabled(),
        PRIMARY_BUTTON_LIFT_ANIMATION_SECONDS,
    );
    if lift_factor > 0.0 {
        let mut lift_shadow = theme_palette.popup_shadow;
        lift_shadow.color = lift_shadow.color.gamma_multiply(lift_factor);
        lift_shadow.offset[1] = PRIMARY_BUTTON_LIFT_SHADOW_OFFSET_Y_PX;
        let shadow_shape = lift_shadow.as_shape(response.rect, CORNER_RADIUS_SM_PX);
        ui.painter().set(shadow_slot, shadow_shape);
    }
    response
}

/// Adds a primary call-to-action: the lifting accent button when enabled, or a muted disabled
/// button (elevated surface, muted ink) when `is_enabled` is false.
pub fn add_primary_cta(
    ui: &mut Ui,
    label_text: &str,
    min_size_px: Vec2,
    is_enabled: bool,
) -> Response {
    let theme_palette = palette();
    if !is_enabled {
        let disabled_button = build_styled_button(
            rich_semibold(label_text, FONT_SIZE_BODY_PX, theme_palette.text_muted),
            theme_palette.surface_elevated,
            theme_palette.border_subtle,
            CORNER_RADIUS_SM_PX,
            min_size_px,
        );
        return ui.add_enabled(false, disabled_button);
    }
    add_primary_button(
        ui,
        rich_semibold(
            label_text,
            FONT_SIZE_BODY_PX,
            theme_palette.accent_ink_on_solid,
        ),
        min_size_px,
    )
}

fn apply_primary_button_visuals(scoped_ui: &mut Ui) {
    let theme_palette = palette();
    let accent_ink = Stroke::new(STROKE_WIDTH_PX, theme_palette.accent_ink_on_solid);
    let widget_visuals = &mut scoped_ui.visuals_mut().widgets;
    widget_visuals.inactive.weak_bg_fill = theme_palette.accent_primary;
    widget_visuals.inactive.bg_stroke = Stroke::new(STROKE_WIDTH_PX, theme_palette.accent_primary);
    widget_visuals.inactive.fg_stroke = accent_ink;
    widget_visuals.hovered.weak_bg_fill = theme_palette.accent_primary_hover;
    widget_visuals.hovered.bg_stroke =
        Stroke::new(STROKE_WIDTH_PX, theme_palette.accent_primary_hover);
    widget_visuals.hovered.fg_stroke = accent_ink;
    widget_visuals.hovered.expansion = PRIMARY_BUTTON_HOVER_EXPANSION_PX;
    widget_visuals.active.weak_bg_fill = theme_palette.accent_primary_hover;
    widget_visuals.active.bg_stroke = Stroke::new(STROKE_WIDTH_PX, theme_palette.accent_primary);
    widget_visuals.active.fg_stroke = accent_ink;
}
