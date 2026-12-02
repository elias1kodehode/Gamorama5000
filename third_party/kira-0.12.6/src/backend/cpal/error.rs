use std::fmt::{Display, Formatter};
/// Errors that can occur when using the cpal backend.
#[derive(Debug)]
pub enum Error {
	/// A default audio output device could not be determined.
	NoDefaultOutputDevice,
	/// An error occurred in the cpal backend.
	CpalError(cpal::Error),
	/// The desktop stream worker could not be spawned.
	StreamWorkerSpawn(std::io::Error),
	/// The desktop stream worker exited before sending its startup result.
	StreamWorkerExitedBeforeStartup,
}
impl Display for Error {
	fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
		match self {
			Error::NoDefaultOutputDevice => {
				f.write_str("Cannot find the default audio output device")
			}
			Error::CpalError(error) => error.fmt(f),
			Error::StreamWorkerSpawn(error) => {
				write!(f, "Could not start the audio stream worker: {error}")
			}
			Error::StreamWorkerExitedBeforeStartup => {
				f.write_str("Audio stream worker exited before startup completed")
			}
		}
	}
}
impl std::error::Error for Error {
	fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
		match self {
			Error::CpalError(error) => Some(error),
			Error::StreamWorkerSpawn(error) => Some(error),
			_ => None,
		}
	}
}
impl From<cpal::Error> for Error {
	fn from(v: cpal::Error) -> Self {
		Self::CpalError(v)
	}
}
