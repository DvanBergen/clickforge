//! Unified painted vector glyph kit for ClickForge UI chrome, canvas controls, and recipe pills.
//!
//! Geometry is normalized to an optically centered square inscribed inside the target `Rect` and
//! takes explicit `Color32` inputs so glyphs stay theme-agnostic and crisp at any size.

use std::f32::consts::{FRAC_PI_2, PI};

use egui::epaint::QuadraticBezierShape;
use egui::{
    Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    pos2, vec2,
};

const MIN_RENDERABLE_SIZE_PX: f32 = 2.0;
const MIN_STROKE_WIDTH_PX: f32 = 0.85;
const MAX_DEFAULT_STROKE_WIDTH_PX: f32 = 2.8;
const DEFAULT_STROKE_RATIO: f32 = 0.095;
const MAX_STROKE_TO_SIDE_RATIO: f32 = 0.25;
const THIN_STROKE_RATIO: f32 = 0.78;
const HALF_RATIO: f32 = 0.5;
const LEAF_CURVE_SEGMENT_COUNT: usize = 10;
const FLAME_CURVE_SEGMENT_COUNT: usize = 6;
const GAUSSIAN_SAMPLE_COUNT: usize = 14;
const ARC_SEGMENT_COUNT: usize = 12;
const ARROW_WING_SPREAD_RADIANS: f32 = 0.58;
const GAUSSIAN_CENTER_RATIO: f32 = 0.50;
const GAUSSIAN_SIGMA_RATIO: f32 = 0.16;

type NormPoint = (f32, f32);

/// Complete catalog of painted vector glyphs shared across ClickForge UI surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GlyphKind {
    CoffeeCup,
    BotanicalLeaf,
    HearthFlame,
    MouseClick,
    MouseHold,
    Keyboard,
    Clock,
    GaussianWave,
    ShieldKill,
    TargetCrosshair,
    PlayTriangle,
    PauseBars,
    StopSquare,
    SparkTile,
    BranchFork,
    LoopArrows,
    CheckMark,
    WarningTriangle,
    Sliders,
    CodeBrackets,
    TriggerBolt,
    ChevronRight,
    ShuffleArrows,
    VariableTag,
}

/// Every supported `GlyphKind` in deterministic catalog order.
pub const ALL_GLYPH_KINDS: [GlyphKind; 24] = [
    GlyphKind::CoffeeCup,
    GlyphKind::BotanicalLeaf,
    GlyphKind::HearthFlame,
    GlyphKind::MouseClick,
    GlyphKind::MouseHold,
    GlyphKind::Keyboard,
    GlyphKind::Clock,
    GlyphKind::GaussianWave,
    GlyphKind::ShieldKill,
    GlyphKind::TargetCrosshair,
    GlyphKind::PlayTriangle,
    GlyphKind::PauseBars,
    GlyphKind::StopSquare,
    GlyphKind::SparkTile,
    GlyphKind::BranchFork,
    GlyphKind::LoopArrows,
    GlyphKind::CheckMark,
    GlyphKind::WarningTriangle,
    GlyphKind::Sliders,
    GlyphKind::CodeBrackets,
    GlyphKind::TriggerBolt,
    GlyphKind::ChevronRight,
    GlyphKind::ShuffleArrows,
    GlyphKind::VariableTag,
];

/// Computes the proportional default stroke width in logical pixels for a glyph of `size_px`.
pub fn default_stroke_width_px(size_px: f32) -> f32 {
    if !size_px.is_finite() || size_px <= 0.0 {
        return MIN_STROKE_WIDTH_PX;
    }
    (size_px * DEFAULT_STROKE_RATIO).clamp(MIN_STROKE_WIDTH_PX, MAX_DEFAULT_STROKE_WIDTH_PX)
}

/// Paints `kind` optically centered inside `rect` with `color` and `stroke_width_px`.
pub fn paint_glyph(
    painter: &Painter,
    rect: Rect,
    kind: GlyphKind,
    color: Color32,
    stroke_width_px: f32,
) {
    let shapes = build_glyph_shapes(rect, kind, color, stroke_width_px);
    if !shapes.is_empty() {
        painter.extend(shapes);
    }
}

/// Paints a filled botanical leaf silhouette in `fill_color` with a contrasting `vein_color` midrib.
pub fn paint_leaf_with_vein(
    painter: &Painter,
    rect: Rect,
    fill_color: Color32,
    vein_color: Color32,
) {
    let shapes = build_leaf_with_vein_shapes(rect, fill_color, vein_color);
    if !shapes.is_empty() {
        painter.extend(shapes);
    }
}

/// Allocates a square `size_px` x `size_px` slot in `ui` and paints `kind` centered inside it.
pub fn allocate_and_paint_glyph(
    ui: &mut Ui,
    size_px: f32,
    kind: GlyphKind,
    color: Color32,
) -> Response {
    let clamped_px = if size_px.is_finite() {
        size_px.max(0.0)
    } else {
        0.0
    };
    let (rect, response) = ui.allocate_exact_size(vec2(clamped_px, clamped_px), Sense::hover());
    paint_glyph(
        ui.painter(),
        rect,
        kind,
        color,
        default_stroke_width_px(clamped_px),
    );
    response
}

/// Builds the vector `egui::Shape` list for `kind` inside `rect` without requiring a `Painter`.
pub fn build_glyph_shapes(
    rect: Rect,
    kind: GlyphKind,
    color: Color32,
    stroke_width_px: f32,
) -> Vec<Shape> {
    let mut shapes = Vec::new();
    let Some(mut canvas) = GlyphCanvas::new(&mut shapes, rect, color, stroke_width_px) else {
        return shapes;
    };
    paint_kind_onto_canvas(&mut canvas, kind);
    shapes
}

/// Builds filled botanical leaf plus contrasting midrib vein shapes for dual-tone theme surfaces.
pub fn build_leaf_with_vein_shapes(
    rect: Rect,
    fill_color: Color32,
    vein_color: Color32,
) -> Vec<Shape> {
    let mut shapes = Vec::new();
    let stroke_px = default_stroke_width_px(rect.width().min(rect.height()));
    let Some(canvas) = GlyphCanvas::new(&mut shapes, rect, fill_color, stroke_px) else {
        return shapes;
    };
    let contour = build_leaf_contour_points(&canvas);
    let vein_px = (canvas.stroke_width_px * THIN_STROKE_RATIO).max(MIN_STROKE_WIDTH_PX);
    let midrib = [canvas.point(0.26, 0.76), canvas.point(0.72, 0.28)];
    let stem = [canvas.point(0.14, 0.88), canvas.point(0.26, 0.76)];
    let stem_stroke = canvas.stroke(false);
    canvas
        .shapes
        .push(Shape::convex_polygon(contour, fill_color, Stroke::NONE));
    canvas.shapes.push(Shape::line_segment(
        midrib,
        Stroke::new(vein_px, vein_color),
    ));
    canvas.shapes.push(Shape::line_segment(stem, stem_stroke));
    shapes
}

struct GlyphCanvas<'shapes> {
    shapes: &'shapes mut Vec<Shape>,
    origin_x_px: f32,
    origin_y_px: f32,
    side_px: f32,
    color: Color32,
    stroke_width_px: f32,
}

impl<'shapes> GlyphCanvas<'shapes> {
    fn new(
        shapes: &'shapes mut Vec<Shape>,
        rect: Rect,
        color: Color32,
        stroke_width_px: f32,
    ) -> Option<Self> {
        let side_px = rect.width().min(rect.height());
        if !rect.is_finite() || !side_px.is_finite() || side_px < MIN_RENDERABLE_SIZE_PX {
            return None;
        }
        let max_stroke_px = side_px * MAX_STROKE_TO_SIDE_RATIO;
        let resolved_px = if stroke_width_px.is_finite() && stroke_width_px > 0.0 {
            stroke_width_px.clamp(MIN_STROKE_WIDTH_PX, max_stroke_px)
        } else {
            default_stroke_width_px(side_px)
        };
        let center = rect.center();
        let half_side_px = side_px * HALF_RATIO;
        Some(Self {
            shapes,
            origin_x_px: center.x - half_side_px,
            origin_y_px: center.y - half_side_px,
            side_px,
            color,
            stroke_width_px: resolved_px,
        })
    }

    fn point(&self, ratio_x: f32, ratio_y: f32) -> Pos2 {
        pos2(
            self.origin_x_px + self.side_px * ratio_x,
            self.origin_y_px + self.side_px * ratio_y,
        )
    }

    fn map_points(&self, ratios: &[NormPoint]) -> Vec<Pos2> {
        ratios
            .iter()
            .map(|&(ratio_x, ratio_y)| self.point(ratio_x, ratio_y))
            .collect()
    }

    fn sub_rect(&self, bounds: [f32; 4]) -> Rect {
        Rect::from_min_max(
            self.point(bounds[0], bounds[1]),
            self.point(bounds[2], bounds[3]),
        )
    }

    fn stroke(&self, is_thin: bool) -> Stroke {
        let width_px = if is_thin {
            (self.stroke_width_px * THIN_STROKE_RATIO).max(MIN_STROKE_WIDTH_PX)
        } else {
            self.stroke_width_px
        };
        Stroke::new(width_px, self.color)
    }

    fn radius_u8(&self, ratio: f32, min_px: u8, max_px: u8) -> u8 {
        (self.side_px * ratio)
            .round()
            .clamp(f32::from(min_px), f32::from(max_px)) as u8
    }

    fn segments(&mut self, pairs: &[(NormPoint, NormPoint)], is_thin: bool) {
        let stroke = self.stroke(is_thin);
        for &(start, end) in pairs {
            let line = [self.point(start.0, start.1), self.point(end.0, end.1)];
            self.shapes.push(Shape::line_segment(line, stroke));
        }
    }

    fn polyline(&mut self, ratios: &[NormPoint], is_closed: bool) {
        let points = self.map_points(ratios);
        let stroke = self.stroke(false);
        let shape = if is_closed {
            Shape::closed_line(points, stroke)
        } else {
            Shape::line(points, stroke)
        };
        self.shapes.push(shape);
    }

    fn polygon(&mut self, ratios: &[NormPoint]) {
        let points = self.map_points(ratios);
        self.shapes
            .push(Shape::convex_polygon(points, self.color, Stroke::NONE));
    }

    fn rect_outline(&mut self, bounds: [f32; 4], radius_px: u8) {
        let rect = self.sub_rect(bounds);
        let stroke = self.stroke(false);
        self.shapes.push(Shape::rect_stroke(
            rect,
            radius_px,
            stroke,
            StrokeKind::Middle,
        ));
    }

    fn rect_fill(&mut self, bounds: [f32; 4], corner_radius: CornerRadius) {
        let rect = self.sub_rect(bounds);
        self.shapes
            .push(Shape::rect_filled(rect, corner_radius, self.color));
    }

    fn circle(&mut self, center: NormPoint, radius_px: f32, is_filled: bool) {
        let center_point = self.point(center.0, center.1);
        let shape = if is_filled {
            Shape::circle_filled(center_point, radius_px, self.color)
        } else {
            Shape::circle_stroke(center_point, radius_px, self.stroke(false))
        };
        self.shapes.push(shape);
    }

    fn bezier(&mut self, ratios: [NormPoint; 3], is_thin: bool) {
        let control_points = [
            self.point(ratios[0].0, ratios[0].1),
            self.point(ratios[1].0, ratios[1].1),
            self.point(ratios[2].0, ratios[2].1),
        ];
        let stroke = self.stroke(is_thin);
        let shape = QuadraticBezierShape::from_points_stroke(
            control_points,
            false,
            Color32::TRANSPARENT,
            stroke,
        );
        self.shapes.push(Shape::QuadraticBezier(shape));
    }

    fn arc(&mut self, radius_ratio: f32, start_radians: f32, end_radians: f32) {
        let mut points = Vec::with_capacity(ARC_SEGMENT_COUNT + 1);
        for step_index in 0..=ARC_SEGMENT_COUNT {
            let progress = step_index as f32 / ARC_SEGMENT_COUNT as f32;
            let angle_radians = start_radians + (end_radians - start_radians) * progress;
            let ratio_x = HALF_RATIO + radius_ratio * angle_radians.cos();
            let ratio_y = HALF_RATIO + radius_ratio * angle_radians.sin();
            points.push(self.point(ratio_x, ratio_y));
        }
        let stroke = self.stroke(false);
        self.shapes.push(Shape::line(points, stroke));
    }

    fn arrowhead(&mut self, tip: NormPoint, direction_radians: f32, wing_ratio: f32) {
        let back_radians = direction_radians + PI;
        let left_angle = back_radians - ARROW_WING_SPREAD_RADIANS;
        let right_angle = back_radians + ARROW_WING_SPREAD_RADIANS;
        let left_wing = (
            tip.0 + wing_ratio * left_angle.cos(),
            tip.1 + wing_ratio * left_angle.sin(),
        );
        let right_wing = (
            tip.0 + wing_ratio * right_angle.cos(),
            tip.1 + wing_ratio * right_angle.sin(),
        );
        self.polyline(&[left_wing, tip, right_wing], false);
    }
}

fn paint_kind_onto_canvas(canvas: &mut GlyphCanvas<'_>, kind: GlyphKind) {
    match kind {
        GlyphKind::CoffeeCup => {
            let bottom_px = canvas.radius_u8(0.20, 2, 6);
            let radii = CornerRadius {
                nw: 1,
                ne: 1,
                sw: bottom_px,
                se: bottom_px,
            };
            canvas.rect_fill([0.14, 0.42, 0.68, 0.88], radii);
            canvas.circle((0.72, 0.62), canvas.side_px * 0.14, false);
            canvas.bezier([(0.30, 0.34), (0.22, 0.22), (0.32, 0.10)], true);
            canvas.bezier([(0.50, 0.34), (0.42, 0.22), (0.52, 0.10)], true);
        }
        GlyphKind::BotanicalLeaf => {
            let contour = build_leaf_contour_points(canvas);
            let stroke = canvas.stroke(false);
            canvas.shapes.push(Shape::closed_line(contour, stroke));
            canvas.segments(&[((0.26, 0.76), (0.72, 0.28))], true);
            canvas.segments(&[((0.14, 0.88), (0.26, 0.76))], false);
        }
        GlyphKind::HearthFlame => build_hearth_flame(canvas),
        GlyphKind::MouseClick => {
            canvas.rect_outline([0.24, 0.10, 0.76, 0.90], canvas.radius_u8(0.25, 3, 12));
            canvas.segments(
                &[((0.26, 0.44), (0.74, 0.44)), ((0.50, 0.12), (0.50, 0.44))],
                true,
            );
            let click_radii = CornerRadius::same(canvas.radius_u8(0.10, 1, 4));
            canvas.rect_fill([0.30, 0.18, 0.45, 0.38], click_radii);
        }
        GlyphKind::MouseHold => {
            canvas.rect_outline([0.16, 0.12, 0.66, 0.88], canvas.radius_u8(0.22, 3, 10));
            canvas.segments(
                &[((0.18, 0.46), (0.64, 0.46)), ((0.88, 0.34), (0.88, 0.58))],
                true,
            );
            canvas.segments(&[((0.78, 0.26), (0.78, 0.66))], false);
            let hold_radii = CornerRadius::same(canvas.radius_u8(0.10, 1, 4));
            canvas.rect_fill([0.22, 0.18, 0.40, 0.40], hold_radii);
        }
        GlyphKind::Keyboard => {
            canvas.rect_outline([0.10, 0.16, 0.90, 0.84], canvas.radius_u8(0.14, 2, 6));
            canvas.segments(
                &[((0.14, 0.70), (0.86, 0.70)), ((0.36, 0.56), (0.64, 0.56))],
                true,
            );
            canvas.segments(&[((0.28, 0.40), (0.72, 0.40))], false);
        }
        GlyphKind::Clock => {
            canvas.circle((0.50, 0.50), canvas.side_px * 0.38, false);
            canvas.polyline(&[(0.50, 0.26), (0.50, 0.50), (0.68, 0.58)], false);
            canvas.circle((0.50, 0.50), (canvas.stroke_width_px * 0.65).max(1.0), true);
        }
        GlyphKind::GaussianWave => build_gaussian_wave(canvas),
        GlyphKind::ShieldKill => {
            canvas.polyline(
                &[
                    (0.50, 0.10),
                    (0.84, 0.22),
                    (0.80, 0.58),
                    (0.50, 0.90),
                    (0.20, 0.58),
                    (0.16, 0.22),
                ],
                true,
            );
            canvas.segments(
                &[((0.38, 0.38), (0.62, 0.62)), ((0.62, 0.38), (0.38, 0.62))],
                false,
            );
        }
        GlyphKind::TargetCrosshair => {
            canvas.circle((0.50, 0.50), canvas.side_px * 0.28, false);
            let ticks = [
                ((0.50, 0.08), (0.50, 0.28)),
                ((0.50, 0.72), (0.50, 0.92)),
                ((0.08, 0.50), (0.28, 0.50)),
                ((0.72, 0.50), (0.92, 0.50)),
            ];
            canvas.segments(&ticks, false);
            canvas.circle((0.50, 0.50), (canvas.side_px * 0.07).max(1.0), true);
        }
        GlyphKind::PlayTriangle => canvas.polygon(&[(0.26, 0.16), (0.84, 0.50), (0.26, 0.84)]),
        GlyphKind::PauseBars => {
            let radii = CornerRadius::same(canvas.radius_u8(0.08, 1, 3));
            canvas.rect_fill([0.22, 0.18, 0.42, 0.82], radii);
            canvas.rect_fill([0.58, 0.18, 0.78, 0.82], radii);
        }
        GlyphKind::StopSquare => {
            let radii = CornerRadius::same(canvas.radius_u8(0.12, 1, 4));
            canvas.rect_fill([0.20, 0.20, 0.80, 0.80], radii);
        }
        GlyphKind::SparkTile => {
            canvas.rect_outline([0.14, 0.20, 0.80, 0.86], canvas.radius_u8(0.14, 2, 5));
            canvas.polygon(&[(0.47, 0.34), (0.53, 0.53), (0.47, 0.72), (0.41, 0.53)]);
            canvas.polygon(&[(0.28, 0.53), (0.47, 0.47), (0.66, 0.53), (0.47, 0.59)]);
            canvas.circle((0.84, 0.16), (canvas.side_px * 0.08).max(1.1), true);
        }
        GlyphKind::BranchFork => {
            let node_px = (canvas.side_px * 0.095).max(1.3);
            canvas.segments(
                &[((0.30, 0.80), (0.30, 0.22)), ((0.70, 0.38), (0.70, 0.24))],
                false,
            );
            canvas.bezier([(0.30, 0.62), (0.32, 0.38), (0.70, 0.38)], false);
            for node in [(0.30, 0.82), (0.30, 0.20), (0.70, 0.22)] {
                canvas.circle(node, node_px, true);
            }
        }
        GlyphKind::LoopArrows => build_loop_arrows(canvas),
        GlyphKind::CheckMark => canvas.polyline(&[(0.18, 0.52), (0.42, 0.76), (0.84, 0.24)], false),
        GlyphKind::WarningTriangle => {
            canvas.polyline(&[(0.50, 0.14), (0.88, 0.84), (0.12, 0.84)], true);
            canvas.segments(&[((0.50, 0.38), (0.50, 0.58))], false);
            canvas.circle((0.50, 0.72), (canvas.stroke_width_px * 0.7).max(1.0), true);
        }
        GlyphKind::Sliders => {
            let knob_px = (canvas.side_px * 0.095).max(1.3);
            for (track_ratio_y, knob_ratio_x) in [(0.24_f32, 0.34_f32), (0.50, 0.68), (0.76, 0.44)]
            {
                canvas.segments(&[((0.12, track_ratio_y), (0.88, track_ratio_y))], true);
                canvas.circle((knob_ratio_x, track_ratio_y), knob_px, true);
            }
        }
        GlyphKind::CodeBrackets => {
            canvas.polyline(&[(0.34, 0.26), (0.12, 0.50), (0.34, 0.74)], false);
            canvas.polyline(&[(0.66, 0.26), (0.88, 0.50), (0.66, 0.74)], false);
            canvas.segments(&[((0.56, 0.20), (0.44, 0.80))], true);
        }
        GlyphKind::TriggerBolt => {
            canvas.polygon(&[(0.58, 0.10), (0.50, 0.52), (0.22, 0.52)]);
            canvas.polygon(&[(0.78, 0.48), (0.42, 0.90), (0.50, 0.48)]);
        }
        GlyphKind::ChevronRight => {
            canvas.polyline(&[(0.34, 0.20), (0.68, 0.50), (0.34, 0.80)], false)
        }
        GlyphKind::ShuffleArrows => {
            canvas.polyline(
                &[(0.14, 0.30), (0.38, 0.30), (0.62, 0.70), (0.84, 0.70)],
                false,
            );
            canvas.polyline(
                &[(0.14, 0.70), (0.38, 0.70), (0.62, 0.30), (0.84, 0.30)],
                false,
            );
            canvas.arrowhead((0.84, 0.30), 0.0, 0.14);
            canvas.arrowhead((0.84, 0.70), 0.0, 0.14);
        }
        GlyphKind::VariableTag => {
            canvas.rect_outline([0.12, 0.22, 0.88, 0.78], canvas.radius_u8(0.16, 2, 6));
            let marks = [
                ((0.26, 0.40), (0.42, 0.60)),
                ((0.42, 0.40), (0.26, 0.60)),
                ((0.54, 0.44), (0.74, 0.44)),
                ((0.54, 0.58), (0.74, 0.58)),
            ];
            canvas.segments(&marks, true);
        }
    }
}

fn evaluate_quadratic_bezier(start: Pos2, control: Pos2, end: Pos2, ratio: f32) -> Pos2 {
    let inverse = 1.0 - ratio;
    let pos_x_px =
        inverse * inverse * start.x + 2.0 * inverse * ratio * control.x + ratio * ratio * end.x;
    let pos_y_px =
        inverse * inverse * start.y + 2.0 * inverse * ratio * control.y + ratio * ratio * end.y;
    pos2(pos_x_px, pos_y_px)
}

fn build_leaf_contour_points(canvas: &GlyphCanvas<'_>) -> Vec<Pos2> {
    let base = canvas.point(0.24, 0.78);
    let tip = canvas.point(0.84, 0.16);
    let mut contour = Vec::with_capacity(LEAF_CURVE_SEGMENT_COUNT * 2);
    for (start, control, end) in [
        (base, canvas.point(0.20, 0.24), tip),
        (tip, canvas.point(0.80, 0.74), base),
    ] {
        for step_index in 0..LEAF_CURVE_SEGMENT_COUNT {
            let sample_ratio = step_index as f32 / LEAF_CURVE_SEGMENT_COUNT as f32;
            contour.push(evaluate_quadratic_bezier(start, control, end, sample_ratio));
        }
    }
    contour
}

fn build_hearth_flame(canvas: &mut GlyphCanvas<'_>) {
    let apex = canvas.point(0.50, 0.12);
    let right_waist = canvas.point(0.80, 0.58);
    let base_center = canvas.point(0.50, 0.88);
    let left_waist = canvas.point(0.20, 0.58);
    let flame_arcs = [
        (apex, canvas.point(0.74, 0.34), right_waist),
        (right_waist, canvas.point(0.82, 0.86), base_center),
        (base_center, canvas.point(0.18, 0.86), left_waist),
        (left_waist, canvas.point(0.26, 0.34), apex),
    ];
    let mut contour = Vec::with_capacity(FLAME_CURVE_SEGMENT_COUNT * flame_arcs.len());
    for (start, control, end) in flame_arcs {
        for step_index in 0..FLAME_CURVE_SEGMENT_COUNT {
            let sample_ratio = step_index as f32 / FLAME_CURVE_SEGMENT_COUNT as f32;
            contour.push(evaluate_quadratic_bezier(start, control, end, sample_ratio));
        }
    }
    let stroke = canvas.stroke(false);
    canvas.shapes.push(Shape::closed_line(contour, stroke));
    canvas.polygon(&[(0.50, 0.44), (0.62, 0.65), (0.50, 0.78), (0.38, 0.65)]);
}

fn build_gaussian_wave(canvas: &mut GlyphCanvas<'_>) {
    let mut curve_points = Vec::with_capacity(GAUSSIAN_SAMPLE_COUNT + 1);
    for step_index in 0..=GAUSSIAN_SAMPLE_COUNT {
        let ratio_x = 0.10 + 0.80 * (step_index as f32 / GAUSSIAN_SAMPLE_COUNT as f32);
        let standard_offset = (ratio_x - GAUSSIAN_CENTER_RATIO) / GAUSSIAN_SIGMA_RATIO;
        let bell_height_ratio = (-0.5 * standard_offset * standard_offset).exp();
        curve_points.push(canvas.point(ratio_x, 0.78 - 0.58 * bell_height_ratio));
    }
    canvas.segments(
        &[((0.10, 0.80), (0.90, 0.80)), ((0.50, 0.24), (0.50, 0.78))],
        true,
    );
    let stroke = canvas.stroke(false);
    canvas.shapes.push(Shape::line(curve_points, stroke));
}

fn build_loop_arrows(canvas: &mut GlyphCanvas<'_>) {
    let radius_ratio = 0.34;
    for (start_radians, end_radians) in [(1.12 * PI, 1.90 * PI), (0.12 * PI, 0.90 * PI)] {
        canvas.arc(radius_ratio, start_radians, end_radians);
        let tip = (
            HALF_RATIO + radius_ratio * end_radians.cos(),
            HALF_RATIO + radius_ratio * end_radians.sin(),
        );
        canvas.arrowhead(tip, end_radians + FRAC_PI_2, 0.16);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combined_bounds(shapes: &[Shape]) -> Rect {
        shapes
            .iter()
            .fold(Rect::NOTHING, |accumulated_bounds, shape| {
                accumulated_bounds.union(shape.visual_bounding_rect())
            })
    }

    #[test]
    fn every_glyph_produces_finite_optically_bounded_geometry_across_ui_sizes() {
        let test_color = Color32::from_gray(220);
        for size_px in [10.0_f32, 12.0, 16.0, 24.0] {
            let rect = Rect::from_min_size(pos2(16.0, 24.0), vec2(size_px, size_px));
            let stroke_px = default_stroke_width_px(size_px);
            let allowed = rect.expand(stroke_px * 1.5);
            for glyph_kind in ALL_GLYPH_KINDS {
                let shapes = build_glyph_shapes(rect, glyph_kind, test_color, stroke_px);
                assert!(!shapes.is_empty(), "{glyph_kind:?} produced no shapes");
                let bounds = combined_bounds(&shapes);
                assert!(
                    bounds.is_finite(),
                    "{glyph_kind:?} produced non-finite bounds"
                );
                assert!(
                    allowed.contains_rect(bounds),
                    "{glyph_kind:?} overflowed {allowed:?}"
                );
                let drift_px = (bounds.center() - rect.center()).length();
                assert!(
                    drift_px <= size_px * 0.25,
                    "{glyph_kind:?} drifted by {drift_px} px"
                );
            }
        }
    }

    #[test]
    fn leaf_with_vein_and_degenerate_rects_behave_safely() {
        let leaf_rect = Rect::from_min_size(pos2(4.0, 8.0), vec2(14.0, 14.0));
        let leaf_shapes =
            build_leaf_with_vein_shapes(leaf_rect, Color32::from_gray(180), Color32::from_gray(40));
        assert_eq!(leaf_shapes.len(), 3);
        let bounds = combined_bounds(&leaf_shapes);
        assert!(bounds.is_finite() && leaf_rect.expand(2.0).contains_rect(bounds));

        let invalid_rects = [
            Rect::ZERO,
            Rect::from_min_size(pos2(0.0, 0.0), vec2(1.0, 1.0)),
            Rect::from_min_size(pos2(f32::NAN, 0.0), vec2(16.0, 16.0)),
            Rect::from_min_size(pos2(0.0, 0.0), vec2(f32::INFINITY, 16.0)),
        ];
        for invalid_rect in invalid_rects {
            for glyph_kind in ALL_GLYPH_KINDS {
                assert!(
                    build_glyph_shapes(invalid_rect, glyph_kind, Color32::from_gray(200), 1.5)
                        .is_empty()
                );
            }
        }
    }
}
