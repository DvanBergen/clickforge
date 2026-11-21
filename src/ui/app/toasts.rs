use std::time::{Duration, Instant};

use egui::{Align2, Area, Button, Color32, CornerRadius, Frame, Id, Margin, Order, Stroke, vec2};

use crate::models::{CustomBlockDefinition, ScriptDocument};
use crate::ui::app::ClickForgeWorkbenchApp;
use crate::ui::glyphs::{GlyphKind, allocate_and_paint_glyph};
use crate::ui::theme::{
    CORNER_RADIUS_MD_PX, CORNER_RADIUS_SM_PX, FONT_SIZE_SMALL_PX, paint_card_top_highlight,
    palette, rich_semibold,
};

const STATUS_TOAST_DURATION_MS: u64 = 4_000;
const TOAST_CLEARANCE_ABOVE_DRAWER_PX: f32 = 14.0;
const TOAST_RIGHT_MARGIN_PX: f32 = 16.0;
const TOAST_GLYPH_SIZE_PX: f32 = 13.0;

pub(crate) struct StatusToast {
    pub(crate) message: String,
    pub(crate) is_error: bool,
    pub(crate) expires_at: Instant,
}

pub(crate) struct DeletedScriptUndoEntry {
    pub(crate) script: ScriptDocument,
    pub(crate) original_index: usize,
    pub(crate) expires_at: Instant,
}

pub(crate) struct DeletedCustomBlockUndoEntry {
    pub(crate) definition: CustomBlockDefinition,
    pub(crate) original_index: usize,
    pub(crate) affected_script_count: usize,
    pub(crate) expires_at: Instant,
}

pub(crate) struct PendingRustExportConfirm {
    pub(crate) script_id: String,
    pub(crate) expires_at: Instant,
}

impl ClickForgeWorkbenchApp {
    pub(crate) fn show_toast(&mut self, message: impl Into<String>, is_error: bool) {
        self.status_toast = Some(StatusToast {
            message: message.into(),
            is_error,
            expires_at: Instant::now() + Duration::from_millis(STATUS_TOAST_DURATION_MS),
        });
    }

    pub(super) fn render_toasts(
        &mut self,
        egui_context: &egui::Context,
        rendered_drawer_height_px: f32,
    ) {
        let toast_offset_y_px = -(rendered_drawer_height_px + TOAST_CLEARANCE_ABOVE_DRAWER_PX);
        if self.render_rust_export_confirm_toast(egui_context, toast_offset_y_px) {
            return;
        }
        if self.render_deleted_script_undo_toast(egui_context, toast_offset_y_px) {
            return;
        }
        if self.render_deleted_custom_block_undo_toast(egui_context, toast_offset_y_px) {
            return;
        }
        self.render_status_toast(egui_context, toast_offset_y_px);
    }

    fn render_rust_export_confirm_toast(
        &mut self,
        egui_context: &egui::Context,
        toast_offset_y_px: f32,
    ) -> bool {
        let Some(pending) = &self.pending_rust_export_confirm else {
            return false;
        };
        let now = Instant::now();
        let is_same_selected =
            self.selected_script_id.as_deref() == Some(pending.script_id.as_str());
        if now >= pending.expires_at || !is_same_selected {
            self.pending_rust_export_confirm = None;
            return false;
        }

        let remaining_seconds = pending
            .expires_at
            .saturating_duration_since(now)
            .as_secs()
            .saturating_add(1);
        let mut should_confirm = false;
        let mut should_dismiss = false;

        Area::new(Id::unique("workbench_rust_export_confirm_toast"))
            .order(Order::Foreground)
            .anchor(
                Align2::RIGHT_BOTTOM,
                vec2(-TOAST_RIGHT_MARGIN_PX, toast_offset_y_px),
            )
            .interactable(true)
            .show(egui_context, |ui| {
                let toast_response = Frame::NONE
                    .fill(palette().surface_panel)
                    .stroke(Stroke::new(1.0, palette().accent_primary))
                    .corner_radius(CornerRadius::same(CORNER_RADIUS_MD_PX))
                    .shadow(palette().popup_shadow)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            allocate_and_paint_glyph(
                                ui,
                                TOAST_GLYPH_SIZE_PX,
                                GlyphKind::WarningTriangle,
                                palette().accent_primary,
                            );
                            ui.label(rich_semibold(
                                format!(
                                    "Custom Rust code will be overwritten ({remaining_seconds}s)"
                                ),
                                FONT_SIZE_SMALL_PX,
                                palette().text_primary,
                            ));
                            let confirm_button = Button::new(rich_semibold(
                                "Overwrite & Export",
                                FONT_SIZE_SMALL_PX,
                                palette().accent_ink_on_solid,
                            ))
                            .fill(palette().accent_primary)
                            .stroke(Stroke::new(1.0, palette().accent_primary))
                            .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
                            .min_size(vec2(0.0, 22.0));
                            if ui.add(confirm_button).clicked() {
                                should_confirm = true;
                            }
                            let dismiss_button = Button::new(rich_semibold(
                                "×",
                                FONT_SIZE_SMALL_PX,
                                palette().text_muted,
                            ))
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .min_size(vec2(20.0, 22.0));
                            if ui.add(dismiss_button).clicked() {
                                should_dismiss = true;
                            }
                        });
                    });
                paint_card_top_highlight(ui.painter(), toast_response.response.rect);
            });

        if should_confirm {
            self.confirm_and_execute_rust_export();
        } else if should_dismiss {
            self.pending_rust_export_confirm = None;
        }
        true
    }

    fn render_deleted_script_undo_toast(
        &mut self,
        egui_context: &egui::Context,
        toast_offset_y_px: f32,
    ) -> bool {
        let Some(entry) = &self.last_deleted_script else {
            return false;
        };
        let now = Instant::now();
        if now >= entry.expires_at {
            self.last_deleted_script = None;
            return false;
        }

        let remaining_seconds = entry
            .expires_at
            .saturating_duration_since(now)
            .as_secs()
            .saturating_add(1);
        let message = format!("Deleted '{}' ({remaining_seconds}s)", entry.script.name);
        let outcome = render_undo_toast_bar(
            egui_context,
            "workbench_undo_delete_toast",
            toast_offset_y_px,
            &message,
            palette().border_strong,
        );
        match outcome {
            UndoToastOutcome::Restore => self.restore_last_deleted_script(),
            UndoToastOutcome::Dismiss => self.last_deleted_script = None,
            UndoToastOutcome::None => {}
        }
        true
    }

    fn render_deleted_custom_block_undo_toast(
        &mut self,
        egui_context: &egui::Context,
        toast_offset_y_px: f32,
    ) -> bool {
        let Some(entry) = &self.last_deleted_custom_block else {
            return false;
        };
        let now = Instant::now();
        if now >= entry.expires_at {
            self.last_deleted_custom_block = None;
            return false;
        }

        let remaining_seconds = entry
            .expires_at
            .saturating_duration_since(now)
            .as_secs()
            .saturating_add(1);
        let tile_name = &entry.definition.name;
        let (message, border_color) = if entry.affected_script_count > 0 {
            let script_word = if entry.affected_script_count == 1 {
                "script"
            } else {
                "scripts"
            };
            (
                format!(
                    "Deleted tile '{tile_name}' ({} {script_word} reference it) ({remaining_seconds}s)",
                    entry.affected_script_count
                ),
                palette().status_danger_border,
            )
        } else {
            (
                format!("Deleted tile '{tile_name}' ({remaining_seconds}s)"),
                palette().border_strong,
            )
        };
        let outcome = render_undo_toast_bar(
            egui_context,
            "workbench_undo_delete_custom_block_toast",
            toast_offset_y_px,
            &message,
            border_color,
        );
        match outcome {
            UndoToastOutcome::Restore => self.restore_last_deleted_custom_block(),
            UndoToastOutcome::Dismiss => self.last_deleted_custom_block = None,
            UndoToastOutcome::None => {}
        }
        true
    }

    fn render_status_toast(&mut self, egui_context: &egui::Context, toast_offset_y_px: f32) {
        let Some(toast) = &self.status_toast else {
            return;
        };
        if Instant::now() >= toast.expires_at {
            self.status_toast = None;
            return;
        }

        let (fill_color, border_color, text_color) = if toast.is_error {
            (
                palette().status_danger_tint,
                palette().status_danger_border,
                palette().status_danger_ink,
            )
        } else {
            (
                palette().status_running_tint,
                palette().status_running,
                palette().status_running_ink,
            )
        };

        let toast_glyph = if toast.is_error {
            GlyphKind::WarningTriangle
        } else {
            GlyphKind::CheckMark
        };

        Area::new(Id::unique("workbench_status_toast"))
            .order(Order::Foreground)
            .anchor(
                Align2::RIGHT_BOTTOM,
                vec2(-TOAST_RIGHT_MARGIN_PX, toast_offset_y_px),
            )
            .interactable(false)
            .show(egui_context, |ui| {
                let toast_response = Frame::NONE
                    .fill(fill_color)
                    .stroke(Stroke::new(1.0, border_color))
                    .corner_radius(CornerRadius::same(CORNER_RADIUS_MD_PX))
                    .shadow(palette().popup_shadow)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 7.0;
                            allocate_and_paint_glyph(
                                ui,
                                TOAST_GLYPH_SIZE_PX,
                                toast_glyph,
                                text_color,
                            );
                            ui.label(rich_semibold(
                                &toast.message,
                                FONT_SIZE_SMALL_PX,
                                text_color,
                            ));
                        });
                    });
                paint_card_top_highlight(ui.painter(), toast_response.response.rect);
            });
    }
}

enum UndoToastOutcome {
    None,
    Restore,
    Dismiss,
}

fn render_undo_toast_bar(
    egui_context: &egui::Context,
    area_id_salt: &str,
    toast_offset_y_px: f32,
    message: &str,
    border_color: Color32,
) -> UndoToastOutcome {
    let mut outcome = UndoToastOutcome::None;
    Area::new(Id::unique(area_id_salt))
        .order(Order::Foreground)
        .anchor(
            Align2::RIGHT_BOTTOM,
            vec2(-TOAST_RIGHT_MARGIN_PX, toast_offset_y_px),
        )
        .interactable(true)
        .show(egui_context, |ui| {
            let toast_response = Frame::NONE
                .fill(palette().surface_panel)
                .stroke(Stroke::new(1.0, border_color))
                .corner_radius(CornerRadius::same(CORNER_RADIUS_MD_PX))
                .shadow(palette().popup_shadow)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let undo_glyph = if border_color == palette().status_danger_border {
                            GlyphKind::WarningTriangle
                        } else {
                            GlyphKind::LoopArrows
                        };
                        allocate_and_paint_glyph(ui, TOAST_GLYPH_SIZE_PX, undo_glyph, border_color);
                        ui.label(rich_semibold(
                            message,
                            FONT_SIZE_SMALL_PX,
                            palette().text_primary,
                        ));
                        let undo_button = Button::new(rich_semibold(
                            "Undo",
                            FONT_SIZE_SMALL_PX,
                            palette().accent_primary,
                        ))
                        .fill(palette().accent_tint)
                        .stroke(Stroke::new(1.0, palette().accent_primary))
                        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
                        .min_size(vec2(0.0, 22.0));
                        if ui.add(undo_button).clicked() {
                            outcome = UndoToastOutcome::Restore;
                        }
                        let dismiss_button = Button::new(rich_semibold(
                            "×",
                            FONT_SIZE_SMALL_PX,
                            palette().text_muted,
                        ))
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE)
                        .min_size(vec2(20.0, 22.0));
                        if ui.add(dismiss_button).clicked() {
                            outcome = UndoToastOutcome::Dismiss;
                        }
                    });
                });
            paint_card_top_highlight(ui.painter(), toast_response.response.rect);
        });
    outcome
}
