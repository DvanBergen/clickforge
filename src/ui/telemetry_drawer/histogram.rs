use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Painter, Rect, RichText, Sense,
    Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::models::{
    BlockCategory, CustomBlockDefinition, MAX_CUSTOM_BLOCK_CALL_DEPTH, ScriptDocument, ScriptMode,
    ScriptRuntimeStatus, StatementBlock, StatementKind, lookup_custom_block,
};
use crate::ui::glyphs::{GlyphKind, allocate_and_paint_glyph};
use crate::ui::theme::{
    CORNER_RADIUS_SM_PX, FONT_SIZE_SMALL_PX, category_color, paint_card_top_highlight, palette,
    rich_mono, rich_semibold,
};

use super::{
    GaussianHistogramCache, compute_delay_sample_stats, format_delay_stats_tooltip,
    render_small_button,
};

const HISTOGRAM_CHROME_HEIGHT_PX: f32 = 62.0;
const HISTOGRAM_AXIS_HEIGHT_PX: f32 = 19.0;
const HISTOGRAM_INSET_PX: f32 = 6.0;
const BAR_GAP_PX: f32 = 2.0;
const HISTOGRAM_GLYPH_SIZE_PX: f32 = 13.0;

/// Extracted timing parameters for the first `WaitRandomGaussian` block in a Visual Blocks script.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct GaussianBlockPreview {
    pub(super) base_delay_ms: u64,
    pub(super) min_offset_ms: f64,
    pub(super) max_offset_ms: f64,
    pub(super) mean_offset_ms: f64,
    pub(super) std_dev_ms: f64,
}

impl GaussianBlockPreview {
    pub(super) fn is_inverted_range(self) -> bool {
        self.min_offset_ms.is_finite()
            && self.max_offset_ms.is_finite()
            && self.min_offset_ms > self.max_offset_ms
    }

    pub(super) fn has_valid_plot_bounds(self) -> bool {
        self.min_offset_ms.is_finite()
            && self.max_offset_ms.is_finite()
            && self.mean_offset_ms.is_finite()
            && self.std_dev_ms.is_finite()
            && self.min_offset_ms <= self.max_offset_ms
    }
}

/// Renders the left Gaussian timing preview column inside the expanded telemetry drawer.
pub(super) fn render_histogram_column(
    ui: &mut Ui,
    active_script: Option<&ScriptDocument>,
    custom_blocks: &[CustomBlockDefinition],
    active_status: Option<&ScriptRuntimeStatus>,
    recent_delay_samples_ms: &[u64],
    histogram_cache: &mut GaussianHistogramCache,
    body_height_px: f32,
) {
    let preview_block = active_script
        .and_then(|script| find_first_gaussian_block_for_script(script, custom_blocks));
    let is_rust_mode = active_script.is_some_and(|script| script.mode == ScriptMode::AdvancedRust);

    ui.horizontal(|ui| {
        allocate_and_paint_glyph(
            ui,
            HISTOGRAM_GLYPH_SIZE_PX,
            GlyphKind::GaussianWave,
            category_color(BlockCategory::Timing),
        );
        ui.label(rich_semibold(
            "Gaussian Delay",
            FONT_SIZE_SMALL_PX,
            palette().text_primary,
        ));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let hide = render_small_button(
                ui,
                "Hide Histogram",
                true,
                Color32::TRANSPARENT,
                palette().text_muted,
            );
            if hide.clicked() {
                histogram_cache.is_histogram_hidden = true;
            }
        });
    });

    ui.add_space(4.0);
    let plot_height_px = (body_height_px - HISTOGRAM_CHROME_HEIGHT_PX).clamp(64.0, 98.0);
    if let Some(gaussian) = preview_block {
        if !gaussian.has_valid_plot_bounds() {
            render_invalid_gaussian_range_box(ui, gaussian, plot_height_px);
        } else {
            let buckets = histogram_cache.buckets_for(
                gaussian.min_offset_ms,
                gaussian.max_offset_ms,
                gaussian.mean_offset_ms,
                gaussian.std_dev_ms,
            );
            let live_delay_ms = active_status.and_then(|status| status.last_sampled_delay_ms);
            paint_histogram_plot(ui, buckets, gaussian, live_delay_ms, plot_height_px);
        }
    } else {
        let empty_message = if is_rust_mode {
            "Gaussian block preview applies to Visual Blocks scripts. Live delay samples appear below."
        } else {
            "Add a Wait Gaussian block to preview its timing distribution."
        };
        render_empty_histogram_box(ui, empty_message, plot_height_px);
    }

    ui.add_space(4.0);
    render_delay_summary_line(
        ui,
        active_script.is_some(),
        active_status,
        recent_delay_samples_ms,
        preview_block,
    );
}

/// Finds the first `WaitRandomGaussian` block in a Visual Blocks script, recursing into custom tiles.
/// Returns `None` for `ScriptMode::AdvancedRust` scripts.
pub(super) fn find_first_gaussian_block_for_script(
    script: &ScriptDocument,
    custom_blocks: &[CustomBlockDefinition],
) -> Option<GaussianBlockPreview> {
    if script.mode == ScriptMode::AdvancedRust {
        return None;
    }
    let mut active_tile_stack: Vec<&str> = Vec::with_capacity(MAX_CUSTOM_BLOCK_CALL_DEPTH);
    find_first_gaussian_in_statements(
        &script.visual_program.statements,
        custom_blocks,
        &mut active_tile_stack,
    )
}

fn find_first_gaussian_in_statements<'library>(
    statements: &[StatementBlock],
    custom_blocks: &'library [CustomBlockDefinition],
    active_tile_stack: &mut Vec<&'library str>,
) -> Option<GaussianBlockPreview> {
    for block in statements {
        let found = match &block.kind {
            StatementKind::WaitRandomGaussian {
                base_delay_ms,
                min_offset_ms,
                max_offset_ms,
                mean_offset_ms,
                std_dev_ms,
            } => Some(GaussianBlockPreview {
                base_delay_ms: *base_delay_ms,
                min_offset_ms: *min_offset_ms,
                max_offset_ms: *max_offset_ms,
                mean_offset_ms: *mean_offset_ms,
                std_dev_ms: *std_dev_ms,
            }),
            StatementKind::IfThen { then_blocks, .. } => {
                find_first_gaussian_in_statements(then_blocks, custom_blocks, active_tile_stack)
            }
            StatementKind::IfThenElse {
                then_blocks,
                else_blocks,
                ..
            } => find_first_gaussian_in_statements(then_blocks, custom_blocks, active_tile_stack)
                .or_else(|| {
                    find_first_gaussian_in_statements(else_blocks, custom_blocks, active_tile_stack)
                }),
            StatementKind::WhileCondition { body_blocks, .. }
            | StatementKind::RepeatCount { body_blocks, .. } => {
                find_first_gaussian_in_statements(body_blocks, custom_blocks, active_tile_stack)
            }
            StatementKind::RunCustomBlock {
                custom_block_id, ..
            } => {
                if active_tile_stack.len() >= MAX_CUSTOM_BLOCK_CALL_DEPTH
                    || active_tile_stack.contains(&custom_block_id.as_str())
                {
                    None
                } else if let Some(tile_definition) =
                    lookup_custom_block(custom_blocks, custom_block_id)
                {
                    active_tile_stack.push(tile_definition.id.as_str());
                    let nested = find_first_gaussian_in_statements(
                        &tile_definition.statements,
                        custom_blocks,
                        active_tile_stack,
                    );
                    active_tile_stack.pop();
                    nested
                } else {
                    None
                }
            }
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

fn render_empty_histogram_box(ui: &mut Ui, message: &str, plot_height_px: f32) {
    let box_response = Frame::NONE
        .fill(palette().surface_code)
        .stroke(Stroke::new(1.0, palette().border_subtle))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_size(vec2(
                ui.available_width(),
                (plot_height_px - 20.0).max(36.0),
            ));
            ui.label(
                RichText::new(message)
                    .size(FONT_SIZE_SMALL_PX)
                    .color(palette().text_muted),
            );
        });
    paint_card_top_highlight(ui.painter(), box_response.response.rect);
}

fn render_invalid_gaussian_range_box(
    ui: &mut Ui,
    gaussian: GaussianBlockPreview,
    plot_height_px: f32,
) {
    let (heading, detail) = if gaussian.is_inverted_range() {
        (
            "Invalid range (min > max)",
            format!(
                "min {:.1} ms exceeds max {:.1} ms",
                gaussian.min_offset_ms, gaussian.max_offset_ms
            ),
        )
    } else {
        (
            "Invalid range (non-finite values)",
            "Update the Wait Gaussian block bounds to finite numbers.".to_string(),
        )
    };

    let response = Frame::NONE
        .fill(palette().status_danger_tint)
        .stroke(Stroke::new(1.0, palette().status_danger_ink))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_size(vec2(
                ui.available_width(),
                (plot_height_px - 20.0).max(36.0),
            ));
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    allocate_and_paint_glyph(
                        ui,
                        HISTOGRAM_GLYPH_SIZE_PX,
                        GlyphKind::WarningTriangle,
                        palette().status_danger_ink,
                    );
                    ui.label(rich_semibold(
                        heading,
                        FONT_SIZE_SMALL_PX,
                        palette().status_danger_ink,
                    ));
                });
                ui.add_space(2.0);
                ui.label(rich_mono(
                    detail,
                    FONT_SIZE_SMALL_PX - 0.5,
                    palette().text_muted,
                ));
            });
        })
        .response;
    paint_card_top_highlight(ui.painter(), response.rect);
    response.on_hover_text(
        "Histogram preview paused until min offset is less than or equal to max offset.",
    );
}

fn paint_histogram_plot(
    ui: &mut Ui,
    buckets: &[u32],
    gaussian: GaussianBlockPreview,
    live_delay_ms: Option<u64>,
    plot_height_px: f32,
) {
    let plot_size = vec2(ui.available_width().max(200.0), plot_height_px);
    let (plot_rect, response) = ui.allocate_exact_size(plot_size, Sense::hover());
    let painter = ui
        .painter()
        .with_clip_rect(plot_rect.intersect(ui.clip_rect()));
    let radius = CornerRadius::same(CORNER_RADIUS_SM_PX);
    painter.rect(
        plot_rect,
        radius,
        palette().bg_canvas,
        Stroke::new(1.0, palette().border_subtle),
        StrokeKind::Inside,
    );
    paint_card_top_highlight(&painter, plot_rect);

    let bar_bottom_y_px = (plot_rect.max.y - HISTOGRAM_AXIS_HEIGHT_PX).max(plot_rect.min.y + 18.0);
    let bars_rect = Rect::from_min_max(
        pos2(
            plot_rect.min.x + HISTOGRAM_INSET_PX,
            plot_rect.min.y + HISTOGRAM_INSET_PX,
        ),
        pos2(plot_rect.max.x - HISTOGRAM_INSET_PX, bar_bottom_y_px),
    );
    let baseline = [
        pos2(bars_rect.min.x, bar_bottom_y_px),
        pos2(bars_rect.max.x, bar_bottom_y_px),
    ];
    painter.line_segment(baseline, Stroke::new(1.0, palette().border_strong));

    if !buckets.is_empty() {
        let max_count = buckets.iter().copied().max().unwrap_or(1).max(1) as f32;
        let count_f32 = buckets.len() as f32;
        let total_gaps_px = BAR_GAP_PX * (count_f32 - 1.0).max(0.0);
        let bar_width_px = ((bars_rect.width() - total_gaps_px) / count_f32).max(2.0);
        let max_height_px = (bars_rect.height() - 2.0).max(4.0);
        let bar_radius = CornerRadius {
            nw: 2,
            ne: 2,
            sw: 0,
            se: 0,
        };
        for (bucket_index, bucket_count) in buckets.iter().enumerate() {
            let height_px = (max_height_px * (*bucket_count as f32 / max_count)).max(1.0);
            let left_x_px = bars_rect.min.x + (bucket_index as f32) * (bar_width_px + BAR_GAP_PX);
            let min_point = pos2(left_x_px, bar_bottom_y_px - height_px);
            let max_point = pos2(left_x_px + bar_width_px, bar_bottom_y_px);
            painter.rect_filled(
                Rect::from_min_max(min_point, max_point),
                bar_radius,
                category_color(BlockCategory::Timing),
            );
        }
    }

    let span_ms = (gaussian.max_offset_ms - gaussian.min_offset_ms).max(0.001);
    let mean_ratio = ((gaussian.mean_offset_ms - gaussian.min_offset_ms) / span_ms).clamp(0.0, 1.0);
    let mean_x_px = bars_rect.min.x + bars_rect.width() * (mean_ratio as f32);
    let mean_line = [
        pos2(mean_x_px, bars_rect.min.y),
        pos2(mean_x_px, bar_bottom_y_px),
    ];
    painter.line_segment(mean_line, Stroke::new(1.5, palette().accent_primary));

    if let Some(sampled_total_ms) = live_delay_ms {
        let offset_ms = (sampled_total_ms as f64) - (gaussian.base_delay_ms as f64);
        let ratio = ((offset_ms - gaussian.min_offset_ms) / span_ms).clamp(0.0, 1.0);
        let sample_x_px = bars_rect.min.x + bars_rect.width() * (ratio as f32);
        painter.circle_filled(
            pos2(sample_x_px, bars_rect.min.y + 4.0),
            3.5,
            palette().status_running_ink,
        );
    }

    paint_x_axis_ticks(&painter, plot_rect, bars_rect, gaussian, mean_x_px);
    let base_ms = gaussian.base_delay_ms as f64;
    let tooltip = format!(
        "Base: {} ms\nOffset: {:.1} .. {:.1} ms\nMean: {:.1} ms (total {:.1} ms)\nStd Dev: {:.1} ms\nTotal: {:.1} .. {:.1} ms",
        gaussian.base_delay_ms,
        gaussian.min_offset_ms,
        gaussian.max_offset_ms,
        gaussian.mean_offset_ms,
        base_ms + gaussian.mean_offset_ms,
        gaussian.std_dev_ms,
        base_ms + gaussian.min_offset_ms,
        base_ms + gaussian.max_offset_ms,
    );
    response.on_hover_text(tooltip);
}

fn paint_x_axis_ticks(
    painter: &Painter,
    plot_rect: Rect,
    bars_rect: Rect,
    gaussian: GaussianBlockPreview,
    mean_x_px: f32,
) {
    let font = FontId::monospace((FONT_SIZE_SMALL_PX - 1.5).max(9.5));
    let axis_y_px = (bars_rect.max.y + plot_rect.max.y) * 0.5;
    let base_ms = gaussian.base_delay_ms as f64;
    let layout_tick = |prefix: &str, value_ms: f64, color: Color32| {
        let label = format!("{prefix} {}", format_compact_ms(value_ms));
        painter.layout_no_wrap(label, font.clone(), color)
    };
    let min_galley = layout_tick(
        "min",
        base_ms + gaussian.min_offset_ms,
        palette().text_muted,
    );
    let max_galley = layout_tick(
        "max",
        base_ms + gaussian.max_offset_ms,
        palette().text_muted,
    );
    let mean_galley = layout_tick(
        "mean",
        base_ms + gaussian.mean_offset_ms,
        palette().accent_primary,
    );

    let tick_y_px = axis_y_px - min_galley.size().y * 0.5;
    let min_width_px = min_galley.size().x;
    let max_width_px = max_galley.size().x;
    let mean_width_px = mean_galley.size().x;
    painter.galley(
        pos2(bars_rect.min.x, tick_y_px),
        min_galley,
        palette().text_muted,
    );
    painter.galley(
        pos2(bars_rect.max.x - max_width_px, tick_y_px),
        max_galley,
        palette().text_muted,
    );

    let min_allowed_x_px = bars_rect.min.x + min_width_px + 8.0;
    let max_allowed_x_px = bars_rect.max.x - max_width_px - 8.0 - mean_width_px;
    if max_allowed_x_px >= min_allowed_x_px {
        let clamped_x_px =
            (mean_x_px - mean_width_px * 0.5).clamp(min_allowed_x_px, max_allowed_x_px);
        painter.galley(
            pos2(clamped_x_px, tick_y_px),
            mean_galley,
            palette().accent_primary,
        );
    }
}

fn format_compact_ms(milliseconds: f64) -> String {
    if (milliseconds.round() - milliseconds).abs() < 0.05 {
        format!("{:.0}ms", milliseconds)
    } else {
        format!("{:.1}ms", milliseconds)
    }
}

fn render_delay_summary_line(
    ui: &mut Ui,
    has_selected_script: bool,
    active_status: Option<&ScriptRuntimeStatus>,
    recent_delay_samples_ms: &[u64],
    preview_block: Option<GaussianBlockPreview>,
) {
    let selected_script_has_samples = !has_selected_script
        || active_status.is_some_and(|status| status.last_sampled_delay_ms.is_some());
    if selected_script_has_samples
        && let Some((count, average_ms, min_ms, max_ms)) =
            compute_delay_sample_stats(recent_delay_samples_ms)
    {
        let summary = format!("n={count}  avg {average_ms:.1} ms  [{min_ms}..{max_ms} ms]");
        let response = ui.label(rich_mono(
            summary,
            FONT_SIZE_SMALL_PX,
            palette().text_primary,
        ));
        if let Some(tooltip) = format_delay_stats_tooltip(recent_delay_samples_ms) {
            response.on_hover_text(tooltip);
        }
        return;
    }

    let idle_text = match preview_block {
        Some(gaussian) if !gaussian.has_valid_plot_bounds() => {
            "Fix Wait Gaussian bounds to sample delays".to_string()
        }
        Some(gaussian) => format!(
            "Base {} ms | sd {:.1} ms | Waiting",
            gaussian.base_delay_ms, gaussian.std_dev_ms
        ),
        None => "Waiting for live script samples".to_string(),
    };
    ui.label(rich_mono(
        idle_text,
        FONT_SIZE_SMALL_PX,
        palette().text_muted,
    ))
    .on_hover_text("Live timing samples appear once the selected script executes");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BlockId, CustomBlockColor, TargetScope};

    #[test]
    fn find_first_gaussian_returns_none_for_rust_mode_and_recurses_into_custom_tiles() {
        let tile = CustomBlockDefinition::from_statements(
            "Humanized Wait",
            "",
            CustomBlockColor::Teal,
            vec![StatementBlock {
                id: BlockId(1),
                kind: StatementKind::WaitRandomGaussian {
                    base_delay_ms: 45,
                    min_offset_ms: 10.0,
                    max_offset_ms: 20.0,
                    mean_offset_ms: 15.0,
                    std_dev_ms: 2.5,
                },
            }],
        );
        let tile_id = tile.id.clone();

        let mut visual_script =
            ScriptDocument::new_blank("Visual", TargetScope::Global, ScriptMode::VisualBlocks);
        visual_script
            .visual_program
            .append_root_block(StatementKind::RunCustomBlock {
                custom_block_id: tile_id,
                cached_name: "Humanized Wait".to_string(),
            });

        let found =
            find_first_gaussian_block_for_script(&visual_script, std::slice::from_ref(&tile));
        assert_eq!(found.map(|preview| preview.base_delay_ms), Some(45));

        visual_script.mode = ScriptMode::AdvancedRust;
        assert_eq!(
            find_first_gaussian_block_for_script(&visual_script, std::slice::from_ref(&tile)),
            None
        );
    }

    #[test]
    fn inverted_gaussian_bounds_are_flagged_invalid() {
        let inverted = GaussianBlockPreview {
            base_delay_ms: 45,
            min_offset_ms: 30.0,
            max_offset_ms: 10.0,
            mean_offset_ms: 20.0,
            std_dev_ms: 2.5,
        };
        assert!(inverted.is_inverted_range());
        assert!(!inverted.has_valid_plot_bounds());
    }
}
