//! Where the microphone signal of a stream comes from and where its output goes (spec 066,
//! research R2). On a device both are the sound card; tests and e2e runs (feature `e2e-audio`)
//! read a WAV script and record the mixer's output instead.

/// What [`Source::read`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    /// Samples were appended.
    Data,
    /// Nothing yet; ask again shortly.
    Idle,
    /// The source has ended and gives nothing more.
    Ended,
}

/// A 16 kHz mono microphone signal.
pub trait Source: Send {
    /// Appends the next samples to `out`.
    fn read(&mut self, out: &mut Vec<f32>) -> Read;
}

/// Takes the mono output of the mixer instead of a speaker.
pub trait Sink: Send {
    fn write(&mut self, samples: &[f32]);
}

#[cfg(any(test, feature = "e2e-audio"))]
pub use script::{RecordingSink, Step, WavScript};

#[cfg(any(test, feature = "e2e-audio"))]
#[path = "source_test_script.rs"]
mod script;
