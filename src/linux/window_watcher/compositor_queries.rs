use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use crate::models::target::ActiveWindowSnapshot;

use super::MAX_TRACKED_WINDOWS;

const COMPOSITOR_SOCKET_TIMEOUT_MS: u64 = 1_000;
const MAX_SWAY_IPC_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;
const MAX_SWAY_TREE_DEPTH: usize = 64;
const SWAY_IPC_MAGIC: &[u8; 6] = b"i3-ipc";
const SWAY_IPC_GET_TREE_TYPE: u32 = 4;

pub(super) const HYPRLAND_COMPOSITOR_NAME: &str = "hyprland";
pub(super) const SWAY_COMPOSITOR_NAME: &str = "sway";
pub(super) const X11_COMPOSITOR_NAME: &str = "x11";

pub(super) fn query_hyprland_windows(
    socket_path: &Path,
) -> (Vec<ActiveWindowSnapshot>, Option<ActiveWindowSnapshot>) {
    let active_address = send_hyprland_command(socket_path, "j/activewindow")
        .and_then(|json_text| serde_json::from_str::<Value>(&json_text).ok())
        .and_then(|value| value.get("address")?.as_str().map(ToString::to_string));

    let Some(clients_json) = send_hyprland_command(socket_path, "j/clients") else {
        return (Vec::new(), None);
    };
    let Ok(Value::Array(client_entries)) = serde_json::from_str::<Value>(&clients_json) else {
        return (Vec::new(), None);
    };

    let mut open_windows = Vec::with_capacity(client_entries.len().min(MAX_TRACKED_WINDOWS));
    let mut focused_window = None;

    for client_value in client_entries.into_iter().take(MAX_TRACKED_WINDOWS) {
        let address_text = client_value
            .get("address")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let is_focused = active_address
            .as_deref()
            .is_some_and(|focused_address| focused_address == address_text);
        let parsed_id = u64::from_str_radix(address_text.trim_start_matches("0x"), 16).ok();
        let pid = client_value
            .get("pid")
            .and_then(Value::as_i64)
            .and_then(|raw_pid| u32::try_from(raw_pid).ok());
        let snapshot = ActiveWindowSnapshot {
            window_id: parsed_id,
            title: client_value
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            app_id: client_value
                .get("class")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            pid,
            is_focused,
            compositor_name: HYPRLAND_COMPOSITOR_NAME.to_string(),
        };
        if is_focused {
            focused_window = Some(snapshot.clone());
        }
        open_windows.push(snapshot);
    }

    (open_windows, focused_window)
}

fn send_hyprland_command(socket_path: &Path, command_text: &str) -> Option<String> {
    let mut stream = UnixStream::connect(socket_path).ok()?;
    let timeout = Duration::from_millis(COMPOSITOR_SOCKET_TIMEOUT_MS);
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    stream.write_all(command_text.as_bytes()).ok()?;

    let mut response_bytes = Vec::new();
    let max_bytes = u64::try_from(MAX_SWAY_IPC_PAYLOAD_BYTES).unwrap_or(u64::MAX);
    stream
        .take(max_bytes)
        .read_to_end(&mut response_bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&response_bytes).to_string())
}

pub(super) fn query_sway_windows(
    socket_path: &str,
) -> (Vec<ActiveWindowSnapshot>, Option<ActiveWindowSnapshot>) {
    let Some(tree_json) = query_sway_tree_json(socket_path) else {
        return (Vec::new(), None);
    };
    let Ok(root_node) = serde_json::from_str::<Value>(&tree_json) else {
        return (Vec::new(), None);
    };
    let mut open_windows = Vec::new();
    let mut focused_window = None;
    collect_sway_nodes(&root_node, 0, &mut open_windows, &mut focused_window);
    (open_windows, focused_window)
}

fn query_sway_tree_json(socket_path: &str) -> Option<String> {
    let mut stream = UnixStream::connect(socket_path).ok()?;
    let timeout = Duration::from_millis(COMPOSITOR_SOCKET_TIMEOUT_MS);
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let mut request_header = [0u8; 14];
    request_header[0..6].copy_from_slice(SWAY_IPC_MAGIC);
    request_header[6..10].copy_from_slice(&0u32.to_le_bytes());
    request_header[10..14].copy_from_slice(&SWAY_IPC_GET_TREE_TYPE.to_le_bytes());
    stream.write_all(&request_header).ok()?;

    let mut response_header = [0u8; 14];
    stream.read_exact(&mut response_header).ok()?;
    if &response_header[0..6] != SWAY_IPC_MAGIC {
        return None;
    }
    let payload_length_bytes = u32::from_le_bytes([
        response_header[6],
        response_header[7],
        response_header[8],
        response_header[9],
    ]) as usize;
    if payload_length_bytes > MAX_SWAY_IPC_PAYLOAD_BYTES {
        return None;
    }

    let mut payload_bytes = vec![0u8; payload_length_bytes];
    stream.read_exact(&mut payload_bytes).ok()?;
    Some(String::from_utf8_lossy(&payload_bytes).to_string())
}

fn collect_sway_nodes(
    node_value: &Value,
    recursion_depth: usize,
    open_windows: &mut Vec<ActiveWindowSnapshot>,
    focused_window: &mut Option<ActiveWindowSnapshot>,
) {
    if recursion_depth >= MAX_SWAY_TREE_DEPTH || open_windows.len() >= MAX_TRACKED_WINDOWS {
        return;
    }
    let pid = node_value
        .get("pid")
        .and_then(Value::as_i64)
        .and_then(|raw_pid| u32::try_from(raw_pid).ok());

    if sway_node_has_window_identity(node_value, pid) {
        let app_id = extract_sway_window_app_id(node_value);
        let title = extract_sway_window_title(node_value);
        let is_focused = node_value
            .get("focused")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let snapshot = ActiveWindowSnapshot {
            window_id: node_value.get("id").and_then(Value::as_u64),
            title,
            app_id,
            pid,
            is_focused,
            compositor_name: SWAY_COMPOSITOR_NAME.to_string(),
        };
        if is_focused {
            *focused_window = Some(snapshot.clone());
        }
        open_windows.push(snapshot);
    }

    let next_depth = recursion_depth.saturating_add(1);
    for array_key in ["nodes", "floating_nodes"] {
        if let Some(Value::Array(children)) = node_value.get(array_key) {
            for child_node in children {
                collect_sway_nodes(child_node, next_depth, open_windows, focused_window);
            }
        }
    }
}

fn sway_node_has_window_identity(node_value: &Value, pid: Option<u32>) -> bool {
    let node_type = node_value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if node_type != "con" && node_type != "floating_con" {
        return false;
    }
    if !is_sway_leaf_node(node_value) {
        return false;
    }
    if pid.is_some() {
        return true;
    }
    let has_x11_window_id = node_value
        .get("window")
        .is_some_and(|window_value| !window_value.is_null());
    if has_x11_window_id {
        return true;
    }
    let has_app_id = node_value
        .get("app_id")
        .and_then(Value::as_str)
        .is_some_and(|app_id_text| !app_id_text.trim().is_empty());
    if has_app_id {
        return true;
    }
    node_value
        .get("window_properties")
        .and_then(Value::as_object)
        .is_some_and(|properties| !properties.is_empty())
}

fn is_sway_leaf_node(node_value: &Value) -> bool {
    let has_tiled_children = node_value
        .get("nodes")
        .and_then(Value::as_array)
        .is_some_and(|children| !children.is_empty());
    let has_floating_children = node_value
        .get("floating_nodes")
        .and_then(Value::as_array)
        .is_some_and(|children| !children.is_empty());
    !has_tiled_children && !has_floating_children
}

fn extract_sway_window_app_id(node_value: &Value) -> String {
    node_value
        .get("app_id")
        .and_then(Value::as_str)
        .filter(|app_id_text| !app_id_text.trim().is_empty())
        .or_else(|| {
            node_value
                .get("window_properties")
                .and_then(|properties| {
                    properties
                        .get("class")
                        .or_else(|| properties.get("instance"))
                })
                .and_then(Value::as_str)
        })
        .unwrap_or_default()
        .to_string()
}

fn extract_sway_window_title(node_value: &Value) -> String {
    node_value
        .get("name")
        .and_then(Value::as_str)
        .filter(|title_text| !title_text.is_empty())
        .or_else(|| {
            node_value
                .get("window_properties")
                .and_then(|properties| properties.get("title"))
                .and_then(Value::as_str)
        })
        .unwrap_or_default()
        .to_string()
}

pub(super) fn query_x11_active_window() -> (Vec<ActiveWindowSnapshot>, Option<ActiveWindowSnapshot>)
{
    let Ok(root_output) = Command::new("xprop")
        .args(["-root", "_NET_ACTIVE_WINDOW"])
        .output()
    else {
        return (Vec::new(), None);
    };
    if !root_output.status.success() {
        return (Vec::new(), None);
    }
    let root_stdout = String::from_utf8_lossy(&root_output.stdout);
    let Some(active_window_hex) = parse_xprop_active_window_id(&root_stdout) else {
        return (Vec::new(), None);
    };

    let Ok(detail_output) = Command::new("xprop")
        .args([
            "-id",
            &active_window_hex,
            "_NET_WM_NAME",
            "WM_NAME",
            "WM_CLASS",
            "_NET_WM_PID",
        ])
        .output()
    else {
        return (Vec::new(), None);
    };
    if !detail_output.status.success() {
        return (Vec::new(), None);
    }

    let detail_stdout = String::from_utf8_lossy(&detail_output.stdout);
    let window_id = u64::from_str_radix(active_window_hex.trim_start_matches("0x"), 16).ok();
    let title = parse_xprop_quoted_value(&detail_stdout, "_NET_WM_NAME")
        .or_else(|| parse_xprop_quoted_value(&detail_stdout, "WM_NAME"))
        .unwrap_or_default();
    let app_id = parse_xprop_quoted_value(&detail_stdout, "WM_CLASS").unwrap_or_default();
    let pid = parse_xprop_numeric_value(&detail_stdout, "_NET_WM_PID");

    let snapshot = ActiveWindowSnapshot {
        window_id,
        title,
        app_id,
        pid,
        is_focused: true,
        compositor_name: X11_COMPOSITOR_NAME.to_string(),
    };
    (vec![snapshot.clone()], Some(snapshot))
}

fn parse_xprop_active_window_id(stdout_text: &str) -> Option<String> {
    let raw_id = stdout_text.split('#').nth(1)?.trim();
    let hex_token = raw_id.split_whitespace().next()?;
    if hex_token.is_empty() || hex_token == "0x0" {
        return None;
    }
    Some(hex_token.to_string())
}

fn line_matches_xprop_property(line: &str, property_name: &str) -> bool {
    let Some(remainder) = line.strip_prefix(property_name) else {
        return false;
    };
    remainder
        .chars()
        .next()
        .is_some_and(|next_char| matches!(next_char, '(' | '=' | ' ' | '\t'))
}

fn parse_xprop_quoted_value(stdout_text: &str, property_name: &str) -> Option<String> {
    for line in stdout_text.lines() {
        if !line_matches_xprop_property(line, property_name) {
            continue;
        }
        let Some((_, value_part)) = line.split_once('=') else {
            continue;
        };
        let mut quoted_tokens = parse_all_xprop_quoted_tokens(value_part);
        if quoted_tokens.is_empty() {
            return None;
        }
        if property_name == "WM_CLASS" && quoted_tokens.len() >= 2 {
            return Some(quoted_tokens.swap_remove(1));
        }
        return Some(quoted_tokens.remove(0));
    }
    None
}

fn parse_all_xprop_quoted_tokens(value_part: &str) -> Vec<String> {
    let mut quoted_tokens = Vec::new();
    let mut char_iterator = value_part.chars();

    while let Some(current_char) = char_iterator.next() {
        if current_char != '"' {
            continue;
        }
        let mut token_text = String::new();
        let mut is_closed = false;
        while let Some(inner_char) = char_iterator.next() {
            if inner_char == '\\' {
                if let Some(escaped_char) = char_iterator.next() {
                    token_text.push(escaped_char);
                } else {
                    token_text.push('\\');
                }
                continue;
            }
            if inner_char == '"' {
                is_closed = true;
                break;
            }
            token_text.push(inner_char);
        }
        if is_closed {
            quoted_tokens.push(token_text);
        }
    }

    quoted_tokens
}

fn parse_xprop_numeric_value(stdout_text: &str, property_name: &str) -> Option<u32> {
    for line in stdout_text.lines() {
        if !line_matches_xprop_property(line, property_name) {
            continue;
        }
        let Some((_, value_part)) = line.split_once('=') else {
            continue;
        };
        return value_part.trim().parse::<u32>().ok();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sway_tree_walk_accepts_xwayland_and_app_id_leaf_nodes_without_pid_and_skips_containers() {
        let sway_tree_json = serde_json::json!({
            "type": "root",
            "nodes": [
                {
                    "type": "workspace",
                    "name": "1",
                    "nodes": [
                        {
                            "type": "con",
                            "id": 100,
                            "name": "split-container",
                            "pid": null,
                            "window": null,
                            "app_id": null,
                            "nodes": [
                                {
                                    "type": "con",
                                    "id": 101,
                                    "name": "Here Comes the Horde",
                                    "pid": null,
                                    "window": 4194306,
                                    "app_id": null,
                                    "focused": true,
                                    "window_properties": {
                                        "class": "steam_app_2560650",
                                        "instance": "herecomesthehorde.exe"
                                    },
                                    "nodes": [],
                                    "floating_nodes": []
                                },
                                {
                                    "type": "con",
                                    "id": 102,
                                    "name": "Wayland Client Without PID",
                                    "pid": null,
                                    "window": null,
                                    "app_id": "org.example.Game",
                                    "focused": false,
                                    "nodes": [],
                                    "floating_nodes": []
                                }
                            ],
                            "floating_nodes": []
                        }
                    ],
                    "floating_nodes": [
                        {
                            "type": "floating_con",
                            "id": 103,
                            "name": "Floating Overlay",
                            "pid": null,
                            "window": null,
                            "app_id": null,
                            "focused": false,
                            "window_properties": {
                                "class": "overlay_tool"
                            },
                            "nodes": [],
                            "floating_nodes": []
                        }
                    ]
                }
            ]
        });

        let mut open_windows = Vec::new();
        let mut focused_window = None;
        collect_sway_nodes(&sway_tree_json, 0, &mut open_windows, &mut focused_window);

        assert_eq!(open_windows.len(), 3);
        assert_eq!(open_windows[0].window_id, Some(101));
        assert_eq!(open_windows[0].app_id, "steam_app_2560650");
        assert_eq!(open_windows[0].pid, None);
        assert!(open_windows[0].is_focused);

        assert_eq!(open_windows[1].window_id, Some(102));
        assert_eq!(open_windows[1].app_id, "org.example.Game");

        assert_eq!(open_windows[2].window_id, Some(103));
        assert_eq!(open_windows[2].app_id, "overlay_tool");

        assert_eq!(
            focused_window.as_ref().and_then(|window| window.window_id),
            Some(101)
        );
    }

    #[test]
    fn xprop_parser_unescapes_quotes_and_prefers_second_token_for_wm_class() {
        let xprop_output = concat!(
            "_NET_WM_NAME(UTF8_STRING) = \"My \\\"Quoted\\\" Game \\\\ Alpha\"\n",
            "WM_CLASS(STRING) = \"herecomesthehorde.exe\", \"steam_app_2560650\"\n",
            "_NET_WM_PID(CARDINAL) = 7742\n"
        );

        assert_eq!(
            parse_xprop_quoted_value(xprop_output, "_NET_WM_NAME").as_deref(),
            Some("My \"Quoted\" Game \\ Alpha")
        );
        assert_eq!(
            parse_xprop_quoted_value(xprop_output, "WM_CLASS").as_deref(),
            Some("steam_app_2560650")
        );
        assert_eq!(
            parse_xprop_numeric_value(xprop_output, "_NET_WM_PID"),
            Some(7742)
        );

        let single_wm_class_output = "WM_CLASS(STRING) = \"single_token_class\"\n";
        assert_eq!(
            parse_xprop_quoted_value(single_wm_class_output, "WM_CLASS").as_deref(),
            Some("single_token_class")
        );

        let escaped_wm_class_output =
            "WM_CLASS(STRING) = \"inst \\\"a\\\"\", \"Class \\\"B\\\"\"\n";
        assert_eq!(
            parse_xprop_quoted_value(escaped_wm_class_output, "WM_CLASS").as_deref(),
            Some("Class \"B\"")
        );
    }
}
