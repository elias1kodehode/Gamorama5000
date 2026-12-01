use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::{
    JsonFileOperation, JsonSceneDocument, JsonSceneError, JsonSceneLimits, parse_json, write,
};

static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);
const TEMPORARY_ATTEMPTS: usize = 64;

/// Read a file containing one checked, strictly parsed authored scene.
pub fn read_json(
    path: impl AsRef<Path>,
    limits: JsonSceneLimits,
) -> Result<JsonSceneDocument, JsonSceneError> {
    let path = path.as_ref();
    limits.validate().map_err(|source| at_path(path, source))?;
    let file = File::open(path)
        .map_err(|source| file_error(JsonFileOperation::Open, path, None, source))?;
    let bytes = read_bounded(file, path, limits.max_input_bytes)?;
    parse_json(&bytes, limits).map_err(|source| at_path(path, source))
}

fn read_bounded(
    mut reader: impl Read,
    path: &Path,
    maximum: usize,
) -> Result<Vec<u8>, JsonSceneError> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 8 * 1024];
    loop {
        let remaining = maximum - bytes.len();
        let available = chunk.len().min(remaining.saturating_add(1));
        let read = match reader.read(&mut chunk[..available]) {
            Ok(0) => return Ok(bytes),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(file_error(JsonFileOperation::Read, path, None, error)),
        };
        if read > remaining {
            return Err(at_path(
                path,
                JsonSceneError::InputLimit {
                    maximum,
                    observed_at_least: bytes.len().saturating_add(read),
                },
            ));
        }
        bytes
            .try_reserve(read)
            .map_err(|source| at_path(path, JsonSceneError::InputReservation(source)))?;
        bytes.extend_from_slice(&chunk[..read]);
    }
}

/// Save authored data through a synced, adjacent temporary file and one rename.
///
/// Validation and serialization errors leave an existing destination intact.
/// Replacement behavior depends on filesystem and sharing rules.
pub fn write_json(
    path: impl AsRef<Path>,
    document: &JsonSceneDocument,
    limits: JsonSceneLimits,
) -> Result<(), JsonSceneError> {
    write_file(path.as_ref(), document, limits, TemporaryFile::replace)
}

/// Publish a checked authored file only at an unused destination. The synced
/// adjacent temporary file is linked atomically on supporting filesystems.
pub fn write_json_new(
    path: impl AsRef<Path>,
    document: &JsonSceneDocument,
    limits: JsonSceneLimits,
) -> Result<(), JsonSceneError> {
    write_file(path.as_ref(), document, limits, TemporaryFile::publish_new)
}

fn write_file(
    path: &Path,
    document: &JsonSceneDocument,
    limits: JsonSceneLimits,
    publish: impl FnOnce(TemporaryFile, &Path) -> Result<(), JsonSceneError>,
) -> Result<(), JsonSceneError> {
    write::validate(document, limits).map_err(|error| at_path(path, error))?;
    write::emit(io::sink(), document, limits.max_output_bytes)
        .map_err(|error| at_path(path, error))?;

    let mut temporary =
        TemporaryFile::create(path, || NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed))?;
    {
        let mut writer =
            BufWriter::new(temporary.file.as_mut().expect("new temporary file is open"));
        write::emit(&mut writer, document, limits.max_output_bytes).map_err(
            |error| match error {
                JsonSceneError::Serialization(source) if source.is_io() => file_error(
                    JsonFileOperation::Write,
                    path,
                    Some(&temporary.path),
                    source.into(),
                ),
                error => at_path(path, error),
            },
        )?;
        writer.flush().map_err(|source| {
            file_error(
                JsonFileOperation::Flush,
                path,
                Some(&temporary.path),
                source,
            )
        })?;
    }
    temporary
        .file
        .as_ref()
        .expect("temporary file is open until replacement")
        .sync_all()
        .map_err(|source| {
            file_error(JsonFileOperation::Sync, path, Some(&temporary.path), source)
        })?;
    publish(temporary, path)
}

fn at_path(path: &Path, source: JsonSceneError) -> JsonSceneError {
    JsonSceneError::AtPath {
        path: path.into(),
        source: Box::new(source),
    }
}

fn file_error(
    operation: JsonFileOperation,
    path: &Path,
    temporary: Option<&Path>,
    source: io::Error,
) -> JsonSceneError {
    JsonSceneError::File {
        operation,
        path: path.into(),
        temporary: temporary.map(Path::to_owned),
        source,
    }
}

struct TemporaryFile {
    path: PathBuf,
    file: Option<File>,
    replaced: bool,
}

impl TemporaryFile {
    fn candidate_name(nonce: u64) -> String {
        format!(
            ".gamorama5000-scene-{}-{nonce:016x}.tmp",
            std::process::id()
        )
    }

    fn create(
        destination: &Path,
        mut next_nonce: impl FnMut() -> u64,
    ) -> Result<Self, JsonSceneError> {
        let parent = destination
            .parent()
            .filter(|directory| !directory.as_os_str().is_empty());
        let parent = parent.unwrap_or_else(|| Path::new("."));
        let Some(name) = destination.file_name() else {
            return Err(file_error(
                JsonFileOperation::CreateTemporary,
                destination,
                None,
                io::Error::new(io::ErrorKind::InvalidInput, "destination needs a filename"),
            ));
        };
        for _ in 0..TEMPORARY_ATTEMPTS {
            let candidate = Self::candidate_name(next_nonce());
            // Treat ASCII case variants as equal on case-insensitive filesystems.
            if name
                .as_encoded_bytes()
                .eq_ignore_ascii_case(candidate.as_bytes())
            {
                continue;
            }
            let path = parent.join(candidate);
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => {
                    return Ok(Self {
                        path,
                        file: Some(file),
                        replaced: false,
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(source) => {
                    return Err(file_error(
                        JsonFileOperation::CreateTemporary,
                        destination,
                        Some(&path),
                        source,
                    ));
                }
            }
        }
        Err(file_error(
            JsonFileOperation::CreateTemporary,
            destination,
            None,
            io::Error::new(
                io::ErrorKind::AlreadyExists,
                "all adjacent temporary names were taken",
            ),
        ))
    }

    fn replace(mut self, destination: &Path) -> Result<(), JsonSceneError> {
        drop(self.file.take());
        fs::rename(&self.path, destination).map_err(|source| {
            file_error(
                JsonFileOperation::Replace,
                destination,
                Some(&self.path),
                source,
            )
        })?;
        self.replaced = true;
        Ok(())
    }

    fn publish_new(mut self, destination: &Path) -> Result<(), JsonSceneError> {
        drop(self.file.take());
        fs::hard_link(&self.path, destination).map_err(|source| {
            file_error(
                JsonFileOperation::PublishNew,
                destination,
                Some(&self.path),
                source,
            )
        })
        // Drop removes the temporary directory entry on success or failure.
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        drop(self.file.take());
        if !self.replaced {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
#[path = "file_tests.rs"]
pub(super) mod tests;
