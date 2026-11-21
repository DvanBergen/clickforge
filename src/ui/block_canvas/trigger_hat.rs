use clickforge_sdk::{InputTrigger, KeyCode, MouseButton};
use egui::{
    Button, ComboBox, CornerRadius, Frame, Id, Margin, Pos2, Sense, Shape, Stroke, Ui, vec2,
};

use crate::models::{BlockCategory, MAX_TRIGGER_AND_INPUTS, TriggerBlock};
use crate::ui::block_field_editors::{render_input_trigger_picker, with_pill_well_style};
use crate::ui::block_node_renderer::{
    BLOCK_MAX_WIDTH_PX, FULL_BLOCK_GEOMETRY, build_trigger_hat_shapes,
};
use crate::ui::block_palette::BlockDragState;
use crate::ui::theme::{
    BlockVisualColors, CORNER_RADIUS_PILL_PX, FONT_SIZE_BODY_PX, FONT_SIZE_SMALL_PX,
    block_visual_colors, palette, rich_mono_bold, rich_semibold,
};

const HAT_MIN_WIDTH_PX: f32 = 320.0;
const TRIGGER_MODE_COMBO_WIDTH_PX: f32 = 156.0;
const CHORD_REMOVE_BUTTON_SIZE_PX: f32 = 22.0;
const DEFAULT_CHORD_CANDIDATES: [InputTrigger; 6] = [
    InputTrigger::Key(KeyCode::LeftShift),
    InputTrigger::Key(KeyCode::LeftCtrl),
    InputTrigger::Key(KeyCode::LeftAlt),
    InputTrigger::Key(KeyCode::RightShift),
    InputTrigger::Key(KeyCode::Space),
    InputTrigger::Mouse(MouseButton::Right),
];

#[derive(Debug, Clone)]
struct CachedNonLoopTrigger {
    trigger_input: InputTrigger,
    additional_held_inputs: Vec<InputTrigger>,
}

/// Renders the Trigger Hat block at the top of the visual script stack, including `+ AND` chords.
pub(super) fn render_trigger_hat_block(
    ui: &mut Ui,
    script_id: &str,
    trigger: &mut TriggerBlock,
    pointer_pos: Option<Pos2>,
    drag_state: &mut BlockDragState,
) -> bool {
    let visual_colors = block_visual_colors(BlockCategory::Trigger);
    let mut did_change = false;
    let background_shape_index = ui.painter().add(Shape::Noop);
    store_non_loop_trigger_cache(ui, script_id, trigger);

    let hat_response = Frame::NONE
        .inner_margin(Margin {
            left: 14,
            right: 16,
            top: (FULL_BLOCK_GEOMETRY.hat_dome_height_px as i8) + 8,
            bottom: 9,
        })
        .show(ui, |ui| {
            ui.set_min_width(HAT_MIN_WIDTH_PX);
            ui.set_max_width(BLOCK_MAX_WIDTH_PX);
            with_pill_well_style(ui, visual_colors, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(rich_semibold(
                        "When",
                        FONT_SIZE_BODY_PX,
                        visual_colors.text_primary,
                    ));

                    ComboBox::from_id_salt(("trigger_mode", script_id))
                        .selected_text(trigger_mode_label(trigger))
                        .width(TRIGGER_MODE_COMBO_WIDTH_PX)
                        .show_ui(ui, |ui| {
                            did_change |= render_trigger_mode_options(ui, script_id, trigger);
                        });

                    did_change |=
                        render_trigger_inputs_inline(ui, script_id, trigger, visual_colors);
                });
            });
        });

    store_non_loop_trigger_cache(ui, script_id, trigger);

    let hat_rect = hat_response.response.rect;
    let is_hovering_replacement = drag_state.is_dragging_trigger()
        && pointer_pos.is_some_and(|pointer| {
            ui.clip_rect().contains(pointer) && hat_rect.expand(14.0).contains(pointer)
        });
    if is_hovering_replacement {
        drag_state.is_hovering_trigger_hat = true;
    }

    let has_duplicate_inputs = has_duplicate_trigger_input(trigger);
    let (fill_color, border_color, stroke_width_px) = if is_hovering_replacement {
        (visual_colors.fill_hover, palette().accent_primary, 2.25)
    } else if drag_state.is_dragging_trigger() {
        (visual_colors.fill, palette().accent_primary, 1.75)
    } else if has_duplicate_inputs {
        (visual_colors.fill, palette().status_danger_border, 1.75)
    } else {
        (
            visual_colors.fill,
            visual_colors.border,
            FULL_BLOCK_GEOMETRY.stroke_width_px,
        )
    };

    let hat_shapes = build_trigger_hat_shapes(
        hat_rect,
        FULL_BLOCK_GEOMETRY,
        fill_color,
        border_color,
        visual_colors.top_highlight,
        stroke_width_px,
    );
    ui.painter()
        .set(background_shape_index, Shape::Vec(hat_shapes));

    did_change
}

fn render_trigger_inputs_inline(
    ui: &mut Ui,
    script_id: &str,
    trigger: &mut TriggerBlock,
    visual_colors: BlockVisualColors,
) -> bool {
    match trigger {
        TriggerBlock::WhileInputHeld {
            trigger_input,
            additional_held_inputs,
        }
        | TriggerBlock::OnInputToggle {
            trigger_input,
            additional_held_inputs,
        }
        | TriggerBlock::OnInputPressed {
            trigger_input,
            additional_held_inputs,
        } => {
            let mut did_change = render_input_trigger_picker(
                ui,
                ("hat_input", script_id),
                trigger_input,
                visual_colors,
            );
            did_change |= render_additional_chord_inputs(
                ui,
                script_id,
                *trigger_input,
                additional_held_inputs,
                visual_colors,
            );
            did_change
        }
        TriggerBlock::LoopWhileActive => {
            ui.label(rich_semibold(
                "while armed & focused",
                FONT_SIZE_SMALL_PX,
                visual_colors.text_muted,
            ));
            false
        }
    }
}

fn render_additional_chord_inputs(
    ui: &mut Ui,
    script_id: &str,
    primary_trigger_input: InputTrigger,
    additional_held_inputs: &mut Vec<InputTrigger>,
    visual_colors: BlockVisualColors,
) -> bool {
    let mut did_change = false;
    let mut index_to_remove: Option<usize> = None;
    let chord_snapshot = additional_held_inputs.clone();

    for (chord_index, chord_input) in additional_held_inputs.iter_mut().enumerate() {
        let is_duplicate =
            is_duplicate_chord_input(primary_trigger_input, &chord_snapshot, chord_index);
        let chord_frame = if is_duplicate {
            Frame::NONE
                .fill(palette().status_danger_tint)
                .stroke(Stroke::new(1.0, palette().status_danger_border))
                .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
                .inner_margin(Margin::symmetric(5, 1))
        } else {
            Frame::NONE
        };

        let chord_response = chord_frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                let (badge_fill, badge_border, badge_ink) = if is_duplicate {
                    (
                        palette().status_danger_tint,
                        palette().status_danger_border,
                        palette().status_danger_ink,
                    )
                } else {
                    (
                        visual_colors.badge_bg,
                        visual_colors.pill_well_border,
                        visual_colors.text_primary,
                    )
                };
                let and_badge_response = Frame::NONE
                    .fill(badge_fill)
                    .stroke(Stroke::new(1.0, badge_border))
                    .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
                    .inner_margin(Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.label(rich_mono_bold("AND", FONT_SIZE_SMALL_PX, badge_ink));
                    })
                    .response;
                if is_duplicate {
                    and_badge_response.on_hover_text(
                        "Duplicate trigger input: already present in this trigger chord.",
                    );
                }

                did_change |= render_input_trigger_picker(
                    ui,
                    ("hat_and_input", script_id, chord_index),
                    chord_input,
                    visual_colors,
                );

                let remove_button = Button::new(rich_semibold(
                    "×",
                    FONT_SIZE_SMALL_PX,
                    if is_duplicate {
                        palette().status_danger_ink
                    } else {
                        visual_colors.text_muted
                    },
                ))
                .fill(visual_colors.badge_bg)
                .stroke(Stroke::new(
                    1.0,
                    if is_duplicate {
                        palette().status_danger_border
                    } else {
                        visual_colors.pill_well_border
                    },
                ))
                .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
                .min_size(vec2(
                    CHORD_REMOVE_BUTTON_SIZE_PX,
                    CHORD_REMOVE_BUTTON_SIZE_PX,
                ))
                .sense(Sense::click_and_drag());

                if ui
                    .add(remove_button)
                    .on_hover_text("Remove this AND trigger input")
                    .clicked()
                {
                    index_to_remove = Some(chord_index);
                }
            });
        });

        if is_duplicate {
            chord_response
                .response
                .on_hover_text("Duplicate trigger input: already present in this trigger chord.");
        }
    }

    if let Some(remove_index) = index_to_remove {
        additional_held_inputs.remove(remove_index);
        did_change = true;
    }

    if additional_held_inputs.len() < MAX_TRIGGER_AND_INPUTS {
        let add_chord_button = Button::new(rich_mono_bold(
            "+ AND",
            FONT_SIZE_SMALL_PX,
            visual_colors.text_primary,
        ))
        .fill(visual_colors.badge_bg)
        .stroke(Stroke::new(1.0, visual_colors.pill_well_border))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
        .sense(Sense::click_and_drag());

        if ui
            .add(add_chord_button)
            .on_hover_text("Require another key or mouse button to be held simultaneously")
            .clicked()
        {
            let next_chord_input =
                select_next_default_chord_input(primary_trigger_input, additional_held_inputs);
            additional_held_inputs.push(next_chord_input);
            did_change = true;
        }
    }

    did_change
}

fn select_next_default_chord_input(
    primary_trigger_input: InputTrigger,
    existing_additional_inputs: &[InputTrigger],
) -> InputTrigger {
    for candidate_input in DEFAULT_CHORD_CANDIDATES {
        if candidate_input != primary_trigger_input
            && !existing_additional_inputs.contains(&candidate_input)
        {
            return candidate_input;
        }
    }
    InputTrigger::Key(KeyCode::LeftShift)
}

fn is_duplicate_chord_input(
    primary_trigger_input: InputTrigger,
    additional_held_inputs: &[InputTrigger],
    chord_index: usize,
) -> bool {
    let Some(&current_input) = additional_held_inputs.get(chord_index) else {
        return false;
    };
    if current_input == primary_trigger_input {
        return true;
    }
    additional_held_inputs
        .iter()
        .enumerate()
        .any(|(other_index, other_input)| {
            other_index != chord_index && *other_input == current_input
        })
}

fn has_duplicate_trigger_input(trigger: &TriggerBlock) -> bool {
    let combined_inputs = trigger.all_trigger_inputs();
    for (current_index, candidate_input) in combined_inputs.iter().enumerate() {
        if combined_inputs[..current_index].contains(candidate_input) {
            return true;
        }
    }
    false
}

fn trigger_cache_id(script_id: &str) -> Id {
    Id::unique(("trigger_hat_cached_inputs", script_id))
}

fn store_non_loop_trigger_cache(ui: &Ui, script_id: &str, trigger: &TriggerBlock) {
    let Some(trigger_input) = trigger.trigger_input() else {
        return;
    };
    let cached = CachedNonLoopTrigger {
        trigger_input,
        additional_held_inputs: trigger.additional_held_inputs().to_vec(),
    };
    let cache_id = trigger_cache_id(script_id);
    ui.ctx().data_mut(|data| data.insert_temp(cache_id, cached));
}

fn resolve_restored_non_loop_inputs(
    ui: &Ui,
    script_id: &str,
    trigger: &TriggerBlock,
    fallback_input: InputTrigger,
) -> (InputTrigger, Vec<InputTrigger>) {
    if let Some(current_input) = trigger.trigger_input() {
        return (current_input, trigger.additional_held_inputs().to_vec());
    }
    let cache_id = trigger_cache_id(script_id);
    if let Some(cached) = ui
        .ctx()
        .data(|data| data.get_temp::<CachedNonLoopTrigger>(cache_id))
    {
        return (cached.trigger_input, cached.additional_held_inputs);
    }
    (fallback_input, Vec::new())
}

fn render_trigger_mode_options(ui: &mut Ui, script_id: &str, trigger: &mut TriggerBlock) -> bool {
    let mut did_change = false;

    let is_while_held = matches!(trigger, TriggerBlock::WhileInputHeld { .. });
    if ui
        .selectable_label(is_while_held, "While Input Held")
        .clicked()
        && !is_while_held
    {
        let (trigger_input, additional_held_inputs) = resolve_restored_non_loop_inputs(
            ui,
            script_id,
            trigger,
            InputTrigger::Mouse(MouseButton::Left),
        );
        *trigger = TriggerBlock::WhileInputHeld {
            trigger_input,
            additional_held_inputs,
        };
        did_change = true;
    }

    let is_toggle = matches!(trigger, TriggerBlock::OnInputToggle { .. });
    if ui.selectable_label(is_toggle, "Toggle on Input").clicked() && !is_toggle {
        let (trigger_input, additional_held_inputs) = resolve_restored_non_loop_inputs(
            ui,
            script_id,
            trigger,
            InputTrigger::Key(KeyCode::F5),
        );
        *trigger = TriggerBlock::OnInputToggle {
            trigger_input,
            additional_held_inputs,
        };
        did_change = true;
    }

    let is_pressed = matches!(trigger, TriggerBlock::OnInputPressed { .. });
    if ui.selectable_label(is_pressed, "Once on Press").clicked() && !is_pressed {
        let (trigger_input, additional_held_inputs) = resolve_restored_non_loop_inputs(
            ui,
            script_id,
            trigger,
            InputTrigger::Mouse(MouseButton::Side),
        );
        *trigger = TriggerBlock::OnInputPressed {
            trigger_input,
            additional_held_inputs,
        };
        did_change = true;
    }

    let is_loop_active = matches!(trigger, TriggerBlock::LoopWhileActive);
    if ui
        .selectable_label(is_loop_active, "Loop While Active")
        .clicked()
        && !is_loop_active
    {
        store_non_loop_trigger_cache(ui, script_id, trigger);
        *trigger = TriggerBlock::LoopWhileActive;
        did_change = true;
    }

    did_change
}

fn trigger_mode_label(trigger: &TriggerBlock) -> &'static str {
    match trigger {
        TriggerBlock::WhileInputHeld { .. } => "While Input Held",
        TriggerBlock::OnInputToggle { .. } => "Toggle on Input",
        TriggerBlock::OnInputPressed { .. } => "Once on Press",
        TriggerBlock::LoopWhileActive => "Loop While Active",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_next_default_chord_input_never_duplicates_existing_inputs() {
        let primary_input = InputTrigger::Key(KeyCode::LeftShift);
        let mut additional_inputs = Vec::new();
        for _step_index in 0..MAX_TRIGGER_AND_INPUTS {
            let next_input = select_next_default_chord_input(primary_input, &additional_inputs);
            assert_ne!(next_input, primary_input);
            assert!(!additional_inputs.contains(&next_input));
            additional_inputs.push(next_input);
        }
    }

    #[test]
    fn duplicate_chord_detection_flags_primary_and_sibling_collisions() {
        let primary_input = InputTrigger::Mouse(MouseButton::Left);
        let chords = vec![
            InputTrigger::Mouse(MouseButton::Left),
            InputTrigger::Key(KeyCode::LeftShift),
            InputTrigger::Key(KeyCode::LeftShift),
            InputTrigger::Key(KeyCode::Space),
        ];
        assert!(is_duplicate_chord_input(primary_input, &chords, 0));
        assert!(is_duplicate_chord_input(primary_input, &chords, 1));
        assert!(is_duplicate_chord_input(primary_input, &chords, 2));
        assert!(!is_duplicate_chord_input(primary_input, &chords, 3));

        let duplicate_trigger = TriggerBlock::WhileInputHeld {
            trigger_input: primary_input,
            additional_held_inputs: chords,
        };
        assert!(has_duplicate_trigger_input(&duplicate_trigger));

        let unique_trigger = TriggerBlock::WhileInputHeld {
            trigger_input: primary_input,
            additional_held_inputs: vec![InputTrigger::Key(KeyCode::LeftShift)],
        };
        assert!(!has_duplicate_trigger_input(&unique_trigger));
    }
}
