use egui::{Align2, Button, Color32, CornerRadius, FontId, Id, Rect, Sense, Ui, pos2, vec2};

use crate::models::{
    BlockId, BlockSlotTarget, CustomBlockDefinition, StatementBlock, StatementKind,
    lookup_custom_block,
};
use crate::ui::block_node_renderer::geometry::{
    FULL_BLOCK_GEOMETRY, paint_close_icon, paint_duplicate_icon,
};
use crate::ui::block_node_renderer::{BlockNavigationSlots, BlockRenderMutation};
use crate::ui::block_palette::{BlockDragPayload, BlockDragState};
use crate::ui::theme::{
    CORNER_RADIUS_SM_PX, FONT_SIZE_SMALL_PX, font_family_semibold, palette, rich_semibold,
};

const HOVER_ACTION_SIZE_PX: f32 = 20.0;
const HOVER_ACTION_GAP_PX: f32 = 4.0;
const DELETE_BUTTON_RIGHT_INSET_PX: f32 = 16.0;
const WARNING_BADGE_SIZE_PX: f32 = 18.0;
const WARNING_BADGE_RADIUS_PX: f32 = 8.0;

#[derive(Debug, Clone, Copy)]
pub(super) struct TrailingActionRects {
    pub(super) warning_badge_rect: Rect,
    pub(super) duplicate_rect: Rect,
    pub(super) delete_rect: Rect,
}

/// Computes non-overlapping screen rects for `!` warning, Duplicate, and Delete controls.
pub(super) fn compute_trailing_action_rects(header_rect: Rect) -> TrailingActionRects {
    let notch_px = FULL_BLOCK_GEOMETRY.notch_depth_px;
    let center_y_px = header_rect.min.y + notch_px + (header_rect.height() - notch_px) * 0.5;
    let button_size = vec2(HOVER_ACTION_SIZE_PX, HOVER_ACTION_SIZE_PX);
    let delete_rect = Rect::from_center_size(
        pos2(
            header_rect.max.x - DELETE_BUTTON_RIGHT_INSET_PX,
            center_y_px,
        ),
        button_size,
    );
    let duplicate_center_x_px =
        delete_rect.min.x - HOVER_ACTION_GAP_PX - (HOVER_ACTION_SIZE_PX * 0.5);
    let duplicate_rect =
        Rect::from_center_size(pos2(duplicate_center_x_px, center_y_px), button_size);
    let warning_center_x_px =
        duplicate_rect.min.x - HOVER_ACTION_GAP_PX - (WARNING_BADGE_SIZE_PX * 0.5);
    let warning_badge_rect = Rect::from_center_size(
        pos2(warning_center_x_px, center_y_px),
        vec2(WARNING_BADGE_SIZE_PX, WARNING_BADGE_SIZE_PX),
    );
    TrailingActionRects {
        warning_badge_rect,
        duplicate_rect,
        delete_rect,
    }
}

/// Returns true when the pointer currently hovers any visible trailing control on the header.
pub(super) fn is_pointer_over_trailing_controls(
    ui: &Ui,
    header_rect: Rect,
    is_hovered: bool,
    has_warning_badge: bool,
) -> bool {
    let rects = compute_trailing_action_rects(header_rect);
    let over_warning = has_warning_badge && ui.rect_contains_pointer(rects.warning_badge_rect);
    let over_hover_buttons = is_hovered
        && (ui.rect_contains_pointer(rects.duplicate_rect)
            || ui.rect_contains_pointer(rects.delete_rect));
    over_warning || over_hover_buttons
}

/// Paints the persistent `!` validation warning badge cleanly left of the Duplicate slot.
pub(super) fn paint_validation_warning_badge(
    ui: &mut Ui,
    block_id: BlockId,
    header_rect: Rect,
    error_text: &str,
) {
    let badge_rect = compute_trailing_action_rects(header_rect).warning_badge_rect;
    let response = ui.interact(
        badge_rect,
        Id::unique(("blk_warn", block_id.0)),
        Sense::click(),
    );
    ui.painter().circle_filled(
        badge_rect.center(),
        WARNING_BADGE_RADIUS_PX,
        palette().status_danger_solid,
    );
    ui.painter().text(
        badge_rect.center(),
        Align2::CENTER_CENTER,
        "!",
        FontId::new(11.5, font_family_semibold()),
        palette().text_primary,
    );
    response.on_hover_text(error_text);
}

/// Renders the trailing hover-revealed Duplicate and Delete buttons on a statement block.
pub(super) fn render_hover_trailing_actions(
    ui: &mut Ui,
    header_rect: Rect,
    block_id: BlockId,
    duplicate_slot: BlockSlotTarget,
    mutations: &mut Vec<BlockRenderMutation>,
) {
    let rects = compute_trailing_action_rects(header_rect);
    let duplicate_rect = rects.duplicate_rect;
    let delete_rect = rects.delete_rect;

    let idle_fill = palette().block_chip_idle_overlay;
    let duplicate_response = ui
        .interact(
            duplicate_rect,
            Id::unique(("blk_dup", block_id.0)),
            Sense::click_and_drag(),
        )
        .on_hover_text("Duplicate block");
    let duplicate_fill = if duplicate_response.hovered() {
        palette().block_chip_hover_overlay
    } else {
        idle_fill
    };
    ui.painter().rect_filled(
        duplicate_rect,
        CornerRadius::same(CORNER_RADIUS_SM_PX),
        duplicate_fill,
    );
    paint_duplicate_icon(
        ui.painter(),
        duplicate_rect.center(),
        palette().text_primary,
    );
    if duplicate_response.clicked() {
        mutations.push(BlockRenderMutation::DuplicateBlock {
            block_id,
            insert_slot: duplicate_slot,
        });
    }

    let delete_response = ui
        .interact(
            delete_rect,
            Id::unique(("blk_del", block_id.0)),
            Sense::click_and_drag(),
        )
        .on_hover_text("Delete block");
    let (delete_fill, delete_ink) = if delete_response.hovered() {
        (palette().status_danger_solid, palette().text_primary)
    } else {
        (idle_fill, palette().status_danger_ink)
    };
    ui.painter().rect_filled(
        delete_rect,
        CornerRadius::same(CORNER_RADIUS_SM_PX),
        delete_fill,
    );
    paint_close_icon(ui.painter(), delete_rect.center(), delete_ink);
    if delete_response.clicked() {
        mutations.push(BlockRenderMutation::DeleteBlock(block_id));
    }
}

/// Renders the right-click context menu for any canvas block, including Custom Tile actions.
pub(super) fn render_block_context_menu(
    ui: &mut Ui,
    block: &StatementBlock,
    navigation_slots: &BlockNavigationSlots,
    custom_blocks: &[CustomBlockDefinition],
    mutations: &mut Vec<BlockRenderMutation>,
) {
    ui.set_min_width(168.0);
    if add_menu_item(ui, "Duplicate Block", palette().text_primary, true) {
        mutations.push(BlockRenderMutation::DuplicateBlock {
            block_id: block.id,
            insert_slot: navigation_slots.duplicate_slot,
        });
        ui.close();
    }
    if add_menu_item(
        ui,
        "Move Up",
        palette().text_primary,
        navigation_slots.move_up_slot.is_some(),
    ) && let Some(target_slot) = navigation_slots.move_up_slot
    {
        mutations.push(BlockRenderMutation::MoveBlock {
            block_id: block.id,
            target_slot,
        });
        ui.close();
    }
    if add_menu_item(
        ui,
        "Move Down",
        palette().text_primary,
        navigation_slots.move_down_slot.is_some(),
    ) && let Some(target_slot) = navigation_slots.move_down_slot
    {
        mutations.push(BlockRenderMutation::MoveBlock {
            block_id: block.id,
            target_slot,
        });
        ui.close();
    }

    ui.separator();
    if let StatementKind::RunCustomBlock {
        custom_block_id, ..
    } = &block.kind
    {
        let tile_exists = lookup_custom_block(custom_blocks, custom_block_id).is_some();
        if add_menu_item(ui, "Edit Custom Tile", palette().text_primary, tile_exists) {
            mutations.push(BlockRenderMutation::EditCustomBlock(
                custom_block_id.clone(),
            ));
            ui.close();
        }
        if add_menu_item(ui, "Unpack Inline", palette().text_primary, tile_exists) {
            mutations.push(BlockRenderMutation::UnpackCustomBlock {
                block_id: block.id,
                custom_block_id: custom_block_id.clone(),
            });
            ui.close();
        }
    }
    if let StatementKind::MouseMoveTo { .. }
    | StatementKind::MouseClickAt { .. }
    | StatementKind::HoldInputAndClickAt { .. } = &block.kind
        && add_menu_item(ui, "Pick Screen Position…", palette().text_primary, true)
    {
        mutations.push(BlockRenderMutation::StartPositionPick(block.id));
        ui.close();
    }
    if let StatementKind::PlayRecording { recording_id, .. } = &block.kind
        && add_menu_item(ui, "Unpack Recording Inline", palette().text_primary, true)
    {
        mutations.push(BlockRenderMutation::UnpackRecording {
            block_id: block.id,
            recording_id: recording_id.clone(),
        });
        ui.close();
    }
    if add_menu_item(ui, "Save as Custom Tile...", palette().text_primary, true) {
        mutations.push(BlockRenderMutation::SaveBlockAsCustomTile(block.id));
        ui.close();
    }

    ui.separator();
    if add_menu_item(ui, "Delete Block", palette().status_danger_ink, true) {
        mutations.push(BlockRenderMutation::DeleteBlock(block.id));
        ui.close();
    }
}

fn add_menu_item(ui: &mut Ui, label: &str, color: Color32, is_enabled: bool) -> bool {
    ui.add_enabled(
        is_enabled,
        Button::new(rich_semibold(label, FONT_SIZE_SMALL_PX, color)).frame(false),
    )
    .clicked()
}

/// Starts dragging an existing canvas statement block and populates its floating ghost label.
pub(super) fn start_existing_block_drag(
    block: &StatementBlock,
    custom_blocks: &[CustomBlockDefinition],
    drag_state: &mut BlockDragState,
) {
    if let StatementKind::RunCustomBlock {
        custom_block_id, ..
    } = &block.kind
        && let Some(definition) = lookup_custom_block(custom_blocks, custom_block_id)
    {
        let step_count = definition.total_block_count();
        let step_word = if step_count == 1 { "step" } else { "steps" };
        drag_state.start_custom_tile_drag(
            BlockDragPayload::MoveExistingBlock(block.id),
            format!("★ {}", definition.name),
            format!("{step_count} {step_word}"),
            definition.color,
        );
        return;
    }

    drag_state.start_drag(
        BlockDragPayload::MoveExistingBlock(block.id),
        block.kind.title(),
        summarize_statement_for_ghost(&block.kind),
        block.kind.category(),
    );
}

/// Formats a concise one-line parameter summary for floating drag ghost cards.
fn summarize_statement_for_ghost(statement_kind: &StatementKind) -> String {
    match statement_kind {
        StatementKind::IfThen { condition, .. }
        | StatementKind::IfThenElse { condition, .. }
        | StatementKind::WhileCondition { condition, .. } => condition.display_label(),
        StatementKind::RepeatCount { repeat_count, .. } => format!("{repeat_count} times"),
        StatementKind::BreakLoop => "Exit current loop".to_string(),
        StatementKind::StopScript => "End script pass".to_string(),
        StatementKind::DoNothing => "No action".to_string(),
        StatementKind::MouseClick {
            mouse_button,
            hold_duration_ms,
        } => format!("{} · {hold_duration_ms} ms", mouse_button.short_label()),
        StatementKind::MouseDown { mouse_button } | StatementKind::MouseUp { mouse_button } => {
            mouse_button.display_label().to_string()
        }
        StatementKind::MouseHoldWhilePressed {
            button,
            watch_input,
        } => format!(
            "{} while {}",
            button.short_label(),
            watch_input.display_label()
        ),
        StatementKind::MouseMoveRelative {
            delta_x_px,
            delta_y_px,
        } => format!("X {delta_x_px}, Y {delta_y_px} px"),
        StatementKind::MouseMoveTo { x_px, y_px } => format!("→ ({x_px}, {y_px})"),
        StatementKind::MouseClickAt {
            mouse_button,
            x_px,
            y_px,
            hold_duration_ms,
        } => format!(
            "{} at ({x_px}, {y_px}) · {hold_duration_ms} ms",
            mouse_button.short_label()
        ),
        StatementKind::HoldInputAndClickAt {
            hold_input,
            mouse_button,
            x_px,
            y_px,
            ..
        } => format!(
            "{} + {} at ({x_px}, {y_px})",
            hold_input.display_label(),
            mouse_button.short_label()
        ),
        StatementKind::PlayRecording {
            cached_name,
            speed_multiplier,
            ..
        } => format!("{cached_name} · {speed_multiplier:.2}×"),
        StatementKind::MouseScroll { vertical_steps } => format!("{vertical_steps} steps"),
        StatementKind::KeyTap {
            key_code,
            hold_duration_ms,
        } => format!("{} · {hold_duration_ms} ms", key_code.display_label()),
        StatementKind::KeyDown { key_code } | StatementKind::KeyUp { key_code } => {
            key_code.display_label().to_string()
        }
        StatementKind::TypeText { text, .. } => format!("\"{text}\""),
        StatementKind::WaitFixed { delay_ms } => format!("{delay_ms} ms"),
        StatementKind::WaitRandomUniform {
            min_delay_ms,
            max_delay_ms,
        } => format!("{min_delay_ms}..{max_delay_ms} ms"),
        StatementKind::WaitRandomGaussian {
            base_delay_ms,
            min_offset_ms,
            max_offset_ms,
            ..
        } => format!("{base_delay_ms} + G[{min_offset_ms:.0}..{max_offset_ms:.0}] ms"),
        StatementKind::SetVariable {
            variable_name,
            value,
        } => format!("{variable_name} = {value}"),
        StatementKind::ChangeVariable {
            variable_name,
            delta_value,
        } => format!("{variable_name} += {delta_value}"),
        StatementKind::RunCustomBlock { cached_name, .. } => cached_name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warning_badge_sits_strictly_left_of_duplicate_and_delete_buttons() {
        let header_rect = Rect::from_min_max(pos2(100.0, 40.0), pos2(420.0, 78.0));
        let rects = compute_trailing_action_rects(header_rect);

        assert!(
            rects.warning_badge_rect.max.x < rects.duplicate_rect.min.x,
            "warning badge must sit strictly left of Duplicate button"
        );
        assert!(
            rects.duplicate_rect.max.x < rects.delete_rect.min.x,
            "Duplicate button must sit strictly left of Delete button"
        );
        assert!(!rects.warning_badge_rect.intersects(rects.delete_rect));
        assert!(!rects.warning_badge_rect.intersects(rects.duplicate_rect));
    }
}
