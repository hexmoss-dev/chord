//! Bounded document file reads and atomic symlink-preserving saves.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use super::{DiskNotice, DiskStamp, DocumentError, FileEncoding};

pub(super) const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";
/// Limits opened documents so huge binary or log files cannot exhaust memory.
pub(super) const MAX_DOCUMENT_BYTES: u64 = 32 * 1024 * 1024;
/// Matches Linux's symlink traversal limit to reject cyclic links.
const MAX_SYMLINK_HOPS: usize = 40;
/// Caps the filename prefix in temporary sibling names to stay under Linux's 255-byte `NAME_MAX`.
const MAX_TMP_PREFIX_BYTES: usize = 160;
/// Bounds retries when generating an unused temporary sibling filename.
const MAX_TMP_ATTEMPTS: usize = 64;
static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

fn file_too_large_error() -> io::Error {
    io::Error::new(
        io::ErrorKind::FileTooLarge,
        format!(
            "file exceeds maximum size of {} MiB",
            MAX_DOCUMENT_BYTES / (1024 * 1024)
        ),
    )
}

pub(super) fn open_regular_file(
    path: &Path,
) -> Result<Option<(File, fs::Metadata)>, DocumentError> {
    crate::config::open_regular_nonblocking(path).map_err(|source| DocumentError::Read {
        path: path.to_owned(),
        source,
    })
}

struct ReadBytes {
    bytes: Vec<u8>,
    disk_stamp: Option<DiskStamp>,
}

fn read_bounded_bytes(path: &Path, max_bytes: u64) -> Result<Option<ReadBytes>, DocumentError> {
    let Some((file, meta)) = open_regular_file(path)? else {
        return Ok(None);
    };
    let read_err = |source| DocumentError::Read {
        path: path.to_owned(),
        source,
    };
    if meta.len() > max_bytes {
        return Err(read_err(file_too_large_error()));
    }
    let disk_stamp = DiskStamp::from_metadata(&meta).ok();
    let initial_cap = usize::try_from(meta.len().min(1024 * 1024)).unwrap_or(0);
    let mut bytes = Vec::with_capacity(initial_cap);
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(read_err)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > max_bytes {
        return Err(read_err(file_too_large_error()));
    }
    Ok(Some(ReadBytes { bytes, disk_stamp }))
}

pub(super) fn read_file_contents(
    path: &Path,
) -> Result<(String, FileEncoding, Option<DiskStamp>, Option<DiskNotice>), DocumentError> {
    read_file_contents_bounded(path, MAX_DOCUMENT_BYTES)
}

pub(super) fn read_file_contents_bounded(
    path: &Path,
    max_bytes: u64,
) -> Result<(String, FileEncoding, Option<DiskStamp>, Option<DiskNotice>), DocumentError> {
    let Some(ReadBytes { bytes, disk_stamp }) = read_bounded_bytes(path, max_bytes)? else {
        return Ok((String::new(), FileEncoding::Utf8, None, None));
    };
    let (encoding, body) = match bytes.strip_prefix(UTF8_BOM) {
        Some(rest) => (FileEncoding::Utf8Bom, rest),
        None => (FileEncoding::Utf8, bytes.as_slice()),
    };
    match std::str::from_utf8(body) {
        Ok(valid) => Ok((valid.to_owned(), encoding, disk_stamp, None)),
        Err(_) => Ok((
            String::from_utf8_lossy(body).into_owned(),
            encoding,
            disk_stamp,
            Some(DiskNotice::LossyUtf8),
        )),
    }
}

struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    fn path(&self) -> &Path {
        self.path.as_deref().unwrap_or_else(|| Path::new(""))
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

fn resolve_write_target(path: &Path) -> io::Result<PathBuf> {
    if let Ok(canonical) = fs::canonicalize(path) {
        return Ok(canonical);
    }
    let mut current = path.to_path_buf();
    for _ in 0..MAX_SYMLINK_HOPS {
        let Ok(meta) = fs::symlink_metadata(&current) else {
            return Ok(current);
        };
        if !meta.file_type().is_symlink() {
            return Ok(current);
        }
        let target = fs::read_link(&current)?;
        current = if target.is_absolute() {
            target
        } else {
            current
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."))
                .join(target)
        };
        if let Ok(canonical) = fs::canonicalize(&current) {
            return Ok(canonical);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "too many levels of symbolic links",
    ))
}

fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn create_temp_file(parent: &Path, file_name: &str) -> io::Result<(File, TempFileGuard)> {
    let prefix = truncate_utf8(file_name, MAX_TMP_PREFIX_BYTES);
    let pid = std::process::id();
    for _ in 0..MAX_TMP_ATTEMPTS {
        let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{prefix}.chord-tmp-{pid}-{seq}"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                return Ok((
                    file,
                    TempFileGuard {
                        path: Some(candidate),
                    },
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate unique temporary file",
    ))
}

fn existing_file_permissions(target: &Path) -> Result<Option<fs::Permissions>, DocumentError> {
    match fs::metadata(target) {
        Ok(meta) if meta.is_file() => Ok(Some(meta.permissions())),
        Ok(_) => Err(DocumentError::Write {
            path: target.to_owned(),
            source: io::Error::new(io::ErrorKind::InvalidInput, "target is not a regular file"),
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(DocumentError::Write {
            path: target.to_owned(),
            source,
        }),
    }
}

pub(super) fn write_file_contents(
    path: &Path,
    text: &str,
    encoding: FileEncoding,
) -> Result<(), DocumentError> {
    let target = resolve_write_target(path).map_err(|source| DocumentError::Write {
        path: path.to_owned(),
        source,
    })?;
    let write_err = |source| DocumentError::Write {
        path: target.clone(),
        source,
    };
    let file_name = target
        .file_name()
        .ok_or_else(|| {
            write_err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "path has no file name",
            ))
        })?
        .to_string_lossy()
        .into_owned();
    let parent = target
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|source| DocumentError::Write {
        path: parent.to_owned(),
        source,
    })?;
    let existing_permissions = existing_file_permissions(&target)?;
    let (mut file, mut guard) = create_temp_file(parent, &file_name).map_err(write_err)?;
    if encoding == FileEncoding::Utf8Bom {
        file.write_all(UTF8_BOM).map_err(write_err)?;
    }
    file.write_all(text.as_bytes()).map_err(write_err)?;
    if let Some(permissions) = existing_permissions {
        file.set_permissions(permissions).map_err(write_err)?;
    }
    file.sync_all().map_err(write_err)?;
    drop(file);
    fs::rename(guard.path(), &target).map_err(write_err)?;
    guard.disarm();
    // Best-effort directory flush; the rename has already succeeded.
    if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
    }
    Ok(())
}
