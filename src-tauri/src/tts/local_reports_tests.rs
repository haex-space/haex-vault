//! Reporting spoken sentences to the caller and to the meter.

use super::*;

#[test]
fn every_sentence_is_reported_in_order_once_it_has_sounded() {
    let (rig, played) = reporting_rig();
    let engine = FakeEngine::new();
    let started = Instant::now();
    let tickets = [
        rig.speaker.speak(sentence(&engine, "0.25")),
        rig.speaker.speak(sentence(&engine, "not a level")),
        rig.speaker.speak(sentence(&engine, "0.5")),
    ];
    assert_eq!(tickets, [1, 2, 3]);
    let reported: Vec<u64> = (0..3)
        .map(|_| played.recv_timeout(WAIT).expect("reported"))
        .collect();
    assert_eq!(reported, [1, 2, 3], "a failed sentence is reported too");
    // "0.25" and "0.5" sound for 40 ms and 30 ms.
    assert!(started.elapsed() >= Duration::from_millis(70));
}

#[test]
fn a_stop_reports_what_it_silenced_at_once() {
    let (rig, played) = reporting_rig();
    // Only the renderer moves out: the rest of the rig drops speaker first, runtime last.
    let mut render = rig.render;
    let speaker = &rig.speaker;
    // Plays like a device: the mixer drops stopped speech only while it renders.
    let playing = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let still_playing = Arc::clone(&playing);
    let device = std::thread::spawn(move || {
        let mut block = vec![0.0; 1024];
        while still_playing.load(Ordering::Acquire) {
            render.render(&mut block);
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let engine = FakeEngine::new();
    // 300 characters: three seconds of speech each.
    let long = format!("0.5{}", "0".repeat(297));
    speaker.speak(sentence(&engine, &long));
    speaker.speak(sentence(&engine, &long));
    std::thread::sleep(Duration::from_millis(200));
    let stopped = Instant::now();
    speaker.stop();
    assert_eq!(played.recv_timeout(WAIT).expect("first"), 1);
    assert_eq!(played.recv_timeout(WAIT).expect("second"), 2);
    assert!(
        stopped.elapsed() < Duration::from_secs(1),
        "not after the three seconds the speech would have lasted"
    );

    // Speech after the stop is timed from now, not behind the silenced sentences.
    let again = Instant::now();
    assert_eq!(speaker.speak(sentence(&engine, "0.25")), 3);
    assert_eq!(played.recv_timeout(WAIT).expect("third"), 3);
    assert!(again.elapsed() < Duration::from_secs(1));
    playing.store(false, Ordering::Release);
    device.join().expect("device thread");
}

#[test]
fn sherpa_reads_every_reference_a_voice_keeps() {
    // An own voice keeps up to 30 s ending on a pause; sherpa would cut it at 10 s, mid-word.
    let len: f64 = MAX_REFERENCE_LEN.parse().expect("a number");
    assert!((len - super::super::clone::MAX_REFERENCE_SECS).abs() < 1e-9);
}

/// Spec 081 T034: every sentence the speaker spoke reaches the meter before it is reported as
/// played, so the assistant can close the answer then; one write per answer.
#[test]
fn the_meter_gets_every_spoken_sentence() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let gate = VaultGate::with_runtime(runtime.handle().clone());
    let (input, mut render) = mixer(MIXER_RATE);
    let out: Arc<dyn SpeechOut> = Arc::new(input);
    let dir = tempfile::tempdir().expect("dir");
    let meter = Arc::new(super::super::speed::Meter::new(dir.path(), "cpu"));
    let (played, reports) = mpsc::channel();
    let played = Mutex::new(played);
    let report_meter = Arc::clone(&meter);
    let speaker = Speaker::start_reporting(
        &gate,
        out,
        Arc::new(move |ticket| {
            let _ = played
                .lock()
                .expect("played")
                .send((ticket, report_meter.pending_sentences()));
        }),
    )
    .expect("speaker starts");
    let engine = FakeEngine::new();
    for level in ["0.25", "0.5", "0.75"] {
        let mut measured = sentence(&engine, level);
        measured.meter = Some(Arc::clone(&meter));
        speaker.speak(measured);
    }
    render_until(&mut render, (4 + 3 + 4) * MIXER_RATE as usize / 100);
    for expected in 1..=3 {
        let (ticket, count) = reports.recv_timeout(WAIT).expect("played");
        assert_eq!(ticket, expected);
        assert!(count >= expected as usize, "report {expected} saw {count}");
    }
    meter.answer_over();
    let run = super::super::speed::of_model(dir.path(), "cpu");
    assert_eq!(run.sentences.len(), 3);
    // 10 ms per character: 0.04 s, 0.03 s and 0.04 s of audio.
    let audio: f64 = run.sentences.iter().map(|s| s.parts[0][1]).sum();
    assert!((audio - 0.11).abs() < 1e-6, "{audio}");
}
