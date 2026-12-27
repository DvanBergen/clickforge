use clickforge_sdk::{InputTrigger, KeyCode, MouseButton};

use crate::models::{
    BlockCategory, CustomBlockColor, ScriptDocument, ScriptMode, StatementKind, TargetScope,
    all_starter_custom_tiles, all_visual_script_blueprints,
};
use crate::ui::active_dashboard::recipe_builder::{
    MAX_RECIPE_PILLS, RecipeLoopBehavior, RecipePill, build_script_recipe,
};
use crate::ui::glyphs::GlyphKind;

fn load_blueprint(blueprint_id: &str) -> Result<ScriptDocument, String> {
    let found_blueprint = all_visual_script_blueprints()
        .iter()
        .find(|candidate| candidate.id == blueprint_id);
    let Some(blueprint) = found_blueprint else {
        return Err(format!("missing blueprint '{blueprint_id}'"));
    };
    Ok(blueprint.instantiate_script("", TargetScope::Global, Some(KeyCode::F8)))
}

fn assert_pill(
    pill: &RecipePill,
    expected_category: BlockCategory,
    expected_glyph: GlyphKind,
    expected_label: &str,
) {
    assert_eq!(pill.category, expected_category);
    assert_eq!(pill.glyph, expected_glyph);
    assert_eq!(pill.label, expected_label);
}

#[test]
fn building_upgrade_chord_blueprint_produces_expected_compact_flow() -> Result<(), String> {
    let script = load_blueprint("building-upgrade-chord")?;
    let summary = build_script_recipe(&script, &[]);
    assert_eq!(summary.overflow_count, 0);
    assert_eq!(summary.loop_behavior, RecipeLoopBehavior::RepeatsWhileHeld);
    assert_eq!(summary.pills.len(), 3);
    assert_pill(
        &summary.pills[0],
        BlockCategory::Trigger,
        GlyphKind::TriggerBolt,
        "Hold LMB + Shift",
    );
    assert_pill(
        &summary.pills[1],
        BlockCategory::Timing,
        GlyphKind::GaussianWave,
        "45 + G(10..20) ms",
    );
    assert_pill(
        &summary.pills[2],
        BlockCategory::Action,
        GlyphKind::MouseClick,
        "Click LMB",
    );
    assert_eq!(
        summary.plain_text_flow,
        "Hold LMB + Shift -> 45 + G(10..20) ms -> Click LMB"
    );
    Ok(())
}

#[test]
fn drag_safe_click_switch_blueprint_summarizes_branch_structure() -> Result<(), String> {
    let script = load_blueprint("drag-safe-click-switch")?;
    let summary = build_script_recipe(&script, &[]);
    assert_eq!(summary.overflow_count, 0);
    assert_eq!(summary.pills.len(), 2);
    assert_pill(
        &summary.pills[0],
        BlockCategory::Trigger,
        GlyphKind::TriggerBolt,
        "Hold LMB",
    );
    assert_pill(
        &summary.pills[1],
        BlockCategory::Control,
        GlyphKind::BranchFork,
        "If Shift (1/2)",
    );
    assert!(summary.pills[1].detail_tooltip.contains("Hold LMB"));
    assert!(summary.pills[1].detail_tooltip.contains("Click LMB"));
    Ok(())
}

#[test]
fn custom_tile_resolves_color_expansion_and_missing_fallback() -> Result<(), String> {
    let found_starter = all_starter_custom_tiles()
        .iter()
        .find(|tile| tile.id == "starter-humanized-left-click");
    let Some(starter_spec) = found_starter else {
        return Err("missing starter-humanized-left-click".to_string());
    };
    let custom_tile = starter_spec.instantiate_definition();
    let mut script = ScriptDocument::new_blank(
        "Custom Clicker",
        TargetScope::Global,
        ScriptMode::VisualBlocks,
    );
    script
        .visual_program
        .append_root_block(StatementKind::RunCustomBlock {
            custom_block_id: custom_tile.id.clone(),
            cached_name: "Stale Name".to_string(),
        });
    script
        .visual_program
        .append_root_block(StatementKind::RunCustomBlock {
            custom_block_id: "missing-tile-id".to_string(),
            cached_name: "Deleted Macro".to_string(),
        });

    let summary = build_script_recipe(&script, &[custom_tile]);
    assert_eq!(summary.pills.len(), 3);
    assert_pill(
        &summary.pills[1],
        BlockCategory::Custom,
        GlyphKind::SparkTile,
        "Humanized Left Click",
    );
    assert_eq!(summary.pills[1].custom_color, Some(CustomBlockColor::Coral));
    assert!(
        summary.pills[1]
            .detail_tooltip
            .contains("45 + G(10..20) ms")
    );
    assert_pill(
        &summary.pills[2],
        BlockCategory::Custom,
        GlyphKind::WarningTriangle,
        "Missing: Deleted Macro",
    );
    assert_eq!(summary.pills[2].custom_color, None);
    Ok(())
}

#[test]
fn empty_script_and_overflow_cap_enforce_bounds() {
    let blank_script =
        ScriptDocument::new_blank("Blank", TargetScope::Global, ScriptMode::VisualBlocks);
    let blank_summary = build_script_recipe(&blank_script, &[]);
    assert_eq!(blank_summary.overflow_count, 0);
    assert_eq!(blank_summary.pills.len(), 2);
    assert_pill(
        &blank_summary.pills[1],
        BlockCategory::Control,
        GlyphKind::WarningTriangle,
        "Empty Stack",
    );

    let mut crowded_script =
        ScriptDocument::new_blank("Crowded", TargetScope::Global, ScriptMode::VisualBlocks);
    for step_index in 0..7_u64 {
        crowded_script
            .visual_program
            .append_root_block(StatementKind::WaitFixed {
                delay_ms: 25 + step_index,
            });
    }
    let crowded_summary = build_script_recipe(&crowded_script, &[]);
    assert_eq!(crowded_summary.pills.len(), MAX_RECIPE_PILLS);
    assert_eq!(crowded_summary.overflow_count, 3);
    assert!(crowded_summary.plain_text_flow.ends_with("-> +3 more"));
}

#[test]
fn advanced_rust_script_emits_sdk_and_native_pills() {
    let mut rust_script =
        ScriptDocument::new_blank("Rust Macro", TargetScope::Global, ScriptMode::AdvancedRust);
    let summary = build_script_recipe(&rust_script, &[]);
    assert_eq!(summary.overflow_count, 0);
    assert_eq!(summary.loop_behavior, RecipeLoopBehavior::RustScript);
    assert_eq!(summary.pills.len(), 3);
    assert_pill(
        &summary.pills[0],
        BlockCategory::Action,
        GlyphKind::CodeBrackets,
        "Rust SDK",
    );
    assert_pill(
        &summary.pills[1],
        BlockCategory::Custom,
        GlyphKind::SparkTile,
        "Native Script",
    );
    assert!(summary.pills[2].label.ends_with(" lines"));
    assert!(
        summary
            .plain_text_flow
            .starts_with("Rust SDK -> Native Script -> ")
    );

    rust_script.rust_source.clear();
    let empty_summary = build_script_recipe(&rust_script, &[]);
    assert_pill(
        &empty_summary.pills[2],
        BlockCategory::Control,
        GlyphKind::WarningTriangle,
        "Empty Source",
    );
}

#[test]
fn all_curated_visual_blueprints_render_bounded_non_empty_recipes() {
    for blueprint in all_visual_script_blueprints() {
        let script = blueprint.instantiate_script("", TargetScope::Global, Some(KeyCode::F8));
        let summary = build_script_recipe(&script, &[]);
        assert!(
            !summary.pills.is_empty() && summary.pills.len() <= MAX_RECIPE_PILLS,
            "blueprint '{}' emitted out-of-bounds pill count {}",
            blueprint.id,
            summary.pills.len()
        );
        assert!(
            !summary.plain_text_flow.is_empty(),
            "blueprint '{}' produced empty plain_text_flow",
            blueprint.id
        );
    }
}

#[test]
fn position_and_recording_statements_build_expected_recipe_pills() {
    let mut script =
        ScriptDocument::new_blank("Pos & Rec", TargetScope::Global, ScriptMode::VisualBlocks);
    script
        .visual_program
        .append_root_block(StatementKind::MouseMoveTo {
            x_px: 100,
            y_px: 200,
        });
    script
        .visual_program
        .append_root_block(StatementKind::MouseClickAt {
            mouse_button: MouseButton::Left,
            x_px: 300,
            y_px: 400,
            hold_duration_ms: 12,
        });
    script
        .visual_program
        .append_root_block(StatementKind::HoldInputAndClickAt {
            hold_input: InputTrigger::Key(KeyCode::LeftShift),
            mouse_button: MouseButton::Right,
            x_px: 500,
            y_px: 600,
            hold_duration_ms: 15,
        });
    script
        .visual_program
        .append_root_block(StatementKind::PlayRecording {
            recording_id: "rec-1".to_string(),
            cached_name: "Craft Loop".to_string(),
            speed_multiplier: 1.0,
            event_count: 14,
            duration_ms: 850,
        });

    let summary = build_script_recipe(&script, &[]);
    assert_eq!(summary.pills.len(), MAX_RECIPE_PILLS);
    assert_pill(
        &summary.pills[1],
        BlockCategory::Action,
        GlyphKind::TargetCrosshair,
        "Move (100,200)",
    );
    assert_pill(
        &summary.pills[2],
        BlockCategory::Action,
        GlyphKind::MouseClick,
        "Click LMB (300,400)",
    );
    assert_pill(
        &summary.pills[3],
        BlockCategory::Action,
        GlyphKind::MouseHold,
        "Hold+RMB (500,600)",
    );
    assert_pill(
        &summary.pills[4],
        BlockCategory::Action,
        GlyphKind::PlayTriangle,
        "Rec: Craft Loop",
    );
}
