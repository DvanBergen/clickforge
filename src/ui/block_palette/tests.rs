use clickforge_sdk::{InputTrigger, KeyCode, MouseButton};
use egui::{Rect, pos2};

use super::{
    BlockDragPayload, BlockDragState, is_template_identical_to_active_trigger,
    templates::PaletteTemplateId,
};
use crate::models::{BlockCategory, BlockSlotTarget, StatementKind, TriggerBlock};

#[test]
fn offer_slot_candidate_rejects_offscreen_slots_and_pointers() {
    let mut drag_state = BlockDragState::default();
    drag_state.start_drag(
        BlockDragPayload::NewStatement(StatementKind::DoNothing),
        "Do Nothing",
        "",
        BlockCategory::Control,
    );
    let viewport_clip_rect = Rect::from_min_max(pos2(240.0, 100.0), pos2(900.0, 500.0));
    let root_slot = BlockSlotTarget::Root { insert_index: 0 };

    drag_state.offer_slot_candidate(
        pos2(300.0, 80.0),
        viewport_clip_rect,
        root_slot,
        84.0,
        260.0,
        600.0,
        0,
    );
    assert!(drag_state.hovered_slot.is_none());

    drag_state.offer_slot_candidate(
        pos2(300.0, 105.0),
        viewport_clip_rect,
        root_slot,
        92.0,
        260.0,
        600.0,
        0,
    );
    assert!(drag_state.hovered_slot.is_none());

    drag_state.offer_slot_candidate(
        pos2(300.0, 140.0),
        viewport_clip_rect,
        root_slot,
        148.0,
        260.0,
        600.0,
        0,
    );
    assert_eq!(
        drag_state.hovered_slot.map(|slot| slot.target_slot),
        Some(root_slot)
    );
}

#[test]
fn reset_frame_targets_snapshots_previous_hovered_slot_for_empty_pockets() {
    let mut drag_state = BlockDragState::default();
    drag_state.start_drag(
        BlockDragPayload::NewStatement(StatementKind::DoNothing),
        "Do Nothing",
        "",
        BlockCategory::Control,
    );
    let viewport_clip_rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(600.0, 600.0));
    let target_slot = BlockSlotTarget::Root { insert_index: 1 };
    drag_state.offer_slot_candidate(
        pos2(120.0, 200.0),
        viewport_clip_rect,
        target_slot,
        204.0,
        20.0,
        320.0,
        0,
    );
    assert!(drag_state.previous_frame_hovered_slot.is_none());

    drag_state.reset_frame_targets();
    assert!(drag_state.hovered_slot.is_none());
    assert_eq!(
        drag_state
            .previous_frame_hovered_slot
            .map(|slot| slot.target_slot),
        Some(target_slot)
    );
}

#[test]
fn identical_active_trigger_matches_only_when_exact_trigger_matches() {
    let default_while_held = TriggerBlock::WhileInputHeld {
        trigger_input: InputTrigger::Mouse(MouseButton::Left),
        additional_held_inputs: Vec::new(),
    };
    assert!(is_template_identical_to_active_trigger(
        PaletteTemplateId::WhileHeld,
        Some(&default_while_held),
    ));
    assert!(!is_template_identical_to_active_trigger(
        PaletteTemplateId::LoopActive,
        Some(&default_while_held),
    ));

    let chorded_while_held = TriggerBlock::WhileInputHeld {
        trigger_input: InputTrigger::Mouse(MouseButton::Left),
        additional_held_inputs: vec![InputTrigger::Key(KeyCode::LeftShift)],
    };
    assert!(!is_template_identical_to_active_trigger(
        PaletteTemplateId::WhileHeld,
        Some(&chorded_while_held),
    ));
}
