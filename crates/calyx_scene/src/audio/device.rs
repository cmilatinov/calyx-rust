use kira::backend::cpal::cpal;
use kira::backend::cpal::{CpalBackend, CpalBackendSettings, Error};
use kira::backend::{Backend, Renderer};

use cpal::traits::{DeviceTrait, HostTrait};
use cpal::{DeviceId, ErrorKind, StreamConfig};

/// Where the mixed sound goes.
pub(super) enum Device {
    /// An audio device of the system, which its own thread feeds.
    System(CpalBackend),
    /// Nowhere. The sound is mixed as [`Self::advance`] asks, so sounds end
    /// when they would on a real device.
    Silent {
        renderer: Option<Renderer>,
        /// Time asked for that did not fill a sample yet, in samples.
        owed: f64,
        /// The stereo samples of the last [`Self::advance`].
        samples: Vec<f32>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum DeviceKind {
    /// The one with this [id](AudioDevice::id), or the system's default one.
    System(Option<String>),
    Silent,
}

/// Something that the system can play sound through, such as headphones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDevice {
    /// Stays the same when the game starts again.
    pub id: String,
    /// What the system calls it.
    pub name: String,
}

impl AudioDevice {
    fn new(device: &cpal::Device) -> Option<Self> {
        let id = device.id().ok()?.to_string();
        let name = device.description().ok()?.name().to_owned();
        Some(Self { id, name })
    }
}

/// The devices there are to play through, or `None` if the system does not tell. Asking
/// it can take longer than a frame.
pub(super) fn audio_devices() -> Option<Vec<AudioDevice>> {
    match cpal::default_host().output_devices() {
        Ok(devices) => Some(devices.filter_map(|it| AudioDevice::new(&it)).collect()),
        Err(error) => {
            log::warn!("The system does not tell which audio devices it has: {error}");
            None
        }
    }
}

/// The device with this [id](AudioDevice::id), if [`audio_devices`] lists it. One that ALSA
/// named is not there while PulseAudio runs.
fn find(id: &str) -> Result<cpal::Device, cpal::Error> {
    let id: DeviceId = id.parse()?;
    let host = cpal::default_host();
    let is_listed = host.id() == id.host();
    is_listed
        .then(|| host.device_by_id(&id))
        .flatten()
        .ok_or_else(|| cpal::Error::new(ErrorKind::DeviceNotAvailable))
}

/// How to play through `device`, or through the system's default one, where that is not up
/// to the system: PulseAudio by itself asks for two seconds in advance, and every sound
/// comes that much later.
#[cfg(target_os = "linux")]
fn stream_config(device: Option<&cpal::Device>) -> Option<StreamConfig> {
    let host = cpal::default_host();
    if host.id() != cpal::HostId::PulseAudio {
        return None;
    }
    let default = || host.default_output_device();
    let device = device.cloned().or_else(default)?;
    Some(StreamConfig {
        buffer_size: cpal::BufferSize::Fixed(512),
        ..device.default_output_config().ok()?.config()
    })
}

#[cfg(not(target_os = "linux"))]
fn stream_config(_device: Option<&cpal::Device>) -> Option<StreamConfig> {
    None
}

/// Samples per second of a silent device, few since nobody hears them.
pub(super) const SILENT_SAMPLE_RATE: u32 = 8000;

impl Device {
    /// Mixes the next `seconds` of a silent device. The system's device runs
    /// by itself.
    pub fn advance(&mut self, seconds: f32) {
        let Self::Silent {
            renderer: Some(renderer),
            owed,
            samples,
        } = self
        else {
            return;
        };
        *owed += f64::from(seconds) * f64::from(SILENT_SAMPLE_RATE);
        let frames = owed.floor();
        *owed -= frames;
        samples.clear();
        samples.resize(frames as usize * 2, 0.0);
        renderer.on_start_processing();
        renderer.process(samples, 2);
    }

    /// Whether the system took sound from the mixer since the last call.
    pub fn was_heard(&mut self) -> bool {
        let Self::System(backend) = self else {
            return true;
        };
        std::iter::from_fn(|| backend.pop_cpu_usage()).count() > 0
    }

    /// Whether the device went away since the last call. Kira then goes on through the
    /// system's default one.
    pub fn was_lost(&mut self) -> bool {
        let Self::System(backend) = self else {
            return false;
        };
        let mut was_lost = false;
        while let Some(error) = backend.pop_error() {
            was_lost |= matches!(
                error.kind(),
                ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated
            );
        }
        was_lost
    }
}

impl Backend for Device {
    type Settings = DeviceKind;
    type Error = Error;

    fn setup(kind: DeviceKind, buffer_size: usize) -> Result<(Self, u32), Error> {
        match kind {
            DeviceKind::System(id) => {
                let device = id.as_deref().map(find).transpose()?;
                let settings = CpalBackendSettings {
                    config: stream_config(device.as_ref()),
                    device,
                };
                CpalBackend::setup(settings, buffer_size)
                    .map(|(backend, sample_rate)| (Self::System(backend), sample_rate))
            }
            DeviceKind::Silent => Ok((
                Self::Silent {
                    renderer: None,
                    owed: 0.0,
                    samples: Vec::new(),
                },
                SILENT_SAMPLE_RATE,
            )),
        }
    }

    fn start(&mut self, renderer: Renderer) -> Result<(), Error> {
        match self {
            Self::System(backend) => backend.start(renderer),
            Self::Silent { renderer: slot, .. } => {
                *slot = Some(renderer);
                Ok(())
            }
        }
    }
}
