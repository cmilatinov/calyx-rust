use kira::backend::cpal::{CpalBackend, CpalBackendSettings, Error};
use kira::backend::{Backend, Renderer};

/// Where the mixed sound goes.
pub(super) enum Device {
    /// The system's default audio device, which its own thread feeds.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DeviceKind {
    System,
    Silent,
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
}

impl Backend for Device {
    type Settings = DeviceKind;
    type Error = Error;

    fn setup(kind: DeviceKind, buffer_size: usize) -> Result<(Self, u32), Error> {
        match kind {
            DeviceKind::System => CpalBackend::setup(CpalBackendSettings::default(), buffer_size)
                .map(|(backend, sample_rate)| (Self::System(backend), sample_rate)),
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
