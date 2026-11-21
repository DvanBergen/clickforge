//! Breathing halo drawn around the block that is currently executing.

use egui::{CornerRadius, Painter, Rect, Stroke, StrokeKind};

use crate::ui::theme::{CORNER_RADIUS_SM_PX, palette, with_alpha};

const HALO_EXPANSION_PX: f32 = 3.0;
const HALO_STROKE_WIDTH_PX: f32 = 2.0;
const HALO_BASE_ALPHA: u8 = 60;
const HALO_PULSE_ALPHA_RANGE: f32 = 90.0;

/// Paints an outer ring whose alpha follows `pulse_factor` (0.0 to 1.0) around `block_bounds`.
pub(super) fn paint_active_block_halo(painter: &Painter, block_bounds: Rect, pulse_factor: f32) {
    let clamped_pulse = pulse_factor.clamp(0.0, 1.0);
    let halo_alpha = HALO_BASE_ALPHA.saturating_add((HALO_PULSE_ALPHA_RANGE * clamped_pulse) as u8);
    let halo_color = with_alpha(palette().status_running, halo_alpha);
    painter.rect_stroke(
        block_bounds.expand(HALO_EXPANSION_PX),
        CornerRadius::same(CORNER_RADIUS_SM_PX),
        Stroke::new(HALO_STROKE_WIDTH_PX, halo_color),
        StrokeKind::Outside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halo_alpha_stays_inside_documented_range() {
        let lowest_alpha = HALO_BASE_ALPHA;
        let highest_alpha = HALO_BASE_ALPHA.saturating_add(HALO_PULSE_ALPHA_RANGE as u8);
        assert_eq!(lowest_alpha, 60);
        assert_eq!(highest_alpha, 150);
    }
}
