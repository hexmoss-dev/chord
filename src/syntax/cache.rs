use std::ops::Range;

use meridian_toolkit::{CodeBuffer, CodeSpan};
use syntect::{
    highlighting::{Color as SyntectColor, HighlightState, Highlighter},
    parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet},
};

use super::{CHECKPOINT_STRIDE, SyntectHighlighter, advance_scope_only, highlight_visible_line};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct LineCheckpoint {
    pub(super) parse: ParseState,
    pub(super) scope: ScopeStack,
}

pub(super) struct HighlightCtx<'a> {
    pub(super) syntaxes: &'a SyntaxSet,
    pub(super) highlighter: &'a Highlighter<'a>,
    pub(super) default_fg: Option<SyntectColor>,
}

struct PrevWindow {
    start: usize,
    spans: Vec<Vec<CodeSpan>>,
    states: Vec<Option<LineCheckpoint>>,
}

impl PrevWindow {
    fn empty() -> Self {
        Self {
            start: 0,
            spans: Vec::new(),
            states: Vec::new(),
        }
    }

    fn from_parts(start: usize, spans: Vec<Vec<CodeSpan>>, states: Vec<LineCheckpoint>) -> Self {
        Self {
            start,
            spans,
            states: states.into_iter().map(Some).collect(),
        }
    }

    fn end(&self) -> usize {
        self.start + self.spans.len()
    }

    fn covers(&self, range: &Range<usize>) -> bool {
        range.start >= self.start && range.end <= self.end()
    }

    fn take_into(
        &mut self,
        range: &Range<usize>,
        out_spans: &mut Vec<Vec<CodeSpan>>,
        out_states: &mut Vec<LineCheckpoint>,
    ) {
        let lo = range.start - self.start;
        let hi = range.end - self.start;
        for idx in lo..hi {
            out_spans.push(std::mem::take(&mut self.spans[idx]));
            if let Some(state) = self.states[idx].take() {
                out_states.push(state);
            }
        }
    }

    fn spans_at(&self, line: usize) -> Option<&[CodeSpan]> {
        let rel = line.checked_sub(self.start)?;
        self.spans.get(rel).map(Vec::as_slice)
    }

    fn state_after(&self, line: usize) -> Option<&LineCheckpoint> {
        let rel = line.checked_sub(self.start)?;
        self.states.get(rel)?.as_ref()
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

    fn current_scope(&self) -> &ScopeStack {
        self.hl_state
            .as_ref()
            .map_or(&self.state.scope, |hl| &hl.path)
    }

    fn snapshot(&self) -> LineCheckpoint {
        LineCheckpoint {
            parse: self.state.parse.clone(),
            scope: self.current_scope().clone(),
        }
    }

    fn matches_checkpoint(&self, other: &LineCheckpoint) -> bool {
        self.state.parse == other.parse && self.current_scope() == &other.scope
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
    dirty_from: usize,
    visible: &'a Range<usize>,
    last_dirty_vis: usize,
}

enum EditScan {
    ConvergedWindowComplete {
        downstream_changed: bool,
    },
    ConvergedBeforeVisible,
    Diverged {
        state: LineCheckpoint,
        downstream_changed: bool,
    },
}

#[derive(Default)]
pub(super) struct HighlightCacheState {
    pub(super) dark_mode: bool,
    pub(super) buffer_version: u64,
    pub(super) line_count: usize,
    line_versions: Vec<u64>,
    pub(super) checkpoints: Vec<LineCheckpoint>,
    pub(super) window_start: usize,
    pub(super) window_spans: Vec<Vec<CodeSpan>>,
    window_states: Vec<LineCheckpoint>,
    end_state: Option<(usize, LineCheckpoint)>,
    #[cfg(test)]
    pub(super) parsed_lines: usize,
}

impl HighlightCacheState {
    pub(super) fn reset(&mut self, dark_mode: bool) {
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

    pub(super) fn ensure_root_checkpoint(&mut self, syntax: &'static SyntaxReference) {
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

    fn downstream_spans_changed(&self, dirty_from: usize, prev: &PrevWindow) -> bool {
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
            if collect && need_cp {
                let snap = stepper.snapshot();
                self.store_checkpoint(next_line / CHECKPOINT_STRIDE, &snap);
                out_states.push(snap);
            } else if collect {
                out_states.push(stepper.snapshot());
            } else if need_cp {
                let snap = stepper.snapshot();
                self.store_checkpoint(next_line / CHECKPOINT_STRIDE, &snap);
            }
        }
        stepper.into_checkpoint()
    }

    fn scan_edit_until_converged(
        &mut self,
        buffer: &CodeBuffer,
        spec: &EditScanSpec<'_>,
        prev: &mut PrevWindow,
        ctx: &HighlightCtx<'_>,
        out_spans: &mut Vec<Vec<CodeSpan>>,
        out_states: &mut Vec<LineCheckpoint>,
    ) -> EditScan {
        let mut stepper = LineStepper::new(spec.initial_state.clone(), ctx);
        let mut downstream_changed = false;
        for idx in spec.start_line..spec.visible.end {
            let line_text = buffer.line(idx).unwrap_or("");
            let collect = idx >= spec.collect_from;
            stepper.step(line_text, collect, out_spans);
            #[cfg(test)]
            {
                self.parsed_lines += 1;
            }
            if collect
                && idx > spec.dirty_from
                && !downstream_changed
                && let Some(old_spans) = prev.spans_at(idx)
                && let Some(new_spans) = out_spans.last()
                && old_spans != new_spans.as_slice()
            {
                downstream_changed = true;
            }
            self.record_line_version(idx, buffer.line_version(idx).unwrap_or(0));
            let next_line = idx + 1;
            let at_cp = next_line.is_multiple_of(CHECKPOINT_STRIDE);
            if collect {
                out_states.push(stepper.snapshot());
            }
            if at_cp {
                let slot = next_line / CHECKPOINT_STRIDE;
                let matches_cp = next_line > spec.last_dirty_vis
                    && self
                        .checkpoints
                        .get(slot)
                        .is_some_and(|cp| stepper.matches_checkpoint(cp));
                if matches_cp {
                    if let Some(outcome) = finish_converged(
                        next_line,
                        spec.visible,
                        prev,
                        out_spans,
                        out_states,
                        downstream_changed,
                    ) {
                        return outcome;
                    }
                } else if collect && let Some(snap) = out_states.last() {
                    self.store_checkpoint(slot, snap);
                } else {
                    let snap = stepper.snapshot();
                    self.store_checkpoint(slot, &snap);
                }
            }
            if collect
                && idx >= spec.last_dirty_vis
                && prev
                    .state_after(idx)
                    .is_some_and(|st| stepper.matches_checkpoint(st))
                && let Some(outcome) = finish_converged(
                    next_line,
                    spec.visible,
                    prev,
                    out_spans,
                    out_states,
                    downstream_changed,
                )
            {
                return outcome;
            }
        }
        EditScan::Diverged {
            state: stepper.into_checkpoint(),
            downstream_changed,
        }
    }

    pub(super) fn advance_window(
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

    pub(super) fn rehighlight_theme(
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

    pub(super) fn is_clean_for(
        &self,
        buffer_version: u64,
        dark_mode: bool,
        visible: &Range<usize>,
    ) -> bool {
        !self.checkpoints.is_empty()
            && self.dark_mode == dark_mode
            && self.buffer_version == buffer_version
            && visible.start >= self.window_start
            && visible.end <= self.window_start + self.window_spans.len()
    }

    pub(super) fn scroll_window(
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

impl SyntectHighlighter {
    pub(super) fn prepare_after_edit(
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
        let mut prev = if theme_changed {
            PrevWindow::empty()
        } else {
            PrevWindow::from_parts(prev_start, prev_spans, prev_states)
        };
        let prev_line_count = cache.line_count;
        let prev_versions_len = cache.line_versions.len();
        let line_count = buffer.line_count();
        let dirty_from = cache.first_dirty_line(buffer, visible.end);

        cache.buffer_version = buffer.version();
        cache.line_count = line_count;
        if prev_line_count != line_count {
            return self
                .prepare_line_count_edit(cache, buffer, visible, dirty_from, &mut prev, ctx);
        }
        self.prepare_same_line_count_edit(
            cache,
            buffer,
            visible,
            dirty_from,
            prev_versions_len,
            &mut prev,
            ctx,
        )
    }

    fn prepare_line_count_edit(
        &self,
        cache: &mut HighlightCacheState,
        buffer: &CodeBuffer,
        visible: Range<usize>,
        dirty_from: usize,
        prev: &mut PrevWindow,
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
        prev: &mut PrevWindow,
        ctx: &HighlightCtx<'_>,
    ) -> bool {
        let (last_dirty_vis, first_dirty_after) =
            cache.dirty_bounds(buffer, dirty_from, visible.end);
        if dirty_from >= visible.end {
            if let Some(first_after) = first_dirty_after {
                cache.truncate_from(first_after);
            }
            if prev.covers(&visible) {
                let cap = visible.end.saturating_sub(visible.start);
                let mut spans = Vec::with_capacity(cap);
                let mut states = Vec::with_capacity(cap);
                prev.take_into(&visible, &mut spans, &mut states);
                cache.window_start = visible.start;
                cache.window_spans = spans;
                cache.window_states = states;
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
            dirty_from,
            visible: &visible,
            last_dirty_vis,
        };
        let scan =
            cache.scan_edit_until_converged(buffer, &spec, prev, ctx, &mut spans, &mut states);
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
    prev: &mut PrevWindow,
    out_spans: &mut Vec<Vec<CodeSpan>>,
    out_states: &mut Vec<LineCheckpoint>,
    downstream_changed: bool,
) -> Option<EditScan> {
    if next_line <= visible.start {
        if prev.covers(visible) {
            out_spans.clear();
            out_states.clear();
            prev.take_into(visible, out_spans, out_states);
            return Some(EditScan::ConvergedWindowComplete {
                downstream_changed: false,
            });
        }
        return Some(EditScan::ConvergedBeforeVisible);
    }
    let tail = next_line..visible.end;
    if tail.is_empty() || prev.covers(&tail) {
        if !tail.is_empty() {
            prev.take_into(&tail, out_spans, out_states);
        }
        return Some(EditScan::ConvergedWindowComplete { downstream_changed });
    }
    None
}

fn seed_preserved_prefix(
    cache: &HighlightCacheState,
    visible: &Range<usize>,
    dirty_from: usize,
    prev: &mut PrevWindow,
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
        prev.take_into(&prefix, &mut spans, &mut states);
        prefix.end
    } else {
        visible.start
    };
    if let Some(prev_line) = collect_from.checked_sub(1)
        && prev_line < dirty_from
    {
        if collect_from > visible.start
            && let Some(st) = states.last().cloned()
        {
            return (spans, states, collect_from, collect_from, st);
        }
        if let Some(st) = prev.state_after(prev_line) {
            return (spans, states, collect_from, collect_from, st.clone());
        }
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
    prev: &PrevWindow,
    ctx: &HighlightCtx<'_>,
    spans: Vec<Vec<CodeSpan>>,
    states: Vec<LineCheckpoint>,
    scan: EditScan,
) -> bool {
    match scan {
        EditScan::ConvergedWindowComplete { downstream_changed } => {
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
            downstream_changed
        }
        EditScan::ConvergedBeforeVisible => {
            if let Some(first_after) = first_dirty_after {
                cache.truncate_from(first_after);
            }
            cache.rehighlight_theme(buffer, visible, ctx);
            cache.downstream_spans_changed(dirty_from, prev)
        }
        EditScan::Diverged {
            state,
            downstream_changed,
        } => {
            cache.truncate_from(visible.end);
            cache.window_start = visible.start;
            cache.window_spans = spans;
            cache.window_states = states;
            cache.end_state = Some((visible.end, state));
            prev_versions_len > visible.end || downstream_changed
        }
    }
}
