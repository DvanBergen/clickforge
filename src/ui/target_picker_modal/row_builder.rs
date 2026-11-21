use egui::Color32;

use crate::models::{
    ActiveWindowSnapshot, GameTargetRule, RunningProcessEntry, TargetMatchMode,
    correlate_process_for_window,
};
use crate::ui::theme::{palette, truncate_display_text};

use super::{TargetPickerState, TargetPickerTab, WindowSelectionIdentity};

const MAX_TITLE_CHARS: usize = 54;
const MAX_WINDOW_SUBTITLE_CHARS: usize = 88;
const MAX_COMMAND_CHARS: usize = 84;
const SELF_APP_ID_LOWER: &str = "clickforge";

pub(super) const SELF_APP_TOOLTIP: &str = "Cannot attach a script to ClickForge itself.";

pub(super) type BadgePalette = (Color32, Color32, Color32);

pub(super) fn badge_accent_colors() -> BadgePalette {
    let theme_palette = palette();
    (
        theme_palette.accent_tint,
        theme_palette.accent_primary,
        theme_palette.accent_primary,
    )
}

pub(super) fn badge_running_colors() -> BadgePalette {
    let theme_palette = palette();
    (
        theme_palette.status_running_tint,
        theme_palette.status_running_ink,
        theme_palette.status_running_ink,
    )
}

pub(super) fn badge_muted_colors() -> BadgePalette {
    let theme_palette = palette();
    (
        theme_palette.surface_panel,
        theme_palette.text_muted,
        theme_palette.border_subtle,
    )
}

pub(super) enum PickerRowSource<'slice> {
    Window(&'slice ActiveWindowSnapshot),
    Process(&'slice RunningProcessEntry),
}

pub(super) struct PickerRowItem<'slice> {
    pub(super) title: String,
    pub(super) subtitle: String,
    pub(super) sort_key: (bool, bool, bool, String, u32),
    pub(super) badges: Vec<(String, BadgePalette)>,
    pub(super) is_self_app: bool,
    pub(super) hover_tooltip: Option<String>,
    pub(super) source: PickerRowSource<'slice>,
}

impl PickerRowItem<'_> {
    pub(super) fn is_selected(&self, state: &TargetPickerState) -> bool {
        if self.is_self_app {
            return false;
        }
        match self.source {
            PickerRowSource::Window(window) => {
                let identity = WindowSelectionIdentity::from_snapshot(window);
                state.selected_window_identity.as_ref() == Some(&identity)
            }
            PickerRowSource::Process(process) => state.selected_process_pid == Some(process.pid),
        }
    }

    pub(super) fn select_in(&self, state: &mut TargetPickerState) {
        if self.is_self_app {
            return;
        }
        match self.source {
            PickerRowSource::Window(window) => {
                state.selected_window_identity =
                    Some(WindowSelectionIdentity::from_snapshot(window));
            }
            PickerRowSource::Process(process) => state.selected_process_pid = Some(process.pid),
        }
    }

    pub(super) fn build_rule(
        &self,
        processes: &[RunningProcessEntry],
        mode: TargetMatchMode,
    ) -> GameTargetRule {
        match self.source {
            PickerRowSource::Window(window) => {
                GameTargetRule::from_window_and_processes(window, processes, mode)
            }
            PickerRowSource::Process(process) => GameTargetRule::from_process(process, mode),
        }
    }
}

/// Builds, filters, and sorts the visible rows for the currently active Target Picker tab.
pub(super) fn build_active_tab_rows<'slice>(
    picker_state: &TargetPickerState,
    open_windows: &'slice [ActiveWindowSnapshot],
    running_processes: &'slice [RunningProcessEntry],
) -> Vec<PickerRowItem<'slice>> {
    let query_lower = picker_state.search_query.trim().to_ascii_lowercase();
    let filter = (
        query_lower.as_str(),
        picker_state.is_games_only_enabled,
        std::process::id(),
    );
    let mut rows: Vec<PickerRowItem<'slice>> = match picker_state.active_tab {
        TargetPickerTab::WindowsAndGames => open_windows
            .iter()
            .filter_map(|window| build_window_item(window, running_processes, filter))
            .collect(),
        TargetPickerTab::Processes => running_processes
            .iter()
            .filter_map(|process| build_process_item(process, filter))
            .collect(),
    };
    rows.sort_by(|left, right| left.sort_key.cmp(&right.sort_key));
    rows
}

fn build_window_item<'slice>(
    window: &'slice ActiveWindowSnapshot,
    running_processes: &'slice [RunningProcessEntry],
    (query_lower, games_only, current_pid): (&str, bool, u32),
) -> Option<PickerRowItem<'slice>> {
    let correlated = correlate_process_for_window(window, running_processes);
    let steam_app_id = window
        .extracted_steam_app_id()
        .map(ToString::to_string)
        .or_else(|| correlated.and_then(|entry| entry.steam_app_id.clone()));
    let is_steam_or_proton =
        steam_app_id.is_some() || correlated.is_some_and(|entry| entry.is_wine_or_proton);
    let is_self_app = window.pid == Some(current_pid)
        || window.app_id.eq_ignore_ascii_case(SELF_APP_ID_LOWER)
        || correlated.is_some_and(|entry| is_self_process(entry, current_pid));
    let app_lower = window.app_id.to_ascii_lowercase();
    let is_game_candidate = !is_self_app
        && (is_steam_or_proton
            || app_lower.starts_with("steam_app_")
            || app_lower == "gamescope"
            || correlated.is_some_and(is_game_process));
    if games_only && !is_game_candidate {
        return None;
    }

    let pid_string = correlated
        .map(|entry| entry.pid.to_string())
        .or_else(|| window.pid.map(|pid| pid.to_string()))
        .unwrap_or_else(|| "-".to_string());
    let executable = correlated.map_or("-", |entry| entry.executable_name.as_str());
    let steam_text = steam_app_id.as_deref().unwrap_or("");
    let fields = [
        window.title.as_str(),
        window.app_id.as_str(),
        executable,
        &pid_string,
        steam_text,
    ];
    if !matches_any_field(&fields, query_lower) {
        return None;
    }

    let mut badges: Vec<(String, BadgePalette)> = Vec::with_capacity(3);
    if is_self_app {
        badges.push(("This App".to_string(), badge_muted_colors()));
    }
    if window.is_focused {
        badges.push(("Focused".to_string(), badge_running_colors()));
    }
    if is_steam_or_proton {
        badges.push(("Steam/Proton".to_string(), badge_accent_colors()));
    }

    let app_id = if window.app_id.trim().is_empty() {
        "none"
    } else {
        &window.app_id
    };
    let steam_suffix = steam_app_id
        .as_deref()
        .map_or(String::new(), |steam_id| format!("  |  Steam: {steam_id}"));
    let raw_title = if window.title.trim().is_empty() {
        "(Untitled Window)"
    } else {
        &window.title
    };
    let full_subtitle =
        format!("app_id: {app_id}  |  exe: {executable}  |  PID: {pid_string}{steam_suffix}");
    let is_title_truncated = raw_title.chars().count() > MAX_TITLE_CHARS;
    let is_subtitle_truncated = full_subtitle.chars().count() > MAX_WINDOW_SUBTITLE_CHARS;
    let hover_tooltip = if is_self_app {
        Some(SELF_APP_TOOLTIP.to_string())
    } else if is_title_truncated && is_subtitle_truncated {
        Some(format!("{raw_title}\n{full_subtitle}"))
    } else if is_subtitle_truncated {
        Some(full_subtitle.clone())
    } else if is_title_truncated {
        Some(raw_title.to_string())
    } else {
        None
    };

    Some(PickerRowItem {
        title: truncate_display_text(raw_title, MAX_TITLE_CHARS),
        subtitle: truncate_display_text(&full_subtitle, MAX_WINDOW_SUBTITLE_CHARS),
        sort_key: (
            is_self_app,
            !is_game_candidate,
            !window.is_focused,
            window.title.to_ascii_lowercase(),
            window.pid.unwrap_or(0),
        ),
        badges,
        is_self_app,
        hover_tooltip,
        source: PickerRowSource::Window(window),
    })
}

fn build_process_item<'slice>(
    process: &'slice RunningProcessEntry,
    (query_lower, games_only, current_pid): (&str, bool, u32),
) -> Option<PickerRowItem<'slice>> {
    let is_self_app = is_self_process(process, current_pid);
    let is_game_candidate = !is_self_app && is_game_process(process);
    if games_only && !is_game_candidate {
        return None;
    }
    let pid_string = process.pid.to_string();
    let steam_text = process.steam_app_id.as_deref().unwrap_or("");
    let fields = [
        process.executable_name.as_str(),
        process.process_name.as_str(),
        process.command_line.as_str(),
        &pid_string,
        steam_text,
    ];
    if !matches_any_field(&fields, query_lower) {
        return None;
    }

    let mut badges: Vec<(String, BadgePalette)> = Vec::with_capacity(3);
    if is_self_app {
        badges.push(("This App".to_string(), badge_muted_colors()));
    }
    badges.push((format!("PID {pid_string}"), badge_muted_colors()));
    if let Some(steam_id) = &process.steam_app_id {
        badges.push((format!("Steam {steam_id}"), badge_accent_colors()));
    } else if process.is_wine_or_proton {
        badges.push(("Steam/Proton".to_string(), badge_accent_colors()));
    }

    let command_tooltip = (!process.command_line.is_empty()).then(|| process.command_line.clone());
    let hover_tooltip = is_self_app
        .then(|| SELF_APP_TOOLTIP.to_string())
        .or(command_tooltip);
    let sort_key = (
        is_self_app,
        !is_game_candidate,
        true,
        process.executable_name.to_ascii_lowercase(),
        process.pid,
    );
    Some(PickerRowItem {
        title: truncate_display_text(&process.executable_name, MAX_TITLE_CHARS),
        subtitle: truncate_display_text(&process.command_line, MAX_COMMAND_CHARS),
        sort_key,
        badges,
        is_self_app,
        hover_tooltip,
        source: PickerRowSource::Process(process),
    })
}

fn is_self_process(process: &RunningProcessEntry, current_pid: u32) -> bool {
    process.pid == current_pid
        || process
            .executable_name
            .eq_ignore_ascii_case(SELF_APP_ID_LOWER)
        || process.process_name.eq_ignore_ascii_case(SELF_APP_ID_LOWER)
}

fn is_game_process(process: &RunningProcessEntry) -> bool {
    process.is_wine_or_proton
        || process.steam_app_id.is_some()
        || process
            .executable_name
            .to_ascii_lowercase()
            .ends_with(".exe")
}

fn matches_any_field(fields: &[&str], query_lower: &str) -> bool {
    query_lower.is_empty()
        || fields
            .iter()
            .any(|field| field.to_ascii_lowercase().contains(query_lower))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_app_row_cannot_be_selected_and_long_subtitle_exposes_tooltip() {
        let mut picker_state = TargetPickerState::default();
        picker_state.open();

        let windows = vec![
            ActiveWindowSnapshot {
                window_id: Some(1),
                title: "ClickForge".to_string(),
                app_id: "clickforge".to_string(),
                pid: Some(std::process::id()),
                is_focused: true,
                compositor_name: "niri".to_string(),
            },
            ActiveWindowSnapshot {
                window_id: Some(2),
                title: "Game".to_string(),
                app_id: "com.example.extremely.long.steam.game.identifier.window.class".to_string(),
                pid: Some(4242),
                is_focused: false,
                compositor_name: "niri".to_string(),
            },
        ];
        let processes = vec![RunningProcessEntry {
            pid: 4242,
            process_name: "VeryLongGameExecutableName.exe".to_string(),
            executable_name: "VeryLongGameExecutableName.exe".to_string(),
            command_line: "Z:\\games\\VeryLongGameExecutableName.exe".to_string(),
            steam_app_id: Some("2560650".to_string()),
            is_wine_or_proton: true,
        }];

        let rows = build_active_tab_rows(&picker_state, &windows, &processes);
        assert_eq!(rows.len(), 2);

        let game_row = &rows[0];
        assert!(!game_row.is_self_app);
        assert!(game_row.subtitle.ends_with('…'));
        assert!(
            game_row
                .hover_tooltip
                .as_deref()
                .is_some_and(|tooltip| tooltip.contains("Steam: 2560650"))
        );

        let self_row = &rows[1];
        assert!(self_row.is_self_app);
        assert_eq!(self_row.hover_tooltip.as_deref(), Some(SELF_APP_TOOLTIP));
        self_row.select_in(&mut picker_state);
        assert!(!self_row.is_selected(&picker_state));
    }
}
