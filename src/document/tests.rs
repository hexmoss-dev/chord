use std::thread;
use std::time::Duration;

use super::*;

#[test]
fn shorten_home_replaces_prefix_only_on_directory_boundary() {
    let home = Path::new("/home/me");
    assert_eq!(shorten_home(Path::new("/home/me"), home), "~");
    assert_eq!(shorten_home(Path::new("/home/me/notes"), home), "~/notes");
    assert_eq!(
        shorten_home(Path::new("/home/meadow"), home),
        "/home/meadow"
    );
    assert_eq!(shorten_home(Path::new("/etc"), home), "/etc");
}

#[test]
fn parse_line_col_accepts_one_based_line_and_optional_column() {
    assert_eq!(parse_line_col("12"), Some((12, None)));
    assert_eq!(parse_line_col(" 12:4 "), Some((12, Some(4))));
    assert_eq!(parse_line_col("12:"), Some((12, None)));
    assert_eq!(parse_line_col("0"), None);
    assert_eq!(parse_line_col("3:0"), None);
    assert_eq!(parse_line_col(""), None);
    assert_eq!(parse_line_col("abc"), None);
    assert_eq!(parse_line_col("3:x"), None);
}

#[test]
fn makefile_forces_tabs_even_when_insert_spaces_is_enabled() {
    let config = Config {
        insert_spaces: true,
        ..Config::default()
    };
    let dir = tempfile::tempdir().unwrap();
    let make_path = dir.path().join("Makefile");
    let rust_path = dir.path().join("main.rs");

    let make_doc = Document::open_path(DocumentId(1), make_path, &config).unwrap();
    assert!(make_doc.is_makefile());
    assert!(!make_doc.effective_indent_with_spaces(true));

    let rust_doc = Document::open_path(DocumentId(2), rust_path, &config).unwrap();
    assert!(!rust_doc.is_makefile());
    assert!(rust_doc.effective_indent_with_spaces(true));
}

#[test]
fn preserves_utf8_bom_and_crlf_line_endings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("win.txt");
    let mut raw = UTF8_BOM.to_vec();
    raw.extend_from_slice(b"first\r\nsecond\r\n");
    fs::write(&path, &raw).unwrap();

    let config = Config::default();
    let mut doc = Document::open_path(DocumentId(1), path.clone(), &config).unwrap();
    assert_eq!(doc.encoding, FileEncoding::Utf8Bom);
    assert_eq!(doc.handle.line_ending(), LineEnding::CrLf);

    doc.handle.set_cursor(0, 5);
    doc.handle.insert("!");
    assert_eq!(
        doc.save_to_disk(None, false, &config).unwrap(),
        SaveOutcome::Saved
    );
    assert_eq!(
        fs::read(&path).unwrap(),
        b"\xEF\xBB\xBFfirst!\r\nsecond\r\n"
    );
}

#[test]
fn nonexistent_path_opens_empty_and_creates_file_on_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("brand-new.txt");
    let config = Config::default();

    let mut doc = Document::open_path(DocumentId(1), path.clone(), &config).unwrap();
    assert!(doc.handle.is_empty());
    assert!(!path.exists());

    doc.handle.insert("hello");
    assert_eq!(
        doc.save_to_disk(None, false, &config).unwrap(),
        SaveOutcome::Saved
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "hello");
}

#[test]
fn detects_external_disk_changes_and_blocks_blind_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    fs::write(&path, "initial").unwrap();
    let config = Config::default();

    let mut doc = Document::open_path(DocumentId(1), path.clone(), &config).unwrap();
    thread::sleep(Duration::from_millis(20));
    fs::write(&path, "changed externally").unwrap();

    assert!(doc.check_disk_change());
    assert_eq!(doc.notice, Some(DiskNotice::ExternallyModified));
    assert_eq!(
        doc.save_to_disk(None, false, &config).unwrap(),
        SaveOutcome::NeedsOverwriteConfirm
    );

    doc.reload_from_disk(&config).unwrap();
    assert_eq!(doc.handle.text(), "changed externally");
    assert_eq!(doc.notice, None);

    fs::remove_file(&path).unwrap();
    assert!(doc.check_disk_change());
    assert_eq!(doc.notice, Some(DiskNotice::DeletedOnDisk));
}

#[test]
fn flags_invalid_utf8_with_lossy_notice() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("binary.bin");
    fs::write(&path, [0x61, 0xff, 0x62]).unwrap();
    let config = Config::default();

    let doc = Document::open_path(DocumentId(1), path, &config).unwrap();
    assert_eq!(doc.notice, Some(DiskNotice::LossyUtf8));
    assert!(doc.handle.text().contains('\u{FFFD}'));
}

#[test]
fn path_from_uri_decodes_local_file_uris_and_rejects_remote_schemes() {
    assert_eq!(
        path_from_uri("file:///home/user/My%20Notes/caf%C3%A9.txt"),
        Some(PathBuf::from("/home/user/My Notes/café.txt"))
    );
    assert_eq!(
        path_from_uri("file://localhost/tmp/test.rs"),
        Some(PathBuf::from("/tmp/test.rs"))
    );
    assert_eq!(path_from_uri("https://example.com/a.txt"), None);
    assert_eq!(path_from_uri("file://remote-host/tmp/a.txt"), None);
    assert_eq!(path_from_uri(""), None);
}

#[test]
fn dismissed_disk_notice_stays_hidden_until_file_changes_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dismiss.txt");
    fs::write(&path, "v1").unwrap();
    let config = Config::default();

    let mut doc = Document::open_path(DocumentId(1), path.clone(), &config).unwrap();
    thread::sleep(Duration::from_millis(20));
    fs::write(&path, "v2-changed").unwrap();
    assert!(doc.check_disk_change());
    assert_eq!(doc.notice, Some(DiskNotice::ExternallyModified));

    assert!(doc.dismiss_notice());
    assert_eq!(doc.notice, None);
    assert!(!doc.check_disk_change());
    assert_eq!(doc.notice, None);

    thread::sleep(Duration::from_millis(20));
    fs::write(&path, "v3-changed-again").unwrap();
    assert!(doc.check_disk_change());
    assert_eq!(doc.notice, Some(DiskNotice::ExternallyModified));
}

#[test]
fn compiled_regex_caches_typed_regex_error() {
    let mut search = DocumentSearch {
        params: SearchParams {
            query: "[unclosed".to_owned(),
            case_sensitive: false,
            whole_word: false,
            regex: true,
        },
        ..DocumentSearch::default()
    };
    let error = search.compiled_regex().unwrap_err();
    assert!(matches!(error, regex::Error::Syntax(_)));
}
