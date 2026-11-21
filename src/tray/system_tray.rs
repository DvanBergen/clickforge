use std::sync::Arc;
use std::sync::mpsc::SyncSender;

use ksni::blocking::{Handle as KsniBlockingHandle, TrayMethods};
use ksni::menu::StandardItem;
use ksni::{Category, Icon, MenuItem, OfflineReason, Status, ToolTip, Tray};
use tracing::{debug, warn};

use crate::models::app_theme::AppTheme;
use crate::models::runtime_contracts::{ScriptExecutionPhase, TrayRuntimeState, TrayUiEvent};

/// Optional immediate callback invoked on the tray thread before queuing a `TrayUiEvent`.
pub type TrayEventCallback = Arc<dyn Fn(TrayUiEvent) + Send + Sync>;

const TRAY_ITEM_ID: &str = "clickforge";
const TRAY_TITLE: &str = "ClickForge";
const TRAY_ICON_SIZE_PX: i32 = 24;
const BYTES_PER_ARGB_PIXEL: usize = 4;

const COLOR_TRANSPARENT: [u8; 4] = [0x00, 0x00, 0x00, 0x00];

/// ARGB32 color tokens used to rasterize the 24x24 system tray icon for one workbench theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TrayThemeColors {
    bg_surface: [u8; 4],
    border_rim: [u8; 4],
    glyph_primary: [u8; 4],
    glyph_accent: [u8; 4],
    dot_outline: [u8; 4],
    status_muted: [u8; 4],
    status_armed: [u8; 4],
    status_running: [u8; 4],
    status_danger: [u8; 4],
}

const MOCHA_TRAY_COLORS: TrayThemeColors = TrayThemeColors {
    bg_surface: [0xFF, 0x17, 0x11, 0x0D],
    border_rim: [0xFF, 0x3D, 0x2F, 0x24],
    glyph_primary: [0xFF, 0xF4, 0xEA, 0xDD],
    glyph_accent: [0xFF, 0xE3, 0xA8, 0x57],
    dot_outline: [0xFF, 0x17, 0x11, 0x0D],
    status_muted: [0xFF, 0x8E, 0x7B, 0x6A],
    status_armed: [0xFF, 0xE3, 0xA8, 0x57],
    status_running: [0xFF, 0x79, 0xAD, 0x5A],
    status_danger: [0xFF, 0xD2, 0x59, 0x6A],
};

const MEADOW_TRAY_COLORS: TrayThemeColors = TrayThemeColors {
    bg_surface: [0xFF, 0xED, 0xF2, 0xE8],
    border_rim: [0xFF, 0x13, 0x70, 0x4F],
    glyph_primary: [0xFF, 0x17, 0x29, 0x1D],
    glyph_accent: [0xFF, 0x1B, 0x8A, 0x5A],
    dot_outline: [0xFF, 0xED, 0xF2, 0xE8],
    status_muted: [0xFF, 0x6B, 0x7D, 0x6C],
    status_armed: [0xFF, 0xC4, 0x78, 0x12],
    status_running: [0xFF, 0x26, 0x82, 0x34],
    status_danger: [0xFF, 0xC2, 0x34, 0x2C],
};

const HEARTH_TRAY_COLORS: TrayThemeColors = TrayThemeColors {
    bg_surface: [0xFF, 0x17, 0x13, 0x12],
    border_rim: [0xFF, 0x42, 0x35, 0x31],
    glyph_primary: [0xFF, 0xF4, 0xEC, 0xE8],
    glyph_accent: [0xFF, 0xE0, 0x6B, 0x3E],
    dot_outline: [0xFF, 0x17, 0x13, 0x12],
    status_muted: [0xFF, 0x8C, 0x79, 0x71],
    status_armed: [0xFF, 0xF0, 0xA6, 0x4A],
    status_running: [0xFF, 0x77, 0xAC, 0x5C],
    status_danger: [0xFF, 0xD9, 0x59, 0x62],
};

const fn tray_colors_for_theme(theme: AppTheme) -> TrayThemeColors {
    match theme {
        AppTheme::MochaDark => MOCHA_TRAY_COLORS,
        AppTheme::NatureLight => MEADOW_TRAY_COLORS,
        AppTheme::AutumnHearth => HEARTH_TRAY_COLORS,
    }
}

/// Internal `ksni::Tray` implementation for ClickForge's Linux StatusNotifierItem.
pub struct ClickForgeTrayService {
    runtime_state: TrayRuntimeState,
    active_theme: AppTheme,
    tray_event_sender: SyncSender<TrayUiEvent>,
    on_event_callback: Option<TrayEventCallback>,
}

impl ClickForgeTrayService {
    fn new(
        tray_event_sender: SyncSender<TrayUiEvent>,
        initial_theme: AppTheme,
        on_event_callback: Option<TrayEventCallback>,
    ) -> Self {
        Self {
            runtime_state: TrayRuntimeState::default(),
            active_theme: initial_theme,
            tray_event_sender,
            on_event_callback,
        }
    }

    fn emit_ui_event(&self, ui_event: TrayUiEvent) {
        if let Some(callback) = &self.on_event_callback {
            callback(ui_event);
        }
        let _ = self.tray_event_sender.try_send(ui_event);
    }

    fn status_summary_label(&self) -> String {
        let phase_label = self.runtime_state.overall_phase.display_label();
        format!(
            "Status: {phase_label} ({} enabled, {} active)",
            self.runtime_state.enabled_script_count, self.runtime_state.active_script_count
        )
    }

    fn tooltip_description(&self) -> String {
        if !self.runtime_state.status_tooltip.trim().is_empty() {
            return self.runtime_state.status_tooltip.clone();
        }
        let mut summary = self.status_summary_label();
        if let Some(focused_title) = &self.runtime_state.focused_window_title
            && !focused_title.trim().is_empty()
        {
            summary.push_str(" | Focus: ");
            summary.push_str(focused_title.trim());
        }
        summary
    }
}

impl Tray for ClickForgeTrayService {
    fn id(&self) -> String {
        TRAY_ITEM_ID.to_string()
    }

    fn title(&self) -> String {
        TRAY_TITLE.to_string()
    }

    fn category(&self) -> Category {
        Category::ApplicationStatus
    }

    fn status(&self) -> Status {
        match self.runtime_state.overall_phase {
            ScriptExecutionPhase::StoppedByKillSwitch | ScriptExecutionPhase::Error => {
                Status::NeedsAttention
            }
            _ => Status::Active,
        }
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![build_status_tray_icon(
            self.runtime_state.overall_phase,
            self.active_theme,
        )]
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            icon_name: String::new(),
            icon_pixmap: vec![build_status_tray_icon(
                self.runtime_state.overall_phase,
                self.active_theme,
            )],
            title: TRAY_TITLE.to_string(),
            description: self.tooltip_description(),
        }
    }

    fn activate(&mut self, _coord_x_px: i32, _coord_y_px: i32) {
        self.emit_ui_event(TrayUiEvent::ToggleMainWindow);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            MenuItem::Standard(StandardItem {
                label: self.status_summary_label(),
                enabled: false,
                ..StandardItem::default()
            }),
            MenuItem::Separator,
            MenuItem::Standard(StandardItem {
                label: "Show ClickForge".to_string(),
                activate: Box::new(|tray_service: &mut Self| {
                    tray_service.emit_ui_event(TrayUiEvent::ShowMainWindow);
                }),
                ..StandardItem::default()
            }),
            MenuItem::Standard(StandardItem {
                label: "Emergency Stop All".to_string(),
                activate: Box::new(|tray_service: &mut Self| {
                    tray_service.emit_ui_event(TrayUiEvent::EmergencyStopAll);
                }),
                ..StandardItem::default()
            }),
            MenuItem::Standard(StandardItem {
                label: "Disable All Scripts".to_string(),
                activate: Box::new(|tray_service: &mut Self| {
                    tray_service.emit_ui_event(TrayUiEvent::DisableAllScripts);
                }),
                ..StandardItem::default()
            }),
            MenuItem::Separator,
            MenuItem::Standard(StandardItem {
                label: "Quit".to_string(),
                activate: Box::new(|tray_service: &mut Self| {
                    tray_service.emit_ui_event(TrayUiEvent::QuitApplication);
                }),
                ..StandardItem::default()
            }),
        ]
    }

    fn watcher_offline(&self, reason: OfflineReason) -> bool {
        debug!(
            "StatusNotifierWatcher went offline ({reason:?}); keeping service armed for reconnect"
        );
        true
    }
}

/// Thread-safe handle to the running Linux `StatusNotifierItem` tray service.
pub struct SystemTrayHandle {
    ksni_handle: KsniBlockingHandle<ClickForgeTrayService>,
}

impl SystemTrayHandle {
    /// Pushes updated script runtime status, tooltip, and icon badge to the system tray.
    pub fn update_state(&self, tray_state: TrayRuntimeState) {
        let _ = self.ksni_handle.update(move |tray_service| {
            tray_service.runtime_state = tray_state;
        });
    }

    /// Pushes an updated workbench theme so the system tray icon refreshes its palette live.
    pub fn update_theme(&self, theme: AppTheme) {
        let _ = self.ksni_handle.update(move |tray_service| {
            tray_service.active_theme = theme;
        });
    }

    /// Cleanly unregisters and terminates the background system tray D-Bus service.
    pub fn shutdown(&self) {
        if self.ksni_handle.is_closed() {
            return;
        }
        self.ksni_handle.shutdown().wait();
    }
}

/// Spawns the Linux `ksni` tray icon, returning `None` cleanly if no StatusNotifierWatcher exists.
pub fn spawn_system_tray(
    tray_event_sender: SyncSender<TrayUiEvent>,
    initial_theme: AppTheme,
) -> Option<SystemTrayHandle> {
    spawn_system_tray_with_callback(tray_event_sender, initial_theme, None)
}

/// Spawns the Linux `ksni` tray icon with an optional immediate event hook for zero-delay actions.
pub fn spawn_system_tray_with_callback(
    tray_event_sender: SyncSender<TrayUiEvent>,
    initial_theme: AppTheme,
    on_event_callback: Option<TrayEventCallback>,
) -> Option<SystemTrayHandle> {
    let tray_service =
        ClickForgeTrayService::new(tray_event_sender, initial_theme, on_event_callback);
    match tray_service.spawn() {
        Ok(ksni_handle) => Some(SystemTrayHandle { ksni_handle }),
        Err(spawn_error) => {
            warn!(
                "System tray unavailable (StatusNotifierWatcher not running or D-Bus unreachable): {spawn_error}"
            );
            None
        }
    }
}

/// Generates a crisp 24x24 network-byte-order ARGB32 tray icon matching the phase and active theme.
pub fn build_status_tray_icon(execution_phase: ScriptExecutionPhase, theme: AppTheme) -> Icon {
    let icon_side_px = TRAY_ICON_SIZE_PX as usize;
    let total_bytes = icon_side_px
        .saturating_mul(icon_side_px)
        .saturating_mul(BYTES_PER_ARGB_PIXEL);
    let mut argb_pixels = vec![0u8; total_bytes];
    let theme_colors = tray_colors_for_theme(theme);
    let status_dot_color = status_dot_argb_for_phase(execution_phase, theme_colors);

    for pixel_y_px in 0..TRAY_ICON_SIZE_PX {
        for pixel_x_px in 0..TRAY_ICON_SIZE_PX {
            let pixel_color =
                compute_icon_pixel_argb(pixel_x_px, pixel_y_px, status_dot_color, theme_colors);
            write_argb_pixel(&mut argb_pixels, pixel_x_px, pixel_y_px, pixel_color);
        }
    }

    Icon {
        width: TRAY_ICON_SIZE_PX,
        height: TRAY_ICON_SIZE_PX,
        data: argb_pixels,
    }
}

fn status_dot_argb_for_phase(
    execution_phase: ScriptExecutionPhase,
    theme_colors: TrayThemeColors,
) -> [u8; 4] {
    match execution_phase {
        ScriptExecutionPhase::Disabled => theme_colors.status_muted,
        ScriptExecutionPhase::WaitingForFocus
        | ScriptExecutionPhase::Armed
        | ScriptExecutionPhase::Compiling => theme_colors.status_armed,
        ScriptExecutionPhase::Running => theme_colors.status_running,
        ScriptExecutionPhase::StoppedByKillSwitch | ScriptExecutionPhase::Error => {
            theme_colors.status_danger
        }
    }
}

fn compute_icon_pixel_argb(
    pixel_x_px: i32,
    pixel_y_px: i32,
    status_dot_color: [u8; 4],
    theme_colors: TrayThemeColors,
) -> [u8; 4] {
    // Bottom-right circular status indicator dot centered at (18, 18).
    let delta_dot_x = pixel_x_px.saturating_sub(18);
    let delta_dot_y = pixel_y_px.saturating_sub(18);
    let dot_distance_sq = delta_dot_x
        .saturating_mul(delta_dot_x)
        .saturating_add(delta_dot_y.saturating_mul(delta_dot_y));
    if dot_distance_sq <= 10 {
        return status_dot_color;
    }
    if dot_distance_sq <= 18 {
        return theme_colors.dot_outline;
    }

    if !is_inside_rounded_badge(pixel_x_px, pixel_y_px) {
        return COLOR_TRANSPARENT;
    }
    if is_on_badge_border(pixel_x_px, pixel_y_px) {
        return theme_colors.border_rim;
    }
    if is_on_forge_spark(pixel_x_px, pixel_y_px) {
        return theme_colors.glyph_accent;
    }
    if is_on_forge_frame(pixel_x_px, pixel_y_px) {
        return theme_colors.glyph_primary;
    }
    theme_colors.bg_surface
}

fn is_inside_rounded_badge(pixel_x_px: i32, pixel_y_px: i32) -> bool {
    let min_edge_px = 1;
    let max_edge_px = TRAY_ICON_SIZE_PX.saturating_sub(2);
    if pixel_x_px < min_edge_px
        || pixel_x_px > max_edge_px
        || pixel_y_px < min_edge_px
        || pixel_y_px > max_edge_px
    {
        return false;
    }
    let is_outer_corner = (pixel_x_px == min_edge_px || pixel_x_px == max_edge_px)
        && (pixel_y_px == min_edge_px || pixel_y_px == max_edge_px);
    !is_outer_corner
}

fn is_on_badge_border(pixel_x_px: i32, pixel_y_px: i32) -> bool {
    let min_edge_px = 1;
    let max_edge_px = TRAY_ICON_SIZE_PX.saturating_sub(2);
    pixel_x_px == min_edge_px
        || pixel_x_px == max_edge_px
        || pixel_y_px == min_edge_px
        || pixel_y_px == max_edge_px
}

fn is_on_forge_frame(pixel_x_px: i32, pixel_y_px: i32) -> bool {
    // Crisp "C" forge frame: vertical stem plus upper and lower arms.
    let is_vertical_stem = (pixel_x_px == 6 || pixel_x_px == 7) && (6..=17).contains(&pixel_y_px);
    let is_top_bar = (6..=14).contains(&pixel_x_px) && (pixel_y_px == 6 || pixel_y_px == 7);
    let is_bottom_bar = (6..=12).contains(&pixel_x_px) && (pixel_y_px == 16 || pixel_y_px == 17);
    is_vertical_stem || is_top_bar || is_bottom_bar
}

fn is_on_forge_spark(pixel_x_px: i32, pixel_y_px: i32) -> bool {
    // Theme-accented inner forge bar completing the "CF" monogram.
    (10..=14).contains(&pixel_x_px) && (pixel_y_px == 11 || pixel_y_px == 12)
}

fn write_argb_pixel(argb_pixels: &mut [u8], pixel_x_px: i32, pixel_y_px: i32, argb_color: [u8; 4]) {
    let Ok(x_usize) = usize::try_from(pixel_x_px) else {
        return;
    };
    let Ok(y_usize) = usize::try_from(pixel_y_px) else {
        return;
    };
    let stride_px = TRAY_ICON_SIZE_PX as usize;
    let pixel_offset_bytes = y_usize
        .saturating_mul(stride_px)
        .saturating_add(x_usize)
        .saturating_mul(BYTES_PER_ARGB_PIXEL);
    let pixel_end_offset_bytes = pixel_offset_bytes.saturating_add(BYTES_PER_ARGB_PIXEL);
    if let Some(pixel_slice) = argb_pixels.get_mut(pixel_offset_bytes..pixel_end_offset_bytes) {
        pixel_slice.copy_from_slice(&argb_color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_icon_pixel(icon: &Icon, pixel_x_px: usize, pixel_y_px: usize) -> &[u8] {
        let offset_bytes = (pixel_y_px * 24 + pixel_x_px) * 4;
        &icon.data[offset_bytes..offset_bytes + 4]
    }

    #[test]
    fn builds_valid_24x24_argb32_icons_with_distinct_phase_colors() {
        let idle_icon = build_status_tray_icon(ScriptExecutionPhase::Disabled, AppTheme::MochaDark);
        let armed_icon = build_status_tray_icon(ScriptExecutionPhase::Armed, AppTheme::MochaDark);
        let running_icon =
            build_status_tray_icon(ScriptExecutionPhase::Running, AppTheme::MochaDark);
        let stopped_icon = build_status_tray_icon(
            ScriptExecutionPhase::StoppedByKillSwitch,
            AppTheme::MochaDark,
        );

        let expected_byte_count = (24 * 24 * 4) as usize;
        for icon in [&idle_icon, &armed_icon, &running_icon, &stopped_icon] {
            assert_eq!(icon.width, 24);
            assert_eq!(icon.height, 24);
            assert_eq!(icon.data.len(), expected_byte_count);
        }

        // Center pixel of the status indicator dot at (18, 18).
        assert_eq!(
            read_icon_pixel(&idle_icon, 18, 18),
            &MOCHA_TRAY_COLORS.status_muted
        );
        assert_eq!(
            read_icon_pixel(&armed_icon, 18, 18),
            &MOCHA_TRAY_COLORS.status_armed
        );
        assert_eq!(
            read_icon_pixel(&running_icon, 18, 18),
            &MOCHA_TRAY_COLORS.status_running
        );
        assert_eq!(
            read_icon_pixel(&stopped_icon, 18, 18),
            &MOCHA_TRAY_COLORS.status_danger
        );
    }

    #[test]
    fn builds_distinct_theme_palettes_for_all_three_themes() {
        let mocha_icon = build_status_tray_icon(ScriptExecutionPhase::Running, AppTheme::MochaDark);
        let meadow_icon =
            build_status_tray_icon(ScriptExecutionPhase::Running, AppTheme::NatureLight);
        let hearth_icon =
            build_status_tray_icon(ScriptExecutionPhase::Running, AppTheme::AutumnHearth);

        let expected_cases = [
            (&mocha_icon, MOCHA_TRAY_COLORS),
            (&meadow_icon, MEADOW_TRAY_COLORS),
            (&hearth_icon, HEARTH_TRAY_COLORS),
        ];
        for (icon, palette_colors) in expected_cases {
            // Squircle background fill at (3, 3), border rim at (1, 2), C frame at (6, 8), spark at (12, 11).
            assert_eq!(read_icon_pixel(icon, 3, 3), &palette_colors.bg_surface);
            assert_eq!(read_icon_pixel(icon, 1, 2), &palette_colors.border_rim);
            assert_eq!(read_icon_pixel(icon, 6, 8), &palette_colors.glyph_primary);
            assert_eq!(read_icon_pixel(icon, 12, 11), &palette_colors.glyph_accent);
            assert_eq!(
                read_icon_pixel(icon, 18, 18),
                &palette_colors.status_running
            );
        }

        assert_ne!(mocha_icon.data, meadow_icon.data);
        assert_ne!(mocha_icon.data, hearth_icon.data);
        assert_ne!(meadow_icon.data, hearth_icon.data);
    }

    #[test]
    fn tray_event_callback_fires_immediately_alongside_channel_delivery() {
        use std::sync::Mutex;
        use std::sync::mpsc;

        let (event_sender, event_receiver) = mpsc::sync_channel(4);
        let observed_callbacks = Arc::new(Mutex::new(Vec::new()));
        let recorded_clone = Arc::clone(&observed_callbacks);
        let callback: TrayEventCallback = Arc::new(move |tray_event| {
            let mut guard = recorded_clone
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.push(tray_event);
        });

        let tray_service =
            ClickForgeTrayService::new(event_sender, AppTheme::AutumnHearth, Some(callback));
        tray_service.emit_ui_event(TrayUiEvent::EmergencyStopAll);

        let callback_events = observed_callbacks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        assert_eq!(callback_events, vec![TrayUiEvent::EmergencyStopAll]);
        assert_eq!(
            event_receiver.try_recv().ok(),
            Some(TrayUiEvent::EmergencyStopAll)
        );
    }
}
