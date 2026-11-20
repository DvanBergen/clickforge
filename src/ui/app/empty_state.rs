use egui::{CornerRadius, Frame, Margin, RichText, Stroke, Ui, vec2};

use crate::ui::theme::{
    ACCENT_PRIMARY, BORDER_STRONG, BORDER_SUBTLE, CORNER_RADIUS_MD_PX, CORNER_RADIUS_SM_PX,
    FONT_SIZE_BODY_PX, FONT_SIZE_HEADING_PX, INK_ON_ACCENT, SURFACE_ELEVATED, SURFACE_PANEL,
    TEXT_MUTED, TEXT_PRIMARY, build_styled_button, rich_bold, rich_semibold,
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
        Frame::NONE
            .fill(SURFACE_ELEVATED)
            .stroke(Stroke::new(1.0, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(CORNER_RADIUS_MD_PX))
            .inner_margin(Margin::same(28))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(rich_bold(
                        "No Script Selected",
                        FONT_SIZE_HEADING_PX,
                        TEXT_PRIMARY,
                    ));
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Create a new Visual Blocks or Advanced Rust script, or start from a curated blueprint.",
                        )
                        .size(FONT_SIZE_BODY_PX)
                        .color(TEXT_MUTED),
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

                        let new_script_button = build_styled_button(
                            rich_semibold("+ New Script", FONT_SIZE_BODY_PX, INK_ON_ACCENT),
                            ACCENT_PRIMARY,
                            ACCENT_PRIMARY,
                            CORNER_RADIUS_SM_PX,
                            vec2(NEW_SCRIPT_BUTTON_WIDTH_PX, EMPTY_ACTION_BUTTON_HEIGHT_PX),
                        );
                        if ui.add(new_script_button).clicked() {
                            selected_action = Some(EmptyWorkbenchAction::OpenNewScriptModal);
                        }

                        let blueprints_button = build_styled_button(
                            rich_semibold("Browse Blueprints...", FONT_SIZE_BODY_PX, TEXT_PRIMARY),
                            SURFACE_PANEL,
                            BORDER_STRONG,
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
    });
    selected_action
}
