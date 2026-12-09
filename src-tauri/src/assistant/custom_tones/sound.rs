//! Own tones as audio: decoding any file to mono samples, trimming and levelling them, and encoding or decoding the stored WAV.

use super::{ImportProblem, FADE, MAX_DECODE, MAX_RATE, SILENCE, TARGET_PEAK};
use crate::audio::resample::resample_linear;
use std::io::Cursor;
use std::time::Duration;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as DecodeError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Mono samples at a rate.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

impl Sound {
    pub fn duration(&self) -> Duration {
        Duration::from_secs_f64(self.samples.len() as f64 / f64::from(self.sample_rate.max(1)))
    }
}

/// Reads any audio file symphonia knows and mixes it to mono. `extension` helps the probe.
pub fn decode(
    bytes: Vec<u8>,
    extension: Option<&str>,
) -> std::result::Result<Sound, ImportProblem> {
    let source = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = extension {
        hint.with_extension(extension);
    }
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            source,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|_| ImportProblem::Unsupported)?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or(ImportProblem::Unsupported)?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|_| ImportProblem::Unsupported)?;
    let mut sample_rate = track.codec_params.sample_rate.unwrap_or(0);
    let mut mono = Vec::new();
    // Ends at the end of the stream, or where a stream breaks off: what was read stays.
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(DecodeError::DecodeError(_)) => continue,
            Err(_) => break,
        };
        let spec = *decoded.spec();
        sample_rate = spec.rate;
        let channels = spec.channels.count().max(1);
        let mut buffer = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buffer.copy_interleaved_ref(decoded);
        mono.extend(
            buffer
                .samples()
                .chunks(channels)
                .map(|frame| frame.iter().sum::<f32>() / channels as f32),
        );
        if mono.len() as f64 > MAX_DECODE.as_secs_f64() * f64::from(sample_rate) {
            break;
        }
    }
    if mono.is_empty() || sample_rate == 0 {
        return Err(ImportProblem::Unsupported);
    }
    Ok(Sound {
        samples: mono,
        sample_rate,
    })
}

/// Trims silence at both ends, holds the length to `max`, lowers the rate to [`MAX_RATE`],
/// matches the peak to [`TARGET_PEAK`] and fades both ends.
pub fn prepare(sound: Sound, max: Duration) -> std::result::Result<Sound, ImportProblem> {
    let loud = |s: &f32| s.abs() >= SILENCE;
    let start = sound
        .samples
        .iter()
        .position(loud)
        .ok_or(ImportProblem::Silent)?;
    let end = sound
        .samples
        .iter()
        .rposition(loud)
        .map_or(start, |i| i + 1);
    let mut trimmed = Sound {
        samples: sound.samples[start..end].to_vec(),
        sample_rate: sound.sample_rate,
    };
    if trimmed.duration() > max {
        return Err(ImportProblem::TooLong);
    }
    if trimmed.sample_rate > MAX_RATE {
        trimmed.samples = resample_linear(&trimmed.samples, trimmed.sample_rate, MAX_RATE);
        trimmed.sample_rate = MAX_RATE;
    }
    let peak = trimmed
        .samples
        .iter()
        .fold(0.0f32, |peak, s| peak.max(s.abs()));
    let gain = TARGET_PEAK / peak;
    let fade = ((FADE.as_secs_f64() * f64::from(trimmed.sample_rate)) as usize)
        .min(trimmed.samples.len() / 2)
        .max(1);
    let last = trimmed.samples.len().saturating_sub(1);
    for (i, sample) in trimmed.samples.iter_mut().enumerate() {
        let edge = i.min(last - i);
        let ramp = (edge as f32 / fade as f32).min(1.0);
        *sample *= gain * ramp;
    }
    Ok(trimmed)
}

/// A prepared sound as a 16-bit mono WAV.
pub fn encode_wav(sound: &Sound) -> Vec<u8> {
    let data_len = (sound.samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sound.sample_rate.to_le_bytes());
    out.extend_from_slice(&(sound.sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for sample in &sound.samples {
        let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

/// A stored sound back as samples.
pub fn decode_stored(wav: &[u8]) -> std::result::Result<Sound, ImportProblem> {
    let pcm = crate::tts::voices::decode_wav(wav).map_err(|_| ImportProblem::Unsupported)?;
    let channels = usize::from(pcm.channels.max(1));
    Ok(Sound {
        samples: pcm
            .samples
            .chunks(channels)
            .map(|frame| frame.iter().sum::<f32>() / channels as f32)
            .collect(),
        sample_rate: pcm.sample_rate,
    })
}
