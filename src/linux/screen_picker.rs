use std::env;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use crate::linux::niri_ipc;

const IPC_TIMEOUT_MS: u64 = 1_000;
const MAX_IPC_BYTES: usize = 2 * 1024 * 1024;
const SWAY_IPC_MAGIC: &[u8; 6] = b"i3-ipc";
const SWAY_IPC_GET_OUTPUTS_TYPE: u32 = 3;

/// Combined logical screen bounding rectangle across all active monitors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenBounds {
    pub min_x: i32,
    pub min_y: i32,
    pub width: u32,
    pub height: u32,
}

impl Default for ScreenBounds {
    fn default() -> Self {
        Self::fallback_hd()
    }
}

impl ScreenBounds {
    /// Returns a safe 1920x1080 fallback when compositor output geometry cannot be queried.
    pub fn fallback_hd() -> Self {
        Self {
            min_x: 0,
            min_y: 0,
            width: 1920,
            height: 1080,
        }
    }

    /// Maps logical screen coordinates `(x_px, y_px)` into normalized `[0..=axis_max]` uinput units.
    pub fn normalize_to_abs(self, x_px: i32, y_px: i32, axis_max: i32) -> (i32, i32) {
        let span_x = i64::from(self.width.saturating_sub(1).max(1));
        let span_y = i64::from(self.height.saturating_sub(1).max(1));
        let offset_x = (i64::from(x_px).saturating_sub(i64::from(self.min_x))).clamp(0, span_x);
        let offset_y = (i64::from(y_px).saturating_sub(i64::from(self.min_y))).clamp(0, span_y);
        let max_unit = i64::from(axis_max.max(1));
        let abs_x = ((offset_x.saturating_mul(max_unit)) + (span_x / 2)) / span_x;
        let abs_y = ((offset_y.saturating_mul(max_unit)) + (span_y / 2)) / span_y;
        (
            abs_x.clamp(0, max_unit) as i32,
            abs_y.clamp(0, max_unit) as i32,
        )
    }
}

/// Detects the combined logical bounding rectangle of active outputs across supported compositors.
pub fn detect_screen_bounds() -> ScreenBounds {
    if let Some(niri_socket) = niri_ipc::detect_niri_socket_path()
        && let Some(bounds) = query_niri_screen_bounds(&niri_socket)
    {
        return bounds;
    }
    if let Some(hypr_socket) = detect_hyprland_socket()
        && let Some(bounds) = query_hyprland_screen_bounds(&hypr_socket)
    {
        return bounds;
    }
    if let Ok(sway_socket) = env::var("SWAYSOCK")
        && !sway_socket.trim().is_empty()
        && let Some(bounds) = query_sway_screen_bounds(sway_socket.trim())
    {
        return bounds;
    }
    if let Some(bounds) = query_xrandr_screen_bounds() {
        return bounds;
    }
    ScreenBounds::fallback_hd()
}

/// Returns true when the Wayland single-point picker helper `slurp` is installed on `PATH`.
pub fn is_slurp_available() -> bool {
    is_wayland_session() && command_exists("slurp")
}

/// Attempts to read the live global cursor position without user interaction (Hyprland / X11).
pub fn query_live_cursor_position() -> Option<(i32, i32)> {
    if let Some(hypr_socket) = detect_hyprland_socket()
        && let Some(pos) = query_hyprland_cursor_pos(&hypr_socket)
    {
        return Some(pos);
    }
    if !is_wayland_session()
        && let Some(pos) = query_xdotool_cursor_pos()
    {
        return Some(pos);
    }
    None
}

/// Launches `slurp -p` to let the user click a single screen pixel on Wayland compositors.
///
/// Returns `Ok(None)` when the user cancels with Escape/right-click.
pub fn pick_position_with_slurp() -> Result<Option<(i32, i32)>, String> {
    let output = Command::new("slurp")
        .args([
            "-p",
            "-f",
            "%x %y",
            "-c",
            "#e59a38ff",
            "-b",
            "#11131740",
            "-w",
            "2",
        ])
        .output()
        .map_err(|io_error| format!("Failed launching slurp: {io_error}"))?;
    if !output.status.success() {
        return Ok(None);
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_slurp_point_output(&stdout))
}

/// Parses `slurp -p -f "%x %y"` stdout into `(x_px, y_px)`.
pub fn parse_slurp_point_output(stdout_text: &str) -> Option<(i32, i32)> {
    let mut parts = stdout_text.split_whitespace();
    let x_px = parts.next()?.parse::<i32>().ok()?;
    let y_px = parts.next()?.parse::<i32>().ok()?;
    Some((x_px, y_px))
}

/// Parses `niri` `"Outputs"` IPC JSON into the union logical screen bounds.
pub fn parse_niri_outputs_json(raw_json: &str) -> Option<ScreenBounds> {
    let root: Value = serde_json::from_str(raw_json.trim()).ok()?;
    let outputs_map = root.get("Ok")?.get("Outputs")?.as_object()?;
    let mut rects = Vec::new();
    for output_value in outputs_map.values() {
        let Some(logical) = output_value.get("logical").and_then(Value::as_object) else {
            continue;
        };
        let x = json_number_as_i32(logical.get("x")?)?;
        let y = json_number_as_i32(logical.get("y")?)?;
        let width = json_number_as_u32(logical.get("width")?)?;
        let height = json_number_as_u32(logical.get("height")?)?;
        if width > 0 && height > 0 {
            rects.push((x, y, width, height));
        }
    }
    union_output_rects(&rects)
}

/// Parses Hyprland `j/monitors` JSON into the union logical screen bounds.
pub fn parse_hyprland_monitors_json(raw_json: &str) -> Option<ScreenBounds> {
    let monitors = serde_json::from_str::<Value>(raw_json.trim())
        .ok()?
        .as_array()?
        .clone();
    let mut rects = Vec::new();
    for monitor in monitors {
        let Some(obj) = monitor.as_object() else {
            continue;
        };
        if obj
            .get("disabled")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let x = json_number_as_i32(obj.get("x")?)?;
        let y = json_number_as_i32(obj.get("y")?)?;
        let scale = obj
            .get("scale")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(1.0);
        let raw_width = obj.get("width").and_then(Value::as_f64)?;
        let raw_height = obj.get("height").and_then(Value::as_f64)?;
        let width = (raw_width / scale).round().max(1.0) as u32;
        let height = (raw_height / scale).round().max(1.0) as u32;
        rects.push((x, y, width, height));
    }
    union_output_rects(&rects)
}

/// Parses Sway `GET_OUTPUTS` JSON into the union logical screen bounds.
pub fn parse_sway_outputs_json(raw_json: &str) -> Option<ScreenBounds> {
    let outputs = serde_json::from_str::<Value>(raw_json.trim())
        .ok()?
        .as_array()?
        .clone();
    let mut rects = Vec::new();
    for output in outputs {
        let Some(obj) = output.as_object() else {
            continue;
        };
        if !obj.get("active").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let Some(rect) = obj.get("rect").and_then(Value::as_object) else {
            continue;
        };
        let x = json_number_as_i32(rect.get("x")?)?;
        let y = json_number_as_i32(rect.get("y")?)?;
        let width = json_number_as_u32(rect.get("width")?)?;
        let height = json_number_as_u32(rect.get("height")?)?;
        if width > 0 && height > 0 {
            rects.push((x, y, width, height));
        }
    }
    union_output_rects(&rects)
}

/// Parses `xrandr --query` connected output lines (`WxH+X+Y`) into combined screen bounds.
pub fn parse_xrandr_bounds(stdout_text: &str) -> Option<ScreenBounds> {
    let mut rects = Vec::new();
    for line in stdout_text.lines() {
        if !line.contains(" connected ") {
            continue;
        }
        for token in line.split_whitespace() {
            if let Some(parsed) = parse_x11_geometry_token(token) {
                rects.push(parsed);
                break;
            }
        }
    }
    union_output_rects(&rects)
}

fn parse_x11_geometry_token(token: &str) -> Option<(i32, i32, u32, u32)> {
    let (size_part, rest) = token.split_once('+')?;
    let (width_str, height_str) = size_part.split_once('x')?;
    let (x_str, y_str) = rest.split_once('+')?;
    let width = width_str.parse::<u32>().ok()?;
    let height = height_str.parse::<u32>().ok()?;
    let x = x_str.parse::<i32>().ok()?;
    let y = y_str.parse::<i32>().ok()?;
    (width > 0 && height > 0).then_some((x, y, width, height))
}

fn union_output_rects(rects: &[(i32, i32, u32, u32)]) -> Option<ScreenBounds> {
    let &(first_x, first_y, first_w, first_h) = rects.first()?;
    let mut min_x = i64::from(first_x);
    let mut min_y = i64::from(first_y);
    let mut max_x = min_x.saturating_add(i64::from(first_w));
    let mut max_y = min_y.saturating_add(i64::from(first_h));

    for &(x, y, w, h) in &rects[1..] {
        let rx = i64::from(x);
        let ry = i64::from(y);
        min_x = min_x.min(rx);
        min_y = min_y.min(ry);
        max_x = max_x.max(rx.saturating_add(i64::from(w)));
        max_y = max_y.max(ry.saturating_add(i64::from(h)));
    }
    let width = u32::try_from(max_x.saturating_sub(min_x).max(1)).ok()?;
    let height = u32::try_from(max_y.saturating_sub(min_y).max(1)).ok()?;
    Some(ScreenBounds {
        min_x: i32::try_from(min_x).ok()?,
        min_y: i32::try_from(min_y).ok()?,
        width,
        height,
    })
}

fn query_niri_screen_bounds(socket_path: &str) -> Option<ScreenBounds> {
    let mut stream = UnixStream::connect(socket_path).ok()?;
    let timeout = Duration::from_millis(IPC_TIMEOUT_MS);
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    stream.write_all(b"\"Outputs\"\n").ok()?;
    let _ = stream.flush();
    let mut line = Vec::new();
    let mut reader = BufReader::new(stream);
    reader
        .by_ref()
        .take(MAX_IPC_BYTES as u64)
        .read_until(b'\n', &mut line)
        .ok()?;
    parse_niri_outputs_json(&String::from_utf8_lossy(&line))
}

fn query_hyprland_screen_bounds(socket_path: &PathBuf) -> Option<ScreenBounds> {
    let reply = send_hyprland_query(socket_path, "j/monitors")?;
    parse_hyprland_monitors_json(&reply)
}

fn query_hyprland_cursor_pos(socket_path: &PathBuf) -> Option<(i32, i32)> {
    let reply = send_hyprland_query(socket_path, "j/cursorpos")?;
    let obj = serde_json::from_str::<Value>(reply.trim()).ok()?;
    let x = json_number_as_i32(obj.get("x")?)?;
    let y = json_number_as_i32(obj.get("y")?)?;
    Some((x, y))
}

fn send_hyprland_query(socket_path: &PathBuf, cmd: &str) -> Option<String> {
    let mut stream = UnixStream::connect(socket_path).ok()?;
    let timeout = Duration::from_millis(IPC_TIMEOUT_MS);
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    stream.write_all(cmd.as_bytes()).ok()?;
    let mut buf = Vec::new();
    stream
        .take(MAX_IPC_BYTES as u64)
        .read_to_end(&mut buf)
        .ok()?;
    Some(String::from_utf8_lossy(&buf).to_string())
}

fn query_sway_screen_bounds(socket_path: &str) -> Option<ScreenBounds> {
    let mut stream = UnixStream::connect(socket_path).ok()?;
    let timeout = Duration::from_millis(IPC_TIMEOUT_MS);
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let mut header = [0u8; 14];
    header[0..6].copy_from_slice(SWAY_IPC_MAGIC);
    header[10..14].copy_from_slice(&SWAY_IPC_GET_OUTPUTS_TYPE.to_le_bytes());
    stream.write_all(&header).ok()?;
    let mut resp_header = [0u8; 14];
    stream.read_exact(&mut resp_header).ok()?;
    if &resp_header[0..6] != SWAY_IPC_MAGIC {
        return None;
    }
    let len = u32::from_le_bytes([
        resp_header[6],
        resp_header[7],
        resp_header[8],
        resp_header[9],
    ]) as usize;
    if len > MAX_IPC_BYTES {
        return None;
    }
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload).ok()?;
    parse_sway_outputs_json(&String::from_utf8_lossy(&payload))
}

fn query_xrandr_screen_bounds() -> Option<ScreenBounds> {
    let output = Command::new("xrandr").arg("--query").output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse_xrandr_bounds(&String::from_utf8_lossy(&output.stdout))
}

fn query_xdotool_cursor_pos() -> Option<(i32, i32)> {
    let output = Command::new("xdotool")
        .args(["getmouselocation", "--shell"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut x = None;
    let mut y = None;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("X=") {
            x = value.trim().parse::<i32>().ok();
        } else if let Some(value) = line.strip_prefix("Y=") {
            y = value.trim().parse::<i32>().ok();
        }
    }
    Some((x?, y?))
}

fn detect_hyprland_socket() -> Option<PathBuf> {
    let sig = env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let trimmed = sig.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(runtime) = env::var("XDG_RUNTIME_DIR") {
        let candidate = PathBuf::from(runtime)
            .join("hypr")
            .join(trimmed)
            .join(".socket.sock");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    Some(
        PathBuf::from("/tmp/hypr")
            .join(trimmed)
            .join(".socket.sock"),
    )
}

fn is_wayland_session() -> bool {
    env::var_os("WAYLAND_DISPLAY").is_some_and(|val| !val.is_empty())
}

fn command_exists(program: &str) -> bool {
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path_var).any(|dir| dir.join(program).is_file())
}

fn json_number_as_i32(value: &Value) -> Option<i32> {
    value
        .as_i64()
        .and_then(|raw| i32::try_from(raw).ok())
        .or_else(|| {
            value
                .as_f64()
                .filter(|raw| raw.is_finite())
                .map(|raw| raw.round() as i32)
        })
}

fn json_number_as_u32(value: &Value) -> Option<u32> {
    value
        .as_u64()
        .and_then(|raw| u32::try_from(raw).ok())
        .or_else(|| {
            value
                .as_f64()
                .filter(|raw| raw.is_finite() && *raw >= 0.0)
                .map(|raw| raw.round() as u32)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_multi_monitor_coordinates_accurately() {
        let bounds = ScreenBounds {
            min_x: -1920,
            min_y: 0,
            width: 3840,
            height: 1080,
        };
        assert_eq!(bounds.normalize_to_abs(-1920, 0, 65_535), (0, 0));
        assert_eq!(
            bounds.normalize_to_abs(1919, 1079, 65_535),
            (65_535, 65_535)
        );
        let (mid_x, mid_y) = bounds.normalize_to_abs(0, 540, 65_535);
        assert!((32_700..=32_850).contains(&mid_x));
        assert!((32_700..=32_850).contains(&mid_y));
    }

    #[test]
    fn parses_niri_hyprland_sway_xrandr_and_slurp_outputs() {
        let niri_json = r#"{"Ok":{"Outputs":{"DP-1":{"logical":{"x":0,"y":0,"width":2560,"height":1440,"scale":1.0}},"HDMI-A-1":{"logical":{"x":2560,"y":0,"width":1920,"height":1080,"scale":1.0}}}}}"#;
        assert_eq!(
            parse_niri_outputs_json(niri_json),
            Some(ScreenBounds {
                min_x: 0,
                min_y: 0,
                width: 4480,
                height: 1440,
            })
        );

        let hypr_json =
            r#"[{"x":0,"y":0,"width":3840,"height":2160,"scale":2.0,"disabled":false}]"#;
        assert_eq!(
            parse_hyprland_monitors_json(hypr_json),
            Some(ScreenBounds {
                min_x: 0,
                min_y: 0,
                width: 1920,
                height: 1080,
            })
        );

        let xrandr = "DP-1 connected primary 2560x1440+0+0 (normal left) 597mm x 336mm\nHDMI-1 connected 1920x1080+2560+0 (normal left)\n";
        assert_eq!(
            parse_xrandr_bounds(xrandr),
            Some(ScreenBounds {
                min_x: 0,
                min_y: 0,
                width: 4480,
                height: 1440,
            })
        );

        assert_eq!(parse_slurp_point_output("1234 567\n"), Some((1234, 567)));
        assert_eq!(parse_slurp_point_output("bad"), None);
    }
}
