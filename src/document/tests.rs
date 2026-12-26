use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
    process::Command,
    sync::mpsc,
    thread,
    time::Duration,
};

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

#[test]
fn rejects_oversized_document() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("huge.txt");
    File::create(&path)
        .unwrap()
        .set_len(MAX_DOCUMENT_BYTES + 1)
        .unwrap();

    let err = Document::open_path(DocumentId(1), path, &Config::default())
        .err()
        .expect("oversized document must be rejected");
    assert!(
        matches!(
            err,
            DocumentError::Read { ref source, .. }
                if source.kind() == io::ErrorKind::FileTooLarge
        ),
        "expected FileTooLarge, got {err:?}"
    );
}

#[test]
fn bounded_read_accepts_exact_limit_and_rejects_growing_or_zero_stat_overflow() {
    let dir = tempfile::tempdir().unwrap();
    let exact = dir.path().join("exact.txt");
    fs::write(&exact, "0123456789abcdef").unwrap();
    let (text, encoding, stamp, notice) = read_file_contents_bounded(&exact, 16).unwrap();
    assert_eq!(text, "0123456789abcdef");
    assert_eq!(encoding, FileEncoding::Utf8);
    assert_eq!(stamp.map(|s| s.len), Some(16));
    assert_eq!(notice, None);

    let over = dir.path().join("over.txt");
    fs::write(&over, "0123456789abcdefX").unwrap();
    let over_err = read_file_contents_bounded(&over, 16).unwrap_err();
    assert!(matches!(
        over_err,
        DocumentError::Read { ref source, .. } if source.kind() == io::ErrorKind::FileTooLarge
    ));

    // Virtual /proc files report st_size == 0 while streaming bytes, exercising the .take() cap.
    let proc_stat = Path::new("/proc/self/stat");
    if proc_stat.exists() {
        let proc_err = read_file_contents_bounded(proc_stat, 8).unwrap_err();
        assert!(matches!(
            proc_err,
            DocumentError::Read { ref source, .. }
                if source.kind() == io::ErrorKind::FileTooLarge
        ));
    }
}

#[test]
fn rejects_non_regular_files_without_blocking() {
    let dir = tempfile::tempdir().unwrap();
    let config = Config::default();

    let dir_err = Document::open_path(DocumentId(1), dir.path().to_path_buf(), &config)
        .err()
        .expect("directory must be rejected");
    assert!(
        matches!(
            dir_err,
            DocumentError::Read { ref source, .. }
                if source.kind() == io::ErrorKind::InvalidInput
        ),
        "expected InvalidInput for directory, got {dir_err:?}"
    );

    let dev_err = Document::open_path(DocumentId(2), PathBuf::from("/dev/null"), &config)
        .err()
        .expect("character device must be rejected");
    assert!(
        matches!(
            dev_err,
            DocumentError::Read { ref source, .. }
                if source.kind() == io::ErrorKind::InvalidInput
        ),
        "expected InvalidInput for /dev/null, got {dev_err:?}"
    );

    let fifo_path = dir.path().join("pipe");
    let status = Command::new("mkfifo").arg(&fifo_path).status().unwrap();
    assert!(status.success(), "mkfifo failed");

    let (tx, rx) = mpsc::channel();
    let fifo_for_thread = fifo_path.clone();
    let handle = thread::spawn(move || {
        let outcome = Document::open_path(DocumentId(3), fifo_for_thread, &Config::default())
            .err()
            .map(|err| match err {
                DocumentError::Read { source, .. } => Ok(source.kind()),
                DocumentError::Write { source, .. } => Err(source.kind()),
            });
        let _ = tx.send(outcome);
    });

    let kind = if let Ok(outcome) = rx.recv_timeout(Duration::from_millis(500)) {
        handle.join().unwrap();
        outcome
    } else {
        let _writer = OpenOptions::new().write(true).open(&fifo_path);
        let _ = handle.join();
        panic!("opening a FIFO blocked instead of rejecting immediately");
    };
    assert_eq!(kind, Some(Ok(io::ErrorKind::InvalidInput)));
}

#[cfg(target_os = "linux")]
#[test]
fn open_regular_file_uses_nonblocking_open_without_pre_open_stat() {
    use std::os::fd::AsRawFd;

    let dir = tempfile::tempdir().unwrap();
    let regular = dir.path().join("sample.txt");
    fs::write(&regular, "hello").unwrap();

    let (file, meta) = open_regular_file(&regular)
        .unwrap()
        .expect("regular file must open");
    assert!(meta.is_file());

    let fdinfo = fs::read_to_string(format!("/proc/self/fdinfo/{}", file.as_raw_fd())).unwrap();
    let flags_octal = fdinfo
        .lines()
        .find_map(|line| line.strip_prefix("flags:"))
        .expect("fdinfo must report flags")
        .trim();
    let flags = i32::from_str_radix(flags_octal, 8).expect("octal fdinfo flags");
    assert_ne!(
        flags & crate::config::O_NONBLOCK,
        0,
        "open_regular_file must open with O_NONBLOCK (got flags 0o{flags:o})"
    );
}

#[test]
fn atomic_save_replaces_via_new_inode_and_preserves_permissions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("script.sh");
    fs::write(&path, "#!/bin/sh\necho old\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();

    let config = Config::default();
    let mut doc = Document::open_path(DocumentId(1), path.clone(), &config).unwrap();
    let old_ino = fs::metadata(&path).unwrap().ino();
    let mut old_handle = File::open(&path).unwrap();

    doc.handle.load_text("#!/bin/sh\necho new\n");
    assert_eq!(
        doc.save_to_disk(None, false, &config).unwrap(),
        SaveOutcome::Saved
    );

    let new_meta = fs::metadata(&path).unwrap();
    assert_ne!(new_meta.ino(), old_ino, "atomic save must replace inode");
    assert_eq!(new_meta.permissions().mode() & 0o777, 0o750);
    assert_eq!(fs::read_to_string(&path).unwrap(), "#!/bin/sh\necho new\n");

    let mut old_contents = String::new();
    old_handle.read_to_string(&mut old_contents).unwrap();
    assert_eq!(old_contents, "#!/bin/sh\necho old\n");

    let entries: Vec<_> = fs::read_dir(dir.path()).unwrap().flatten().collect();
    assert_eq!(entries.len(), 1, "no temporary files may remain after save");
}

#[test]
fn atomic_save_preserves_original_content_on_error_and_follows_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("real.txt");
    let link = dir.path().join("link.txt");
    fs::write(&target, "original").unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
    symlink(&target, &link).unwrap();

    let config = Config::default();
    let mut doc = Document::open_path(DocumentId(1), link.clone(), &config).unwrap();
    doc.handle.load_text("through-symlink");
    assert_eq!(
        doc.save_to_disk(None, false, &config).unwrap(),
        SaveOutcome::Saved
    );
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), "through-symlink");
    assert_eq!(
        fs::metadata(&target).unwrap().permissions().mode() & 0o777,
        0o640
    );

    let blocked_dir = dir.path().join("blocked");
    fs::create_dir(&blocked_dir).unwrap();
    let untouched = blocked_dir.join("keep.txt");
    fs::write(&untouched, "keep-me").unwrap();
    let mut dir_doc = Document::new_empty(DocumentId(2), &config);
    dir_doc.handle.load_text("must-not-replace-dir");
    let dir_save = dir_doc.save_to_disk(Some(blocked_dir), true, &config);
    assert!(
        matches!(dir_save, Err(DocumentError::Write { .. })),
        "atomic save onto a directory must fail, got {dir_save:?}"
    );
    assert_eq!(fs::read_to_string(&untouched).unwrap(), "keep-me");
    let temp_leftovers: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(".blocked."))
        .collect();
    assert!(
        temp_leftovers.is_empty(),
        "temp file must be removed on rename failure"
    );

    let locked_dir = dir.path().join("locked");
    fs::create_dir(&locked_dir).unwrap();
    let locked_file = locked_dir.join("note.txt");
    fs::write(&locked_file, "keep-me").unwrap();
    let mut locked_doc = Document::open_path(DocumentId(3), locked_file.clone(), &config).unwrap();
    fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o555)).unwrap();

    // Containers running as root with CAP_DAC_OVERRIDE can write into 0o555 directories.
    let probe_path = locked_dir.join(".perm-probe");
    let enforced = fs::File::create(&probe_path).is_err();
    let _ = fs::remove_file(&probe_path);
    if enforced {
        locked_doc.handle.load_text("must-not-clobber");
        let save_result = locked_doc.save_to_disk(None, false, &config);

        fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            matches!(save_result, Err(DocumentError::Write { .. })),
            "atomic save into read-only directory must fail, got {save_result:?}"
        );
        assert_eq!(fs::read_to_string(&locked_file).unwrap(), "keep-me");
    } else {
        fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o755)).unwrap();
    }
}
