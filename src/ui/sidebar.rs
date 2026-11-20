mod new_script_modal;
mod script_row;

use std::collections::{HashMap, HashSet};

use clickforge_sdk::KeyCode;
use egui::{
    Align, Checkbox, Color32, CornerRadius, CursorIcon, FontId, Frame, Layout, Margin, Rect,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::models::{
    CoordinatorSnapshot, CustomBlockDefinition, ScriptDocument, ScriptExecutionPhase, TargetScope,
};
use crate::storage::AppSettings;
use crate::ui::app::WorkbenchTab;
use crate::ui::blueprints_modal::BlueprintsModalTab;
use crate::ui::theme::{
    ACCENT_PRIMARY, ACCENT_PRIMARY_TINT, BG_CANVAS, BORDER_STRONG, BORDER_SUBTLE,
    CORNER_RADIUS_PILL_PX, CORNER_RADIUS_SM_PX, FONT_SIZE_HEADING_PX, FONT_SIZE_SMALL_PX,
    STATUS_DANGER, STATUS_DANGER_INK, STATUS_DANGER_TINT, STATUS_INFO_INK, STATUS_RUNNING,
    STATUS_RUNNING_INK, STATUS_RUNNING_TINT, SURFACE_ELEVATED, SURFACE_HOVER, SURFACE_PANEL,
    TEXT_MUTED, TEXT_PRIMARY, build_styled_button, font_family_mono_bold, font_family_semibold,
    paint_status_dot, rich_bold, rich_mono, rich_mono_bold, rich_semibold,
};

pub use new_script_modal::{
    NewScriptModalState, NewScriptTemplateChoice, render_new_script_modal, script_mode_for_template,
};

use script_row::render_script_row;

/// Default sidebar width in logical pixels.
pub const SIDEBAR_DEFAULT_WIDTH_PX: f32 = 246.0;
/// Minimum sidebar width in logical pixels.
pub const SIDEBAR_MIN_WIDTH_PX: f32 = 212.0;
/// Maximum sidebar width in logical pixels.
pub const SIDEBAR_MAX_WIDTH_PX: f32 = 340.0;

const BRAND_MARK_SIZE_PX: f32 = 20.0;
const HEADER_ACTION_BUTTON_HEIGHT_PX: f32 = 32.0;
const HEADER_ACTION_BUTTON_GAP_PX: f32 = 6.0;
const HEADER_NEW_SCRIPT_WIDTH_RATIO: f32 = 0.54;
const HEADER_NEW_SCRIPT_MIN_WIDTH_PX: f32 = 90.0;
const HEADER_BLUEPRINTS_MIN_WIDTH_PX: f32 = 76.0;
const FOOTER_RESERVED_HEIGHT_PX: f32 = 58.0;
const FOOTER_X11_RESERVED_HEIGHT_PX: f32 = 92.0;
const FOOTER_TOP_SPACING_PX: f32 = 4.0;
const FOOTER_DOT_RADIUS_PX: f32 = 3.0;
const FOOTER_QUIT_BUTTON_MIN_WIDTH_PX: f32 = 54.0;
const FOOTER_QUIT_BUTTON_HEIGHT_PX: f32 = 26.0;
const WAYLAND_BG_HINT_TOOLTIP: &str = "Keep on another workspace for background mode.";
const NO_TRAY_TOOLTIP: &str = "System tray service (StatusNotifierWatcher) was not detected.";
const TAB_SEGMENT_HEIGHT_PX: f32 = 30.0;
const TAB_SEGMENT_GAP_PX: f32 = 3.0;
const TAB_ACTIVE_WIDTH_RATIO: f32 = 0.60;
const TAB_LABEL_FONT_SIZE_PX: f32 = 12.5;
const TAB_BADGE_FONT_SIZE_PX: f32 = 10.0;
const TAB_BADGE_HEIGHT_PX: f32 = 17.0;
const TAB_BADGE_PADDING_X_PX: f32 = 5.0;
const TAB_LABEL_TO_BADGE_GAP_PX: f32 = 5.0;
const TAB_INNER_RADIUS_PX: u8 = CORNER_RADIUS_PILL_PX.saturating_sub(3);
const ROW_HOVER_FILL: Color32 = Color32::from_rgb(0x26, 0x2C, 0x39);

pub(crate) type BadgeColors = (Color32, Color32, Color32);

pub(super) const BADGE_RUNNING: BadgeColors =
    (STATUS_RUNNING_TINT, STATUS_RUNNING_INK, STATUS_RUNNING);
pub(crate) const BADGE_ACCENT: BadgeColors = (ACCENT_PRIMARY_TINT, ACCENT_PRIMARY, ACCENT_PRIMARY);
pub(super) const BADGE_DANGER: BadgeColors = (STATUS_DANGER_TINT, STATUS_DANGER_INK, STATUS_DANGER);
pub(super) const BADGE_INFO: BadgeColors = (SURFACE_PANEL, STATUS_INFO_INK, BORDER_STRONG);
const BADGE_MUTED: BadgeColors = (SURFACE_PANEL, TEXT_MUTED, BORDER_SUBTLE);
pub(super) const BADGE_OFF: BadgeColors = (BG_CANVAS, TEXT_MUTED, BORDER_SUBTLE);
pub(crate) const BADGE_HOVER_ACTION: BadgeColors = (SURFACE_HOVER, TEXT_PRIMARY, BORDER_STRONG);

/// User actions emitted by the left script sidebar and New Script modal.
#[derive(Debug, Clone)]
pub enum SidebarAction {
    SelectTab(WorkbenchTab),
    SelectScript(String),
    OpenScriptInEditor(String),
    ToggleScriptEnabled {
        script_id: String,
        is_enabled: bool,
    },
    DuplicateScript(String),
    DeleteScript(String),
    OpenNewScriptModal,
    OpenBlueprintsModal(BlueprintsModalTab),
    CreateScript {
        name: String,
        is_selected_game_scope: bool,
        template_choice: NewScriptTemplateChoice,
        kill_switch_key: Option<KeyCode>,
    },
    SetMinimizeToTray(bool),
    QuitApplication,
}

/// Read-only projection passed into `render_sidebar`.
pub struct SidebarViewModel<'frame> {
    pub active_tab: WorkbenchTab,
    pub scripts: &'frame [ScriptDocument],
    pub last_synced_scripts_by_id: &'frame HashMap<String, ScriptDocument>,
    pub custom_blocks: &'frame [CustomBlockDefinition],
    pub selected_script_id: Option<&'frame str>,
    pub dirty_script_ids: &'frame HashSet<String>,
    pub snapshot: &'frame CoordinatorSnapshot,
    pub settings: &'frame AppSettings,
    pub has_system_tray: bool,
    pub is_wayland_session: bool,
}

/// Renders the full-height left script rail with Active/Editor tabs and grouped scripts.
pub fn render_sidebar(
    ui: &mut Ui,
    view_model: &SidebarViewModel<'_>,
    emitted_actions: &mut Vec<SidebarAction>,
) {
    render_sidebar_header(ui, view_model, emitted_actions);
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);

    let footer_reserved_height_px = if view_model.is_wayland_session {
        FOOTER_RESERVED_HEIGHT_PX
    } else {
        FOOTER_X11_RESERVED_HEIGHT_PX
    };
    let scroll_height_px = (ui.available_height() - footer_reserved_height_px).max(120.0);
    ScrollArea::vertical()
        .id_salt("sidebar_scripts_scroll")
        .max_height(scroll_height_px)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            render_filtered_script_group(ui, "Selected Game", true, view_model, emitted_actions);
            ui.add_space(12.0);
            render_filtered_script_group(ui, "Global", false, view_model, emitted_actions);
        });

    render_sidebar_footer(ui, view_model, emitted_actions);
}

fn render_sidebar_footer(
    ui: &mut Ui,
    view_model: &SidebarViewModel<'_>,
    emitted_actions: &mut Vec<SidebarAction>,
) {
    ui.separator();
    ui.add_space(FOOTER_TOP_SPACING_PX);
    if !view_model.is_wayland_session {
        render_x11_minimize_checkbox(ui, view_model, emitted_actions);
    }
    render_footer_action_row(ui, view_model, emitted_actions);
}

fn render_x11_minimize_checkbox(
    ui: &mut Ui,
    view_model: &SidebarViewModel<'_>,
    emitted_actions: &mut Vec<SidebarAction>,
) {
    let mut minimize_to_tray = view_model.settings.minimize_to_tray_on_close;
    let label = RichText::new("Minimize to tray on close")
        .size(FONT_SIZE_SMALL_PX)
        .color(TEXT_MUTED);
    let tray_checkbox = ui.add_enabled(
        view_model.has_system_tray,
        Checkbox::new(&mut minimize_to_tray, label),
    );
    if tray_checkbox.changed() {
        emitted_actions.push(SidebarAction::SetMinimizeToTray(minimize_to_tray));
    }
    if !view_model.has_system_tray {
        tray_checkbox.on_disabled_hover_text(NO_TRAY_TOOLTIP);
    }
}

fn render_footer_action_row(
    ui: &mut Ui,
    view_model: &SidebarViewModel<'_>,
    emitted_actions: &mut Vec<SidebarAction>,
) {
    let (status_text, tooltip) = match (view_model.has_system_tray, view_model.is_wayland_session) {
        (true, true) => ("Tray active", WAYLAND_BG_HINT_TOOLTIP),
        (false, true) => ("Workspace mode", WAYLAND_BG_HINT_TOOLTIP),
        (true, false) => ("Tray active", "System tray icon is active."),
        (false, false) => ("No tray", NO_TRAY_TOOLTIP),
    };
    ui.horizontal(|ui| {
        if view_model.has_system_tray {
            paint_status_dot(ui, STATUS_RUNNING, FOOTER_DOT_RADIUS_PX).on_hover_text(tooltip);
        }
        let hint_label = RichText::new(status_text)
            .size(FONT_SIZE_SMALL_PX)
            .color(TEXT_MUTED);
        ui.label(hint_label).on_hover_text(tooltip);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let quit_button = build_styled_button(
                rich_semibold("Quit", FONT_SIZE_SMALL_PX, TEXT_PRIMARY),
                SURFACE_ELEVATED,
                BORDER_STRONG,
                CORNER_RADIUS_SM_PX,
                vec2(
                    FOOTER_QUIT_BUTTON_MIN_WIDTH_PX,
                    FOOTER_QUIT_BUTTON_HEIGHT_PX,
                ),
            );
            let response = ui
                .add(quit_button)
                .on_hover_text("Quit ClickForge (Ctrl+Q / Mod+Q)");
            if response.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if response.clicked() {
                emitted_actions.push(SidebarAction::QuitApplication);
            }
        });
    });
}

fn render_sidebar_header(
    ui: &mut Ui,
    view_model: &SidebarViewModel<'_>,
    emitted_actions: &mut Vec<SidebarAction>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let (mark_rect, _) =
            ui.allocate_exact_size(vec2(BRAND_MARK_SIZE_PX, BRAND_MARK_SIZE_PX), Sense::hover());
        let painter = ui.painter();
        painter.rect(
            mark_rect,
            CornerRadius::same(5),
            ACCENT_PRIMARY_TINT,
            Stroke::new(1.0, ACCENT_PRIMARY),
            StrokeKind::Inside,
        );
        let center = mark_rect.center();
        let spark_points = vec![
            pos2(center.x, center.y - 5.0),
            pos2(center.x + 4.5, center.y),
            pos2(center.x, center.y + 5.0),
            pos2(center.x - 4.5, center.y),
        ];
        painter.add(egui::Shape::convex_polygon(
            spark_points,
            ACCENT_PRIMARY,
            Stroke::NONE,
        ));
        ui.label(rich_bold("ClickForge", FONT_SIZE_HEADING_PX, TEXT_PRIMARY));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            render_engine_status_pill(ui, view_model.snapshot);
        });
    });

    ui.add_space(10.0);
    render_workspace_tab_switcher(ui, view_model, emitted_actions);

    ui.add_space(8.0);
    let inner_width_px = ui.available_width();
    let new_script_width_px = ((inner_width_px - HEADER_ACTION_BUTTON_GAP_PX)
        * HEADER_NEW_SCRIPT_WIDTH_RATIO)
        .max(HEADER_NEW_SCRIPT_MIN_WIDTH_PX);
    let blueprints_width_px = (inner_width_px - HEADER_ACTION_BUTTON_GAP_PX - new_script_width_px)
        .max(HEADER_BLUEPRINTS_MIN_WIDTH_PX);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = HEADER_ACTION_BUTTON_GAP_PX;
        let new_button = build_styled_button(
            rich_semibold("+ New Script", FONT_SIZE_SMALL_PX, TEXT_PRIMARY),
            SURFACE_ELEVATED,
            BORDER_STRONG,
            CORNER_RADIUS_SM_PX,
            vec2(new_script_width_px, HEADER_ACTION_BUTTON_HEIGHT_PX),
        );
        if ui
            .add(new_button)
            .on_hover_text("Create a new Visual Blocks or Advanced Rust script")
            .clicked()
        {
            emitted_actions.push(SidebarAction::OpenNewScriptModal);
        }

        let blueprints_button = build_styled_button(
            rich_semibold("Blueprints", FONT_SIZE_SMALL_PX, ACCENT_PRIMARY),
            ACCENT_PRIMARY_TINT,
            ACCENT_PRIMARY,
            CORNER_RADIUS_SM_PX,
            vec2(blueprints_width_px, HEADER_ACTION_BUTTON_HEIGHT_PX),
        );
        if ui
            .add(blueprints_button)
            .on_hover_text("Browse pre-built Visual Blueprints, Starter Tiles, and Rust Snippets")
            .clicked()
        {
            emitted_actions.push(SidebarAction::OpenBlueprintsModal(
                BlueprintsModalTab::VisualBlueprints,
            ));
        }
    });
}

fn render_workspace_tab_switcher(
    ui: &mut Ui,
    view_model: &SidebarViewModel<'_>,
    emitted_actions: &mut Vec<SidebarAction>,
) {
    let (active_pill_text, active_pill_colors) =
        compute_active_tab_pill(view_model.scripts, view_model.snapshot);

    Frame::NONE
        .fill(BG_CANVAS)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let inner_width_px = ui.available_width();
            let active_width_px =
                ((inner_width_px - TAB_SEGMENT_GAP_PX) * TAB_ACTIVE_WIDTH_RATIO).max(102.0);
            let editor_width_px = (inner_width_px - TAB_SEGMENT_GAP_PX - active_width_px).max(58.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = TAB_SEGMENT_GAP_PX;
                let active_response = render_tab_segment(
                    ui,
                    active_width_px,
                    "Active",
                    Some((&active_pill_text, active_pill_colors)),
                    view_model.active_tab == WorkbenchTab::Active,
                    "Live Control Center showing running, armed, and waiting scripts",
                );
                if active_response.clicked() && view_model.active_tab != WorkbenchTab::Active {
                    emitted_actions.push(SidebarAction::SelectTab(WorkbenchTab::Active));
                }

                let editor_response = render_tab_segment(
                    ui,
                    editor_width_px,
                    "Editor",
                    None,
                    view_model.active_tab == WorkbenchTab::Editor,
                    "Edit Visual Blocks or Advanced Rust code for the selected script",
                );
                if editor_response.clicked() && view_model.active_tab != WorkbenchTab::Editor {
                    emitted_actions.push(SidebarAction::SelectTab(WorkbenchTab::Editor));
                }
            });
        });
}

fn compute_active_tab_pill(
    scripts: &[ScriptDocument],
    snapshot: &CoordinatorSnapshot,
) -> (String, BadgeColors) {
    if snapshot.is_emergency_stopped {
        return ("STOPPED".to_string(), BADGE_DANGER);
    }
    let enabled_count = scripts.iter().filter(|script| script.is_enabled).count();
    if enabled_count == 0 {
        return ("0".to_string(), BADGE_MUTED);
    }
    let has_enabled_phase = |predicate: fn(ScriptExecutionPhase) -> bool| {
        scripts
            .iter()
            .filter(|script| script.is_enabled)
            .any(|script| {
                snapshot
                    .status_for_script(&script.id)
                    .is_some_and(|status| predicate(status.phase))
            })
    };
    if has_enabled_phase(|phase| {
        matches!(
            phase,
            ScriptExecutionPhase::Running | ScriptExecutionPhase::Armed
        )
    }) {
        return (format!("{enabled_count} ON"), BADGE_RUNNING);
    }
    if has_enabled_phase(|phase| phase == ScriptExecutionPhase::Error) {
        return (format!("{enabled_count} ERR"), BADGE_DANGER);
    }
    (format!("{enabled_count} ON"), BADGE_ACCENT)
}

fn render_tab_segment(
    ui: &mut Ui,
    segment_width_px: f32,
    label_text: &str,
    badge: Option<(&str, BadgeColors)>,
    is_selected: bool,
    tooltip: &str,
) -> egui::Response {
    let (segment_rect, response) = ui.allocate_exact_size(
        vec2(segment_width_px, TAB_SEGMENT_HEIGHT_PX),
        Sense::click(),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let (bg_fill, border_color, label_ink) = if is_selected {
        (SURFACE_HOVER, ACCENT_PRIMARY, TEXT_PRIMARY)
    } else if response.hovered() {
        (ROW_HOVER_FILL, BORDER_SUBTLE, TEXT_PRIMARY)
    } else {
        (Color32::TRANSPARENT, Color32::TRANSPARENT, TEXT_MUTED)
    };

    let painter = ui.painter();
    let border_stroke = if border_color == Color32::TRANSPARENT {
        Stroke::NONE
    } else {
        Stroke::new(1.0, border_color)
    };
    painter.rect(
        segment_rect,
        CornerRadius::same(TAB_INNER_RADIUS_PX),
        bg_fill,
        border_stroke,
        StrokeKind::Inside,
    );

    let label_font = FontId::new(TAB_LABEL_FONT_SIZE_PX, font_family_semibold());
    let label_galley = painter.layout_no_wrap(label_text.to_string(), label_font, label_ink);
    let center_y_px = segment_rect.center().y;

    if let Some((badge_text, (badge_fill, badge_ink, badge_border))) = badge {
        let badge_font = FontId::new(TAB_BADGE_FONT_SIZE_PX, font_family_mono_bold());
        let badge_galley = painter.layout_no_wrap(badge_text.to_string(), badge_font, badge_ink);
        let badge_width_px = badge_galley.size().x + TAB_BADGE_PADDING_X_PX * 2.0;
        let total_content_width_px =
            label_galley.size().x + TAB_LABEL_TO_BADGE_GAP_PX + badge_width_px;
        let content_start_x_px =
            (segment_rect.center().x - total_content_width_px * 0.5).max(segment_rect.left() + 6.0);

        let label_pos = pos2(
            content_start_x_px,
            center_y_px - label_galley.size().y * 0.5,
        );
        let badge_left_x_px =
            content_start_x_px + label_galley.size().x + TAB_LABEL_TO_BADGE_GAP_PX;
        let badge_rect = Rect::from_min_size(
            pos2(badge_left_x_px, center_y_px - TAB_BADGE_HEIGHT_PX * 0.5),
            vec2(badge_width_px, TAB_BADGE_HEIGHT_PX),
        );
        let badge_text_pos = pos2(
            badge_rect.left() + TAB_BADGE_PADDING_X_PX,
            center_y_px - badge_galley.size().y * 0.5,
        );

        painter.galley(label_pos, label_galley, label_ink);
        painter.rect(
            badge_rect,
            CornerRadius::same(CORNER_RADIUS_SM_PX),
            badge_fill,
            Stroke::new(1.0, badge_border),
            StrokeKind::Inside,
        );
        painter.galley(badge_text_pos, badge_galley, badge_ink);
    } else {
        let label_pos = pos2(
            segment_rect.center().x - label_galley.size().x * 0.5,
            center_y_px - label_galley.size().y * 0.5,
        );
        painter.galley(label_pos, label_galley, label_ink);
    }

    response.on_hover_text(tooltip)
}

fn render_engine_status_pill(ui: &mut Ui, snapshot: &CoordinatorSnapshot) {
    let has_phase = |phase| {
        snapshot
            .script_statuses
            .iter()
            .any(|status| status.phase == phase)
    };
    let input = &snapshot.input_status;

    let (label, colors) = if snapshot.is_emergency_stopped {
        ("STOP", BADGE_DANGER)
    } else if has_phase(ScriptExecutionPhase::Running) {
        ("LIVE", BADGE_RUNNING)
    } else if has_phase(ScriptExecutionPhase::Armed) {
        ("ARMED", BADGE_ACCENT)
    } else if !input.is_evdev_ready || !input.is_uinput_ready {
        ("CHECK", BADGE_DANGER)
    } else {
        ("READY", BADGE_MUTED)
    };

    let evdev_text = if input.is_evdev_ready {
        format!("Ready ({} device(s))", input.monitored_device_count)
    } else {
        input.evdev_error.as_deref().unwrap_or("Unavailable").into()
    };
    let uinput_text = if input.is_uinput_ready {
        "Ready"
    } else {
        input.uinput_error.as_deref().unwrap_or("Unavailable")
    };
    let compositor = if input.compositor_name.is_empty() {
        "Unknown"
    } else {
        &input.compositor_name
    };

    render_mono_badge(
        ui,
        label,
        10.5,
        CORNER_RADIUS_PILL_PX,
        Margin::symmetric(7, 2),
        colors,
    )
    .on_hover_text(format!(
        "evdev: {evdev_text}\nuinput: {uinput_text}\nCompositor: {compositor}"
    ));
}

fn render_filtered_script_group(
    ui: &mut Ui,
    group_title: &str,
    match_selected_game: bool,
    view_model: &SidebarViewModel<'_>,
    emitted_actions: &mut Vec<SidebarAction>,
) {
    let group_scripts: Vec<&ScriptDocument> = view_model
        .scripts
        .iter()
        .filter(|script| {
            matches!(script.target_scope, TargetScope::SelectedGame(_)) == match_selected_game
        })
        .collect();

    ui.horizontal(|ui| {
        ui.label(rich_semibold(group_title, FONT_SIZE_SMALL_PX, TEXT_MUTED));
        ui.label(rich_mono(
            group_scripts.len().to_string(),
            FONT_SIZE_SMALL_PX,
            TEXT_MUTED,
        ));
    });
    ui.add_space(5.0);

    if group_scripts.is_empty() {
        ui.label(
            RichText::new("No scripts in this group")
                .size(FONT_SIZE_SMALL_PX)
                .color(TEXT_MUTED),
        );
        return;
    }

    for script in group_scripts {
        render_script_row(ui, script, view_model, emitted_actions);
        ui.add_space(5.0);
    }
}

pub(super) fn render_mono_badge(
    ui: &mut Ui,
    text: &str,
    font_size_px: f32,
    radius_px: u8,
    margin: Margin,
    (fill, ink, border): BadgeColors,
) -> egui::Response {
    Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(radius_px))
        .inner_margin(margin)
        .show(ui, |ui| ui.label(rich_mono_bold(text, font_size_px, ink)))
        .response
}
