use std::fmt::Debug;
use std::hash::Hash;

use clickforge_sdk::{InputTrigger, MouseButton};
use egui::{ComboBox, CornerRadius, Frame, Id, Margin, Stroke, Ui};

use crate::models::{ComparisonOperator, ConditionExpr, MAX_CONDITION_TREE_DEPTH};
use crate::ui::block_field_editors::key_picker::render_input_trigger_picker;
use crate::ui::block_field_editors::{
    MAX_VARIABLE_VALUE, MIN_VARIABLE_VALUE, VARIABLE_INPUT_WIDTH_PX, render_f64_pill,
    render_mono_text_pill, render_muted_word,
};
use crate::ui::theme::{
    ACCENT_PRIMARY, ACCENT_PRIMARY_TINT, BlockVisualColors, CORNER_RADIUS_PILL_PX,
    FONT_SIZE_SMALL_PX, rich_mono_bold,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CompoundConditionTarget {
    Not,
    And,
    Or,
}

/// Renders an inline editable boolean condition expression tree for C-block headers.
pub(super) fn render_condition_editor(
    ui: &mut Ui,
    widget_id: Id,
    condition: &mut ConditionExpr,
    visual_colors: BlockVisualColors,
    nesting_depth: usize,
) -> bool {
    let mut did_change = render_condition_kind_combo(ui, widget_id, condition, nesting_depth);
    let next_depth = nesting_depth.saturating_add(1);
    let is_and_condition = matches!(condition, ConditionExpr::And { .. });
    match condition {
        ConditionExpr::IsInputPressed { input } => {
            did_change |=
                render_input_trigger_picker(ui, widget_id.with("in"), input, visual_colors);
        }
        ConditionExpr::RandomChance { chance_percent } => {
            did_change |= render_f64_pill(ui, chance_percent, 0.0..=100.0, 1.0, 1);
            render_muted_word(ui, "%", visual_colors);
        }
        ConditionExpr::CompareVariable {
            variable_name,
            operator,
            target_value,
        } => {
            did_change |= render_mono_text_pill(ui, variable_name, VARIABLE_INPUT_WIDTH_PX, "var");
            did_change |= render_comparison_operator_combo(ui, widget_id.with("op"), operator);
            did_change |= render_f64_pill(
                ui,
                target_value,
                MIN_VARIABLE_VALUE..=MAX_VARIABLE_VALUE,
                0.5,
                2,
            );
        }
        ConditionExpr::Not { inner_condition } => {
            did_change |= render_nested_condition_chip(
                ui,
                widget_id.with("not"),
                inner_condition,
                visual_colors,
                next_depth,
            );
        }
        ConditionExpr::And {
            left_condition,
            right_condition,
        }
        | ConditionExpr::Or {
            left_condition,
            right_condition,
        } => {
            let connector = if is_and_condition { "AND" } else { "OR" };
            did_change |= render_nested_condition_chip(
                ui,
                widget_id.with((connector, "l")),
                left_condition,
                visual_colors,
                next_depth,
            );
            Frame::NONE
                .fill(ACCENT_PRIMARY_TINT)
                .stroke(Stroke::new(1.0, ACCENT_PRIMARY))
                .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
                .inner_margin(Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.label(rich_mono_bold(
                        connector,
                        FONT_SIZE_SMALL_PX,
                        ACCENT_PRIMARY,
                    ));
                });
            did_change |= render_nested_condition_chip(
                ui,
                widget_id.with((connector, "r")),
                right_condition,
                visual_colors,
                next_depth,
            );
        }
    }
    did_change
}

fn render_nested_condition_chip(
    ui: &mut Ui,
    widget_id: Id,
    condition: &mut ConditionExpr,
    visual_colors: BlockVisualColors,
    nesting_depth: usize,
) -> bool {
    let mut did_change = false;
    Frame::NONE
        .fill(visual_colors.badge_bg)
        .stroke(Stroke::new(1.0, visual_colors.pill_well_border))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                did_change =
                    render_condition_editor(ui, widget_id, condition, visual_colors, nesting_depth);
            });
        });
    did_change
}

fn render_condition_kind_combo(
    ui: &mut Ui,
    widget_id: Id,
    condition: &mut ConditionExpr,
    nesting_depth: usize,
) -> bool {
    let mut did_change = false;
    ComboBox::from_id_salt(widget_id.with(("cond_kind", nesting_depth)))
        .selected_text(condition_variant_label(condition))
        .width(124.0)
        .show_ui(ui, |ui| {
            let is_input = matches!(condition, ConditionExpr::IsInputPressed { .. });
            if ui.selectable_label(is_input, "Input Pressed").clicked() && !is_input {
                *condition = ConditionExpr::IsInputPressed {
                    input: InputTrigger::Mouse(MouseButton::Left),
                };
                did_change = true;
            }
            let is_chance = matches!(condition, ConditionExpr::RandomChance { .. });
            if ui.selectable_label(is_chance, "Random Chance %").clicked() && !is_chance {
                *condition = ConditionExpr::RandomChance {
                    chance_percent: 50.0,
                };
                did_change = true;
            }
            let is_compare = matches!(condition, ConditionExpr::CompareVariable { .. });
            if ui
                .selectable_label(is_compare, "Compare Variable")
                .clicked()
                && !is_compare
            {
                *condition = ConditionExpr::CompareVariable {
                    variable_name: "counter".to_string(),
                    operator: ComparisonOperator::LessThan,
                    target_value: 10.0,
                };
                did_change = true;
            }
            let can_wrap_deeper = can_wrap_condition_deeper(condition, nesting_depth);
            let is_compound = is_compound_condition(condition);
            if can_wrap_deeper || is_compound {
                ui.separator();
                did_change |= render_compound_condition_options(ui, condition, nesting_depth);
            }
        });
    did_change
}

fn render_compound_condition_options(
    ui: &mut Ui,
    condition: &mut ConditionExpr,
    nesting_depth: usize,
) -> bool {
    let can_wrap_deeper = can_wrap_condition_deeper(condition, nesting_depth);
    let is_not = matches!(condition, ConditionExpr::Not { .. });
    let is_and = matches!(condition, ConditionExpr::And { .. });
    let is_or = matches!(condition, ConditionExpr::Or { .. });
    let depth_limit_tooltip =
        format!("Maximum condition nesting depth ({MAX_CONDITION_TREE_DEPTH}) reached.");

    let mut did_change = false;
    let can_pick_not = is_not || can_wrap_deeper;
    let not_response = ui
        .add_enabled_ui(can_pick_not, |ui| ui.selectable_label(is_not, "NOT (...)"))
        .inner;
    if !can_pick_not {
        not_response.on_disabled_hover_text(depth_limit_tooltip.as_str());
    } else if not_response.clicked() {
        did_change |=
            switch_condition_to_compound(condition, CompoundConditionTarget::Not, nesting_depth);
    }

    let can_pick_and = is_and || is_or || can_wrap_deeper;
    let and_response = ui
        .add_enabled_ui(can_pick_and, |ui| {
            ui.selectable_label(is_and, "AND (A & B)")
        })
        .inner;
    if !can_pick_and {
        and_response.on_disabled_hover_text(depth_limit_tooltip.as_str());
    } else if and_response.clicked() {
        did_change |=
            switch_condition_to_compound(condition, CompoundConditionTarget::And, nesting_depth);
    }

    let can_pick_or = is_or || is_and || can_wrap_deeper;
    let or_response = ui
        .add_enabled_ui(can_pick_or, |ui| ui.selectable_label(is_or, "OR (A | B)"))
        .inner;
    if !can_pick_or {
        or_response.on_disabled_hover_text(depth_limit_tooltip.as_str());
    } else if or_response.clicked() {
        did_change |=
            switch_condition_to_compound(condition, CompoundConditionTarget::Or, nesting_depth);
    }

    did_change
}

fn can_wrap_condition_deeper(condition: &ConditionExpr, ancestor_depth: usize) -> bool {
    ancestor_depth.saturating_add(condition.nesting_depth()) < MAX_CONDITION_TREE_DEPTH
}

fn is_compound_condition(condition: &ConditionExpr) -> bool {
    matches!(
        condition,
        ConditionExpr::Not { .. } | ConditionExpr::And { .. } | ConditionExpr::Or { .. }
    )
}

fn switch_condition_to_compound(
    condition: &mut ConditionExpr,
    target_kind: CompoundConditionTarget,
    ancestor_depth: usize,
) -> bool {
    let can_wrap_deeper = can_wrap_condition_deeper(condition, ancestor_depth);
    match target_kind {
        CompoundConditionTarget::Not => {
            if matches!(condition, ConditionExpr::Not { .. }) || !can_wrap_deeper {
                return false;
            }
            *condition = ConditionExpr::Not {
                inner_condition: Box::new(condition.clone()),
            };
            true
        }
        CompoundConditionTarget::And => match &*condition {
            ConditionExpr::And { .. } => false,
            ConditionExpr::Or {
                left_condition,
                right_condition,
            } => {
                let preserved_left = left_condition.clone();
                let preserved_right = right_condition.clone();
                *condition = ConditionExpr::And {
                    left_condition: preserved_left,
                    right_condition: preserved_right,
                };
                true
            }
            other_condition => {
                if !can_wrap_deeper {
                    return false;
                }
                let wrapped_left = other_condition.clone();
                *condition = ConditionExpr::And {
                    left_condition: Box::new(wrapped_left),
                    right_condition: Box::new(ConditionExpr::IsInputPressed {
                        input: InputTrigger::Mouse(MouseButton::Right),
                    }),
                };
                true
            }
        },
        CompoundConditionTarget::Or => match &*condition {
            ConditionExpr::Or { .. } => false,
            ConditionExpr::And {
                left_condition,
                right_condition,
            } => {
                let preserved_left = left_condition.clone();
                let preserved_right = right_condition.clone();
                *condition = ConditionExpr::Or {
                    left_condition: preserved_left,
                    right_condition: preserved_right,
                };
                true
            }
            other_condition => {
                if !can_wrap_deeper {
                    return false;
                }
                let wrapped_left = other_condition.clone();
                *condition = ConditionExpr::Or {
                    left_condition: Box::new(wrapped_left),
                    right_condition: Box::new(ConditionExpr::RandomChance {
                        chance_percent: 50.0,
                    }),
                };
                true
            }
        },
    }
}

fn condition_variant_label(condition: &ConditionExpr) -> &'static str {
    match condition {
        ConditionExpr::IsInputPressed { .. } => "Input Pressed",
        ConditionExpr::RandomChance { .. } => "Random Chance %",
        ConditionExpr::CompareVariable { .. } => "Compare Variable",
        ConditionExpr::Not { .. } => "NOT",
        ConditionExpr::And { .. } => "All (AND)",
        ConditionExpr::Or { .. } => "Any (OR)",
    }
}

fn render_comparison_operator_combo<SaltType: Hash + Debug>(
    ui: &mut Ui,
    id_salt: SaltType,
    operator: &mut ComparisonOperator,
) -> bool {
    const ALL_OPERATORS: [ComparisonOperator; 6] = [
        ComparisonOperator::Equal,
        ComparisonOperator::NotEqual,
        ComparisonOperator::LessThan,
        ComparisonOperator::LessOrEqual,
        ComparisonOperator::GreaterThan,
        ComparisonOperator::GreaterOrEqual,
    ];
    let mut did_change = false;
    ComboBox::from_id_salt(id_salt)
        .selected_text(operator.display_symbol())
        .width(50.0)
        .show_ui(ui, |ui| {
            for candidate in ALL_OPERATORS {
                did_change |= ui
                    .selectable_value(operator, candidate, candidate.display_symbol())
                    .changed();
            }
        });
    did_change
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alternating_compound_wraps_cannot_exceed_max_condition_tree_depth() {
        let mut condition = ConditionExpr::IsInputPressed {
            input: InputTrigger::Mouse(MouseButton::Left),
        };
        for step_index in 0..(MAX_CONDITION_TREE_DEPTH + 4) {
            let target = if step_index % 2 == 0 {
                CompoundConditionTarget::Not
            } else {
                CompoundConditionTarget::And
            };
            let did_wrap = switch_condition_to_compound(&mut condition, target, 0);
            if step_index < MAX_CONDITION_TREE_DEPTH {
                assert!(did_wrap);
            } else {
                assert!(!did_wrap);
            }
            assert!(condition.nesting_depth() <= MAX_CONDITION_TREE_DEPTH);
        }
        assert_eq!(condition.nesting_depth(), MAX_CONDITION_TREE_DEPTH);
    }

    #[test]
    fn switching_between_and_and_or_preserves_both_child_conditions() {
        let left_branch = ConditionExpr::RandomChance {
            chance_percent: 25.0,
        };
        let right_branch = ConditionExpr::CompareVariable {
            variable_name: "hits".to_string(),
            operator: ComparisonOperator::GreaterOrEqual,
            target_value: 7.0,
        };
        let mut condition = ConditionExpr::And {
            left_condition: Box::new(left_branch.clone()),
            right_condition: Box::new(right_branch.clone()),
        };

        assert!(switch_condition_to_compound(
            &mut condition,
            CompoundConditionTarget::Or,
            MAX_CONDITION_TREE_DEPTH,
        ));
        assert_eq!(
            condition,
            ConditionExpr::Or {
                left_condition: Box::new(left_branch.clone()),
                right_condition: Box::new(right_branch.clone()),
            }
        );

        assert!(switch_condition_to_compound(
            &mut condition,
            CompoundConditionTarget::And,
            MAX_CONDITION_TREE_DEPTH,
        ));
        assert_eq!(
            condition,
            ConditionExpr::And {
                left_condition: Box::new(left_branch),
                right_condition: Box::new(right_branch),
            }
        );
    }
}
