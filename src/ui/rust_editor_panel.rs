mod snippet_insertion;
mod syntax;

use std::time::Duration;

use egui::text_edit::TextEditOutput;
use egui::{
    Align, Align2, Button, Color32, CornerRadius, FontId, Frame, Id, Layout, Margin, Rect,
    RichText, ScrollArea, Sense, Stroke, TextBuffer, TextEdit, Ui, pos2, vec2,
};

use crate::models::{
    CompileResultSnapshot, CompilerDiagnostic, DiagnosticSeverity, ScriptDocument,
    ScriptExecutionPhase, ValidationReport,
};
use crate::ui::glyphs::{GlyphKind, allocate_and_paint_glyph};
use crate::ui::theme::{
    CORNER_RADIUS_SM_PX, FONT_SIZE_MONOSPACE_PX, FONT_SIZE_SMALL_PX, add_primary_button,
    paint_card_top_highlight, paint_status_dot, palette, render_badge_pill, rich_mono,
    rich_semibold,
};

pub use snippet_insertion::insert_rust_snippet_into_editor;
pub(crate) use syntax::{build_highlighted_rust_layout_job, layout_highlighted_rust_source};

use snippet_insertion::{
    clear_starter_confirm_state, rust_source_text_edit_id, rust_starter_confirm_id,
};

const DIAGNOSTICS_EXPANDED_HEIGHT_PX: f32 = 148.0;
const DIAGNOSTICS_MIN_EXPANDED_HEIGHT_PX: f32 = 84.0;
const DIAGNOSTICS_EXPANDED_HEADER_OVERHEAD_PX: f32 = 46.0;
const DIAGNOSTICS_STRIP_HEIGHT_PX: f32 = 32.0;
const EDITOR_VERTICAL_CHROME_OVERHEAD_PX: f32 = 34.0;
const MIN_EDITOR_HEIGHT_PX: f32 = 110.0;
const MIN_EDITOR_WIDTH_PX: f32 = 260.0;
const MIN_MONO_GLYPH_ADVANCE_PX: f32 = 7.5;
const EDITOR_HORIZONTAL_TAIL_PADDING_PX: f32 = 40.0;
const GUTTER_DIGIT_WIDTH_PX: f32 = 8.5;
const GUTTER_HORIZONTAL_PADDING_PX: f32 = 14.0;
const GUTTER_TEXT_RIGHT_PADDING_PX: f32 = 6.0;
const MIN_GUTTER_WIDTH_PX: f32 = 42.0;
const EDITOR_CHROME_RESERVED_WIDTH_PX: f32 = 36.0;
const STARTER_CONFIRM_TIMEOUT_SECONDS: f64 = 4.0;
const STARTER_CONFIRM_REPAINT_INTERVAL_MS: u64 = 250;
const STATUS_DOT_RADIUS_PX: f32 = 4.0;
const CHECKMARK_ICON_SIZE_PX: f32 = 12.0;
const DESIRED_EDITOR_ROWS_COUNT: usize = 12;

/// Actions emitted by the Advanced Rust editor panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RustEditorAction {
    MarkDirty,
    CompileActiveScript,
    OpenSnippetsModal,
}

/// Renders the syntax-highlighted Advanced Rust code editor, Snippets trigger, and diagnostics.
pub fn render_rust_editor_panel(
    ui: &mut Ui,
    script: &mut ScriptDocument,
    validation_report: &ValidationReport,
    runtime_phase: ScriptExecutionPhase,
    compile_result: Option<&CompileResultSnapshot>,
    emitted_actions: &mut Vec<RustEditorAction>,
) {
    let is_valid = validation_report.is_valid();
    let is_compiling = runtime_phase == ScriptExecutionPhase::Compiling;
    let starter_confirm_id = rust_starter_confirm_id(script.id.as_str());

    render_editor_toolbar(
        ui,
        script,
        starter_confirm_id,
        is_valid,
        is_compiling,
        validation_report,
        emitted_actions,
    );
    ui.add_space(6.0);

    let should_expand_diagnostics =
        !is_compiling && compile_result.is_some_and(|result| !result.diagnostics.is_empty());
    let available_height_px = ui.available_height();
    let diagnostics_height_px = if should_expand_diagnostics {
        (available_height_px - MIN_EDITOR_HEIGHT_PX - EDITOR_VERTICAL_CHROME_OVERHEAD_PX).clamp(
            DIAGNOSTICS_MIN_EXPANDED_HEIGHT_PX,
            DIAGNOSTICS_EXPANDED_HEIGHT_PX,
        )
    } else {
        DIAGNOSTICS_STRIP_HEIGHT_PX
    };
    let editor_height_px =
        (available_height_px - diagnostics_height_px - EDITOR_VERTICAL_CHROME_OVERHEAD_PX)
            .max(MIN_EDITOR_HEIGHT_PX);

    let line_count = script.rust_source.split('\n').count().max(1);
    if render_code_editor_area(ui, script, line_count, editor_height_px) {
        clear_starter_confirm_state(ui.ctx(), starter_confirm_id);
        emitted_actions.push(RustEditorAction::MarkDirty);
    }

    ui.add_space(6.0);
    if should_expand_diagnostics {
        if let Some(result) = compile_result {
            render_expanded_diagnostics_pane(ui, result, line_count, diagnostics_height_px);
        }
    } else {
        render_compact_diagnostics_strip(ui, is_compiling, compile_result, line_count);
    }
}

fn is_starter_confirm_armed(
    egui_context: &egui::Context,
    confirm_id: Id,
    now_seconds: f64,
) -> bool {
    let Some(armed_at_seconds) = egui_context.data(|data| data.get_temp::<f64>(confirm_id)) else {
        return false;
    };
    let elapsed_seconds = now_seconds - armed_at_seconds;
    if (0.0..STARTER_CONFIRM_TIMEOUT_SECONDS).contains(&elapsed_seconds) {
        egui_context
            .request_repaint_after(Duration::from_millis(STARTER_CONFIRM_REPAINT_INTERVAL_MS));
        return true;
    }
    clear_starter_confirm_state(egui_context, confirm_id);
    false
}

fn render_editor_toolbar(
    ui: &mut Ui,
    script: &mut ScriptDocument,
    starter_confirm_id: Id,
    is_valid: bool,
    is_compiling: bool,
    validation_report: &ValidationReport,
    emitted_actions: &mut Vec<RustEditorAction>,
) {
    let toolbar_response = Frame::NONE
        .fill(palette().surface_panel)
        .stroke(Stroke::new(1.0, palette().border_subtle))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                allocate_and_paint_glyph(
                    ui,
                    CHECKMARK_ICON_SIZE_PX + 1.0,
                    GlyphKind::CodeBrackets,
                    palette().accent_primary,
                );
                let snippets_button = Button::new(rich_semibold(
                    "Snippets...",
                    FONT_SIZE_SMALL_PX,
                    palette().text_primary,
                ))
                .fill(palette().surface_elevated)
                .stroke(Stroke::new(1.0, palette().border_strong))
                .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX));
                let snippets_tooltip =
                    "Browse pre-built Rust blueprints and insertable SDK code fragments";
                if ui
                    .add(snippets_button)
                    .on_hover_text(snippets_tooltip)
                    .clicked()
                {
                    clear_starter_confirm_state(ui.ctx(), starter_confirm_id);
                    emitted_actions.push(RustEditorAction::OpenSnippetsModal);
                }

                ui.separator();
                render_starter_template_controls(ui, script, starter_confirm_id, emitted_actions);

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    render_compile_action_button(
                        ui,
                        is_valid,
                        is_compiling,
                        validation_report,
                        emitted_actions,
                    );
                });
            });
        });
    paint_card_top_highlight(ui.painter(), toolbar_response.response.rect);
}

fn render_starter_template_controls(
    ui: &mut Ui,
    script: &mut ScriptDocument,
    starter_confirm_id: Id,
    emitted_actions: &mut Vec<RustEditorAction>,
) {
    let now_seconds = ui.input(|input_state| input_state.time);
    if !is_starter_confirm_armed(ui.ctx(), starter_confirm_id, now_seconds) {
        let starter_button =
            Button::new(RichText::new("Starter Template").size(FONT_SIZE_SMALL_PX))
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::new(1.0, palette().border_subtle));
        if ui
            .add(starter_button)
            .on_hover_text("Replace editor buffer with default clickforge_sdk starter code")
            .clicked()
        {
            ui.ctx()
                .data_mut(|data| data.insert_temp(starter_confirm_id, now_seconds));
            ui.ctx()
                .request_repaint_after(Duration::from_millis(STARTER_CONFIRM_REPAINT_INTERVAL_MS));
        }
        return;
    }

    let confirm_button = Button::new(rich_semibold(
        "Confirm Overwrite?",
        FONT_SIZE_SMALL_PX,
        palette().status_danger_ink_on_solid,
    ))
    .fill(palette().status_danger_solid)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX));
    if ui
        .add(confirm_button)
        .on_hover_text("Replaces all code in this editor with the starter template")
        .clicked()
    {
        script.rust_source = ScriptDocument::default_rust_starter_source();
        let editor_id = rust_source_text_edit_id(script.id.as_str());
        if let Some(mut editor_state) = TextEdit::load_state(ui.ctx(), editor_id) {
            editor_state.cursor.set_char_range(None);
            TextEdit::store_state(ui.ctx(), editor_id, editor_state);
        }
        clear_starter_confirm_state(ui.ctx(), starter_confirm_id);
        emitted_actions.push(RustEditorAction::MarkDirty);
    }

    let cancel_button = Button::new(
        RichText::new("Cancel")
            .size(FONT_SIZE_SMALL_PX)
            .color(palette().text_muted),
    )
    .fill(Color32::TRANSPARENT)
    .stroke(Stroke::new(1.0, palette().border_subtle));
    if ui.add(cancel_button).clicked() {
        clear_starter_confirm_state(ui.ctx(), starter_confirm_id);
    }
}

fn render_compile_action_button(
    ui: &mut Ui,
    is_valid: bool,
    is_compiling: bool,
    validation_report: &ValidationReport,
    emitted_actions: &mut Vec<RustEditorAction>,
) {
    let compile_label = if is_compiling {
        "Compiling..."
    } else {
        "Compile & Check"
    };
    let can_compile = is_valid && !is_compiling;
    let response = if can_compile {
        add_primary_button(
            ui,
            rich_semibold(
                compile_label,
                FONT_SIZE_SMALL_PX,
                palette().accent_ink_on_solid,
            ),
            vec2(0.0, 24.0),
        )
    } else {
        let disabled_button = Button::new(rich_semibold(
            compile_label,
            FONT_SIZE_SMALL_PX,
            palette().text_muted,
        ))
        .fill(palette().surface_elevated)
        .stroke(Stroke::new(1.0, palette().border_subtle))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .min_size(vec2(0.0, 24.0));
        ui.add_enabled(false, disabled_button)
    };
    if response.clicked() {
        emitted_actions.push(RustEditorAction::CompileActiveScript);
    }
    if !is_valid {
        let first_reason = validation_report
            .issues
            .first()
            .map(|issue| issue.message.as_str())
            .unwrap_or("Fix validation errors first.");
        response.on_disabled_hover_text(format!("Compile blocked: {first_reason}"));
    }
}

fn render_code_editor_area(
    ui: &mut Ui,
    script: &mut ScriptDocument,
    line_count: usize,
    editor_height_px: f32,
) -> bool {
    let mut did_change = false;
    let mono_font = FontId::monospace(FONT_SIZE_MONOSPACE_PX);
    let line_height_px =
        ui.fonts_mut(|fonts| fonts.row_height(&mono_font)) + ui.spacing().extra_text_line_spacing;
    let digit_width = line_count.to_string().len().max(4);
    let gutter_width_px = ((digit_width as f32) * GUTTER_DIGIT_WIDTH_PX
        + GUTTER_HORIZONTAL_PADDING_PX)
        .max(MIN_GUTTER_WIDTH_PX);
    let viewport_width_px =
        (ui.available_width() - gutter_width_px - EDITOR_CHROME_RESERVED_WIDTH_PX)
            .max(MIN_EDITOR_WIDTH_PX);
    let longest_line_chars = script
        .rust_source
        .split('\n')
        .map(|line_text| line_text.chars().count())
        .max()
        .unwrap_or(0);
    let glyph_advance_px = ui
        .fonts_mut(|fonts| fonts.glyph_width(&mono_font, 'M'))
        .max(MIN_MONO_GLYPH_ADVANCE_PX);
    let editor_target_width_px = viewport_width_px
        .max((longest_line_chars as f32) * glyph_advance_px + EDITOR_HORIZONTAL_TAIL_PADDING_PX);
    let editor_id = rust_source_text_edit_id(script.id.as_str());

    Frame::NONE
        .fill(palette().surface_code)
        .stroke(Stroke::new(1.0, palette().border_subtle))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (gutter_rect, _) =
                    ui.allocate_exact_size(vec2(gutter_width_px, editor_height_px), Sense::hover());
                let (divider_rect, _) =
                    ui.allocate_exact_size(vec2(1.0, editor_height_px), Sense::hover());
                ui.painter().line_segment(
                    [divider_rect.center_top(), divider_rect.center_bottom()],
                    Stroke::new(1.0, palette().border_subtle),
                );

                let scroll_output = ScrollArea::both()
                    .id_salt(("rust_code_editor_scroll", script.id.as_str()))
                    .max_height(editor_height_px)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut layouter =
                            |editor_ui: &Ui,
                             source_buffer: &dyn TextBuffer,
                             _wrap_width_px: f32| {
                                layout_highlighted_rust_source(
                                    editor_ui,
                                    source_buffer.as_str(),
                                    &mono_font,
                                    line_height_px,
                                )
                            };
                        TextEdit::multiline(&mut script.rust_source)
                            .id(editor_id)
                            .font(mono_font.clone())
                            .code_editor()
                            .desired_rows(DESIRED_EDITOR_ROWS_COUNT)
                            .desired_width(editor_target_width_px)
                            .frame(Frame::NONE)
                            .layouter(&mut layouter)
                            .show(ui)
                    });

                if scroll_output.inner.response.changed() {
                    did_change = true;
                }
                paint_pinned_line_number_gutter(
                    ui,
                    gutter_rect,
                    scroll_output.inner_rect,
                    &scroll_output.inner,
                    line_count,
                    &mono_font,
                    line_height_px,
                );
            });
        });

    did_change
}

fn paint_pinned_line_number_gutter(
    ui: &Ui,
    gutter_rect: Rect,
    code_viewport_rect: Rect,
    editor_output: &TextEditOutput,
    line_count: usize,
    mono_font: &FontId,
    line_height_px: f32,
) {
    let visible_gutter_rect = Rect::from_min_max(
        pos2(
            gutter_rect.min.x,
            code_viewport_rect.min.y.max(gutter_rect.min.y),
        ),
        pos2(
            gutter_rect.max.x,
            code_viewport_rect.max.y.min(gutter_rect.max.y),
        ),
    )
    .intersect(ui.clip_rect());
    if visible_gutter_rect.height() <= 0.0 {
        return;
    }

    let painter = ui.painter().with_clip_rect(visible_gutter_rect);
    let galley_top_y_px = editor_output.galley_pos.y;
    let number_right_x_px = gutter_rect.max.x - GUTTER_TEXT_RIGHT_PADDING_PX;
    let first_visible_index = ((visible_gutter_rect.min.y - galley_top_y_px) / line_height_px)
        .floor()
        .max(0.0) as usize;
    let start_index = first_visible_index.saturating_sub(1);

    for line_index in start_index..line_count {
        let (row_top_y_px, row_center_y_px) =
            if let Some(placed_row) = editor_output.galley.rows.get(line_index) {
                let row_rect = placed_row.rect();
                (
                    galley_top_y_px + row_rect.min.y,
                    galley_top_y_px + row_rect.center().y,
                )
            } else {
                let fallback_top_y_px = galley_top_y_px + (line_index as f32) * line_height_px;
                (fallback_top_y_px, fallback_top_y_px + line_height_px * 0.5)
            };
        if row_top_y_px > visible_gutter_rect.max.y {
            break;
        }
        let line_number = line_index.saturating_add(1);
        painter.text(
            pos2(number_right_x_px, row_center_y_px),
            Align2::RIGHT_CENTER,
            line_number.to_string(),
            mono_font.clone(),
            palette().text_muted,
        );
    }
}

fn render_diagnostics_container(ui: &mut Ui, render_contents: impl FnOnce(&mut Ui)) {
    let container_response = Frame::NONE
        .fill(palette().surface_panel)
        .stroke(Stroke::new(1.0, palette().border_subtle))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            render_contents(ui);
        });
    paint_card_top_highlight(ui.painter(), container_response.response.rect);
}

fn render_compact_diagnostics_strip(
    ui: &mut Ui,
    is_compiling: bool,
    compile_result: Option<&CompileResultSnapshot>,
    line_count: usize,
) {
    render_diagnostics_container(ui, |ui| {
        ui.set_min_height(DIAGNOSTICS_STRIP_HEIGHT_PX - 12.0);
        ui.horizontal(|ui| {
            if is_compiling {
                paint_status_dot(ui, palette().status_info_ink, STATUS_DOT_RADIUS_PX);
                ui.label(rich_semibold(
                    "Compiling...",
                    FONT_SIZE_SMALL_PX,
                    palette().status_info_ink,
                ));
                ui.label(
                    RichText::new("Running cargo check in isolated workspace")
                        .size(FONT_SIZE_SMALL_PX)
                        .color(palette().text_muted),
                );
            } else if let Some(result) = compile_result {
                if result.is_success {
                    allocate_and_paint_glyph(
                        ui,
                        CHECKMARK_ICON_SIZE_PX,
                        GlyphKind::CheckMark,
                        palette().status_running_ink,
                    );
                    ui.label(rich_semibold(
                        format!("Compiled cleanly in {} ms", result.duration_ms),
                        FONT_SIZE_SMALL_PX,
                        palette().status_running_ink,
                    ));
                    ui.label(
                        RichText::new("Zero warnings, zero errors")
                            .size(FONT_SIZE_SMALL_PX)
                            .color(palette().text_muted),
                    );
                } else {
                    allocate_and_paint_glyph(
                        ui,
                        CHECKMARK_ICON_SIZE_PX + 1.0,
                        GlyphKind::WarningTriangle,
                        palette().status_danger_ink,
                    );
                    ui.label(rich_semibold(
                        format!("Compilation failed in {} ms", result.duration_ms),
                        FONT_SIZE_SMALL_PX,
                        palette().status_danger_ink,
                    ));
                }
            } else {
                allocate_and_paint_glyph(
                    ui,
                    CHECKMARK_ICON_SIZE_PX,
                    GlyphKind::CodeBrackets,
                    palette().text_muted,
                );
                ui.label(rich_semibold(
                    "Ready to compile",
                    FONT_SIZE_SMALL_PX,
                    palette().text_primary,
                ));
                ui.label(
                    RichText::new("Click Compile & Check to verify this Rust script")
                        .size(FONT_SIZE_SMALL_PX)
                        .color(palette().text_muted),
                );
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(rich_mono(
                    format!("{line_count} lines"),
                    FONT_SIZE_SMALL_PX,
                    palette().text_muted,
                ));
            });
        });
    });
}

fn render_expanded_diagnostics_pane(
    ui: &mut Ui,
    compile_result: &CompileResultSnapshot,
    line_count: usize,
    diagnostics_height_px: f32,
) {
    let error_count = compile_result
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
        .count();
    let warning_count = compile_result
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == DiagnosticSeverity::Warning)
        .count();

    render_diagnostics_container(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(rich_semibold(
                "Compiler Diagnostics",
                FONT_SIZE_SMALL_PX,
                palette().text_primary,
            ));
            if error_count > 0 {
                render_badge_pill(
                    ui,
                    &format!("{error_count} error(s)"),
                    palette().status_danger_tint,
                    palette().status_danger_ink,
                    palette().status_danger_ink,
                );
            }
            if warning_count > 0 {
                render_badge_pill(
                    ui,
                    &format!("{warning_count} warning(s)"),
                    palette().accent_tint,
                    palette().accent_primary,
                    palette().accent_primary,
                );
            }
            ui.label(rich_mono(
                format!("{} ms", compile_result.duration_ms),
                FONT_SIZE_SMALL_PX,
                palette().text_muted,
            ));

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(rich_mono(
                    format!("{line_count} lines"),
                    FONT_SIZE_SMALL_PX,
                    palette().text_muted,
                ));
            });
        });

        ui.add_space(4.0);
        ScrollArea::vertical()
            .id_salt("rust_compiler_diagnostics_scroll")
            .max_height((diagnostics_height_px - DIAGNOSTICS_EXPANDED_HEADER_OVERHEAD_PX).max(40.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for diagnostic in &compile_result.diagnostics {
                    render_single_diagnostic_row(ui, diagnostic);
                    ui.add_space(4.0);
                }
            });
    });
}

fn render_single_diagnostic_row(ui: &mut Ui, diagnostic: &CompilerDiagnostic) {
    let (severity_label, badge_fill, badge_ink, badge_border) = match diagnostic.severity {
        DiagnosticSeverity::Error => (
            "ERROR",
            palette().status_danger_tint,
            palette().status_danger_ink,
            palette().status_danger_ink,
        ),
        DiagnosticSeverity::Warning => (
            "WARN",
            palette().accent_tint,
            palette().accent_primary,
            palette().accent_primary,
        ),
        DiagnosticSeverity::Note => (
            "NOTE",
            palette().surface_elevated,
            palette().status_info_ink,
            palette().border_subtle,
        ),
    };

    ui.horizontal_wrapped(|ui| {
        render_badge_pill(ui, severity_label, badge_fill, badge_ink, badge_border);
        if let Some(line_number) = diagnostic.line_number {
            let location_text = match diagnostic.column_number {
                Some(column_number) => format!("L{line_number}:C{column_number}"),
                None => format!("L{line_number}"),
            };
            ui.label(rich_mono(
                location_text,
                FONT_SIZE_SMALL_PX,
                palette().accent_primary,
            ));
        }
        ui.label(
            RichText::new(&diagnostic.message)
                .size(FONT_SIZE_SMALL_PX)
                .color(palette().text_primary),
        );
    });

    if let Some(excerpt) = &diagnostic.rendered_excerpt {
        let trimmed_excerpt = excerpt.trim();
        if !trimmed_excerpt.is_empty() {
            ui.label(rich_mono(
                trimmed_excerpt,
                FONT_SIZE_SMALL_PX,
                palette().text_muted,
            ));
        }
    }
}
