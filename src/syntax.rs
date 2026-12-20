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
    parsing::{ParseState, ScopeStack, ScopeStackOp, SyntaxReference, SyntaxSet},
};

const CHECKPOINT_STRIDE: usize = 16;
const MAX_HIGHLIGHT_LINE_BYTES: usize = 16 * 1024;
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

#[derive(Clone, PartialEq, Eq)]
struct LineCheckpoint {
    parse: ParseState,
    scope: ScopeStack,
}

struct HighlightCtx<'a> {
    syntaxes: &'a SyntaxSet,
    highlighter: &'a Highlighter<'a>,
    default_fg: Option<SyntectColor>,
}

struct PrevWindow<'a> {
    start: usize,
    spans: &'a [Vec<CodeSpan>],
    states: &'a [LineCheckpoint],
}

impl PrevWindow<'_> {
    fn end(&self) -> usize {
        self.start + self.spans.len()
    }

    fn covers(&self, range: &Range<usize>) -> bool {
        range.start >= self.start && range.end <= self.end()
    }

    fn slice(&self, range: &Range<usize>) -> &[Vec<CodeSpan>] {
        &self.spans[(range.start - self.start)..(range.end - self.start)]
    }

    fn states_slice(&self, range: &Range<usize>) -> &[LineCheckpoint] {
        &self.states[(range.start - self.start)..(range.end - self.start)]
    }

    fn state_after(&self, line: usize) -> Option<&LineCheckpoint> {
        let rel = line.checked_sub(self.start)?;
        self.states.get(rel)
    }
}

struct LineStepper<'a> {
    line_buf: String,
    state: LineCheckpoint,
    hl_state: Option<HighlightState>,
    ctx: &'a HighlightCtx<'a>,
}

impl<'a> LineStepper<'a> {
    fn new(initial: LineCheckpoint, ctx: &'a HighlightCtx<'a>) -> Self {
        Self {
            line_buf: String::new(),
            state: initial,
            hl_state: None,
            ctx,
        }
    }

    fn step(&mut self, line_text: &str, collect: bool, out_spans: &mut Vec<Vec<CodeSpan>>) {
        if collect {
            let hl = self.hl_state.get_or_insert_with(|| {
                HighlightState::new(self.ctx.highlighter, self.state.scope.clone())
            });
            out_spans.push(highlight_visible_line(
                line_text,
                &mut self.line_buf,
                self.ctx,
                &mut self.state.parse,
                hl,
            ));
        } else {
            advance_scope_only(
                line_text,
                &mut self.line_buf,
                self.ctx.syntaxes,
                &mut self.state,
            );
        }
    }

    fn sync_scope(&mut self) {
        if let Some(hl) = &self.hl_state {
            self.state.scope.clone_from(&hl.path);
        }
    }

    fn into_checkpoint(mut self) -> LineCheckpoint {
        if let Some(hl) = self.hl_state {
            self.state.scope = hl.path;
        }
        self.state
    }
}

struct EditScanSpec<'a> {
    start_line: usize,
    initial_state: LineCheckpoint,
    collect_from: usize,
    visible: &'a Range<usize>,
    last_dirty_vis: usize,
    prev: &'a PrevWindow<'a>,
}

enum EditScan {
    ConvergedWindowComplete,
    ConvergedBeforeVisible,
    Diverged(LineCheckpoint),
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
    window_states: Vec<LineCheckpoint>,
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
        self.window_states.clear();
        self.end_state = None;
    }

    fn ensure_root_checkpoint(&mut self, syntax: &'static SyntaxReference) {
        if self.checkpoints.is_empty() {
            self.checkpoints.push(LineCheckpoint {
                parse: ParseState::new(syntax),
                scope: ScopeStack::new(),
            });
        }
    }

    fn first_dirty_line(&self, buffer: &CodeBuffer, limit: usize) -> usize {
        let shared = self.line_versions.len().min(limit);
        for (idx, &recorded) in self.line_versions.iter().enumerate().take(shared) {
            if buffer.line_version(idx).unwrap_or(0) != recorded {
                return idx;
            }
        }
        shared
    }

    fn dirty_bounds(
        &self,
        buffer: &CodeBuffer,
        dirty_from: usize,
        visible_end: usize,
    ) -> (usize, Option<usize>) {
        let mut last_dirty_vis = dirty_from;
        let vis_limit = self.line_versions.len().min(visible_end);
        for (idx, &recorded) in self
            .line_versions
            .iter()
            .enumerate()
            .take(vis_limit)
            .skip(dirty_from + 1)
        {
            if buffer.line_version(idx).unwrap_or(0) != recorded {
                last_dirty_vis = idx;
            }
        }
        let first_dirty_after = (visible_end..self.line_versions.len())
            .find(|&idx| buffer.line_version(idx).unwrap_or(0) != self.line_versions[idx]);
        (last_dirty_vis, first_dirty_after)
    }

    fn truncate_from(&mut self, line: usize) {
        self.line_versions.truncate(line);
        let keep = (line / CHECKPOINT_STRIDE) + 1;
        self.checkpoints.truncate(keep);
        if self.end_state.as_ref().is_some_and(|(end, _)| *end > line) {
            self.end_state = None;
        }
    }

    fn record_line_version(&mut self, idx: usize, version: u64) {
        if idx < self.line_versions.len() {
            self.line_versions[idx] = version;
        } else if idx == self.line_versions.len() {
            self.line_versions.push(version);
        }
    }

    fn downstream_spans_changed(&self, dirty_from: usize, prev: &PrevWindow<'_>) -> bool {
        let cur_end = self.window_start + self.window_spans.len();
        let overlap_start = (dirty_from + 1).max(self.window_start).max(prev.start);
        let overlap_end = cur_end.min(prev.end());
        for idx in overlap_start..overlap_end {
            if self.window_spans[idx - self.window_start] != prev.spans[idx - prev.start] {
                return true;
            }
        }
        false
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "internal range scanner collecting both spans and per-line states"
    )]
    fn parse_range(
        &mut self,
        buffer: &CodeBuffer,
        lines: Range<usize>,
        collect_from: usize,
        state: LineCheckpoint,
        ctx: &HighlightCtx<'_>,
        out_spans: &mut Vec<Vec<CodeSpan>>,
        out_states: &mut Vec<LineCheckpoint>,
    ) -> LineCheckpoint {
        let mut stepper = LineStepper::new(state, ctx);
        for idx in lines {
            let line_text = buffer.line(idx).unwrap_or("");
            let collect = idx >= collect_from;
            stepper.step(line_text, collect, out_spans);
            #[cfg(test)]
            {
                self.parsed_lines += 1;
            }
            self.record_line_version(idx, buffer.line_version(idx).unwrap_or(0));
            let next_line = idx + 1;
            let need_cp = next_line.is_multiple_of(CHECKPOINT_STRIDE);
            if collect || need_cp {
                stepper.sync_scope();
                if collect {
                    out_states.push(stepper.state.clone());
                }
                if need_cp {
                    self.store_checkpoint(next_line / CHECKPOINT_STRIDE, &stepper.state);
                }
            }
        }
        stepper.into_checkpoint()
    }

    fn scan_edit_until_converged(
        &mut self,
        buffer: &CodeBuffer,
        spec: &EditScanSpec<'_>,
        ctx: &HighlightCtx<'_>,
        out_spans: &mut Vec<Vec<CodeSpan>>,
        out_states: &mut Vec<LineCheckpoint>,
    ) -> EditScan {
        let mut stepper = LineStepper::new(spec.initial_state.clone(), ctx);
        for idx in spec.start_line..spec.visible.end {
            let line_text = buffer.line(idx).unwrap_or("");
            let collect = idx >= spec.collect_from;
            stepper.step(line_text, collect, out_spans);
            #[cfg(test)]
            {
                self.parsed_lines += 1;
            }
            self.record_line_version(idx, buffer.line_version(idx).unwrap_or(0));
            let next_line = idx + 1;
            let at_cp = next_line.is_multiple_of(CHECKPOINT_STRIDE);
            if collect || at_cp {
                stepper.sync_scope();
                if collect {
                    out_states.push(stepper.state.clone());
                }
            }
            if at_cp {
                let slot = next_line / CHECKPOINT_STRIDE;
                if next_line > spec.last_dirty_vis
                    && self.checkpoints.get(slot) == Some(&stepper.state)
                {
                    if let Some(outcome) =
                        finish_converged(next_line, spec.visible, spec.prev, out_spans, out_states)
                    {
                        return outcome;
                    }
                } else {
                    self.store_checkpoint(slot, &stepper.state);
                }
            }
            if collect
                && idx >= spec.last_dirty_vis
                && spec.prev.state_after(idx) == Some(&stepper.state)
                && let Some(outcome) =
                    finish_converged(next_line, spec.visible, spec.prev, out_spans, out_states)
            {
                return outcome;
            }
        }
        EditScan::Diverged(stepper.into_checkpoint())
    }

    fn advance_window(
        &mut self,
        buffer: &CodeBuffer,
        anchor_idx: usize,
        visible: Range<usize>,
        ctx: &HighlightCtx<'_>,
    ) {
        let anchor_line = anchor_idx * CHECKPOINT_STRIDE;
        let state = self.checkpoints[anchor_idx].clone();
        let cap = visible.end.saturating_sub(visible.start);
        let mut spans = Vec::with_capacity(cap);
        let mut states = Vec::with_capacity(cap);
        let end = self.parse_range(
            buffer,
            anchor_line..visible.end,
            visible.start,
            state,
            ctx,
            &mut spans,
            &mut states,
        );
        self.window_start = visible.start;
        self.window_spans = spans;
        self.window_states = states;
        self.end_state = Some((visible.end, end));
    }

    fn rehighlight_theme(
        &mut self,
        buffer: &CodeBuffer,
        visible: Range<usize>,
        ctx: &HighlightCtx<'_>,
    ) {
        self.window_spans.clear();
        self.window_states.clear();
        self.end_state = None;
        let anchor_idx = (visible.start / CHECKPOINT_STRIDE).min(self.checkpoints.len() - 1);
        self.advance_window(buffer, anchor_idx, visible, ctx);
    }

    fn is_clean_for(&self, buffer_version: u64, dark_mode: bool, visible: &Range<usize>) -> bool {
        !self.checkpoints.is_empty()
            && self.dark_mode == dark_mode
            && self.buffer_version == buffer_version
            && visible.start >= self.window_start
            && visible.end <= self.window_start + self.window_spans.len()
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
        if self.scroll_forward_overlap(buffer, &visible, prev_start, prev_end, ctx)
            || self.scroll_backward_overlap(buffer, &visible, prev_start, prev_end, ctx)
        {
            return;
        }
        let anchor_idx = (visible.start / CHECKPOINT_STRIDE).min(self.checkpoints.len() - 1);
        self.advance_window(buffer, anchor_idx, visible, ctx);
    }

    fn scroll_forward_overlap(
        &mut self,
        buffer: &CodeBuffer,
        visible: &Range<usize>,
        prev_start: usize,
        prev_end: usize,
        ctx: &HighlightCtx<'_>,
    ) -> bool {
        if visible.start < prev_start || visible.start > prev_end || visible.end <= prev_end {
            return false;
        }
        let Some((_, state)) = self.end_state.take_if(|(line, _)| *line == prev_end) else {
            return false;
        };
        let mut spans = std::mem::take(&mut self.window_spans);
        let mut states = std::mem::take(&mut self.window_states);
        // Keep up to one checkpoint stride behind the viewport so short reverse
        // scrolls stay cache hits instead of reparsing from the prior checkpoint.
        let keep_from = visible.start.saturating_sub(CHECKPOINT_STRIDE);
        let drop_prefix = keep_from.saturating_sub(prev_start);
        spans.drain(..drop_prefix);
        states.drain(..drop_prefix);
        let added = visible.end - prev_end;
        spans.reserve(added);
        states.reserve(added);
        let end = self.parse_range(
            buffer,
            prev_end..visible.end,
            prev_end,
            state,
            ctx,
            &mut spans,
            &mut states,
        );
        self.window_start = prev_start + drop_prefix;
        self.window_spans = spans;
        self.window_states = states;
        self.end_state = Some((visible.end, end));
        true
    }

    fn scroll_backward_overlap(
        &mut self,
        buffer: &CodeBuffer,
        visible: &Range<usize>,
        prev_start: usize,
        prev_end: usize,
        ctx: &HighlightCtx<'_>,
    ) -> bool {
        if visible.start >= prev_start || visible.end <= prev_start || visible.end > prev_end {
            return false;
        }
        let anchor_idx = (visible.start / CHECKPOINT_STRIDE).min(self.checkpoints.len() - 1);
        let anchor_line = anchor_idx * CHECKPOINT_STRIDE;
        let state = self.checkpoints[anchor_idx].clone();
        // Collect from the checkpoint anchor so line-by-line upward scrolling
        // hits the cache across the whole checkpoint block instead of reparsing it.
        let collect_from = anchor_line.min(visible.start);
        let keep_end = prev_end.min(visible.end + CHECKPOINT_STRIDE);
        let keep_overlap = keep_end - prev_start;
        let cap = (prev_start - collect_from) + keep_overlap;
        let mut spans = Vec::with_capacity(cap);
        let mut states = Vec::with_capacity(cap);
        let _ = self.parse_range(
            buffer,
            anchor_line..prev_start,
            collect_from,
            state,
            ctx,
            &mut spans,
            &mut states,
        );
        spans.extend(self.window_spans.drain(..keep_overlap));
        states.extend(self.window_states.drain(..keep_overlap));
        self.window_start = collect_from;
        self.end_state = states.last().cloned().map(|last| (keep_end, last));
        self.window_spans = spans;
        self.window_states = states;
        true
    }

    fn store_checkpoint(&mut self, slot: usize, state: &LineCheckpoint) {
        if slot < self.checkpoints.len() {
            self.checkpoints[slot] = state.clone();
        } else {
            debug_assert_eq!(slot, self.checkpoints.len());
            self.checkpoints.push(state.clone());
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
        theme_changed: bool,
    ) -> bool {
        let prev_start = cache.window_start;
        let prev_spans = std::mem::take(&mut cache.window_spans);
        let prev_states = std::mem::take(&mut cache.window_states);
        // Old spans carry the prior theme's colors and cannot be reused across a theme switch.
        let prev = if theme_changed {
            PrevWindow {
                start: 0,
                spans: &[],
                states: &[],
            }
        } else {
            PrevWindow {
                start: prev_start,
                spans: &prev_spans,
                states: &prev_states,
            }
        };
        let prev_line_count = cache.line_count;
        let prev_versions_len = cache.line_versions.len();
        let line_count = buffer.line_count();
        let dirty_from = cache.first_dirty_line(buffer, visible.end);

        cache.buffer_version = buffer.version();
        cache.line_count = line_count;
        if prev_line_count != line_count {
            return self.prepare_line_count_edit(cache, buffer, visible, dirty_from, &prev, ctx);
        }
        self.prepare_same_line_count_edit(
            cache,
            buffer,
            visible,
            dirty_from,
            prev_versions_len,
            &prev,
            ctx,
        )
    }

    fn prepare_line_count_edit(
        &self,
        cache: &mut HighlightCacheState,
        buffer: &CodeBuffer,
        visible: Range<usize>,
        dirty_from: usize,
        prev: &PrevWindow<'_>,
        ctx: &HighlightCtx<'_>,
    ) -> bool {
        cache.truncate_from(dirty_from);
        cache.ensure_root_checkpoint(self.syntax);
        let (mut spans, mut states, collect_from, start_line, initial_state) =
            seed_preserved_prefix(cache, &visible, dirty_from, prev);
        let end = cache.parse_range(
            buffer,
            start_line..visible.end,
            collect_from,
            initial_state,
            ctx,
            &mut spans,
            &mut states,
        );
        cache.window_start = visible.start;
        cache.window_spans = spans;
        cache.window_states = states;
        cache.end_state = Some((visible.end, end));
        true
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "internal edit reconciler sharing snapshot bounds and highlight context"
    )]
    fn prepare_same_line_count_edit(
        &self,
        cache: &mut HighlightCacheState,
        buffer: &CodeBuffer,
        visible: Range<usize>,
        dirty_from: usize,
        prev_versions_len: usize,
        prev: &PrevWindow<'_>,
        ctx: &HighlightCtx<'_>,
    ) -> bool {
        let (last_dirty_vis, first_dirty_after) =
            cache.dirty_bounds(buffer, dirty_from, visible.end);
        if dirty_from >= visible.end {
            if let Some(first_after) = first_dirty_after {
                cache.truncate_from(first_after);
            }
            if prev.covers(&visible) {
                cache.window_start = visible.start;
                cache.window_spans = prev.slice(&visible).to_vec();
                cache.window_states = prev.states_slice(&visible).to_vec();
            } else {
                cache.rehighlight_theme(buffer, visible, ctx);
            }
            return first_dirty_after.is_some();
        }

        cache.ensure_root_checkpoint(self.syntax);
        let (mut spans, mut states, collect_from, start_line, initial_state) =
            seed_preserved_prefix(cache, &visible, dirty_from, prev);
        let spec = EditScanSpec {
            start_line,
            initial_state,
            collect_from,
            visible: &visible,
            last_dirty_vis,
            prev,
        };
        let scan = cache.scan_edit_until_converged(buffer, &spec, ctx, &mut spans, &mut states);
        finish_same_line_count_scan(
            cache,
            buffer,
            visible,
            dirty_from,
            prev_versions_len,
            first_dirty_after,
            prev,
            ctx,
            spans,
            states,
            scan,
        )
    }
}

fn finish_converged(
    next_line: usize,
    visible: &Range<usize>,
    prev: &PrevWindow<'_>,
    out_spans: &mut Vec<Vec<CodeSpan>>,
    out_states: &mut Vec<LineCheckpoint>,
) -> Option<EditScan> {
    if next_line <= visible.start {
        if prev.covers(visible) {
            out_spans.clear();
            out_states.clear();
            out_spans.extend_from_slice(prev.slice(visible));
            out_states.extend_from_slice(prev.states_slice(visible));
            return Some(EditScan::ConvergedWindowComplete);
        }
        return Some(EditScan::ConvergedBeforeVisible);
    }
    let tail = next_line..visible.end;
    if tail.is_empty() || prev.covers(&tail) {
        out_spans.extend_from_slice(prev.slice(&tail));
        out_states.extend_from_slice(prev.states_slice(&tail));
        return Some(EditScan::ConvergedWindowComplete);
    }
    None
}

fn seed_preserved_prefix(
    cache: &HighlightCacheState,
    visible: &Range<usize>,
    dirty_from: usize,
    prev: &PrevWindow<'_>,
) -> (
    Vec<Vec<CodeSpan>>,
    Vec<LineCheckpoint>,
    usize,
    usize,
    LineCheckpoint,
) {
    let cap = visible.end.saturating_sub(visible.start);
    let mut spans = Vec::with_capacity(cap);
    let mut states = Vec::with_capacity(cap);
    let prefix = visible.start..dirty_from.clamp(visible.start, visible.end);
    let collect_from = if !prefix.is_empty() && prev.covers(&prefix) {
        spans.extend_from_slice(prev.slice(&prefix));
        states.extend_from_slice(prev.states_slice(&prefix));
        prefix.end
    } else {
        visible.start
    };
    if let Some(prev_line) = collect_from.checked_sub(1)
        && prev_line < dirty_from
        && let Some(st) = prev.state_after(prev_line)
    {
        return (spans, states, collect_from, collect_from, st.clone());
    }
    let anchor_idx =
        (dirty_from.min(collect_from) / CHECKPOINT_STRIDE).min(cache.checkpoints.len() - 1);
    (
        spans,
        states,
        collect_from,
        anchor_idx * CHECKPOINT_STRIDE,
        cache.checkpoints[anchor_idx].clone(),
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "completes same-line-count edit reconciliation from scan outcome"
)]
fn finish_same_line_count_scan(
    cache: &mut HighlightCacheState,
    buffer: &CodeBuffer,
    visible: Range<usize>,
    dirty_from: usize,
    prev_versions_len: usize,
    first_dirty_after: Option<usize>,
    prev: &PrevWindow<'_>,
    ctx: &HighlightCtx<'_>,
    spans: Vec<Vec<CodeSpan>>,
    states: Vec<LineCheckpoint>,
    scan: EditScan,
) -> bool {
    match scan {
        EditScan::ConvergedWindowComplete => {
            if let Some(first_after) = first_dirty_after {
                cache.truncate_from(first_after);
            }
            cache.window_start = visible.start;
            cache.window_spans = spans;
            cache.window_states = states;
            if cache
                .end_state
                .as_ref()
                .is_some_and(|(end, _)| *end != visible.end)
            {
                cache.end_state = None;
            }
            cache.downstream_spans_changed(dirty_from, prev)
        }
        EditScan::ConvergedBeforeVisible => {
            if let Some(first_after) = first_dirty_after {
                cache.truncate_from(first_after);
            }
            cache.rehighlight_theme(buffer, visible, ctx);
            cache.downstream_spans_changed(dirty_from, prev)
        }
        EditScan::Diverged(state) => {
            cache.truncate_from(visible.end);
            cache.window_start = visible.start;
            cache.window_spans = spans;
            cache.window_states = states;
            cache.end_state = Some((visible.end, state));
            prev_versions_len > visible.end || cache.downstream_spans_changed(dirty_from, prev)
        }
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
}
