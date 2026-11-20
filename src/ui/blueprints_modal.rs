mod preview;
mod rust_tab;
mod visual_tabs;

use clickforge_sdk::KeyCode;
use egui::{
    Align, Align2, Button, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Key, Layout,
    Margin, Modal, Modifiers, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Theme, Ui, pos2,
    vec2,
};

use crate::models::{
    BlueprintCategory, GameTargetRule, RustCodeSnippet, ScriptMode, TargetScope,
    VisualScriptBlueprint, all_rust_code_snippets, all_starter_custom_tiles,
    all_visual_script_blueprints,
};
use crate::ui::theme::{
    ACCENT_PRIMARY, ACCENT_PRIMARY_TINT, BORDER_STRONG, BORDER_SUBTLE, CORNER_RADIUS_MD_PX,
    CORNER_RADIUS_PILL_PX, CORNER_RADIUS_SM_PX, FONT_SIZE_BODY_PX, FONT_SIZE_HEADING_PX,
    FONT_SIZE_SMALL_PX, INK_ON_ACCENT, SURFACE_ELEVATED, SURFACE_HOVER, SURFACE_PANEL, TEXT_MUTED,
    TEXT_PRIMARY, build_styled_button, font_family_semibold, rich_bold, rich_semibold,
    truncate_display_text,
};

const MODAL_WIDTH_PX: f32 = 780.0;
pub(super) const MODAL_BODY_HEIGHT_PX: f32 = 426.0;
pub(super) const FOOTER_HEIGHT_PX: f32 = 40.0;
const LEFT_COLUMN_WIDTH_PX: f32 = 266.0;
const ACCENT_BAR_WIDTH_PX: f32 = 3.0;
const CARD_TITLE_MAX_CHARS: usize = 30;

/// Active top-level gallery tab inside `BlueprintsModal`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlueprintsModalTab {
    #[default]
    VisualBlueprints,
    StarterCustomTiles,
    RustSnippets,
}

/// Persistent UI state for the shared Blueprints, Starter Tiles, and Rust Snippets gallery modal.
#[derive(Debug, Clone, Default)]
pub struct BlueprintsModalState {
    pub is_open: bool,
    pub active_tab: BlueprintsModalTab,
    pub search_query: String,
    pub selected_category: Option<BlueprintCategory>,
    pub selected_visual_blueprint_id: Option<String>,
    pub selected_starter_tile_id: Option<String>,
    pub selected_rust_snippet_id: Option<String>,
    pub draft_script_name: String,
    pub is_selected_game_scope: bool,
    pub selected_kill_switch_key: Option<KeyCode>,
    should_focus_search: bool,
    load_confirm_snippet_id: Option<String>,
    load_confirm_armed_at_seconds: Option<f64>,
}

impl BlueprintsModalState {
    /// Opens the modal on `tab`, resets search and Kill-Switch defaults, and focuses the search bar.
    pub fn open(&mut self, tab: BlueprintsModalTab) {
        self.is_open = true;
        self.active_tab = tab;
        self.search_query.clear();
        self.selected_category = None;
        self.selected_kill_switch_key = None;
        self.should_focus_search = true;
        self.clear_load_overwrite_confirm();
        self.sync_default_selection_for_active_tab();
    }

    /// Closes the modal and clears transient focus and confirmation state.
    pub fn close(&mut self) {
        self.is_open = false;
        self.should_focus_search = false;
        self.clear_load_overwrite_confirm();
    }

    pub(super) fn clear_load_overwrite_confirm(&mut self) {
        self.load_confirm_snippet_id = None;
        self.load_confirm_armed_at_seconds = None;
    }

    pub(super) fn arm_load_overwrite_confirm(&mut self, snippet_id: &str, now_seconds: f64) {
        self.load_confirm_snippet_id = Some(snippet_id.to_string());
        self.load_confirm_armed_at_seconds = Some(now_seconds);
    }

    pub(super) fn load_confirm_timestamp_for(&self, snippet_id: &str) -> Option<f64> {
        if self.load_confirm_snippet_id.as_deref() == Some(snippet_id) {
            return self.load_confirm_armed_at_seconds;
        }
        None
    }

    pub(super) fn sync_default_selection_for_active_tab(&mut self) {
        match self.active_tab {
            BlueprintsModalTab::VisualBlueprints => {
                if let Some(first_blueprint) = all_visual_script_blueprints().first() {
                    self.select_visual_blueprint(first_blueprint);
                }
            }
            BlueprintsModalTab::StarterCustomTiles => {
                if let Some(first_tile) = all_starter_custom_tiles().first() {
                    self.selected_starter_tile_id = Some(first_tile.id.to_string());
                }
            }
            BlueprintsModalTab::RustSnippets => {
                if let Some(first_snippet) = all_rust_code_snippets().first() {
                    self.select_rust_snippet(first_snippet);
                }
            }
        }
    }

    pub(super) fn select_visual_blueprint(&mut self, blueprint: &VisualScriptBlueprint) {
        self.selected_visual_blueprint_id = Some(blueprint.id.to_string());
        self.draft_script_name = blueprint.name.to_string();
        self.is_selected_game_scope = !blueprint.recommended_global;
        self.clear_load_overwrite_confirm();
    }

    pub(super) fn select_rust_snippet(&mut self, snippet: &RustCodeSnippet) {
        self.selected_rust_snippet_id = Some(snippet.id.to_string());
        if snippet.is_full_script {
            self.draft_script_name = snippet.name.to_string();
            self.is_selected_game_scope = true;
        }
        self.clear_load_overwrite_confirm();
    }

    pub(super) fn target_scope_from_form(&self) -> TargetScope {
        if self.is_selected_game_scope {
            TargetScope::SelectedGame(GameTargetRule::default())
        } else {
            TargetScope::Global
        }
    }
}

/// Actions emitted when the user instantiates a blueprint, adds a starter tile, or inserts Rust code.
#[derive(Debug, Clone)]
pub enum BlueprintsModalAction {
    CreateVisualBlueprint {
        blueprint_id: String,
        name: String,
        target_scope: TargetScope,
        kill_switch_key: Option<KeyCode>,
    },
    AddStarterCustomTile {
        tile_id: String,
        should_insert_into_active_script: bool,
    },
    InsertRustSnippet {
        snippet_id: String,
        is_full_script: bool,
    },
    CreateRustBlueprintScript {
        snippet_id: String,
        name: String,
        target_scope: TargetScope,
        kill_switch_key: Option<KeyCode>,
    },
}

/// Renders the 2-column Forge Slate Blueprints, Starter Tiles, and Rust Snippets gallery modal.
pub fn render_blueprints_modal(
    egui_context: &egui::Context,
    state: &mut BlueprintsModalState,
    active_script_mode: Option<ScriptMode>,
    existing_custom_block_count: usize,
    actions: &mut Vec<BlueprintsModalAction>,
) {
    if !state.is_open {
        return;
    }

    let did_press_escape =
        egui_context.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    if did_press_escape {
        state.close();
        return;
    }

    let modal_frame = Frame::NONE
        .fill(SURFACE_PANEL)
        .stroke(Stroke::new(1.0, BORDER_STRONG))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_MD_PX))
        .shadow(egui_context.style_of(Theme::Dark).visuals.window_shadow)
        .inner_margin(Margin::same(16));

    let modal_response = Modal::new(Id::unique("clickforge_blueprints_gallery_modal"))
        .frame(modal_frame)
        .show(egui_context, |ui| {
            ui.set_width(MODAL_WIDTH_PX);
            render_modal_header_and_tabs(ui, state);
            if !state.is_open {
                return;
            }
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);

            match state.active_tab {
                BlueprintsModalTab::VisualBlueprints => {
                    visual_tabs::render_visual_blueprints_tab(ui, state, actions);
                }
                BlueprintsModalTab::StarterCustomTiles => {
                    visual_tabs::render_starter_tiles_tab(
                        ui,
                        state,
                        active_script_mode,
                        existing_custom_block_count,
                        actions,
                    );
                }
                BlueprintsModalTab::RustSnippets => {
                    rust_tab::render_rust_snippets_tab(ui, state, active_script_mode, actions);
                }
            }
        });

    if modal_response.should_close() {
        state.close();
    }
}

fn render_modal_header_and_tabs(ui: &mut Ui, state: &mut BlueprintsModalState) {
    ui.horizontal(|ui| {
        ui.label(rich_bold(
            "Blueprints & Snippets",
            FONT_SIZE_HEADING_PX,
            TEXT_PRIMARY,
        ));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .button("Close")
                .on_hover_text("Close gallery (Esc)")
                .clicked()
            {
                state.close();
            }
        });
    });

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let visual_count = all_visual_script_blueprints().len();
        let starter_count = all_starter_custom_tiles().len();
        let rust_count = all_rust_code_snippets().len();
        let tab_specs = [
            (
                BlueprintsModalTab::VisualBlueprints,
                format!("Visual Blueprints ({visual_count})"),
            ),
            (
                BlueprintsModalTab::StarterCustomTiles,
                format!("Starter Tiles ({starter_count})"),
            ),
            (
                BlueprintsModalTab::RustSnippets,
                format!("Rust Snippets ({rust_count})"),
            ),
        ];

        for (tab_kind, tab_label) in tab_specs {
            let is_active = state.active_tab == tab_kind;
            let (fill_color, border_color, ink_color) = if is_active {
                (ACCENT_PRIMARY, ACCENT_PRIMARY, INK_ON_ACCENT)
            } else {
                (SURFACE_ELEVATED, BORDER_SUBTLE, TEXT_PRIMARY)
            };
            let button = build_styled_button(
                rich_semibold(tab_label, FONT_SIZE_SMALL_PX, ink_color),
                fill_color,
                border_color,
                CORNER_RADIUS_SM_PX,
                vec2(0.0, 26.0),
            );
            if ui.add(button).clicked() && state.active_tab != tab_kind {
                state.active_tab = tab_kind;
                state.clear_load_overwrite_confirm();
                state.sync_default_selection_for_active_tab();
            }
        }

        ui.add_space(6.0);
        let search_response = ui.add(
            TextEdit::singleline(&mut state.search_query)
                .id_salt("blueprints_modal_search_input")
                .desired_width(ui.available_width())
                .hint_text("Filter by name, key, or summary..."),
        );
        if state.should_focus_search {
            search_response.request_focus();
            state.should_focus_search = false;
        }
    });
}

pub(super) fn render_two_column_body(
    ui: &mut Ui,
    state: &mut BlueprintsModalState,
    render_left: impl FnOnce(&mut Ui, &mut BlueprintsModalState),
    render_right: impl FnOnce(&mut Ui, &mut BlueprintsModalState),
) {
    let total_width_px = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(total_width_px, MODAL_BODY_HEIGHT_PX),
        Layout::left_to_right(Align::Min),
        |ui| {
            ui.allocate_ui_with_layout(
                vec2(LEFT_COLUMN_WIDTH_PX, MODAL_BODY_HEIGHT_PX),
                Layout::top_down(Align::Min),
                |left_ui| render_left(left_ui, state),
            );
            ui.separator();
            let right_width_px = ui.available_width().max(260.0);
            ui.allocate_ui_with_layout(
                vec2(right_width_px, MODAL_BODY_HEIGHT_PX),
                Layout::top_down(Align::Min),
                |right_ui| render_right(right_ui, state),
            );
        },
    );
}

pub(super) fn render_catalog_list_card(
    ui: &mut Ui,
    title: &str,
    badge_text: &str,
    badge_palette: (Color32, Color32, Color32),
    left_swatch_color: Option<Color32>,
    is_selected: bool,
) -> bool {
    let card_width_px = ui.available_width().max(180.0);
    let (card_rect, response) = ui.allocate_exact_size(vec2(card_width_px, 46.0), Sense::click());
    let is_hovered = response.hovered();
    let (fill_color, border_color) = if is_selected {
        (SURFACE_HOVER, ACCENT_PRIMARY)
    } else if is_hovered {
        (SURFACE_HOVER, BORDER_STRONG)
    } else {
        (SURFACE_ELEVATED, BORDER_SUBTLE)
    };

    let painter = ui
        .painter()
        .with_clip_rect(card_rect.intersect(ui.clip_rect()));
    painter.rect(
        card_rect,
        CornerRadius::same(CORNER_RADIUS_SM_PX),
        fill_color,
        Stroke::new(1.0, border_color),
        StrokeKind::Inside,
    );

    if let Some(swatch_color) = left_swatch_color {
        let swatch_rect = Rect::from_min_max(
            pos2(card_rect.min.x + 1.0, card_rect.min.y + 4.0),
            pos2(card_rect.min.x + 5.0, card_rect.max.y - 4.0),
        );
        painter.rect_filled(swatch_rect, CornerRadius::same(2), swatch_color);
    } else if is_selected {
        let accent_rect = Rect::from_min_max(
            pos2(card_rect.min.x + 1.0, card_rect.min.y + 4.0),
            pos2(
                card_rect.min.x + 1.0 + ACCENT_BAR_WIDTH_PX,
                card_rect.max.y - 4.0,
            ),
        );
        painter.rect_filled(accent_rect, CornerRadius::same(2), ACCENT_PRIMARY);
    }

    let text_left_x_px = card_rect.min.x + 12.0;
    let display_title = truncate_display_text(title, CARD_TITLE_MAX_CHARS);
    painter.text(
        pos2(text_left_x_px, card_rect.min.y + 15.0),
        Align2::LEFT_CENTER,
        display_title,
        FontId::new(FONT_SIZE_SMALL_PX + 0.5, font_family_semibold()),
        TEXT_PRIMARY,
    );

    let (badge_fill, badge_ink, badge_border) = badge_palette;
    let badge_font = FontId::new(FONT_SIZE_SMALL_PX - 1.5, font_family_semibold());
    let badge_galley = painter.layout_no_wrap(badge_text.to_string(), badge_font, badge_ink);
    let badge_rect = Rect::from_min_size(
        pos2(text_left_x_px, card_rect.max.y - 20.0),
        vec2(badge_galley.size().x + 10.0, 15.0),
    );
    painter.rect(
        badge_rect,
        CornerRadius::same(CORNER_RADIUS_PILL_PX),
        badge_fill,
        Stroke::new(1.0, badge_border),
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(
            badge_rect.min.x + 5.0,
            badge_rect.center().y - badge_galley.size().y * 0.5,
        ),
        badge_galley,
        badge_ink,
    );

    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if title.chars().count() > CARD_TITLE_MAX_CHARS {
        return response.on_hover_text(title).clicked();
    }
    response.clicked()
}

pub(super) fn render_empty_filter_box(
    ui: &mut Ui,
    state: &mut BlueprintsModalState,
    has_category: bool,
) {
    Frame::NONE
        .fill(SURFACE_ELEVATED)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.label(
                RichText::new("No items match your active filter.")
                    .size(FONT_SIZE_SMALL_PX)
                    .color(TEXT_MUTED),
            );
            ui.add_space(6.0);
            let clear_button = Button::new(rich_semibold(
                "Clear Filters",
                FONT_SIZE_SMALL_PX,
                ACCENT_PRIMARY,
            ))
            .fill(ACCENT_PRIMARY_TINT)
            .stroke(Stroke::new(1.0, ACCENT_PRIMARY));
            if ui.add(clear_button).clicked() {
                state.search_query.clear();
                if has_category {
                    state.selected_category = None;
                }
                state.should_focus_search = true;
            }
        });
}

pub(super) fn render_no_selection_placeholder(ui: &mut Ui, message: &str) {
    Frame::NONE
        .fill(SURFACE_ELEVATED)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.label(
                RichText::new(message)
                    .size(FONT_SIZE_BODY_PX)
                    .color(TEXT_MUTED),
            );
        });
}

pub(super) fn primary_cta_colors(is_enabled: bool) -> (Color32, Color32) {
    if is_enabled {
        (ACCENT_PRIMARY, INK_ON_ACCENT)
    } else {
        (SURFACE_ELEVATED, TEXT_MUTED)
    }
}
