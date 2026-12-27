//! Pure data builder converting a `ScriptDocument` into a bounded sequence of recipe pills.
//!
//! Used by Active Dashboard script cards and sidebar hover tooltips to summarize a script's
//! trigger and top-level steps without opening the full block canvas.

use crate::models::{
    BlockCategory, CustomBlockColor, CustomBlockDefinition, ScriptDocument, ScriptMode,
    StatementBlock, StatementKind, TriggerBlock, lookup_custom_block,
};
use crate::ui::active_dashboard::recipe_formatters::{
    describe_gaussian_wait, format_compact_key, format_compact_trigger_chord, format_condition,
    format_duration, format_float, format_uniform_wait,
};
use crate::ui::glyphs::GlyphKind;
use crate::ui::theme::truncate_display_text;

/// Maximum number of pills emitted in a single script recipe strip (including the trigger pill).
pub const MAX_RECIPE_PILLS: usize = 5;

/// Maximum visible character length of any individual recipe pill label.
pub const MAX_RECIPE_LABEL_CHARS: usize = 24;

const MAX_TYPED_TEXT_PREVIEW_CHARS: usize = 10;
const MAX_CUSTOM_PREVIEW_STEPS: usize = 4;
const MAX_CUSTOM_PREVIEW_DEPTH: usize = 2;

/// Execution cadence summarized at the tail of a Visual Blocks or Rust script recipe strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecipeLoopBehavior {
    RepeatsWhileHeld,
    RepeatsWhileToggled,
    RunsOncePerPress,
    RepeatsWhileActive,
    RustScript,
}

impl RecipeLoopBehavior {
    /// Returns the concise human-readable cadence caption shown beside a recipe strip.
    pub fn display_label(self) -> &'static str {
        match self {
            Self::RepeatsWhileHeld => "repeats while held",
            Self::RepeatsWhileToggled => "repeats while toggled",
            Self::RunsOncePerPress => "runs once per press",
            Self::RepeatsWhileActive => "repeats while active",
            Self::RustScript => "compiled Rust SDK",
        }
    }
}

/// Single colored pill inside a script recipe strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipePill {
    pub category: BlockCategory,
    pub custom_color: Option<CustomBlockColor>,
    pub glyph: GlyphKind,
    pub label: String,
    pub detail_tooltip: String,
}

/// Bounded summary produced for a script's visual recipe strip and plain-text preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptRecipeSummary {
    pub pills: Vec<RecipePill>,
    pub overflow_count: usize,
    pub loop_behavior: RecipeLoopBehavior,
    pub plain_text_flow: String,
}

/// Extracts a bounded `ScriptRecipeSummary` from `script` and the loaded `custom_blocks` library.
pub fn build_script_recipe(
    script: &ScriptDocument,
    custom_blocks: &[CustomBlockDefinition],
) -> ScriptRecipeSummary {
    if script.mode == ScriptMode::AdvancedRust {
        return build_advanced_rust_recipe(script);
    }
    build_visual_blocks_recipe(script, custom_blocks)
}

fn new_pill(
    category: BlockCategory,
    glyph: GlyphKind,
    raw_label: &str,
    detail_tooltip: String,
) -> RecipePill {
    RecipePill {
        category,
        custom_color: None,
        glyph,
        label: truncate_display_text(raw_label, MAX_RECIPE_LABEL_CHARS),
        detail_tooltip,
    }
}

fn build_advanced_rust_recipe(script: &ScriptDocument) -> ScriptRecipeSummary {
    let total_lines = script.rust_source.lines().count();
    let active_lines = script
        .rust_source
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();

    let tail_pill = if active_lines == 0 {
        new_pill(
            BlockCategory::Control,
            GlyphKind::WarningTriangle,
            "Empty Source",
            "Rust source buffer has no executable code yet.".to_string(),
        )
    } else {
        new_pill(
            BlockCategory::Variable,
            GlyphKind::Sliders,
            &format!("{total_lines} lines"),
            format!("{active_lines} non-empty lines across {total_lines} total lines."),
        )
    };
    let pills = vec![
        new_pill(
            BlockCategory::Action,
            GlyphKind::CodeBrackets,
            "Rust SDK",
            "Isolated script compiled against clickforge_sdk.".to_string(),
        ),
        new_pill(
            BlockCategory::Custom,
            GlyphKind::SparkTile,
            "Native Script",
            format!("Native Rust entrypoint ({active_lines} active of {total_lines} lines)."),
        ),
        tail_pill,
    ];
    let plain_text_flow = format_plain_text_flow(&pills, 0);
    ScriptRecipeSummary {
        pills,
        overflow_count: 0,
        loop_behavior: RecipeLoopBehavior::RustScript,
        plain_text_flow,
    }
}

fn build_visual_blocks_recipe(
    script: &ScriptDocument,
    custom_blocks: &[CustomBlockDefinition],
) -> ScriptRecipeSummary {
    let (trigger_pill, loop_behavior) = build_trigger_summary(&script.visual_program.trigger);
    let mut pills = Vec::with_capacity(MAX_RECIPE_PILLS);
    pills.push(trigger_pill);

    let root_statements = &script.visual_program.statements;
    if root_statements.is_empty() {
        pills.push(new_pill(
            BlockCategory::Control,
            GlyphKind::WarningTriangle,
            "Empty Stack",
            "No statement blocks added yet. Open Editor to build this script.".to_string(),
        ));
        let plain_text_flow = format_plain_text_flow(&pills, 0);
        return ScriptRecipeSummary {
            pills,
            overflow_count: 0,
            loop_behavior,
            plain_text_flow,
        };
    }

    let max_steps = MAX_RECIPE_PILLS.saturating_sub(1);
    for statement in root_statements.iter().take(max_steps) {
        pills.push(build_statement_pill(statement, custom_blocks, 0));
    }
    let overflow_count = root_statements.len().saturating_sub(max_steps);
    let plain_text_flow = format_plain_text_flow(&pills, overflow_count);
    ScriptRecipeSummary {
        pills,
        overflow_count,
        loop_behavior,
        plain_text_flow,
    }
}

fn build_trigger_summary(trigger: &TriggerBlock) -> (RecipePill, RecipeLoopBehavior) {
    let chord = format_compact_trigger_chord(trigger);
    let (label, glyph, behavior) = match trigger {
        TriggerBlock::WhileInputHeld { .. } => (
            format!("Hold {chord}"),
            GlyphKind::TriggerBolt,
            RecipeLoopBehavior::RepeatsWhileHeld,
        ),
        TriggerBlock::OnInputToggle { .. } => (
            format!("Toggle {chord}"),
            GlyphKind::LoopArrows,
            RecipeLoopBehavior::RepeatsWhileToggled,
        ),
        TriggerBlock::OnInputPressed { .. } => (
            format!("Press {chord}"),
            GlyphKind::TriggerBolt,
            RecipeLoopBehavior::RunsOncePerPress,
        ),
        TriggerBlock::LoopWhileActive => (
            "Loop Active".to_string(),
            GlyphKind::LoopArrows,
            RecipeLoopBehavior::RepeatsWhileActive,
        ),
    };
    let pill = new_pill(
        BlockCategory::Trigger,
        glyph,
        &label,
        trigger.display_label(),
    );
    (pill, behavior)
}

fn build_statement_pill(
    statement: &StatementBlock,
    custom_blocks: &[CustomBlockDefinition],
    depth: usize,
) -> RecipePill {
    if let StatementKind::RunCustomBlock {
        custom_block_id,
        cached_name,
    } = &statement.kind
    {
        return build_custom_tile_pill(custom_block_id, cached_name, custom_blocks, depth);
    }
    let category = statement.kind.category();
    let (glyph, label, tooltip) = describe_statement(&statement.kind, custom_blocks, depth);
    new_pill(category, glyph, &label, tooltip)
}

fn describe_statement(
    kind: &StatementKind,
    custom_blocks: &[CustomBlockDefinition],
    depth: usize,
) -> (GlyphKind, String, String) {
    use GlyphKind as Glyph;
    use StatementKind as Kind;

    match kind {
        Kind::IfThen {
            condition,
            then_blocks,
        } => {
            let flow = summarize_slice(then_blocks, custom_blocks, depth);
            let label = format!(
                "If {} ({})",
                format_condition(condition, 0),
                then_blocks.len()
            );
            (
                Glyph::BranchFork,
                label,
                format!("If {} | Then: {flow}", condition.display_label()),
            )
        }
        Kind::IfThenElse {
            condition,
            then_blocks,
            else_blocks,
        } => {
            let then_flow = summarize_slice(then_blocks, custom_blocks, depth);
            let else_flow = summarize_slice(else_blocks, custom_blocks, depth);
            let label = format!(
                "If {} ({}/{})",
                format_condition(condition, 0),
                then_blocks.len(),
                else_blocks.len()
            );
            let tooltip = format!(
                "If {} | Then: {then_flow} | Else: {else_flow}",
                condition.display_label()
            );
            (Glyph::BranchFork, label, tooltip)
        }
        Kind::WhileCondition {
            condition,
            body_blocks,
        } => {
            let body_flow = summarize_slice(body_blocks, custom_blocks, depth);
            let label = format!(
                "While {} ({})",
                format_condition(condition, 0),
                body_blocks.len()
            );
            (
                Glyph::LoopArrows,
                label,
                format!("While {} | Body: {body_flow}", condition.display_label()),
            )
        }
        Kind::RepeatCount {
            repeat_count,
            body_blocks,
        } => {
            let body_flow = summarize_slice(body_blocks, custom_blocks, depth);
            let label = format!("Repeat {repeat_count}x ({})", body_blocks.len());
            (
                Glyph::LoopArrows,
                label,
                format!("Repeat {repeat_count} times: {body_flow}"),
            )
        }
        Kind::BreakLoop => (
            Glyph::StopSquare,
            "Break Loop".into(),
            "Exit the innermost loop.".into(),
        ),
        Kind::StopScript => (
            Glyph::StopSquare,
            "Stop Script".into(),
            "Halt this script pass.".into(),
        ),
        Kind::DoNothing => (
            Glyph::PauseBars,
            "Do Nothing".into(),
            "No-op branch block.".into(),
        ),
        Kind::MouseClick {
            mouse_button,
            hold_duration_ms,
        } => (
            Glyph::MouseClick,
            format!("Click {}", mouse_button.short_label()),
            format!(
                "Click {} ({hold_duration_ms} ms hold)",
                mouse_button.display_label()
            ),
        ),
        Kind::MouseDown { mouse_button } => (
            Glyph::MouseHold,
            format!("Down {}", mouse_button.short_label()),
            format!("Press and hold {} down", mouse_button.display_label()),
        ),
        Kind::MouseUp { mouse_button } => (
            Glyph::MouseClick,
            format!("Up {}", mouse_button.short_label()),
            format!("Release {}", mouse_button.display_label()),
        ),
        Kind::MouseHoldWhilePressed {
            button,
            watch_input,
        } => (
            Glyph::MouseHold,
            format!("Hold {}", button.short_label()),
            format!(
                "Hold {} while {} is pressed",
                button.display_label(),
                watch_input.display_label()
            ),
        ),
        Kind::MouseMoveRelative {
            delta_x_px,
            delta_y_px,
        } => (
            Glyph::TargetCrosshair,
            format!("Move {delta_x_px:+},{delta_y_px:+}"),
            format!("Move mouse relative ({delta_x_px:+} px, {delta_y_px:+} px)"),
        ),
        Kind::MouseMoveTo { x_px, y_px } => (
            Glyph::TargetCrosshair,
            format!("Move ({x_px},{y_px})"),
            format!("Move mouse to screen position ({x_px}, {y_px})"),
        ),
        Kind::MouseClickAt {
            mouse_button,
            x_px,
            y_px,
            hold_duration_ms,
        } => (
            Glyph::MouseClick,
            format!("Click {} ({x_px},{y_px})", mouse_button.short_label()),
            format!(
                "Click {} at ({x_px}, {y_px}) ({hold_duration_ms} ms hold)",
                mouse_button.display_label()
            ),
        ),
        Kind::HoldInputAndClickAt {
            hold_input,
            mouse_button,
            x_px,
            y_px,
            hold_duration_ms,
        } => (
            Glyph::MouseHold,
            format!("Hold+{} ({x_px},{y_px})", mouse_button.short_label()),
            format!(
                "Hold {} and click {} at ({x_px}, {y_px}) ({hold_duration_ms} ms hold)",
                hold_input.display_label(),
                mouse_button.display_label()
            ),
        ),
        Kind::PlayRecording {
            cached_name,
            speed_multiplier,
            event_count,
            duration_ms,
            ..
        } => {
            let clip_label = if cached_name.trim().is_empty() {
                "Recording"
            } else {
                cached_name.trim()
            };
            (
                Glyph::PlayTriangle,
                format!("Rec: {clip_label}"),
                format!(
                    "Play 1:1 recording '{clip_label}' ({event_count} events, {}, {:.2}x)",
                    format_duration(*duration_ms),
                    speed_multiplier
                ),
            )
        }
        Kind::MouseScroll { vertical_steps } => (
            Glyph::Sliders,
            format!("Scroll {vertical_steps:+}"),
            format!("Scroll wheel {vertical_steps:+} vertical steps"),
        ),
        Kind::KeyTap {
            key_code,
            hold_duration_ms,
        } => (
            Glyph::Keyboard,
            format!("Tap {}", format_compact_key(*key_code)),
            format!(
                "Tap key {} ({hold_duration_ms} ms hold)",
                key_code.display_label()
            ),
        ),
        Kind::KeyDown { key_code } => (
            Glyph::Keyboard,
            format!("Hold {}", format_compact_key(*key_code)),
            format!("Hold key {} down", key_code.display_label()),
        ),
        Kind::KeyUp { key_code } => (
            Glyph::Keyboard,
            format!("Up {}", format_compact_key(*key_code)),
            format!("Release key {}", key_code.display_label()),
        ),
        Kind::TypeText {
            text,
            keystroke_delay_ms,
            jitter_ms,
        } => {
            let preview = truncate_display_text(text, MAX_TYPED_TEXT_PREVIEW_CHARS);
            (
                Glyph::Keyboard,
                format!("Type \"{preview}\""),
                format!("Type \"{text}\" ({keystroke_delay_ms} ms +/- {jitter_ms} ms)"),
            )
        }
        Kind::WaitFixed { delay_ms } => (
            Glyph::Clock,
            format!("Wait {}", format_duration(*delay_ms)),
            format!("Wait fixed {delay_ms} ms"),
        ),
        Kind::WaitRandomUniform {
            min_delay_ms,
            max_delay_ms,
        } => (
            Glyph::Clock,
            format_uniform_wait(*min_delay_ms, *max_delay_ms),
            format!("Wait uniform random {min_delay_ms}..{max_delay_ms} ms"),
        ),
        Kind::WaitRandomGaussian {
            base_delay_ms,
            min_offset_ms,
            max_offset_ms,
            mean_offset_ms,
            std_dev_ms,
        } => describe_gaussian_wait(
            *base_delay_ms,
            *min_offset_ms,
            *max_offset_ms,
            *mean_offset_ms,
            *std_dev_ms,
        ),
        Kind::SetVariable {
            variable_name,
            value,
        } => {
            let formatted = format_float(*value);
            (
                Glyph::VariableTag,
                format!("{variable_name} = {formatted}"),
                format!("Set variable '{variable_name}' to {formatted}"),
            )
        }
        Kind::ChangeVariable {
            variable_name,
            delta_value,
        } => {
            let sign = if *delta_value >= 0.0 { "+" } else { "" };
            let formatted = format_float(*delta_value);
            (
                Glyph::VariableTag,
                format!("{variable_name} {sign}{formatted}"),
                format!("Adjust variable '{variable_name}' by {sign}{formatted}"),
            )
        }
        Kind::RunCustomBlock { cached_name, .. } => {
            (Glyph::SparkTile, cached_name.clone(), cached_name.clone())
        }
    }
}

fn build_custom_tile_pill(
    custom_block_id: &str,
    cached_name: &str,
    custom_blocks: &[CustomBlockDefinition],
    depth: usize,
) -> RecipePill {
    let Some(definition) = lookup_custom_block(custom_blocks, custom_block_id) else {
        let fallback = if cached_name.trim().is_empty() {
            "Custom Tile"
        } else {
            cached_name.trim()
        };
        let label = format!("Missing: {fallback}");
        let tooltip = format!("Missing custom tile '{fallback}' (id: {custom_block_id}).");
        return new_pill(
            BlockCategory::Custom,
            GlyphKind::WarningTriangle,
            &label,
            tooltip,
        );
    };
    let candidate = if definition.name.trim().is_empty() {
        cached_name.trim()
    } else {
        definition.name.trim()
    };
    let name = if candidate.is_empty() {
        "Custom Tile"
    } else {
        candidate
    };
    let step_count = definition.total_block_count();
    let detail_tooltip = if depth < MAX_CUSTOM_PREVIEW_DEPTH {
        let inner = summarize_slice(
            &definition.statements,
            custom_blocks,
            depth.saturating_add(1),
        );
        format!("Custom tile '{name}' ({step_count} steps): {inner}")
    } else {
        format!("Custom tile '{name}' ({step_count} steps)")
    };
    let mut pill = new_pill(
        BlockCategory::Custom,
        GlyphKind::SparkTile,
        name,
        detail_tooltip,
    );
    pill.custom_color = Some(definition.color);
    pill
}

fn summarize_slice(
    statements: &[StatementBlock],
    custom_blocks: &[CustomBlockDefinition],
    depth: usize,
) -> String {
    if statements.is_empty() {
        return "empty".to_string();
    }
    let mut labels: Vec<String> = statements
        .iter()
        .take(MAX_CUSTOM_PREVIEW_STEPS)
        .map(|statement| build_statement_pill(statement, custom_blocks, depth).label)
        .collect();
    let hidden_count = statements.len().saturating_sub(MAX_CUSTOM_PREVIEW_STEPS);
    if hidden_count > 0 {
        labels.push(format!("+{hidden_count} more"));
    }
    labels.join(" -> ")
}

fn format_plain_text_flow(pills: &[RecipePill], overflow_count: usize) -> String {
    let mut segments: Vec<String> = pills.iter().map(|pill| pill.label.clone()).collect();
    if overflow_count > 0 {
        segments.push(format!("+{overflow_count} more"));
    }
    segments.join(" -> ")
}
