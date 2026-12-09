//! What only the tests need of `fixture_wav`: helpers that are no part of the app.

use super::*;

/// Minimal RIFF/WAVE chunk walker for the checked-in fixtures only — reads 16-bit PCM straight
/// into normalized `f32`. Not a general decoder: the fixtures are already 16 kHz mono
/// (`stt::SAMPLE_RATE_HZ`), so this deliberately does not exercise resampling/downmixing (that is
/// `audio::`'s job, tested there against synthetic buffers instead, T006).
pub(crate) fn read_fixture_wav(path: &Path) -> Vec<f32> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    decode_fixture_wav(&bytes)
}
