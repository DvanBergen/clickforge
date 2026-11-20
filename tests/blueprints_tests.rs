use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use clickforge::engine::rust_script_runner::compile_rust_script;
use clickforge::engine::{
    generate_rust_source_from_script, generate_rust_source_with_custom_blocks,
};
use clickforge::models::{
    BlockId, CustomBlockColor, CustomBlockDefinition, ScriptDocument, ScriptMode, StatementBlock,
    StatementKind, TargetScope, ValidationIssueCode, all_rust_code_snippets,
    all_starter_custom_tiles, all_visual_script_blueprints, inspect_script_validation,
    validate_custom_block_definition, validate_script_for_persistence_and_execution,
    validate_script_with_custom_blocks,
};
use clickforge_sdk::KeyCode;

const EXPECTED_VISUAL_BLUEPRINT_COUNT: usize = 8;
const EXPECTED_STARTER_TILE_COUNT: usize = 5;
const EXPECTED_RUST_FULL_BLUEPRINT_COUNT: usize = 5;
const EXPECTED_RUST_FRAGMENT_COUNT: usize = 3;
const COOLDOWN_ROTATION_SNIPPET_ID: &str = "rust-cooldown-skill-rotation";
const DRAG_SAFE_BLUEPRINT_ID: &str = "drag-safe-click-switch";
const STARTER_HUMANIZED_CLICK_ID: &str = "starter-humanized-left-click";
const STARTER_DRAG_HOLD_ID: &str = "starter-drag-safe-lmb-hold";

struct EphemeralCacheGuard {
    cache_directory: PathBuf,
}

impl EphemeralCacheGuard {
    fn create(test_label: &str) -> Result<Self, String> {
        let timestamp_ms = ScriptDocument::current_unix_timestamp_ms();
        let random_suffix: u32 = rand::random();
        let process_id = std::process::id();
        let cache_directory = std::env::temp_dir().join(format!(
            "clickforge-blueprints-it-{test_label}-{process_id}-{timestamp_ms}-{random_suffix:08x}"
        ));
        fs::create_dir_all(&cache_directory)
            .map_err(|io_error| format!("failed creating temp cache dir: {io_error}"))?;
        Ok(Self { cache_directory })
    }
}

impl Drop for EphemeralCacheGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.cache_directory);
    }
}

#[test]
fn all_visual_blueprints_validate_with_kill_switch_and_export_clean_rust() {
    let blueprints = all_visual_script_blueprints();
    assert_eq!(blueprints.len(), EXPECTED_VISUAL_BLUEPRINT_COUNT);

    let mut seen_blueprint_ids = HashSet::new();
    for blueprint in blueprints {
        assert!(
            seen_blueprint_ids.insert(blueprint.id),
            "duplicate visual blueprint id '{}'",
            blueprint.id
        );

        let unprotected_script = blueprint.instantiate_script("", TargetScope::Global, None);
        assert!(
            !unprotected_script.visual_program.statements.is_empty(),
            "blueprint '{}' produced an empty visual program",
            blueprint.id
        );
        let unprotected_report = inspect_script_validation(&unprotected_script);
        assert!(
            !unprotected_report.is_valid(),
            "blueprint '{}' must fail validation when Kill-Switch is unbound",
            blueprint.id
        );
        assert!(
            unprotected_report
                .issues
                .iter()
                .any(|issue| issue.code == ValidationIssueCode::MissingKillSwitchKey),
            "blueprint '{}' missing expected MissingKillSwitchKey issue",
            blueprint.id
        );

        let protected_script =
            blueprint.instantiate_script("", TargetScope::Global, Some(KeyCode::F8));
        assert!(
            validate_script_for_persistence_and_execution(&protected_script).is_ok(),
            "blueprint '{}' failed validation with F8 Kill-Switch: {:?}",
            blueprint.id,
            validate_script_for_persistence_and_execution(&protected_script).err()
        );

        let exported_rust = generate_rust_source_from_script(&protected_script);
        assert!(
            exported_rust.contains(
                "pub fn run_script(script_context: &mut ScriptContext) -> ScriptResult<()>"
            ),
            "blueprint '{}' exported Rust missing run_script entrypoint",
            blueprint.id
        );
        assert!(
            !exported_rust.contains(".unwrap()") && !exported_rust.contains(".expect("),
            "blueprint '{}' exported Rust must not contain unwrap/expect",
            blueprint.id
        );
    }
}

#[test]
fn all_starter_custom_tiles_validate_cleanly_alone_and_together() {
    let starter_tiles = all_starter_custom_tiles();
    assert_eq!(starter_tiles.len(), EXPECTED_STARTER_TILE_COUNT);

    let mut seen_tile_ids = HashSet::new();
    let mut instantiated_library = Vec::with_capacity(starter_tiles.len());

    for starter_tile in starter_tiles {
        assert!(
            seen_tile_ids.insert(starter_tile.id),
            "duplicate starter tile id '{}'",
            starter_tile.id
        );
        let definition = starter_tile.instantiate_definition();
        assert!(
            !definition.statements.is_empty(),
            "starter tile '{}' produced zero steps",
            starter_tile.id
        );
        assert!(
            validate_custom_block_definition(&definition, &[]).is_ok(),
            "starter tile '{}' failed standalone validation: {:?}",
            starter_tile.id,
            validate_custom_block_definition(&definition, &[]).err()
        );
        instantiated_library.push(definition);
    }

    for definition in &instantiated_library {
        assert!(
            validate_custom_block_definition(definition, &instantiated_library).is_ok(),
            "starter tile '{}' failed validation inside combined library",
            definition.name
        );
    }
}

#[test]
fn cooldown_skill_rotation_blueprint_compiles_with_real_cargo() -> Result<(), String> {
    let snippets = all_rust_code_snippets();
    let full_count = snippets.iter().filter(|item| item.is_full_script).count();
    let fragment_count = snippets.iter().filter(|item| !item.is_full_script).count();
    assert_eq!(full_count, EXPECTED_RUST_FULL_BLUEPRINT_COUNT);
    assert_eq!(fragment_count, EXPECTED_RUST_FRAGMENT_COUNT);

    let rotation_blueprint = snippets
        .iter()
        .find(|item| item.id == COOLDOWN_ROTATION_SNIPPET_ID)
        .ok_or_else(|| format!("missing Rust blueprint '{COOLDOWN_ROTATION_SNIPPET_ID}'"))?;
    assert!(rotation_blueprint.is_full_script);
    assert!(rotation_blueprint.source_code.contains("Instant"));
    assert!(rotation_blueprint.source_code.contains("clickforge_sdk"));

    let cache_guard = EphemeralCacheGuard::create("cooldown-rotation")?;
    let mut script = ScriptDocument::new_blank(
        rotation_blueprint.name,
        TargetScope::Global,
        ScriptMode::AdvancedRust,
    );
    script.rust_source = rotation_blueprint.source_code.to_string();

    let blocked_compile = compile_rust_script(&script, &cache_guard.cache_directory);
    assert!(
        !blocked_compile.is_success,
        "Rust blueprint compilation must remain blocked without a Kill-Switch"
    );

    script.kill_switch_key = Some(KeyCode::F8);
    let compile_snapshot = compile_rust_script(&script, &cache_guard.cache_directory);
    assert!(
        compile_snapshot.is_success,
        "expected Cooldown-Timed Skill Rotation blueprint to compile cleanly, got: {:?}",
        compile_snapshot.diagnostics
    );
    let binary_path_text = compile_snapshot.binary_path.ok_or_else(|| {
        "missing compiled binary path for Cooldown-Timed Skill Rotation".to_string()
    })?;
    assert!(
        PathBuf::from(binary_path_text).is_file(),
        "compiled Cooldown-Timed Skill Rotation binary was not created on disk"
    );
    Ok(())
}

#[test]
fn exported_visual_blueprint_with_starter_custom_tiles_compiles_with_real_cargo()
-> Result<(), String> {
    let cache_guard = EphemeralCacheGuard::create("visual-blueprint-tiles")?;

    let blueprint = all_visual_script_blueprints()
        .iter()
        .find(|item| item.id == DRAG_SAFE_BLUEPRINT_ID)
        .ok_or_else(|| format!("missing visual blueprint '{DRAG_SAFE_BLUEPRINT_ID}'"))?;
    let click_spec = all_starter_custom_tiles()
        .iter()
        .find(|item| item.id == STARTER_HUMANIZED_CLICK_ID)
        .ok_or_else(|| format!("missing starter tile '{STARTER_HUMANIZED_CLICK_ID}'"))?;
    let hold_spec = all_starter_custom_tiles()
        .iter()
        .find(|item| item.id == STARTER_DRAG_HOLD_ID)
        .ok_or_else(|| format!("missing starter tile '{STARTER_DRAG_HOLD_ID}'"))?;

    let click_tile = click_spec.instantiate_definition();
    let hold_tile = hold_spec.instantiate_definition();
    let break_guard_tile = CustomBlockDefinition::from_statements(
        "Abort Cycle Guard",
        "Demonstrates TileFlow propagation on BreakLoop",
        CustomBlockColor::Gold,
        vec![StatementBlock {
            id: BlockId(1),
            kind: StatementKind::BreakLoop,
        }],
    );

    let custom_library = vec![
        click_tile.clone(),
        hold_tile.clone(),
        break_guard_tile.clone(),
    ];

    let mut script = blueprint.instantiate_script(
        "Blueprint With Tiles",
        TargetScope::Global,
        Some(KeyCode::F8),
    );
    script
        .visual_program
        .append_root_block(StatementKind::RunCustomBlock {
            custom_block_id: click_tile.id.clone(),
            cached_name: click_tile.name.clone(),
        });
    script
        .visual_program
        .append_root_block(StatementKind::RunCustomBlock {
            custom_block_id: hold_tile.id.clone(),
            cached_name: hold_tile.name.clone(),
        });
    script
        .visual_program
        .append_root_block(StatementKind::RunCustomBlock {
            custom_block_id: break_guard_tile.id.clone(),
            cached_name: break_guard_tile.name.clone(),
        });

    validate_script_with_custom_blocks(&script, &custom_library).map_err(|validation_error| {
        format!("blueprint with custom tiles failed validation: {validation_error}")
    })?;

    let exported_rust = generate_rust_source_with_custom_blocks(&script, &custom_library);
    assert!(exported_rust.contains("enum TileFlow"));
    assert!(exported_rust.contains("fn run_custom_tile_humanized_left_click("));
    assert!(exported_rust.contains("fn run_custom_tile_drag_safe_lmb_hold("));
    assert!(exported_rust.contains("fn run_custom_tile_abort_cycle_guard("));
    assert!(!exported_rust.contains(".unwrap()") && !exported_rust.contains(".expect("));

    script.mode = ScriptMode::AdvancedRust;
    script.rust_source = exported_rust;

    let compile_snapshot = compile_rust_script(&script, &cache_guard.cache_directory);
    assert!(
        compile_snapshot.is_success,
        "expected exported visual blueprint with starter custom tiles to compile cleanly, got: {:?}",
        compile_snapshot.diagnostics
    );
    let binary_path_text = compile_snapshot.binary_path.ok_or_else(|| {
        "missing compiled binary path for visual blueprint with tiles".to_string()
    })?;
    assert!(
        PathBuf::from(binary_path_text).is_file(),
        "compiled visual blueprint binary was not created on disk"
    );
    Ok(())
}
