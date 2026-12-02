use std::{
	panic::{AssertUnwindSafe, catch_unwind},
	sync::{
		Arc, Mutex, Weak,
		atomic::{AtomicU8, Ordering},
		mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError},
	},
	time::Duration,
};

/// Outcome of a desktop CPAL shutdown request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShutdownStatus {
	/// Shutdown remains in progress. Keep protective sample ownership.
	Pending,
	/// Stream worker cleanup and renderer release are confirmed.
	Complete,
	/// Cleanup and renderer release are confirmed after a worker panic.
	WorkerPanicked,
	/// The worker ended without a trustworthy completion report.
	Unconfirmed,
}

/// The application-side observation of the desktop stream worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamHealthState {
	/// The backend is prepared but has not published a successful stream start.
	Starting,
	/// The worker successfully installed a stream.
	Running,
	/// The worker is attempting to replace a previously installed stream.
	Restarting,
	/// The worker has a renderer but no installed stream.
	Idle,
	/// The worker is leaving its run loop or unwinding. Cleanup may be pending.
	Stopping,
	/// There is no installed worker to observe.
	Inactive,
	/// The worker reported normal completion.
	Stopped,
	/// The worker reported a panic.
	WorkerPanicked,
	/// The completion channel disconnected without a trustworthy outcome.
	Unconfirmed,
}

/// A snapshot of the worker and its independent renderer lifetime witness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamHealth {
	/// The most recently observed phase or authoritative completion outcome.
	pub state: StreamHealthState,
	/// Whether the renderer witness expired. `None` means no installed
	/// worker witness is available. Release alone does not confirm shutdown.
	pub renderer_released: Option<bool>,
}

#[repr(u8)]
#[derive(Clone, Copy)]
pub(super) enum WorkerPhase {
	Starting,
	Running,
	Restarting,
	Idle,
	Stopping,
}

pub(super) struct PhaseSignal(AtomicU8);

impl PhaseSignal {
	pub fn new() -> Self {
		Self(AtomicU8::new(WorkerPhase::Starting as u8))
	}

	pub fn publish(&self, phase: WorkerPhase) {
		self.0.store(phase as u8, Ordering::Release);
	}

	fn observe(&self) -> StreamHealthState {
		match self.0.load(Ordering::Acquire) {
			x if x == WorkerPhase::Starting as u8 => StreamHealthState::Starting,
			x if x == WorkerPhase::Running as u8 => StreamHealthState::Running,
			x if x == WorkerPhase::Restarting as u8 => StreamHealthState::Restarting,
			x if x == WorkerPhase::Idle as u8 => StreamHealthState::Idle,
			x if x == WorkerPhase::Stopping as u8 => StreamHealthState::Stopping,
			_ => unreachable!("only WorkerPhase values are published"),
		}
	}

	pub fn restart<T>(&self, attempt: impl FnOnce() -> Option<T>) -> Option<T> {
		self.publish(WorkerPhase::Restarting);
		let result = attempt();
		self.publish(if result.is_some() {
			WorkerPhase::Running
		} else {
			WorkerPhase::Idle
		});
		result
	}

	pub fn mark_stopping_on_drop(&self) -> PublishStopping<'_> {
		PublishStopping(self)
	}
}

/// Declare after the stream manager so this publishes before manager destruction.
pub(super) struct PublishStopping<'a>(&'a PhaseSignal);

impl Drop for PublishStopping<'_> {
	fn drop(&mut self) {
		self.0.publish(WorkerPhase::Stopping);
	}
}

#[derive(Clone, Copy)]
pub(super) enum WorkerExit {
	Normal,
	Panicked,
}

pub(super) fn report_exit(completion: SyncSender<WorkerExit>, run: impl FnOnce()) {
	// The closure owns its stream manager. Both return and unwinding destroy
	// that state before the application can receive an outcome.
	let outcome = if catch_unwind(AssertUnwindSafe(run)).is_ok() {
		WorkerExit::Normal
	} else {
		WorkerExit::Panicked
	};
	let _ = completion.send(outcome);
}

#[derive(Clone, Copy)]
enum Completion {
	Waiting,
	Exited(WorkerExit),
	Unconfirmed,
}

pub(super) struct WorkerObservation {
	phase: Arc<PhaseSignal>,
	// Backend is Sync. The sole mutable app-side reader uses get_mut without locking.
	completion: Mutex<Receiver<WorkerExit>>,
	outcome: Completion,
	renderer_lifetime: Weak<()>,
}

impl WorkerObservation {
	pub fn new(
		phase: Arc<PhaseSignal>,
		completion: Receiver<WorkerExit>,
		renderer_lifetime: Weak<()>,
	) -> Self {
		Self {
			phase,
			completion: Mutex::new(completion),
			outcome: Completion::Waiting,
			renderer_lifetime,
		}
	}

	pub fn health(&mut self) -> StreamHealth {
		let phase = self.phase.observe();
		let state = match self.receive_completion(Duration::ZERO) {
			Completion::Waiting => phase,
			Completion::Exited(WorkerExit::Normal) => StreamHealthState::Stopped,
			Completion::Exited(WorkerExit::Panicked) => StreamHealthState::WorkerPanicked,
			Completion::Unconfirmed => StreamHealthState::Unconfirmed,
		};
		StreamHealth {
			state,
			renderer_released: Some(self.renderer_released()),
		}
	}

	pub fn wait_for_shutdown(&mut self, timeout: Duration) -> ShutdownStatus {
		let exit = match self.receive_completion(timeout) {
			Completion::Waiting => return ShutdownStatus::Pending,
			Completion::Unconfirmed => return ShutdownStatus::Unconfirmed,
			Completion::Exited(exit) => exit,
		};
		if !self.renderer_released() {
			return ShutdownStatus::Pending;
		}
		match exit {
			WorkerExit::Normal => ShutdownStatus::Complete,
			WorkerExit::Panicked => ShutdownStatus::WorkerPanicked,
		}
	}

	fn receive_completion(&mut self, timeout: Duration) -> Completion {
		if let Completion::Waiting = self.outcome {
			let receiver = self
				.completion
				.get_mut()
				.expect("completion mutex poisoned");
			let result = if timeout.is_zero() {
				receiver.try_recv().map_err(|error| match error {
					TryRecvError::Empty => RecvTimeoutError::Timeout,
					TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
				})
			} else {
				receiver.recv_timeout(timeout)
			};
			self.outcome = match result {
				Ok(outcome) => Completion::Exited(outcome),
				Err(RecvTimeoutError::Timeout) => Completion::Waiting,
				Err(RecvTimeoutError::Disconnected) => Completion::Unconfirmed,
			};
		}
		self.outcome
	}

	fn renderer_released(&self) -> bool {
		self.renderer_lifetime.strong_count() == 0
	}
}
