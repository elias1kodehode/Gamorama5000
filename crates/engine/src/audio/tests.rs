use super::*;
use kira::Frame;
use kira::backend::Renderer;

mod health;
mod routing;

pub(super) struct Capture {
    renderer: Option<Renderer>,
    pub(super) native: Option<ControlledNative>,
}

pub(super) struct ControlledNative {
    pub health: NativeAudioHealth,
    pub shutdown: ShutdownStatus,
    pub shutdown_calls: usize,
    pub errors: std::collections::VecDeque<String>,
    pub dropped: Option<u64>,
}

impl Backend for Capture {
    type Settings = ();
    type Error = std::convert::Infallible;

    fn setup(_: (), _: usize) -> Result<(Self, u32), Self::Error> {
        Ok((
            Self {
                renderer: None,
                native: None,
            },
            48_000,
        ))
    }

    fn start(&mut self, renderer: Renderer) -> Result<(), Self::Error> {
        self.renderer = Some(renderer);
        Ok(())
    }
}

fn headless() -> AudioSystem {
    let mut audio = AudioSystem::disabled().unwrap();
    let mut mixer = mix::Mixer::new(kira::AudioManager::new(manager_settings()).unwrap());
    mixer.initialize_tracks().unwrap();
    audio.output = Output::Headless(Box::new(mixer));
    audio
}

fn render(audio: &mut AudioSystem, frames: usize) -> Vec<f32> {
    let Output::Headless(mixer) = &mut audio.output else {
        panic!("expected capture backend")
    };
    let renderer = mixer.manager.backend_mut().renderer.as_mut().unwrap();
    let mut output = vec![0.0; frames * 2];
    for chunk in output.chunks_mut(256) {
        renderer.on_start_processing();
        renderer.process(chunk, 2);
    }
    output
}

fn near(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.002,
        "{actual} not close to {expected}"
    );
}

fn looping() -> PlayOptions {
    PlayOptions {
        looping: true,
        ..PlayOptions::default()
    }
}

#[test]
fn pcm_validation_and_accounting() {
    let mut a = AudioSystem::disabled().unwrap();
    let mono = a
        .insert_pcm(48_000, 1, &[0.25, -0.5], SoundClass::Effect)
        .unwrap();
    assert_eq!(
        a.live_sound(mono).unwrap().samples.frames[0],
        Frame::new(0.25, 0.25)
    );
    let stereo = a
        .insert_pcm(8_000, 2, &[0.25, -0.5], SoundClass::Music)
        .unwrap();
    assert_eq!(
        a.live_sound(stereo).unwrap().samples.frames[0],
        Frame::new(0.25, -0.5)
    );
    assert_eq!(a.stats().retained_bytes, 3 * size_of::<Frame>());
    for (rate, channels, input) in [
        (7999, 1, &[0.0][..]),
        (96_001, 1, &[0.0]),
        (8_000, 0, &[0.0]),
        (8_000, 2, &[0.0]),
        (8_000, 1, &[]),
        (8_000, 1, &[f32::INFINITY]),
        (8_000, 1, &[f32::NAN]),
        (8_000, 1, &[1.01]),
    ] {
        assert!(matches!(
            a.insert_pcm(rate, channels, input, SoundClass::Effect),
            Err(AudioError::InvalidPcm(_))
        ));
    }
    assert!(matches!(
        a.insert_pcm(8_000, 1, &vec![0.0; 120_001], SoundClass::Effect),
        Err(AudioError::Limit(_))
    ));
    assert_eq!(
        samples::frame_budget(96_000, SoundClass::Music, usize::MAX).unwrap(),
        64 * 1024 * 1024 / size_of::<Frame>()
    );
    assert_eq!(
        samples::frame_budget(48_000, SoundClass::Music, 13).unwrap(),
        1
    );
    assert!(matches!(
        a.play(mono, PlayOptions::default()),
        Err(AudioError::Unavailable)
    ));
    assert_eq!(a.stats().occupied_voices, 0);
}

#[test]
fn shared_retirement_upon_individual_voice_reclamation() {
    let mut a = headless();
    let s = a
        .insert_pcm(48_000, 1, &[0.1; 256], SoundClass::Effect)
        .unwrap();
    let allocation = Arc::downgrade(&a.live_sound(s).unwrap().samples.frames);
    let finite = a.play(s, PlayOptions::default()).unwrap();
    let looped = a.play(s, looping()).unwrap();
    assert_eq!(allocation.strong_count(), 3);
    assert_eq!(a.stats().retained_bytes, 256 * size_of::<Frame>());
    a.unload(s).unwrap();
    assert!(matches!(
        a.play(s, PlayOptions::default()),
        Err(AudioError::StaleHandle)
    ));
    assert_eq!(a.stats().retired_sounds, 1);
    render(&mut a, 2048);
    assert!(matches!(
        a.voice_state(finite),
        Err(AudioError::StaleHandle)
    ));
    assert_eq!(a.stats().occupied_voices, 2);
    assert_eq!(allocation.strong_count(), 3);
    assert_eq!(a.poll().reclaimed_voices, 1);
    assert_eq!(a.stats().occupied_voices, 1);
    assert_eq!(allocation.strong_count(), 2);
    assert_eq!(a.stats().retired_sounds, 1);
    a.stop(looped).unwrap();
    assert!(matches!(a.stop(looped), Err(AudioError::StaleHandle)));
    assert_eq!(a.poll().reclaimed_voices, 0);
    render(&mut a, 4096);
    let reaped = a.poll();
    assert_eq!((reaped.reclaimed_voices, reaped.reclaimed_sounds), (1, 1));
    assert_eq!(allocation.strong_count(), 0);
    assert_eq!(a.stats().retained_bytes, 0);
    let replacement = a.insert_pcm(48_000, 1, &[0.1], SoundClass::Effect).unwrap();
    assert_ne!(replacement, s);
    assert!(matches!(a.sound_info(s), Err(AudioError::StaleHandle)));
}

#[test]
fn limits_reject_newest_and_handles_are_scoped() {
    let mut a = headless();
    let mut b = headless();
    let s = a
        .insert_pcm(48_000, 1, &[0.01; 512], SoundClass::Effect)
        .unwrap();
    let music = a
        .insert_pcm(48_000, 1, &[0.01; 512], SoundClass::Music)
        .unwrap();
    assert!(matches!(
        b.play(s, looping()),
        Err(AudioError::ForeignHandle)
    ));
    let first = a.play(s, looping()).unwrap();
    for _ in 1..30 {
        a.play(s, looping()).unwrap();
    }
    assert!(matches!(a.play(s, looping()), Err(AudioError::Capacity(_))));
    a.play(music, looping()).unwrap();
    a.play(music, looping()).unwrap();
    assert!(matches!(
        a.play(music, looping()),
        Err(AudioError::Capacity(_))
    ));
    assert!(matches!(b.stop(first), Err(AudioError::ForeignHandle)));
    a.stop(first).unwrap();
    assert!(matches!(a.play(s, looping()), Err(AudioError::Capacity(_))));
    render(&mut a, 4096);
    let next = a.play(s, looping()).unwrap();
    assert_ne!(next, first);
    assert!(matches!(
        a.set_gain(first, 0.5),
        Err(AudioError::StaleHandle)
    ));
    for invalid in [
        PlayOptions {
            gain: -1.0,
            ..Default::default()
        },
        PlayOptions {
            pan: 2.0,
            ..Default::default()
        },
        PlayOptions {
            rate: f64::NAN,
            ..Default::default()
        },
    ] {
        assert!(matches!(
            a.play(s, invalid),
            Err(AudioError::InvalidPlayback(_))
        ));
    }
    assert_eq!(a.stats().occupied_voices, 32);
}

#[test]
fn exact_stereo_and_gain_with_capture() {
    let mut a = headless();
    let s = a
        .insert_pcm(48_000, 2, &[0.25, -0.125].repeat(512), SoundClass::Effect)
        .unwrap();
    let v = a.play(s, looping()).unwrap();
    let output = render(&mut a, 2048);
    near(output[2000], 0.25);
    near(output[2001], -0.125);
    a.set_gain(v, 0.5).unwrap();
    a.set_master_gain(0.5).unwrap();
    let output = render(&mut a, 2048);
    near(output[4000], 0.0625);
    near(output[4001], -0.03125);
    a.set_pan(v, 1.0).unwrap();
    let output = render(&mut a, 2048);
    near(output[4000], 0.0);
    assert!(output[4001] < -0.02);
    assert!(a.voice_state(v).is_ok());
    a.set_looping(v, false).unwrap();
    render(&mut a, 2048);
    assert!(matches!(a.voice_state(v), Err(AudioError::StaleHandle)));
}

#[test]
fn captured_rate_pause_and_resume() {
    let mut a = headless();
    let wave = (0..12_000)
        .map(|i| 0.1 * (std::f32::consts::TAU * i as f32 / 64.0).sin())
        .collect::<Vec<_>>();
    let s = a.insert_pcm(48_000, 1, &wave, SoundClass::Effect).unwrap();
    let v = a.play(s, looping()).unwrap();
    let normal = render(&mut a, 2048);
    a.set_rate(v, 2.0).unwrap();
    let fast = render(&mut a, 2048);
    let crossings = |buffer: &[f32]| {
        buffer[2048..]
            .as_chunks::<2>()
            .0
            .iter()
            .zip(buffer[2050..].as_chunks::<2>().0)
            .filter(|(a, b)| a[0] <= 0.0 && b[0] > 0.0)
            .count()
    };
    assert!(crossings(&fast).abs_diff(2 * crossings(&normal)) <= 2);
    a.set_paused(v, true).unwrap();
    a.poll();
    let paused = render(&mut a, 2048);
    assert!(a.voice_state(v).unwrap().paused);
    near(paused[4000], 0.0);
    a.set_paused(v, false).unwrap();
    a.poll();
    let resumed = render(&mut a, 2048);
    assert!(!a.voice_state(v).unwrap().paused);
    assert!(resumed[2048..].iter().any(|sample| sample.abs() > 0.02));
}

#[test]
fn sound_record_budget_and_headless_shutdown() {
    let mut audio = headless();
    let mut handles = Vec::new();
    for _ in 0..SOUND_LIMIT {
        handles.push(
            audio
                .insert_pcm(48_000, 1, &[0.1; 128], SoundClass::Effect)
                .unwrap(),
        );
    }
    assert!(matches!(
        audio.insert_pcm(48_000, 1, &[0.1], SoundClass::Effect),
        Err(AudioError::Capacity(_))
    ));
    let handle = handles[0];
    let weak = Arc::downgrade(&audio.live_sound(handle).unwrap().samples.frames);
    audio.play(handle, looping()).unwrap();
    audio.unload(handle).unwrap();
    assert_eq!(audio.stats().retired_sounds, 1);
    assert!(matches!(
        audio.insert_pcm(48_000, 1, &[0.1], SoundClass::Effect),
        Err(AudioError::Capacity(_))
    ));
    assert_eq!(audio.shutdown(Duration::ZERO), ShutdownStatus::Complete);
    assert_eq!(audio.shutdown(Duration::ZERO), ShutdownStatus::Complete);
    assert_eq!(weak.strong_count(), 0);
    assert_eq!(audio.stats(), AudioStats::default());
}

#[test]
#[ignore = "use release mode for bounded headless benchmark samples"]
fn baseline() {
    use std::hint::black_box;
    use std::time::Instant;
    for voices in [1, 8, 30] {
        let mut audio = headless();
        let pcm = [0.005; 4800];
        let started = Instant::now();
        let sound = audio
            .insert_pcm(48_000, 1, &pcm, SoundClass::Effect)
            .unwrap();
        let registration = started.elapsed();
        let started = Instant::now();
        let handles = (0..voices)
            .map(|_| audio.play(sound, looping()).unwrap())
            .collect::<Vec<_>>();
        let requests = started.elapsed();
        black_box(render(&mut audio, 4800));
        let started = Instant::now();
        black_box(render(&mut audio, 48_000));
        let processing = started.elapsed();
        for voice in handles {
            audio.stop(voice).unwrap();
        }
        black_box(render(&mut audio, 4096));
        let started = Instant::now();
        let released = audio.poll().reclaimed_voices;
        let collect = started.elapsed();
        println!(
            "audio-baseline,{voices},{},{},{},{},{},{released}",
            registration.as_nanos(),
            requests.as_nanos(),
            processing.as_nanos(),
            collect.as_nanos(),
            audio.stats().retained_bytes
        );
    }
}

/// Uses a real Windows endpoint and a renderer-drop gate, never a listening assertion.
#[cfg(target_os = "windows")]
#[test]
#[ignore = "requires the default native Windows output endpoint"]
fn native_drop_retains_protection_and_blocks_replacement() {
    use std::sync::mpsc;
    use std::time::Instant;

    struct Gate(mpsc::SyncSender<()>, mpsc::Receiver<()>);
    impl kira::effect::Effect for Gate {
        fn process(&mut self, _: &mut [Frame], _: f64, _: &kira::info::Info) {}
    }
    impl Drop for Gate {
        fn drop(&mut self) {
            let _ = self.0.try_send(());
            let _ = self.1.recv_timeout(Duration::from_secs(3));
        }
    }

    let (entered_tx, entered) = mpsc::sync_channel(1);
    let (release, release_rx) = mpsc::sync_channel(1);
    let mut audio = AudioSystem::open_native_with(AudioManagerSettings {
        main_track_builder: MainTrackBuilder::new()
            .sound_capacity(0)
            .with_built_effect(Box::new(Gate(entered_tx, release_rx))),
        ..manager_settings()
    })
    .unwrap();
    let s = audio
        .insert_pcm(48_000, 1, &[0.005; 4800], SoundClass::Effect)
        .unwrap();
    let music = audio
        .insert_pcm(48_000, 1, &[0.003; 4800], SoundClass::Music)
        .unwrap();
    let sample = Arc::downgrade(&audio.live_sound(s).unwrap().samples.frames);
    let music_sample = Arc::downgrade(&audio.live_sound(music).unwrap().samples.frames);
    let voice = audio.play(s, looping()).unwrap();
    let music_voice = audio.play(music, looping()).unwrap();
    let started = Instant::now();
    while [voice, music_voice]
        .into_iter()
        .any(|voice| audio.voice_state(voice).unwrap().position_seconds <= 0.0)
    {
        assert!(started.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        audio.shutdown(Duration::from_millis(20)),
        ShutdownStatus::Pending
    );
    entered.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(matches!(audio.play(s, looping()), Err(AudioError::Closing)));
    // Exercise the implicit Drop fallback with a still-running owner.
    drop(audio);
    assert!(sample.upgrade().is_some());
    assert!(music_sample.upgrade().is_some());
    assert!(matches!(
        AudioSystem::open(),
        Err(AudioError::NativeSessionBusy)
    ));
    release.send(()).unwrap();

    let started = Instant::now();
    loop {
        if AudioSystem::poll_abandoned_native_shutdown().is_some_and(ShutdownStatus::confirmed) {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(sample.upgrade().is_none());
    assert!(music_sample.upgrade().is_none());
    let mut next = AudioSystem::open().unwrap();
    assert_eq!(
        next.shutdown(Duration::from_secs(2)),
        ShutdownStatus::Complete
    );
    println!(
        "native Drop held both groups' samples through a stalled shutdown; reaped them and reopened only after confirmation"
    );

    let (entered_tx, entered) = mpsc::sync_channel(1);
    let (release, release_rx) = mpsc::sync_channel(1);
    let mut settings = manager_settings();
    settings.capacities.sub_track_capacity = 1;
    settings.main_track_builder = settings
        .main_track_builder
        .with_built_effect(Box::new(Gate(entered_tx, release_rx)));
    assert!(matches!(
        AudioSystem::open_native_with(settings),
        Err(AudioError::Backend(_))
    ));
    entered.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(matches!(
        AudioSystem::open(),
        Err(AudioError::NativeSessionBusy)
    ));
    release.send(()).unwrap();
    let started = Instant::now();
    let mut next = loop {
        match AudioSystem::open() {
            Ok(next) => break next,
            Err(AudioError::NativeSessionBusy) => {
                assert!(started.elapsed() < Duration::from_secs(2));
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(error) => panic!("native replacement: {error}"),
        }
    };
    assert_eq!(
        next.shutdown(Duration::from_secs(2)),
        ShutdownStatus::Complete
    );
    println!("partial track initialization held the native permit until confirmed worker exit");
}

#[test]
fn silent_audio_loads_sfx_and_wav_bytes_and_plays_without_hardware() {
    use crate::SfxSpec;

    let mut audio = AudioSystem::new_silent().unwrap();
    assert_eq!(audio.status(), AudioStatus::Silent);

    let laser = audio.load_sfx(&SfxSpec::laser()).unwrap();
    let info = audio.sound_info(laser).unwrap();
    assert_eq!(info.class, SoundClass::Effect);
    assert_eq!(info.sample_rate, 44_100);
    assert!(info.frames > 0);

    let wav = SfxSpec::pickup().encode_wav(22_050);
    let pickup = audio.load_wav_bytes(&wav, SoundClass::Effect).unwrap();
    assert_eq!(audio.sound_info(pickup).unwrap().sample_rate, 22_050);
    assert!(
        audio
            .load_wav_bytes(b"not a wav", SoundClass::Effect)
            .is_err()
    );

    // Voice controls validate and succeed cleanly on silent output.
    let v = audio.play(laser, PlayOptions::default()).unwrap();
    audio.set_gain(v, 0.5).unwrap();
    audio.set_pan(v, -0.25).unwrap();
    audio.set_rate(v, 1.25).unwrap();
    assert!(audio.set_gain(v, 2.0).is_err());
    audio.set_paused(v, true).unwrap();
    assert!(audio.voice_state(v).unwrap().pause_requested);
    audio.stop(v).unwrap();
    assert!(matches!(audio.voice_state(v), Err(AudioError::StaleHandle)));

    // Firing many one-shot SFX in a headless loop never hits spurious voice exhaustion.
    for _ in 0..64 {
        audio.play(pickup, PlayOptions::default()).unwrap();
    }
    let report = audio.poll();
    assert!(report.reclaimed_voices > 0);
    assert_eq!(audio.occupied_voices(SoundClass::Effect), 0);

    // Looping silent voice stays alive across poll until stopped.
    let music_voice = audio.play(laser, looping()).unwrap();
    audio.poll();
    assert_eq!(audio.occupied_voices(SoundClass::Effect), 1);
    audio.stop(music_voice).unwrap();
    audio.poll();
    assert_eq!(audio.occupied_voices(SoundClass::Effect), 0);
    assert_eq!(audio.shutdown(Duration::ZERO), ShutdownStatus::Complete);
}
