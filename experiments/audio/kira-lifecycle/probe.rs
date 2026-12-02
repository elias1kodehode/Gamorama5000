use std::sync::{Arc, Weak, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use kira::backend::Backend;
use kira::backend::cpal::{CpalBackend, CpalBackendSettings, ShutdownStatus, cpal};
use kira::backend::mock::{MockBackend, MockBackendSettings};
use kira::effect::Effect;
use kira::info::Info;
use kira::sound::PlaybackState;
use kira::sound::static_sound::{StaticSoundData, StaticSoundSettings};
use kira::track::{MainTrackBuilder, TrackBuilder};
use kira::{AudioManager, AudioManagerSettings, Frame, Tween};

const RATE: u32 = 48_000;
const BLOCK: usize = 128;
const WAIT: Duration = Duration::from_secs(2);
const NOW: Tween = Tween {
    start_time: kira::StartTime::Immediate,
    duration: Duration::ZERO,
    easing: kira::Easing::Linear,
};

fn pcm(count: usize) -> Arc<[Frame]> {
    (0..count)
        .map(|i| {
            let phase = i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32;
            let envelope = (i.min(count - 1 - i) as f32 / 480.0).min(1.0);
            Frame::new(phase.sin() * envelope * 0.015, 0.0)
        })
        .collect()
}

fn sound(samples: &Arc<[Frame]>) -> StaticSoundData {
    StaticSoundData {
        sample_rate: RATE,
        frames: samples.clone(),
        settings: StaticSoundSettings::default(),
        slice: None,
    }
}

fn mock_manager(capacity: usize) -> AudioManager<MockBackend> {
    AudioManager::new(AudioManagerSettings {
        backend_settings: MockBackendSettings { sample_rate: RATE },
        internal_buffer_size: BLOCK,
        main_track_builder: MainTrackBuilder::new().sound_capacity(capacity),
        ..Default::default()
    })
    .unwrap()
}

fn pump(audio: &mut AudioManager<MockBackend>, blocks: usize) {
    for _ in 0..blocks {
        audio.backend_mut().on_start_processing();
        audio.backend_mut().process();
    }
}

fn mock_lifecycle() {
    let data = pcm(512);
    let mut audio = mock_manager(4);
    let mut child = audio
        .add_sub_track(TrackBuilder::new().sound_capacity(4))
        .unwrap();
    let natural = audio.play(sound(&data)).unwrap();
    let mut paused = audio.play(sound(&data).loop_region(..)).unwrap();
    let looped = audio.play(sound(&data).loop_region(..)).unwrap();
    let mut stopped = audio.play(sound(&data).loop_region(..)).unwrap();
    assert!(audio.play(sound(&data)).is_err());

    let child_natural = child.play(sound(&data)).unwrap();
    let mut child_stopped = child.play(sound(&data).loop_region(..)).unwrap();
    let child_looped = child.play(sound(&data).loop_region(..)).unwrap();
    assert_eq!(Arc::strong_count(&data), 8);
    paused.pause(NOW);
    stopped.stop(NOW);
    child_stopped.stop(NOW);
    assert_eq!(audio.main_track().collect_finished_sounds(), 0);
    assert_eq!(child.collect_finished_sounds(), 0);
    pump(&mut audio, 10);
    assert_eq!(natural.state(), PlaybackState::Stopped);
    assert_eq!(stopped.state(), PlaybackState::Stopped);
    assert_eq!(paused.state(), PlaybackState::Paused);
    assert_eq!(looped.state(), PlaybackState::Playing);
    assert_eq!(child_natural.state(), PlaybackState::Stopped);
    assert_eq!(child_stopped.state(), PlaybackState::Stopped);
    assert_eq!(child_looped.state(), PlaybackState::Playing);
    assert_eq!(audio.main_track().num_sounds(), 2);
    assert_eq!(child.num_sounds(), 1);
    assert_eq!(Arc::strong_count(&data), 8);
    assert_eq!(audio.main_track().collect_finished_sounds(), 2);
    assert_eq!(child.collect_finished_sounds(), 2);
    assert_eq!(Arc::strong_count(&data), 4);
    assert_eq!(audio.main_track().collect_finished_sounds(), 0);
    assert_eq!(child.collect_finished_sounds(), 0);
    println!(
        "mock: main and child finish/stop collection releases 4 references, 3 live voices survive"
    );

    for _ in 0..24 {
        let _ = audio.play(sound(&data)).unwrap();
        let _ = audio.play(sound(&data)).unwrap();
        assert!(audio.play(sound(&data)).is_err());
        pump(&mut audio, 10);
        assert_eq!(audio.main_track().collect_finished_sounds(), 2);
        assert_eq!(Arc::strong_count(&data), 4);
    }
    println!("mock: 24 saturated completion/collection/reuse cycles");
    drop(child);
    drop(audio);
    assert_eq!(Arc::strong_count(&data), 1);
    drop(mock_manager(4));
    println!("mock: active and idle manager drops release ownership");
}

fn mock_concurrent_returns() {
    const CAPACITY: usize = 30;
    let data = pcm(512);
    let mut audio = mock_manager(1);
    let mut child = audio
        .add_sub_track(TrackBuilder::new().sound_capacity(CAPACITY))
        .unwrap();
    let (run, request) = mpsc::sync_channel(0);
    let (done, complete) = mpsc::sync_channel(1);
    let worker = thread::spawn(move || {
        while request.recv().is_ok() {
            pump(&mut audio, 10);
            if done.send(()).is_err() {
                break;
            }
        }
    });
    for cycle in 0..32 {
        for _ in 0..CAPACITY {
            let _ = child.play(sound(&data)).unwrap();
        }
        assert!(child.play(sound(&data)).is_err());
        run.send(()).unwrap();
        // Alternate a guaranteed full return ring with collection while
        // the render worker independently processes the completion blocks.
        let reclaimed = if cycle % 2 == 0 {
            complete.recv_timeout(WAIT).unwrap();
            assert_eq!(child.num_sounds(), 0);
            assert_eq!(Arc::strong_count(&data), CAPACITY + 1);
            child.collect_finished_sounds()
        } else {
            let started = Instant::now();
            let mut freed = child.collect_finished_sounds();
            loop {
                match complete.recv_timeout(Duration::from_micros(100)) {
                    Ok(()) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        assert!(started.elapsed() < WAIT);
                        freed += child.collect_finished_sounds();
                    }
                    Err(error) => panic!("render worker disconnected: {error}"),
                }
            }
            freed + child.collect_finished_sounds()
        };
        assert_eq!(reclaimed, CAPACITY);
        assert_eq!(Arc::strong_count(&data), 1);
        assert_eq!(child.collect_finished_sounds(), 0);
    }
    drop(run);
    worker.join().unwrap();
    println!(
        "mock: 32 pressure cycles at 30 returns, including concurrent renderer and app ownership"
    );
}

type Native = AudioManager<CpalBackend>;

fn wait_until(mut test: impl FnMut() -> bool) {
    let started = Instant::now();
    while !test() {
        assert!(started.elapsed() < WAIT, "native observation timed out");
        thread::sleep(Duration::from_millis(2));
    }
}

fn native_round(round: usize) {
    let data = pcm(RATE as usize / 4);
    let mut audio = Native::new(AudioManagerSettings::default()).unwrap();
    let voice = audio.play(sound(&data).loop_region(..)).unwrap();
    wait_until(|| voice.position() > 0.0 && audio.backend_mut().pop_cpu_usage().is_some());
    let mut voice = voice;
    voice.stop(NOW);
    wait_until(|| audio.main_track().collect_finished_sounds() == 1);
    assert_eq!(voice.state(), PlaybackState::Stopped);
    assert_eq!(Arc::strong_count(&data), 1);
    let mut child = audio
        .add_sub_track(TrackBuilder::new().sound_capacity(2))
        .unwrap();
    let mut paused = child.play(sound(&data).loop_region(..)).unwrap();
    paused.pause(NOW);
    let looped = audio.play(sound(&data).loop_region(..)).unwrap();
    wait_until(|| paused.state() == PlaybackState::Paused && looped.position() > 0.0);
    let _queued_at_shutdown = audio.play(sound(&data).loop_region(..)).unwrap();
    let started = Instant::now();
    assert_eq!(audio.backend_mut().shutdown(WAIT), ShutdownStatus::Complete);
    let elapsed = started.elapsed();
    assert_eq!(
        audio.backend_mut().shutdown(Duration::ZERO),
        ShutdownStatus::Complete
    );
    drop(child);
    drop(audio);
    assert_eq!(Arc::strong_count(&data), 1);
    println!(
        "native round {round}: default endpoint processed looping PCM; idle stop collection; active shutdown_us={}",
        elapsed.as_micros()
    );
}

struct ShutdownGate {
    entered: mpsc::SyncSender<()>,
    release: mpsc::Receiver<()>,
    panic_on_release: bool,
}

impl Effect for ShutdownGate {
    fn process(&mut self, _input: &mut [Frame], _dt: f64, _info: &Info) {}
}

impl Drop for ShutdownGate {
    fn drop(&mut self) {
        let _ = self.entered.send(());
        if self.release.recv_timeout(WAIT).is_ok() && self.panic_on_release {
            panic!("controlled shutdown worker failure");
        }
    }
}

// One session owns both the only manager and the protective sample allocation.
// Its test caller retains this state when update returns Pending.
struct Closing {
    audio: Option<Native>,
    protected: Option<Arc<[Frame]>>,
}

impl Closing {
    fn shutdown(&mut self, timeout: Duration) -> ShutdownStatus {
        let status = self.audio.as_mut().unwrap().backend_mut().shutdown(timeout);
        if matches!(
            status,
            ShutdownStatus::Complete | ShutdownStatus::WorkerPanicked
        ) {
            drop(self.audio.take());
            assert_eq!(Arc::strong_count(self.protected.as_ref().unwrap()), 1);
            drop(self.protected.take());
        }
        status
    }

    fn permits_replacement(&self) -> bool {
        self.audio.is_none() && self.protected.is_none()
    }
}

fn native_shutdown_gate(panic_on_release: bool) {
    let (entered, entered_rx) = mpsc::sync_channel(1);
    let (release, release_rx) = mpsc::sync_channel(1);
    let gate = ShutdownGate {
        entered,
        release: release_rx,
        panic_on_release,
    };
    let audio = Native::new(AudioManagerSettings {
        main_track_builder: MainTrackBuilder::new().with_built_effect(Box::new(gate)),
        ..Default::default()
    })
    .unwrap();
    let data = pcm(RATE as usize / 4);
    let weak: Weak<[Frame]> = Arc::downgrade(&data);
    let mut closing = Closing {
        audio: Some(audio),
        protected: Some(data),
    };
    let voice = closing
        .audio
        .as_mut()
        .unwrap()
        .play(sound(closing.protected.as_ref().unwrap()).loop_region(..))
        .unwrap();
    wait_until(|| voice.position() > 0.0);
    assert_eq!(
        closing.shutdown(Duration::from_millis(25)),
        ShutdownStatus::Pending
    );
    entered_rx.recv_timeout(WAIT).unwrap();
    assert_eq!(closing.shutdown(Duration::ZERO), ShutdownStatus::Pending);
    assert!(!closing.permits_replacement());
    assert!(weak.upgrade().is_some());
    release.send(()).unwrap();
    let expected = if panic_on_release {
        ShutdownStatus::WorkerPanicked
    } else {
        ShutdownStatus::Complete
    };
    assert_eq!(closing.shutdown(WAIT), expected);
    assert!(closing.permits_replacement());
    assert!(weak.upgrade().is_none());
    println!("native controlled destructor stall: pending retains owner, retry -> {expected:?}");
}

fn native_failed_startup() {
    use cpal::traits::{DeviceTrait, HostTrait};

    let device = cpal::default_host().default_output_device().unwrap();
    let mut config = device.default_output_config().unwrap().config();
    config.channels = 0;
    for _ in 0..3 {
        let result = Native::new(AudioManagerSettings {
            backend_settings: CpalBackendSettings {
                device: Some(device.clone()),
                config: Some(config),
            },
            ..Default::default()
        });
        assert!(matches!(
            result,
            Err(kira::backend::cpal::Error::CpalError(_))
        ));
    }
    println!("native: 3 partial startups with invalid stream config rejected");
}

fn native_ordinary_drop() {
    let protected = pcm(RATE as usize / 4);
    let mut audio = Native::new(AudioManagerSettings::default()).unwrap();
    let voice = audio.play(sound(&protected).loop_region(..)).unwrap();
    wait_until(|| voice.position() > 0.0);
    drop(audio);
    wait_until(|| Arc::strong_count(&protected) == 1);
    println!("native: ordinary drop requests cleanup and releases samples");
}

fn native() {
    use cpal::traits::{DeviceTrait, HostTrait};
    let device = cpal::default_host().default_output_device().unwrap();
    let config = device.default_output_config().unwrap();
    println!("native: default endpoint configuration {config:?}");
    let (mut no_worker, _) = CpalBackend::setup(CpalBackendSettings::default(), BLOCK).unwrap();
    assert_eq!(no_worker.shutdown(Duration::ZERO), ShutdownStatus::Complete);
    assert_eq!(no_worker.shutdown(Duration::ZERO), ShutdownStatus::Complete);
    println!("native: shutdown before worker startup is idempotent");
    native_failed_startup();
    for round in 1..=3 {
        native_round(round);
    }
    let mut idle = Native::new(AudioManagerSettings::default()).unwrap();
    let started = Instant::now();
    assert_eq!(idle.backend_mut().shutdown(WAIT), ShutdownStatus::Complete);
    println!("native idle shutdown_us={}", started.elapsed().as_micros());
    native_ordinary_drop();
    native_shutdown_gate(false);
    native_shutdown_gate(true);
    println!("native: completed all checks; no listening observation");
}

fn main() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<CpalBackend>();
    match std::env::args().nth(1).as_deref() {
        None | Some("mock") => {
            mock_lifecycle();
            mock_concurrent_returns();
        }
        Some("native") => native(),
        Some(value) => panic!("unknown probe mode {value}"),
    }
}
