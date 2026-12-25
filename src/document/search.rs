use std::ops::Range;

use meridian_toolkit::CodeMatch;

use super::{Document, HIGHLIGHT_OVERSCAN_LINES, HIGHLIGHT_WINDOW_THRESHOLD};
use crate::search;

impl Document {
    pub fn refresh_search(&mut self) {
        let version = self.handle.version();
        let compiled = match self.search.compiled_regex() {
            Ok(regex) => regex.cloned(),
            Err(error) => {
                self.search.matches.clear();
                self.search.regex_error = Some(error.to_string());
                self.search.buffer_version = version;
                self.search.active_match = None;
                self.search.highlight_window = 0..0;
                return;
            }
        };
        let outcome = self.handle.with_buffer(|buffer| {
            search::find_all_with_compiled(buffer, &self.search.params, compiled.as_ref())
        });
        self.search.matches = outcome.matches;
        self.search.regex_error = outcome.regex_error;
        self.search.buffer_version = version;
        self.search.active_match =
            search::active_match_index(&self.search.matches, self.handle.selection());
        self.search.highlight_window = 0..0;
        let _ = self.sync_highlight_window();
    }

    /// Updates `search.active_match` (or refreshes stale matches) and reports whether UI state changed.
    pub fn sync_search_selection(&mut self) -> bool {
        if !self.search.open {
            return false;
        }
        if self.search.buffer_version != self.handle.version() {
            self.refresh_search();
            return true;
        }
        let next = search::active_match_index(&self.search.matches, self.handle.selection());
        let match_changed = next != self.search.active_match;
        self.search.active_match = next;
        match_changed | self.sync_highlight_window()
    }

    /// Ensures `search.highlight_window` covers the current visible viewport.
    pub fn sync_highlight_window(&mut self) -> bool {
        if !self.uses_windowed_highlights() {
            let had = !self.search.highlight_window.is_empty();
            self.search.highlight_window = 0..0;
            return had;
        }
        let line_count = self.handle.line_count();
        let visible = self.handle.visible_line_range();
        let start = visible.start.min(line_count);
        let end = visible.end.max(start.saturating_add(1)).min(line_count);
        self.expand_highlight_window_for(start..end, line_count)
    }

    fn sync_highlight_window_for_match(&mut self, found: CodeMatch) -> bool {
        if !self.uses_windowed_highlights() {
            let had = !self.search.highlight_window.is_empty();
            self.search.highlight_window = 0..0;
            return had;
        }
        let line_count = self.handle.line_count();
        let visible = self.handle.visible_line_range();
        let match_end = found.end.line.saturating_add(1).min(line_count);
        let match_start = found.start.line.min(match_end);
        let target = if visible.start <= match_start && match_start < visible.end {
            visible.start.min(match_start)..visible.end.max(match_end).min(line_count)
        } else {
            match_start..match_end.max(match_start.saturating_add(1)).min(line_count)
        };
        self.expand_highlight_window_for(target, line_count)
    }

    fn expand_highlight_window_for(&mut self, target: Range<usize>, line_count: usize) -> bool {
        if line_count == 0 || target.is_empty() {
            return false;
        }
        let cur = &self.search.highlight_window;
        if !cur.is_empty() && cur.start <= target.start && target.end <= cur.end {
            return false;
        }
        let start = target.start.saturating_sub(HIGHLIGHT_OVERSCAN_LINES);
        let end = target
            .end
            .saturating_add(HIGHLIGHT_OVERSCAN_LINES)
            .min(line_count);
        self.search.highlight_window = start..end;
        true
    }

    pub fn invalidate_highlight_window(&mut self) {
        if self.uses_windowed_highlights() {
            self.search.highlight_window = 0..0;
        }
    }

    /// Returns the search match slice and remapped active index for the editor view.
    pub fn visible_search_highlights(&self) -> (Vec<CodeMatch>, Option<usize>) {
        if !self.search.open || self.search.matches.is_empty() {
            return (Vec::new(), None);
        }
        if self.search.matches.len() <= HIGHLIGHT_WINDOW_THRESHOLD {
            return (self.search.matches.clone(), self.search.active_match);
        }
        let window = if self.search.highlight_window.is_empty() {
            let vis = self.handle.visible_line_range();
            let line_count = self.handle.line_count();
            vis.start.saturating_sub(HIGHLIGHT_OVERSCAN_LINES)
                ..vis
                    .end
                    .saturating_add(HIGHLIGHT_OVERSCAN_LINES)
                    .min(line_count)
        } else {
            self.search.highlight_window.clone()
        };
        search::matches_in_line_range(&self.search.matches, window, self.search.active_match)
    }

    pub fn uses_windowed_highlights(&self) -> bool {
        self.search.open && self.search.matches.len() > HIGHLIGHT_WINDOW_THRESHOLD
    }

    fn ensure_search_current(&mut self) {
        if self.search.params.query.is_empty() {
            return;
        }
        if self.search.buffer_version == self.handle.version() {
            let _ = self.sync_search_selection();
        } else {
            self.refresh_search();
        }
    }

    pub fn select_match_at(&mut self, index: usize) {
        let Some(found) = self.search.matches.get(index).copied() else {
            return;
        };
        self.handle.set_selection(found.start, found.end);
        self.last_cursor_line_col = self.handle.cursor_line_col();
        self.search.active_match = Some(index);
        let _ = self.sync_highlight_window_for_match(found);
    }

    pub fn find_next(&mut self) {
        self.ensure_search_current();
        let cursor = self.handle.cursor();
        let selection = self.handle.selection();
        if let Some(index) = search::next_match_index(&self.search.matches, cursor, selection) {
            self.select_match_at(index);
        }
    }

    pub fn find_previous(&mut self) {
        self.ensure_search_current();
        let cursor = self.handle.cursor();
        let selection = self.handle.selection();
        if let Some(index) = search::prev_match_index(&self.search.matches, cursor, selection) {
            self.select_match_at(index);
        }
    }

    pub fn replace_current(&mut self) {
        self.ensure_search_current();
        let compiled = self.search.compiled_regex().ok().flatten().cloned();
        if let Some(index) = self.search.active_match
            && let Some(target) = self.search.matches.get(index).copied()
            && let Some(end) = search::replace_match_with_compiled(
                &self.handle,
                target,
                &self.search.replacement,
                &self.search.params,
                compiled.as_ref(),
            )
        {
            self.handle.set_cursor(end.line, end.col);
            self.sync_tracking();
            let _ = self.refresh_highlighter_if_first_line_changed();
            self.refresh_search();
            self.find_next();
            return;
        }
        self.find_next();
    }

    pub fn replace_all(&mut self) -> usize {
        self.ensure_search_current();
        let compiled = self.search.compiled_regex().ok().flatten().cloned();
        let count = search::replace_all_with_compiled(
            &self.handle,
            &self.search.matches,
            &self.search.replacement,
            &self.search.params,
            compiled.as_ref(),
        );
        self.sync_tracking();
        let _ = self.refresh_highlighter_if_first_line_changed();
        self.refresh_search();
        count
    }
}
