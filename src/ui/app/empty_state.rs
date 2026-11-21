use egui::{Margin, RichText, Ui, vec2};

use crate::ui::theme::{
    CORNER_RADIUS_SM_PX, CardTone, FONT_SIZE_BODY_PX, FONT_SIZE_HEADING_PX, add_primary_cta,
    build_card_frame, build_styled_button, paint_card_top_highlight, palette, rich_bold,
    rich_semibold,
};

const EMPTY_ACTION_BUTTON_HEIGHT_PX: f32 = 34.0;
const NEW_SCRIPT_BUTTON_WIDTH_PX: f32 = 132.0;
const BLUEPRINTS_BUTTON_WIDTH_PX: f32 = 164.0;
const BUTTON_ROW_GAP_PX: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EmptyWorkbenchAction {
    OpenNewScriptModal,
    OpenBlueprintsModal,
}

/// Renders the Editor empty state card with primary `+ New Script` and `Browse Blueprints...` CTAs.
pub(super) fn render_empty_workbench_center(ui: &mut Ui) -> Option<EmptyWorkbenchAction> {
    let mut selected_action = None;
    ui.centered_and_justified(|ui| {
        let card_response = build_card_frame(CardTone::Resting)
            .inner_margin(Margin::same(28))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(rich_bold(
                        "No Script Selected",
                        FONT_SIZE_HEADING_PX,
                        palette().text_primary,
                    ));
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Create a new Visual Blocks or Advanced Rust script, or start from a curated blueprint.",
                        )
                        .size(FONT_SIZE_BODY_PX)
                        .color(palette().text_muted),
                    );
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = BUTTON_ROW_GAP_PX;
                        let total_row_width_px = NEW_SCRIPT_BUTTON_WIDTH_PX
                            + BUTTON_ROW_GAP_PX
                            + BLUEPRINTS_BUTTON_WIDTH_PX;
                        let side_pad_px =
                            ((ui.available_width() - total_row_width_px) * 0.5).max(0.0);
                        ui.add_space(side_pad_px);

                        if add_primary_cta(
                            ui,
                            "+ New Script",
                            vec2(NEW_SCRIPT_BUTTON_WIDTH_PX, EMPTY_ACTION_BUTTON_HEIGHT_PX),
                            true,
                        )
                        .clicked()
                        {
                            selected_action = Some(EmptyWorkbenchAction::OpenNewScriptModal);
                        }

                        let blueprints_button = build_styled_button(
                            rich_semibold(
                                "Browse Blueprints...",
                                FONT_SIZE_BODY_PX,
                                palette().text_primary,
                            ),
                            palette().surface_elevated,
                            palette().border_strong,
                            CORNER_RADIUS_SM_PX,
                            vec2(BLUEPRINTS_BUTTON_WIDTH_PX, EMPTY_ACTION_BUTTON_HEIGHT_PX),
                        );
                        if ui
                            .add(blueprints_button)
                            .on_hover_text(
                                "Start from pre-built Visual Blueprints, Starter Tiles, or Rust Snippets",
                            )
                            .clicked()
                        {
                            selected_action = Some(EmptyWorkbenchAction::OpenBlueprintsModal);
                        }
                    });
                });
            });
        paint_card_top_highlight(ui.painter(), card_response.response.rect);
    });
    selected_action
}
