use std::time::Instant;

use clickforge_sdk::{KeyCode, RecordedInputEvent, recording_duration_us};
use egui::{
    Align, Button, ComboBox, CornerRadius, Frame, Id, Key, Layout, Margin, RichText, ScrollArea,
    Stroke, TextEdit, Ui,
};

use crate::linux::{InputRecorder, RecordingStopReason};
use crate::models::{MAX_RECORDING_NAME_CHARS, RecordedClip, RecordingCaptureOptions};
use crate::ui::block_field_editors::format_duration_compact;
use crate::ui::theme::{
    CORNER_RADIUS_PILL_PX, CORNER_RADIUS_SM_PX, FONT_SIZE_BODY_PX, FONT_SIZE_HEADING_PX,
    FONT_SIZE_SMALL_PX, build_themed_modal, palette, rich_bold, rich_mono_bold, rich_semibold,
    truncate_display_text,
};

const RECORDER_MODAL_WIDTH_PX: f32 = 560.0;
const SAVED_CLIPS_MAX_HEIGHT_PX: f32 = 190.0;
pub(crate) const RECORDER_COUNTDOWN_SECS: u64 = 3;

const STOP_HOTKEY_CANDIDATES: [KeyCode; 6] = [
    KeyCode::F9,
    KeyCode::F10,
    KeyCode::F8,
    KeyCode::F7,
    KeyCode::F6,
    KeyCode::Pause,
];

/// Output target chosen when saving a freshly recorded mouse/keyboard session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecorderOutputMode {
    #[default]
    Clip1To1,
    EditableBlocks,
}

/// Active lifecycle stage of the Record Input modal.
#[derive(Debug, Clone)]
pub enum RecorderPhase {
    Setup,
    Countdown {
        ends_at: Instant,
    },
    Recording,
    Review {
        events: Vec<RecordedInputEvent>,
        stop_reason: RecordingStopReason,
    },
}

/// Persistent UI state for the 1:1 mouse and keyboard recorder modal.
pub struct RecorderModalState {
    pub is_open: bool,
    pub phase: RecorderPhase,
    pub clip_name: String,
    pub options: RecordingCaptureOptions,
    pub stop_key: KeyCode,
    pub use_countdown: bool,
    pub output_mode: RecorderOutputMode,
    pub last_error: Option<String>,
}

impl Default for RecorderModalState {
    fn default() -> Self {
        Self {
            is_open: false,
            phase: RecorderPhase::Setup,
            clip_name: String::new(),
            options: RecordingCaptureOptions::default(),
            stop_key: KeyCode::F9,
            use_countdown: true,
            output_mode: RecorderOutputMode::Clip1To1,
            last_error: None,
        }
    }
}

impl RecorderModalState {
    /// Opens the recorder modal ready for a fresh capture session.
    pub fn open_for_new_recording(&mut self, existing_count: usize, kill_switch: Option<KeyCode>) {
        self.is_open = true;
        self.phase = RecorderPhase::Setup;
        self.clip_name = format!("Recording {}", existing_count.saturating_add(1));
        self.last_error = None;
        if kill_switch == Some(self.stop_key) {
            self.stop_key = STOP_HOTKEY_CANDIDATES
                .iter()
                .copied()
                .find(|candidate| kill_switch != Some(*candidate))
                .unwrap_or(KeyCode::F10);
        }
    }
}

/// Actions emitted by the recorder modal for the workbench app controller.
#[derive(Debug, Clone)]
pub enum RecorderModalAction {
    StartRequested,
    StopRequested,
    DiscardCaptured,
    SaveAndInsert {
        name: String,
        events: Vec<RecordedInputEvent>,
        output_mode: RecorderOutputMode,
    },
    InsertSavedClip(String),
    UnpackSavedClip(String),
    DeleteSavedClip(String),
    CloseModal,
}

/// Renders the themed modal for recording, reviewing, and managing 1:1 input clips.
pub fn render_recorder_modal(
    egui_context: &egui::Context,
    state: &mut RecorderModalState,
    recordings: &[RecordedClip],
    input_recorder: &InputRecorder,
    kill_switch_key: Option<KeyCode>,
    emitted_actions: &mut Vec<RecorderModalAction>,
) {
    if !state.is_open {
        return;
    }

    let is_recording = matches!(
        state.phase,
        RecorderPhase::Recording | RecorderPhase::Countdown { .. }
    );
    if !is_recording && egui_context.input(|input| input.key_pressed(Key::Escape)) {
        emitted_actions.push(RecorderModalAction::CloseModal);
        return;
    }

    build_themed_modal(Id::unique("clickforge_recorder_modal"), 18).show(egui_context, |ui| {
        ui.set_width(RECORDER_MODAL_WIDTH_PX);
        render_header(ui, &state.phase, emitted_actions);
        ui.add_space(10.0);

        if let Some(error_text) = state.last_error.as_deref() {
            render_error_banner(ui, error_text);
            ui.add_space(8.0);
        }

        match &mut state.phase {
            RecorderPhase::Setup => {
                render_setup_section(ui, state, kill_switch_key, emitted_actions);
            }
            RecorderPhase::Countdown { ends_at } => {
                render_countdown_section(ui, *ends_at, emitted_actions);
            }
            RecorderPhase::Recording => {
                render_recording_live_section(ui, state.stop_key, input_recorder, emitted_actions);
            }
            RecorderPhase::Review {
                events,
                stop_reason,
            } => {
                render_review_section(
                    ui,
                    &mut state.clip_name,
                    &mut state.output_mode,
                    events,
                    *stop_reason,
                    emitted_actions,
                );
            }
        }

        if !matches!(
            state.phase,
            RecorderPhase::Recording | RecorderPhase::Countdown { .. }
        ) {
            ui.add_space(14.0);
            render_saved_clips_section(ui, recordings, emitted_actions);
        }
    });
}

fn render_header(
    ui: &mut Ui,
    phase: &RecorderPhase,
    emitted_actions: &mut Vec<RecorderModalAction>,
) {
    ui.horizontal(|ui| {
        let title = match phase {
            RecorderPhase::Setup => "Record Mouse & Keyboard",
            RecorderPhase::Countdown { .. } => "Get Ready to Record…",
            RecorderPhase::Recording => "Recording Live Input…",
            RecorderPhase::Review { .. } => "Review & Save Recording",
        };
        ui.label(rich_bold(
            title,
            FONT_SIZE_HEADING_PX,
            palette().text_primary,
        ));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let can_close = !matches!(phase, RecorderPhase::Recording);
            if ui
                .add_enabled(
                    can_close,
                    Button::new(rich_semibold(
                        "Close",
                        FONT_SIZE_SMALL_PX,
                        palette().text_muted,
                    ))
                    .frame(false),
                )
                .clicked()
            {
                emitted_actions.push(RecorderModalAction::CloseModal);
            }
        });
    });
}

fn render_error_banner(ui: &mut Ui, error_text: &str) {
    Frame::NONE
        .fill(palette().status_danger_tint)
        .stroke(Stroke::new(1.0, palette().status_danger_solid))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(rich_semibold(
                error_text,
                FONT_SIZE_SMALL_PX,
                palette().status_danger_ink,
            ));
        });
}

fn render_setup_section(
    ui: &mut Ui,
    state: &mut RecorderModalState,
    kill_switch_key: Option<KeyCode>,
    emitted_actions: &mut Vec<RecorderModalAction>,
) {
    ui.label(
        RichText::new(
            "Captures raw physical evdev key transitions, mouse buttons, scroll, and relative motion with microsecond timing. Stop hotkey and Kill-Switch are stripped automatically.",
        )
        .size(FONT_SIZE_SMALL_PX)
        .color(palette().text_muted),
    );
    ui.add_space(10.0);

    Frame::NONE
        .fill(palette().surface_elevated)
        .stroke(Stroke::new(1.0, palette().border_subtle))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut state.options.record_keyboard, "Keyboard");
                ui.checkbox(&mut state.options.record_mouse_buttons, "Mouse Buttons");
                ui.checkbox(&mut state.options.record_mouse_motion, "Mouse Motion");
                ui.checkbox(&mut state.options.record_mouse_scroll, "Scroll Wheel");
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(rich_semibold(
                    "Stop Hotkey:",
                    FONT_SIZE_SMALL_PX,
                    palette().text_primary,
                ));
                ComboBox::from_id_salt("rec_stop_hotkey_combo")
                    .selected_text(state.stop_key.display_label())
                    .show_ui(ui, |ui| {
                        for candidate in STOP_HOTKEY_CANDIDATES {
                            let collides = kill_switch_key == Some(candidate);
                            let label = if collides {
                                format!("{} (Kill-Switch)", candidate.display_label())
                            } else {
                                candidate.display_label().to_string()
                            };
                            ui.add_enabled_ui(!collides, |ui| {
                                ui.selectable_value(&mut state.stop_key, candidate, label);
                            });
                        }
                    });
                ui.add_space(12.0);
                ui.checkbox(
                    &mut state.use_countdown,
                    format!("{RECORDER_COUNTDOWN_SECS}s countdown"),
                );
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(rich_semibold(
                    "Save as:",
                    FONT_SIZE_SMALL_PX,
                    palette().text_primary,
                ));
                ui.radio_value(
                    &mut state.output_mode,
                    RecorderOutputMode::Clip1To1,
                    "1:1 Recording Clip (exact replay)",
                );
                ui.radio_value(
                    &mut state.output_mode,
                    RecorderOutputMode::EditableBlocks,
                    "Convert to Editable Blocks",
                );
            });
        });

    ui.add_space(10.0);
    let has_any_stream = state.options.record_keyboard
        || state.options.record_mouse_buttons
        || state.options.record_mouse_motion
        || state.options.record_mouse_scroll;
    ui.horizontal(|ui| {
        let start_button = Button::new(rich_bold(
            "● Start Recording",
            FONT_SIZE_BODY_PX,
            palette().status_danger_ink_on_solid,
        ))
        .fill(palette().status_danger_solid)
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX));
        if ui.add_enabled(has_any_stream, start_button).clicked() {
            emitted_actions.push(RecorderModalAction::StartRequested);
        }
        if !has_any_stream {
            ui.label(rich_semibold(
                "Enable at least one input stream.",
                FONT_SIZE_SMALL_PX,
                palette().status_danger_ink,
            ));
        }
    });
}

fn render_countdown_section(
    ui: &mut Ui,
    ends_at: Instant,
    emitted_actions: &mut Vec<RecorderModalAction>,
) {
    let remaining_ms = ends_at
        .saturating_duration_since(Instant::now())
        .as_millis() as u64;
    let remaining_secs = remaining_ms.div_ceil(1_000).max(1);
    ui.vertical_centered(|ui| {
        ui.add_space(10.0);
        ui.label(rich_bold(
            format!("Starting in {remaining_secs}…"),
            28.0,
            palette().accent_primary,
        ));
        ui.add_space(4.0);
        ui.label(
            RichText::new("Switch to your target window now.")
                .size(FONT_SIZE_BODY_PX)
                .color(palette().text_muted),
        );
        ui.add_space(12.0);
        if ui.button("Cancel").clicked() {
            emitted_actions.push(RecorderModalAction::DiscardCaptured);
        }
        ui.add_space(6.0);
    });
}

fn render_recording_live_section(
    ui: &mut Ui,
    stop_key: KeyCode,
    input_recorder: &InputRecorder,
    emitted_actions: &mut Vec<RecorderModalAction>,
) {
    let event_count = input_recorder.live_event_count();
    let elapsed_ms = input_recorder.live_elapsed_ms();
    Frame::NONE
        .fill(palette().status_danger_tint)
        .stroke(Stroke::new(1.5, palette().status_danger_border))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.label(rich_bold(
                    format!(
                        "● REC   {}   ·   {event_count} events",
                        format_duration_compact(elapsed_ms)
                    ),
                    FONT_SIZE_HEADING_PX,
                    palette().status_danger_ink,
                ));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "Press {} (or your Kill-Switch) from any window to stop.",
                        stop_key.display_label()
                    ))
                    .size(FONT_SIZE_SMALL_PX)
                    .color(palette().text_primary),
                );
                ui.add_space(10.0);
                if ui
                    .add(
                        Button::new(rich_semibold(
                            "Stop Recording",
                            FONT_SIZE_BODY_PX,
                            palette().status_danger_ink_on_solid,
                        ))
                        .fill(palette().status_danger_solid)
                        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX)),
                    )
                    .clicked()
                {
                    emitted_actions.push(RecorderModalAction::StopRequested);
                }
            });
        });
}

fn render_review_section(
    ui: &mut Ui,
    clip_name: &mut String,
    output_mode: &mut RecorderOutputMode,
    events: &[RecordedInputEvent],
    stop_reason: RecordingStopReason,
    emitted_actions: &mut Vec<RecorderModalAction>,
) {
    let duration_ms = recording_duration_us(events).div_ceil(1_000);
    let reason_label = match stop_reason {
        RecordingStopReason::UserStopped => "Stopped manually",
        RecordingStopReason::StopHotkey => "Stopped via hotkey",
        RecordingStopReason::KillSwitch => "Stopped via Kill-Switch",
        RecordingStopReason::MaxEventsReached => "Stopped at event limit",
        RecordingStopReason::MaxDurationReached => "Stopped at 5 min limit",
    };

    Frame::NONE
        .fill(palette().surface_elevated)
        .stroke(Stroke::new(1.0, palette().border_subtle))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(rich_mono_bold(
                    format!(
                        "{} events  ·  {}",
                        events.len(),
                        format_duration_compact(duration_ms)
                    ),
                    FONT_SIZE_BODY_PX,
                    palette().text_primary,
                ));
                ui.label(rich_semibold(
                    format!("({reason_label})"),
                    FONT_SIZE_SMALL_PX,
                    palette().text_muted,
                ));
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(rich_semibold(
                    "Clip Name:",
                    FONT_SIZE_SMALL_PX,
                    palette().text_primary,
                ));
                ui.add(
                    TextEdit::singleline(clip_name)
                        .char_limit(MAX_RECORDING_NAME_CHARS)
                        .desired_width(280.0),
                );
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.radio_value(
                    output_mode,
                    RecorderOutputMode::Clip1To1,
                    "Save & Insert 1:1 Clip",
                );
                ui.radio_value(
                    output_mode,
                    RecorderOutputMode::EditableBlocks,
                    "Convert to Editable Blocks",
                );
            });
        });

    ui.add_space(10.0);
    let can_save = !events.is_empty() && !clip_name.trim().is_empty();
    ui.horizontal(|ui| {
        let save_button = Button::new(rich_bold(
            "Save & Insert",
            FONT_SIZE_BODY_PX,
            palette().accent_ink_on_solid,
        ))
        .fill(palette().accent_primary)
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX));
        if ui.add_enabled(can_save, save_button).clicked() {
            emitted_actions.push(RecorderModalAction::SaveAndInsert {
                name: clip_name.trim().to_string(),
                events: events.to_vec(),
                output_mode: *output_mode,
            });
        }
        if ui.button("Discard").clicked() {
            emitted_actions.push(RecorderModalAction::DiscardCaptured);
        }
    });
}

fn render_saved_clips_section(
    ui: &mut Ui,
    recordings: &[RecordedClip],
    emitted_actions: &mut Vec<RecorderModalAction>,
) {
    ui.separator();
    ui.add_space(6.0);
    ui.label(rich_semibold(
        format!("Saved Recordings ({})", recordings.len()),
        FONT_SIZE_SMALL_PX,
        palette().text_muted,
    ));
    ui.add_space(4.0);

    if recordings.is_empty() {
        ui.label(
            RichText::new("No saved clips yet. Click Start Recording above.")
                .size(FONT_SIZE_SMALL_PX)
                .color(palette().text_muted),
        );
        return;
    }

    ScrollArea::vertical()
        .id_salt("saved_recordings_scroll")
        .max_height(SAVED_CLIPS_MAX_HEIGHT_PX)
        .show(ui, |ui| {
            for clip in recordings {
                Frame::NONE
                    .fill(palette().surface_elevated)
                    .stroke(Stroke::new(1.0, palette().border_subtle))
                    .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let label = truncate_display_text(&clip.name, 26);
                            ui.label(rich_semibold(
                                label,
                                FONT_SIZE_SMALL_PX,
                                palette().text_primary,
                            ));
                            Frame::NONE
                                .fill(palette().surface_panel)
                                .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
                                .inner_margin(Margin::symmetric(6, 1))
                                .show(ui, |ui| {
                                    ui.label(rich_mono_bold(
                                        format!(
                                            "{} ev · {}",
                                            clip.events.len(),
                                            format_duration_compact(clip.duration_ms())
                                        ),
                                        FONT_SIZE_SMALL_PX,
                                        palette().text_muted,
                                    ));
                                });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                if ui
                                    .add(
                                        Button::new(rich_semibold(
                                            "Delete",
                                            FONT_SIZE_SMALL_PX,
                                            palette().status_danger_ink,
                                        ))
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    emitted_actions.push(RecorderModalAction::DeleteSavedClip(
                                        clip.id.clone(),
                                    ));
                                }
                                if ui
                                    .button(rich_semibold(
                                        "Unpack",
                                        FONT_SIZE_SMALL_PX,
                                        palette().text_primary,
                                    ))
                                    .on_hover_text("Insert as editable visual blocks")
                                    .clicked()
                                {
                                    emitted_actions.push(RecorderModalAction::UnpackSavedClip(
                                        clip.id.clone(),
                                    ));
                                }
                                if ui
                                    .add(
                                        Button::new(rich_semibold(
                                            "Insert",
                                            FONT_SIZE_SMALL_PX,
                                            palette().accent_ink_on_solid,
                                        ))
                                        .fill(palette().accent_primary)
                                        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX)),
                                    )
                                    .clicked()
                                {
                                    emitted_actions.push(RecorderModalAction::InsertSavedClip(
                                        clip.id.clone(),
                                    ));
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }
        });
}
