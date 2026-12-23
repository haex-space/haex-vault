//! Where synthesized speech goes and how it is fed to the mixer without blocking.

use super::{PlaybackBatch, POLL};
use crate::audio::mixer::MixerInput;
use crate::audio::stream::AudioStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Where synthesized speech goes: the mixer of a running stream, or a bare mixer in tests.
pub trait SpeechOut: Send + Sync {
    fn mixer(&self) -> &MixerInput;
}

impl SpeechOut for AudioStream {
    fn mixer(&self) -> &MixerInput {
        AudioStream::mixer(self)
    }
}

impl SpeechOut for MixerInput {
    fn mixer(&self) -> &MixerInput {
        self
    }
}

/// Feeds synthesized audio to the mixer in order without making the synthesis worker wait for
/// room in the mixer's bounded queue.
pub(super) fn feed_speech(
    receiver: Receiver<PlaybackBatch>,
    out: Arc<dyn SpeechOut>,
    generation: Arc<AtomicU64>,
    closing: CancellationToken,
    failed: Sender<(u64, u64)>,
) {
    loop {
        if closing.is_cancelled() {
            return;
        }
        match receiver.recv_timeout(POLL) {
            Ok(batch) => {
                if batch.generation != generation.load(Ordering::Acquire) {
                    continue;
                }
                let mixer = out.mixer();
                let batch_generation = batch.generation;
                let queued = mixer.queue_speech_at_epoch(
                    &batch.samples,
                    batch.mixer_epoch,
                    batch.ticket,
                    || {
                        closing.is_cancelled()
                            || batch_generation != generation.load(Ordering::Acquire)
                    },
                );
                if !queued {
                    let _ = failed.send((batch.ticket, batch.generation));
                }
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
