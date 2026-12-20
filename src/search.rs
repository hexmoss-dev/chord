//! Literal and regular-expression find and replace over [`CodeBuffer`] and [`CodeEditorHandle`].

use std::ops::Range;

use meridian_toolkit::{CodeBuffer, CodeEditorHandle, CodeMatch, CodePos, SearchOptions};
use regex::{Regex, RegexBuilder};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchParams {
    pub query: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchOutcome {
    pub matches: Vec<CodeMatch>,
    pub regex_error: Option<String>,
}

/// Finds all matches for `params` inside `buffer`.
#[cfg(test)]
pub fn find_all(buffer: &CodeBuffer, params: &SearchParams) -> SearchOutcome {
    if params.query.is_empty() {
        return SearchOutcome::default();
    }
    if !params.regex {
        return find_literal_all(buffer, params);
    }
    match compile_regex(params) {
        Ok(compiled) => find_all_with_compiled(buffer, params, Some(&compiled)),
        Err(error) => SearchOutcome {
            matches: Vec::new(),
            regex_error: Some(error.to_string()),
        },
    }
}

/// Finds all matches for `params`, reusing `compiled` when `params.regex` is enabled.
pub fn find_all_with_compiled(
    buffer: &CodeBuffer,
    params: &SearchParams,
    compiled: Option<&Regex>,
) -> SearchOutcome {
    if params.query.is_empty() {
        return SearchOutcome::default();
    }
    if !params.regex {
        return find_literal_all(buffer, params);
    }
    let owned;
    let regex = if let Some(cached) = compiled {
        cached
    } else {
        match compile_regex(params) {
            Ok(built) => {
                owned = built;
                &owned
            }
            Err(error) => {
                return SearchOutcome {
                    matches: Vec::new(),
                    regex_error: Some(error.to_string()),
                };
            }
        }
    };
    let matches = if is_single_line_pattern(&params.query) {
        find_regex_matches_per_line(buffer, regex)
    } else {
        find_regex_matches_multiline(buffer, regex)
    };
    SearchOutcome {
        matches,
        regex_error: None,
    }
}

fn find_literal_all(buffer: &CodeBuffer, params: &SearchParams) -> SearchOutcome {
    let options = SearchOptions::new()
        .case_sensitive(params.case_sensitive)
        .whole_word(params.whole_word);
    SearchOutcome {
        matches: buffer.find_matches(&params.query, options),
        regex_error: None,
    }
}

pub fn compile_regex(params: &SearchParams) -> Result<Regex, regex::Error> {
    let pattern = if params.whole_word {
        format!(r"\b(?:{})\b", params.query)
    } else {
        params.query.clone()
    };
    RegexBuilder::new(&pattern)
        .case_insensitive(!params.case_sensitive)
        .multi_line(true)
        .build()
}

/// Conservative check for regex patterns guaranteed not to match `\n` or depend
/// on whole-buffer anchors (`\A`/`\z`), allowing per-line scanning without joining.
fn is_single_line_pattern(pattern: &str) -> bool {
    let bytes = pattern.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() {
        let byte = bytes[idx];
        let next = bytes.get(idx + 1).copied();
        if byte < 0x20
            || (byte == b'[' && matches!(next, Some(b'^' | b':')))
            || (byte == b'(' && next == Some(b'?'))
        {
            return false;
        }
        if byte == b'\\' {
            let Some(escaped) = next else {
                return false;
            };
            if !matches!(escaped, b'd' | b'w' | b'b' | b'B' | b'S')
                && !escaped.is_ascii_punctuation()
            {
                return false;
            }
            idx += 2;
            continue;
        }
        idx += 1;
    }
    true
}

fn find_regex_matches_per_line(buffer: &CodeBuffer, regex: &Regex) -> Vec<CodeMatch> {
    let mut matches = Vec::new();
    for line_idx in 0..buffer.line_count() {
        let Some(line) = buffer.line(line_idx) else {
            continue;
        };
        for found in regex.find_iter(line) {
            if !found.is_empty() {
                matches.push(CodeMatch::new(
                    CodePos::new(line_idx, found.start()),
                    CodePos::new(line_idx, found.end()),
                ));
            }
        }
    }
    matches
}

fn normalized_text_and_offsets(buffer: &CodeBuffer) -> (String, Vec<usize>) {
    let line_count = buffer.line_count();
    let total_bytes: usize = (0..line_count)
        .map(|idx| buffer.line(idx).map_or(0, str::len))
        .sum::<usize>()
        + line_count.saturating_sub(1);
    let mut offsets = Vec::with_capacity(line_count);
    let mut joined = String::with_capacity(total_bytes);
    for idx in 0..line_count {
        offsets.push(joined.len());
        if let Some(line) = buffer.line(idx) {
            joined.push_str(line);
        }
        if idx + 1 < line_count {
            joined.push('\n');
        }
    }
    (joined, offsets)
}

fn offset_to_pos(offsets: &[usize], byte_offset: usize) -> CodePos {
    let line = offsets
        .partition_point(|&start| start <= byte_offset)
        .saturating_sub(1);
    CodePos::new(line, byte_offset.saturating_sub(offsets[line]))
}

fn find_regex_matches_multiline(buffer: &CodeBuffer, regex: &Regex) -> Vec<CodeMatch> {
    let (joined, offsets) = normalized_text_and_offsets(buffer);
    regex
        .find_iter(&joined)
        .filter(|found| !found.is_empty())
        .map(|found| {
            CodeMatch::new(
                offset_to_pos(&offsets, found.start()),
                offset_to_pos(&offsets, found.end()),
            )
        })
        .collect()
}

/// Replaces one `target` match in `handle`, expanding regex captures when `params.regex` is set.
pub fn replace_match_with_compiled(
    handle: &CodeEditorHandle,
    target: CodeMatch,
    replacement: &str,
    params: &SearchParams,
    compiled: Option<&Regex>,
) -> Option<CodePos> {
    let expanded = if params.regex && replacement.contains('$') {
        let regex = compiled?;
        handle.with_buffer(|buffer| {
            let mut out = String::new();
            if target.start.line == target.end.line && is_single_line_pattern(&params.query) {
                let line = buffer.line(target.start.line).unwrap_or("");
                push_expanded_regex(
                    regex,
                    line,
                    target.start.col,
                    target.end.col,
                    replacement,
                    &mut out,
                );
            } else {
                let (joined, offsets) = normalized_text_and_offsets(buffer);
                let start = offsets[target.start.line] + target.start.col;
                let end = offsets[target.end.line] + target.end.col;
                push_expanded_regex(regex, &joined, start, end, replacement, &mut out);
            }
            out
        })
    } else {
        replacement.to_owned()
    };
    Some(handle.replace_range(target.start, target.end, &expanded))
}

/// Replaces every match in `matches` inside one undoable transaction.
#[cfg(test)]
pub fn replace_all_matches(
    handle: &CodeEditorHandle,
    matches: &[CodeMatch],
    replacement: &str,
    params: &SearchParams,
) -> usize {
    let compiled = if params.regex && replacement.contains('$') {
        compile_regex(params).ok()
    } else {
        None
    };
    replace_all_with_compiled(handle, matches, replacement, params, compiled.as_ref())
}

pub fn replace_all_with_compiled(
    handle: &CodeEditorHandle,
    matches: &[CodeMatch],
    replacement: &str,
    params: &SearchParams,
    compiled: Option<&Regex>,
) -> usize {
    if matches.is_empty() {
        return 0;
    }
    if !params.regex || !replacement.contains('$') {
        return handle.replace_all(matches, replacement);
    }
    let Some(regex) = compiled else {
        return 0;
    };
    let (joined, offsets) = handle.with_buffer(normalized_text_and_offsets);
    let first = matches[0];
    let last = matches[matches.len() - 1];
    let span_start = offsets[first.start.line] + first.start.col;
    let span_end = offsets[last.end.line] + last.end.col;

    let mut rebuilt = String::with_capacity(span_end.saturating_sub(span_start));
    let mut cursor = span_start;
    for found in matches {
        let start = offsets[found.start.line] + found.start.col;
        let end = offsets[found.end.line] + found.end.col;
        if start < cursor || end > span_end {
            continue;
        }
        rebuilt.push_str(&joined[cursor..start]);
        push_expanded_regex(regex, &joined, start, end, replacement, &mut rebuilt);
        cursor = end;
    }
    rebuilt.push_str(&joined[cursor..span_end]);
    handle.replace_range(first.start, last.end, &rebuilt);
    matches.len()
}

fn push_expanded_regex(
    regex: &Regex,
    haystack: &str,
    start: usize,
    end: usize,
    replacement: &str,
    out: &mut String,
) {
    if let Some(caps) = regex.captures_at(haystack, start)
        && caps
            .get(0)
            .is_some_and(|found| found.start() == start && found.end() == end)
    {
        caps.expand(replacement, out);
    } else {
        out.push_str(replacement);
    }
}

/// Returns the index of the match exactly matching `selection`, if any.
pub fn active_match_index(
    matches: &[CodeMatch],
    selection: Option<(CodePos, CodePos)>,
) -> Option<usize> {
    let (start, end) = selection?;
    matches
        .binary_search_by_key(&start, |found| found.start)
        .ok()
        .filter(|&idx| matches[idx].end == end)
}

/// Returns the next match index after `from` (wrapping around to `0`).
pub fn next_match_index(
    matches: &[CodeMatch],
    cursor: CodePos,
    selection: Option<(CodePos, CodePos)>,
) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    let from = selection.map_or(cursor, |(_, end)| end);
    let idx = matches.partition_point(|found| found.start < from);
    Some(if idx < matches.len() { idx } else { 0 })
}

/// Returns the previous match index before `from` (wrapping around to the last match).
pub fn prev_match_index(
    matches: &[CodeMatch],
    cursor: CodePos,
    selection: Option<(CodePos, CodePos)>,
) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    let from = selection.map_or(cursor, |(start, _)| start);
    let count = matches.partition_point(|found| found.end <= from);
    Some(if count > 0 {
        count - 1
    } else {
        matches.len() - 1
    })
}

/// Slices sorted non-overlapping `matches` overlapping `lines` and remaps `active_match`.
pub fn matches_in_line_range(
    matches: &[CodeMatch],
    lines: Range<usize>,
    active_match: Option<usize>,
) -> (Vec<CodeMatch>, Option<usize>) {
    if matches.is_empty() || lines.is_empty() {
        return (Vec::new(), None);
    }
    let lo = matches.partition_point(|found| found.end.line < lines.start);
    let hi = matches.partition_point(|found| found.start.line < lines.end);
    if lo >= hi {
        return (Vec::new(), None);
    }
    let remapped = active_match.and_then(|idx| (idx >= lo && idx < hi).then(|| idx - lo));
    (matches[lo..hi].to_vec(), remapped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_case_and_whole_word_matching() {
        let buffer = CodeBuffer::from_str("Cat caterpillar cat CAT");
        let insensitive = find_all(
            &buffer,
            &SearchParams {
                query: "cat".to_owned(),
                case_sensitive: false,
                whole_word: false,
                regex: false,
            },
        );
        assert_eq!(insensitive.matches.len(), 4);
        assert!(insensitive.regex_error.is_none());

        let exact_word = find_all(
            &buffer,
            &SearchParams {
                query: "cat".to_owned(),
                case_sensitive: true,
                whole_word: true,
                regex: false,
            },
        );
        assert_eq!(exact_word.matches.len(), 1);
        assert_eq!(exact_word.matches[0].start, CodePos::new(0, 16));
    }

    #[test]
    fn regex_search_reports_invalid_patterns_and_expands_captures() {
        let handle = CodeEditorHandle::from_str("item_1\nitem_22\nother");
        let invalid = handle.with_buffer(|buf| {
            find_all(
                buf,
                &SearchParams {
                    query: "[unclosed".to_owned(),
                    case_sensitive: false,
                    whole_word: false,
                    regex: true,
                },
            )
        });
        assert_eq!(invalid.matches, Vec::new());
        assert!(invalid.regex_error.is_some());

        let params = SearchParams {
            query: r"item_(\d+)".to_owned(),
            case_sensitive: true,
            whole_word: false,
            regex: true,
        };
        let found = handle.with_buffer(|buf| find_all(buf, &params));
        assert_eq!(found.matches.len(), 2);

        let replaced = replace_all_matches(&handle, &found.matches, "num=$1", &params);
        assert_eq!(replaced, 2);
        assert_eq!(handle.text(), "num=1\nnum=22\nother");

        assert!(handle.undo());
        assert_eq!(handle.text(), "item_1\nitem_22\nother");
    }

    #[test]
    fn step_next_and_prev_wrap_around() {
        let matches = vec![
            CodeMatch::new(CodePos::new(0, 0), CodePos::new(0, 3)),
            CodeMatch::new(CodePos::new(1, 0), CodePos::new(1, 3)),
        ];
        assert_eq!(
            next_match_index(
                &matches,
                CodePos::new(0, 0),
                Some((matches[0].start, matches[0].end))
            ),
            Some(1)
        );
        assert_eq!(
            next_match_index(
                &matches,
                CodePos::new(1, 3),
                Some((matches[1].start, matches[1].end))
            ),
            Some(0)
        );
        assert_eq!(
            prev_match_index(
                &matches,
                CodePos::new(0, 0),
                Some((matches[0].start, matches[0].end))
            ),
            Some(1)
        );
    }

    #[test]
    fn matches_in_line_range_slices_window_and_remaps_active_index() {
        let matches = vec![
            CodeMatch::new(CodePos::new(2, 0), CodePos::new(2, 4)),
            CodeMatch::new(CodePos::new(10, 0), CodePos::new(12, 3)),
            CodeMatch::new(CodePos::new(15, 2), CodePos::new(15, 5)),
            CodeMatch::new(CodePos::new(30, 0), CodePos::new(30, 2)),
        ];
        let (window, active) = matches_in_line_range(&matches, 11..20, Some(2));
        assert_eq!(window, vec![matches[1], matches[2]]);
        assert_eq!(active, Some(1));

        let (window_off, active_off) = matches_in_line_range(&matches, 11..20, Some(0));
        assert_eq!(window_off.len(), 2);
        assert_eq!(active_off, None);
    }

    #[test]
    fn multiline_regex_still_matches_across_newlines() {
        let buffer = CodeBuffer::from_str("first\nsecond\nthird");
        for query in [
            r"first\nsecond",
            r"first[[:space:]]second",
            r"first[\t- ]second",
        ] {
            let params = SearchParams {
                query: query.to_owned(),
                case_sensitive: true,
                whole_word: false,
                regex: true,
            };
            let found = find_all(&buffer, &params);
            assert_eq!(
                found.matches.len(),
                1,
                "query {query:?} must match across lines"
            );
            assert_eq!(found.matches[0].start, CodePos::new(0, 0));
            assert_eq!(found.matches[0].end, CodePos::new(1, 6));
        }
    }

    #[test]
    fn regex_replace_preserves_surrounding_context_for_assertions() {
        let params = SearchParams {
            query: r"\B(foo)".to_owned(),
            case_sensitive: true,
            whole_word: false,
            regex: true,
        };

        let single_plain = CodeEditorHandle::from_str("barfoo foo");
        let found = single_plain.with_buffer(|buf| find_all(buf, &params));
        assert_eq!(found.matches.len(), 1);
        let compiled = compile_regex(&params).unwrap();
        let end = replace_match_with_compiled(
            &single_plain,
            found.matches[0],
            "baz",
            &params,
            Some(&compiled),
        );
        assert!(end.is_some());
        assert_eq!(single_plain.text(), "barbaz foo");

        let single_capture = CodeEditorHandle::from_str("barfoo foo");
        let found = single_capture.with_buffer(|buf| find_all(buf, &params));
        let end = replace_match_with_compiled(
            &single_capture,
            found.matches[0],
            "[$1]",
            &params,
            Some(&compiled),
        );
        assert!(end.is_some());
        assert_eq!(single_capture.text(), "bar[foo] foo");

        let multi = CodeEditorHandle::from_str("barfoo foo quxfoo");
        let found = multi.with_buffer(|buf| find_all(buf, &params));
        assert_eq!(found.matches.len(), 2);
        let count = replace_all_matches(&multi, &found.matches, "[$1]", &params);
        assert_eq!(count, 2);
        assert_eq!(multi.text(), "bar[foo] foo qux[foo]");
    }

    #[test]
    fn single_line_pattern_accepts_non_whitespace_and_rejects_multiline_escapes() {
        assert!(is_single_line_pattern(r"fn \S+_\d+"));
        assert!(!is_single_line_pattern(r"first[\t- ]second"));
        assert!(!is_single_line_pattern(r"fn\s+foo"));
        assert!(!is_single_line_pattern(r"a\Db"));
        assert!(!is_single_line_pattern(r"a\Wb"));
        assert!(!is_single_line_pattern(r"a\nb"));
    }
}
