use clickforge_sdk::{
    InputTrigger, MAX_PLAYBACK_SPEED, MAX_SCREEN_COORD_PX, MIN_PLAYBACK_SPEED, MIN_SCREEN_COORD_PX,
    MouseButton,
};
use egui::{Button, CornerRadius, DragValue, Frame, Margin, Sense, Stroke, Ui};

use crate::models::{BlockId, RecordedClip, lookup_recorded_clip};
use crate::ui::block_field_editors::key_picker::{
    render_input_trigger_picker, render_mouse_button_combo,
};
use crate::ui::block_field_editors::{
    BLOCK_LABEL_SIZE_PX, render_f64_pill, render_hold_duration_suffix, render_lead_verb,
    render_muted_word,
};
use crate::ui::theme::{
    BlockVisualColors, CORNER_RADIUS_PILL_PX, FONT_SIZE_SMALL_PX, palette, rich_mono_bold,
    rich_semibold, truncate_display_text,
};

const MAX_RECORDING_INLINE_NAME_CHARS: usize = 28;

pub(super) struct CoordPickOutcome {
    pub(super) did_edit: bool,
    pub(super) did_request_pick: bool,
}

pub(super) fn render_mouse_move_to_sentence(
    ui: &mut Ui,
    x_px: &mut i32,
    y_px: &mut i32,
    visual_colors: BlockVisualColors,
    allow_pick: bool,
) -> CoordPickOutcome {
    render_lead_verb(ui, "Move To", visual_colors);
    ui.add_space(3.0);
    render_coord_pills_with_pick(ui, x_px, y_px, visual_colors, allow_pick)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_mouse_click_at_sentence(
    ui: &mut Ui,
    id_namespace: &str,
    block_id: BlockId,
    mouse_button: &mut MouseButton,
    x_px: &mut i32,
    y_px: &mut i32,
    hold_duration_ms: &mut u64,
    visual_colors: BlockVisualColors,
    allow_pick: bool,
) -> CoordPickOutcome {
    render_lead_verb(ui, "Click", visual_colors);
    let mut did_edit =
        render_mouse_button_combo(ui, (id_namespace, "mca_btn", block_id.0), mouse_button);
    render_muted_word(ui, "at", visual_colors);
    let coords = render_coord_pills_with_pick(ui, x_px, y_px, visual_colors, allow_pick);
    did_edit |= coords.did_edit;
    did_edit |= render_hold_duration_suffix(ui, hold_duration_ms, visual_colors);
    CoordPickOutcome {
        did_edit,
        did_request_pick: coords.did_request_pick,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_hold_input_and_click_at_sentence(
    ui: &mut Ui,
    id_namespace: &str,
    block_id: BlockId,
    hold_input: &mut InputTrigger,
    mouse_button: &mut MouseButton,
    x_px: &mut i32,
    y_px: &mut i32,
    hold_duration_ms: &mut u64,
    visual_colors: BlockVisualColors,
    allow_pick: bool,
) -> CoordPickOutcome {
    render_lead_verb(ui, "Hold", visual_colors);
    let mut did_edit = render_input_trigger_picker(
        ui,
        (id_namespace, "hic_hold", block_id.0),
        hold_input,
        visual_colors,
    );
    render_muted_word(ui, "& click", visual_colors);
    did_edit |= render_mouse_button_combo(ui, (id_namespace, "hic_btn", block_id.0), mouse_button);
    render_muted_word(ui, "at", visual_colors);
    let coords = render_coord_pills_with_pick(ui, x_px, y_px, visual_colors, allow_pick);
    did_edit |= coords.did_edit;
    did_edit |= render_hold_duration_suffix(ui, hold_duration_ms, visual_colors);
    CoordPickOutcome {
        did_edit,
        did_request_pick: coords.did_request_pick,
    }
}

fn render_coord_pills_with_pick(
    ui: &mut Ui,
    x_px: &mut i32,
    y_px: &mut i32,
    visual_colors: BlockVisualColors,
    allow_pick: bool,
) -> CoordPickOutcome {
    render_muted_word(ui, "X", visual_colors);
    let mut did_edit = ui
        .add(DragValue::new(x_px).range(MIN_SCREEN_COORD_PX..=MAX_SCREEN_COORD_PX))
        .changed();
    ui.add_space(2.0);
    render_muted_word(ui, "Y", visual_colors);
    did_edit |= ui
        .add(DragValue::new(y_px).range(MIN_SCREEN_COORD_PX..=MAX_SCREEN_COORD_PX))
        .changed();

    let mut did_request_pick = false;
    if allow_pick {
        ui.add_space(3.0);
        let pick_button = Button::new(rich_semibold(
            "Pick",
            FONT_SIZE_SMALL_PX,
            visual_colors.text_primary,
        ))
        .fill(visual_colors.pill_well_bg)
        .stroke(Stroke::new(1.0, visual_colors.pill_well_border))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
        .sense(Sense::click_and_drag());
        if ui
            .add(pick_button)
            .on_hover_text("Click a point on screen to grab its (X, Y) coordinates automatically")
            .clicked()
        {
            did_request_pick = true;
        }
    }

    CoordPickOutcome {
        did_edit,
        did_request_pick,
    }
}

pub(super) struct RecordingInlineOutcome {
    pub(super) did_edit: bool,
    pub(super) did_request_unpack: bool,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_play_recording_sentence(
    ui: &mut Ui,
    recording_id: &str,
    cached_name: &str,
    speed_multiplier: &mut f64,
    event_count: u32,
    duration_ms: u64,
    visual_colors: BlockVisualColors,
    recordings: &[RecordedClip],
    allow_unpack: bool,
) -> RecordingInlineOutcome {
    let maybe_clip = lookup_recorded_clip(recordings, recording_id);
    let Some(clip) = maybe_clip else {
        let fallback_name = if cached_name.trim().is_empty() {
            "Deleted Recording"
        } else {
            cached_name.trim()
        };
        let short_name = truncate_display_text(fallback_name, MAX_RECORDING_INLINE_NAME_CHARS);
        ui.label(rich_semibold(
            format!("● {short_name}"),
            BLOCK_LABEL_SIZE_PX,
            palette().status_danger_ink,
        ));
        Frame::NONE
            .fill(palette().status_danger_solid)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
            .inner_margin(Margin::symmetric(7, 2))
            .show(ui, |ui| {
                ui.label(rich_semibold(
                    "Missing Clip",
                    FONT_SIZE_SMALL_PX,
                    palette().status_danger_ink_on_solid,
                ));
            });
        return RecordingInlineOutcome {
            did_edit: false,
            did_request_unpack: false,
        };
    };

    let short_name = truncate_display_text(&clip.name, MAX_RECORDING_INLINE_NAME_CHARS);
    ui.label(rich_semibold(
        format!("● {short_name}"),
        BLOCK_LABEL_SIZE_PX,
        visual_colors.text_primary,
    ));

    let shown_events = if clip.events.is_empty() {
        event_count as usize
    } else {
        clip.events.len()
    };
    let shown_ms = if clip.events.is_empty() {
        duration_ms
    } else {
        clip.duration_ms()
    };
    let badge_text = format!("{shown_events} ev · {}", format_duration_compact(shown_ms));
    Frame::NONE
        .fill(visual_colors.badge_bg)
        .stroke(Stroke::new(1.0, visual_colors.pill_well_border))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(rich_mono_bold(
                badge_text,
                FONT_SIZE_SMALL_PX,
                visual_colors.text_muted,
            ));
        });

    render_muted_word(ui, "at", visual_colors);
    let did_edit = render_f64_pill(
        ui,
        speed_multiplier,
        MIN_PLAYBACK_SPEED..=MAX_PLAYBACK_SPEED,
        0.05,
        2,
    );
    render_muted_word(ui, "×", visual_colors);

    let mut did_request_unpack = false;
    if allow_unpack {
        let unpack_button = Button::new(rich_semibold(
            "Unpack",
            FONT_SIZE_SMALL_PX,
            visual_colors.text_primary,
        ))
        .fill(visual_colors.pill_well_bg)
        .stroke(Stroke::new(1.0, visual_colors.pill_well_border))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
        .sense(Sense::click_and_drag());
        if ui
            .add(unpack_button)
            .on_hover_text("Convert this recorded clip into editable visual blocks inline")
            .clicked()
        {
            did_request_unpack = true;
        }
    }

    RecordingInlineOutcome {
        did_edit,
        did_request_unpack,
    }
}

pub(crate) fn format_duration_compact(duration_ms: u64) -> String {
    if duration_ms < 1_000 {
        return format!("{duration_ms}ms");
    }
    let seconds = (duration_ms as f64) / 1_000.0;
    format!("{seconds:.1}s")
}
