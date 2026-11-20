use clickforge_sdk::{InputTrigger, KeyCode, MouseButton};

use crate::engine::generate_rust_source_from_script;
use crate::models::blocks::{
    BlockId, ConditionExpr, StatementBlock, StatementKind, TriggerBlock, VisualProgram,
};
use crate::models::custom_blocks::{CustomBlockColor, CustomBlockDefinition};
use crate::models::script::{ScriptDocument, ScriptMode};
use crate::models::target::TargetScope;

pub use crate::models::blueprints_rust::{RustCodeSnippet, all_rust_code_snippets};

/// Curated grouping for pre-built Visual Script Blueprints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlueprintCategory {
    Clicking,
    Gaming,
    Typing,
    Utility,
}

impl BlueprintCategory {
    /// Returns the human-readable category label for the Blueprints browser.
    pub fn display_label(self) -> &'static str {
        match self {
            Self::Clicking => "Clicking",
            Self::Gaming => "Gaming",
            Self::Typing => "Typing",
            Self::Utility => "Utility",
        }
    }

    /// Returns all blueprint categories in catalog display order.
    pub fn all() -> [Self; 4] {
        [Self::Clicking, Self::Gaming, Self::Typing, Self::Utility]
    }
}

/// Curated Visual Block script template ready to customize and instantiate.
#[derive(Debug, Clone, Copy)]
pub struct VisualScriptBlueprint {
    pub id: &'static str,
    pub name: &'static str,
    pub category: BlueprintCategory,
    pub summary: &'static str,
    pub customization_hint: &'static str,
    pub recommended_global: bool,
    pub recommended_intercept: bool,
    pub recommended_arm_toggle: Option<KeyCode>,
    pub build_program: fn() -> VisualProgram,
}

impl VisualScriptBlueprint {
    /// Creates a ready-to-edit `ScriptDocument` from this blueprint, including matching Rust starter code.
    pub fn instantiate_script(
        &self,
        custom_name: &str,
        scope: TargetScope,
        kill_switch_key: Option<KeyCode>,
    ) -> ScriptDocument {
        let now_unix_ms = ScriptDocument::current_unix_timestamp_ms();
        let trimmed_name = custom_name.trim();
        let resolved_name = if trimmed_name.is_empty() {
            self.name.to_string()
        } else {
            trimmed_name.to_string()
        };
        let visual_program = (self.build_program)();
        let arm_toggle_key = self
            .recommended_arm_toggle
            .filter(|arm_key| Some(*arm_key) != kill_switch_key);

        let mut document = ScriptDocument {
            id: ScriptDocument::generate_unique_id(),
            name: resolved_name,
            description: self.summary.to_string(),
            mode: ScriptMode::VisualBlocks,
            is_enabled: false,
            target_scope: scope,
            kill_switch_key,
            arm_toggle_key,
            intercept_trigger_input: self.recommended_intercept,
            visual_program,
            rust_source: String::new(),
            created_at_unix_ms: now_unix_ms,
            updated_at_unix_ms: now_unix_ms,
        };
        document.rust_source = generate_rust_source_from_script(&document);
        document
    }
}

/// Curated starter specification for a reusable custom tile in the My Blocks library.
#[derive(Debug, Clone, Copy)]
pub struct StarterCustomTileSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub color: CustomBlockColor,
    pub build_statements: fn() -> Vec<StatementBlock>,
}

impl StarterCustomTileSpec {
    /// Builds a fresh `CustomBlockDefinition` with unique identifier and reallocated block IDs.
    pub fn instantiate_definition(&self) -> CustomBlockDefinition {
        CustomBlockDefinition::from_statements(
            self.name,
            self.description,
            self.color,
            (self.build_statements)(),
        )
    }
}

const VISUAL_SCRIPT_BLUEPRINTS: [VisualScriptBlueprint; 8] = [
    VisualScriptBlueprint {
        id: "building-upgrade-chord",
        name: "Building Upgrade Rapid Clicker (Shift + LMB)",
        category: BlueprintCategory::Clicking,
        summary: "Rapidly clicks Left Mouse with Gaussian timing only while Left Shift and Left Mouse are held together.",
        customization_hint: "Adjust the base wait or Gaussian offset range to match game click rate limits.",
        recommended_global: false,
        recommended_intercept: true,
        recommended_arm_toggle: Some(KeyCode::F6),
        build_program: build_building_upgrade_chord_program,
    },
    VisualScriptBlueprint {
        id: "drag-safe-click-switch",
        name: "Drag-Safe Click / Hold Switch",
        category: BlueprintCategory::Clicking,
        summary: "Holds Left Mouse continuously while Left Shift is pressed for camera or item dragging; otherwise rapid-clicks.",
        customization_hint: "Swap Left Shift for any modifier key you prefer for drag-and-drop actions.",
        recommended_global: false,
        recommended_intercept: true,
        recommended_arm_toggle: Some(KeyCode::F6),
        build_program: build_drag_safe_click_switch_program,
    },
    VisualScriptBlueprint {
        id: "afk-anti-idle",
        name: "AFK Anti-Idle Movement",
        category: BlueprintCategory::Utility,
        summary: "Toggles on F7 to tap W and S at randomized 18 to 35 second intervals to prevent idle kicks.",
        customization_hint: "Adjust the uniform wait bounds or replace W and S with jump or strafe keys.",
        recommended_global: false,
        recommended_intercept: false,
        recommended_arm_toggle: None,
        build_program: build_afk_anti_idle_program,
    },
    VisualScriptBlueprint {
        id: "loot-gather-spam",
        name: "Loot & Gather Spammer",
        category: BlueprintCategory::Gaming,
        summary: "While E is held, repeatedly taps F with humanized 60 ms plus 15..35 ms Gaussian spacing.",
        customization_hint: "Bind the trigger and Key Tap blocks to your game interact and pickup keys.",
        recommended_global: false,
        recommended_intercept: false,
        recommended_arm_toggle: None,
        build_program: build_loot_gather_spam_program,
    },
    VisualScriptBlueprint {
        id: "toggle-auto-sprint",
        name: "Toggle Auto-Walk / Sprint",
        category: BlueprintCategory::Gaming,
        summary: "Press Mouse Side once to hold W and Left Shift continuously; press Mouse Side again to release.",
        customization_hint: "Remove Key Down Left Shift for normal auto-walk without sprinting.",
        recommended_global: false,
        recommended_intercept: false,
        recommended_arm_toggle: None,
        build_program: build_toggle_auto_sprint_program,
    },
    VisualScriptBlueprint {
        id: "quick-chat-macro",
        name: "Quick Chat / GG Macro",
        category: BlueprintCategory::Typing,
        summary: "Press F9 once to open chat with Enter, type 'gg wp' with humanized jitter, and send.",
        customization_hint: "Edit the Type Text message and adjust the initial Enter delay for your game chat box.",
        recommended_global: false,
        recommended_intercept: false,
        recommended_arm_toggle: None,
        build_program: build_quick_chat_macro_program,
    },
    VisualScriptBlueprint {
        id: "burst-five-click",
        name: "5-Click Burst Counter",
        category: BlueprintCategory::Clicking,
        summary: "Press Mouse Extra once to fire a 5-click burst while tracking the shot count in a variable.",
        customization_hint: "Change the Repeat count or wait spacing to tune burst length and cadence.",
        recommended_global: false,
        recommended_intercept: false,
        recommended_arm_toggle: None,
        build_program: build_burst_five_click_program,
    },
    VisualScriptBlueprint {
        id: "chance-skill-cycle",
        name: "Chance-Based Skill / Buff Cycle",
        category: BlueprintCategory::Gaming,
        summary: "While Mouse Side is held, taps skill 1 and triggers skill 2 on a 25% random chance every 120 to 180 ms.",
        customization_hint: "Adjust the Random Chance percentage and skill keys to match your build rotation.",
        recommended_global: false,
        recommended_intercept: false,
        recommended_arm_toggle: None,
        build_program: build_chance_skill_cycle_program,
    },
];

const STARTER_CUSTOM_TILES: [StarterCustomTileSpec; 5] = [
    StarterCustomTileSpec {
        id: "starter-humanized-left-click",
        name: "Humanized Left Click",
        description: "Waits 45 ms + Gaussian 10..20 ms, then clicks Left Mouse for 12 ms.",
        color: CustomBlockColor::Coral,
        build_statements: build_humanized_left_click_tile,
    },
    StarterCustomTileSpec {
        id: "starter-quick-double-click",
        name: "Quick Double Click",
        description: "Emits two 12 ms Left Mouse clicks separated by a uniform 55..90 ms gap.",
        color: CustomBlockColor::Blue,
        build_statements: build_quick_double_click_tile,
    },
    StarterCustomTileSpec {
        id: "starter-drag-safe-lmb-hold",
        name: "Drag-Safe LMB Hold",
        description: "Holds virtual Left Mouse down until physical Left Mouse is released.",
        color: CustomBlockColor::Teal,
        build_statements: build_drag_safe_lmb_hold_tile,
    },
    StarterCustomTileSpec {
        id: "starter-chat-line-macro",
        name: "Chat Line Macro",
        description: "Opens chat with Enter, waits 70 ms, types 'gg', and sends with Enter.",
        color: CustomBlockColor::Gold,
        build_statements: build_chat_line_macro_tile,
    },
    StarterCustomTileSpec {
        id: "starter-humanized-pause",
        name: "Humanized Pause",
        description: "Waits 80 ms plus a clamped 20..60 ms Gaussian offset.",
        color: CustomBlockColor::Amber,
        build_statements: build_humanized_pause_tile,
    },
];

/// Returns all 8 curated Visual Script Blueprints.
pub fn all_visual_script_blueprints() -> &'static [VisualScriptBlueprint] {
    &VISUAL_SCRIPT_BLUEPRINTS
}

/// Returns all 5 curated Starter Custom Tiles.
pub fn all_starter_custom_tiles() -> &'static [StarterCustomTileSpec] {
    &STARTER_CUSTOM_TILES
}

fn build_building_upgrade_chord_program() -> VisualProgram {
    let mut program = VisualProgram::new(TriggerBlock::WhileInputHeld {
        trigger_input: InputTrigger::Mouse(MouseButton::Left),
        additional_held_inputs: vec![InputTrigger::Key(KeyCode::LeftShift)],
    });
    program.append_root_block(StatementKind::WaitRandomGaussian {
        base_delay_ms: 45,
        min_offset_ms: 10.0,
        max_offset_ms: 20.0,
        mean_offset_ms: 15.0,
        std_dev_ms: 2.5,
    });
    program.append_root_block(StatementKind::MouseClick {
        mouse_button: MouseButton::Left,
        hold_duration_ms: 12,
    });
    program
}

fn build_drag_safe_click_switch_program() -> VisualProgram {
    let mut program = VisualProgram::new(TriggerBlock::WhileInputHeld {
        trigger_input: InputTrigger::Mouse(MouseButton::Left),
        additional_held_inputs: Vec::new(),
    });
    let hold_block = program.create_block(StatementKind::MouseHoldWhilePressed {
        button: MouseButton::Left,
        watch_input: InputTrigger::Mouse(MouseButton::Left),
    });
    let wait_block = program.create_block(StatementKind::WaitRandomGaussian {
        base_delay_ms: 45,
        min_offset_ms: 10.0,
        max_offset_ms: 20.0,
        mean_offset_ms: 15.0,
        std_dev_ms: 2.5,
    });
    let click_block = program.create_block(StatementKind::MouseClick {
        mouse_button: MouseButton::Left,
        hold_duration_ms: 12,
    });
    program.append_root_block(StatementKind::IfThenElse {
        condition: ConditionExpr::IsInputPressed {
            input: InputTrigger::Key(KeyCode::LeftShift),
        },
        then_blocks: vec![hold_block],
        else_blocks: vec![wait_block, click_block],
    });
    program
}

fn build_afk_anti_idle_program() -> VisualProgram {
    let mut program = VisualProgram::new(TriggerBlock::OnInputToggle {
        trigger_input: InputTrigger::Key(KeyCode::F7),
        additional_held_inputs: Vec::new(),
    });
    program.append_root_block(StatementKind::WaitRandomUniform {
        min_delay_ms: 18_000,
        max_delay_ms: 35_000,
    });
    program.append_root_block(StatementKind::KeyTap {
        key_code: KeyCode::W,
        hold_duration_ms: 45,
    });
    program.append_root_block(StatementKind::WaitRandomUniform {
        min_delay_ms: 200,
        max_delay_ms: 400,
    });
    program.append_root_block(StatementKind::KeyTap {
        key_code: KeyCode::S,
        hold_duration_ms: 45,
    });
    program
}

fn build_loot_gather_spam_program() -> VisualProgram {
    let mut program = VisualProgram::new(TriggerBlock::WhileInputHeld {
        trigger_input: InputTrigger::Key(KeyCode::E),
        additional_held_inputs: Vec::new(),
    });
    program.append_root_block(StatementKind::WaitRandomGaussian {
        base_delay_ms: 60,
        min_offset_ms: 15.0,
        max_offset_ms: 35.0,
        mean_offset_ms: 25.0,
        std_dev_ms: 4.0,
    });
    program.append_root_block(StatementKind::KeyTap {
        key_code: KeyCode::F,
        hold_duration_ms: 18,
    });
    program
}

fn build_toggle_auto_sprint_program() -> VisualProgram {
    let mut program = VisualProgram::new(TriggerBlock::OnInputToggle {
        trigger_input: InputTrigger::Mouse(MouseButton::Side),
        additional_held_inputs: Vec::new(),
    });
    program.append_root_block(StatementKind::KeyDown {
        key_code: KeyCode::W,
    });
    program.append_root_block(StatementKind::KeyDown {
        key_code: KeyCode::LeftShift,
    });
    program.append_root_block(StatementKind::WaitFixed { delay_ms: 40 });
    program
}

fn build_quick_chat_macro_program() -> VisualProgram {
    let mut program = VisualProgram::new(TriggerBlock::OnInputPressed {
        trigger_input: InputTrigger::Key(KeyCode::F9),
        additional_held_inputs: Vec::new(),
    });
    program.append_root_block(StatementKind::KeyTap {
        key_code: KeyCode::Enter,
        hold_duration_ms: 15,
    });
    program.append_root_block(StatementKind::WaitFixed { delay_ms: 80 });
    program.append_root_block(StatementKind::TypeText {
        text: "gg wp".to_string(),
        keystroke_delay_ms: 22,
        jitter_ms: 8,
    });
    program.append_root_block(StatementKind::KeyTap {
        key_code: KeyCode::Enter,
        hold_duration_ms: 15,
    });
    program
}

fn build_burst_five_click_program() -> VisualProgram {
    let mut program = VisualProgram::new(TriggerBlock::OnInputPressed {
        trigger_input: InputTrigger::Mouse(MouseButton::Extra),
        additional_held_inputs: Vec::new(),
    });
    program.append_root_block(StatementKind::SetVariable {
        variable_name: "shots".to_string(),
        value: 0.0,
    });
    let click_block = program.create_block(StatementKind::MouseClick {
        mouse_button: MouseButton::Left,
        hold_duration_ms: 12,
    });
    let increment_block = program.create_block(StatementKind::ChangeVariable {
        variable_name: "shots".to_string(),
        delta_value: 1.0,
    });
    let wait_block = program.create_block(StatementKind::WaitRandomGaussian {
        base_delay_ms: 35,
        min_offset_ms: 5.0,
        max_offset_ms: 15.0,
        mean_offset_ms: 10.0,
        std_dev_ms: 2.0,
    });
    program.append_root_block(StatementKind::RepeatCount {
        repeat_count: 5,
        body_blocks: vec![click_block, increment_block, wait_block],
    });
    program
}

fn build_chance_skill_cycle_program() -> VisualProgram {
    let mut program = VisualProgram::new(TriggerBlock::WhileInputHeld {
        trigger_input: InputTrigger::Mouse(MouseButton::Side),
        additional_held_inputs: Vec::new(),
    });
    program.append_root_block(StatementKind::KeyTap {
        key_code: KeyCode::Digit1,
        hold_duration_ms: 18,
    });
    let bonus_skill_block = program.create_block(StatementKind::KeyTap {
        key_code: KeyCode::Digit2,
        hold_duration_ms: 18,
    });
    program.append_root_block(StatementKind::IfThen {
        condition: ConditionExpr::RandomChance {
            chance_percent: 25.0,
        },
        then_blocks: vec![bonus_skill_block],
    });
    program.append_root_block(StatementKind::WaitRandomUniform {
        min_delay_ms: 120,
        max_delay_ms: 180,
    });
    program
}

fn build_humanized_left_click_tile() -> Vec<StatementBlock> {
    vec![
        StatementBlock {
            id: BlockId(1),
            kind: StatementKind::WaitRandomGaussian {
                base_delay_ms: 45,
                min_offset_ms: 10.0,
                max_offset_ms: 20.0,
                mean_offset_ms: 15.0,
                std_dev_ms: 2.5,
            },
        },
        StatementBlock {
            id: BlockId(2),
            kind: StatementKind::MouseClick {
                mouse_button: MouseButton::Left,
                hold_duration_ms: 12,
            },
        },
    ]
}

fn build_quick_double_click_tile() -> Vec<StatementBlock> {
    vec![
        StatementBlock {
            id: BlockId(1),
            kind: StatementKind::MouseClick {
                mouse_button: MouseButton::Left,
                hold_duration_ms: 12,
            },
        },
        StatementBlock {
            id: BlockId(2),
            kind: StatementKind::WaitRandomUniform {
                min_delay_ms: 55,
                max_delay_ms: 90,
            },
        },
        StatementBlock {
            id: BlockId(3),
            kind: StatementKind::MouseClick {
                mouse_button: MouseButton::Left,
                hold_duration_ms: 12,
            },
        },
    ]
}

fn build_drag_safe_lmb_hold_tile() -> Vec<StatementBlock> {
    vec![StatementBlock {
        id: BlockId(1),
        kind: StatementKind::MouseHoldWhilePressed {
            button: MouseButton::Left,
            watch_input: InputTrigger::Mouse(MouseButton::Left),
        },
    }]
}

fn build_chat_line_macro_tile() -> Vec<StatementBlock> {
    vec![
        StatementBlock {
            id: BlockId(1),
            kind: StatementKind::KeyTap {
                key_code: KeyCode::Enter,
                hold_duration_ms: 15,
            },
        },
        StatementBlock {
            id: BlockId(2),
            kind: StatementKind::WaitFixed { delay_ms: 70 },
        },
        StatementBlock {
            id: BlockId(3),
            kind: StatementKind::TypeText {
                text: "gg".to_string(),
                keystroke_delay_ms: 22,
                jitter_ms: 8,
            },
        },
        StatementBlock {
            id: BlockId(4),
            kind: StatementKind::KeyTap {
                key_code: KeyCode::Enter,
                hold_duration_ms: 15,
            },
        },
    ]
}

fn build_humanized_pause_tile() -> Vec<StatementBlock> {
    vec![StatementBlock {
        id: BlockId(1),
        kind: StatementKind::WaitRandomGaussian {
            base_delay_ms: 80,
            min_offset_ms: 20.0,
            max_offset_ms: 60.0,
            mean_offset_ms: 40.0,
            std_dev_ms: 8.0,
        },
    }]
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::models::{
        validate_custom_block_definition, validate_script_for_persistence_and_execution,
    };

    #[test]
    fn all_visual_script_blueprints_validate_cleanly_with_kill_switch() {
        let blueprints = all_visual_script_blueprints();
        assert_eq!(blueprints.len(), 8);

        let mut seen_ids = HashSet::new();
        for blueprint in blueprints {
            assert!(
                seen_ids.insert(blueprint.id),
                "duplicate blueprint id '{}'",
                blueprint.id
            );
            let script = blueprint.instantiate_script("", TargetScope::Global, Some(KeyCode::F8));
            assert_eq!(script.name, blueprint.name);
            assert!(
                !script.rust_source.trim().is_empty(),
                "blueprint '{}' produced empty rust_source",
                blueprint.id
            );
            assert!(
                validate_script_for_persistence_and_execution(&script).is_ok(),
                "blueprint '{}' failed validation: {:?}",
                blueprint.id,
                validate_script_for_persistence_and_execution(&script).err()
            );
            assert!(!blueprint.category.display_label().is_empty());
        }
        assert_eq!(BlueprintCategory::all().len(), 4);
    }

    #[test]
    fn all_starter_custom_tiles_validate_cleanly() {
        let starter_tiles = all_starter_custom_tiles();
        assert_eq!(starter_tiles.len(), 5);

        let mut seen_ids = HashSet::new();
        for starter_tile in starter_tiles {
            assert!(
                seen_ids.insert(starter_tile.id),
                "duplicate starter tile id '{}'",
                starter_tile.id
            );
            let definition = starter_tile.instantiate_definition();
            assert_eq!(definition.name, starter_tile.name);
            assert!(
                validate_custom_block_definition(&definition, &[]).is_ok(),
                "starter tile '{}' failed validation: {:?}",
                starter_tile.id,
                validate_custom_block_definition(&definition, &[]).err()
            );
        }
    }

    #[test]
    fn rust_code_snippets_catalog_contains_five_full_scripts_and_three_fragments() {
        let snippets = all_rust_code_snippets();
        assert_eq!(snippets.len(), 8);

        let full_count = snippets.iter().filter(|item| item.is_full_script).count();
        let fragment_count = snippets.iter().filter(|item| !item.is_full_script).count();
        assert_eq!(full_count, 5);
        assert_eq!(fragment_count, 3);

        let mut seen_ids = HashSet::new();
        for snippet in snippets {
            assert!(seen_ids.insert(snippet.id));
            assert!(!snippet.source_code.trim().is_empty());
            assert!(!snippet.source_code.contains(".unwrap()"));
            assert!(!snippet.source_code.contains(".expect("));
        }
    }
}
