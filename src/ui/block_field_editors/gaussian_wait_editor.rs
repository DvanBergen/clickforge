//! Gaussian wait block sentence and its distribution tuning popover.

use std::ops::RangeInclusive;

use clickforge_sdk::GaussianRangeMs;
use egui::{Button, CornerRadius, Id, Popup, PopupCloseBehavior, Sense, Stroke, TextStyle, Ui};

use crate::models::BlockId;
use crate::models::validation::MAX_WAIT_DELAY_MS;
use crate::ui::theme::{
    BlockVisualColors, CORNER_RADIUS_PILL_PX, CORNER_RADIUS_SM_PX, FONT_SIZE_BODY_PX,
    FONT_SIZE_SMALL_PX, palette, rich_mono_bold, rich_semibold,
};

use super::{
    PILL_TEXT_SIZE_PX, render_f64_pill, render_lead_verb, render_muted_word, render_u64_pill,
};

const MAX_GAUSSIAN_STD_DEV_MS: f64 = 100_000.0;
const GAUSSIAN_POPUP_WIDTH_PX: f32 = 256.0;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_gaussian_wait_sentence(
    ui: &mut Ui,
    id_namespace: &str,
    block_id: BlockId,
    base_delay_ms: &mut u64,
    min_offset_ms: &mut f64,
    max_offset_ms: &mut f64,
    mean_offset_ms: &mut f64,
    std_dev_ms: &mut f64,
    visual_colors: BlockVisualColors,
) -> bool {
    let max_wait_f64_ms = MAX_WAIT_DELAY_MS as f64;
    let mut did_change = false;
    render_lead_verb(ui, "Wait", visual_colors);
    did_change |= render_u64_pill(ui, base_delay_ms, 0..=MAX_WAIT_DELAY_MS);
    render_muted_word(ui, "ms  + Gaussian", visual_colors);
    did_change |= render_f64_pill(ui, min_offset_ms, 0.0..=max_wait_f64_ms, 0.5, 1);
    render_muted_word(ui, "..", visual_colors);
    did_change |= render_f64_pill(ui, max_offset_ms, 0.0..=max_wait_f64_ms, 0.5, 1);
    render_muted_word(ui, "ms", visual_colors);

    let is_valid = validate_gaussian_wait_preview(
        *base_delay_ms,
        *min_offset_ms,
        *max_offset_ms,
        *mean_offset_ms,
        *std_dev_ms,
    )
    .is_ok();
    let summary_label = format!(
        "μ {} / σ {} ▾",
        format_compact_number(*mean_offset_ms),
        format_compact_number(*std_dev_ms)
    );
    let border_color = if is_valid {
        visual_colors.pill_well_border
    } else {
        palette().status_danger_ink
    };
    let pill = Button::new(rich_mono_bold(
        summary_label,
        PILL_TEXT_SIZE_PX,
        visual_colors.text_primary,
    ))
    .fill(visual_colors.badge_bg)
    .stroke(Stroke::new(1.0, border_color))
    .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
    .sense(Sense::click_and_drag());
    let trigger_response = ui
        .add(pill)
        .on_hover_text("Tune Gaussian mean offset and standard deviation");

    let popup_id = Id::unique((id_namespace, "gaussian_tune_popup", block_id.0));
    Popup::from_toggle_button_response(&trigger_response)
        .id(popup_id)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .width(GAUSSIAN_POPUP_WIDTH_PX)
        .show(|ui| {
            did_change |= render_gaussian_distribution_popover(
                ui,
                *base_delay_ms,
                min_offset_ms,
                max_offset_ms,
                mean_offset_ms,
                std_dev_ms,
            );
        });
    did_change
}

fn validate_gaussian_wait_preview(
    base_delay_ms: u64,
    min_offset_ms: f64,
    max_offset_ms: f64,
    mean_offset_ms: f64,
    std_dev_ms: f64,
) -> Result<(), String> {
    GaussianRangeMs::new(min_offset_ms, max_offset_ms, mean_offset_ms, std_dev_ms)
        .map_err(|validation_error| validation_error.to_string())?;
    let max_total_ms = base_delay_ms.saturating_add(max_offset_ms.ceil().max(0.0) as u64);
    let max_total_f64_ms = (base_delay_ms as f64) + max_offset_ms;
    if max_total_ms > MAX_WAIT_DELAY_MS || max_total_f64_ms > (MAX_WAIT_DELAY_MS as f64) {
        return Err(format!(
            "Base wait plus max offset ({max_total_ms} ms) exceeds {MAX_WAIT_DELAY_MS} ms limit."
        ));
    }
    Ok(())
}

fn render_gaussian_distribution_popover(
    ui: &mut Ui,
    base_delay_ms: u64,
    min_offset_ms: &mut f64,
    max_offset_ms: &mut f64,
    mean_offset_ms: &mut f64,
    std_dev_ms: &mut f64,
) -> bool {
    let max_wait_f64_ms = MAX_WAIT_DELAY_MS as f64;
    ui.style_mut().drag_value_text_style = TextStyle::Monospace;
    let mut did_change = false;
    ui.label(rich_semibold(
        "Gaussian Distribution",
        FONT_SIZE_BODY_PX,
        palette().text_primary,
    ));
    ui.add_space(4.0);
    did_change |= render_popover_ms_row(
        ui,
        "Mean Offset",
        mean_offset_ms,
        0.0..=max_wait_f64_ms,
        0.5,
        1,
    );
    did_change |= render_popover_ms_row(
        ui,
        "Std-Dev (σ)",
        std_dev_ms,
        0.0..=MAX_GAUSSIAN_STD_DEV_MS,
        0.1,
        2,
    );
    ui.add_space(6.0);

    match validate_gaussian_wait_preview(
        base_delay_ms,
        *min_offset_ms,
        *max_offset_ms,
        *mean_offset_ms,
        *std_dev_ms,
    ) {
        Ok(()) => {
            let base_ms = base_delay_ms as f64;
            let text = format!(
                "Total: {}..{} ms (μ {} ms)",
                format_compact_number(base_ms + *min_offset_ms),
                format_compact_number(base_ms + *max_offset_ms),
                format_compact_number(base_ms + *mean_offset_ms),
            );
            ui.label(rich_mono_bold(
                text,
                FONT_SIZE_SMALL_PX,
                palette().status_running_ink,
            ));
        }
        Err(validation_error) => {
            ui.label(rich_semibold(
                validation_error,
                FONT_SIZE_SMALL_PX,
                palette().status_danger_ink,
            ));
            if *min_offset_ms > *max_offset_ms {
                ui.add_space(4.0);
                let swap_button = Button::new(rich_semibold(
                    "Swap Min / Max",
                    FONT_SIZE_SMALL_PX,
                    palette().text_primary,
                ))
                .fill(palette().surface_hover)
                .stroke(Stroke::new(1.0, palette().border_strong))
                .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX));
                if ui.add(swap_button).clicked() {
                    std::mem::swap(min_offset_ms, max_offset_ms);
                    if *mean_offset_ms < *min_offset_ms || *mean_offset_ms > *max_offset_ms {
                        *mean_offset_ms = (*min_offset_ms + *max_offset_ms) * 0.5;
                    }
                    did_change = true;
                }
            } else if GaussianRangeMs::new(
                *min_offset_ms,
                *max_offset_ms,
                *mean_offset_ms,
                *std_dev_ms,
            )
            .is_err()
            {
                ui.add_space(4.0);
                let center_button = Button::new(rich_semibold(
                    "Auto-Center Mean",
                    FONT_SIZE_SMALL_PX,
                    palette().text_primary,
                ))
                .fill(palette().surface_hover)
                .stroke(Stroke::new(1.0, palette().border_strong))
                .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX));
                if ui.add(center_button).clicked() {
                    *mean_offset_ms = (*min_offset_ms + *max_offset_ms) * 0.5;
                    did_change = true;
                }
            }
        }
    }
    did_change
}

fn render_popover_ms_row(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    bounds: RangeInclusive<f64>,
    speed: f64,
    max_decimals: usize,
) -> bool {
    let mut did_change = false;
    ui.horizontal(|ui| {
        ui.label(rich_semibold(
            label,
            FONT_SIZE_SMALL_PX,
            palette().text_muted,
        ));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(rich_semibold(
                "ms",
                FONT_SIZE_SMALL_PX,
                palette().text_muted,
            ));
            did_change = render_f64_pill(ui, value, bounds, speed, max_decimals);
        });
    });
    did_change
}

fn format_compact_number(value: f64) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if (rounded - rounded.round()).abs() < 0.01 {
        format!("{rounded:.0}")
    } else {
        format!("{rounded:.1}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaussian_preview_validation_rejects_total_over_max_wait_limit() {
        assert!(validate_gaussian_wait_preview(500_000, 10.0, 100_000.0, 50_000.0, 5.0).is_ok());
        assert!(validate_gaussian_wait_preview(500_000, 10.0, 100_001.0, 50_000.0, 5.0).is_err());
        assert!(validate_gaussian_wait_preview(600_000, 0.0, 0.1, 0.0, 1.0).is_err());
        assert!(validate_gaussian_wait_preview(45, 30.0, 10.0, 20.0, 2.0).is_err());
    }
}
