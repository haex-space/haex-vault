//! Reads the checked-in 16 kHz mono WAV fixtures for tests (spec 008 STT, spec 066 pause
//! detection) and the platform probe (spec 066, T005).

#[cfg(test)]
use std::io::Read;
#[cfg(test)]
use std::path::Path;
#[cfg(test)]
pub(crate) use test_support::read_fixture_wav;

/// [`read_fixture_wav`] for bytes already in memory (the platform probe builds its sample in).
pub(crate) fn decode_fixture_wav(bytes: &[u8]) -> Vec<f32> {
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");

    let mut pos = 12;
    let mut data: Option<&[u8]> = None;
    while pos + 8 <= bytes.len() {
        let chunk_id = &bytes[pos..pos + 4];
        let size: [u8; 4] = bytes[pos + 4..pos + 8]
            .try_into()
            .expect("the range is four bytes long");
        let chunk_size = u32::from_le_bytes(size) as usize;
        let body_start = pos + 8;
        if chunk_id == b"data" {
            data = Some(&bytes[body_start..body_start + chunk_size]);
            break;
        }
        // Chunks are padded to an even number of bytes.
        pos = body_start + chunk_size + (chunk_size % 2);
    }
    let data = data.expect("fixture wav has no data chunk");
    data.as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b) as f32 / i16::MAX as f32)
        .collect()
}

#[cfg(test)]
#[path = "fixture_wav_test_support.rs"]
mod test_support;
