use std::collections::HashMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use ::png::{BitDepth, ColorType, Decoder, DecodingError, Limits, Transformations};

use super::{AssetError, AssetErrorKind, AssetPath, AssetRoot, read_resolved};
use crate::{TextureError, TextureFilter, TextureHandle, TextureRegistry};

const ENCODED_LIMIT: usize = 32 * 1024 * 1024;
const DIMENSION_LIMIT: u32 = 4096;
const RGBA_LIMIT: usize = 64 * 1024 * 1024;
const DECODER_LIMIT: usize = 16 * 1024 * 1024;

/// Checked, top-down RGBA8 pixels using the engine's authored-sRGB convention.
#[derive(Debug)]
pub struct DecodedPng {
    size: [u32; 2],
    rgba: Vec<u8>,
}

impl DecodedPng {
    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
}

/// Decodes one complete static PNG without a window or GPU.
///
/// RGB/RGBA and grayscale-alpha accept 8-bit samples. Grayscale and indexed
/// images also accept 1/2/4-bit input. Sixteen-bit and animated PNGs are rejected.
pub fn decode_png(encoded: &[u8]) -> Result<DecodedPng, AssetError> {
    decode(encoded, None, DIMENSION_LIMIT).map(|(image, ..)| image)
}

fn decode(
    encoded: &[u8],
    key: Option<AssetPath<'_>>,
    max_dimension: u32,
) -> Result<(DecodedPng, Duration, Duration), AssetError> {
    let started = Instant::now();
    let error = |kind| AssetError::new(kind, "decode PNG", key);
    let decoder_error = |cause: DecodingError| match cause {
        DecodingError::LimitsExceeded => error(AssetErrorKind::Limit("PNG decoder internals")),
        other => error(AssetErrorKind::Decode(other.to_string())),
    };
    if encoded.len() > ENCODED_LIMIT {
        return Err(error(AssetErrorKind::Limit("encoded PNG bytes")));
    }
    let chunks = encoded
        .strip_prefix(b"\x89PNG\r\n\x1a\n")
        .ok_or_else(|| error(AssetErrorKind::UnsupportedFormat))?;
    check_chunks(chunks).map_err(error)?;

    let mut decoder = Decoder::new_with_limits(
        Cursor::new(encoded),
        Limits {
            bytes: DECODER_LIMIT,
        },
    );
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.ignore_checksums(false);
    decoder.set_transformations(Transformations::EXPAND);
    let header = decoder.read_header_info().map_err(decoder_error)?;
    let size = [header.width, header.height];
    let [width, height] = size;
    let (pixels, final_bytes) = rgba_layout(size, max_dimension).map_err(error)?;
    if header.bit_depth == BitDepth::Sixteen {
        return Err(error(AssetErrorKind::UnsupportedLayout("16-bit samples")));
    }
    let mut reader = decoder.read_info().map_err(decoder_error)?;
    let (color, depth) = reader.output_color_type();
    let channels = color.samples();
    let packed = pixels
        .checked_mul(channels)
        .filter(|&length| length <= final_bytes && Some(length) == reader.output_buffer_size())
        .ok_or_else(|| error(AssetErrorKind::InvalidData("unexpected packed image size")))?;
    if depth != BitDepth::Eight || color == ColorType::Indexed {
        return Err(error(AssetErrorKind::UnsupportedLayout(
            "unexpanded pixels",
        )));
    }

    // Decode into the front of the final buffer and expand backwards in place.
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(final_bytes)
        .map_err(|_| error(AssetErrorKind::Capacity))?;
    rgba.resize(final_bytes, 0);
    let frame = reader
        .next_frame(&mut rgba[..packed])
        .map_err(decoder_error)?;
    if frame.width != width
        || frame.height != height
        || frame.color_type != color
        || frame.bit_depth != depth
        || frame.buffer_size() != packed
    {
        return Err(error(AssetErrorKind::InvalidData(
            "decoded frame differs from header",
        )));
    }
    reader.finish().map_err(decoder_error)?;
    let decode_time = started.elapsed();
    let conversion = Instant::now();
    expand_to_rgba(&mut rgba, pixels, color);
    Ok((DecodedPng { size, rgba }, decode_time, conversion.elapsed()))
}

fn rgba_layout(size: [u32; 2], max_dimension: u32) -> Result<(usize, usize), AssetErrorKind> {
    if size.contains(&0) {
        return Err(AssetErrorKind::InvalidData("zero image dimension"));
    }
    if size.into_iter().any(|side| side > max_dimension) {
        return Err(AssetErrorKind::Limit("PNG dimensions"));
    }
    let pixels = (size[0] as usize).checked_mul(size[1] as usize);
    pixels
        .and_then(|count| count.checked_mul(4).map(|bytes| (count, bytes)))
        .filter(|&(_, bytes)| bytes <= RGBA_LIMIT)
        .ok_or(AssetErrorKind::Limit("decoded RGBA8 bytes"))
}

fn check_chunks(mut chunks: &[u8]) -> Result<(), AssetErrorKind> {
    // Check only the outer static-file envelope. The library validates and decodes
    // the PNG payload. Its reader stops at IEND without consuming a trailer.
    while let Some(header) = chunks.get(..8) {
        let size = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        let typ = &header[4..];
        let rest = size
            .checked_add(12)
            .and_then(|end| chunks.get(end..))
            .ok_or(AssetErrorKind::InvalidData("incomplete PNG chunk"))?;
        match typ {
            b"acTL" | b"fcTL" | b"fdAT" => {
                return Err(AssetErrorKind::UnsupportedLayout("animated PNG"));
            }
            b"IEND" if size == 0 && rest.is_empty() => return Ok(()),
            b"IEND" => {
                return Err(AssetErrorKind::InvalidData(
                    "invalid IEND or trailing PNG bytes",
                ));
            }
            b"IHDR" | b"PLTE" | b"IDAT" => {}
            _ if !typ.iter().all(u8::is_ascii_alphabetic) => {
                return Err(AssetErrorKind::InvalidData("invalid PNG chunk type"));
            }
            _ if typ[0].is_ascii_uppercase() => {
                return Err(AssetErrorKind::UnsupportedLayout(
                    "unknown critical PNG chunk",
                ));
            }
            _ => {}
        }
        chunks = rest;
    }
    Err(AssetErrorKind::InvalidData("missing complete PNG IEND"))
}

fn expand_to_rgba(bytes: &mut [u8], pixels: usize, color: ColorType) {
    if color == ColorType::Rgba {
        return;
    }
    for pixel in (0..pixels).rev() {
        let input = pixel * color.samples();
        let level = bytes[input];
        let rgba = match color {
            ColorType::Grayscale => [level, level, level, 255],
            ColorType::GrayscaleAlpha => [level, level, level, bytes[input + 1]],
            ColorType::Rgb => [level, bytes[input + 1], bytes[input + 2], 255],
            ColorType::Indexed | ColorType::Rgba => unreachable!("checked PNG output color type"),
        };
        bytes[pixel * 4..pixel * 4 + 4].copy_from_slice(&rgba);
    }
}

/// The first logical name and payload properties of a cached texture.
#[derive(Debug)]
pub struct TextureAssetMetadata {
    pub logical_path: String,
    pub size: [u32; 2],
    pub filter: TextureFilter,
    pub encoded_bytes: usize,
    pub rgba_bytes: usize,
}

/// CPU-side timings and engine-owned buffer capacities from the last successful load.
/// An upload duration includes texture registration and queue staging on the CPU.
#[derive(Clone, Copy, Debug, Default)]
pub struct TextureAssetStats {
    pub cache_hit: bool,
    pub lookup: Duration,
    pub read: Duration,
    pub decode: Duration,
    pub conversion: Duration,
    pub upload: Duration,
    /// Encoded and prepared RGBA vector capacities during decode. Excludes decoder internals.
    pub staging_bytes: usize,
}

/// A PNG cache bound to one renderer on its first successful upload.
/// The existing texture registry owns every GPU resource.
pub struct TextureAssets {
    root: AssetRoot,
    owner: Option<u64>,
    entries: HashMap<(PathBuf, TextureFilter), CachedTexture>,
    logical: [HashMap<String, TextureHandle>; 2],
}

fn filter_index(filter: TextureFilter) -> usize {
    usize::from(filter == TextureFilter::Linear)
}

struct CachedTexture {
    handle: TextureHandle,
    metadata: TextureAssetMetadata,
}

impl TextureAssets {
    pub fn new(root: AssetRoot) -> Self {
        Self {
            root,
            owner: None,
            entries: HashMap::new(),
            logical: [HashMap::new(), HashMap::new()],
        }
    }

    /// Loads or retrieves a PNG for this registry. Returns CPU-side load observations.
    ///
    /// ```no_run
    /// use gamorama5000_engine::{TextureFilter, TextureHandle, TextureRegistry};
    /// use gamorama5000_engine::assets::{AssetError, AssetPath, AssetRoot, TextureAssets};
    ///
    /// fn preload(registry: &mut TextureRegistry<'_>, root: AssetRoot) -> Result<TextureHandle, AssetError> {
    ///     let mut cache = TextureAssets::new(root);
    ///     let key = AssetPath::new("sprites/atlas.png")?;
    ///     let (texture, _) = cache.load_png(registry, key, TextureFilter::Nearest)?;
    ///     Ok(texture)
    /// }
    /// ```
    pub fn load_png(
        &mut self,
        registry: &mut TextureRegistry<'_>,
        key: AssetPath<'_>,
        filter: TextureFilter,
    ) -> Result<(TextureHandle, TextureAssetStats), AssetError> {
        self.load(
            registry.store.owner,
            registry.device.limits().max_texture_dimension_2d,
            key,
            filter,
            |image| registry.create_rgba8(image.size(), image.rgba(), filter),
        )
    }

    /// Successful uploads through this cache, excluding generated texture registration.
    pub fn uploads(&self) -> usize {
        self.entries.len()
    }

    pub fn metadata(&self) -> impl Iterator<Item = (TextureHandle, &TextureAssetMetadata)> {
        self.entries
            .values()
            .map(|entry| (entry.handle, &entry.metadata))
    }

    fn load(
        &mut self,
        owner: u64,
        max_dimension: u32,
        key: AssetPath<'_>,
        filter: TextureFilter,
        upload: impl FnOnce(&DecodedPng) -> Result<TextureHandle, TextureError>,
    ) -> Result<(TextureHandle, TextureAssetStats), AssetError> {
        let started = Instant::now();
        let error = |kind, stage| AssetError::new(kind, stage, Some(key));
        if self.owner.is_some_and(|old| old != owner) {
            return Err(error(AssetErrorKind::ForeignOwner, "use texture cache"));
        }
        if !key.as_str().ends_with(".png") {
            return Err(error(AssetErrorKind::UnsupportedFormat, "load PNG"));
        }
        let bucket = filter_index(filter);
        if let Some(&handle) = self.logical[bucket].get(key.as_str()) {
            return Ok((
                handle,
                TextureAssetStats {
                    cache_hit: true,
                    lookup: started.elapsed(),
                    ..Default::default()
                },
            ));
        }
        let cache_key = (self.root.resolve(key)?, filter);
        let cached = self.entries.get(&cache_key);
        let lookup = started.elapsed();
        if let Some(entry) = cached {
            let handle = entry.handle;
            let reserve_error = |_| error(AssetErrorKind::Capacity, "reserve texture cache");
            self.logical[bucket].try_reserve(1).map_err(reserve_error)?;
            let mut alias_key = String::new();
            alias_key
                .try_reserve_exact(key.as_str().len())
                .map_err(reserve_error)?;
            alias_key.push_str(key.as_str());
            self.logical[bucket].insert(alias_key, handle);
            return Ok((
                handle,
                TextureAssetStats {
                    cache_hit: true,
                    lookup,
                    ..Default::default()
                },
            ));
        }
        let started = Instant::now();
        let encoded = read_resolved(&cache_key.0, key, ENCODED_LIMIT)?;
        let read = started.elapsed();
        let (image, decode, conversion) =
            decode(&encoded, Some(key), max_dimension.min(DIMENSION_LIMIT))?;
        let staging_bytes = encoded.capacity() + image.rgba.capacity();
        let encoded_bytes = encoded.len();
        drop(encoded);

        let reserve_error = |_| error(AssetErrorKind::Capacity, "reserve texture cache");
        self.entries.try_reserve(1).map_err(reserve_error)?;
        self.logical[bucket].try_reserve(1).map_err(reserve_error)?;
        let mut logical_path = String::new();
        logical_path
            .try_reserve_exact(key.as_str().len())
            .map_err(reserve_error)?;
        logical_path.push_str(key.as_str());
        let mut logical_key = String::new();
        logical_key
            .try_reserve_exact(key.as_str().len())
            .map_err(reserve_error)?;
        logical_key.push_str(key.as_str());
        let metadata = TextureAssetMetadata {
            logical_path,
            size: image.size,
            filter,
            encoded_bytes,
            rgba_bytes: image.rgba.len(),
        };
        let started = Instant::now();
        let handle = upload(&image).map_err(|cause| {
            let kind = if cause == TextureError::Capacity {
                AssetErrorKind::Capacity
            } else {
                AssetErrorKind::Graphics(cause)
            };
            error(kind, "register PNG texture")
        })?;
        let upload = started.elapsed();
        self.entries
            .insert(cache_key, CachedTexture { handle, metadata });
        self.logical[bucket].insert(logical_key, handle);
        self.owner = Some(owner);
        Ok((
            handle,
            TextureAssetStats {
                cache_hit: false,
                lookup,
                read,
                decode,
                conversion,
                upload,
                staging_bytes,
            },
        ))
    }
}

#[cfg(test)]
mod tests;
