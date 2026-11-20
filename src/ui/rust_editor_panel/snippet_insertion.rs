use egui::text::{CCursor, CCursorRange};
use egui::{Id, TextEdit};

use crate::models::ScriptDocument;

use super::syntax::{RustTokenKind, scan_rust_token};

const RUST_INDENT_STEP_SPACES: usize = 4;
const DEFAULT_LOOP_BODY_INDENT_SPACES: usize = 8;

/// Returns the deterministic global `Id` for the Rust source `TextEdit` widget.
pub(super) fn rust_source_text_edit_id(script_id: &str) -> Id {
    Id::unique(("clickforge_rust_source_input", script_id))
}

/// Returns the deterministic `Id` tracking the starter-template overwrite confirmation arm state.
pub(super) fn rust_starter_confirm_id(script_id: &str) -> Id {
    Id::unique(("rust_starter_template_confirm_at", script_id))
}

/// Clears any pending starter-template overwrite confirmation state for `confirm_id`.
pub(super) fn clear_starter_confirm_state(egui_context: &egui::Context, confirm_id: Id) {
    egui_context.data_mut(|data| data.remove::<f64>(confirm_id));
}

/// Inserts a Rust snippet fragment at the active cursor or inside the main `while` loop,
/// or replaces the full buffer when `is_full_script` is true.
pub fn insert_rust_snippet_into_editor(
    egui_context: &egui::Context,
    script: &mut ScriptDocument,
    snippet_code: &str,
    is_full_script: bool,
) -> bool {
    let trimmed_snippet = snippet_code.trim_matches('\n');
    if trimmed_snippet.trim().is_empty() {
        return false;
    }

    let editor_id = rust_source_text_edit_id(script.id.as_str());
    let starter_confirm_id = rust_starter_confirm_id(script.id.as_str());
    clear_starter_confirm_state(egui_context, starter_confirm_id);

    if is_full_script {
        script.rust_source = trimmed_snippet.to_string();
        if let Some(mut editor_state) = TextEdit::load_state(egui_context, editor_id) {
            editor_state.cursor.set_char_range(None);
            TextEdit::store_state(egui_context, editor_id, editor_state);
        }
        return true;
    }

    let loaded_state = TextEdit::load_state(egui_context, editor_id);
    let cursor_char_range = loaded_state
        .as_ref()
        .and_then(|state| state.cursor.char_range())
        .map(|range| range.as_sorted_char_range());

    let inserted_end_char_index = if let Some(char_range) = cursor_char_range {
        insert_fragment_at_char_range(
            &mut script.rust_source,
            trimmed_snippet,
            char_range.start.into(),
            char_range.end.into(),
        )
    } else {
        insert_fragment_into_loop_body(&mut script.rust_source, trimmed_snippet)
    };

    if let Some(mut editor_state) = loaded_state {
        let updated_cursor = CCursor::new(inserted_end_char_index);
        editor_state
            .cursor
            .set_char_range(Some(CCursorRange::one(updated_cursor)));
        TextEdit::store_state(egui_context, editor_id, editor_state);
    }
    true
}

fn insert_fragment_at_char_range(
    rust_source: &mut String,
    fragment_code: &str,
    start_char_index: usize,
    end_char_index: usize,
) -> usize {
    let start_byte = char_index_to_byte_offset(rust_source, start_char_index);
    let end_byte = char_index_to_byte_offset(rust_source, end_char_index).max(start_byte);
    let line_start_byte = rust_source[..start_byte]
        .rfind('\n')
        .map_or(0, |newline_byte| newline_byte.saturating_add(1));
    let prefix_before_cursor = &rust_source[line_start_byte..start_byte];
    let base_indent = extract_leading_horizontal_whitespace(&rust_source[line_start_byte..]);
    let indented_fragment = reindent_code_block(fragment_code, &base_indent);

    let after_selection = &rust_source[end_byte..];
    let needs_trailing_newline = !after_selection.is_empty() && !after_selection.starts_with('\n');

    let (replace_start_byte, replacement_text) = if prefix_before_cursor.trim().is_empty() {
        let mut block_text = indented_fragment;
        if needs_trailing_newline {
            block_text.push('\n');
            block_text.push_str(&base_indent);
        }
        (line_start_byte, block_text)
    } else {
        let mut block_text = String::with_capacity(indented_fragment.len().saturating_add(2));
        block_text.push('\n');
        block_text.push_str(&indented_fragment);
        if needs_trailing_newline {
            block_text.push('\n');
        }
        (start_byte, block_text)
    };

    let new_cursor_byte = replace_start_byte.saturating_add(replacement_text.len());
    rust_source.replace_range(replace_start_byte..end_byte, &replacement_text);
    byte_offset_to_char_index(rust_source, new_cursor_byte)
}

fn insert_fragment_into_loop_body(rust_source: &mut String, fragment_code: &str) -> usize {
    if let Some((insert_byte, indent_spaces)) = find_while_loop_insertion_point(rust_source) {
        return insert_indented_block_at_line_boundary(
            rust_source,
            insert_byte,
            indent_spaces,
            fragment_code,
        );
    }
    if let Some((insert_byte, indent_spaces)) = find_run_script_insertion_point(rust_source) {
        return insert_indented_block_at_line_boundary(
            rust_source,
            insert_byte,
            indent_spaces,
            fragment_code,
        );
    }

    let indent_string = " ".repeat(RUST_INDENT_STEP_SPACES);
    let indented_block = reindent_code_block(fragment_code, &indent_string);
    if !rust_source.is_empty() && !rust_source.ends_with('\n') {
        rust_source.push('\n');
    }
    rust_source.push_str(&indented_block);
    rust_source.push('\n');
    rust_source.chars().count()
}

fn insert_indented_block_at_line_boundary(
    rust_source: &mut String,
    insert_byte: usize,
    indent_spaces: usize,
    fragment_code: &str,
) -> usize {
    let indent_string = " ".repeat(indent_spaces);
    let mut insertion_text = reindent_code_block(fragment_code, &indent_string);
    insertion_text.push('\n');
    let cursor_end_byte = insert_byte.saturating_add(insertion_text.len());
    rust_source.insert_str(insert_byte, &insertion_text);
    byte_offset_to_char_index(rust_source, cursor_end_byte)
}

fn find_while_loop_insertion_point(source_text: &str) -> Option<(usize, usize)> {
    let mut cursor_byte: usize = 0;
    while cursor_byte < source_text.len() {
        let remaining_slice = &source_text[cursor_byte..];
        let (token_len_bytes, token_kind) = scan_rust_token(remaining_slice);
        if token_len_bytes == 0 {
            break;
        }
        let token_text = &remaining_slice[..token_len_bytes];
        if token_kind == RustTokenKind::Identifier && token_text == "while" {
            let header_start_byte = cursor_byte.saturating_add(token_len_bytes);
            if let Some(open_brace_byte) =
                find_header_open_brace_containing(source_text, header_start_byte, "should_stop")
                && let Some(close_brace_byte) =
                    find_matching_closing_brace(source_text, open_brace_byte)
            {
                let close_line_start_byte = source_text[..close_brace_byte]
                    .rfind('\n')
                    .map_or(0, |newline_byte| newline_byte.saturating_add(1));
                let closing_indent_spaces =
                    count_leading_spaces(&source_text[close_line_start_byte..close_brace_byte]);
                let body_indent_spaces = if closing_indent_spaces > 0 {
                    closing_indent_spaces.saturating_add(RUST_INDENT_STEP_SPACES)
                } else {
                    DEFAULT_LOOP_BODY_INDENT_SPACES
                };
                return Some((close_line_start_byte, body_indent_spaces));
            }
        }
        cursor_byte = cursor_byte.saturating_add(token_len_bytes);
    }
    None
}

fn find_run_script_insertion_point(source_text: &str) -> Option<(usize, usize)> {
    let mut cursor_byte: usize = 0;
    let mut saw_fn_keyword = false;
    while cursor_byte < source_text.len() {
        let remaining_slice = &source_text[cursor_byte..];
        let (token_len_bytes, token_kind) = scan_rust_token(remaining_slice);
        if token_len_bytes == 0 {
            break;
        }
        let token_text = &remaining_slice[..token_len_bytes];
        if token_kind == RustTokenKind::Identifier {
            if token_text == "fn" {
                saw_fn_keyword = true;
            } else if saw_fn_keyword && token_text == "run_script" {
                let header_start_byte = cursor_byte.saturating_add(token_len_bytes);
                let open_brace_byte =
                    find_header_open_brace_containing(source_text, header_start_byte, "")?;
                let close_brace_byte = find_matching_closing_brace(source_text, open_brace_byte)?;
                let insert_line_start_byte =
                    find_top_level_ok_return_line(source_text, open_brace_byte, close_brace_byte)
                        .unwrap_or_else(|| {
                            source_text[..close_brace_byte]
                                .rfind('\n')
                                .map_or(0, |newline_byte| newline_byte.saturating_add(1))
                        });
                return Some((insert_line_start_byte, RUST_INDENT_STEP_SPACES));
            } else {
                saw_fn_keyword = false;
            }
        } else if token_kind != RustTokenKind::Whitespace && token_kind != RustTokenKind::Comment {
            saw_fn_keyword = false;
        }
        cursor_byte = cursor_byte.saturating_add(token_len_bytes);
    }
    None
}

fn find_header_open_brace_containing(
    source_text: &str,
    start_byte: usize,
    required_identifier: &str,
) -> Option<usize> {
    let mut cursor_byte = start_byte;
    let mut has_required_identifier = required_identifier.is_empty();
    while cursor_byte < source_text.len() {
        let remaining_slice = &source_text[cursor_byte..];
        let (token_len_bytes, token_kind) = scan_rust_token(remaining_slice);
        if token_len_bytes == 0 {
            break;
        }
        let token_text = &remaining_slice[..token_len_bytes];
        if token_kind == RustTokenKind::Identifier && token_text == required_identifier {
            has_required_identifier = true;
        } else if token_kind == RustTokenKind::Punctuation {
            if token_text == "{" {
                return has_required_identifier.then_some(cursor_byte);
            }
            if token_text == ";" {
                return None;
            }
        }
        cursor_byte = cursor_byte.saturating_add(token_len_bytes);
    }
    None
}

fn find_matching_closing_brace(source_text: &str, open_brace_byte: usize) -> Option<usize> {
    let mut cursor_byte = open_brace_byte.saturating_add(1);
    let mut brace_depth: usize = 1;
    while cursor_byte < source_text.len() {
        let remaining_slice = &source_text[cursor_byte..];
        let (token_len_bytes, token_kind) = scan_rust_token(remaining_slice);
        if token_len_bytes == 0 {
            break;
        }
        if token_kind == RustTokenKind::Punctuation {
            let token_text = &remaining_slice[..token_len_bytes];
            if token_text == "{" {
                brace_depth = brace_depth.saturating_add(1);
            } else if token_text == "}" {
                brace_depth = brace_depth.saturating_sub(1);
                if brace_depth == 0 {
                    return Some(cursor_byte);
                }
            }
        }
        cursor_byte = cursor_byte.saturating_add(token_len_bytes);
    }
    None
}

fn find_top_level_ok_return_line(
    source_text: &str,
    open_brace_byte: usize,
    close_brace_byte: usize,
) -> Option<usize> {
    let mut cursor_byte = open_brace_byte.saturating_add(1);
    let mut nested_depth: usize = 0;
    let mut last_ok_line_start_byte: Option<usize> = None;
    while cursor_byte < close_brace_byte {
        let remaining_slice = &source_text[cursor_byte..close_brace_byte];
        let (token_len_bytes, token_kind) = scan_rust_token(remaining_slice);
        if token_len_bytes == 0 {
            break;
        }
        let token_text = &remaining_slice[..token_len_bytes];
        if token_kind == RustTokenKind::Punctuation {
            if token_text == "{" {
                nested_depth = nested_depth.saturating_add(1);
            } else if token_text == "}" {
                nested_depth = nested_depth.saturating_sub(1);
            }
        } else if nested_depth == 0
            && token_kind == RustTokenKind::Identifier
            && token_text == "Ok"
            && remaining_slice.starts_with("Ok(())")
        {
            let line_start_byte = source_text[..cursor_byte]
                .rfind('\n')
                .map_or(0, |newline_byte| newline_byte.saturating_add(1));
            last_ok_line_start_byte = Some(line_start_byte);
        }
        cursor_byte = cursor_byte.saturating_add(token_len_bytes);
    }
    last_ok_line_start_byte
}

fn reindent_code_block(code_block: &str, indent_prefix: &str) -> String {
    let lines: Vec<&str> = code_block.split('\n').collect();
    let mut indented_lines = Vec::with_capacity(lines.len());
    for line_text in lines {
        if line_text.trim().is_empty() {
            indented_lines.push(String::new());
        } else {
            indented_lines.push(format!("{indent_prefix}{line_text}"));
        }
    }
    indented_lines.join("\n")
}

fn extract_leading_horizontal_whitespace(line_slice: &str) -> String {
    line_slice
        .chars()
        .take_while(|character| *character == ' ' || *character == '\t')
        .collect()
}

fn count_leading_spaces(line_slice: &str) -> usize {
    line_slice
        .chars()
        .take_while(|character| *character == ' ')
        .count()
}

fn char_index_to_byte_offset(text: &str, target_char_index: usize) -> usize {
    text.char_indices()
        .nth(target_char_index)
        .map_or(text.len(), |(byte_offset, _)| byte_offset)
}

fn byte_offset_to_char_index(text: &str, target_byte_offset: usize) -> usize {
    let clamped_byte = target_byte_offset.min(text.len());
    text[..clamped_byte].chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfocused_fragment_inserts_inside_while_loop_with_eight_space_indent() {
        let mut source = ScriptDocument::default_rust_starter_source();
        let fragment = "script_context.mouse_click(MouseButton::Left, 12)?;";
        let _ = insert_fragment_into_loop_body(&mut source, fragment);

        let expected_line =
            "        script_context.mouse_click(MouseButton::Left, 12)?;\n    }\n    Ok(())";
        assert!(
            source.contains(expected_line),
            "unexpected source after insertion:\n{source}"
        );
    }

    #[test]
    fn cursor_fragment_insertion_preserves_line_indentation() {
        let mut source = "fn run_script() {\n    let count = 0;\n}\n".to_string();
        let cursor_char = source.find("let count = 0;").unwrap_or(0) + "let count = 0;".len();
        let _ =
            insert_fragment_at_char_range(&mut source, "let next = 1;", cursor_char, cursor_char);
        assert_eq!(
            source,
            "fn run_script() {\n    let count = 0;\n    let next = 1;\n}\n"
        );
    }
}
