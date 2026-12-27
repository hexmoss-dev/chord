use super::*;

#[test]
fn detects_rust_markdown_makefile_and_plain_text() {
    let rust = SyntectHighlighter::for_document(Some(Path::new("main.rs")), None);
    assert_eq!(rust.syntax_name(), "Rust");
    assert!(!rust.is_makefile());

    let markdown = SyntectHighlighter::for_document(Some(Path::new("README.md")), None);
    assert_eq!(markdown.syntax_name(), "Markdown");

    let makefile = SyntectHighlighter::for_document(Some(Path::new("Makefile")), None);
    assert!(makefile.is_makefile());

    let mk = SyntectHighlighter::for_document(Some(Path::new("rules.mk")), None);
    assert!(mk.is_makefile());

    let plain = SyntectHighlighter::for_document(Some(Path::new("notes.unknownext")), None);
    assert_eq!(plain.syntax_name(), "Plain Text");
}

#[test]
fn highlights_rust_markdown_makefile_and_plain_text_spans() {
    let rust = SyntectHighlighter::for_document(Some(Path::new("lib.rs")), None);
    let dark_spans = rust.highlight_line(0, "pub fn answer() -> u32 { 42 }", true);
    let light_spans = rust.highlight_line(0, "pub fn answer() -> u32 { 42 }", false);
    assert_ne!(dark_spans, Vec::new());
    assert_ne!(light_spans, Vec::new());
    assert_ne!(dark_spans, light_spans);

    let markdown = SyntectHighlighter::for_document(Some(Path::new("doc.md")), None);
    let md_spans = markdown.highlight_line(0, "# Heading with **bold**", true);
    assert_ne!(md_spans, Vec::new());

    let makefile = SyntectHighlighter::for_document(Some(Path::new("Makefile")), None);
    let make_spans = makefile.highlight_line(0, "all: build", true);
    assert_ne!(make_spans, Vec::new());

    let plain = SyntectHighlighter::for_document(None, Some("plain words"));
    let plain_spans = plain.highlight_line(0, "plain words", true);
    assert_eq!(plain_spans, Vec::new());
}

#[test]
fn multiline_block_comment_updates_downstream_lines_and_bumps_generation() {
    let mut buffer = CodeBuffer::from_str("let a = 1;\nlet b = 2;\nlet c = 3;");
    let rust = SyntectHighlighter::for_document(Some(Path::new("test.rs")), None);

    rust.prepare(&buffer, 0..3, true);
    let before = rust.highlight_line(1, buffer.line(1).unwrap(), true);
    let gen_before = rust.generation();

    buffer.set_cursor(0, 0);
    buffer.insert("/* ");
    rust.prepare(&buffer, 0..3, true);
    let after = rust.highlight_line(1, buffer.line(1).unwrap(), true);

    assert!(rust.generation() > gen_before);
    assert_ne!(before, after);
}

#[test]
fn detects_syntax_from_shebang_first_line() {
    let script =
        SyntectHighlighter::for_document(Some(Path::new("deploy")), Some("#!/usr/bin/env bash"));
    assert!(
        script.syntax_name().contains("Bourne Again Shell")
            || script.syntax_name().contains("Bash"),
        "unexpected syntax {}",
        script.syntax_name()
    );
}

#[test]
fn scrolling_up_and_down_preserves_checkpoints_without_bumping_generation() {
    use std::fmt::Write;
    let mut source = String::new();
    for idx in 0..300 {
        let _ = writeln!(source, "pub fn item_{idx}(x: i32) -> i32 {{ x + {idx} }}");
    }
    let buffer = CodeBuffer::from_str(&source);
    let rust = SyntectHighlighter::for_document(Some(Path::new("big.rs")), None);

    rust.prepare(&buffer, 240..280, true);
    let gen_after_down = rust.generation();
    let checkpoints_deep = rust.cache.borrow().checkpoints.len();
    assert!(checkpoints_deep >= 16);

    rust.prepare(&buffer, 16..56, true);
    assert_eq!(rust.generation(), gen_after_down);
    assert_eq!(rust.cache.borrow().checkpoints.len(), checkpoints_deep);

    rust.prepare(&buffer, 240..280, true);
    assert_eq!(rust.generation(), gen_after_down);
    assert_ne!(
        rust.highlight_line(250, buffer.line(250).unwrap(), true),
        Vec::new()
    );
}

#[test]
fn single_line_edit_without_multiline_effect_keeps_generation_stable() {
    let mut buffer = CodeBuffer::from_str("let a = 1;\nlet b = 2;\nlet c = 3;");
    let rust = SyntectHighlighter::for_document(Some(Path::new("edit.rs")), None);

    rust.prepare(&buffer, 0..3, true);
    let gen_before = rust.generation();

    buffer.set_cursor(0, 9);
    buffer.insert("0");
    rust.prepare(&buffer, 0..3, true);
    assert_eq!(rust.generation(), gen_before);
}

fn assert_window_matches_cold(
    hl: &SyntectHighlighter,
    buffer: &CodeBuffer,
    window: Range<usize>,
    dark: bool,
) {
    let cold = SyntectHighlighter::for_document(Some(Path::new("scroll.rs")), None);
    cold.prepare(buffer, window.clone(), dark);
    for line_idx in window {
        let text = buffer.line(line_idx).unwrap();
        assert_eq!(
            hl.highlight_line(line_idx, text, dark),
            cold.highlight_line(line_idx, text, dark),
            "span mismatch on line {line_idx}"
        );
    }
}

#[test]
fn incremental_forward_scroll_matches_cold_and_skips_overlapping_lines() {
    use std::fmt::Write;
    let mut source = String::new();
    for idx in 0..160 {
        if idx % 20 == 5 {
            source.push_str("/* block comment start\n");
        } else if idx % 20 == 9 {
            source.push_str("   block comment end */\n");
        } else if idx % 20 == 12 {
            source.push_str("let raw = r#\"multiline\n");
        } else if idx % 20 == 14 {
            source.push_str("raw literal end\"#;\n");
        } else {
            let _ = writeln!(source, "pub fn item_{idx}(x: i32) -> i32 {{ x + {idx} }}");
        }
    }
    let buffer = CodeBuffer::from_str(&source);
    let hl = SyntectHighlighter::for_document(Some(Path::new("scroll.rs")), None);

    hl.prepare(&buffer, 10..50, true);
    assert_window_matches_cold(&hl, &buffer, 10..50, true);

    let before = hl.cache.borrow().parsed_lines;
    hl.prepare(&buffer, 15..55, true);
    assert_eq!(hl.cache.borrow().parsed_lines - before, 5);
    assert_window_matches_cold(&hl, &buffer, 15..55, true);

    let before = hl.cache.borrow().parsed_lines;
    hl.prepare(&buffer, 20..60, true);
    assert_eq!(hl.cache.borrow().parsed_lines - before, 5);
    assert_window_matches_cold(&hl, &buffer, 20..60, true);

    let before = hl.cache.borrow().parsed_lines;
    hl.prepare(&buffer, 25..50, true);
    assert_eq!(hl.cache.borrow().parsed_lines - before, 0);
    assert_window_matches_cold(&hl, &buffer, 25..50, true);

    let before = hl.cache.borrow().parsed_lines;
    hl.prepare(&buffer, 60..100, true);
    assert_eq!(hl.cache.borrow().parsed_lines - before, 40);
    assert_window_matches_cold(&hl, &buffer, 60..100, true);

    let before = hl.cache.borrow().parsed_lines;
    hl.prepare(&buffer, 56..96, true);
    assert!(hl.cache.borrow().parsed_lines - before < 20);
    assert_window_matches_cold(&hl, &buffer, 56..96, true);
}

#[test]
fn single_line_edit_converges_and_keeps_downstream_checkpoints() {
    use std::fmt::Write;
    let mut source = String::new();
    for idx in 0..400 {
        let _ = writeln!(source, "pub fn item_{idx}(x: i32) -> i32 {{ x + {idx} }}");
    }
    let mut buffer = CodeBuffer::from_str(&source);
    let hl = SyntectHighlighter::for_document(Some(Path::new("large.rs")), None);

    hl.prepare(&buffer, 350..390, true);
    let deep_checkpoints = hl.cache.borrow().checkpoints.len();
    assert!(deep_checkpoints >= 24);

    hl.prepare(&buffer, 0..40, true);
    let gen_before = hl.generation();
    let parsed_before = hl.cache.borrow().parsed_lines;

    buffer.set_cursor(5, 0);
    buffer.insert(" ");
    hl.prepare(&buffer, 0..40, true);

    assert_eq!(hl.generation(), gen_before);
    assert_eq!(hl.cache.borrow().checkpoints.len(), deep_checkpoints);
    assert_eq!(hl.cache.borrow().parsed_lines - parsed_before, 1);
    assert_window_matches_cold(&hl, &buffer, 0..40, true);

    let jump_before = hl.cache.borrow().parsed_lines;
    hl.prepare(&buffer, 350..390, true);
    assert!(hl.cache.borrow().parsed_lines - jump_before <= 40 + CHECKPOINT_STRIDE);
    assert_window_matches_cold(&hl, &buffer, 350..390, true);
}

#[test]
fn theme_toggle_preserves_checkpoints_and_rehighlights_only_visible_window() {
    use std::fmt::Write;
    let mut source = String::new();
    for idx in 0..320 {
        let _ = writeln!(source, "pub fn item_{idx}(x: i32) -> i32 {{ x + {idx} }}");
    }
    let buffer = CodeBuffer::from_str(&source);
    let hl = SyntectHighlighter::for_document(Some(Path::new("theme.rs")), None);

    hl.prepare(&buffer, 260..300, true);
    let checkpoints = hl.cache.borrow().checkpoints.len();
    let parsed_before = hl.cache.borrow().parsed_lines;

    hl.prepare(&buffer, 260..300, false);
    assert_eq!(hl.cache.borrow().checkpoints.len(), checkpoints);
    assert!(hl.cache.borrow().parsed_lines - parsed_before <= 40 + CHECKPOINT_STRIDE);
    assert_window_matches_cold(&hl, &buffer, 260..300, false);
}

#[test]
fn oversized_minified_line_is_skipped_safely() {
    let huge = "a".repeat(MAX_HIGHLIGHT_LINE_BYTES + 128);
    let hl = SyntectHighlighter::for_document(Some(Path::new("bundle.js")), None);
    assert_eq!(hl.highlight_line(0, &huge, true), Vec::new());
}

#[test]
fn backward_scroll_and_direction_reversals_reuse_checkpoint_prefix_and_end_state() {
    use std::fmt::Write;
    let mut source = String::new();
    for idx in 0..240 {
        let _ = writeln!(source, "pub fn item_{idx}(x: i32) -> i32 {{ x + {idx} }}");
    }
    let buffer = CodeBuffer::from_str(&source);
    let hl = SyntectHighlighter::for_document(Some(Path::new("scroll.rs")), None);

    hl.prepare(&buffer, 160..200, true);
    let before_bwd = hl.cache.borrow().parsed_lines;
    for step in 1..=64 {
        let start = 160 - step;
        hl.prepare(&buffer, start..(start + 40), true);
    }
    let bwd_parsed = hl.cache.borrow().parsed_lines - before_bwd;
    assert!(
        bwd_parsed <= 80,
        "64 single-line upward scrolls must parse ~1 line per line, got {bwd_parsed}"
    );
    assert_window_matches_cold(&hl, &buffer, 96..136, true);

    let before_osc = hl.cache.borrow().parsed_lines;
    for _ in 0..20 {
        hl.prepare(&buffer, 95..135, true);
        hl.prepare(&buffer, 96..136, true);
    }
    let osc_parsed = hl.cache.borrow().parsed_lines - before_osc;
    assert!(
        osc_parsed <= CHECKPOINT_STRIDE,
        "up/down oscillation must hit cached prefix and end_state, got {osc_parsed}"
    );
    assert_window_matches_cold(&hl, &buffer, 96..136, true);
}

#[test]
fn detect_syntax_truncates_huge_first_line_on_utf8_boundary() {
    let shebang_tail = format!("#!/usr/bin/env bash {}", "é".repeat(2048));
    assert_eq!(
        detect_syntax_name(None, Some(&shebang_tail)),
        "Bourne Again Shell (bash)"
    );

    // A mode/XML marker past the prefix limit must not trigger syntax detection.
    let late_marker = format!("{} -*- mode: ruby -*-", " ".repeat(2048));
    assert_eq!(detect_syntax_name(None, Some(&late_marker)), "Plain Text");
}

#[test]
fn single_line_middle_edit_preserves_window_and_tracks_multiline_changes() {
    use std::fmt::Write;
    let mut source = String::new();
    for idx in 0..80 {
        let _ = writeln!(source, "pub fn item_{idx}(x: i32) -> i32 {{ x + {idx} }}");
    }
    let mut buffer = CodeBuffer::from_str(&source);
    let hl = SyntectHighlighter::for_document(Some(Path::new("edit.rs")), None);

    hl.prepare(&buffer, 10..70, true);
    let gen_before = hl.generation();
    let parsed_before = hl.cache.borrow().parsed_lines;

    buffer.set_cursor(35, 36);
    buffer.insert(" + 1");
    hl.prepare(&buffer, 10..70, true);
    assert_eq!(hl.cache.borrow().parsed_lines - parsed_before, 1);
    assert_eq!(hl.generation(), gen_before);
    assert_window_matches_cold(&hl, &buffer, 10..70, true);

    buffer.set_cursor(35, 0);
    buffer.insert("/* ");
    hl.prepare(&buffer, 10..70, true);
    assert!(hl.generation() > gen_before);
    assert_window_matches_cold(&hl, &buffer, 10..70, true);
}
