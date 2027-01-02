//! Headless Latin text shaping and layout for explicitly supplied font assets.
//!
//! Retain a [`TextLayout`] for static labels. Anchoring a layout does not reshape
//! it, and clones share the same font and positioned glyphs.

#![forbid(unsafe_code)]

mod backend;
mod layout;
mod raster;
pub(crate) use layout::GlyphInk;
pub(crate) use raster::{MaskInfo, RasterError, Rasterizer};
#[cfg(test)]
pub(crate) mod tests;

use std::error::Error;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(feature = "builtin-font")]
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::assets::{AssetError, AssetErrorKind, AssetPath, AssetRoot, read_resolved};

use backend::{Contexts, Face};
pub use layout::{
    HorizontalAlign, PlacementError, TextLayout, TextMetrics, TextStyle, VerticalAlign,
};

/// Largest supported encoded font file.
pub const MAX_FONT_BYTES: usize = 8 * 1024 * 1024;
/// Maximum admitted font bytes per catalog.
pub const MAX_CATALOG_BYTES: usize = 32 * 1024 * 1024;
/// Maximum registered faces per catalog.
pub const MAX_FONT_FACES: usize = 32;

#[cfg(feature = "builtin-font")]
const BUILTIN_FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/noto-sans-regular.ttf");

#[cfg(feature = "builtin-font")]
fn shared_builtin_font_bytes() -> Arc<[u8]> {
    static BYTES: OnceLock<Arc<[u8]>> = OnceLock::new();
    Arc::clone(BYTES.get_or_init(|| Arc::from(BUILTIN_FONT_BYTES)))
}

static NEXT_CATALOG_ID: AtomicU64 = AtomicU64::new(1);

/// An opaque font reference scoped to its catalog.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct FontHandle {
    catalog: u64,
    slot: u8,
}

/// A recoverable font file, admission or registration failure.
#[derive(Debug)]
#[non_exhaustive]
pub enum FontError {
    Asset(AssetError),
    UnsupportedFormat,
    InvalidFaceIndex { index: usize },
    InvalidFont(&'static str),
    FileLimit,
    ByteLimit,
    FaceLimit,
    Allocation,
    IdentityExhausted,
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asset(error) => write!(f, "{error}"),
            Self::UnsupportedFormat => {
                f.write_str("expected a single static TrueType outline font")
            }
            Self::InvalidFaceIndex { index } => {
                write!(f, "single-face font cannot select face {index}")
            }
            Self::InvalidFont(detail) => write!(f, "invalid font: {detail}"),
            Self::FileLimit => f.write_str("font file exceeds 8 MiB"),
            Self::ByteLimit => f.write_str("font catalog exceeds 32 MiB"),
            Self::FaceLimit => f.write_str("font catalog cannot exceed 32 faces"),
            Self::Allocation => f.write_str("cannot reserve font catalog storage"),
            Self::IdentityExhausted => f.write_str("font catalog identity exhausted"),
        }
    }
}

impl Error for FontError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Asset(error) => Some(error),
            _ => None,
        }
    }
}

/// A failure to create a complete logical text layout.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum LayoutError {
    ForeignFont,
    InvalidFontHandle,
    InvalidSize,
    UnsupportedCharacter { byte: usize, character: char },
    InputLimit,
    LineLimit,
    GlyphLimit,
    Allocation,
    InvalidBackendOutput,
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ForeignFont => f.write_str("font handle belongs to another catalog"),
            Self::InvalidFontHandle => {
                f.write_str("font handle does not identify a registered face")
            }
            Self::InvalidSize => {
                f.write_str("logical font size must be finite and in 1..=256 units per em")
            }
            Self::UnsupportedCharacter { byte, character } => write!(
                f,
                "unsupported text U+{:04X} at byte {byte}",
                u32::from(*character)
            ),
            Self::InputLimit => f.write_str("text exceeds 16 KiB"),
            Self::LineLimit => f.write_str("text exceeds 64 explicit lines"),
            Self::GlyphLimit => f.write_str("layout exceeds 4096 positioned glyphs"),
            Self::Allocation => f.write_str("cannot reserve layout storage"),
            Self::InvalidBackendOutput => {
                f.write_str("font backend returned invalid positions or source ranges")
            }
        }
    }
}

impl Error for LayoutError {}

struct Entry {
    path: Option<PathBuf>,
    face: Arc<Face>,
}

/// An application-owned catalog of validated single-face TrueType fonts.
///
/// A completed layout owns a shared face and remains valid after the catalog
/// is dropped. Handles are for catalog operations and cannot be reused with
/// another catalog.
#[derive(Default)]
pub struct Fonts {
    id: Option<u64>,
    entries: Vec<Entry>,
    bytes: usize,
    contexts: Contexts,
}

impl Fonts {
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a catalog preloaded with the embedded fallback font (Noto Sans
    /// Regular, SIL Open Font License 1.1).
    ///
    /// Requires the optional `builtin-font` Cargo feature.
    #[cfg(feature = "builtin-font")]
    pub fn with_builtin() -> Result<(Self, FontHandle), FontError> {
        let mut fonts = Self::new();
        let handle = fonts.load_builtin()?;
        Ok((fonts, handle))
    }

    /// Register the embedded fallback font (Noto Sans Regular, SIL OFL 1.1)
    /// without touching the filesystem. Repeated calls on the same catalog
    /// return the existing handle without duplicating font bytes.
    ///
    /// Requires the optional `builtin-font` Cargo feature.
    #[cfg(feature = "builtin-font")]
    pub fn load_builtin(&mut self) -> Result<FontHandle, FontError> {
        self.register(shared_builtin_font_bytes(), 0)
    }

    /// Load the selected face using the engine's bounded asset-read policy.
    /// Repeated requests for the same canonical file and face return its
    /// existing handle. Static TrueType currently accepts face index zero.
    pub fn load(
        &mut self,
        root: &AssetRoot,
        path: AssetPath<'_>,
        face_index: usize,
    ) -> Result<FontHandle, FontError> {
        let canonical = root.resolve(path).map_err(FontError::Asset)?;
        if face_index == 0
            && let Some(slot) = self
                .entries
                .iter()
                .position(|e| e.path.as_ref() == Some(&canonical))
        {
            return Ok(self.handle(slot));
        }
        self.check_faces()?;
        let remaining = MAX_CATALOG_BYTES - self.bytes;
        let bound = remaining.min(MAX_FONT_BYTES);
        let bytes = read_resolved(&canonical, path, bound).map_err(|error| {
            if matches!(error.kind, AssetErrorKind::Limit("encoded file bytes")) {
                if remaining < MAX_FONT_BYTES {
                    FontError::ByteLimit
                } else {
                    FontError::FileLimit
                }
            } else {
                FontError::Asset(error)
            }
        })?;
        self.add(Arc::from(bytes), face_index, Some(canonical))
    }

    /// Register immutable owned bytes. Clones of the same allocation and face
    /// reuse the existing handle. Distinct allocations are separate resources,
    /// even when the bytes happen to match.
    pub fn register(
        &mut self,
        bytes: Arc<[u8]>,
        face_index: usize,
    ) -> Result<FontHandle, FontError> {
        if face_index == 0
            && let Some(slot) = self
                .entries
                .iter()
                .position(|e| Arc::ptr_eq(&e.face.bytes, &bytes))
        {
            return Ok(self.handle(slot));
        }
        self.add(bytes, face_index, None)
    }

    /// Shape and measure accepted Latin UTF-8 text at a logical size.
    ///
    /// ```no_run
    /// use gamorama5000_engine::assets::{AssetPath, AssetRoot};
    /// use gamorama5000_engine::text::{Fonts, HorizontalAlign, TextStyle, VerticalAlign};
    ///
    /// # fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// let assets = AssetRoot::open("sandbox/assets")?;
    /// let mut fonts = Fonts::new();
    /// let regular = fonts.load(&assets, AssetPath::new("fonts/noto-sans-regular.ttf")?, 0)?;
    /// let label = fonts.layout(regular, "Kjøp", TextStyle {
    ///     size: 18.0,
    ///     line_align: HorizontalAlign::Start,
    /// })?;
    /// let [width, height] = label.metrics().size();
    /// let position = label.anchor_in([20.0, 16.0, 160.0, 44.0],
    ///     HorizontalAlign::Center, VerticalAlign::Middle)?;
    /// # let _ = (width, height, position);
    /// # Ok(())
    /// # }
    /// ```
    pub fn layout(
        &mut self,
        font: FontHandle,
        text: &str,
        style: TextStyle,
    ) -> Result<TextLayout, LayoutError> {
        if Some(font.catalog) != self.id {
            return Err(LayoutError::ForeignFont);
        }
        let face = self
            .entries
            .get(usize::from(font.slot))
            .ok_or(LayoutError::InvalidFontHandle)?;
        layout::build(
            font,
            Arc::clone(&face.face),
            &mut self.contexts,
            text,
            style,
        )
    }

    fn check_faces(&self) -> Result<(), FontError> {
        if self.entries.len() == MAX_FONT_FACES {
            Err(FontError::FaceLimit)
        } else {
            Ok(())
        }
    }

    fn add(
        &mut self,
        bytes: Arc<[u8]>,
        index: usize,
        path: Option<PathBuf>,
    ) -> Result<FontHandle, FontError> {
        if bytes.len() > MAX_FONT_BYTES {
            return Err(FontError::FileLimit);
        }
        self.check_faces()?;
        let total = self
            .bytes
            .checked_add(bytes.len())
            .filter(|&count| count <= MAX_CATALOG_BYTES)
            .ok_or(FontError::ByteLimit)?;
        let face = Face::new(bytes, index)?;
        self.entries
            .try_reserve(1)
            .map_err(|_| FontError::Allocation)?;
        let catalog = match self.id {
            Some(id) => id,
            None => NEXT_CATALOG_ID
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                    value.checked_add(1)
                })
                .map_err(|_| FontError::IdentityExhausted)?,
        };
        let handle = FontHandle {
            catalog,
            slot: self.entries.len() as u8,
        };
        self.entries.push(Entry {
            path,
            face: Arc::new(face),
        });
        self.id = Some(catalog);
        self.bytes = total;
        Ok(handle)
    }

    fn handle(&self, slot: usize) -> FontHandle {
        FontHandle {
            catalog: self.id.expect("published font has an owner"),
            slot: slot as u8,
        }
    }
}

/// Whether the current shaper accepts this left-to-right text fragment.
pub(crate) fn supported_fragment(text: &str) -> bool {
    backend::check_text(text, 0).is_ok()
}
