//! U3 Visual Script Recipe Strip and single-line glyph pill painters for Active Dashboard cards.
//!
//! Pills measure their single-line galley first and allocate an exact rect via `allocate_exact_size`
//! so `egui::Ui::horizontal_wrapped` wraps cleanly to the next row without crushing or clipping.

use egui::{Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::models::{CustomBlockDefinition, ScriptDocument};
use crate::ui::active_dashboard::recipe_builder::{
    RecipeLoopBehavior, RecipePill, build_script_recipe,
};
use crate::ui::glyphs::{GlyphKind, default_stroke_width_px, paint_glyph};
use crate::ui::theme::{
    CORNER_RADIUS_PILL_PX, CORNER_RADIUS_SM_PX, FONT_SIZE_SMALL_PX, block_visual_colors,
    custom_block_visual_colors, font_family_semibold, palette,
};

const RECIPE_PILL_GLYPH_SIZE_PX: f32 = 12.0;
const METADATA_PILL_GLYPH_SIZE_PX: f32 = 11.5;
const CHEVRON_GLYPH_SIZE_PX: f32 = 9.0;
const CHEVRON_RIGHT_GAP_PX: f32 = 4.0;
const CADENCE_GLYPH_SIZE_PX: f32 = 11.0;
const CADENCE_GLYPH_GAP_PX: f32 = 4.0;
const RECIPE_PILL_HEIGHT_PX: f32 = 22.0;
const METADATA_PILL_HEIGHT_PX: f32 = 21.0;
const RECIPE_PILL_PAD_X_PX: f32 = 7.0;
const METADATA_PILL_PAD_X_PX: f32 = 6.0;
const PILL_GLYPH_TEXT_GAP_PX: f32 = 4.0;
const STROKE_WIDTH_PX: f32 = 1.0;

struct SingleLinePillStyle {
    glyph: Option<(GlyphKind, f32, Color32)>,
    fill_color: Color32,
    text_color: Color32,
    border_color: Color32,
    corner_radius_px: u8,
    pad_x_px: f32,
    height_px: f32,
    has_leading_chevron: bool,
}

/// Renders the colored visual recipe flow strip (trigger -> steps -> cadence) for `script`.
pub(crate) fn render_script_recipe_strip(
    ui: &mut Ui,
    script: &ScriptDocument,
    custom_blocks: &[CustomBlockDefinition],
) {
    let summary = build_script_recipe(script, custom_blocks);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
        for (pill_index, pill) in summary.pills.iter().enumerate() {
            render_recipe_pill(ui, pill, pill_index > 0);
        }

        if summary.overflow_count > 0 {
            render_overflow_pill(ui, summary.overflow_count);
        }

        render_loop_behavior_caption(ui, summary.loop_behavior);
    });
}

/// Paints a single-line metadata pill with a leading vector glyph that wraps atomically.
pub(crate) fn paint_metadata_glyph_pill(
    ui: &mut Ui,
    glyph: GlyphKind,
    label_text: &str,
    fill_color: Color32,
    text_color: Color32,
    border_color: Color32,
) {
    paint_single_line_pill(
        ui,
        label_text,
        &SingleLinePillStyle {
            glyph: Some((glyph, METADATA_PILL_GLYPH_SIZE_PX, text_color)),
            fill_color,
            text_color,
            border_color,
            corner_radius_px: CORNER_RADIUS_SM_PX,
            pad_x_px: METADATA_PILL_PAD_X_PX,
            height_px: METADATA_PILL_HEIGHT_PX,
            has_leading_chevron: false,
        },
        "",
    );
}

fn render_recipe_pill(ui: &mut Ui, pill: &RecipePill, has_leading_chevron: bool) {
    let block_colors = match pill.custom_color {
        Some(custom_color) => custom_block_visual_colors(custom_color),
        None => block_visual_colors(pill.category),
    };
    paint_single_line_pill(
        ui,
        &pill.label,
        &SingleLinePillStyle {
            glyph: Some((pill.glyph, RECIPE_PILL_GLYPH_SIZE_PX, block_colors.border)),
            fill_color: block_colors.badge_bg,
            text_color: block_colors.text_primary,
            border_color: block_colors.border,
            corner_radius_px: CORNER_RADIUS_PILL_PX,
            pad_x_px: RECIPE_PILL_PAD_X_PX,
            height_px: RECIPE_PILL_HEIGHT_PX,
            has_leading_chevron,
        },
        &pill.detail_tooltip,
    );
}

fn render_overflow_pill(ui: &mut Ui, overflow_count: usize) {
    let label_text = format!("+{overflow_count} more");
    paint_single_line_pill(
        ui,
        &label_text,
        &SingleLinePillStyle {
            glyph: None,
            fill_color: palette().surface_elevated,
            text_color: palette().text_muted,
            border_color: palette().border_subtle,
            corner_radius_px: CORNER_RADIUS_PILL_PX,
            pad_x_px: RECIPE_PILL_PAD_X_PX,
            height_px: RECIPE_PILL_HEIGHT_PX,
            has_leading_chevron: true,
        },
        "",
    );
}

fn render_loop_behavior_caption(ui: &mut Ui, loop_behavior: RecipeLoopBehavior) {
    let cadence_glyph = match loop_behavior {
        RecipeLoopBehavior::RepeatsWhileHeld
        | RecipeLoopBehavior::RepeatsWhileToggled
        | RecipeLoopBehavior::RepeatsWhileActive => GlyphKind::LoopArrows,
        RecipeLoopBehavior::RunsOncePerPress => GlyphKind::PlayTriangle,
        RecipeLoopBehavior::RustScript => GlyphKind::CodeBrackets,
    };
    let muted_color = palette().text_muted;
    let label_font = FontId::proportional(FONT_SIZE_SMALL_PX);
    let galley = ui.painter().layout_no_wrap(
        loop_behavior.display_label().to_string(),
        label_font,
        muted_color,
    );
    let total_width_px = CADENCE_GLYPH_SIZE_PX + CADENCE_GLYPH_GAP_PX + galley.size().x;
    let total_height_px = RECIPE_PILL_HEIGHT_PX.max(galley.size().y);
    let (caption_rect, _) =
        ui.allocate_exact_size(vec2(total_width_px, total_height_px), Sense::hover());

    let center_y_px = caption_rect.center().y;
    let glyph_rect = Rect::from_center_size(
        pos2(
            caption_rect.left() + CADENCE_GLYPH_SIZE_PX * 0.5,
            center_y_px,
        ),
        vec2(CADENCE_GLYPH_SIZE_PX, CADENCE_GLYPH_SIZE_PX),
    );
    let painter = ui.painter();
    paint_glyph(
        painter,
        glyph_rect,
        cadence_glyph,
        muted_color,
        default_stroke_width_px(CADENCE_GLYPH_SIZE_PX),
    );
    let text_origin = pos2(
        caption_rect.left() + CADENCE_GLYPH_SIZE_PX + CADENCE_GLYPH_GAP_PX,
        center_y_px - galley.size().y * 0.5,
    );
    painter.galley(text_origin, galley, muted_color);
}

fn paint_single_line_pill(
    ui: &mut Ui,
    label_text: &str,
    style: &SingleLinePillStyle,
    tooltip: &str,
) {
    let font = FontId::new(FONT_SIZE_SMALL_PX, font_family_semibold());
    let galley = ui
        .painter()
        .layout_no_wrap(label_text.to_string(), font, style.text_color);
    let chevron_span_px = if style.has_leading_chevron {
        CHEVRON_GLYPH_SIZE_PX + CHEVRON_RIGHT_GAP_PX
    } else {
        0.0
    };
    let glyph_span_px = match style.glyph {
        Some((_, glyph_size_px, _)) => glyph_size_px + PILL_GLYPH_TEXT_GAP_PX,
        None => 0.0,
    };
    let pill_width_px = style.pad_x_px * 2.0 + glyph_span_px + galley.size().x;
    let total_width_px = chevron_span_px + pill_width_px;
    let total_height_px = style.height_px.max(galley.size().y + 4.0);
    let (unit_rect, response) =
        ui.allocate_exact_size(vec2(total_width_px, total_height_px), Sense::hover());

    let painter = ui.painter();
    let center_y_px = unit_rect.center().y;
    if style.has_leading_chevron {
        let chevron_rect = Rect::from_center_size(
            pos2(unit_rect.left() + CHEVRON_GLYPH_SIZE_PX * 0.5, center_y_px),
            vec2(CHEVRON_GLYPH_SIZE_PX, CHEVRON_GLYPH_SIZE_PX),
        );
        paint_glyph(
            painter,
            chevron_rect,
            GlyphKind::ChevronRight,
            palette().text_muted,
            default_stroke_width_px(CHEVRON_GLYPH_SIZE_PX),
        );
    }

    let pill_rect = Rect::from_min_max(
        pos2(unit_rect.left() + chevron_span_px, unit_rect.top()),
        unit_rect.max,
    );
    painter.rect(
        pill_rect,
        CornerRadius::same(style.corner_radius_px),
        style.fill_color,
        Stroke::new(STROKE_WIDTH_PX, style.border_color),
        StrokeKind::Inside,
    );

    let mut content_x_px = pill_rect.left() + style.pad_x_px;
    if let Some((glyph_kind, glyph_size_px, glyph_color)) = style.glyph {
        let glyph_rect = Rect::from_center_size(
            pos2(content_x_px + glyph_size_px * 0.5, center_y_px),
            vec2(glyph_size_px, glyph_size_px),
        );
        paint_glyph(
            painter,
            glyph_rect,
            glyph_kind,
            glyph_color,
            default_stroke_width_px(glyph_size_px),
        );
        content_x_px += glyph_size_px + PILL_GLYPH_TEXT_GAP_PX;
    }

    let text_origin = pos2(content_x_px, center_y_px - galley.size().y * 0.5);
    painter.galley(text_origin, galley, style.text_color);

    if !tooltip.is_empty() {
        response.on_hover_text(tooltip);
    }
}
