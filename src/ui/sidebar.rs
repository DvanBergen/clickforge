mod new_script_modal;
mod script_row;
mod theme_toggle;
mod workspace_tabs;

use std::collections::{HashMap, HashSet};

use clickforge_sdk::KeyCode;
use egui::{
    Align, Checkbox, Color32, CornerRadius, CursorIcon, Frame, Label, Layout, Margin, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::models::{
    AppTheme, CoordinatorSnapshot, CustomBlockDefinition, RecordedClip, ScriptDocument,
    ScriptExecutionPhase, TargetScope,
};
use crate::storage::AppSettings;
use crate::ui::app::WorkbenchTab;
use crate::ui::blueprints_modal::BlueprintsModalTab;
use crate::ui::theme::{
    CORNER_RADIUS_PILL_PX, CORNER_RADIUS_SM_PX, FONT_SIZE_HEADING_PX, FONT_SIZE_SMALL_PX,
    build_styled_button, paint_status_dot, palette, rich_bold, rich_mono, rich_mono_bold,
    rich_semibold,
};

pub use new_script_modal::{
    NewScriptModalState, NewScriptTemplateChoice, render_new_script_modal, script_mode_for_template,
};

use script_row::render_script_row;
use theme_toggle::render_theme_toggle_pill;
use workspace_tabs::render_workspace_tab_switcher;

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
const FOOTER_ITEM_SPACING_X_PX: f32 = 5.0;
const FOOTER_DOT_RADIUS_PX: f32 = 3.0;
const FOOTER_QUIT_BUTTON_MIN_WIDTH_PX: f32 = 48.0;
const FOOTER_QUIT_BUTTON_HEIGHT_PX: f32 = 26.0;
const WAYLAND_BG_HINT_TOOLTIP: &str = "Keep on another workspace for background mode.";
const NO_TRAY_TOOLTIP: &str = "System tray service (StatusNotifierWatcher) was not detected.";
pub(crate) type BadgeColors = (Color32, Color32, Color32);

pub(super) fn badge_running_colors() -> BadgeColors {
    let theme_palette = palette();
    (
        theme_palette.status_running_tint,
        theme_palette.status_running_ink,
        theme_palette.status_running,
    )
}

pub(crate) fn badge_accent_colors() -> BadgeColors {
    let theme_palette = palette();
    (
        theme_palette.accent_tint,
        theme_palette.accent_primary,
        theme_palette.accent_primary,
    )
}

pub(super) fn badge_danger_colors() -> BadgeColors {
    let theme_palette = palette();
    (
        theme_palette.status_danger_tint,
        theme_palette.status_danger_ink,
        theme_palette.status_danger_border,
    )
}

pub(super) fn badge_info_colors() -> BadgeColors {
    let theme_palette = palette();
    (
        theme_palette.surface_panel,
        theme_palette.status_info_ink,
        theme_palette.border_strong,
    )
}

fn badge_muted_colors() -> BadgeColors {
    let theme_palette = palette();
    (
        theme_palette.surface_panel,
        theme_palette.text_muted,
        theme_palette.border_subtle,
    )
}

pub(super) fn badge_off_colors() -> BadgeColors {
    let theme_palette = palette();
    (
        theme_palette.bg_canvas,
        theme_palette.text_muted,
        theme_palette.border_subtle,
    )
}

pub(crate) fn badge_hover_action_colors() -> BadgeColors {
    let theme_palette = palette();
    (
        theme_palette.surface_hover,
        theme_palette.text_primary,
        theme_palette.border_strong,
    )
}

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
    SetTheme(AppTheme),
    QuitApplication,
}

/// Read-only projection passed into `render_sidebar`.
pub struct SidebarViewModel<'frame> {
    pub active_tab: WorkbenchTab,
    pub scripts: &'frame [ScriptDocument],
    pub last_synced_scripts_by_id: &'frame HashMap<String, ScriptDocument>,
    pub custom_blocks: &'frame [CustomBlockDefinition],
    pub recordings: &'frame [RecordedClip],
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
        .color(palette().text_muted);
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
        ui.spacing_mut().item_spacing.x = FOOTER_ITEM_SPACING_X_PX;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let quit_button = build_styled_button(
                rich_semibold("Quit", FONT_SIZE_SMALL_PX, palette().text_primary),
                palette().surface_elevated,
                palette().border_strong,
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

            render_theme_toggle_pill(ui, emitted_actions);

            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if view_model.has_system_tray {
                    paint_status_dot(ui, palette().status_running, FOOTER_DOT_RADIUS_PX)
                        .on_hover_text(tooltip);
                }
                let hint_label = RichText::new(status_text)
                    .size(FONT_SIZE_SMALL_PX)
                    .color(palette().text_muted);
                ui.add(Label::new(hint_label).truncate())
                    .on_hover_text(tooltip);
            });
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
            palette().accent_tint,
            Stroke::new(1.0, palette().accent_primary),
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
            palette().accent_primary,
            Stroke::NONE,
        ));
        ui.label(rich_bold(
            "ClickForge",
            FONT_SIZE_HEADING_PX,
            palette().text_primary,
        ));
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
            rich_semibold("+ New Script", FONT_SIZE_SMALL_PX, palette().text_primary),
            palette().surface_elevated,
            palette().border_strong,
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
            rich_semibold("Blueprints", FONT_SIZE_SMALL_PX, palette().accent_primary),
            palette().accent_tint,
            palette().accent_primary,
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

fn render_engine_status_pill(ui: &mut Ui, snapshot: &CoordinatorSnapshot) {
    let has_phase = |phase| {
        snapshot
            .script_statuses
            .iter()
            .any(|status| status.phase == phase)
    };
    let input = &snapshot.input_status;

    let (label, colors) = if snapshot.is_emergency_stopped {
        ("STOP", badge_danger_colors())
    } else if has_phase(ScriptExecutionPhase::Running) {
        ("LIVE", badge_running_colors())
    } else if has_phase(ScriptExecutionPhase::Armed) {
        ("ARMED", badge_accent_colors())
    } else if !input.is_evdev_ready || !input.is_uinput_ready {
        ("CHECK", badge_danger_colors())
    } else {
        ("READY", badge_muted_colors())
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
        ui.label(rich_semibold(
            group_title,
            FONT_SIZE_SMALL_PX,
            palette().text_muted,
        ));
        ui.label(rich_mono(
            group_scripts.len().to_string(),
            FONT_SIZE_SMALL_PX,
            palette().text_muted,
        ));
    });
    ui.add_space(5.0);

    if group_scripts.is_empty() {
        ui.label(
            RichText::new("No scripts in this group")
                .size(FONT_SIZE_SMALL_PX)
                .color(palette().text_muted),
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
