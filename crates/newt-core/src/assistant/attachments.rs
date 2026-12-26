//! The files the user attaches to a chat message (spec 039): which kinds are
//! taken, how much, and reading them. Nothing here copies or keeps a file.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

/// The most files one message takes.
pub const MAX_FILES: usize = 5;

/// The most bytes the files of one message may hold together (10 MB).
pub const MAX_FILE_BYTES: u64 = 10_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Pdf,
    Png,
    Jpeg,
    /// CSV and plain text.
    Text,
}

/// A file as the pane lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInfo {
    pub name: String,
    /// The size in words, such as "1.2 MB".
    pub size: String,
}

/// A file read for sending.
#[derive(Clone, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub kind: FileKind,
    pub bytes: Vec<u8>,
}

/// Leaves out what the file holds and its name, so that neither can reach a
/// log by way of `{:?}`.
impl std::fmt::Debug for Attachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Attachment({:?}, {} bytes)", self.kind, self.bytes.len())
    }
}

/// Why the files can't be attached. The message is the line the pane shows.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AttachmentError {
    #[error("Attach at most 5 files at once.")]
    TooMany,
    #[error("Attached files can be 10 MB together at most.")]
    TooLarge,
    #[error("{0} isn't a PDF, CSV, text, PNG or JPEG file.")]
    Kind(String),
    #[error("{name} isn't really a {kind} file.")]
    Content { name: String, kind: &'static str },
    #[error("{0} is empty.")]
    Empty(String),
    #[error("Couldn't read {0}.")]
    Unreadable(String),
}

/// The name shown and sent: the file's own, without its folder.
fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().replace(char::is_control, " "))
        .unwrap_or_else(|| "The file".to_string())
}

fn kind_of(path: &Path) -> Option<FileKind> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "pdf" => Some(FileKind::Pdf),
        "png" => Some(FileKind::Png),
        "jpg" | "jpeg" => Some(FileKind::Jpeg),
        "csv" | "txt" => Some(FileKind::Text),
        _ => None,
    }
}

/// The kind and size of a file that can be attached, without reading it.
fn look(path: &Path) -> Result<(FileKind, u64), AttachmentError> {
    let name = name_of(path);
    let Some(kind) = kind_of(path) else {
        return Err(AttachmentError::Kind(name));
    };
    // A folder or a device is not a file to read.
    match fs::metadata(path) {
        Ok(found) if !found.is_file() => Err(AttachmentError::Unreadable(name)),
        Ok(found) if found.len() == 0 => Err(AttachmentError::Empty(name)),
        Ok(found) => Ok((kind, found.len())),
        Err(_) => Err(AttachmentError::Unreadable(name)),
    }
}

fn size_in_words(bytes: u64) -> String {
    if bytes < 1_000 {
        return format!("{bytes} bytes");
    }
    // Rounded to the nearest, in whole numbers.
    let kb = (bytes + 500) / 1_000;
    if kb < 1_000 {
        return format!("{kb} KB");
    }
    let tenths = (bytes + 50_000) / 100_000;
    format!("{}.{} MB", tenths / 10, tenths % 10)
}

fn check_count(paths: &[impl AsRef<Path>]) -> Result<(), AttachmentError> {
    if paths.len() > MAX_FILES {
        return Err(AttachmentError::TooMany);
    }
    Ok(())
}

/// Checks the files of one message against the limits, without reading them.
pub fn file_infos(paths: &[impl AsRef<Path>]) -> Result<Vec<FileInfo>, AttachmentError> {
    check_count(paths)?;
    let mut total = 0u64;
    let mut infos = Vec::with_capacity(paths.len());
    for path in paths {
        let path = path.as_ref();
        let (_, size) = look(path)?;
        total = total.saturating_add(size);
        if total > MAX_FILE_BYTES {
            return Err(AttachmentError::TooLarge);
        }
        infos.push(FileInfo {
            name: name_of(path),
            size: size_in_words(size),
        });
    }
    Ok(infos)
}

/// Reads the files of one message, checking them again: they may have changed
/// since they were picked.
pub fn read_files(paths: &[impl AsRef<Path>]) -> Result<Vec<Attachment>, AttachmentError> {
    check_count(paths)?;
    let mut total = 0u64;
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        let path = path.as_ref();
        let (kind, _) = look(path)?;
        let name = name_of(path);
        let mut bytes = Vec::new();
        // One byte past the limit shows that it is passed, however much the
        // file has grown.
        File::open(path)
            .and_then(|file| {
                file.take(MAX_FILE_BYTES - total + 1)
                    .read_to_end(&mut bytes)
            })
            .map_err(|_| AttachmentError::Unreadable(name.clone()))?;
        total += bytes.len() as u64;
        if total > MAX_FILE_BYTES {
            return Err(AttachmentError::TooLarge);
        }
        if bytes.is_empty() {
            return Err(AttachmentError::Empty(name));
        }
        let wrong = match kind {
            FileKind::Pdf => (!bytes.starts_with(b"%PDF")).then_some("PDF"),
            FileKind::Png => (!bytes.starts_with(b"\x89PNG")).then_some("PNG"),
            FileKind::Jpeg => (!bytes.starts_with(&[0xff, 0xd8, 0xff])).then_some("JPEG"),
            // UTF-16 and other binary files hold zero bytes; text doesn't.
            FileKind::Text => bytes.contains(&0).then_some("plain text"),
        };
        if let Some(kind) = wrong {
            return Err(AttachmentError::Content { name, kind });
        }
        // Models read UTF-8; some banks export Western European text.
        if kind == FileKind::Text && std::str::from_utf8(&bytes).is_err() {
            bytes = bytes
                .iter()
                .map(|&b| char::from(b))
                .collect::<String>()
                .into_bytes();
        }
        files.push(Attachment { name, kind, bytes });
    }
    Ok(files)
}
