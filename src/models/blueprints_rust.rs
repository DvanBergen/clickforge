/// Curated Advanced Rust script blueprint or insertable body snippet for the code editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RustCodeSnippet {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub summary: &'static str,
    pub is_full_script: bool,
    pub source_code: &'static str,
}

const RUST_CODE_SNIPPETS: [RustCodeSnippet; 8] = [
    RustCodeSnippet {
        id: "rust-chord-rapid-clicker",
        name: "Chord Rapid Clicker (Shift + LMB)",
        category: "Full Blueprints",
        summary: "Fires humanized Left Mouse clicks only while both Left Mouse and Left Shift are held.",
        is_full_script: true,
        source_code: r#"use clickforge_sdk::{GaussianRangeMs, KeyCode, MouseButton, ScriptContext, ScriptResult};

pub fn run_script(script_context: &mut ScriptContext) -> ScriptResult<()> {
    let jitter_range_ms = GaussianRangeMs::new(10.0, 20.0, 15.0, 2.5)?;
    while !script_context.should_stop() {
        let is_left_held = script_context.is_mouse_pressed(MouseButton::Left)?;
        let is_shift_held = script_context.is_key_pressed(KeyCode::LeftShift)?;
        if is_left_held && is_shift_held {
            script_context.wait_base_plus_gaussian_ms(45, jitter_range_ms)?;
            script_context.mouse_click(MouseButton::Left, 12)?;
        } else {
            script_context.wait_fixed_ms(4)?;
        }
    }
    Ok(())
}"#,
    },
    RustCodeSnippet {
        id: "rust-drag-safe-hold-switch",
        name: "Drag-Safe Hold / Click Switch",
        category: "Full Blueprints",
        summary: "Holds Left Mouse continuously while Left Shift is pressed for dragging; otherwise rapid-clicks.",
        is_full_script: true,
        source_code: r#"use clickforge_sdk::{GaussianRangeMs, KeyCode, MouseButton, ScriptContext, ScriptResult};

pub fn run_script(script_context: &mut ScriptContext) -> ScriptResult<()> {
    let jitter_range_ms = GaussianRangeMs::new(10.0, 20.0, 15.0, 2.5)?;
    while !script_context.should_stop() {
        if !script_context.is_mouse_pressed(MouseButton::Left)? {
            script_context.wait_fixed_ms(4)?;
            continue;
        }
        if script_context.is_key_pressed(KeyCode::LeftShift)? {
            script_context.mouse_down(MouseButton::Left)?;
            while !script_context.should_stop()
                && script_context.is_mouse_pressed(MouseButton::Left)?
            {
                script_context.wait_fixed_ms(2)?;
            }
            script_context.mouse_up(MouseButton::Left)?;
        } else {
            script_context.wait_base_plus_gaussian_ms(45, jitter_range_ms)?;
            script_context.mouse_click(MouseButton::Left, 12)?;
        }
    }
    Ok(())
}"#,
    },
    RustCodeSnippet {
        id: "rust-f7-toggle-autoclicker",
        name: "F7 Toggle Auto-Clicker",
        category: "Full Blueprints",
        summary: "Press F7 once to toggle humanized Left Mouse clicking on or off without holding the key.",
        is_full_script: true,
        source_code: r#"use clickforge_sdk::{GaussianRangeMs, KeyCode, MouseButton, ScriptContext, ScriptResult};

pub fn run_script(script_context: &mut ScriptContext) -> ScriptResult<()> {
    let jitter_range_ms = GaussianRangeMs::new(10.0, 25.0, 17.5, 3.0)?;
    let mut is_toggle_active = false;
    let mut was_toggle_pressed = script_context.is_key_pressed(KeyCode::F7)?;

    while !script_context.should_stop() {
        let is_toggle_pressed = script_context.is_key_pressed(KeyCode::F7)?;
        if is_toggle_pressed && !was_toggle_pressed {
            is_toggle_active = !is_toggle_active;
            let state_label = if is_toggle_active { "ON" } else { "OFF" };
            script_context.log_info(format!("F7 auto-clicker toggled {state_label}"))?;
        }
        was_toggle_pressed = is_toggle_pressed;

        if is_toggle_active {
            script_context.wait_base_plus_gaussian_ms(50, jitter_range_ms)?;
            script_context.mouse_click(MouseButton::Left, 12)?;
        } else {
            script_context.wait_fixed_ms(4)?;
        }
    }
    Ok(())
}"#,
    },
    RustCodeSnippet {
        id: "rust-cooldown-skill-rotation",
        name: "Cooldown-Timed Skill Rotation",
        category: "Full Blueprints",
        summary: "Tracks independent skill cooldowns with Instant while Mouse Side is held.",
        is_full_script: true,
        source_code: r#"use std::time::{Duration, Instant};

use clickforge_sdk::{GaussianRangeMs, KeyCode, MouseButton, ScriptContext, ScriptResult};

pub fn run_script(script_context: &mut ScriptContext) -> ScriptResult<()> {
    const PRIMARY_COOLDOWN_MS: u64 = 1_200;
    const BUFF_COOLDOWN_MS: u64 = 8_000;

    let cast_jitter_ms = GaussianRangeMs::new(15.0, 45.0, 30.0, 6.0)?;
    let mut last_primary_cast_at: Option<Instant> = None;
    let mut last_buff_cast_at: Option<Instant> = None;

    while !script_context.should_stop() {
        if !script_context.is_mouse_pressed(MouseButton::Side)? {
            script_context.wait_fixed_ms(4)?;
            continue;
        }

        let now = Instant::now();
        let is_buff_ready = last_buff_cast_at.is_none_or(|previous| {
            now.duration_since(previous) >= Duration::from_millis(BUFF_COOLDOWN_MS)
        });
        if is_buff_ready {
            script_context.key_tap(KeyCode::Digit2, 18)?;
            last_buff_cast_at = Some(Instant::now());
            script_context.wait_gaussian_ms(cast_jitter_ms)?;
        }

        let is_primary_ready = last_primary_cast_at.is_none_or(|previous| {
            now.duration_since(previous) >= Duration::from_millis(PRIMARY_COOLDOWN_MS)
        });
        if is_primary_ready {
            script_context.key_tap(KeyCode::Digit1, 18)?;
            last_primary_cast_at = Some(Instant::now());
            script_context.wait_gaussian_ms(cast_jitter_ms)?;
        } else {
            script_context.wait_fixed_ms(10)?;
        }
    }
    Ok(())
}"#,
    },
    RustCodeSnippet {
        id: "rust-humanized-chat-macro",
        name: "Humanized Chat Macro",
        category: "Full Blueprints",
        summary: "Press F9 once to open chat, type a jittered message, and send with Enter.",
        is_full_script: true,
        source_code: r#"use clickforge_sdk::{KeyCode, ScriptContext, ScriptResult};

pub fn run_script(script_context: &mut ScriptContext) -> ScriptResult<()> {
    let mut was_trigger_pressed = script_context.is_key_pressed(KeyCode::F9)?;
    while !script_context.should_stop() {
        let is_trigger_pressed = script_context.is_key_pressed(KeyCode::F9)?;
        if is_trigger_pressed && !was_trigger_pressed {
            was_trigger_pressed = true;
            script_context.key_tap(KeyCode::Enter, 15)?;
            script_context.wait_fixed_ms(80)?;
            script_context.type_text("gg wp", 22, 8)?;
            script_context.key_tap(KeyCode::Enter, 15)?;
        } else {
            was_trigger_pressed = is_trigger_pressed;
            script_context.wait_fixed_ms(4)?;
        }
    }
    Ok(())
}"#,
    },
    RustCodeSnippet {
        id: "snippet-gaussian-delay-click",
        name: "Gaussian Delay + Left Click",
        category: "Gaussian Timing",
        summary: "Waits 45 ms plus a 10..20 ms Gaussian offset before clicking Left Mouse.",
        is_full_script: false,
        source_code: r#"let jitter_range_ms = GaussianRangeMs::new(10.0, 20.0, 15.0, 2.5)?;
script_context.wait_base_plus_gaussian_ms(45, jitter_range_ms)?;
script_context.mouse_click(MouseButton::Left, 12)?;"#,
    },
    RustCodeSnippet {
        id: "snippet-hold-mouse-until-release",
        name: "Hold Mouse Until Physical Release",
        category: "Mouse & Keyboard",
        summary: "Holds virtual Left Mouse down while physical Left Mouse stays pressed, then releases cleanly.",
        is_full_script: false,
        source_code: r#"if script_context.is_mouse_pressed(MouseButton::Left)? {
    script_context.mouse_down(MouseButton::Left)?;
    while !script_context.should_stop() && script_context.is_mouse_pressed(MouseButton::Left)? {
        script_context.wait_fixed_ms(2)?;
    }
    script_context.mouse_up(MouseButton::Left)?;
}"#,
    },
    RustCodeSnippet {
        id: "snippet-burst-clicks-with-log",
        name: "Burst N-Clicks Loop with Log",
        category: "Loops & Triggers",
        summary: "Fires a 5-click burst with telemetry logging and uniform 35..55 ms spacing.",
        is_full_script: false,
        source_code: r#"const BURST_CLICK_COUNT: u32 = 5;
for burst_index in 0..BURST_CLICK_COUNT {
    if script_context.should_stop() {
        break;
    }
    script_context.mouse_click(MouseButton::Left, 12)?;
    script_context.log_info(format!(
        "Burst click {}/{BURST_CLICK_COUNT}",
        burst_index + 1
    ))?;
    script_context.wait_uniform_ms(35, 55)?;
}"#,
    },
];

/// Returns all curated Advanced Rust full blueprints and insertable body fragments.
pub fn all_rust_code_snippets() -> &'static [RustCodeSnippet] {
    &RUST_CODE_SNIPPETS
}
