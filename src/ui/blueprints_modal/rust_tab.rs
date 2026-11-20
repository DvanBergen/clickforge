use std::time::Duration;

use egui::{Align, Color32, Layout, RichText, ScrollArea, Ui, vec2};

use crate::models::{RustCodeSnippet, ScriptMode, all_rust_code_snippets};
use crate::ui::theme::{
    ACCENT_PRIMARY, ACCENT_PRIMARY_TINT, BORDER_STRONG, BORDER_SUBTLE, CORNER_RADIUS_SM_PX,
    FONT_SIZE_BODY_PX, FONT_SIZE_SMALL_PX, STATUS_DANGER_SOLID, STATUS_INFO_INK, SURFACE_ELEVATED,
    SURFACE_PANEL, TEXT_MUTED, TEXT_PRIMARY, build_styled_button, render_badge_pill, rich_bold,
    rich_semibold,
};

use super::preview::{render_rust_code_preview, render_script_creation_fields};
use super::{
    BlueprintsModalAction, BlueprintsModalState, FOOTER_HEIGHT_PX, MODAL_BODY_HEIGHT_PX,
    primary_cta_colors, render_catalog_list_card, render_empty_filter_box,
    render_no_selection_placeholder, render_two_column_body,
};

const RUST_FULL_PREVIEW_HEIGHT_PX: f32 = 136.0;
const RUST_FRAGMENT_PREVIEW_HEIGHT_PX: f32 = 268.0;
const OVERWRITE_CONFIRM_TIMEOUT_SECONDS: f64 = 4.0;
const OVERWRITE_CONFIRM_REPAINT_INTERVAL_MS: u64 = 250;

/// Renders Tab 3: Full Rust Blueprints and insertable Rust SDK Code Fragments.
pub(super) fn render_rust_snippets_tab(
    ui: &mut Ui,
    state: &mut BlueprintsModalState,
    active_script_mode: Option<ScriptMode>,
    actions: &mut Vec<BlueprintsModalAction>,
) {
    let query_lower = state.search_query.trim().to_ascii_lowercase();
    let filtered_snippets: Vec<&RustCodeSnippet> = all_rust_code_snippets()
        .iter()
        .filter(|snippet| matches_rust_snippet(snippet, &query_lower))
        .collect();

    ensure_rust_snippet_selection(state, &filtered_snippets);
    render_two_column_body(
        ui,
        state,
        |left_ui, modal_state| {
            ScrollArea::vertical()
                .id_salt("blueprints_rust_list_scroll")
                .max_height(MODAL_BODY_HEIGHT_PX)
                .auto_shrink([false, false])
                .show(left_ui, |list_ui| {
                    if filtered_snippets.is_empty() {
                        render_empty_filter_box(list_ui, modal_state, false);
                        return;
                    }
                    render_rust_snippet_group(
                        list_ui,
                        modal_state,
                        "Full Blueprints",
                        true,
                        &filtered_snippets,
                    );
                    list_ui.add_space(6.0);
                    render_rust_snippet_group(
                        list_ui,
                        modal_state,
                        "Code Fragments",
                        false,
                        &filtered_snippets,
                    );
                });
        },
        |right_ui, modal_state| {
            let selected_snippet = modal_state
                .selected_rust_snippet_id
                .as_deref()
                .and_then(|id| {
                    filtered_snippets
                        .iter()
                        .copied()
                        .find(|snippet| snippet.id == id)
                });
            let Some(snippet) = selected_snippet else {
                render_no_selection_placeholder(
                    right_ui,
                    "Select a Rust blueprint or snippet to preview code.",
                );
                return;
            };
            render_rust_snippet_detail(right_ui, modal_state, snippet, active_script_mode, actions);
        },
    );
}

fn render_rust_snippet_group(
    ui: &mut Ui,
    state: &mut BlueprintsModalState,
    section_heading: &str,
    want_full_scripts: bool,
    filtered_snippets: &[&RustCodeSnippet],
) {
    let group_items: Vec<&RustCodeSnippet> = filtered_snippets
        .iter()
        .copied()
        .filter(|snippet| snippet.is_full_script == want_full_scripts)
        .collect();
    if group_items.is_empty() {
        return;
    }

    ui.label(rich_semibold(
        section_heading,
        FONT_SIZE_SMALL_PX,
        TEXT_MUTED,
    ));
    ui.add_space(3.0);
    let (badge_label, badge_palette) = if want_full_scripts {
        (
            "FULL",
            (ACCENT_PRIMARY_TINT, ACCENT_PRIMARY, ACCENT_PRIMARY),
        )
    } else {
        ("SNIPPET", (SURFACE_PANEL, STATUS_INFO_INK, STATUS_INFO_INK))
    };

    for snippet in group_items {
        let is_selected = state.selected_rust_snippet_id.as_deref() == Some(snippet.id);
        if render_catalog_list_card(
            ui,
            snippet.name,
            badge_label,
            badge_palette,
            None,
            is_selected,
        ) {
            state.select_rust_snippet(snippet);
        }
        ui.add_space(4.0);
    }
}

fn render_rust_snippet_detail(
    ui: &mut Ui,
    state: &mut BlueprintsModalState,
    snippet: &RustCodeSnippet,
    active_script_mode: Option<ScriptMode>,
    actions: &mut Vec<BlueprintsModalAction>,
) {
    let is_rust_mode = active_script_mode == Some(ScriptMode::AdvancedRust);
    let detail_scroll_height_px = (MODAL_BODY_HEIGHT_PX - FOOTER_HEIGHT_PX - 8.0).max(180.0);

    ScrollArea::vertical()
        .id_salt(("blueprint_rust_detail_scroll", snippet.id))
        .max_height(detail_scroll_height_px)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(rich_bold(
                    snippet.name,
                    FONT_SIZE_BODY_PX + 1.0,
                    TEXT_PRIMARY,
                ));
                if snippet.is_full_script {
                    render_badge_pill(
                        ui,
                        "FULL",
                        ACCENT_PRIMARY_TINT,
                        ACCENT_PRIMARY,
                        ACCENT_PRIMARY,
                    );
                } else {
                    render_badge_pill(
                        ui,
                        "SNIPPET",
                        SURFACE_ELEVATED,
                        STATUS_INFO_INK,
                        STATUS_INFO_INK,
                    );
                }
                render_badge_pill(
                    ui,
                    snippet.category,
                    SURFACE_ELEVATED,
                    TEXT_MUTED,
                    BORDER_SUBTLE,
                );
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(snippet.summary)
                    .size(FONT_SIZE_SMALL_PX)
                    .color(TEXT_MUTED),
            );
            ui.add_space(6.0);

            let preview_height_px = if snippet.is_full_script {
                RUST_FULL_PREVIEW_HEIGHT_PX
            } else {
                RUST_FRAGMENT_PREVIEW_HEIGHT_PX
            };
            render_rust_code_preview(ui, snippet.id, snippet.source_code, preview_height_px);

            if snippet.is_full_script {
                ui.add_space(8.0);
                render_script_creation_fields(
                    ui,
                    snippet.id,
                    &mut state.draft_script_name,
                    &mut state.is_selected_game_scope,
                    &mut state.selected_kill_switch_key,
                );
            } else {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Inserts at the active Rust Editor cursor, or inside the main while loop when unfocused.",
                    )
                    .size(FONT_SIZE_SMALL_PX)
                    .color(TEXT_MUTED),
                );
            }
        });

    ui.add_space(4.0);
    ui.separator();
    ui.add_space(6.0);
    render_rust_snippet_footer(ui, state, snippet, is_rust_mode, actions);
}

fn render_rust_snippet_footer(
    ui: &mut Ui,
    state: &mut BlueprintsModalState,
    snippet: &RustCodeSnippet,
    is_rust_mode: bool,
    actions: &mut Vec<BlueprintsModalAction>,
) {
    if !snippet.is_full_script {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (fill_color, ink_color) = primary_cta_colors(is_rust_mode);
            let insert_button = build_styled_button(
                rich_semibold("Insert into Rust Editor", FONT_SIZE_BODY_PX, ink_color),
                fill_color,
                Color32::TRANSPARENT,
                CORNER_RADIUS_SM_PX,
                vec2(176.0, 28.0),
            );
            let response = ui.add_enabled(is_rust_mode, insert_button);
            if response.clicked() {
                actions.push(BlueprintsModalAction::InsertRustSnippet {
                    snippet_id: snippet.id.to_string(),
                    is_full_script: false,
                });
                state.close();
            } else if !is_rust_mode {
                response.on_disabled_hover_text(
                    "Select or create an Advanced Rust script to insert code fragments.",
                );
            }
        });
        return;
    }

    let now_seconds = ui.input(|input| input.time);
    let is_confirm_armed =
        is_load_overwrite_confirm_armed(ui.ctx(), state, snippet.id, now_seconds);
    let trimmed_name = state.draft_script_name.trim().to_string();
    let can_create = !trimmed_name.is_empty();

    ui.horizontal(|ui| {
        if is_confirm_armed {
            let confirm_button = build_styled_button(
                rich_semibold("Confirm Overwrite?", FONT_SIZE_SMALL_PX, Color32::WHITE),
                STATUS_DANGER_SOLID,
                Color32::TRANSPARENT,
                CORNER_RADIUS_SM_PX,
                vec2(138.0, 28.0),
            );
            if ui
                .add(confirm_button)
                .on_hover_text("Replaces all Rust code in the currently selected script")
                .clicked()
            {
                actions.push(BlueprintsModalAction::InsertRustSnippet {
                    snippet_id: snippet.id.to_string(),
                    is_full_script: true,
                });
                state.close();
                return;
            }
            if ui.button("Cancel").clicked() {
                state.clear_load_overwrite_confirm();
            }
        } else {
            let load_button = build_styled_button(
                rich_semibold(
                    "Load into Active Rust Editor",
                    FONT_SIZE_SMALL_PX,
                    TEXT_PRIMARY,
                ),
                SURFACE_ELEVATED,
                BORDER_STRONG,
                CORNER_RADIUS_SM_PX,
                vec2(0.0, 28.0),
            );
            let load_response = ui.add_enabled(is_rust_mode, load_button);
            if load_response.clicked() {
                state.arm_load_overwrite_confirm(snippet.id, now_seconds);
                ui.ctx().request_repaint_after(Duration::from_millis(
                    OVERWRITE_CONFIRM_REPAINT_INTERVAL_MS,
                ));
            } else if !is_rust_mode {
                load_response.on_disabled_hover_text(
                    "Open an Advanced Rust script to overwrite its editor buffer.",
                );
            }
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (fill_color, ink_color) = primary_cta_colors(can_create);
            let create_button = build_styled_button(
                rich_semibold("Create New Rust Script", FONT_SIZE_BODY_PX, ink_color),
                fill_color,
                Color32::TRANSPARENT,
                CORNER_RADIUS_SM_PX,
                vec2(174.0, 28.0),
            );
            if ui.add_enabled(can_create, create_button).clicked() {
                actions.push(BlueprintsModalAction::CreateRustBlueprintScript {
                    snippet_id: snippet.id.to_string(),
                    name: trimmed_name,
                    target_scope: state.target_scope_from_form(),
                    kill_switch_key: state.selected_kill_switch_key,
                });
                state.close();
            }
        });
    });
}

fn is_load_overwrite_confirm_armed(
    egui_context: &egui::Context,
    state: &mut BlueprintsModalState,
    snippet_id: &str,
    now_seconds: f64,
) -> bool {
    let Some(armed_at_seconds) = state.load_confirm_timestamp_for(snippet_id) else {
        return false;
    };
    let elapsed_seconds = now_seconds - armed_at_seconds;
    if (0.0..OVERWRITE_CONFIRM_TIMEOUT_SECONDS).contains(&elapsed_seconds) {
        egui_context
            .request_repaint_after(Duration::from_millis(OVERWRITE_CONFIRM_REPAINT_INTERVAL_MS));
        return true;
    }
    state.clear_load_overwrite_confirm();
    false
}

fn ensure_rust_snippet_selection(
    state: &mut BlueprintsModalState,
    filtered_snippets: &[&RustCodeSnippet],
) {
    let is_current_valid = state
        .selected_rust_snippet_id
        .as_deref()
        .is_some_and(|id| filtered_snippets.iter().any(|snippet| snippet.id == id));
    if !is_current_valid && let Some(first_snippet) = filtered_snippets.first() {
        state.select_rust_snippet(first_snippet);
    }
}

fn matches_rust_snippet(snippet: &RustCodeSnippet, query_lower: &str) -> bool {
    query_lower.is_empty()
        || snippet.name.to_ascii_lowercase().contains(query_lower)
        || snippet.summary.to_ascii_lowercase().contains(query_lower)
        || snippet.category.to_ascii_lowercase().contains(query_lower)
}
