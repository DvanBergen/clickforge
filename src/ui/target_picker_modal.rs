mod row_builder;

use egui::{
    Align, Align2, Button, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Key, Layout,
    Margin, Modal, Modifiers, Painter, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind,
    TextEdit, Ui, pos2, vec2,
};

use crate::models::{ActiveWindowSnapshot, GameTargetRule, RunningProcessEntry, TargetMatchMode};
use crate::ui::theme::{
    ACCENT_PRIMARY, BORDER_STRONG, BORDER_SUBTLE, CORNER_RADIUS_MD_PX, CORNER_RADIUS_PILL_PX,
    CORNER_RADIUS_SM_PX, FONT_SIZE_BODY_PX, FONT_SIZE_HEADING_PX, FONT_SIZE_SMALL_PX,
    INK_ON_ACCENT, SURFACE_ELEVATED, SURFACE_HOVER, SURFACE_PANEL, TEXT_MUTED, TEXT_PRIMARY,
    font_family_semibold, rich_bold, rich_semibold,
};

use row_builder::{
    BADGE_ACCENT, BadgePalette, PickerRowItem, SELF_APP_TOOLTIP, build_active_tab_rows,
};

const PICKER_MODAL_WIDTH_PX: f32 = 780.0;
const PICKER_LIST_HEIGHT_PX: f32 = 340.0;
const WINDOW_ROW_HEIGHT_PX: f32 = 54.0;
const PROCESS_ROW_HEIGHT_PX: f32 = 52.0;
const ROW_GAP_Y_PX: f32 = 4.0;
const ACCENT_BAR_WIDTH_PX: f32 = 3.0;
const ROW_PADDING_X_PX: f32 = 12.0;
const BADGE_PADDING_X_PX: f32 = 7.0;
const BADGE_HEIGHT_PX: f32 = 19.0;
const EMPTY_MIN_HEIGHT_PX: f32 = 110.0;

/// Active tab inside the Cheat Engine style target picker dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TargetPickerTab {
    #[default]
    WindowsAndGames,
    Processes,
}

/// Persistent UI state for the target picker modal.
#[derive(Debug, Clone, Default)]
pub struct TargetPickerState {
    pub is_open: bool,
    pub active_tab: TargetPickerTab,
    pub search_query: String,
    pub match_mode: TargetMatchMode,
    pub selected_window_identity: Option<WindowSelectionIdentity>,
    pub selected_process_pid: Option<u32>,
    pub is_games_only_enabled: bool,
    should_focus_search: bool,
    last_scroll_offset_y_px: f32,
    last_viewport_height_px: f32,
}

/// Stable identity key used to retain window selection across live refreshes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowSelectionIdentity {
    pub window_id: Option<u64>,
    pub app_id: String,
    pub title: String,
}

impl WindowSelectionIdentity {
    pub(super) fn from_snapshot(window: &ActiveWindowSnapshot) -> Self {
        Self {
            window_id: window.window_id,
            app_id: window.app_id.clone(),
            title: window.title.clone(),
        }
    }
}

impl TargetPickerState {
    /// Opens the modal, clears stale search and prior selections, and focuses the search bar.
    pub fn open(&mut self) {
        self.is_open = true;
        self.search_query.clear();
        self.selected_window_identity = None;
        self.selected_process_pid = None;
        self.should_focus_search = true;
        self.last_scroll_offset_y_px = 0.0;
        self.last_viewport_height_px = 0.0;
    }

    fn close(&mut self) {
        self.is_open = false;
        self.should_focus_search = false;
    }
}

/// Actions emitted when the user interacts with the target picker modal.
#[derive(Debug, Clone)]
pub enum TargetPickerAction {
    RefreshTargets,
    AttachTargetRule(GameTargetRule),
    SetScopeGlobal,
}

/// Renders the 2-tab Cheat Engine style target picker modal when open.
pub fn render_target_picker_modal(
    egui_context: &egui::Context,
    picker_state: &mut TargetPickerState,
    open_windows: &[ActiveWindowSnapshot],
    running_processes: &[RunningProcessEntry],
    emitted_actions: &mut Vec<TargetPickerAction>,
) {
    if !picker_state.is_open {
        return;
    }

    let (is_escape, is_refresh, is_enter, step_delta) = egui_context.input_mut(|input| {
        let down = input.consume_key(Modifiers::NONE, Key::ArrowDown);
        let up = input.consume_key(Modifiers::NONE, Key::ArrowUp);
        let delta = i8::from(down) - i8::from(up);
        let escape = input.consume_key(Modifiers::NONE, Key::Escape);
        let refresh = input.consume_key(Modifiers::NONE, Key::F5);
        (
            escape,
            refresh,
            input.key_pressed(Key::Enter),
            delta as isize,
        )
    });
    if is_escape {
        picker_state.close();
        return;
    }
    if is_refresh {
        emitted_actions.push(TargetPickerAction::RefreshTargets);
    }

    let modal_frame = Frame::NONE
        .fill(SURFACE_PANEL)
        .stroke(Stroke::new(1.0, BORDER_STRONG))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_MD_PX))
        .shadow(
            egui_context
                .style_of(egui::Theme::Dark)
                .visuals
                .window_shadow,
        )
        .inner_margin(Margin::same(16));

    let modal_response = Modal::new(Id::unique("target_picker_modal"))
        .frame(modal_frame)
        .show(egui_context, |ui| {
            ui.set_width(PICKER_MODAL_WIDTH_PX);
            render_top_bar(
                ui,
                picker_state,
                open_windows.len(),
                running_processes.len(),
                emitted_actions,
            );
            if !picker_state.is_open {
                return;
            }
            ui.add_space(8.0);

            let active_rows = build_active_tab_rows(picker_state, open_windows, running_processes);
            let stepped_row_index = if step_delta != 0 {
                step_row_selection(picker_state, &active_rows, step_delta)
            } else {
                None
            };

            let double_clicked = render_row_list(
                ui,
                picker_state,
                &active_rows,
                stepped_row_index,
                running_processes,
                emitted_actions,
            );
            let mut candidate = active_rows
                .iter()
                .find(|row| !row.is_self_app && row.is_selected(picker_state))
                .map(|row| row.build_rule(running_processes, picker_state.match_mode));

            let confirmed =
                double_clicked.or_else(|| if is_enter { candidate.take() } else { None });
            if let Some(attached_rule) = confirmed {
                emitted_actions.push(TargetPickerAction::AttachTargetRule(attached_rule));
                picker_state.close();
                return;
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            render_bottom_controls(ui, picker_state, candidate, emitted_actions);
        });

    if modal_response.should_close() {
        picker_state.close();
    }
}

fn step_row_selection(
    state: &mut TargetPickerState,
    rows: &[PickerRowItem<'_>],
    delta: isize,
) -> Option<usize> {
    let selectable_indices: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter_map(|(row_index, row)| (!row.is_self_app).then_some(row_index))
        .collect();
    if selectable_indices.is_empty() {
        return None;
    }

    let last_slot = selectable_indices.len().saturating_sub(1);
    let current_slot = selectable_indices
        .iter()
        .position(|row_index| rows[*row_index].is_selected(state));
    let next_slot = match current_slot {
        None if delta >= 0 => 0,
        None => last_slot,
        Some(slot_index) if delta >= 0 => slot_index.saturating_add(1).min(last_slot),
        Some(slot_index) => slot_index.saturating_sub(1),
    };
    let target_row_index = selectable_indices[next_slot];
    rows[target_row_index].select_in(state);
    Some(target_row_index)
}

fn render_top_bar(
    ui: &mut Ui,
    picker_state: &mut TargetPickerState,
    window_count: usize,
    process_count: usize,
    emitted_actions: &mut Vec<TargetPickerAction>,
) {
    ui.horizontal(|ui| {
        ui.label(rich_bold(
            "Attach Process / Window",
            FONT_SIZE_HEADING_PX,
            TEXT_PRIMARY,
        ));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .button("Close")
                .on_hover_text("Close dialog (Esc)")
                .clicked()
            {
                picker_state.close();
            }
            let refresh_tooltip = "Rescan open compositor windows and /proc processes (F5)";
            if ui
                .button("Refresh")
                .on_hover_text(refresh_tooltip)
                .clicked()
            {
                emitted_actions.push(TargetPickerAction::RefreshTargets);
            }
        });
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let windows_label = format!("Windows / Games ({window_count})");
        let processes_label = format!("Processes ({process_count})");
        for (tab_kind, label_text) in [
            (TargetPickerTab::WindowsAndGames, windows_label),
            (TargetPickerTab::Processes, processes_label),
        ] {
            let is_active = picker_state.active_tab == tab_kind;
            let (fill, border, ink) = if is_active {
                (ACCENT_PRIMARY, ACCENT_PRIMARY, INK_ON_ACCENT)
            } else {
                (SURFACE_ELEVATED, BORDER_SUBTLE, TEXT_PRIMARY)
            };
            let button = Button::new(rich_semibold(label_text, FONT_SIZE_BODY_PX, ink))
                .fill(fill)
                .stroke(Stroke::new(1.0, border));
            if ui.add(button).clicked() && picker_state.active_tab != tab_kind {
                picker_state.active_tab = tab_kind;
                picker_state.last_scroll_offset_y_px = 0.0;
            }
        }

        ui.add_space(6.0);
        let is_games_only = picker_state.is_games_only_enabled;
        let (fill, ink, border) = if is_games_only {
            BADGE_ACCENT
        } else {
            (SURFACE_ELEVATED, TEXT_MUTED, BORDER_SUBTLE)
        };
        let games_chip = Button::new(rich_semibold("Games Only", FONT_SIZE_SMALL_PX, ink))
            .fill(fill)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX));
        let games_tooltip = "Filter to Steam, Proton, Wine, and Windows .exe targets";
        if ui.add(games_chip).on_hover_text(games_tooltip).clicked() {
            picker_state.is_games_only_enabled = !is_games_only;
        }

        ui.add_space(4.0);
        let search = TextEdit::singleline(&mut picker_state.search_query)
            .id_salt("target_picker_search_input")
            .desired_width(ui.available_width())
            .hint_text("Filter title, app_id, .exe, Steam ID, or PID...");
        let response = ui.add(search);
        if picker_state.should_focus_search {
            response.request_focus();
            picker_state.should_focus_search = false;
        }
    });
}

fn render_row_list(
    ui: &mut Ui,
    picker_state: &mut TargetPickerState,
    active_rows: &[PickerRowItem<'_>],
    stepped_row_index: Option<usize>,
    running_processes: &[RunningProcessEntry],
    emitted_actions: &mut Vec<TargetPickerAction>,
) -> Option<GameTargetRule> {
    let is_windows_tab = picker_state.active_tab == TargetPickerTab::WindowsAndGames;
    if active_rows.is_empty() {
        render_empty_state(ui, picker_state, is_windows_tab, emitted_actions);
        return None;
    }

    let (scroll_salt, row_height_px) = if is_windows_tab {
        ("target_picker_windows_scroll", WINDOW_ROW_HEIGHT_PX)
    } else {
        ("target_picker_processes_scroll", PROCESS_ROW_HEIGHT_PX)
    };
    let desired_scroll_offset_y_px = stepped_row_index.and_then(|row_index| {
        compute_scroll_offset_for_row(
            row_index,
            row_height_px,
            picker_state.last_scroll_offset_y_px,
            picker_state.last_viewport_height_px,
        )
    });
    let mut double_clicked_rule: Option<GameTargetRule> = None;

    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = ROW_GAP_Y_PX;
        let mut scroll_area = ScrollArea::vertical()
            .id_salt(scroll_salt)
            .max_height(PICKER_LIST_HEIGHT_PX)
            .auto_shrink([false, false]);
        if let Some(target_offset_y_px) = desired_scroll_offset_y_px {
            scroll_area = scroll_area.vertical_scroll_offset(target_offset_y_px);
        }

        let scroll_output =
            scroll_area.show_rows(ui, row_height_px, active_rows.len(), |ui, row_range| {
                for row_item in &active_rows[row_range] {
                    let is_selected = row_item.is_selected(picker_state);
                    let response = paint_picker_row(ui, row_item, row_height_px, is_selected);
                    if row_item.is_self_app {
                        continue;
                    }
                    if response.clicked() {
                        row_item.select_in(picker_state);
                    }
                    if response.double_clicked() {
                        let mode = picker_state.match_mode;
                        double_clicked_rule = Some(row_item.build_rule(running_processes, mode));
                    }
                }
            });
        picker_state.last_scroll_offset_y_px = scroll_output.state.clamped_offset().y;
        picker_state.last_viewport_height_px = scroll_output.inner_rect.height();
    });

    double_clicked_rule
}

fn compute_scroll_offset_for_row(
    target_row_index: usize,
    row_height_px: f32,
    current_offset_y_px: f32,
    last_viewport_height_px: f32,
) -> Option<f32> {
    let viewport_height_px = if last_viewport_height_px > 1.0 {
        last_viewport_height_px
    } else {
        PICKER_LIST_HEIGHT_PX
    };
    let row_stride_px = row_height_px + ROW_GAP_Y_PX;
    let row_top_y_px = (target_row_index as f32) * row_stride_px;
    let row_bottom_y_px = row_top_y_px + row_height_px;
    if row_top_y_px < current_offset_y_px {
        return Some(row_top_y_px);
    }
    if row_bottom_y_px > current_offset_y_px + viewport_height_px {
        return Some((row_bottom_y_px - viewport_height_px).max(0.0));
    }
    None
}

fn paint_picker_row(
    ui: &mut Ui,
    row_item: &PickerRowItem<'_>,
    row_height_px: f32,
    is_selected: bool,
) -> egui::Response {
    let row_size = vec2(ui.available_width().max(120.0), row_height_px);
    let sense = if row_item.is_self_app {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (row_rect, response) = ui.allocate_exact_size(row_size, sense);
    let is_hovered = response.hovered();
    let (fill, border) = if row_item.is_self_app {
        (SURFACE_PANEL, BORDER_SUBTLE)
    } else if is_selected {
        (SURFACE_HOVER, ACCENT_PRIMARY)
    } else if is_hovered {
        (SURFACE_HOVER, BORDER_STRONG)
    } else {
        (SURFACE_ELEVATED, BORDER_SUBTLE)
    };

    let viewport_clip = ui.clip_rect();
    let painter = ui
        .painter()
        .with_clip_rect(row_rect.intersect(viewport_clip));
    let radius = CornerRadius::same(CORNER_RADIUS_SM_PX);
    painter.rect(
        row_rect,
        radius,
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if is_selected && !row_item.is_self_app {
        let bar_left_x_px = row_rect.min.x + 1.0;
        let bar_rect = Rect::from_min_max(
            pos2(bar_left_x_px, row_rect.min.y + 4.0),
            pos2(bar_left_x_px + ACCENT_BAR_WIDTH_PX, row_rect.max.y - 4.0),
        );
        painter.rect_filled(bar_rect, CornerRadius::same(2), ACCENT_PRIMARY);
    }

    let top_y_px = row_rect.min.y + 17.5;
    let bottom_y_px = row_rect.max.y - 14.5;
    let badges_width_px = paint_right_badges(&painter, row_rect, top_y_px, &row_item.badges);
    let left_x_px = row_rect.min.x + ROW_PADDING_X_PX;
    let title_max_x_px =
        (row_rect.max.x - ROW_PADDING_X_PX - badges_width_px - 10.0).max(left_x_px + 40.0);
    let title_bounds = Rect::from_min_max(
        pos2(left_x_px, row_rect.min.y),
        pos2(title_max_x_px, row_rect.max.y),
    );
    let title_ink = if row_item.is_self_app {
        TEXT_MUTED
    } else {
        TEXT_PRIMARY
    };
    let title_font = FontId::new(FONT_SIZE_BODY_PX, font_family_semibold());
    ui.painter()
        .with_clip_rect(title_bounds.intersect(viewport_clip))
        .text(
            pos2(left_x_px, top_y_px),
            Align2::LEFT_CENTER,
            &row_item.title,
            title_font,
            title_ink,
        );

    let subtitle_font = FontId::monospace(FONT_SIZE_SMALL_PX);
    painter.text(
        pos2(left_x_px, bottom_y_px),
        Align2::LEFT_CENTER,
        &row_item.subtitle,
        subtitle_font,
        TEXT_MUTED,
    );

    let cursor_icon = if row_item.is_self_app {
        CursorIcon::NotAllowed
    } else {
        CursorIcon::PointingHand
    };
    let response = response.on_hover_cursor(cursor_icon);
    if row_item.is_self_app {
        return response.on_hover_text(SELF_APP_TOOLTIP);
    }
    if let Some(tooltip_text) = row_item.hover_tooltip.as_deref() {
        return response.on_hover_text(tooltip_text);
    }
    response
}

fn paint_right_badges(
    painter: &Painter,
    row_rect: Rect,
    center_y_px: f32,
    badges: &[(String, BadgePalette)],
) -> f32 {
    if badges.is_empty() {
        return 0.0;
    }
    let badge_font = FontId::new(FONT_SIZE_SMALL_PX - 1.0, font_family_semibold());
    let start_right_x_px = row_rect.max.x - ROW_PADDING_X_PX;
    let mut cursor_x_px = start_right_x_px;
    let radius = CornerRadius::same(CORNER_RADIUS_SM_PX);
    let half_height_px = BADGE_HEIGHT_PX * 0.5;

    for (label_text, (fill, ink, border)) in badges {
        let galley = painter.layout_no_wrap(label_text.clone(), badge_font.clone(), *ink);
        let pill_width_px = galley.size().x + BADGE_PADDING_X_PX * 2.0;
        let pill_rect = Rect::from_min_max(
            pos2(cursor_x_px - pill_width_px, center_y_px - half_height_px),
            pos2(cursor_x_px, center_y_px + half_height_px),
        );
        painter.rect(
            pill_rect,
            radius,
            *fill,
            Stroke::new(1.0, *border),
            StrokeKind::Inside,
        );
        let text_x_px = pill_rect.min.x + BADGE_PADDING_X_PX;
        let text_y_px = center_y_px - galley.size().y * 0.5;
        painter.galley(pos2(text_x_px, text_y_px), galley, *ink);
        cursor_x_px -= pill_width_px + 6.0;
    }
    (start_right_x_px - cursor_x_px).max(0.0)
}

fn render_empty_state(
    ui: &mut Ui,
    picker_state: &mut TargetPickerState,
    is_windows_tab: bool,
    emitted_actions: &mut Vec<TargetPickerAction>,
) {
    let has_filters =
        picker_state.is_games_only_enabled || !picker_state.search_query.trim().is_empty();
    let (switch_label, alternate_tab) = if is_windows_tab {
        ("Switch to Processes Tab", TargetPickerTab::Processes)
    } else {
        ("Switch to Windows Tab", TargetPickerTab::WindowsAndGames)
    };
    let message = if has_filters {
        "No targets match your active search or Games Only filter."
    } else if is_windows_tab {
        "No open compositor windows detected."
    } else {
        "No running processes detected."
    };

    Frame::NONE
        .fill(SURFACE_ELEVATED)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_min_size(vec2(ui.available_width(), EMPTY_MIN_HEIGHT_PX));
            ui.vertical_centered(|ui| {
                ui.add_space(10.0);
                ui.label(
                    RichText::new(message)
                        .size(FONT_SIZE_BODY_PX)
                        .color(TEXT_MUTED),
                );
                ui.add_space(12.0);
                let row_width_px = if has_filters { 390.0 } else { 280.0 };
                ui.horizontal(|ui| {
                    ui.add_space(((ui.available_width() - row_width_px) * 0.5).max(0.0));
                    if render_action_chip(ui, "Refresh List", false) {
                        emitted_actions.push(TargetPickerAction::RefreshTargets);
                    }
                    if render_action_chip(ui, switch_label, false) {
                        picker_state.active_tab = alternate_tab;
                        picker_state.last_scroll_offset_y_px = 0.0;
                    }
                    if has_filters && render_action_chip(ui, "Clear Filters", true) {
                        picker_state.is_games_only_enabled = false;
                        picker_state.search_query.clear();
                        picker_state.should_focus_search = true;
                    }
                });
            });
        });
}

fn render_action_chip(ui: &mut Ui, label_text: &str, is_accent: bool) -> bool {
    let (fill, ink, border) = if is_accent {
        BADGE_ACCENT
    } else {
        (SURFACE_PANEL, TEXT_PRIMARY, BORDER_STRONG)
    };
    let button = Button::new(rich_semibold(label_text, FONT_SIZE_SMALL_PX, ink))
        .fill(fill)
        .stroke(Stroke::new(1.0, border));
    ui.add(button).clicked()
}

fn render_bottom_controls(
    ui: &mut Ui,
    picker_state: &mut TargetPickerState,
    candidate_rule: Option<GameTargetRule>,
    emitted_actions: &mut Vec<TargetPickerAction>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(rich_semibold(
            "Matching Strategy:",
            FONT_SIZE_SMALL_PX,
            TEXT_MUTED,
        ));
        let mode = &mut picker_state.match_mode;
        ui.radio_value(
            mode,
            TargetMatchMode::PersistentAppAndTitle,
            "Persistent: App/Exe + Window Title",
        );
        ui.radio_value(
            mode,
            TargetMatchMode::StrictPid,
            "Strict PID (Current Instance Only)",
        );
    });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let global_button =
            Button::new(RichText::new("Switch to Global Scope").size(FONT_SIZE_SMALL_PX))
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::new(1.0, BORDER_SUBTLE));
        if ui.add(global_button).clicked() {
            emitted_actions.push(TargetPickerAction::SetScopeGlobal);
            picker_state.close();
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let attach_text =
                rich_semibold("Attach Selected Target", FONT_SIZE_BODY_PX, INK_ON_ACCENT);
            let attach_button = Button::new(attach_text)
                .fill(ACCENT_PRIMARY)
                .stroke(Stroke::NONE);
            let response = ui
                .add_enabled(candidate_rule.is_some(), attach_button)
                .on_hover_text("Attach the highlighted target (Enter)");
            if response.clicked()
                && let Some(selected_rule) = candidate_rule
            {
                emitted_actions.push(TargetPickerAction::AttachTargetRule(selected_rule));
                picker_state.close();
            }
            if ui.button("Cancel").clicked() {
                picker_state.close();
            }
        });
    });
}
