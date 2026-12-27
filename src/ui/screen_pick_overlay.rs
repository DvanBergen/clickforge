use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use egui::{
    Align2, CornerRadius, FontId, Frame, Key, Margin, PointerButton, Sense, Stroke,
    ViewportBuilder, ViewportId, pos2, vec2,
};

use crate::linux::screen_picker::{
    ScreenBounds, detect_screen_bounds, is_slurp_available, pick_position_with_slurp,
    query_live_cursor_position,
};
use crate::models::BlockId;
use crate::ui::theme::{
    CORNER_RADIUS_MD_PX, FONT_SIZE_BODY_PX, FONT_SIZE_SMALL_PX, font_family_mono_bold, palette,
    rich_semibold,
};

const COUNTDOWN_GRAB_SECS: u64 = 3;

/// Result emitted once an interactive screen position pick finishes or cancels.
#[derive(Debug, Clone)]
pub enum ScreenPickOutcome {
    Picked {
        block_id: BlockId,
        x_px: i32,
        y_px: i32,
    },
    Cancelled,
    Failed(String),
}

enum ScreenPickPhase {
    Idle,
    WaitingSlurp {
        receiver: Receiver<Result<Option<(i32, i32)>, String>>,
    },
    CrosshairOverlay {
        bounds: ScreenBounds,
        can_countdown_grab: bool,
    },
    CountdownGrab {
        ends_at: Instant,
    },
}

/// Manages `slurp -p` picking on Wayland and fallback fullscreen crosshair/countdown picking.
pub struct ScreenPickState {
    target_block_id: Option<BlockId>,
    phase: ScreenPickPhase,
}

impl Default for ScreenPickState {
    fn default() -> Self {
        Self {
            target_block_id: None,
            phase: ScreenPickPhase::Idle,
        }
    }
}

impl ScreenPickState {
    /// Returns true while any screen coordinate pick flow is active.
    pub fn is_active(&self) -> bool {
        !matches!(self.phase, ScreenPickPhase::Idle)
    }

    /// Initiates a pick session targeting `block_id`, preferring `slurp -p` on Wayland.
    pub fn begin_pick(&mut self, block_id: BlockId) {
        self.target_block_id = Some(block_id);
        if is_slurp_available() {
            let (sender, receiver) = mpsc::sync_channel(1);
            let _ = thread::Builder::new()
                .name("clickforge-slurp-pick".to_string())
                .spawn(move || {
                    let result = pick_position_with_slurp();
                    let _ = sender.send(result);
                });
            self.phase = ScreenPickPhase::WaitingSlurp { receiver };
            return;
        }
        let bounds = detect_screen_bounds();
        let can_countdown_grab = query_live_cursor_position().is_some();
        self.phase = ScreenPickPhase::CrosshairOverlay {
            bounds,
            can_countdown_grab,
        };
    }

    /// Polls active background picks and renders the fallback crosshair viewport when active.
    pub fn poll_and_render(&mut self, egui_context: &egui::Context) -> Option<ScreenPickOutcome> {
        let Some(block_id) = self.target_block_id else {
            self.phase = ScreenPickPhase::Idle;
            return None;
        };

        let outcome = match &self.phase {
            ScreenPickPhase::Idle => None,
            ScreenPickPhase::WaitingSlurp { receiver } => match receiver.try_recv() {
                Ok(Ok(Some((x_px, y_px)))) => Some(ScreenPickOutcome::Picked {
                    block_id,
                    x_px,
                    y_px,
                }),
                Ok(Ok(None)) => Some(ScreenPickOutcome::Cancelled),
                Ok(Err(error_text)) => Some(ScreenPickOutcome::Failed(error_text)),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(ScreenPickOutcome::Failed(
                    "Screen picker helper exited unexpectedly.".to_string(),
                )),
            },
            ScreenPickPhase::CountdownGrab { ends_at } => {
                if Instant::now() >= *ends_at {
                    match query_live_cursor_position() {
                        Some((x_px, y_px)) => Some(ScreenPickOutcome::Picked {
                            block_id,
                            x_px,
                            y_px,
                        }),
                        None => Some(ScreenPickOutcome::Failed(
                            "Live cursor position is unavailable on this compositor; install slurp for Wayland picking.".to_string(),
                        )),
                    }
                } else {
                    None
                }
            }
            ScreenPickPhase::CrosshairOverlay {
                bounds,
                can_countdown_grab,
            } => {
                let bounds_copy = *bounds;
                let allow_countdown = *can_countdown_grab;
                let mut overlay_outcome = None;
                let mut start_countdown = false;
                let viewport_id = ViewportId::from_hash_of("clickforge_screen_pick_overlay");
                let builder = ViewportBuilder::default()
                    .with_title("ClickForge Position Picker")
                    .with_decorations(false)
                    .with_transparent(true)
                    .with_fullscreen(true)
                    .with_always_on_top();

                egui_context.show_viewport_immediate(viewport_id, builder, |ui, _class| {
                    let viewport_rect = ui.content_rect();
                    let response = ui.allocate_rect(viewport_rect, Sense::click());
                    let painter = ui.painter();
                    painter.rect_filled(viewport_rect, 0.0, palette().modal_backdrop);

                    if ui.input(|input| input.key_pressed(Key::Escape))
                        || response.secondary_clicked()
                    {
                        overlay_outcome = Some(ScreenPickOutcome::Cancelled);
                        return;
                    }

                    let hover_pos = ui.input(|input| input.pointer.hover_pos());
                    if let Some(pointer) = hover_pos {
                        let screen_x = bounds_copy.min_x.saturating_add(pointer.x.round() as i32);
                        let screen_y = bounds_copy.min_y.saturating_add(pointer.y.round() as i32);
                        let crosshair_stroke = Stroke::new(1.5, palette().accent_primary);
                        painter.line_segment(
                            [
                                pos2(viewport_rect.min.x, pointer.y),
                                pos2(viewport_rect.max.x, pointer.y),
                            ],
                            crosshair_stroke,
                        );
                        painter.line_segment(
                            [
                                pos2(pointer.x, viewport_rect.min.y),
                                pos2(pointer.x, viewport_rect.max.y),
                            ],
                            crosshair_stroke,
                        );
                        painter.circle_stroke(pointer, 10.0, crosshair_stroke);
                        painter.text(
                            pointer + vec2(16.0, -16.0),
                            Align2::LEFT_BOTTOM,
                            format!("X {screen_x}  Y {screen_y}"),
                            FontId::new(14.0, font_family_mono_bold()),
                            palette().text_primary,
                        );
                        if response.clicked_by(PointerButton::Primary) {
                            overlay_outcome = Some(ScreenPickOutcome::Picked {
                                block_id,
                                x_px: screen_x,
                                y_px: screen_y,
                            });
                            return;
                        }
                    }

                    let hud_rect = egui::Rect::from_center_size(
                        pos2(viewport_rect.center().x, viewport_rect.min.y + 44.0),
                        vec2(460.0, 56.0),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(hud_rect), |ui| {
                        Frame::NONE
                            .fill(palette().surface_panel)
                            .stroke(Stroke::new(1.5, palette().accent_primary))
                            .corner_radius(CornerRadius::same(CORNER_RADIUS_MD_PX))
                            .inner_margin(Margin::symmetric(14, 10))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(rich_semibold(
                                        "Click target position · Esc/Right-click cancels",
                                        FONT_SIZE_BODY_PX,
                                        palette().text_primary,
                                    ));
                                    if allow_countdown
                                        && ui
                                            .button(rich_semibold(
                                                "3s Grab",
                                                FONT_SIZE_SMALL_PX,
                                                palette().accent_primary,
                                            ))
                                            .clicked()
                                    {
                                        start_countdown = true;
                                    }
                                });
                            });
                    });
                });

                if start_countdown {
                    self.phase = ScreenPickPhase::CountdownGrab {
                        ends_at: Instant::now() + Duration::from_secs(COUNTDOWN_GRAB_SECS),
                    };
                    return None;
                }
                overlay_outcome
            }
        };

        if outcome.is_some() {
            self.phase = ScreenPickPhase::Idle;
            self.target_block_id = None;
        }
        outcome
    }

    /// Renders a compact floating notice while waiting for `slurp` or a countdown grab.
    pub fn render_waiting_banner(&self, egui_context: &egui::Context) {
        let message = match &self.phase {
            ScreenPickPhase::WaitingSlurp { .. } => {
                "Waiting for screen click (slurp)… Press Esc or right-click to cancel.".to_string()
            }
            ScreenPickPhase::CountdownGrab { ends_at } => {
                let secs = ends_at
                    .saturating_duration_since(Instant::now())
                    .as_millis()
                    .div_ceil(1_000)
                    .max(1);
                format!("Hover target position: grabbing cursor in {secs}s…")
            }
            _ => return,
        };
        egui::Area::new(egui::Id::unique("screen_pick_waiting_banner"))
            .anchor(Align2::CENTER_TOP, vec2(0.0, 12.0))
            .order(egui::Order::Foreground)
            .show(egui_context, |ui| {
                Frame::NONE
                    .fill(palette().surface_panel)
                    .stroke(Stroke::new(1.5, palette().accent_primary))
                    .corner_radius(CornerRadius::same(CORNER_RADIUS_MD_PX))
                    .inner_margin(Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.label(rich_semibold(
                            message,
                            FONT_SIZE_SMALL_PX,
                            palette().text_muted,
                        ));
                    });
            });
    }
}
