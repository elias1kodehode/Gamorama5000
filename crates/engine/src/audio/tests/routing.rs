use super::*;

fn register(audio: &mut AudioSystem, class: SoundClass, stereo: [f32; 2]) -> SoundHandle {
    audio
        .insert_pcm(48_000, 2, &stereo.repeat(512), class)
        .unwrap()
}

fn expect_stereo(audio: &mut AudioSystem, left: f32, right: f32) {
    let output = render(audio, 2048);
    near(output[4000], left);
    near(output[4001], right);
}

#[test]
fn mixer_routes_and_multiplies_separately_and_mutes_with_remembered_gain() {
    let mut audio = headless();
    let Output::Headless(mixer) = &mut audio.output else {
        unreachable!()
    };
    assert_eq!(mixer.manager.main_track().sound_capacity(), 0);
    assert_eq!(
        mixer
            .tracks
            .each_ref()
            .map(|track| track.as_ref().unwrap().sound_capacity()),
        [30, 2]
    );
    let effect = register(&mut audio, SoundClass::Effect, [0.25, 0.0]);
    let music = register(&mut audio, SoundClass::Music, [0.0, 0.5]);
    audio.play(effect, looping()).unwrap();
    audio.play(music, looping()).unwrap();
    expect_stereo(&mut audio, 0.25, 0.5);

    audio.set_master_gain(0.5).unwrap();
    audio.set_group_gain(MixGroup::Effects, 0.5).unwrap();
    audio.set_group_gain(MixGroup::Music, 0.25).unwrap();
    expect_stereo(&mut audio, 0.0625, 0.0625);

    audio.set_group_muted(MixGroup::Effects, true).unwrap();
    audio.set_group_gain(MixGroup::Effects, 0.25).unwrap();
    assert_eq!(
        audio.mix_settings(MixGroup::Effects),
        MixSettings {
            gain: 0.25,
            muted: true
        }
    );
    expect_stereo(&mut audio, 0.0, 0.0625);
    audio.set_group_muted(MixGroup::Effects, false).unwrap();
    audio.set_group_muted(MixGroup::Music, true).unwrap();
    audio.set_group_gain(MixGroup::Music, 0.5).unwrap();
    expect_stereo(&mut audio, 0.03125, 0.0);
    audio.set_group_muted(MixGroup::Music, false).unwrap();

    audio.set_group_muted(MixGroup::Master, true).unwrap();
    audio.set_master_gain(0.25).unwrap();
    expect_stereo(&mut audio, 0.0, 0.0);
    audio.set_group_muted(MixGroup::Master, false).unwrap();
    expect_stereo(&mut audio, 0.015625, 0.0625);
    for gain in [f32::NAN, f32::INFINITY, -0.1, 1.1] {
        assert!(matches!(
            audio.set_group_gain(MixGroup::Music, gain),
            Err(AudioError::InvalidPlayback(_))
        ));
    }
    assert_eq!(audio.mix_settings(MixGroup::Music).gain, 0.5);
}

#[test]
fn disabled_audio_keeps_settings_without_admitting_voices() {
    let mut audio = AudioSystem::disabled().unwrap();
    for group in [MixGroup::Master, MixGroup::Effects, MixGroup::Music] {
        assert_eq!(audio.mix_settings(group), MixSettings::default());
        audio.set_group_muted(group, true).unwrap();
        audio.set_group_gain(group, 0.125).unwrap();
        assert_eq!(
            audio.mix_settings(group),
            MixSettings {
                gain: 0.125,
                muted: true
            }
        );
    }
    let music = register(&mut audio, SoundClass::Music, [0.05; 2]);
    assert!(matches!(
        audio.play(music, looping()),
        Err(AudioError::Unavailable)
    ));
    assert_eq!(audio.stats().occupied_voices, 0);
    audio.shutdown(Duration::ZERO);
    assert!(matches!(
        audio.set_master_gain(0.5),
        Err(AudioError::Closing)
    ));
}

#[test]
fn stereo_levels_use_world_displacement_and_normalized_orientation() {
    let listener = Listener2d::new([10.0, -6.0], [3.0, 0.0]).unwrap();
    let levels = |position| {
        listener
            .levels(SoundSource2d::new(position, 8.0, 0.8).unwrap())
            .unwrap()
    };
    assert_eq!(
        levels([10.0, -6.0]),
        SpatialLevels {
            gain: 0.8,
            pan: 0.0
        }
    );
    assert_eq!(
        levels([14.0, -6.0]),
        SpatialLevels {
            gain: 0.4,
            pan: 0.5
        }
    );
    assert_eq!(
        levels([6.0, -6.0]),
        SpatialLevels {
            gain: 0.4,
            pan: -0.5
        }
    );
    assert_eq!(
        levels([18.0, -6.0]),
        SpatialLevels {
            gain: 0.0,
            pan: 1.0
        }
    );
    assert_eq!(
        levels([30.0, -6.0]),
        SpatialLevels {
            gain: 0.0,
            pan: 1.0
        }
    );
    let rotated = Listener2d::new([10.0, -6.0], [0.0, 10.0]).unwrap();
    assert_eq!(
        rotated
            .levels(SoundSource2d::new([14.0, -6.0], 8.0, 0.8).unwrap())
            .unwrap(),
        SpatialLevels {
            gain: 0.4,
            pan: 0.0
        }
    );
    let translated = Listener2d::new([110.0, 30.0], [f64::MAX, 0.0]).unwrap();
    assert_eq!(
        translated
            .levels(SoundSource2d::new([114.0, 30.0], 8.0, 0.8).unwrap())
            .unwrap(),
        levels([14.0, -6.0])
    );
    let tiny = Listener2d::new([10.0, -6.0], [f64::from_bits(1), 0.0]).unwrap();
    assert_eq!(
        tiny.levels(SoundSource2d::new([14.0, -6.0], 8.0, 0.8).unwrap())
            .unwrap(),
        levels([14.0, -6.0])
    );
}

#[test]
fn spatial_inputs_reject_invalid_domains_and_overflowing_displacements() {
    assert!(Listener2d::new([0.0, f64::NAN], [1.0, 0.0]).is_err());
    for axis in [[0.0, -0.0], [f64::INFINITY, 0.0], [0.0, f64::NAN]] {
        assert!(Listener2d::new([0.0; 2], axis).is_err());
    }
    for range in [0.0, -2.0, f64::NAN, f64::INFINITY] {
        assert!(SoundSource2d::new([0.0; 2], range, 0.5).is_err());
    }
    assert!(SoundSource2d::new([f64::NEG_INFINITY, 0.0], 1.0, 0.5).is_err());
    assert!(SoundSource2d::new([0.0; 2], 1.0, 2.0).is_err());
    let listener = Listener2d::new([-f64::MAX, 0.0], [1.0, 0.0]).unwrap();
    let opposed = SoundSource2d::new([f64::MAX, 0.0], 1.0, 0.5).unwrap();
    assert!(listener.levels(opposed).is_err());
}

#[test]
fn positional_loop_keeps_its_voice_and_recovers_gain_and_channel_levels() {
    let mut audio = headless();
    let sound = register(&mut audio, SoundClass::Effect, [0.2, 0.2]);
    let listener = Listener2d::new([0.0; 2], [1.0, 0.0]).unwrap();
    let source = |x| SoundSource2d::new([x, 0.0], 8.0, 0.5).unwrap();
    assert_eq!(
        audio
            .play_positional(sound, listener, source(8.0), false)
            .unwrap(),
        None
    );
    assert_eq!(
        audio
            .play_positional(sound, listener, source(9.0), false)
            .unwrap(),
        None
    );
    assert_eq!(audio.stats().occupied_voices, 0);
    let voice = audio
        .play_positional(sound, listener, source(4.0), true)
        .unwrap()
        .unwrap();
    for _ in 0..3 {
        audio.update_position(voice, listener, source(4.0)).unwrap();
        expect_stereo(&mut audio, 0.05 * 0.5_f32.sqrt(), 0.05 * 1.5_f32.sqrt());
    }
    audio
        .update_position(voice, listener, source(10.0))
        .unwrap();
    expect_stereo(&mut audio, 0.0, 0.0);
    assert_eq!(audio.stats().occupied_voices, 1);
    assert!(!audio.voice_state(voice).unwrap().paused);
    audio
        .update_position(voice, listener, source(-4.0))
        .unwrap();
    expect_stereo(&mut audio, 0.05 * 1.5_f32.sqrt(), 0.05 * 0.5_f32.sqrt());
    audio.unload(sound).unwrap();
    assert!(matches!(
        audio.play_positional(sound, listener, source(10.0), false),
        Err(AudioError::StaleHandle)
    ));
}

#[test]
fn child_track_collection_preserves_paused_voices_and_releases_both_groups() {
    let mut audio = headless();
    let effect = register(&mut audio, SoundClass::Effect, [0.025; 2]);
    let music = register(&mut audio, SoundClass::Music, [0.05; 2]);
    let effect_samples = Arc::downgrade(&audio.live_sound(effect).unwrap().samples.frames);
    let music_samples = Arc::downgrade(&audio.live_sound(music).unwrap().samples.frames);
    audio.play(effect, PlayOptions::default()).unwrap();
    let effect_loop = audio.play(effect, looping()).unwrap();
    let music_loop = audio.play(music, looping()).unwrap();
    let music_stopping = audio.play(music, looping()).unwrap();
    assert_eq!(
        (effect_samples.strong_count(), music_samples.strong_count()),
        (3, 3)
    );
    audio.set_paused(music_loop, true).unwrap();
    audio.stop(music_stopping).unwrap();
    assert_eq!(audio.stats().occupied_voices, 4);
    assert!(matches!(
        audio.play(music, looping()),
        Err(AudioError::Capacity(_))
    ));
    audio.unload(effect).unwrap();
    audio.unload(music).unwrap();
    render(&mut audio, 4096);
    assert_eq!(audio.poll().reclaimed_voices, 2);
    assert!(audio.voice_state(music_loop).unwrap().paused);
    assert_eq!(
        (effect_samples.strong_count(), music_samples.strong_count()),
        (2, 2)
    );
    assert_eq!(audio.stats().retained_bytes, 8192);
    // Confirmed shutdown releases both groups, including paused music.
    assert!(audio.voice_state(effect_loop).is_ok());
    assert_eq!(audio.shutdown(Duration::ZERO), ShutdownStatus::Complete);
    assert_eq!(
        (effect_samples.strong_count(), music_samples.strong_count()),
        (0, 0)
    );
    assert_eq!(audio.stats(), AudioStats::default());
}

#[test]
#[ignore = "bounded release-only routing and spatial timing fixture"]
fn routing_baseline() {
    use std::hint::black_box;
    use std::time::Instant;

    let mut audio = headless();
    let effect = register(&mut audio, SoundClass::Effect, [0.005; 2]);
    let music = register(&mut audio, SoundClass::Music, [0.005; 2]);
    let listener = Listener2d::new([0.0; 2], [1.0, 0.0]).unwrap();
    let sources = [2.0, 4.0].map(|x| SoundSource2d::new([x, 0.0], 8.0, 0.5).unwrap());
    let voices = [effect; 8]
        .into_iter()
        .chain([music; 2])
        .map(|sound| audio.play(sound, looping()).unwrap())
        .collect::<Vec<_>>();
    black_box(render(&mut audio, 4800));
    for count in [10_000; 3] {
        let started = Instant::now();
        for i in 0..count {
            black_box(
                black_box(listener)
                    .levels(black_box(sources[i % 2]))
                    .unwrap(),
            );
        }
        let math = started.elapsed();
        let started = Instant::now();
        for i in 0..count {
            audio
                .update_position(voices[i % 10], listener, sources[(i / 10) % 2])
                .unwrap();
        }
        let positions = started.elapsed();
        let started = Instant::now();
        for i in 0..count {
            let group = [MixGroup::Master, MixGroup::Effects, MixGroup::Music][i % 3];
            audio.set_group_gain(group, [0.5, 1.0][i % 2]).unwrap();
        }
        let gains = started.elapsed();
        let started = Instant::now();
        for _ in 0..count {
            black_box(audio.poll());
        }
        let maintenance = started.elapsed();
        let started = Instant::now();
        black_box(render(&mut audio, 48_000));
        let mix = started.elapsed();
        println!(
            "routing,{count},{},{},{},{},{}",
            math.as_nanos(),
            positions.as_nanos(),
            gains.as_nanos(),
            maintenance.as_nanos(),
            mix.as_nanos()
        );
    }
}

#[test]
fn channel_probes_distinguish_interleaved_content_from_hard_pan() {
    let mut audio = headless();
    for (source, pan, left, right) in [
        ([0.07, 0.0], 0.0, 0.07, 0.0),
        ([0.07, 0.07], 0.0, 0.07, 0.07),
        ([0.0, 0.07], 0.0, 0.0, 0.07),
        ([0.07, 0.07], -1.0, 0.07 * std::f32::consts::SQRT_2, 0.0),
        ([0.07, 0.07], 1.0, 0.0, 0.07 * std::f32::consts::SQRT_2),
    ] {
        let sound = if source == [0.07, 0.07] {
            audio
                .insert_pcm(48_000, 1, &[0.07; 512], SoundClass::Effect)
                .unwrap()
        } else {
            register(&mut audio, SoundClass::Effect, source)
        };
        let voice = audio.play(sound, PlayOptions { pan, ..looping() }).unwrap();
        expect_stereo(&mut audio, left, right);
        audio.stop(voice).unwrap();
        render(&mut audio, 4096);
        assert_eq!(audio.poll().reclaimed_voices, 1);
    }
}

#[test]
fn occupied_class_counts_include_stopped_retired_and_muted_transport_advances() {
    let mut audio = headless();
    let effect = register(&mut audio, SoundClass::Effect, [0.07; 2]);
    let music = audio
        .insert_pcm(48_000, 1, &[0.04; 12_000], SoundClass::Music)
        .unwrap();
    let bytes = audio.stats().retained_bytes;
    let voices: Vec<_> = (0..30)
        .map(|_| audio.play(effect, looping()).unwrap())
        .collect();
    let song = audio.play(music, looping()).unwrap();
    let _second = audio.play(music, looping()).unwrap();
    assert!(matches!(
        audio.play(effect, looping()),
        Err(AudioError::Capacity(_))
    ));
    assert!(matches!(
        audio.play(music, looping()),
        Err(AudioError::Capacity(_))
    ));
    assert_eq!(audio.stats().retained_bytes, bytes);
    assert_eq!(audio.occupied_voices(SoundClass::Effect), 30);
    assert_eq!(audio.occupied_voices(SoundClass::Music), 2);
    audio.set_group_muted(MixGroup::Music, true).unwrap();
    let before = audio.voice_state(song).unwrap().position_seconds;
    render(&mut audio, 2048);
    assert!(audio.voice_state(song).unwrap().position_seconds > before);
    audio.unload(effect).unwrap();
    assert_eq!(audio.stats().retired_sounds, 1);
    assert_eq!(audio.stats().retained_bytes, bytes);
    for voice in voices {
        audio.stop(voice).unwrap();
    }
    assert_eq!(audio.occupied_voices(SoundClass::Effect), 30);
    assert_eq!(audio.stats().controllable_voices, 2);
    render(&mut audio, 4096);
    assert_eq!(audio.poll().reclaimed_voices, 30);
    assert_eq!(audio.occupied_voices(SoundClass::Effect), 0);
    assert_eq!(audio.stats().occupied_voices, 2);
    assert_eq!(audio.stats().retained_bytes, 96_000);
}
