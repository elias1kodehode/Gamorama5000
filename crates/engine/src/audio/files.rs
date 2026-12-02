use std::io::Cursor;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use kira::Frame;
use symphonia::core::audio::layouts::{CHANNEL_LAYOUT_MONO, CHANNEL_LAYOUT_STEREO};
use symphonia::core::codecs::audio::{AudioDecoderOptions, well_known::*};
use symphonia::core::formats::FormatOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use super::samples::{Samples, frame_budget, validate_sample};
use super::{AudioError, AudioSystem, SoundClass, SoundHandle, SoundRecord};
use crate::assets::{AssetPath, AssetRoot, read_resolved};

const ENCODED_LIMIT: usize = 64 * 1024 * 1024;
const PACKET_LIMIT: usize = 1_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SoundLoadStats {
    pub cache_hit: bool,
    pub encoded_bytes: usize,
    pub read: Duration,
    pub decode: Duration,
}

impl AudioSystem {
    /// Loads a static WAV PCM or Ogg Vorbis sound from a managed asset root.
    /// A cache hit reuses the published allocation for the file and class.
    pub fn load_sound(
        &mut self,
        root: &AssetRoot,
        path: AssetPath<'_>,
        class: SoundClass,
    ) -> Result<(SoundHandle, SoundLoadStats), AudioError> {
        self.ensure_open()?;
        self.maintain();
        let source = root.resolve(path).map_err(AudioError::File)?;
        if let Some((id, _)) = self.sounds.iter().find(|(_, record)| {
            record.live && record.class == class && record.source.as_ref() == Some(&source)
        }) {
            return Ok((
                SoundHandle(id),
                SoundLoadStats {
                    cache_hit: true,
                    ..Default::default()
                },
            ));
        }
        let id = self.sounds.reserve()?;
        let started = Instant::now();
        let encoded = read_resolved(&source, path, ENCODED_LIMIT).map_err(AudioError::File)?;
        let read = started.elapsed();
        let encoded_bytes = encoded.len();
        let started = Instant::now();
        let samples =
            decode(encoded, class, self.available_bytes()).map_err(|error| match error {
                AudioError::Decode(reason) => {
                    AudioError::Decode(format!("{}: {reason}", path.as_str()))
                }
                other => other,
            })?;
        let decode = started.elapsed();
        self.publish_file(id, class, source, samples);
        Ok((
            SoundHandle(id),
            SoundLoadStats {
                cache_hit: false,
                encoded_bytes,
                read,
                decode,
            },
        ))
    }

    fn publish_file(
        &mut self,
        id: super::Id,
        class: SoundClass,
        source: PathBuf,
        samples: Samples,
    ) {
        self.sounds.insert(
            id,
            SoundRecord {
                samples,
                class,
                live: true,
                source: Some(source),
            },
        );
    }
}

enum Container {
    Wave(usize),
    Ogg,
}

fn bad(message: &str) -> AudioError {
    AudioError::Decode(message.to_owned())
}

fn decode_error(error: symphonia::core::errors::Error) -> AudioError {
    AudioError::Decode(error.to_string())
}

fn decode(encoded: Vec<u8>, class: SoundClass, available: usize) -> Result<Samples, AudioError> {
    let container = match encoded.get(..4) {
        Some(b"RIFF") if encoded.get(8..12) == Some(b"WAVE") => {
            Container::Wave(check_wave(&encoded)?)
        }
        Some(b"OggS") => {
            check_ogg(&encoded)?;
            Container::Ogg
        }
        _ => return Err(AudioError::UnsupportedFile("expected RIFF/WAVE or Ogg")),
    };
    let stream = MediaSourceStream::new(Box::new(Cursor::new(encoded)), Default::default());
    let mut format = symphonia::default::get_probe()
        .probe(
            &Hint::new(),
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(decode_error)?;
    let [track] = format.tracks() else {
        return Err(AudioError::UnsupportedFile(
            "expected exactly one audio track",
        ));
    };
    let id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or(AudioError::UnsupportedFile("missing audio codec"))?;
    let supported = match container {
        Container::Wave(_) => matches!(
            params.codec,
            CODEC_ID_PCM_U8
                | CODEC_ID_PCM_S16LE
                | CODEC_ID_PCM_S24LE
                | CODEC_ID_PCM_S32LE
                | CODEC_ID_PCM_F32LE
        ),
        Container::Ogg => params.codec == CODEC_ID_VORBIS,
    };
    if !supported {
        return Err(AudioError::UnsupportedFile(
            "expected supported WAV PCM or Ogg Vorbis",
        ));
    }
    let rate = params
        .sample_rate
        .ok_or(AudioError::UnsupportedFile("missing sample rate"))?;
    let channels = params
        .channels
        .as_ref()
        .ok_or(AudioError::UnsupportedFile("missing channel layout"))?;
    if channels != &CHANNEL_LAYOUT_MONO && channels != &CHANNEL_LAYOUT_STEREO {
        return Err(AudioError::UnsupportedFile(
            "expected conventional mono or left/right stereo",
        ));
    }
    let channels = channels.clone();
    let count = channels.count();
    let limit = frame_budget(rate, class, available)?;
    if matches!(container, Container::Wave(frames) if frames > limit) {
        return Err(AudioError::Limit("decoded duration or payload"));
    }
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(decode_error)?;

    let mut frames = Vec::new();
    let mut packet_pcm = Vec::<f32>::new();
    let mut packets = 0;
    while let Some(packet) = format.next_packet().map_err(decode_error)? {
        packets += 1;
        if packets > PACKET_LIMIT {
            return Err(AudioError::Limit("audio packet count"));
        }
        if packet.track_id != id {
            return Err(AudioError::UnsupportedFile("multiple audio streams"));
        }
        let pcm = decoder.decode(&packet).map_err(decode_error)?;
        if pcm.spec().rate() != rate || pcm.spec().channels() != &channels {
            return Err(AudioError::UnsupportedFile(
                "sample rate or channel layout changed",
            ));
        }
        let new_len = frames
            .len()
            .checked_add(pcm.frames())
            .filter(|&len| len <= limit)
            .ok_or(AudioError::Limit("decoded duration or payload"))?;
        let values = pcm
            .frames()
            .checked_mul(count)
            .ok_or(AudioError::Limit("packet sample count"))?;
        packet_pcm.clear();
        packet_pcm
            .try_reserve_exact(values)
            .map_err(|_| AudioError::Capacity("packet PCM"))?;
        packet_pcm.resize(values, 0.0);
        pcm.copy_to_slice_interleaved(packet_pcm.as_mut_slice());

        // Bound geometric growth by the admitted frame budget.
        if new_len > frames.capacity() {
            let capacity = new_len.max(frames.capacity().saturating_mul(2).min(limit));
            frames
                .try_reserve_exact(capacity - frames.len())
                .map_err(|_| AudioError::Capacity("decoded sound frames"))?;
        }
        for frame in packet_pcm.chunks_exact(count) {
            let left = sample(frame[0], &container)?;
            let right = sample(frame[count - 1], &container)?;
            frames.push(Frame::new(left, right));
        }
        while !format.metadata().is_latest() {
            format.metadata().pop();
        }
    }
    if frames.is_empty()
        || matches!(container, Container::Wave(expected) if frames.len() != expected)
    {
        return Err(bad("empty or incomplete audio stream"));
    }
    Ok(Samples {
        rate,
        frames: frames.into(),
    })
}

fn sample(value: f32, container: &Container) -> Result<f32, AudioError> {
    // Vorbis can overshoot normalized full scale. Float PCM must already meet
    // the same sample contract as application-provided PCM.
    if value.is_finite() && matches!(container, Container::Ogg) {
        return Ok(value.clamp(-1.0, 1.0));
    }
    validate_sample(value)?;
    Ok(value)
}

fn check_wave(bytes: &[u8]) -> Result<usize, AudioError> {
    let length = bytes.get(4..8).ok_or_else(|| bad("missing RIFF size"))?;
    let length = u32::from_le_bytes(length.try_into().expect("four bytes")) as usize;
    if length.checked_add(8) != Some(bytes.len()) {
        return Err(bad("RIFF length does not match the file"));
    }
    let mut chunks = &bytes[12..];
    let mut align = None;
    let mut data = None;
    while !chunks.is_empty() {
        let header = chunks
            .get(..8)
            .ok_or_else(|| bad("incomplete RIFF chunk header"))?;
        let size = u32::from_le_bytes(header[4..8].try_into().expect("four bytes")) as usize;
        let (payload, rest) = chunks[8..]
            .split_at_checked(size)
            .ok_or_else(|| bad("incomplete RIFF chunk"))?;
        chunks = rest
            .get(size % 2..)
            .ok_or_else(|| bad("missing RIFF chunk padding"))?;
        match &header[..4] {
            b"fmt " if align.is_none() && size >= 16 => {
                align = Some(usize::from(u16::from_le_bytes([payload[12], payload[13]])));
            }
            b"data" if data.is_none() => data = Some(size),
            b"fmt " | b"data" => return Err(bad("invalid or duplicate WAVE chunk")),
            _ => {}
        }
    }
    let align = align
        .filter(|&n| n > 0)
        .ok_or_else(|| bad("missing WAVE block alignment"))?;
    let data = data
        .filter(|&n| n > 0 && n.is_multiple_of(align))
        .ok_or_else(|| bad("missing or incomplete WAVE frames"))?;
    Ok(data / align)
}

const fn ogg_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut index = 0;
    while index < table.len() {
        let mut value = (index as u32) << 24;
        let mut bit = 0;
        while bit < 8 {
            value = (value << 1)
                ^ if value & 0x8000_0000 != 0 {
                    0x04c1_1db7
                } else {
                    0
                };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
}

const OGG_TABLE: [u32; 256] = ogg_table();

fn check_ogg(mut bytes: &[u8]) -> Result<(), AudioError> {
    // Validate the physical stream envelope before the tolerant upstream
    // demuxer can recover past a bad page and return a partial clip.
    let mut serial = None;
    let mut sequence = 0_u32;
    let mut continued = false;
    while !bytes.is_empty() {
        let header = bytes
            .get(..27)
            .ok_or_else(|| bad("incomplete Ogg page header"))?;
        let flags = header[5];
        if &header[..5] != b"OggS\0"
            || flags & !7 != 0
            || (flags & 2 != 0) != serial.is_none()
            || (flags & 1 != 0) != continued
        {
            return Err(bad("invalid or chained Ogg stream"));
        }
        let this_serial = &header[14..18];
        if serial.get_or_insert(this_serial) != &this_serial
            || u32::from_le_bytes(header[18..22].try_into().expect("four bytes")) != sequence
        {
            return Err(bad("multiple streams or missing Ogg page"));
        }
        sequence = sequence
            .checked_add(1)
            .ok_or(AudioError::Limit("Ogg page count"))?;
        let segment_end = 27 + usize::from(header[26]);
        let segments = bytes
            .get(27..segment_end)
            .ok_or_else(|| bad("incomplete Ogg segment table"))?;
        let page_len = segment_end + segments.iter().map(|&n| usize::from(n)).sum::<usize>();
        let (page, next) = bytes
            .split_at_checked(page_len)
            .ok_or_else(|| bad("incomplete Ogg page payload"))?;
        let mut crc = 0_u32;
        for (index, &byte) in page.iter().enumerate() {
            let value = if (22..26).contains(&index) { 0 } else { byte };
            crc = (crc << 8) ^ OGG_TABLE[usize::from(value ^ (crc >> 24) as u8)];
        }
        if crc.to_le_bytes() != header[22..26] {
            return Err(bad("Ogg page checksum mismatch"));
        }
        continued = segments.last() == Some(&255);
        if flags & 4 != 0 {
            return if next.is_empty() && !continued {
                Ok(())
            } else {
                Err(bad("incomplete or chained Ogg ending"))
            };
        }
        bytes = next;
    }
    Err(bad("missing Ogg end-of-stream page"))
}

#[cfg(test)]
mod tests;
