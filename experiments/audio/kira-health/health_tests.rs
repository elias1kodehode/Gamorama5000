//! Device-free tests compiled against the candidate's actual observation code.
#[path = "workspace/third_party/kira-0.12.6/src/backend/cpal/desktop/stream_health.rs"]
#[expect(
    dead_code,
    reason = "the inactive state is exercised through the desktop adapter in the native probe"
)]
mod stream_health;

use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;
use stream_health::{
    PhaseSignal, ShutdownStatus, StreamHealth, StreamHealthState, WorkerExit, WorkerObservation,
    WorkerPhase, report_exit,
};

const WAIT: Duration = Duration::from_secs(3);

struct Fixture {
    phase: Arc<PhaseSignal>,
    observer: WorkerObservation,
    complete: mpsc::SyncSender<WorkerExit>,
    renderer: Arc<()>,
}

fn fixture() -> Fixture {
    let phase = Arc::new(PhaseSignal::new());
    let renderer = Arc::new(());
    let (complete, receiver) = mpsc::sync_channel(1);
    let observer = WorkerObservation::new(phase.clone(), receiver, Arc::downgrade(&renderer));
    Fixture {
        phase,
        observer,
        complete,
        renderer,
    }
}

fn expect(observer: &mut WorkerObservation, state: StreamHealthState, released: bool) {
    assert_eq!(
        observer.health(),
        StreamHealth {
            state,
            renderer_released: Some(released)
        }
    );
}

#[test]
fn observation_leaves_a_running_worker_waiting_for_its_actual_stop_signal() {
    let Fixture {
        phase,
        mut observer,
        complete,
        renderer,
    } = fixture();
    expect(&mut observer, StreamHealthState::Starting, false);
    let (ready, started) = mpsc::sync_channel(0);
    let (stop, stop_requested) = mpsc::sync_channel(0);
    let worker = thread::spawn(move || {
        report_exit(complete, move || {
            let _renderer = renderer;
            let _stopping = phase.mark_stopping_on_drop();
            phase.publish(WorkerPhase::Running);
            ready.send(()).unwrap();
            stop_requested.recv_timeout(WAIT).unwrap();
        })
    });
    started.recv_timeout(WAIT).unwrap();
    for _ in 0..256 {
        expect(&mut observer, StreamHealthState::Running, false);
    }
    assert!(!worker.is_finished());
    stop.send(()).unwrap();
    worker.join().unwrap();
    expect(&mut observer, StreamHealthState::Stopped, true);
    assert_eq!(
        observer.wait_for_shutdown(Duration::ZERO),
        ShutdownStatus::Complete
    );
    expect(&mut observer, StreamHealthState::Stopped, true);
}

#[test]
fn shutdown_wait_can_observe_completion_first_and_health_reuses_it() {
    for (panics, state, status) in [
        (false, StreamHealthState::Stopped, ShutdownStatus::Complete),
        (
            true,
            StreamHealthState::WorkerPanicked,
            ShutdownStatus::WorkerPanicked,
        ),
    ] {
        let Fixture {
            phase,
            mut observer,
            complete,
            renderer,
        } = fixture();
        let worker = thread::spawn(move || {
            report_exit(complete, move || {
                let _renderer = renderer;
                let _stopping = phase.mark_stopping_on_drop();
                phase.publish(WorkerPhase::Running);
                assert!(!panics, "intentional worker panic");
            })
        });
        assert_eq!(observer.wait_for_shutdown(WAIT), status);
        worker.join().unwrap();
        for _ in 0..4 {
            expect(&mut observer, state, true);
            assert_eq!(observer.wait_for_shutdown(Duration::ZERO), status);
        }
    }
}

#[test]
fn typed_completion_can_precede_independent_renderer_release() {
    for (exit, state, status) in [
        (
            WorkerExit::Normal,
            StreamHealthState::Stopped,
            ShutdownStatus::Complete,
        ),
        (
            WorkerExit::Panicked,
            StreamHealthState::WorkerPanicked,
            ShutdownStatus::WorkerPanicked,
        ),
    ] {
        let Fixture {
            phase,
            mut observer,
            complete,
            renderer,
        } = fixture();
        phase.publish(WorkerPhase::Stopping);
        complete.send(exit).unwrap();
        drop(complete);
        for _ in 0..4 {
            expect(&mut observer, state, false);
            assert_eq!(
                observer.wait_for_shutdown(Duration::ZERO),
                ShutdownStatus::Pending
            );
        }
        drop(renderer);
        expect(&mut observer, state, true);
        assert_eq!(observer.wait_for_shutdown(Duration::ZERO), status);
    }
}

#[test]
fn channel_disconnection_is_unconfirmed_even_after_renderer_release() {
    for health_first in [false, true] {
        let Fixture {
            mut observer,
            complete,
            renderer,
            ..
        } = fixture();
        drop(complete);
        if health_first {
            expect(&mut observer, StreamHealthState::Unconfirmed, false);
        }
        assert_eq!(
            observer.wait_for_shutdown(WAIT),
            ShutdownStatus::Unconfirmed
        );
        expect(&mut observer, StreamHealthState::Unconfirmed, false);
        drop(renderer);
        expect(&mut observer, StreamHealthState::Unconfirmed, true);
        assert_eq!(
            observer.wait_for_shutdown(Duration::ZERO),
            ShutdownStatus::Unconfirmed
        );
    }
}

#[test]
fn witness_expiry_before_report_is_insufficient_for_shutdown() {
    let Fixture {
        phase,
        mut observer,
        complete,
        renderer,
    } = fixture();
    phase.publish(WorkerPhase::Stopping);
    drop(renderer);
    expect(&mut observer, StreamHealthState::Stopping, true);
    assert_eq!(
        observer.wait_for_shutdown(Duration::ZERO),
        ShutdownStatus::Pending
    );
    complete.send(WorkerExit::Normal).unwrap();
    expect(&mut observer, StreamHealthState::Stopped, true);
    assert_eq!(
        observer.wait_for_shutdown(Duration::ZERO),
        ShutdownStatus::Complete
    );
}

#[test]
fn restart_publishes_running_only_after_success_and_idle_after_missing_replacement() {
    for outcome in [Some(()), None] {
        let Fixture {
            phase,
            mut observer,
            complete,
            renderer,
        } = fixture();
        let (entered, attempted) = mpsc::sync_channel(0);
        let (release, continue_attempt) = mpsc::sync_channel(0);
        let worker = thread::spawn(move || {
            phase.restart(|| {
                entered.send(()).unwrap();
                continue_attempt.recv_timeout(WAIT).unwrap();
                outcome
            })
        });
        attempted.recv_timeout(WAIT).unwrap();
        expect(&mut observer, StreamHealthState::Restarting, false);
        release.send(()).unwrap();
        assert_eq!(worker.join().unwrap(), outcome);
        let state = if outcome.is_some() {
            StreamHealthState::Running
        } else {
            StreamHealthState::Idle
        };
        for _ in 0..4 {
            expect(&mut observer, state, false);
        }
        drop((complete, renderer));
    }
}

struct GatedDrop {
    entered: mpsc::SyncSender<()>,
    release: mpsc::Receiver<()>,
}

impl Drop for GatedDrop {
    fn drop(&mut self) {
        let _ = self.entered.send(());
        let _ = self.release.recv_timeout(WAIT * 2);
    }
}

struct Renderer {
    _destruction: GatedDrop,
    _witness: Arc<()>,
}

#[test]
fn stalled_unwind_cleanup_does_not_block_observation_or_report_premature_release() {
    let Fixture {
        phase,
        observer,
        complete,
        renderer,
    } = fixture();
    let (entered, destroying) = mpsc::sync_channel(1);
    let (release, continue_destroying) = mpsc::sync_channel(1);
    // This simulates the existing restart start-stream error, which unwinds.
    let worker = thread::spawn(move || {
        report_exit(complete, move || {
            let _renderer = Renderer {
                _destruction: GatedDrop {
                    entered,
                    release: continue_destroying,
                },
                _witness: renderer,
            };
            let _stopping = phase.mark_stopping_on_drop();
            phase.publish(WorkerPhase::Running);
            phase.restart::<()>(|| panic!("intentional failed restart"));
        })
    });
    destroying.recv_timeout(WAIT).unwrap();
    let (send, receive) = mpsc::sync_channel(1);
    let app = thread::spawn(move || {
        let mut observer = observer;
        let snapshots: Vec<_> = (0..256).map(|_| observer.health()).collect();
        send.send((snapshots, observer)).unwrap();
    });
    let observations = receive.recv_timeout(WAIT);
    release.send(()).unwrap();
    worker.join().unwrap();
    app.join().unwrap();
    let (snapshots, mut observer) =
        observations.expect("health must return while cleanup is gated");
    assert!(snapshots.into_iter().all(|health| health
        == StreamHealth {
            state: StreamHealthState::Stopping,
            renderer_released: Some(false)
        }));
    for _ in 0..4 {
        expect(&mut observer, StreamHealthState::WorkerPanicked, true);
        assert_eq!(
            observer.wait_for_shutdown(Duration::ZERO),
            ShutdownStatus::WorkerPanicked
        );
    }
}
