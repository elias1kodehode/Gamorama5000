mod renderer_with_cpu_usage;
mod stream_health;
mod stream_manager;

use std::{sync::Mutex, time::Duration};

use renderer_with_cpu_usage::RendererWithCpuUsage;
use rtrb::Consumer;
pub use stream_health::{ShutdownStatus, StreamHealth, StreamHealthState};
use stream_manager::{StreamManager, StreamManagerController};

use crate::backend::{Backend, Renderer};
use cpal::{
	BufferSize, Device, StreamConfig,
	traits::{DeviceTrait, HostTrait},
};

use super::{CpalBackendSettings, Error};

enum State {
	Empty,
	Uninitialized {
		device: Device,
		config: StreamConfig,
	},
	Initialized {
		stream_manager_controller: StreamManagerController,
	},
}

/// A backend that uses [cpal](https://crates.io/crates/cpal) to
/// connect a [`Renderer`] to the operating system's audio driver.
pub struct CpalBackend {
	state: State,
	/// Whether the device was specified by the user.
	custom_device: bool,
	buffer_size: BufferSize,
	cpu_usage_consumer: Option<Mutex<Consumer<f32>>>,
}

impl CpalBackend {
	/// Observes the worker without sending stop or waiting for completion.
	///
	/// A snapshot can become stale immediately. `Running` records a successful
	/// stream start. It provides no guarantee of physical output, connectivity,
	/// callback deadlines, or future processing. Use shutdown confirmation to
	/// decide when to release backend owners and protective sample references.
	pub fn health(&mut self) -> StreamHealth {
		match &mut self.state {
			State::Initialized {
				stream_manager_controller,
			} => stream_manager_controller.health(),
			State::Uninitialized { .. } => StreamHealth {
				state: StreamHealthState::Starting,
				renderer_released: None,
			},
			State::Empty => StreamHealth {
				state: StreamHealthState::Inactive,
				renderer_released: None,
			},
		}
	}

	/// Requests shutdown and waits up to `timeout` for the worker's report.
	///
	/// Use a zero timeout for a nonblocking poll. Retry on `Pending` with the
	/// manager and its protective sample owners retained. `Unconfirmed` is
	/// also insufficient to release those owners. Do not submit more audio
	/// once shutdown begins. After confirmed completion, drop the manager and
	/// track handles to release any remaining application-side resources.
	pub fn shutdown(&mut self, timeout: Duration) -> ShutdownStatus {
		match &mut self.state {
			State::Initialized {
				stream_manager_controller,
			} => stream_manager_controller.shutdown(timeout),
			State::Uninitialized { .. } => {
				self.state = State::Empty;
				ShutdownStatus::Complete
			}
			State::Empty => ShutdownStatus::Complete,
		}
	}

	/**
	Returns the oldest reported CPU usage in the queue.

	The formula for the CPU usage is time elapsed / time allotted, where
	- time elapsed is the amount of time it took to fill the audio buffer
	  requested by the OS
	- time allotted is the maximum amount of time Kira could take to process
	  audio and still finish in time to avoid audio stuttering (num frames / sample
	  rate)
	*/
	#[cfg_attr(docsrs, doc(cfg(not(wasm32))))]
	pub fn pop_cpu_usage(&mut self) -> Option<f32> {
		self.cpu_usage_consumer
			.as_mut()
			.unwrap()
			.get_mut()
			.unwrap()
			.pop()
			.ok()
	}

	/// Returns the oldest available stream error in the queue.
	#[cfg_attr(docsrs, doc(cfg(not(wasm32))))]
	pub fn pop_error(&mut self) -> Option<cpal::Error> {
		if let State::Initialized {
			stream_manager_controller,
		} = &mut self.state
		{
			stream_manager_controller.pop_handled_error()
		} else {
			None
		}
	}

	/**
	Returns the number of unhandled stream errors discarded because of overcrowding.
	This increases either:

	1. When `cpal` produces errors faster than they are polled by `kira`, or
	2. When `kira` produces errors faster than they are polled by [`Self::pop_error`].
	*/
	#[must_use]
	#[cfg_attr(docsrs, doc(cfg(not(wasm32))))]
	pub fn num_stream_errors_discarded(&self) -> Option<u64> {
		if let State::Initialized {
			stream_manager_controller,
		} = &self.state
		{
			Some(stream_manager_controller.num_stream_errors_discarded())
		} else {
			None
		}
	}
}

impl Backend for CpalBackend {
	type Settings = CpalBackendSettings;

	type Error = Error;

	fn setup(
		settings: Self::Settings,
		_internal_buffer_size: usize,
	) -> Result<(Self, u32), Self::Error> {
		let host = cpal::default_host();

		let (device, custom_device) = if let Some(device) = settings.device {
			(device, true)
		} else {
			(
				host.default_output_device()
					.ok_or(Error::NoDefaultOutputDevice)?,
				false,
			)
		};

		let config = if let Some(config) = settings.config {
			config
		} else {
			device.default_output_config()?.config()
		};

		let sample_rate = config.sample_rate;
		let buffer_size = config.buffer_size;

		Ok((
			Self {
				state: State::Uninitialized { device, config },
				custom_device,
				buffer_size,
				cpu_usage_consumer: None,
			},
			sample_rate,
		))
	}

	fn start(&mut self, renderer: Renderer) -> Result<(), Self::Error> {
		let state = std::mem::replace(&mut self.state, State::Empty);
		if let State::Uninitialized { device, config } = state {
			let (renderer, cpu_usage_consumer, renderer_lifetime) =
				RendererWithCpuUsage::new(renderer);
			self.state = State::Initialized {
				stream_manager_controller: StreamManager::start(
					renderer,
					renderer_lifetime,
					device,
					config,
					self.custom_device,
					self.buffer_size,
				)?,
			};
			self.cpu_usage_consumer = Some(Mutex::new(cpu_usage_consumer));
		} else {
			panic!("Cannot initialize the backend multiple times")
		}
		Ok(())
	}
}

impl Drop for CpalBackend {
	fn drop(&mut self) {
		if let State::Initialized {
			stream_manager_controller,
		} = &self.state
		{
			stream_manager_controller.stop();
		}
	}
}
