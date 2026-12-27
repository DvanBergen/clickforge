pub mod recipe_builder;
#[cfg(test)]
mod recipe_builder_tests;
mod recipe_formatters;
mod script_cards;
mod script_recipe;
mod status_classifier;

use std::collections::{HashMap, HashSet};

use egui::{
    Align, Button, Color32, CornerRadius, Frame, Label, Layout, Margin, Rect, RichText, ScrollArea,
    Sense, Stroke, Ui, pos2, vec2,
};

use crate::models::{
    ActiveWindowSnapshot, CoordinatorSnapshot, CustomBlockDefinition, InputSubsystemStatus,
    RecordedClip, ScriptDocument,
};
use crate::ui::glyphs::{GlyphKind, allocate_and_paint_glyph};
use crate::ui::theme::{
    CORNER_RADIUS_SM_PX, CardTone, FONT_SIZE_BODY_PX, FONT_SIZE_SMALL_PX, add_primary_button,
    build_card_frame, build_styled_button, current_breathing_pulse_factor,
    paint_card_top_highlight, palette, render_badge_pill, rich_bold, rich_mono, rich_semibold,
    truncate_display_text, with_alpha,
};

use script_cards::render_grouped_script_sections;
use status_classifier::{
    DEFAULT_UINPUT_OFFLINE_HINT, SELF_WINDOW_PAUSE_NOTE, classify_global_engine_state,
};

pub(crate) use status_classifier::{classify_script_live_status, resolve_effective_live_script};

pub(crate) const HERO_BUTTON_HEIGHT_PX: f32 = 34.0;
const STATE_BAR_WIDTH_PX: f32 = 4.0;
const STATE_BAR_INSET_Y_PX: f32 = 5.0;
const STATE_BAR_HALO_BASE_EXPAND_X_PX: f32 = 2.0;
const STATE_BAR_HALO_PULSE_EXPAND_PX: f32 = 1.6;
const STATE_BAR_HALO_BASE_ALPHA: f32 = 44.0;
const STATE_BAR_HALO_PULSE_ALPHA: f32 = 76.0;
const HERO_HEADLINE_FONT_SIZE_PX: f32 = 19.0;
const HERO_DOT_RADIUS_PX: f32 = 5.0;
const HERO_DOT_HALO_BASE_EXPAND_PX: f32 = 2.0;
const HERO_DOT_HALO_PULSE_EXPAND_PX: f32 = 2.4;
const BANNER_GLYPH_SIZE_PX: f32 = 14.0;
const STRIP_GLYPH_SIZE_PX: f32 = 13.0;
const HERO_CLICKING_LIVE_HEADLINE: &str = "CLICKING LIVE";
const STRIP_CONTROL_HEIGHT_PX: f32 = 24.0;
const HERO_WIDE_LAYOUT_THRESHOLD_PX: f32 = 980.0;
const STRIP_WIDE_LAYOUT_THRESHOLD_PX: f32 = 940.0;
const MAX_STRIP_TITLE_CHARS_WIDE: usize = 24;
const MAX_STRIP_TITLE_CHARS_NARROW: usize = 26;
const MAX_FOCUSED_APP_ID_CHARS: usize = 16;

/// User actions emitted by the Active live control center dashboard.
#[derive(Debug, Clone)]
pub enum ActiveDashboardAction {
    SelectScript(String),
    EditScript(String),
    OpenEditorTab,
    OpenNewScriptModal,
    OpenBlueprintsModal,
    OpenTargetPickerForScript(String),
    ToggleScriptEnabled { script_id: String, is_enabled: bool },
    SaveAndApplyScript(String),
    RevertScript(String),
    EmergencyStopAll,
    ClearEmergencyStop,
    DisableAllScripts,
    RefreshFocusedWindow,
}

/// Read-only projection passed into `render_active_dashboard`.
pub struct ActiveDashboardViewModel<'frame> {
    pub scripts: &'frame [ScriptDocument],
    pub last_synced_scripts_by_id: &'frame HashMap<String, ScriptDocument>,
    pub custom_blocks: &'frame [CustomBlockDefinition],
    pub recordings: &'frame [RecordedClip],
    pub selected_script_id: Option<&'frame str>,
    pub dirty_script_ids: &'frame HashSet<String>,
    pub snapshot: &'frame CoordinatorSnapshot,
}

/// Renders the actionable `/dev/uinput` offline warning banner whenever virtual input is unavailable.
pub fn render_uinput_offline_banner(ui: &mut Ui, input_status: &InputSubsystemStatus) {
    if input_status.is_uinput_ready {
        return;
    }
    let diagnostic_detail = input_status
        .uinput_error
        .as_deref()
        .map(str::trim)
        .filter(|message| !message.is_empty())
        .unwrap_or(DEFAULT_UINPUT_OFFLINE_HINT);

    let frame_response = Frame::NONE
        .fill(palette().status_danger_tint)
        .stroke(Stroke::new(1.0, palette().status_danger_border))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin {
            left: 14,
            right: 12,
            top: 8,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                allocate_and_paint_glyph(
                    ui,
                    BANNER_GLYPH_SIZE_PX,
                    GlyphKind::WarningTriangle,
                    palette().status_danger_ink,
                );
                render_badge_pill(
                    ui,
                    "UINPUT OFFLINE",
                    palette().status_danger_solid,
                    palette().status_danger_ink_on_solid,
                    palette().status_danger_solid,
                );
                ui.label(rich_bold(
                    "Virtual Input (/dev/uinput) Offline: Scripts Cannot Inject Clicks Yet",
                    FONT_SIZE_BODY_PX,
                    palette().status_danger_ink,
                ));
            });
            ui.add_space(4.0);
            ui.add(
                Label::new(
                    RichText::new(diagnostic_detail)
                        .size(FONT_SIZE_SMALL_PX)
                        .color(palette().text_primary),
                )
                .wrap(),
            );
        });

    paint_card_top_highlight(ui.painter(), frame_response.response.rect);
    paint_left_state_bar(
        ui,
        frame_response.response.rect,
        palette().status_danger_solid,
        false,
    );
}

/// Renders the top-level Active Live Control Center dashboard inside the central workspace.
pub fn render_active_dashboard(
    ui: &mut Ui,
    view_model: &ActiveDashboardViewModel<'_>,
    emitted_actions: &mut Vec<ActiveDashboardAction>,
) {
    ScrollArea::vertical()
        .id_salt("active_dashboard_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::NONE
                .inner_margin(Margin::symmetric(6, 4))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    render_global_status_hero_card(ui, view_model, emitted_actions);
                    ui.add_space(10.0);
                    render_target_and_hardware_strip(ui, view_model, emitted_actions);
                    ui.add_space(16.0);
                    render_grouped_script_sections(ui, view_model, emitted_actions);
                });
        });
}

fn render_global_status_hero_card(
    ui: &mut Ui,
    view_model: &ActiveDashboardViewModel<'_>,
    emitted_actions: &mut Vec<ActiveDashboardAction>,
) {
    let summary = classify_global_engine_state(
        view_model.scripts,
        view_model.last_synced_scripts_by_id,
        view_model.dirty_script_ids,
        view_model.snapshot,
    );
    let is_stopped = view_model.snapshot.is_emergency_stopped;
    let is_clicking_live = summary.headline == HERO_CLICKING_LIVE_HEADLINE;
    let is_wide_layout = ui.available_width() >= HERO_WIDE_LAYOUT_THRESHOLD_PX;
    let hero_tone = if is_clicking_live || is_stopped {
        CardTone::Prominent
    } else {
        CardTone::Resting
    };

    let frame_response = build_card_frame(hero_tone)
        .stroke(Stroke::new(1.0, summary.border_color))
        .inner_margin(Margin {
            left: 18,
            right: 16,
            top: 14,
            bottom: 14,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                paint_hero_status_dot(ui, summary.bar_color, is_clicking_live);
                ui.label(rich_bold(
                    summary.headline,
                    HERO_HEADLINE_FONT_SIZE_PX,
                    summary.headline_color,
                ));
                let enabled_pill = format!(
                    "{} / {} enabled",
                    summary.enabled_count,
                    view_model.scripts.len()
                );
                render_badge_pill(
                    ui,
                    &enabled_pill,
                    palette().surface_elevated,
                    palette().text_muted,
                    palette().border_subtle,
                );
                if is_wide_layout {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        render_hero_action_buttons(
                            ui,
                            is_stopped,
                            summary.enabled_count,
                            emitted_actions,
                        );
                    });
                }
            });

            ui.add_space(6.0);
            ui.add(
                Label::new(
                    RichText::new(&summary.subline)
                        .size(FONT_SIZE_BODY_PX)
                        .color(palette().text_primary),
                )
                .wrap(),
            );

            if !is_wide_layout {
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    render_hero_action_buttons(
                        ui,
                        is_stopped,
                        summary.enabled_count,
                        emitted_actions,
                    );
                });
            }
        });

    paint_card_top_highlight(ui.painter(), frame_response.response.rect);
    paint_left_state_bar(
        ui,
        frame_response.response.rect,
        summary.bar_color,
        is_clicking_live,
    );
}

fn render_hero_action_buttons(
    ui: &mut Ui,
    is_emergency_stopped: bool,
    enabled_count: usize,
    emitted_actions: &mut Vec<ActiveDashboardAction>,
) {
    ui.spacing_mut().item_spacing.x = 8.0;

    if is_emergency_stopped {
        if add_primary_button(
            ui,
            rich_bold(
                "Resume Armed Scripts",
                FONT_SIZE_BODY_PX,
                palette().accent_ink_on_solid,
            ),
            vec2(168.0, HERO_BUTTON_HEIGHT_PX),
        )
        .on_hover_text("Clear emergency stop latch so enabled scripts can arm again")
        .clicked()
        {
            emitted_actions.push(ActiveDashboardAction::ClearEmergencyStop);
        }
    } else {
        let stop_button = Button::new(rich_bold(
            "STOP ALL",
            FONT_SIZE_BODY_PX,
            palette().status_danger_ink_on_solid,
        ))
        .fill(palette().status_danger_solid)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .min_size(vec2(102.0, HERO_BUTTON_HEIGHT_PX));
        if ui
            .add(stop_button)
            .on_hover_text("Halt every running script and release all virtual inputs immediately")
            .clicked()
        {
            emitted_actions.push(ActiveDashboardAction::EmergencyStopAll);
        }
    }

    let disable_all_button = build_styled_button(
        rich_semibold(
            "Disable All",
            FONT_SIZE_SMALL_PX,
            if enabled_count > 0 {
                palette().text_primary
            } else {
                palette().text_muted
            },
        ),
        palette().surface_elevated,
        palette().border_strong,
        CORNER_RADIUS_SM_PX,
        vec2(0.0, HERO_BUTTON_HEIGHT_PX),
    );
    if ui
        .add_enabled(enabled_count > 0, disable_all_button)
        .on_hover_text("Turn OFF every script and clear emergency stop")
        .clicked()
    {
        emitted_actions.push(ActiveDashboardAction::DisableAllScripts);
    }

    let editor_button = build_styled_button(
        rich_semibold("Open Editor", FONT_SIZE_SMALL_PX, palette().text_primary),
        palette().surface_elevated,
        palette().border_subtle,
        CORNER_RADIUS_SM_PX,
        vec2(0.0, HERO_BUTTON_HEIGHT_PX),
    );
    if ui.add(editor_button).clicked() {
        emitted_actions.push(ActiveDashboardAction::OpenEditorTab);
    }

    let new_script_button = build_styled_button(
        rich_semibold("+ New Script", FONT_SIZE_SMALL_PX, palette().text_primary),
        palette().surface_elevated,
        palette().border_subtle,
        CORNER_RADIUS_SM_PX,
        vec2(0.0, HERO_BUTTON_HEIGHT_PX),
    );
    if ui.add(new_script_button).clicked() {
        emitted_actions.push(ActiveDashboardAction::OpenNewScriptModal);
    }
}

fn render_target_and_hardware_strip(
    ui: &mut Ui,
    view_model: &ActiveDashboardViewModel<'_>,
    emitted_actions: &mut Vec<ActiveDashboardAction>,
) {
    let snapshot = view_model.snapshot;
    let has_any_enabled_script = view_model.scripts.iter().any(|script| script.is_enabled);
    let should_show_self_window_guard =
        snapshot.is_paused_for_self_window && has_any_enabled_script;
    let is_wide_strip = ui.available_width() >= STRIP_WIDE_LAYOUT_THRESHOLD_PX;
    let max_title_chars = if is_wide_strip {
        MAX_STRIP_TITLE_CHARS_WIDE
    } else {
        MAX_STRIP_TITLE_CHARS_NARROW
    };

    let strip_response = build_card_frame(CardTone::Resting)
        .inner_margin(Margin::symmetric(14, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if is_wide_strip {
                ui.horizontal(|ui| {
                    render_focused_window_row_contents(
                        ui,
                        snapshot.focused_window.as_ref(),
                        max_title_chars,
                        should_show_self_window_guard,
                        emitted_actions,
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        render_hardware_status_badges(ui, &snapshot.input_status);
                    });
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    render_focused_window_row_contents(
                        ui,
                        snapshot.focused_window.as_ref(),
                        max_title_chars,
                        should_show_self_window_guard,
                        emitted_actions,
                    );
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    render_hardware_status_badges(ui, &snapshot.input_status);
                });
            }
        });
    paint_card_top_highlight(ui.painter(), strip_response.response.rect);
}

fn render_focused_window_row_contents(
    ui: &mut Ui,
    focused_window: Option<&ActiveWindowSnapshot>,
    max_title_chars: usize,
    should_show_self_window_guard: bool,
    emitted_actions: &mut Vec<ActiveDashboardAction>,
) {
    ui.spacing_mut().item_spacing.x = 8.0;
    allocate_and_paint_glyph(
        ui,
        STRIP_GLYPH_SIZE_PX,
        GlyphKind::TargetCrosshair,
        palette().text_muted,
    );
    ui.label(rich_semibold(
        "Focused Window",
        FONT_SIZE_SMALL_PX,
        palette().text_muted,
    ));
    render_focused_window_summary(ui, focused_window, max_title_chars);
    let refresh_button = build_styled_button(
        rich_semibold("Refresh", FONT_SIZE_SMALL_PX, palette().text_primary),
        palette().surface_elevated,
        palette().border_subtle,
        CORNER_RADIUS_SM_PX,
        vec2(0.0, STRIP_CONTROL_HEIGHT_PX),
    );
    if ui
        .add(refresh_button)
        .on_hover_text("Query compositor for current focused window and process list")
        .clicked()
    {
        emitted_actions.push(ActiveDashboardAction::RefreshFocusedWindow);
    }
    if should_show_self_window_guard {
        Frame::NONE
            .fill(palette().surface_elevated)
            .stroke(Stroke::new(1.0, palette().border_subtle))
            .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
            .inner_margin(Margin::symmetric(6, 2))
            .show(ui, |ui| {
                ui.label(rich_semibold(
                    "Self-Window Guard",
                    FONT_SIZE_SMALL_PX,
                    palette().text_muted,
                ));
            })
            .response
            .on_hover_text(SELF_WINDOW_PAUSE_NOTE);
    }
}

fn render_focused_window_summary(
    ui: &mut Ui,
    focused_window: Option<&ActiveWindowSnapshot>,
    max_title_chars: usize,
) {
    let Some(window) = focused_window.filter(|entry| !entry.is_empty()) else {
        ui.label(
            RichText::new("None detected")
                .size(FONT_SIZE_SMALL_PX)
                .color(palette().text_muted),
        );
        return;
    };

    let display_title = if window.title.trim().is_empty() {
        window.app_id.trim()
    } else {
        window.title.trim()
    };
    let short_title = truncate_display_text(display_title, max_title_chars);
    let title_response = ui.label(rich_semibold(
        short_title,
        FONT_SIZE_BODY_PX,
        palette().text_primary,
    ));
    if display_title.chars().count() > max_title_chars {
        title_response.on_hover_text(display_title);
    }

    let trimmed_app_id = window.app_id.trim();
    if !trimmed_app_id.is_empty() {
        let short_app_id = truncate_display_text(trimmed_app_id, MAX_FOCUSED_APP_ID_CHARS);
        let app_id_response = ui.label(rich_mono(
            short_app_id,
            FONT_SIZE_SMALL_PX,
            palette().text_muted,
        ));
        if trimmed_app_id.chars().count() > MAX_FOCUSED_APP_ID_CHARS {
            app_id_response.on_hover_text(trimmed_app_id);
        }
    }
    if let Some(pid) = window.pid {
        ui.label(rich_mono(
            format!("PID {pid}"),
            FONT_SIZE_SMALL_PX,
            palette().text_muted,
        ));
    }
}

fn render_hardware_status_badges(ui: &mut Ui, input_status: &InputSubsystemStatus) {
    ui.spacing_mut().item_spacing.x = 6.0;

    let compositor_name = if input_status.compositor_name.trim().is_empty() {
        "Unknown"
    } else {
        input_status.compositor_name.trim()
    };
    render_badge_pill(
        ui,
        &format!("Compositor: {compositor_name}"),
        palette().surface_elevated,
        palette().text_muted,
        palette().border_subtle,
    );

    if input_status.is_uinput_ready {
        render_badge_pill(
            ui,
            "uinput: Ready",
            palette().status_running_tint,
            palette().status_running_ink,
            palette().status_running,
        );
    } else {
        let detail = input_status
            .uinput_error
            .as_deref()
            .unwrap_or(DEFAULT_UINPUT_OFFLINE_HINT);
        Frame::NONE
            .fill(palette().status_danger_tint)
            .stroke(Stroke::new(1.0, palette().status_danger_border))
            .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
            .inner_margin(Margin::symmetric(6, 2))
            .show(ui, |ui| {
                ui.label(rich_semibold(
                    "uinput: Offline",
                    FONT_SIZE_SMALL_PX,
                    palette().status_danger_ink,
                ));
            })
            .response
            .on_hover_text(detail);
    }

    if input_status.is_evdev_ready {
        let device_count = input_status.monitored_device_count;
        let device_word = if device_count == 1 {
            "device"
        } else {
            "devices"
        };
        render_badge_pill(
            ui,
            &format!("evdev: {device_count} {device_word}"),
            palette().surface_elevated,
            palette().text_primary,
            palette().border_subtle,
        );
    } else {
        let detail = input_status
            .evdev_error
            .as_deref()
            .unwrap_or("Physical input devices (/dev/input/event*) are unavailable.");
        Frame::NONE
            .fill(palette().status_danger_tint)
            .stroke(Stroke::new(1.0, palette().status_danger_border))
            .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
            .inner_margin(Margin::symmetric(6, 2))
            .show(ui, |ui| {
                ui.label(rich_semibold(
                    "evdev: Offline",
                    FONT_SIZE_SMALL_PX,
                    palette().status_danger_ink,
                ));
            })
            .response
            .on_hover_text(detail);
    }
}

fn paint_hero_status_dot(ui: &mut Ui, dot_color: Color32, is_pulsing: bool) {
    let diameter_px = HERO_DOT_RADIUS_PX * 2.0;
    let (dot_rect, _) = ui.allocate_exact_size(vec2(diameter_px, diameter_px), Sense::hover());
    let dot_center = dot_rect.center();
    let painter = ui.painter();
    if is_pulsing {
        let pulse_factor = current_breathing_pulse_factor(ui.ctx());
        let halo_radius_px = HERO_DOT_RADIUS_PX
            + HERO_DOT_HALO_BASE_EXPAND_PX
            + HERO_DOT_HALO_PULSE_EXPAND_PX * pulse_factor;
        let halo_alpha = (STATE_BAR_HALO_BASE_ALPHA + STATE_BAR_HALO_PULSE_ALPHA * pulse_factor)
            .round()
            .clamp(0.0, 255.0) as u8;
        painter.circle_filled(
            dot_center,
            halo_radius_px,
            with_alpha(dot_color, halo_alpha),
        );
    }
    painter.circle_filled(dot_center, HERO_DOT_RADIUS_PX, dot_color);
}

pub(crate) fn paint_left_state_bar(
    ui: &mut Ui,
    card_rect: Rect,
    bar_color: Color32,
    is_pulsing: bool,
) {
    let bar_min = pos2(
        card_rect.left() + 1.0,
        card_rect.top() + STATE_BAR_INSET_Y_PX,
    );
    let bar_max = pos2(
        bar_min.x + STATE_BAR_WIDTH_PX,
        (card_rect.bottom() - STATE_BAR_INSET_Y_PX).max(bar_min.y + 4.0),
    );
    let bar_rect = Rect::from_min_max(bar_min, bar_max);
    let painter = ui.painter();
    if is_pulsing {
        let pulse_factor = current_breathing_pulse_factor(ui.ctx());
        let expand_x_px =
            STATE_BAR_HALO_BASE_EXPAND_X_PX + STATE_BAR_HALO_PULSE_EXPAND_PX * pulse_factor;
        let expand_y_px = STATE_BAR_HALO_PULSE_EXPAND_PX * (0.5 + pulse_factor);
        let halo_alpha = (STATE_BAR_HALO_BASE_ALPHA + STATE_BAR_HALO_PULSE_ALPHA * pulse_factor)
            .round()
            .clamp(0.0, 255.0) as u8;
        painter.rect_filled(
            bar_rect.expand2(vec2(expand_x_px, expand_y_px)),
            CornerRadius::same(4),
            with_alpha(bar_color, halo_alpha),
        );
    }
    painter.rect_filled(bar_rect, CornerRadius::same(2), bar_color);
}
