use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use kira::backend::Backend;
use kira::backend::cpal::{
    CpalBackend, CpalBackendSettings, ShutdownStatus, StreamHealth, StreamHealthState, cpal,
};
use kira::effect::Effect;
use kira::info::Info;
use kira::sound::static_sound::{StaticSoundData, StaticSoundSettings};
use kira::track::{MainTrackBuilder, TrackBuilder};
use kira::{AudioManager, AudioManagerSettings, Capacities, Frame, Tween};

type Native = AudioManager<CpalBackend>;
const WAIT: Duration = Duration::from_secs(3);
const RATE: u32 = 48_000;

fn wait_until<T>(mut observe: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(value) = observe() {
            return value;
        }
        assert!(Instant::now() < deadline, "native observation timed out");
        thread::sleep(Duration::from_millis(2));
    }
}

fn settings(main: MainTrackBuilder) -> AudioManagerSettings<CpalBackend> {
    AudioManagerSettings {
        main_track_builder: main.sound_capacity(0),
        capacities: Capacities {
            sub_track_capacity: 2,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn samples() -> Arc<[Frame]> {
    (0..RATE)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let window = (t.min(1.0 - t) * 100.0).min(1.0);
            Frame::from_mono(0.004 * window * (std::f32::consts::TAU * 440.0 * t).sin())
        })
        .collect()
}

fn sound(frames: &Arc<[Frame]>) -> StaticSoundData {
    StaticSoundData {
        sample_rate: RATE,
        frames: frames.clone(),
        settings: StaticSoundSettings::default(),
        slice: None,
    }
    .loop_region(..)
}

fn expect(audio: &mut Native, state: StreamHealthState, released: bool) {
    assert_eq!(
        audio.backend_mut().health(),
        StreamHealth {
            state,
            renderer_released: Some(released)
        }
    );
}

fn running_and_shutdown_first() {
    let frames = samples();
    let mut audio = Native::new(settings(MainTrackBuilder::new())).unwrap();
    let mut effects = audio
        .add_sub_track(TrackBuilder::new().sound_capacity(30))
        .unwrap();
    let mut music = audio
        .add_sub_track(TrackBuilder::new().sound_capacity(2))
        .unwrap();
    let mut effect = effects.play(sound(&frames)).unwrap();
    let song = music.play(sound(&frames)).unwrap();
    let mut observations = 0;
    let positions = wait_until(|| {
        expect(&mut audio, StreamHealthState::Running, false);
        observations += 1;
        let positions = (effect.position(), song.position());
        if positions.0 > 0.15 && positions.1 > 0.15 {
            Some(positions)
        } else {
            None
        }
    });
    assert!(observations > 1);
    assert_eq!(Arc::strong_count(&frames), 3);
    effect.stop(Tween::default());
    wait_until(|| (effects.collect_finished_sounds() == 1).then_some(()));
    expect(&mut audio, StreamHealthState::Running, false);
    assert_eq!(Arc::strong_count(&frames), 2);
    let effect = effects.play(sound(&frames)).unwrap();
    wait_until(|| (effect.position() > 0.0).then_some(()));
    let started = Instant::now();
    assert_eq!(audio.backend_mut().shutdown(WAIT), ShutdownStatus::Complete);
    let elapsed = started.elapsed();
    for _ in 0..4 {
        expect(&mut audio, StreamHealthState::Stopped, true);
        assert_eq!(
            audio.backend_mut().shutdown(Duration::ZERO),
            ShutdownStatus::Complete
        );
    }
    drop((effects, music, audio));
    assert_eq!(Arc::strong_count(&frames), 1);
    println!(
        "native running | observations={observations} positions={positions:?} | collected stopped effect | both tracks closed, shutdown_us={}",
        elapsed.as_micros()
    );
}

struct GatedEffect {
    entered: mpsc::SyncSender<()>,
    release: mpsc::Receiver<()>,
    panic_on_release: bool,
}

impl Effect for GatedEffect {
    fn process(&mut self, _: &mut [Frame], _: f64, _: &Info) {}
}

impl Drop for GatedEffect {
    fn drop(&mut self) {
        let _ = self.entered.send(());
        if self.release.recv_timeout(WAIT * 2).is_ok() && self.panic_on_release {
            panic!("intentional renderer destruction panic in the native health probe");
        }
    }
}

fn gated_health_first(panic_on_release: bool) {
    let frames = samples();
    let (entered, begin_destruction) = mpsc::sync_channel(1);
    let (release, continue_destruction) = mpsc::sync_channel(1);
    let gate = GatedEffect {
        entered,
        release: continue_destruction,
        panic_on_release,
    };
    let mut audio = Native::new(settings(
        MainTrackBuilder::new().with_built_effect(Box::new(gate)),
    ))
    .unwrap();
    let mut effects = audio
        .add_sub_track(TrackBuilder::new().sound_capacity(30))
        .unwrap();
    let mut music = audio
        .add_sub_track(TrackBuilder::new().sound_capacity(2))
        .unwrap();
    let effect = effects.play(sound(&frames)).unwrap();
    let song = music.play(sound(&frames)).unwrap();
    wait_until(|| (effect.position() > 0.0 && song.position() > 0.0).then_some(()));
    expect(&mut audio, StreamHealthState::Running, false);
    assert_eq!(
        audio.backend_mut().shutdown(Duration::ZERO),
        ShutdownStatus::Pending
    );
    begin_destruction.recv_timeout(WAIT).unwrap();

    let (send, receive) = mpsc::sync_channel(1);
    let before_release = thread::scope(|scope| {
        scope.spawn(|| {
            let start = Instant::now();
            for _ in 0..256 {
                expect(&mut audio, StreamHealthState::Stopping, false);
            }
            send.send(start.elapsed()).unwrap();
        });
        let elapsed = receive.recv_timeout(WAIT);
        release.send(()).unwrap();
        elapsed.expect("health observations must return while destruction is stalled")
    });
    let (state, shutdown) = if panic_on_release {
        (
            StreamHealthState::WorkerPanicked,
            ShutdownStatus::WorkerPanicked,
        )
    } else {
        (StreamHealthState::Stopped, ShutdownStatus::Complete)
    };
    wait_until(|| {
        let health = audio.backend_mut().health();
        (health.state == state && health.renderer_released == Some(true)).then_some(())
    });
    for _ in 0..4 {
        expect(&mut audio, state, true);
        assert_eq!(audio.backend_mut().shutdown(Duration::ZERO), shutdown);
    }
    drop((effects, music, audio));
    assert_eq!(Arc::strong_count(&frames), 1);
    println!(
        "native gated | 256 stopping observations before release, elapsed_us={} | health cached {state:?}, shutdown {shutdown:?}",
        before_release.as_micros()
    );
}

fn watch(seconds: u64) {
    let frames = samples();
    let mut audio = Native::new(settings(MainTrackBuilder::new())).unwrap();
    let mut track = audio
        .add_sub_track(TrackBuilder::new().sound_capacity(1))
        .unwrap();
    let voice = track.play(sound(&frames)).unwrap();
    let start = Instant::now();
    let mut prior = None;
    while start.elapsed() < Duration::from_secs(seconds) {
        let backend = audio.backend_mut();
        let snapshot = (backend.health(), backend.num_stream_errors_discarded());
        if prior != Some(snapshot) {
            println!(
                "watch +{:.3}s | {:?} dropped={:?} position={:.5}",
                start.elapsed().as_secs_f64(),
                snapshot.0,
                snapshot.1,
                voice.position()
            );
            prior = Some(snapshot);
        }
        for _ in 0..16 {
            let Some(error) = backend.pop_error() else {
                break;
            };
            println!("watch +{:.3}s | {error}", start.elapsed().as_secs_f64());
        }
        thread::sleep(Duration::from_millis(25));
    }
    let shutdown = audio.backend_mut().shutdown(WAIT);
    println!("watch shutdown {shutdown:?}");
    if !matches!(
        shutdown,
        ShutdownStatus::Complete | ShutdownStatus::WorkerPanicked
    ) {
        // End the probe with its bounded ownership still intact.
        std::process::exit(2);
    }
    drop((track, audio));
    assert_eq!(Arc::strong_count(&frames), 1);
}

fn main() {
    use cpal::traits::{DeviceTrait, HostTrait};

    let output = cpal::default_host()
        .default_output_device()
        .expect("default output endpoint");
    println!(
        "native endpoint configuration {:?}",
        output.default_output_config().unwrap()
    );
    let mut args = std::env::args().skip(1);
    if let Some(mode) = args.next() {
        let seconds = args.next().and_then(|value| value.parse::<u64>().ok());
        if mode != "watch"
            || !seconds.is_some_and(|value| (1..=60).contains(&value))
            || args.next().is_some()
        {
            eprintln!("Usage: kira-health [watch SECONDS (1..60)]");
            std::process::exit(1);
        }
        watch(seconds.unwrap());
        return;
    }
    let (mut prepared, _) = CpalBackend::setup(CpalBackendSettings::default(), 128).unwrap();
    assert_eq!(
        prepared.health(),
        StreamHealth {
            state: StreamHealthState::Starting,
            renderer_released: None
        }
    );
    assert_eq!(prepared.shutdown(Duration::ZERO), ShutdownStatus::Complete);
    assert_eq!(
        prepared.health(),
        StreamHealth {
            state: StreamHealthState::Inactive,
            renderer_released: None
        }
    );
    running_and_shutdown_first();
    gated_health_first(false);
    gated_health_first(true);
    println!("native checks passed, without changing endpoints or making a listening observation");
}
