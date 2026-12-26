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

#[test]
fn regex_and_literal_search_cap_matches_at_max_search_matches() {
    let text = "a".repeat(MAX_SEARCH_MATCHES + 500);
    let buffer = CodeBuffer::from_str(&text);

    let per_line = find_all(
        &buffer,
        &SearchParams {
            query: "a".to_owned(),
            case_sensitive: true,
            whole_word: false,
            regex: true,
        },
    );
    assert_eq!(per_line.matches.len(), MAX_SEARCH_MATCHES);

    let multiline = find_all(
        &buffer,
        &SearchParams {
            query: r"(?s)a".to_owned(),
            case_sensitive: true,
            whole_word: false,
            regex: true,
        },
    );
    assert_eq!(multiline.matches.len(), MAX_SEARCH_MATCHES);

    let literal = find_all(
        &buffer,
        &SearchParams {
            query: "a".to_owned(),
            case_sensitive: true,
            whole_word: false,
            regex: false,
        },
    );
    assert_eq!(literal.matches.len(), MAX_SEARCH_MATCHES);
}

#[test]
fn compile_regex_rejects_oversized_pattern() {
    let err = compile_regex(&SearchParams {
        query: "a{10000}{10000}".to_owned(),
        case_sensitive: true,
        whole_word: false,
        regex: true,
    });
    assert!(err.is_err());
}
