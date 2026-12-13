//! Literal and regular-expression find and replace over [`CodeBuffer`] and [`CodeEditorHandle`].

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
pub fn find_all(buffer: &CodeBuffer, params: &SearchParams) -> SearchOutcome {
    if params.query.is_empty() {
        return SearchOutcome::default();
    }
    if !params.regex {
        let options = SearchOptions::new()
            .case_sensitive(params.case_sensitive)
            .whole_word(params.whole_word);
        return SearchOutcome {
            matches: buffer.find_matches(&params.query, options),
            regex_error: None,
        };
    }
    let compiled = match compile_regex(params) {
        Ok(compiled) => compiled,
        Err(error) => {
            return SearchOutcome {
                matches: Vec::new(),
                regex_error: Some(error.to_string()),
            };
        }
    };
    SearchOutcome {
        matches: find_regex_matches(buffer, &compiled),
        regex_error: None,
    }
}

fn compile_regex(params: &SearchParams) -> Result<Regex, regex::Error> {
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

fn normalized_text_and_offsets(buffer: &CodeBuffer) -> (String, Vec<usize>) {
    let line_count = buffer.line_count();
    let mut offsets = Vec::with_capacity(line_count);
    let mut joined = String::new();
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

fn find_regex_matches(buffer: &CodeBuffer, regex: &Regex) -> Vec<CodeMatch> {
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
pub fn replace_match(
    handle: &CodeEditorHandle,
    target: CodeMatch,
    replacement: &str,
    params: &SearchParams,
) -> Option<CodePos> {
    let expanded = if params.regex {
        let compiled = compile_regex(params).ok()?;
        let slice = handle.with_buffer(|buffer| slice_range(buffer, target.start, target.end));
        compiled.replace(&slice, replacement).into_owned()
    } else {
        replacement.to_owned()
    };
    Some(handle.replace_range(target.start, target.end, &expanded))
}

/// Replaces every match in `matches` inside one undoable transaction.
pub fn replace_all_matches(
    handle: &CodeEditorHandle,
    matches: &[CodeMatch],
    replacement: &str,
    params: &SearchParams,
) -> usize {
    if matches.is_empty() {
        return 0;
    }
    if !params.regex || !replacement.contains('$') {
        return handle.replace_all(matches, replacement);
    }
    let Ok(compiled) = compile_regex(params) else {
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
        let expanded = compiled.replace(&joined[start..end], replacement);
        rebuilt.push_str(&expanded);
        cursor = end;
    }
    rebuilt.push_str(&joined[cursor..span_end]);
    handle.replace_range(first.start, last.end, &rebuilt);
    matches.len()
}

fn slice_range(buffer: &CodeBuffer, start: CodePos, end: CodePos) -> String {
    if start.line == end.line {
        return buffer
            .line(start.line)
            .and_then(|line| line.get(start.col..end.col))
            .unwrap_or("")
            .to_owned();
    }
    let mut out = String::new();
    for idx in start.line..=end.line {
        if idx > start.line {
            out.push('\n');
        }
        let Some(line) = buffer.line(idx) else {
            continue;
        };
        let slice = if idx == start.line {
            line.get(start.col..).unwrap_or("")
        } else if idx == end.line {
            line.get(..end.col).unwrap_or("")
        } else {
            line
        };
        out.push_str(slice);
    }
    out
}

/// Returns the index of the match exactly matching `selection`, if any.
pub fn active_match_index(
    matches: &[CodeMatch],
    selection: Option<(CodePos, CodePos)>,
) -> Option<usize> {
    let (start, end) = selection?;
    matches
        .iter()
        .position(|found| found.start == start && found.end == end)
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
    matches
        .iter()
        .position(|found| found.start >= from)
        .or(Some(0))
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
    matches
        .iter()
        .rposition(|found| found.end <= from)
        .or_else(|| Some(matches.len() - 1))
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
        assert!(invalid.matches.is_empty());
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
}
