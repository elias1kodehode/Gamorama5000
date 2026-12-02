use super::*;
use crate::assets::AssetErrorKind;
use std::fs;

const WAV: &[u8] = include_bytes!("../../../../../sandbox/assets/audio/chime.wav");
const OGG: &[u8] = include_bytes!("../../../../../sandbox/assets/audio/chime.ogg");

#[test]
fn wav_preserves_source_values_and_vorbis_channels() {
    let wav = decode(WAV.to_vec(), SoundClass::Effect, usize::MAX).unwrap();
    assert_eq!(wav.rate, 48_000);
    assert_eq!(wav.frames.len(), 9600);
    for (source, decoded) in WAV[44..].as_chunks::<4>().0.iter().zip(wav.frames.iter()) {
        let left = f32::from(i16::from_le_bytes([source[0], source[1]])) / 32768.0;
        let right = f32::from(i16::from_le_bytes([source[2], source[3]])) / 32768.0;
        assert_eq!((decoded.left, decoded.right), (left, right));
    }
    let ogg = decode(OGG.to_vec(), SoundClass::Effect, usize::MAX).unwrap();
    assert_eq!(ogg.rate, 48_000);
    // VLC's valid stored stream ends at granule 4755. Decoder overlap
    // and end trimming may differ by at most one short Vorbis block here.
    assert!(ogg.frames.len().abs_diff(4755) <= 256);
    let rms = |f: fn(&Frame) -> f32| {
        (ogg.frames.iter().map(|frame| f(frame).powi(2)).sum::<f32>() / ogg.frames.len() as f32)
            .sqrt()
    };
    assert!((0.022..0.039).contains(&rms(|frame| frame.left)));
    assert!((0.012..0.023).contains(&rms(|frame| frame.right)));
}

#[test]
fn malformed_files_and_limits_reject_atomically() {
    assert!(matches!(
        decode(b"not audio".to_vec(), SoundClass::Effect, usize::MAX),
        Err(AudioError::UnsupportedFile(_))
    ));
    assert!(
        decode(
            WAV[..WAV.len() - 2].to_vec(),
            SoundClass::Effect,
            usize::MAX
        )
        .is_err()
    );
    let mut odd = WAV.to_vec();
    odd[32] = 3;
    odd[33] = 0;
    assert!(decode(odd, SoundClass::Effect, usize::MAX).is_err());
    let mut corrupt = OGG.to_vec();
    corrupt[28] ^= 1;
    assert!(decode(corrupt, SoundClass::Effect, usize::MAX).is_err());
    assert!(
        decode(
            OGG[..OGG.len() - 10].to_vec(),
            SoundClass::Effect,
            usize::MAX
        )
        .is_err()
    );
    assert!(matches!(
        decode(WAV.to_vec(), SoundClass::Effect, 64),
        Err(AudioError::Limit(_))
    ));
    assert!(matches!(
        decode(OGG.to_vec(), SoundClass::Effect, 64),
        Err(AudioError::Limit(_))
    ));
}

#[test]
fn canonical_cache_hits_failed_repair_and_unload() {
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join("fixture.wav"));
            let _ = fs::remove_dir(&self.0);
        }
    }
    let fixture =
        Fixture(std::env::temp_dir().join(format!("gamorama-audio-files-{}", std::process::id())));
    fs::create_dir(&fixture.0).unwrap();
    let root = AssetRoot::open(&fixture.0).unwrap();
    let key = AssetPath::new("fixture.wav").unwrap();
    let path = fixture.0.join(key.as_str());
    let mut system = AudioSystem::disabled().unwrap();
    assert!(
        matches!(system.load_sound(&root, key, SoundClass::Effect), Err(AudioError::File(error))
        if matches!(error.kind, AssetErrorKind::MissingFile))
    );
    let oversized = fs::File::create(&path).unwrap();
    oversized.set_len(ENCODED_LIMIT as u64 + 1).unwrap();
    drop(oversized);
    assert!(
        matches!(system.load_sound(&root, key, SoundClass::Effect), Err(AudioError::File(error))
        if matches!(error.kind, AssetErrorKind::Limit(_)))
    );
    fs::write(&path, b"wrong").unwrap();
    assert!(system.load_sound(&root, key, SoundClass::Effect).is_err());
    assert_eq!(system.stats().live_sounds, 0);
    fs::write(&path, WAV).unwrap();
    let (original, stats) = system.load_sound(&root, key, SoundClass::Effect).unwrap();
    assert!(!stats.cache_hit);
    fs::write(&path, b"bad").unwrap();
    let (cached, stats) = system.load_sound(&root, key, SoundClass::Effect).unwrap();
    assert_eq!(original, cached);
    assert!(stats.cache_hit);
    assert!(system.load_sound(&root, key, SoundClass::Music).is_err());
    system.unload(original).unwrap();
    assert!(system.load_sound(&root, key, SoundClass::Effect).is_err());
    fs::write(&path, WAV).unwrap();
    let (reloaded, _) = system.load_sound(&root, key, SoundClass::Effect).unwrap();
    assert_ne!(reloaded, original);
}
