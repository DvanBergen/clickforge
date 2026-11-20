use egui::{Event, RawInput};

/// Folds `egui` pointer enter/move/click/leave events idempotently across `Full` and `LogicOnly` ticks.
pub(super) fn resolve_pointer_presence_from_events(
    was_pointer_inside: bool,
    events: &[Event],
) -> bool {
    let mut is_pointer_inside = was_pointer_inside;
    for event in events {
        match event {
            Event::PointerMoved(_) | Event::PointerButton { .. } => {
                is_pointer_inside = true;
            }
            Event::PointerGone => {
                is_pointer_inside = false;
            }
            _ => {}
        }
    }
    is_pointer_inside
}

/// Evaluates `(is_pointer_inside, is_self_window_active)` directly from `RawInput` before `logic`/`ui`.
pub(super) fn evaluate_self_window_guard_from_raw_input(
    was_pointer_inside: bool,
    is_window_hidden_to_tray: bool,
    raw_input: &RawInput,
) -> (bool, bool) {
    let viewport_info = raw_input.viewports.get(&raw_input.viewport_id);
    let is_minimized_or_occluded = viewport_info
        .is_some_and(|info| info.minimized == Some(true) || info.occluded == Some(true));
    if is_window_hidden_to_tray || is_minimized_or_occluded {
        return (false, false);
    }
    let is_pointer_inside =
        resolve_pointer_presence_from_events(was_pointer_inside, &raw_input.events);
    let has_keyboard_focus = viewport_info
        .and_then(|info| info.focused)
        .unwrap_or(raw_input.focused);
    let is_self_active = is_pointer_inside || has_keyboard_focus;
    (is_pointer_inside, is_self_active)
}

#[cfg(test)]
mod tests {
    use egui::{Event, RawInput, ViewportId, ViewportInfo, pos2};

    use super::{evaluate_self_window_guard_from_raw_input, resolve_pointer_presence_from_events};

    #[test]
    fn pointer_presence_folds_enter_leave_logic_only_replay_and_reenter() {
        let entered =
            resolve_pointer_presence_from_events(false, &[Event::PointerMoved(pos2(48.0, 24.0))]);
        assert!(entered);

        let left_events = [Event::PointerMoved(pos2(48.0, 24.0)), Event::PointerGone];
        let left_once = resolve_pointer_presence_from_events(entered, &left_events);
        assert!(!left_once);

        // Replaying pending_raw_input across LogicOnly ticks must remain false.
        let left_replayed = resolve_pointer_presence_from_events(left_once, &left_events);
        assert!(!left_replayed);

        let reentered = resolve_pointer_presence_from_events(
            left_replayed,
            &[
                Event::PointerMoved(pos2(48.0, 24.0)),
                Event::PointerGone,
                Event::PointerMoved(pos2(120.0, 64.0)),
            ],
        );
        assert!(reentered);
    }

    #[test]
    fn self_window_guard_clears_when_minimized_occluded_or_left_in_logic_only_mode() {
        let mut raw_input = RawInput {
            focused: false,
            events: vec![Event::PointerGone],
            ..RawInput::default()
        };
        raw_input.viewports.insert(
            ViewportId::ROOT,
            ViewportInfo {
                focused: Some(false),
                minimized: Some(false),
                occluded: Some(false),
                ..ViewportInfo::default()
            },
        );
        assert_eq!(
            evaluate_self_window_guard_from_raw_input(true, false, &raw_input),
            (false, false)
        );

        let mut occluded_input = RawInput {
            focused: true,
            events: vec![Event::PointerMoved(pos2(20.0, 20.0))],
            ..RawInput::default()
        };
        occluded_input.viewports.insert(
            ViewportId::ROOT,
            ViewportInfo {
                focused: Some(true),
                minimized: Some(false),
                occluded: Some(true),
                ..ViewportInfo::default()
            },
        );
        assert_eq!(
            evaluate_self_window_guard_from_raw_input(true, false, &occluded_input),
            (false, false)
        );

        occluded_input.viewports.insert(
            ViewportId::ROOT,
            ViewportInfo {
                focused: Some(true),
                minimized: Some(true),
                occluded: Some(false),
                ..ViewportInfo::default()
            },
        );
        assert_eq!(
            evaluate_self_window_guard_from_raw_input(true, false, &occluded_input),
            (false, false)
        );
    }
}
