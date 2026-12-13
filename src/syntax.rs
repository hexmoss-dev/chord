//! Stateful syntect-backed [`SyntaxHighlighter`] with per-line checkpoint caching
//! and automatic dark/light theme selection.

use std::{
    cell::{Cell, RefCell},
    ops::Range,
    path::Path,
    sync::OnceLock,
};

use meridian_toolkit::{CodeBuffer, CodeSpan, SyntaxHighlighter};
use syntect::{
    highlighting::{
        Color as SyntectColor, FontStyle, HighlightIterator, HighlightState, Highlighter,
        Style as SyntectStyle, Theme, ThemeSet,
    },
    parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet},
};

const CHECKPOINT_STRIDE: usize = 16;
const DARK_THEME: &str = "base16-ocean.dark";
const LIGHT_THEME: &str = "InspiredGitHub";

static SYNTAX_SET: OnceLock<SyntaxSet> = OnceLock::new();
static THEME_SET: OnceLock<ThemeSet> = OnceLock::new();

fn syntax_set() -> &'static SyntaxSet {
    SYNTAX_SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn theme_set() -> &'static ThemeSet {
    THEME_SET.get_or_init(ThemeSet::load_defaults)
}

fn theme_for(dark_mode: bool) -> &'static Theme {
    let themes = theme_set();
    let preferred = if dark_mode { DARK_THEME } else { LIGHT_THEME };
    themes
        .themes
        .get(preferred)
        .or_else(|| themes.themes.values().next())
        .expect("syntect bundles default themes")
}

/// Reports whether `path` names a Makefile whose recipes require real tab characters.
pub fn is_makefile_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|file| file.to_str()) else {
        return false;
    };
    if matches!(name, "Makefile" | "makefile" | "GNUmakefile") {
        return true;
    }
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mk") || ext.eq_ignore_ascii_case("mak"))
}

fn detect_syntax(path: Option<&Path>, first_line: Option<&str>) -> &'static SyntaxReference {
    let syntaxes = syntax_set();
    if let Some(path) = path
        && let Some(syntax) = detect_syntax_by_path(syntaxes, path)
    {
        return syntax;
    }
    if let Some(line) = first_line {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if !trimmed.is_empty()
            && let Some(syntax) = syntaxes.find_syntax_by_first_line(trimmed)
        {
            return syntax;
        }
    }
    syntaxes.find_syntax_plain_text()
}

fn detect_syntax_by_path(
    syntaxes: &'static SyntaxSet,
    path: &Path,
) -> Option<&'static SyntaxReference> {
    if let Some(file_name) = path.file_name().and_then(|name| name.to_str())
        && let Some(syntax) = syntaxes.find_syntax_by_extension(file_name)
    {
        return Some(syntax);
    }
    if let Some(extension) = path.extension().and_then(|ext| ext.to_str())
        && let Some(syntax) = syntaxes.find_syntax_by_extension(extension)
    {
        return Some(syntax);
    }
    None
}

/// Returns the detected syntax name for `path` and optional `first_line`.
pub fn detect_syntax_name(path: Option<&Path>, first_line: Option<&str>) -> &'static str {
    detect_syntax(path, first_line).name.as_str()
}

#[derive(Clone)]
struct LineCheckpoint {
    parse: ParseState,
    highlight: HighlightState,
}

struct HighlightCtx<'a> {
    syntaxes: &'a SyntaxSet,
    highlighter: &'a Highlighter<'a>,
    default_fg: Option<SyntectColor>,
}

#[derive(Default)]
struct HighlightCacheState {
    dark_mode: bool,
    buffer_version: u64,
    line_count: usize,
    line_versions: Vec<u64>,
    checkpoints: Vec<LineCheckpoint>,
    window_start: usize,
    window_spans: Vec<Vec<CodeSpan>>,
    end_state: Option<(usize, LineCheckpoint)>,
    #[cfg(test)]
    parsed_lines: usize,
}

impl HighlightCacheState {
    fn reset(&mut self, dark_mode: bool) {
        self.dark_mode = dark_mode;
        self.buffer_version = 0;
        self.line_count = 0;
        self.line_versions.clear();
        self.checkpoints.clear();
        self.window_start = 0;
        self.window_spans.clear();
        self.end_state = None;
    }

    fn ensure_root_checkpoint(
        &mut self,
        syntax: &'static SyntaxReference,
        highlighter: &Highlighter<'_>,
    ) {
        if self.checkpoints.is_empty() {
            self.checkpoints.push(LineCheckpoint {
                parse: ParseState::new(syntax),
                highlight: HighlightState::new(highlighter, ScopeStack::new()),
            });
        }
    }

    fn first_dirty_line(&self, buffer: &CodeBuffer, limit: usize) -> usize {
        let shared = self.line_versions.len().min(limit);
        for idx in 0..shared {
            if buffer.line_version(idx).unwrap_or(0) != self.line_versions[idx] {
                return idx;
            }
        }
        shared
    }

    fn rewind_for_edit(
        &mut self,
        dirty_from: usize,
        start_visible: usize,
        syntax: &'static SyntaxReference,
        highlighter: &Highlighter<'_>,
    ) -> usize {
        let keep = (dirty_from / CHECKPOINT_STRIDE) + 1;
        self.checkpoints.truncate(keep);
        self.ensure_root_checkpoint(syntax, highlighter);
        let resume_line = (self.checkpoints.len() - 1) * CHECKPOINT_STRIDE;
        resume_line.min(start_visible) / CHECKPOINT_STRIDE
    }

    fn downstream_spans_changed(
        &self,
        dirty_from: usize,
        prev_start: usize,
        prev_spans: &[Vec<CodeSpan>],
    ) -> bool {
        let prev_end = prev_start + prev_spans.len();
        let cur_end = self.window_start + self.window_spans.len();
        let overlap_start = (dirty_from + 1).max(self.window_start).max(prev_start);
        let overlap_end = cur_end.min(prev_end);
        for idx in overlap_start..overlap_end {
            if self.window_spans[idx - self.window_start] != prev_spans[idx - prev_start] {
                return true;
            }
        }
        false
    }

    fn parse_range(
        &mut self,
        buffer: &CodeBuffer,
        lines: Range<usize>,
        collect_from: usize,
        state: &mut LineCheckpoint,
        ctx: &HighlightCtx<'_>,
        out_spans: &mut Vec<Vec<CodeSpan>>,
    ) {
        let mut line_buf = String::new();
        for idx in lines {
            let line_text = buffer.line(idx).unwrap_or("");
            let spans = highlight_step(
                line_text,
                &mut line_buf,
                ctx.syntaxes,
                ctx.highlighter,
                &mut state.parse,
                &mut state.highlight,
                ctx.default_fg,
                idx >= collect_from,
            );
            #[cfg(test)]
            {
                self.parsed_lines += 1;
            }
            let next_line = idx + 1;
            if next_line.is_multiple_of(CHECKPOINT_STRIDE) {
                self.store_checkpoint(
                    next_line / CHECKPOINT_STRIDE,
                    &state.parse,
                    &state.highlight,
                );
            }
            if idx >= self.line_versions.len() {
                self.line_versions
                    .push(buffer.line_version(idx).unwrap_or(0));
            }
            if idx >= collect_from {
                out_spans.push(spans);
            }
        }
    }

    fn advance_window(
        &mut self,
        buffer: &CodeBuffer,
        anchor_idx: usize,
        visible: Range<usize>,
        ctx: &HighlightCtx<'_>,
    ) {
        let anchor_line = anchor_idx * CHECKPOINT_STRIDE;
        let mut state = self.checkpoints[anchor_idx].clone();
        let mut spans = Vec::with_capacity(visible.end.saturating_sub(visible.start));
        self.parse_range(
            buffer,
            anchor_line..visible.end,
            visible.start,
            &mut state,
            ctx,
            &mut spans,
        );
        self.window_start = visible.start;
        self.window_spans = spans;
        self.end_state = Some((visible.end, state));
    }

    fn scroll_window(
        &mut self,
        buffer: &CodeBuffer,
        visible: Range<usize>,
        ctx: &HighlightCtx<'_>,
    ) {
        let prev_start = self.window_start;
        let prev_end = prev_start + self.window_spans.len();
        if visible.start >= prev_start && visible.end <= prev_end {
            return;
        }
        if visible.start >= prev_start
            && visible.start <= prev_end
            && visible.end > prev_end
            && let Some((_, mut state)) = self.end_state.take_if(|(line, _)| *line == prev_end)
        {
            let mut spans = std::mem::take(&mut self.window_spans);
            spans.drain(..(visible.start - prev_start));
            spans.reserve(visible.end - prev_end);
            self.parse_range(
                buffer,
                prev_end..visible.end,
                prev_end,
                &mut state,
                ctx,
                &mut spans,
            );
            self.window_start = visible.start;
            self.window_spans = spans;
            self.end_state = Some((visible.end, state));
            return;
        }
        if visible.start < prev_start && visible.end > prev_start && visible.end <= prev_end {
            let anchor_idx = (visible.start / CHECKPOINT_STRIDE).min(self.checkpoints.len() - 1);
            let anchor_line = anchor_idx * CHECKPOINT_STRIDE;
            let mut state = self.checkpoints[anchor_idx].clone();
            let mut spans = Vec::with_capacity(visible.end - visible.start);
            self.parse_range(
                buffer,
                anchor_line..prev_start,
                visible.start,
                &mut state,
                ctx,
                &mut spans,
            );
            let overlap = visible.end - prev_start;
            spans.extend(self.window_spans.drain(..overlap));
            self.window_start = visible.start;
            self.window_spans = spans;
            if visible.end < prev_end {
                self.end_state = None;
            }
            return;
        }
        let anchor_idx = (visible.start / CHECKPOINT_STRIDE).min(self.checkpoints.len() - 1);
        self.advance_window(buffer, anchor_idx, visible, ctx);
    }

    fn store_checkpoint(
        &mut self,
        slot: usize,
        parse_state: &ParseState,
        highlight_state: &HighlightState,
    ) {
        let snap = LineCheckpoint {
            parse: parse_state.clone(),
            highlight: highlight_state.clone(),
        };
        if slot < self.checkpoints.len() {
            self.checkpoints[slot] = snap;
        } else {
            debug_assert_eq!(slot, self.checkpoints.len());
            self.checkpoints.push(snap);
        }
    }
}

/// Syntax highlighter powered by `syntect` with incremental multi-line checkpointing.
pub struct SyntectHighlighter {
    syntax: &'static SyntaxReference,
    plain_text: bool,
    makefile: bool,
    generation: Cell<u64>,
    cache: RefCell<HighlightCacheState>,
}

impl SyntectHighlighter {
    /// Creates a highlighter by inspecting `path` and falling back to `first_line`.
    pub fn for_document(path: Option<&Path>, first_line: Option<&str>) -> Self {
        let syntax = detect_syntax(path, first_line);
        let plain_text = syntax.name == "Plain Text";
        let makefile =
            syntax.name.eq_ignore_ascii_case("makefile") || path.is_some_and(is_makefile_path);
        Self {
            syntax,
            plain_text,
            makefile,
            generation: Cell::new(0),
            cache: RefCell::new(HighlightCacheState::default()),
        }
    }

    pub fn syntax_name(&self) -> &str {
        &self.syntax.name
    }

    pub fn is_makefile(&self) -> bool {
        self.makefile
    }

    fn prepare_after_edit(
        &self,
        cache: &mut HighlightCacheState,
        buffer: &CodeBuffer,
        visible: Range<usize>,
        ctx: &HighlightCtx<'_>,
    ) -> bool {
        let prev_window_start = cache.window_start;
        let prev_window_spans = std::mem::take(&mut cache.window_spans);
        let prev_line_count = cache.line_count;
        let prev_versions_len = cache.line_versions.len();
        let line_count = buffer.line_count();

        let dirty_from = cache.first_dirty_line(buffer, visible.end);
        let anchor_idx =
            cache.rewind_for_edit(dirty_from, visible.start, self.syntax, ctx.highlighter);
        cache.line_versions.truncate(dirty_from);
        cache.buffer_version = buffer.version();
        cache.line_count = line_count;
        cache.advance_window(buffer, anchor_idx, visible.clone(), ctx);

        prev_line_count != line_count
            || (dirty_from + 1 >= visible.end && prev_versions_len > visible.end)
            || (dirty_from < prev_versions_len
                && cache.downstream_spans_changed(
                    dirty_from,
                    prev_window_start,
                    &prev_window_spans,
                ))
    }
}

impl SyntaxHighlighter for SyntectHighlighter {
    fn generation(&self) -> u64 {
        self.generation.get()
    }

    fn prepare(&self, buffer: &CodeBuffer, visible_lines: Range<usize>, dark_mode: bool) {
        if self.plain_text {
            return;
        }
        let line_count = buffer.line_count();
        let end_line = visible_lines.end.min(line_count);
        let start_visible = visible_lines.start.min(end_line);
        let visible = start_visible..end_line;

        let mut cache = self.cache.borrow_mut();
        let theme_changed = cache.dark_mode != dark_mode || cache.checkpoints.is_empty();
        let buffer_changed = cache.buffer_version != buffer.version();
        if !theme_changed
            && !buffer_changed
            && start_visible >= cache.window_start
            && end_line <= cache.window_start + cache.window_spans.len()
        {
            return;
        }

        let syntaxes = syntax_set();
        let theme = theme_for(dark_mode);
        let highlighter = Highlighter::new(theme);
        let ctx = HighlightCtx {
            syntaxes,
            highlighter: &highlighter,
            default_fg: theme.settings.foreground,
        };

        if theme_changed {
            cache.reset(dark_mode);
            cache.ensure_root_checkpoint(self.syntax, &highlighter);
            cache.buffer_version = buffer.version();
            cache.line_count = line_count;
            cache.advance_window(buffer, 0, visible, &ctx);
        } else if !buffer_changed {
            cache.scroll_window(buffer, visible, &ctx);
        } else if self.prepare_after_edit(&mut cache, buffer, visible, &ctx) {
            self.generation.set(self.generation.get().wrapping_add(1));
        }
    }

    fn highlight_line(&self, line_idx: usize, line_text: &str, dark_mode: bool) -> Vec<CodeSpan> {
        if self.plain_text {
            return Vec::new();
        }
        {
            let cache = self.cache.borrow();
            if cache.dark_mode == dark_mode
                && line_idx >= cache.window_start
                && let Some(spans) = cache.window_spans.get(line_idx - cache.window_start)
            {
                return spans.clone();
            }
        }
        let syntaxes = syntax_set();
        let theme = theme_for(dark_mode);
        let highlighter = Highlighter::new(theme);
        let mut parse_state = ParseState::new(self.syntax);
        let mut highlight_state = HighlightState::new(&highlighter, ScopeStack::new());
        let mut line_buf = String::new();
        highlight_step(
            line_text,
            &mut line_buf,
            syntaxes,
            &highlighter,
            &mut parse_state,
            &mut highlight_state,
            theme.settings.foreground,
            true,
        )
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal per-line syntect step sharing caller-owned parse and highlight buffers"
)]
fn highlight_step(
    line_text: &str,
    line_buf: &mut String,
    syntaxes: &SyntaxSet,
    highlighter: &Highlighter<'_>,
    parse_state: &mut ParseState,
    highlight_state: &mut HighlightState,
    default_fg: Option<SyntectColor>,
    collect_spans: bool,
) -> Vec<CodeSpan> {
    line_buf.clear();
    line_buf.push_str(line_text);
    line_buf.push('\n');
    let Ok(ops) = parse_state.parse_line(line_buf, syntaxes) else {
        return Vec::new();
    };
    let iter = HighlightIterator::new(highlight_state, &ops, line_buf, highlighter);
    if !collect_spans {
        for _ in iter {}
        return Vec::new();
    }
    let line_len = line_text.len();
    let mut offset = 0;
    let mut spans = Vec::new();
    for (style, slice) in iter {
        let start = offset.min(line_len);
        offset += slice.len();
        let end = offset.min(line_len);
        if start < end
            && let Some(span) = span_from_style(start..end, style, default_fg)
        {
            spans.push(span);
        }
    }
    spans
}

fn span_from_style(
    range: Range<usize>,
    style: SyntectStyle,
    default_fg: Option<SyntectColor>,
) -> Option<CodeSpan> {
    let bold = style.font_style.contains(FontStyle::BOLD);
    let italic = style.font_style.contains(FontStyle::ITALIC);
    let underline = style.font_style.contains(FontStyle::UNDERLINE);
    let custom_color = default_fg != Some(style.foreground);
    if !custom_color && !bold && !italic && !underline {
        return None;
    }
    let mut span = CodeSpan::new(range);
    if custom_color {
        span = span.color(color_from_syntect(style.foreground));
    }
    if bold {
        span = span.bold();
    }
    if italic {
        span = span.italic();
    }
    if underline {
        span = span.underline();
    }
    Some(span)
}

fn color_from_syntect(color: SyntectColor) -> [f32; 4] {
    [
        f32::from(color.r) / 255.0,
        f32::from(color.g) / 255.0,
        f32::from(color.b) / 255.0,
        f32::from(color.a) / 255.0,
    ]
}

#[cfg(test)]
mod tests {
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
        assert!(!dark_spans.is_empty());
        assert!(!light_spans.is_empty());
        assert_ne!(dark_spans, light_spans);

        let markdown = SyntectHighlighter::for_document(Some(Path::new("doc.md")), None);
        let md_spans = markdown.highlight_line(0, "# Heading with **bold**", true);
        assert!(!md_spans.is_empty());

        let makefile = SyntectHighlighter::for_document(Some(Path::new("Makefile")), None);
        let make_spans = makefile.highlight_line(0, "all: build", true);
        assert!(!make_spans.is_empty());

        let plain = SyntectHighlighter::for_document(None, Some("plain words"));
        let plain_spans = plain.highlight_line(0, "plain words", true);
        assert!(plain_spans.is_empty());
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
        let script = SyntectHighlighter::for_document(
            Some(Path::new("deploy")),
            Some("#!/usr/bin/env bash"),
        );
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
        assert!(
            !rust
                .highlight_line(250, buffer.line(250).unwrap(), true)
                .is_empty()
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
}
