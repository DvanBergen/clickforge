use egui::{Align, Color32, Layout, RichText, ScrollArea, Ui, vec2};

use crate::models::{
    BlueprintCategory, MAX_CUSTOM_BLOCKS, ScriptMode, StarterCustomTileSpec, VisualScriptBlueprint,
    all_starter_custom_tiles, all_visual_script_blueprints,
};
use crate::ui::theme::{
    BORDER_STRONG, BORDER_SUBTLE, CORNER_RADIUS_SM_PX, FONT_SIZE_BODY_PX, FONT_SIZE_SMALL_PX,
    STATUS_DANGER_INK, STATUS_INFO_INK, SURFACE_ELEVATED, SURFACE_PANEL, TEXT_MUTED, TEXT_PRIMARY,
    build_styled_button, custom_block_swatch_color, render_badge_pill, rich_bold, rich_mono,
    rich_semibold,
};

use super::preview::{
    blueprint_category_badge_palette, render_choice_chip, render_script_creation_fields,
    render_statement_outline_preview, render_visual_program_outline_preview,
};
use super::{
    BlueprintsModalAction, BlueprintsModalState, FOOTER_HEIGHT_PX, MODAL_BODY_HEIGHT_PX,
    primary_cta_colors, render_catalog_list_card, render_empty_filter_box,
    render_no_selection_placeholder, render_two_column_body,
};

const VISUAL_OUTLINE_MAX_HEIGHT_PX: f32 = 122.0;
const TILE_OUTLINE_MAX_HEIGHT_PX: f32 = 220.0;

/// Renders Tab 1: categorized Visual Script Blueprints list and detail customization pane.
pub(super) fn render_visual_blueprints_tab(
    ui: &mut Ui,
    state: &mut BlueprintsModalState,
    actions: &mut Vec<BlueprintsModalAction>,
) {
    let query_lower = state.search_query.trim().to_ascii_lowercase();
    let filtered_blueprints: Vec<&VisualScriptBlueprint> = all_visual_script_blueprints()
        .iter()
        .filter(|blueprint| {
            matches_visual_blueprint(blueprint, state.selected_category, &query_lower)
        })
        .collect();

    ensure_visual_blueprint_selection(state, &filtered_blueprints);

    render_two_column_body(
        ui,
        state,
        |left_ui, modal_state| {
            render_visual_category_chips(left_ui, &mut modal_state.selected_category);
            left_ui.add_space(6.0);
            ScrollArea::vertical()
                .id_salt("blueprints_visual_list_scroll")
                .max_height((MODAL_BODY_HEIGHT_PX - 38.0).max(160.0))
                .auto_shrink([false, false])
                .show(left_ui, |list_ui| {
                    if filtered_blueprints.is_empty() {
                        render_empty_filter_box(list_ui, modal_state, true);
                        return;
                    }
                    for blueprint in &filtered_blueprints {
                        let is_selected = modal_state.selected_visual_blueprint_id.as_deref()
                            == Some(blueprint.id);
                        let badge_palette = blueprint_category_badge_palette(blueprint.category);
                        if render_catalog_list_card(
                            list_ui,
                            blueprint.name,
                            blueprint.category.display_label(),
                            badge_palette,
                            None,
                            is_selected,
                        ) {
                            modal_state.select_visual_blueprint(blueprint);
                        }
                        list_ui.add_space(4.0);
                    }
                });
        },
        |right_ui, modal_state| {
            let selected_blueprint = modal_state
                .selected_visual_blueprint_id
                .as_deref()
                .and_then(|id| {
                    filtered_blueprints
                        .iter()
                        .copied()
                        .find(|blueprint| blueprint.id == id)
                });
            let Some(blueprint) = selected_blueprint else {
                render_no_selection_placeholder(
                    right_ui,
                    "Select a blueprint on the left to inspect its blocks.",
                );
                return;
            };
            render_visual_blueprint_detail(right_ui, modal_state, blueprint, actions);
        },
    );
}

/// Renders Tab 2: Starter Custom Tiles gallery, step preview, and My Blocks insertion controls.
pub(super) fn render_starter_tiles_tab(
    ui: &mut Ui,
    state: &mut BlueprintsModalState,
    active_script_mode: Option<ScriptMode>,
    existing_custom_block_count: usize,
    actions: &mut Vec<BlueprintsModalAction>,
) {
    let query_lower = state.search_query.trim().to_ascii_lowercase();
    let filtered_tiles: Vec<&StarterCustomTileSpec> = all_starter_custom_tiles()
        .iter()
        .filter(|tile| matches_starter_tile(tile, &query_lower))
        .collect();

    ensure_starter_tile_selection(state, &filtered_tiles);

    render_two_column_body(
        ui,
        state,
        |left_ui, modal_state| {
            ScrollArea::vertical()
                .id_salt("blueprints_starter_tiles_list_scroll")
                .max_height(MODAL_BODY_HEIGHT_PX)
                .auto_shrink([false, false])
                .show(left_ui, |list_ui| {
                    if filtered_tiles.is_empty() {
                        render_empty_filter_box(list_ui, modal_state, false);
                        return;
                    }
                    for tile in &filtered_tiles {
                        let is_selected =
                            modal_state.selected_starter_tile_id.as_deref() == Some(tile.id);
                        let step_count = (tile.build_statements)().len();
                        let step_badge = format_step_count_badge(step_count);
                        let swatch = custom_block_swatch_color(tile.color);
                        if render_catalog_list_card(
                            list_ui,
                            tile.name,
                            &step_badge,
                            (SURFACE_PANEL, TEXT_MUTED, BORDER_SUBTLE),
                            Some(swatch),
                            is_selected,
                        ) {
                            modal_state.selected_starter_tile_id = Some(tile.id.to_string());
                        }
                        list_ui.add_space(4.0);
                    }
                });
        },
        |right_ui, modal_state| {
            let selected_tile = modal_state
                .selected_starter_tile_id
                .as_deref()
                .and_then(|id| filtered_tiles.iter().copied().find(|tile| tile.id == id));
            let Some(tile) = selected_tile else {
                render_no_selection_placeholder(
                    right_ui,
                    "Select a starter tile to preview its steps.",
                );
                return;
            };
            render_starter_tile_detail(
                right_ui,
                modal_state,
                tile,
                active_script_mode,
                existing_custom_block_count,
                actions,
            );
        },
    );
}

fn render_visual_category_chips(ui: &mut Ui, selected_category: &mut Option<BlueprintCategory>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        if render_choice_chip(ui, "All", selected_category.is_none()) {
            *selected_category = None;
        }
        for category in BlueprintCategory::all() {
            let is_active = *selected_category == Some(category);
            if render_choice_chip(ui, category.display_label(), is_active) {
                *selected_category = Some(category);
            }
        }
    });
}

fn render_visual_blueprint_detail(
    ui: &mut Ui,
    state: &mut BlueprintsModalState,
    blueprint: &VisualScriptBlueprint,
    actions: &mut Vec<BlueprintsModalAction>,
) {
    let detail_scroll_height_px = (MODAL_BODY_HEIGHT_PX - FOOTER_HEIGHT_PX - 8.0).max(180.0);
    ScrollArea::vertical()
        .id_salt(("blueprint_visual_detail_scroll", blueprint.id))
        .max_height(detail_scroll_height_px)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(rich_bold(
                    blueprint.name,
                    FONT_SIZE_BODY_PX + 1.0,
                    TEXT_PRIMARY,
                ));
                let (fill, ink, border) = blueprint_category_badge_palette(blueprint.category);
                render_badge_pill(ui, blueprint.category.display_label(), fill, ink, border);
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(blueprint.summary)
                    .size(FONT_SIZE_SMALL_PX)
                    .color(TEXT_MUTED),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("Customize: {}", blueprint.customization_hint))
                    .size(FONT_SIZE_SMALL_PX)
                    .color(STATUS_INFO_INK),
            );
            ui.add_space(6.0);

            let program_preview = (blueprint.build_program)();
            render_visual_program_outline_preview(
                ui,
                blueprint.id,
                &program_preview,
                VISUAL_OUTLINE_MAX_HEIGHT_PX,
            );
            ui.add_space(8.0);
            render_script_creation_fields(
                ui,
                blueprint.id,
                &mut state.draft_script_name,
                &mut state.is_selected_game_scope,
                &mut state.selected_kill_switch_key,
            );
        });

    ui.add_space(4.0);
    ui.separator();
    ui.add_space(6.0);
    let trimmed_name = state.draft_script_name.trim().to_string();
    let can_create = !trimmed_name.is_empty();
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let (fill_color, ink_color) = primary_cta_colors(can_create);
        let create_button = build_styled_button(
            rich_semibold("Create & Customize in Editor", FONT_SIZE_BODY_PX, ink_color),
            fill_color,
            Color32::TRANSPARENT,
            CORNER_RADIUS_SM_PX,
            vec2(210.0, 28.0),
        );
        if ui.add_enabled(can_create, create_button).clicked() {
            actions.push(BlueprintsModalAction::CreateVisualBlueprint {
                blueprint_id: blueprint.id.to_string(),
                name: trimmed_name,
                target_scope: state.target_scope_from_form(),
                kill_switch_key: state.selected_kill_switch_key,
            });
            state.close();
        }
    });
}

fn render_starter_tile_detail(
    ui: &mut Ui,
    state: &mut BlueprintsModalState,
    tile: &StarterCustomTileSpec,
    active_script_mode: Option<ScriptMode>,
    existing_custom_block_count: usize,
    actions: &mut Vec<BlueprintsModalAction>,
) {
    let statements = (tile.build_statements)();
    let swatch_color = custom_block_swatch_color(tile.color);
    let has_capacity = existing_custom_block_count < MAX_CUSTOM_BLOCKS;
    let is_visual_mode = active_script_mode == Some(ScriptMode::VisualBlocks);
    let detail_scroll_height_px = (MODAL_BODY_HEIGHT_PX - FOOTER_HEIGHT_PX - 8.0).max(180.0);

    ScrollArea::vertical()
        .id_salt(("blueprint_tile_detail_scroll", tile.id))
        .max_height(detail_scroll_height_px)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(rich_bold(tile.name, FONT_SIZE_BODY_PX + 1.0, TEXT_PRIMARY));
                render_badge_pill(
                    ui,
                    tile.color.display_label(),
                    SURFACE_ELEVATED,
                    swatch_color,
                    swatch_color,
                );
                render_badge_pill(
                    ui,
                    &format_step_count_badge(statements.len()),
                    SURFACE_ELEVATED,
                    TEXT_MUTED,
                    BORDER_SUBTLE,
                );
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(tile.description)
                    .size(FONT_SIZE_SMALL_PX)
                    .color(TEXT_MUTED),
            );
            ui.add_space(8.0);
            render_statement_outline_preview(ui, tile.id, &statements, TILE_OUTLINE_MAX_HEIGHT_PX);
            ui.add_space(8.0);

            let capacity_text = format!(
                "My Blocks library: {existing_custom_block_count} / {MAX_CUSTOM_BLOCKS} tiles"
            );
            let capacity_color = if has_capacity {
                TEXT_MUTED
            } else {
                STATUS_DANGER_INK
            };
            ui.label(rich_mono(capacity_text, FONT_SIZE_SMALL_PX, capacity_color));
            if !has_capacity {
                ui.label(
                    RichText::new(
                        "Custom tile limit reached. Delete an existing tile in My Blocks before adding another.",
                    )
                    .size(FONT_SIZE_SMALL_PX)
                    .color(STATUS_DANGER_INK),
                );
            }
        });

    ui.add_space(4.0);
    ui.separator();
    ui.add_space(6.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let can_add_and_insert = has_capacity && is_visual_mode;
        let (fill_color, ink_color) = primary_cta_colors(can_add_and_insert);
        let insert_button = build_styled_button(
            rich_semibold("Add & Insert into Script", FONT_SIZE_BODY_PX, ink_color),
            fill_color,
            Color32::TRANSPARENT,
            CORNER_RADIUS_SM_PX,
            vec2(180.0, 28.0),
        );
        let insert_response = ui.add_enabled(can_add_and_insert, insert_button);
        if insert_response.clicked() {
            actions.push(BlueprintsModalAction::AddStarterCustomTile {
                tile_id: tile.id.to_string(),
                should_insert_into_active_script: true,
            });
            state.close();
            return;
        }
        if !can_add_and_insert {
            let reason = if !has_capacity {
                "Custom tile library is full."
            } else {
                "Open a Visual Blocks script to insert this tile directly into its canvas."
            };
            insert_response.on_disabled_hover_text(reason);
        }

        let add_button = build_styled_button(
            rich_semibold("Add to My Blocks", FONT_SIZE_BODY_PX, TEXT_PRIMARY),
            SURFACE_ELEVATED,
            BORDER_STRONG,
            CORNER_RADIUS_SM_PX,
            vec2(138.0, 28.0),
        );
        let add_response = ui.add_enabled(has_capacity, add_button);
        if add_response.clicked() {
            actions.push(BlueprintsModalAction::AddStarterCustomTile {
                tile_id: tile.id.to_string(),
                should_insert_into_active_script: false,
            });
            state.close();
        } else if !has_capacity {
            add_response.on_disabled_hover_text("Custom tile library is full.");
        }
    });
}

fn ensure_visual_blueprint_selection(
    state: &mut BlueprintsModalState,
    filtered_blueprints: &[&VisualScriptBlueprint],
) {
    let is_current_valid = state
        .selected_visual_blueprint_id
        .as_deref()
        .is_some_and(|id| {
            filtered_blueprints
                .iter()
                .any(|blueprint| blueprint.id == id)
        });
    if !is_current_valid && let Some(first_blueprint) = filtered_blueprints.first() {
        state.select_visual_blueprint(first_blueprint);
    }
}

fn ensure_starter_tile_selection(
    state: &mut BlueprintsModalState,
    filtered_tiles: &[&StarterCustomTileSpec],
) {
    let is_current_valid = state
        .selected_starter_tile_id
        .as_deref()
        .is_some_and(|id| filtered_tiles.iter().any(|tile| tile.id == id));
    if !is_current_valid && let Some(first_tile) = filtered_tiles.first() {
        state.selected_starter_tile_id = Some(first_tile.id.to_string());
    }
}

fn matches_visual_blueprint(
    blueprint: &VisualScriptBlueprint,
    selected_category: Option<BlueprintCategory>,
    query_lower: &str,
) -> bool {
    if let Some(required_category) = selected_category
        && blueprint.category != required_category
    {
        return false;
    }
    if query_lower.is_empty() {
        return true;
    }
    blueprint.name.to_ascii_lowercase().contains(query_lower)
        || blueprint.summary.to_ascii_lowercase().contains(query_lower)
        || blueprint
            .category
            .display_label()
            .to_ascii_lowercase()
            .contains(query_lower)
}

fn matches_starter_tile(tile: &StarterCustomTileSpec, query_lower: &str) -> bool {
    query_lower.is_empty()
        || tile.name.to_ascii_lowercase().contains(query_lower)
        || tile.description.to_ascii_lowercase().contains(query_lower)
}

fn format_step_count_badge(step_count: usize) -> String {
    if step_count == 1 {
        "1 step".to_string()
    } else {
        format!("{step_count} steps")
    }
}
