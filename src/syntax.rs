//! Stateful syntect-backed [`SyntaxHighlighter`] with per-line checkpoint caching
//! and automatic dark/light theme selection.

mod cache;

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
    parsing::{ParseState, ScopeStack, ScopeStackOp, SyntaxReference, SyntaxSet},
};

use self::cache::{HighlightCacheState, HighlightCtx, LineCheckpoint};

const CHECKPOINT_STRIDE: usize = 16;
const MAX_HIGHLIGHT_LINE_BYTES: usize = 16 * 1024;
/// Caps line-0 prefix inspected by first-line syntax regexes so minified files do not stall open/edit.
const MAX_FIRST_LINE_DETECT_BYTES: usize = 1024;
const DARK_THEME: &str = "base16-ocean.dark";
const LIGHT_THEME: &str = "InspiredGitHub";

static SYNTAX_SET: OnceLock<SyntaxSet> = OnceLock::new();
static THEME_SET: OnceLock<ThemeSet> = OnceLock::new();
static DARK_HIGHLIGHTER: OnceLock<Highlighter<'static>> = OnceLock::new();
static LIGHT_HIGHLIGHTER: OnceLock<Highlighter<'static>> = OnceLock::new();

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

fn highlighter_for(dark_mode: bool) -> &'static Highlighter<'static> {
    let slot = if dark_mode {
        &DARK_HIGHLIGHTER
    } else {
        &LIGHT_HIGHLIGHTER
    };
    slot.get_or_init(|| Highlighter::new(theme_for(dark_mode)))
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
        let prefix = &trimmed[..trimmed.floor_char_boundary(MAX_FIRST_LINE_DETECT_BYTES)];
        if !prefix.is_empty()
            && let Some(syntax) = syntaxes.find_syntax_by_first_line(prefix)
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
        if cache.is_clean_for(buffer.version(), dark_mode, &visible) {
            return;
        }
        let uninitialized = cache.checkpoints.is_empty();
        let theme_changed = cache.dark_mode != dark_mode;
        let buffer_changed = cache.buffer_version != buffer.version();

        let syntaxes = syntax_set();
        let theme = theme_for(dark_mode);
        let ctx = HighlightCtx {
            syntaxes,
            highlighter: highlighter_for(dark_mode),
            default_fg: theme.settings.foreground,
        };

        if uninitialized {
            cache.reset(dark_mode);
            cache.ensure_root_checkpoint(self.syntax);
            cache.buffer_version = buffer.version();
            cache.line_count = line_count;
            cache.advance_window(buffer, 0, visible, &ctx);
        } else if !buffer_changed {
            if theme_changed {
                cache.dark_mode = dark_mode;
                cache.rehighlight_theme(buffer, visible, &ctx);
            } else {
                cache.scroll_window(buffer, visible, &ctx);
            }
        } else {
            cache.dark_mode = dark_mode;
            if self.prepare_after_edit(&mut cache, buffer, visible, &ctx, theme_changed) {
                self.generation.set(self.generation.get().wrapping_add(1));
            }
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
        let theme = theme_for(dark_mode);
        let ctx = HighlightCtx {
            syntaxes: syntax_set(),
            highlighter: highlighter_for(dark_mode),
            default_fg: theme.settings.foreground,
        };
        let mut parse_state = ParseState::new(self.syntax);
        let mut highlight_state = HighlightState::new(ctx.highlighter, ScopeStack::new());
        let mut line_buf = String::new();
        highlight_visible_line(
            line_text,
            &mut line_buf,
            &ctx,
            &mut parse_state,
            &mut highlight_state,
        )
    }
}

fn parse_line_ops(
    line_text: &str,
    line_buf: &mut String,
    syntaxes: &SyntaxSet,
    parse_state: &mut ParseState,
) -> Option<Vec<(usize, ScopeStackOp)>> {
    // Minified multi-megabyte single lines stall syntect's regex engine on the UI thread.
    if line_text.len() > MAX_HIGHLIGHT_LINE_BYTES {
        return None;
    }
    line_buf.clear();
    line_buf.push_str(line_text);
    line_buf.push('\n');
    parse_state.parse_line(line_buf, syntaxes).ok()
}

fn advance_scope_only(
    line_text: &str,
    line_buf: &mut String,
    syntaxes: &SyntaxSet,
    state: &mut LineCheckpoint,
) {
    let Some(ops) = parse_line_ops(line_text, line_buf, syntaxes, &mut state.parse) else {
        return;
    };
    for (_, op) in &ops {
        if state.scope.apply(op).is_err() {
            break;
        }
    }
}

fn highlight_visible_line(
    line_text: &str,
    line_buf: &mut String,
    ctx: &HighlightCtx<'_>,
    parse_state: &mut ParseState,
    highlight_state: &mut HighlightState,
) -> Vec<CodeSpan> {
    let Some(ops) = parse_line_ops(line_text, line_buf, ctx.syntaxes, parse_state) else {
        return Vec::new();
    };
    let line_len = line_text.len();
    let mut offset = 0;
    let mut spans = Vec::new();
    for (style, slice) in HighlightIterator::new(highlight_state, &ops, line_buf, ctx.highlighter) {
        let start = offset.min(line_len);
        offset += slice.len();
        let end = offset.min(line_len);
        if start < end
            && let Some(span) = span_from_style(start..end, style, ctx.default_fg)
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
mod tests;
