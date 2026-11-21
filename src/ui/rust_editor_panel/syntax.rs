use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{Color32, FontId, Galley, TextFormat, Ui};

use crate::ui::theme::palette;

const RUST_KEYWORDS: [&str; 37] = [
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use",
    "where", "while",
];

const RUST_SDK_TYPES: [&str; 35] = [
    "ScriptContext",
    "ScriptResult",
    "ScriptError",
    "GaussianRangeMs",
    "MouseButton",
    "KeyCode",
    "InputTrigger",
    "Duration",
    "Instant",
    "Ok",
    "Err",
    "Some",
    "None",
    "Option",
    "Result",
    "String",
    "Vec",
    "Self",
    "bool",
    "char",
    "str",
    "usize",
    "isize",
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "f32",
    "f64",
];

const RUST_NUMBER_SUFFIXES: [&str; 14] = [
    "usize", "isize", "u128", "i128", "u64", "i64", "u32", "i32", "u16", "i16", "f64", "f32", "u8",
    "i8",
];

/// Lexical category produced by the lightweight Rust tokenizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RustTokenKind {
    Comment,
    StringOrChar,
    Identifier,
    Number,
    Whitespace,
    Punctuation,
}

/// Builds a syntax-highlighted `LayoutJob` for Rust source code, shared by the editor and previews.
pub(crate) fn build_highlighted_rust_layout_job(
    source_text: &str,
    mono_font: &FontId,
    line_height_px: f32,
) -> LayoutJob {
    let mut layout_job = LayoutJob::default();
    layout_job.wrap.max_width = f32::INFINITY;
    layout_job.keep_trailing_whitespace = true;

    let mut cursor_byte: usize = 0;
    while cursor_byte < source_text.len() {
        let remaining_slice = &source_text[cursor_byte..];
        let (token_len_bytes, token_kind) = scan_rust_token(remaining_slice);
        if token_len_bytes == 0 {
            break;
        }
        let token_text = &remaining_slice[..token_len_bytes];
        let after_token_slice = &remaining_slice[token_len_bytes..];
        let text_color = match token_kind {
            RustTokenKind::Comment => palette().syntax_comment,
            RustTokenKind::StringOrChar => palette().syntax_string,
            RustTokenKind::Identifier => classify_identifier_color(token_text, after_token_slice),
            RustTokenKind::Number => palette().syntax_number,
            RustTokenKind::Whitespace | RustTokenKind::Punctuation => palette().text_primary,
        };
        layout_job.append(
            token_text,
            0.0,
            TextFormat {
                font_id: mono_font.clone(),
                color: text_color,
                line_height: Some(line_height_px),
                ..Default::default()
            },
        );
        cursor_byte = cursor_byte.saturating_add(token_len_bytes);
    }
    layout_job
}

/// Lays out syntax-highlighted Rust source code into a single-line-wrapped `Galley`.
pub(crate) fn layout_highlighted_rust_source(
    ui: &Ui,
    source_text: &str,
    mono_font: &FontId,
    line_height_px: f32,
) -> Arc<Galley> {
    let layout_job = build_highlighted_rust_layout_job(source_text, mono_font, line_height_px);
    ui.painter().layout_job(layout_job)
}

/// Scans the next Rust token from `remaining_slice` and returns `(byte_length, token_kind)`.
pub(super) fn scan_rust_token(remaining_slice: &str) -> (usize, RustTokenKind) {
    let Some(first_character) = remaining_slice.chars().next() else {
        return (0, RustTokenKind::Whitespace);
    };
    if remaining_slice.starts_with("//") {
        return (
            find_line_end_offset_bytes(remaining_slice),
            RustTokenKind::Comment,
        );
    }
    if remaining_slice.starts_with("/*") {
        return (
            find_block_comment_end_offset_bytes(remaining_slice),
            RustTokenKind::Comment,
        );
    }
    if let Some(raw_len_bytes) = try_match_raw_string_len_bytes(remaining_slice) {
        return (raw_len_bytes, RustTokenKind::StringOrChar);
    }
    if first_character == '"' {
        return (
            find_quoted_string_end_offset_bytes(remaining_slice, 0),
            RustTokenKind::StringOrChar,
        );
    }
    if (remaining_slice.starts_with("b\"") || remaining_slice.starts_with("c\""))
        && remaining_slice.len() >= 2
    {
        return (
            find_quoted_string_end_offset_bytes(remaining_slice, 1),
            RustTokenKind::StringOrChar,
        );
    }
    if let Some(char_len_bytes) = try_match_char_literal_len_bytes(remaining_slice) {
        return (char_len_bytes, RustTokenKind::StringOrChar);
    }
    if first_character.is_ascii_alphabetic() || first_character == '_' {
        return (
            find_identifier_end_offset_bytes(remaining_slice),
            RustTokenKind::Identifier,
        );
    }
    if first_character.is_ascii_digit() {
        return (
            find_number_end_offset_bytes(remaining_slice),
            RustTokenKind::Number,
        );
    }
    if first_character.is_whitespace() {
        let whitespace_len_bytes = remaining_slice
            .find(|character: char| !character.is_whitespace())
            .unwrap_or(remaining_slice.len());
        return (whitespace_len_bytes, RustTokenKind::Whitespace);
    }
    (first_character.len_utf8(), RustTokenKind::Punctuation)
}

fn find_line_end_offset_bytes(remaining_slice: &str) -> usize {
    remaining_slice.find('\n').unwrap_or(remaining_slice.len())
}

fn find_block_comment_end_offset_bytes(remaining_slice: &str) -> usize {
    let bytes = remaining_slice.as_bytes();
    let mut scan_byte: usize = 2;
    let mut comment_depth: usize = 1;
    while scan_byte < bytes.len() {
        if bytes[scan_byte..].starts_with(b"/*") {
            comment_depth = comment_depth.saturating_add(1);
            scan_byte = scan_byte.saturating_add(2);
            continue;
        }
        if bytes[scan_byte..].starts_with(b"*/") {
            comment_depth = comment_depth.saturating_sub(1);
            scan_byte = scan_byte.saturating_add(2);
            if comment_depth == 0 {
                return scan_byte;
            }
            continue;
        }
        scan_byte = scan_byte.saturating_add(1);
    }
    remaining_slice.len()
}

fn try_match_raw_string_len_bytes(remaining_slice: &str) -> Option<usize> {
    let bytes = remaining_slice.as_bytes();
    let prefix_len_bytes = if bytes.starts_with(b"br") || bytes.starts_with(b"cr") {
        2
    } else if bytes.starts_with(b"r") {
        1
    } else {
        return None;
    };

    let mut cursor_byte = prefix_len_bytes;
    let mut hash_count: usize = 0;
    while cursor_byte < bytes.len() && bytes[cursor_byte] == b'#' {
        hash_count = hash_count.saturating_add(1);
        cursor_byte = cursor_byte.saturating_add(1);
    }
    if cursor_byte >= bytes.len() || bytes[cursor_byte] != b'"' {
        return None;
    }
    cursor_byte = cursor_byte.saturating_add(1);

    while cursor_byte < bytes.len() {
        if bytes[cursor_byte] == b'"' {
            let after_quote_byte = cursor_byte.saturating_add(1);
            let close_end_byte = after_quote_byte.saturating_add(hash_count);
            if close_end_byte <= bytes.len()
                && bytes[after_quote_byte..close_end_byte]
                    .iter()
                    .all(|byte| *byte == b'#')
            {
                return Some(close_end_byte);
            }
        }
        cursor_byte = cursor_byte.saturating_add(1);
    }
    Some(remaining_slice.len())
}

fn find_quoted_string_end_offset_bytes(
    remaining_slice: &str,
    opening_quote_offset_bytes: usize,
) -> usize {
    let content_start_byte = opening_quote_offset_bytes.saturating_add(1);
    let mut is_escaped = false;
    for (relative_byte, character) in remaining_slice[content_start_byte..].char_indices() {
        if is_escaped {
            is_escaped = false;
            continue;
        }
        if character == '\\' {
            is_escaped = true;
            continue;
        }
        if character == '"' {
            return content_start_byte
                .saturating_add(relative_byte)
                .saturating_add(1);
        }
    }
    remaining_slice.len()
}

fn try_match_char_literal_len_bytes(remaining_slice: &str) -> Option<usize> {
    let quote_offset_bytes: usize = if remaining_slice.starts_with("b'") {
        1
    } else if remaining_slice.starts_with('\'') {
        0
    } else {
        return None;
    };

    let inner_start_byte = quote_offset_bytes.saturating_add(1);
    let inner_slice = remaining_slice.get(inner_start_byte..)?;
    if inner_slice.starts_with('\\') {
        let closing_quote_relative_byte = match_escaped_char_closing_quote(inner_slice)?;
        return Some(
            inner_start_byte
                .saturating_add(closing_quote_relative_byte)
                .saturating_add(1),
        );
    }

    let first_inner_char = inner_slice.chars().next()?;
    if first_inner_char == '\'' || first_inner_char == '\n' || first_inner_char == '\r' {
        return None;
    }
    let closing_quote_byte = inner_start_byte.saturating_add(first_inner_char.len_utf8());
    if remaining_slice.as_bytes().get(closing_quote_byte) == Some(&b'\'') {
        return Some(closing_quote_byte.saturating_add(1));
    }
    None
}

fn match_escaped_char_closing_quote(inner_slice: &str) -> Option<usize> {
    let mut inner_chars = inner_slice.char_indices();
    let _ = inner_chars.next()?;
    let (_, escape_code) = inner_chars.next()?;
    if escape_code == '\n' || escape_code == '\r' {
        return None;
    }
    match escape_code {
        'x' => inner_chars
            .nth(2)
            .and_then(|(byte_offset, closing_char)| (closing_char == '\'').then_some(byte_offset)),
        'u' => {
            let (_, open_brace) = inner_chars.next()?;
            if open_brace != '{' {
                return None;
            }
            let mut has_closing_brace = false;
            for (_, candidate_char) in inner_chars.by_ref() {
                if candidate_char == '}' {
                    has_closing_brace = true;
                    break;
                }
                if !candidate_char.is_ascii_hexdigit() && candidate_char != '_' {
                    return None;
                }
            }
            if !has_closing_brace {
                return None;
            }
            inner_chars.next().and_then(|(byte_offset, closing_char)| {
                (closing_char == '\'').then_some(byte_offset)
            })
        }
        _ => inner_chars
            .next()
            .and_then(|(byte_offset, closing_char)| (closing_char == '\'').then_some(byte_offset)),
    }
}

fn find_identifier_end_offset_bytes(remaining_slice: &str) -> usize {
    for (byte_offset, character) in remaining_slice.char_indices() {
        if !(character.is_ascii_alphanumeric() || character == '_') {
            return byte_offset;
        }
    }
    remaining_slice.len()
}

fn find_number_end_offset_bytes(remaining_slice: &str) -> usize {
    let bytes = remaining_slice.as_bytes();
    if let Some(radix_end_byte) = scan_radix_integer_end_bytes(bytes) {
        return consume_optional_number_suffix(remaining_slice, radix_end_byte);
    }

    let mut cursor_byte: usize = 0;
    let mut has_decimal_point = false;
    while cursor_byte < bytes.len() {
        let current_byte = bytes[cursor_byte];
        if current_byte.is_ascii_digit() || current_byte == b'_' {
            cursor_byte = cursor_byte.saturating_add(1);
            continue;
        }
        if current_byte == b'.' && !has_decimal_point && !is_range_or_method_dot(bytes, cursor_byte)
        {
            has_decimal_point = true;
            cursor_byte = cursor_byte.saturating_add(1);
            continue;
        }
        if (current_byte == b'e' || current_byte == b'E')
            && let Some(exponent_end_byte) = scan_exponent_end_bytes(bytes, cursor_byte)
        {
            cursor_byte = exponent_end_byte;
            break;
        }
        break;
    }
    consume_optional_number_suffix(remaining_slice, cursor_byte)
}

fn scan_radix_integer_end_bytes(bytes: &[u8]) -> Option<usize> {
    if bytes.starts_with(b"0x") || bytes.starts_with(b"0X") {
        let mut cursor_byte: usize = 2;
        while cursor_byte < bytes.len()
            && (bytes[cursor_byte].is_ascii_hexdigit() || bytes[cursor_byte] == b'_')
        {
            cursor_byte = cursor_byte.saturating_add(1);
        }
        return Some(cursor_byte);
    }
    if bytes.starts_with(b"0b") || bytes.starts_with(b"0B") {
        let mut cursor_byte: usize = 2;
        while cursor_byte < bytes.len()
            && (bytes[cursor_byte] == b'0'
                || bytes[cursor_byte] == b'1'
                || bytes[cursor_byte] == b'_')
        {
            cursor_byte = cursor_byte.saturating_add(1);
        }
        return Some(cursor_byte);
    }
    if bytes.starts_with(b"0o") || bytes.starts_with(b"0O") {
        let mut cursor_byte: usize = 2;
        while cursor_byte < bytes.len()
            && ((b'0'..=b'7').contains(&bytes[cursor_byte]) || bytes[cursor_byte] == b'_')
        {
            cursor_byte = cursor_byte.saturating_add(1);
        }
        return Some(cursor_byte);
    }
    None
}

fn is_range_or_method_dot(bytes: &[u8], dot_byte_offset: usize) -> bool {
    bytes
        .get(dot_byte_offset.saturating_add(1))
        .copied()
        .is_some_and(|next_byte| {
            next_byte == b'.' || next_byte.is_ascii_alphabetic() || next_byte == b'_'
        })
}

fn scan_exponent_end_bytes(bytes: &[u8], exponent_marker_byte: usize) -> Option<usize> {
    let mut cursor_byte = exponent_marker_byte.saturating_add(1);
    if matches!(bytes.get(cursor_byte), Some(b'+' | b'-')) {
        cursor_byte = cursor_byte.saturating_add(1);
    }
    let digits_start_byte = cursor_byte;
    while cursor_byte < bytes.len()
        && (bytes[cursor_byte].is_ascii_digit() || bytes[cursor_byte] == b'_')
    {
        cursor_byte = cursor_byte.saturating_add(1);
    }
    (cursor_byte > digits_start_byte).then_some(cursor_byte)
}

fn consume_optional_number_suffix(remaining_slice: &str, number_end_byte: usize) -> usize {
    let suffix_slice = &remaining_slice[number_end_byte..];
    for suffix in RUST_NUMBER_SUFFIXES {
        if let Some(after_suffix) = suffix_slice.strip_prefix(suffix) {
            let is_boundary = after_suffix
                .chars()
                .next()
                .is_none_or(|next_char| !(next_char.is_ascii_alphanumeric() || next_char == '_'));
            if is_boundary {
                return number_end_byte.saturating_add(suffix.len());
            }
        }
    }
    number_end_byte
}

fn classify_identifier_color(identifier: &str, after_identifier: &str) -> Color32 {
    if RUST_KEYWORDS.contains(&identifier) {
        return palette().syntax_keyword;
    }
    if RUST_SDK_TYPES.contains(&identifier) {
        return palette().syntax_type;
    }
    if after_identifier.starts_with('!') && !after_identifier.starts_with("!=") {
        return palette().syntax_macro;
    }
    if after_identifier.starts_with('(') {
        return palette().syntax_function;
    }
    palette().text_primary
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect_tokens(source: &str) -> Vec<(&str, RustTokenKind)> {
        let mut tokens = Vec::new();
        let mut cursor_byte: usize = 0;
        while cursor_byte < source.len() {
            let remaining = &source[cursor_byte..];
            let (token_len_bytes, token_kind) = scan_rust_token(remaining);
            assert!(token_len_bytes > 0);
            tokens.push((&remaining[..token_len_bytes], token_kind));
            cursor_byte = cursor_byte.saturating_add(token_len_bytes);
        }
        tokens
    }

    #[test]
    fn lexer_handles_block_comments_raw_strings_char_literals_and_ranges() {
        let source = r##"/* outer /* inner */ end */ let quote = '"'; let raw = r#"hi "there""#; for index in 0..10 { let hex = 0xFF_u32; }"##;
        let tokens = collect_tokens(source);
        assert_eq!(
            tokens[0],
            ("/* outer /* inner */ end */", RustTokenKind::Comment)
        );
        assert!(tokens.contains(&("'\"'", RustTokenKind::StringOrChar)));
        assert!(tokens.contains(&(r##"r#"hi "there""#"##, RustTokenKind::StringOrChar)));
        assert!(tokens.contains(&("0", RustTokenKind::Number)));
        assert!(tokens.contains(&("10", RustTokenKind::Number)));
        assert!(tokens.contains(&("0xFF_u32", RustTokenKind::Number)));
    }

    #[test]
    fn lexer_preserves_lifetimes_and_classifies_added_keywords_and_types() {
        let tokens = collect_tokens("fn demo<'static>(flag: bool) -> Result<usize, ScriptError>");
        assert!(
            !tokens
                .iter()
                .any(|(_, kind)| *kind == RustTokenKind::StringOrChar)
        );
        assert_eq!(
            classify_identifier_color("async", " "),
            palette().syntax_keyword
        );
        assert_eq!(
            classify_identifier_color("await", ";"),
            palette().syntax_keyword
        );
        assert_eq!(
            classify_identifier_color("move", " "),
            palette().syntax_keyword
        );
        assert_eq!(
            classify_identifier_color("trait", " "),
            palette().syntax_keyword
        );
        assert_eq!(
            classify_identifier_color("type", " "),
            palette().syntax_keyword
        );
        assert_eq!(
            classify_identifier_color("unsafe", " "),
            palette().syntax_keyword
        );
        assert_eq!(
            classify_identifier_color("Self", "::"),
            palette().syntax_type
        );
        assert_eq!(
            classify_identifier_color("bool", ","),
            palette().syntax_type
        );
        assert_eq!(
            classify_identifier_color("usize", ")"),
            palette().syntax_type
        );
        assert_eq!(
            classify_identifier_color("ScriptError", ">"),
            palette().syntax_type
        );
    }

    #[test]
    fn classifier_highlights_macros_and_functions_without_miscoloring_not_equal_or_keywords() {
        assert_eq!(
            classify_identifier_color("println", "!(\"hi\")"),
            palette().syntax_macro
        );
        assert_eq!(
            classify_identifier_color("vec", "![1, 2]"),
            palette().syntax_macro
        );
        assert_eq!(
            classify_identifier_color("flag", "!= 0"),
            palette().text_primary
        );
        assert_eq!(
            classify_identifier_color("run_script", "(script_context)"),
            palette().syntax_function
        );
        assert_eq!(
            classify_identifier_color("mouse_click", "(MouseButton::Left, 12)"),
            palette().syntax_function
        );
        assert_eq!(
            classify_identifier_color("if", "(ready)"),
            palette().syntax_keyword
        );
        assert_eq!(
            classify_identifier_color("Some", "(42)"),
            palette().syntax_type
        );

        let sample = "fn run_script() { println!(\"ok\"); if flag!=0 { helper(); } }";
        let job = build_highlighted_rust_layout_job(sample, &FontId::monospace(13.0), 18.0);
        let section_color = |target: &str| {
            let offset = job.text.find(target)?;
            job.sections
                .iter()
                .find(|section| {
                    section.byte_range.start.0 <= offset && offset < section.byte_range.end.0
                })
                .map(|section| section.format.color)
        };
        assert_eq!(section_color("run_script"), Some(palette().syntax_function));
        assert_eq!(section_color("println"), Some(palette().syntax_macro));
        assert_eq!(section_color("flag"), Some(palette().text_primary));
        assert_eq!(section_color("helper"), Some(palette().syntax_function));
    }
}
