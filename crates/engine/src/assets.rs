use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

#[cfg(feature = "asset-png")]
mod png;
#[cfg(feature = "asset-png")]
pub use png::{DecodedPng, TextureAssetMetadata, TextureAssetStats, TextureAssets, decode_png};

/// A validated, portable, root-relative asset reference.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct AssetPath<'a>(&'a str);

impl<'a> AssetPath<'a> {
    /// Validates the path without accessing the filesystem or allocating on success.
    pub fn new(path: &'a str) -> Result<Self, AssetError> {
        if path.len() > 512 || !path.split('/').all(valid_component) {
            return Err(AssetError::new(
                AssetErrorKind::InvalidPath,
                "validate logical path",
                None,
            ));
        }
        Ok(Self(path))
    }

    pub fn as_str(self) -> &'a str {
        self.0
    }
}

fn valid_component(component: &str) -> bool {
    if component.is_empty()
        || component.ends_with('.')
        || !component.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_-.".contains(&byte)
        })
    {
        return false;
    }
    let stem = component.split('.').next().unwrap_or_default();
    if matches!(stem, "con" | "prn" | "aux" | "nul") {
        return false;
    }
    !matches!(
        stem.as_bytes(),
        [b'c', b'o', b'm', b'1'..=b'9'] | [b'l', b'p', b't', b'1'..=b'9']
    )
}

/// A canonical directory selected by the application.
#[derive(Clone, Debug)]
pub struct AssetRoot(PathBuf);

impl AssetRoot {
    /// Opens a directory relative to the current working directory, or by absolute path.
    pub fn open(directory: impl AsRef<Path>) -> Result<Self, AssetError> {
        let directory = directory.as_ref();
        let invalid =
            |detail| AssetError::new(AssetErrorKind::InvalidRoot(detail), "open asset root", None);
        let canonical = fs::canonicalize(directory).map_err(invalid)?;
        if !fs::metadata(&canonical).map_err(invalid)?.is_dir() {
            return Err(invalid(io::Error::new(
                io::ErrorKind::NotADirectory,
                "expected a directory",
            )));
        }
        Ok(Self(canonical))
    }

    pub fn directory(&self) -> &Path {
        &self.0
    }

    /// Reads at most `max_bytes` from a regular file under the configured root.
    ///
    /// ```no_run
    /// # fn main() -> Result<(), gamorama5000_engine::assets::AssetError> {
    /// use gamorama5000_engine::assets::{AssetPath, AssetRoot};
    ///
    /// let root = AssetRoot::open("game-content")?;
    /// let data = root.read(AssetPath::new("audio/intro.wav")?, 1024 * 1024)?;
    /// assert!(data.len() <= 1024 * 1024);
    /// # Ok(())
    /// # }
    /// ```
    pub fn read(&self, key: AssetPath<'_>, max_bytes: usize) -> Result<Vec<u8>, AssetError> {
        let resolved = self.resolve(key)?;
        read_resolved(&resolved, key, max_bytes)
    }

    pub(crate) fn resolve(&self, key: AssetPath<'_>) -> Result<PathBuf, AssetError> {
        let stage = "resolve asset file";
        let path = fs::canonicalize(self.0.join(key.as_str()))
            .map_err(|error| AssetError::filesystem(error, stage, key))?;
        if !path.starts_with(&self.0) {
            return Err(AssetError::new(
                AssetErrorKind::OutsideRoot,
                stage,
                Some(key),
            ));
        }
        let metadata =
            fs::metadata(&path).map_err(|error| AssetError::filesystem(error, stage, key))?;
        if !metadata.is_file() {
            return Err(AssetError::new(
                AssetErrorKind::NotRegularFile,
                stage,
                Some(key),
            ));
        }
        Ok(path)
    }
}

pub(crate) fn read_resolved(
    path: &Path,
    key: AssetPath<'_>,
    max_bytes: usize,
) -> Result<Vec<u8>, AssetError> {
    let stage = "read asset file";
    let filesystem = |error| AssetError::filesystem(error, stage, key);
    let file = File::open(path).map_err(filesystem)?;
    let metadata = file.metadata().map_err(filesystem)?;
    if !metadata.is_file() {
        return Err(AssetError::new(
            AssetErrorKind::NotRegularFile,
            stage,
            Some(key),
        ));
    }
    let initial_len = usize::try_from(metadata.len())
        .ok()
        .filter(|&size| size <= max_bytes)
        .ok_or_else(|| {
            AssetError::new(
                AssetErrorKind::Limit("encoded file bytes"),
                stage,
                Some(key),
            )
        })?;
    read_bounded(file, key, initial_len, max_bytes)
}

fn read_bounded(
    mut input: impl Read,
    key: AssetPath<'_>,
    initial_len: usize,
    max_bytes: usize,
) -> Result<Vec<u8>, AssetError> {
    let stage = "read asset file";
    let reserve_error = |_| AssetError::new(AssetErrorKind::Capacity, stage, Some(key));
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(initial_len)
        .map_err(reserve_error)?;
    let mut buffer = [0; 8192];
    loop {
        let available = max_bytes - bytes.len();
        let request = buffer.len().min(available.saturating_add(1));
        let len = match input.read(&mut buffer[..request]) {
            Ok(0) => return Ok(bytes),
            Ok(len) => len,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(AssetError::filesystem(error, stage, key)),
        };
        if len > available {
            return Err(AssetError::new(
                AssetErrorKind::Limit("encoded file bytes"),
                stage,
                Some(key),
            ));
        }
        // Geometric growth for a file that changed after metadata, capped at the input budget.
        let desired = bytes.len() + len;
        if desired > bytes.capacity() {
            let capacity = desired.max(bytes.capacity().saturating_mul(2).min(max_bytes));
            bytes
                .try_reserve_exact(capacity - bytes.len())
                .map_err(reserve_error)?;
        }
        bytes.extend_from_slice(&buffer[..len]);
    }
}

/// A failed asset operation with its stage and, where validated, logical key.
#[derive(Debug)]
pub struct AssetError {
    pub kind: AssetErrorKind,
    pub stage: &'static str,
    pub logical_path: Option<String>,
}

/// Match on the kind to handle missing content, invalid input or resource errors.
#[non_exhaustive]
#[derive(Debug)]
pub enum AssetErrorKind {
    InvalidPath,
    InvalidRoot(io::Error),
    OutsideRoot,
    MissingFile,
    NotRegularFile,
    Io(io::Error),
    UnsupportedFormat,
    UnsupportedLayout(&'static str),
    Decode(String),
    InvalidData(&'static str),
    Limit(&'static str),
    Capacity,
    Graphics(crate::TextureError),
    ForeignOwner,
}

impl AssetError {
    fn new(kind: AssetErrorKind, stage: &'static str, key: Option<AssetPath<'_>>) -> Self {
        Self {
            kind,
            stage,
            logical_path: key.map(|key| key.as_str().to_owned()),
        }
    }

    fn filesystem(error: io::Error, stage: &'static str, key: AssetPath<'_>) -> Self {
        let kind = if error.kind() == io::ErrorKind::NotFound {
            AssetErrorKind::MissingFile
        } else {
            AssetErrorKind::Io(error)
        };
        Self::new(kind, stage, Some(key))
    }
}

impl fmt::Display for AssetError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(output, "{}", self.stage)?;
        if let Some(key) = &self.logical_path {
            write!(output, " {key:?}")?;
        }
        output.write_str(": ")?;
        match &self.kind {
            AssetErrorKind::InvalidPath => output.write_str("invalid portable logical path"),
            AssetErrorKind::InvalidRoot(error) => write!(output, "invalid asset root ({error})"),
            AssetErrorKind::OutsideRoot => {
                output.write_str("target resolves outside the configured root")
            }
            AssetErrorKind::MissingFile => output.write_str("file does not exist"),
            AssetErrorKind::NotRegularFile => output.write_str("target is not a regular file"),
            AssetErrorKind::Io(error) => write!(output, "I/O failure ({error})"),
            AssetErrorKind::UnsupportedFormat => output.write_str("unsupported asset format"),
            AssetErrorKind::UnsupportedLayout(reason) => {
                write!(output, "unsupported image layout ({reason})")
            }
            AssetErrorKind::Decode(reason) => write!(output, "decode failure ({reason})"),
            AssetErrorKind::InvalidData(reason) => write!(output, "invalid data ({reason})"),
            AssetErrorKind::Limit(limit) => write!(output, "resource limit exceeded ({limit})"),
            AssetErrorKind::Capacity => {
                output.write_str("resource reservation or capacity failure")
            }
            AssetErrorKind::Graphics(error) => {
                write!(output, "GPU resource creation failed ({error})")
            }
            AssetErrorKind::ForeignOwner => {
                output.write_str("texture cache belongs to another renderer")
            }
        }
    }
}

impl std::error::Error for AssetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.kind {
            AssetErrorKind::InvalidRoot(error) | AssetErrorKind::Io(error) => Some(error),
            AssetErrorKind::Graphics(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
