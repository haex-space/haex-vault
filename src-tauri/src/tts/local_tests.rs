//! Spec 066 T023/T026: sentence-wise synthesis into the mixer, stopping, and closing.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use super::local::{
    speakable_text, Engine, LanguageVoice, LanguageVoices, Passage, PocketModel, Reference,
    Sentence, Speaker, SpeechOut, MAX_REFERENCE_LEN, RATE_DEFAULT,
};
use super::TtsError;
use crate::audio::mixer::{mixer, MixerInput, MixerRender};
use crate::vault_gate::{DrainOutcome, VaultGate};

#[path = "local_pacing_tests.rs"]
mod pacing;
#[path = "local_reports_tests.rs"]
mod reports;
#[path = "local_speaking_tests.rs"]
mod speaking;

const ENGINE_RATE: u32 = 16_000;
const MIXER_RATE: u32 = 48_000;
const WAIT: Duration = Duration::from_secs(5);

/// Speaks every sentence as 10 ms per character, with optional synchronization at synthesis
/// and the final sample-rate lookup before queueing.
struct FakeEngine {
    generating: Option<(mpsc::Sender<()>, Mutex<mpsc::Receiver<()>>)>,
    before_queue: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
    calls: AtomicUsize,
}

impl FakeEngine {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            generating: None,
            before_queue: Mutex::new(None),
            calls: AtomicUsize::new(0),
        })
    }
}

impl Engine for FakeEngine {
    fn sample_rate(&self) -> u32 {
        if let Some((entered, release)) = self.before_queue.lock().expect("queue hook").take() {
            entered.send(()).expect("notify queue hook");
            release.recv_timeout(WAIT).expect("release queue hook");
        }
        ENGINE_RATE
    }

    fn generate(&self, text: &str, _: &Reference, _: f32) -> Result<Vec<f32>, TtsError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let Some((entered, release)) = &self.generating {
            entered.send(()).expect("notify synthesis");
            release
                .lock()
                .expect("synthesis hook")
                .recv_timeout(WAIT)
                .expect("release synthesis");
        }
        let level: f32 = text.parse().map_err(|_| TtsError::Failed {
            reason: "not a level".to_owned(),
        })?;
        Ok(vec![level; text.len() * ENGINE_RATE as usize / 100])
    }
}

struct Rig {
    speaker: Speaker,
    render: MixerRender,
    input: Arc<MixerInput>,
    gate: VaultGate,
    _runtime: tokio::runtime::Runtime,
}

fn rig() -> Rig {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let gate = VaultGate::with_runtime(runtime.handle().clone());
    let (input, render) = mixer(MIXER_RATE);
    let input = Arc::new(input);
    let out: Arc<dyn SpeechOut> = Arc::clone(&input) as Arc<dyn SpeechOut>;
    let speaker = Speaker::start(&gate, out).expect("speaker starts");
    Rig {
        speaker,
        render,
        input,
        gate,
        _runtime: runtime,
    }
}

fn sentence(engine: &Arc<FakeEngine>, level: &str) -> Sentence {
    Sentence {
        text: level.to_owned(),
        engine: Arc::clone(engine) as Arc<dyn Engine>,
        reference: Arc::new(Reference {
            samples: vec![0.0; 160],
            sample_rate: ENGINE_RATE,
            language: "de".to_owned(),
        }),
        rate: RATE_DEFAULT,
        reserve: None,
        speech: None,
        meter: None,
        reserve_notice: None,
        passage: None,
    }
}

/// Renders until `count` non-silent samples came out or `WAIT` passes; returns them.
fn render_until(render: &mut MixerRender, count: usize) -> Vec<f32> {
    let deadline = Instant::now() + WAIT;
    let mut heard = Vec::new();
    let mut block = vec![0.0; 1024];
    while heard.len() < count && Instant::now() < deadline {
        render.render(&mut block);
        heard.extend(block.iter().copied().filter(|s| *s != 0.0));
        if block.iter().all(|s| *s == 0.0) {
            std::thread::yield_now();
        }
    }
    heard
}

fn reporting_rig() -> (Rig, mpsc::Receiver<u64>) {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let gate = VaultGate::with_runtime(runtime.handle().clone());
    let (input, render) = mixer(MIXER_RATE);
    let input = Arc::new(input);
    let out: Arc<dyn SpeechOut> = Arc::clone(&input) as Arc<dyn SpeechOut>;
    let (report, played) = mpsc::channel();
    let report = Mutex::new(report);
    let speaker = Speaker::start_reporting(
        &gate,
        out,
        Arc::new(move |ticket| {
            let _ = report.lock().expect("report").send(ticket);
        }),
    )
    .expect("speaker starts");
    (
        Rig {
            speaker,
            render,
            input,
            gate,
            _runtime: runtime,
        },
        played,
    )
}

/// Hands out the English voice of `engine`, and nothing for any other language.
struct EnglishOnly(Arc<FakeEngine>);

impl LanguageVoices for EnglishOnly {
    fn voice(&self, language: &str) -> Option<Arc<LanguageVoice>> {
        (language == "en").then(|| {
            Arc::new(LanguageVoice {
                engine: Arc::clone(&self.0) as Arc<dyn Engine>,
                reserve: None,
                reference: Arc::new(Reference {
                    samples: vec![0.0; 160],
                    sample_rate: ENGINE_RATE,
                    language: "en".to_owned(),
                }),
                speech: None,
            })
        })
    }
}
