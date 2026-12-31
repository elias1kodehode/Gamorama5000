use super::*;

fn capture(audio: &mut AudioSystem) -> &mut Capture {
    let Output::Headless(mixer) = &mut audio.output else {
        panic!("expected capture mixer");
    };
    mixer.manager.backend_mut()
}

fn control(audio: &mut AudioSystem) -> &mut ControlledNative {
    capture(audio).native.as_mut().unwrap()
}

fn snapshot(state: NativeAudioState, renderer_released: Option<bool>) -> NativeAudioHealth {
    NativeAudioHealth {
        state,
        renderer_released,
        teardown: None,
    }
}

fn controlled_native() -> AudioSystem {
    let mut audio = headless();
    capture(&mut audio).native = Some(ControlledNative {
        health: snapshot(NativeAudioState::Running, Some(false)),
        shutdown: ShutdownStatus::Pending,
        shutdown_calls: 0,
        errors: Default::default(),
        dropped: None,
    });
    audio.poll();
    audio
}

fn sound(audio: &mut AudioSystem, class: SoundClass) -> SoundHandle {
    audio.insert_pcm(48_000, 1, &[0.03; 4800], class).unwrap()
}

#[test]
fn only_running_with_live_witness_allows_native_admission() {
    use NativeAudioState::*;
    for (state, released) in [
        (Starting, None),
        (Restarting, Some(false)),
        (Idle, Some(false)),
        (Stopping, Some(false)),
        (Stopped, Some(true)),
        (WorkerPanicked, Some(false)),
        (Unconfirmed, Some(true)),
        (Inactive, None),
        (Running, Some(true)),
        (Running, None),
    ] {
        let mut audio = controlled_native();
        let sound = sound(&mut audio, SoundClass::Effect);
        let cached_running = audio.native_health().unwrap();
        control(&mut audio).health = snapshot(state, released);
        assert!(cached_running.is_available());
        assert!(
            matches!(audio.play(sound, looping()), Err(AudioError::Unavailable)),
            "{state:?} {released:?}"
        );
        assert_eq!(audio.stats().occupied_voices, 0);
        assert!(!audio.native_health().unwrap().is_available());
        assert!(matches!(
            audio.play(
                sound,
                PlayOptions {
                    gain: f32::NAN,
                    ..looping()
                }
            ),
            Err(AudioError::InvalidPlayback(_))
        ));
        let mut other = AudioSystem::disabled().unwrap();
        let foreign = other
            .insert_pcm(48_000, 1, &[0.0], SoundClass::Effect)
            .unwrap();
        assert!(matches!(
            audio.play(foreign, looping()),
            Err(AudioError::ForeignHandle)
        ));
        let listener = Listener2d::new([0.0; 2], [1.0, 0.0]).unwrap();
        let silent = SoundSource2d::new([2.0, 0.0], 1.0, 1.0).unwrap();
        assert_eq!(
            audio
                .play_positional(sound, listener, silent, false)
                .unwrap(),
            None
        );
    }
    let mut audio = controlled_native();
    let sound = sound(&mut audio, SoundClass::Effect);
    let voice = audio.play(sound, looping()).unwrap();
    render(&mut audio, 2048);
    assert!(audio.voice_state(voice).unwrap().position_seconds > 0.0);
}

#[test]
fn temporary_unavailability_keeps_both_groups_and_never_replays_rejections() {
    let mut audio = controlled_native();
    let effect = sound(&mut audio, SoundClass::Effect);
    let music = sound(&mut audio, SoundClass::Music);
    let effect_voice = audio.play(effect, looping()).unwrap();
    let music_voice = audio.play(music, looping()).unwrap();
    render(&mut audio, 1024);
    audio.set_group_gain(MixGroup::Music, 0.4).unwrap();
    audio.set_group_muted(MixGroup::Effects, true).unwrap();
    audio.unload(effect).unwrap();
    let before = audio.stats();
    for state in [NativeAudioState::Restarting, NativeAudioState::Idle] {
        control(&mut audio).health = snapshot(state, Some(false));
        assert_eq!(audio.poll().reclaimed_voices, 0);
        assert_eq!(control(&mut audio).shutdown_calls, 0);
        assert_eq!(audio.stats(), before);
        assert!(audio.voice_state(effect_voice).is_ok() && audio.voice_state(music_voice).is_ok());
        assert_eq!(audio.mix_settings(MixGroup::Music).gain, 0.4);
        assert!(audio.mix_settings(MixGroup::Effects).muted);
        assert!(matches!(
            audio.play(music, looping()),
            Err(AudioError::Unavailable)
        ));
    }
    control(&mut audio).health = snapshot(NativeAudioState::Running, Some(false));
    render(&mut audio, 1024);
    assert_eq!(audio.poll().reclaimed_voices, 0);
    assert_eq!(audio.stats(), before);
    assert!(audio.play(music, looping()).is_ok());
    assert_eq!(audio.occupied_voices(SoundClass::Music), 2);
}

#[test]
fn confirmed_panic_releases_backend_before_retired_samples_and_keeps_live_catalog() {
    let mut audio = controlled_native();
    let effect = sound(&mut audio, SoundClass::Effect);
    let music = sound(&mut audio, SoundClass::Music);
    let effect_sample = Arc::downgrade(&audio.live_sound(effect).unwrap().samples.frames);
    let music_sample = Arc::downgrade(&audio.live_sound(music).unwrap().samples.frames);
    let effect_voice = audio.play(effect, looping()).unwrap();
    let music_voice = audio.play(music, looping()).unwrap();
    // Leave some of the existing queue endpoints owning this voice as well.
    audio.unload(effect).unwrap();
    audio.set_group_gain(MixGroup::Music, 0.3).unwrap();
    let before = audio.stats();
    control(&mut audio).health = snapshot(NativeAudioState::WorkerPanicked, Some(false));
    control(&mut audio)
        .errors
        .push_back("last backend diagnostic".into());
    control(&mut audio).dropped = Some(4);
    let report = audio.poll();
    assert_eq!(report.reclaimed_voices, 0);
    assert_eq!(report.stream_errors, 1);
    assert_eq!(
        audio.native_health().unwrap().teardown,
        Some(ShutdownStatus::Pending)
    );
    assert_eq!(audio.stats(), before);
    assert!(effect_sample.upgrade().is_some());
    assert!(music_sample.upgrade().is_some());
    assert!(matches!(
        audio.play(music, looping()),
        Err(AudioError::Unavailable)
    ));

    drop(capture(&mut audio).renderer.take());
    control(&mut audio).health = snapshot(NativeAudioState::WorkerPanicked, Some(true));
    control(&mut audio).shutdown = ShutdownStatus::WorkerPanicked;
    let report = audio.poll();
    assert_eq!((report.reclaimed_voices, report.reclaimed_sounds), (2, 1));
    assert_eq!(
        audio.native_health().unwrap().teardown,
        Some(ShutdownStatus::WorkerPanicked)
    );
    assert_eq!(audio.status(), AudioStatus::Native);
    assert!(effect_sample.upgrade().is_none());
    assert_eq!(music_sample.strong_count(), 1);
    assert!(matches!(
        audio.voice_state(effect_voice),
        Err(AudioError::StaleHandle)
    ));
    assert!(matches!(
        audio.voice_state(music_voice),
        Err(AudioError::StaleHandle)
    ));
    assert_eq!(
        audio.last_native_stream_error(),
        Some("last backend diagnostic")
    );
    assert_eq!(audio.poll().dropped_stream_errors, Some(4));
    assert_eq!(audio.mix_settings(MixGroup::Music).gain, 0.3);
    assert_eq!(audio.sound_info(music).unwrap().class, SoundClass::Music);
    audio.set_group_gain(MixGroup::Music, 0.6).unwrap();
    let replacement = sound(&mut audio, SoundClass::Effect);
    assert_ne!(replacement, effect);
    audio.unload(replacement).unwrap();
    assert_eq!(audio.stats().live_sounds, 1);
    assert_eq!(audio.stats().retired_sounds, 0);
    assert_eq!(
        audio.shutdown(Duration::ZERO),
        ShutdownStatus::WorkerPanicked
    );
    assert_eq!(
        audio.shutdown(Duration::ZERO),
        ShutdownStatus::WorkerPanicked
    );
    assert_eq!(audio.status(), AudioStatus::Closed);
    assert_eq!(audio.stats(), AudioStats::default());
    assert!(music_sample.upgrade().is_none());
}

#[test]
fn unconfirmed_completion_with_expired_witness_keeps_retired_and_occupied_charges() {
    let mut audio = controlled_native();
    let sound = sound(&mut audio, SoundClass::Effect);
    let _voice = audio.play(sound, looping()).unwrap();
    render(&mut audio, 4096);
    audio.unload(sound).unwrap();
    let owned = audio.stats();
    drop(capture(&mut audio).renderer.take());
    control(&mut audio).health = snapshot(NativeAudioState::Unconfirmed, Some(true));
    control(&mut audio).shutdown = ShutdownStatus::Unconfirmed;
    for _ in 0..4 {
        let report = audio.poll();
        assert_eq!((report.reclaimed_voices, report.reclaimed_sounds), (0, 0));
        assert_eq!(audio.stats().retired_sounds, 1);
        assert_eq!(audio.stats().retained_bytes, owned.retained_bytes);
        assert_eq!(audio.stats().occupied_voices, 1);
        assert_eq!(
            audio.native_health().unwrap().teardown,
            Some(ShutdownStatus::Unconfirmed)
        );
    }
    assert_eq!(audio.shutdown(Duration::ZERO), ShutdownStatus::Unconfirmed);
    assert_eq!(audio.status(), AudioStatus::Closing);
    assert_eq!(audio.stats().occupied_voices, 1);
    assert_eq!(audio.stats().retained_bytes, owned.retained_bytes);
}

#[test]
fn native_diagnostics_are_bounded_and_do_not_change_availability() {
    let mut audio = controlled_native();
    let tone = sound(&mut audio, SoundClass::Effect);
    control(&mut audio).errors = (0..34)
        .map(|index| format!("device invalidated {index}"))
        .collect();
    control(&mut audio).dropped = Some(2);
    assert!(audio.play(tone, looping()).is_ok());
    for (count, last) in [
        (16, "device invalidated 15"),
        (16, "device invalidated 31"),
        (2, "device invalidated 33"),
    ] {
        let report = audio.poll();
        assert_eq!(report.stream_errors, count);
        assert_eq!(report.last_stream_error.as_deref(), Some(last));
        assert_eq!(report.dropped_stream_errors, Some(2));
        assert!(audio.native_health().unwrap().is_available());
        assert_eq!(control(&mut audio).shutdown_calls, 0);
    }
    assert!(audio.poll().last_stream_error.is_none());
    assert_eq!(
        audio.last_native_stream_error(),
        Some("device invalidated 33")
    );
}

#[cfg(target_os = "windows")]
#[test]
#[ignore = "requires the default Windows endpoint; uses a controlled destructor panic"]
fn native_terminal_health_preserves_live_catalog_after_gated_panic() {
    use std::sync::mpsc;
    use std::time::Instant;

    struct Gate(mpsc::SyncSender<()>, mpsc::Receiver<()>);
    impl kira::effect::Effect for Gate {
        fn process(&mut self, _: &mut [Frame], _: f64, _: &kira::info::Info) {}
    }
    impl Drop for Gate {
        fn drop(&mut self) {
            let _ = self.0.try_send(());
            if self.1.recv_timeout(Duration::from_secs(5)).is_ok() {
                panic!("intentional gated worker panic in production health test");
            }
        }
    }

    let (entered_tx, entered) = mpsc::sync_channel(1);
    let (release, release_rx) = mpsc::sync_channel(1);
    let mut config = manager_settings();
    config.main_track_builder = config
        .main_track_builder
        .with_built_effect(Box::new(Gate(entered_tx, release_rx)));
    let mut audio = AudioSystem::open_native_with(config).unwrap();
    let effect = sound(&mut audio, SoundClass::Effect);
    let music = sound(&mut audio, SoundClass::Music);
    let effect_sample = Arc::downgrade(&audio.live_sound(effect).unwrap().samples.frames);
    let track = audio.play(effect, looping()).unwrap();
    let song = audio.play(music, looping()).unwrap();
    let started = Instant::now();
    let mut polls = 0;
    loop {
        audio.poll();
        assert!(audio.native_health().unwrap().is_available());
        polls += 1;
        if [track, song]
            .into_iter()
            .all(|voice| audio.voice_state(voice).unwrap().position_seconds > 0.02)
        {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(2));
    }
    audio.set_group_gain(MixGroup::Music, 0.4).unwrap();
    audio.unload(effect).unwrap();
    let Output::Native(session) = &mut audio.output else {
        unreachable!()
    };
    // Induce worker termination at the real backend boundary without closing
    // the AudioSystem. The gated panic is not a device-loss simulation.
    assert_eq!(session.shutdown(Duration::ZERO), ShutdownStatus::Pending);
    entered.recv_timeout(Duration::from_secs(2)).unwrap();
    let pending = audio.stats();
    for _ in 0..32 {
        audio.poll();
        assert_eq!(
            audio.native_health().unwrap().state,
            NativeAudioState::Stopping
        );
        assert_eq!(
            audio.native_health().unwrap().renderer_released,
            Some(false)
        );
        assert_eq!(audio.stats().retained_bytes, pending.retained_bytes);
        assert_eq!(audio.stats().occupied_voices, 2);
    }
    assert!(matches!(
        audio.play(music, looping()),
        Err(AudioError::Unavailable)
    ));
    assert!(matches!(
        AudioSystem::open(),
        Err(AudioError::NativeSessionBusy)
    ));
    release.send(()).unwrap();
    let started = Instant::now();
    loop {
        let report = audio.poll();
        if audio.native_health().unwrap().teardown == Some(ShutdownStatus::WorkerPanicked) {
            assert_eq!((report.reclaimed_voices, report.reclaimed_sounds), (2, 1));
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(audio.native_health().unwrap().renderer_released, Some(true));
    assert!(effect_sample.upgrade().is_none());
    assert_eq!(audio.stats().live_sounds, 1);
    assert_eq!(audio.stats().occupied_voices, 0);
    assert_eq!(audio.sound_info(music).unwrap().payload_bytes, 38_400);
    assert_eq!(audio.mix_settings(MixGroup::Music).gain, 0.4);
    assert!(matches!(
        audio.voice_state(song),
        Err(AudioError::StaleHandle)
    ));
    assert!(matches!(
        audio.play(music, looping()),
        Err(AudioError::Unavailable)
    ));
    // Another owner can acquire the permit now. The faulted system still has
    // its live assets, but cannot access or replace this new session.
    let mut next = AudioSystem::open().unwrap();
    assert!(next.native_health().unwrap().is_available());
    assert_eq!(
        audio.shutdown(Duration::ZERO),
        ShutdownStatus::WorkerPanicked
    );
    assert_eq!(audio.stats(), AudioStats::default());
    assert_eq!(
        next.shutdown(Duration::from_secs(2)),
        ShutdownStatus::Complete
    );
    println!(
        "native health | {polls} running polls with both voices | 32 stopping polls | WorkerPanicked confirmed | live music retained 38400 bytes | reopened after release"
    );
}

#[test]
fn closing_audio_rejects_sound_info_and_preserves_poll_diagnostics_and_reclamation() {
    let mut audio = controlled_native();
    let effect = sound(&mut audio, SoundClass::Effect);
    let music = sound(&mut audio, SoundClass::Music);
    let _voice = audio.play(effect, looping()).unwrap();
    control(&mut audio)
        .errors
        .push_back("pre-close diagnostic".into());
    control(&mut audio).dropped = Some(7);
    let open_report = audio.poll();
    assert_eq!(open_report.stream_errors, 1);
    assert_eq!(open_report.dropped_stream_errors, Some(7));

    // Begin shutdown while teardown is still pending -> AudioStatus::Closing.
    assert_eq!(audio.shutdown(Duration::ZERO), ShutdownStatus::Pending);
    assert_eq!(audio.status(), AudioStatus::Closing);

    // sound_info must reject calls while Closing.
    assert!(matches!(audio.sound_info(effect), Err(AudioError::Closing)));
    assert!(matches!(audio.sound_info(music), Err(AudioError::Closing)));

    // Polling while still Closing preserves dropped_stream_errors and drains new errors.
    control(&mut audio)
        .errors
        .push_back("closing diagnostic".into());
    control(&mut audio).dropped = Some(9);
    let pending_report = audio.poll();
    assert_eq!(audio.status(), AudioStatus::Closing);
    assert_eq!(pending_report.stream_errors, 1);
    assert_eq!(
        pending_report.last_stream_error.as_deref(),
        Some("closing diagnostic")
    );
    assert_eq!(pending_report.dropped_stream_errors, Some(9));
    assert_eq!(
        (
            pending_report.reclaimed_voices,
            pending_report.reclaimed_sounds
        ),
        (0, 0)
    );

    // Confirm teardown on the next poll: reclamation counts and dropped errors are preserved.
    drop(capture(&mut audio).renderer.take());
    control(&mut audio).health = snapshot(NativeAudioState::Stopped, Some(true));
    control(&mut audio).shutdown = ShutdownStatus::Complete;
    let final_report = audio.poll();
    assert_eq!(audio.status(), AudioStatus::Closed);
    assert_eq!(
        (final_report.reclaimed_voices, final_report.reclaimed_sounds),
        (1, 2)
    );
    assert_eq!(final_report.dropped_stream_errors, Some(9));
    assert_eq!(audio.stats(), AudioStats::default());
    assert!(matches!(audio.sound_info(effect), Err(AudioError::Closing)));

    // Subsequent polls after Closed keep dropped_stream_errors and report no new reclamations.
    let post_close = audio.poll();
    assert_eq!(post_close.dropped_stream_errors, Some(9));
    assert_eq!(
        (post_close.reclaimed_voices, post_close.reclaimed_sounds),
        (0, 0)
    );
}
