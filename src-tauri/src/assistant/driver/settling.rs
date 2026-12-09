//! Starts listening or closes the audio once haex is quiet, and stops a listener.

use super::super::conversation::{Effect, Event, Mode, Phase};
use super::super::tones::ToneId;
use super::{Core, EchoMode, Ports, StateWire, RECENT_SENTENCES};
use std::time::Instant;

impl Core {
    pub(super) fn stop_listener(&mut self, ports: &mut dyn Ports) {
        if self.listener != 0 {
            ports.stop_listening();
            self.listener = 0;
        }
    }

    /// Keeps the last [`RECENT_SENTENCES`] sentences haex said (FR-016 echo check).
    pub(super) fn remember(&mut self, sentence: &str) {
        self.recent.push(sentence.to_owned());
        if self.recent.len() > RECENT_SENTENCES {
            self.recent.remove(0);
        }
    }

    /// Whether haex waits for the wake word now: "bereit", or with an open question and nobody
    /// listening (FR-011, FR-040); not muted or paused.
    pub(super) fn waits_for_wake_word(&self) -> bool {
        let phase = self.state.phase();
        let waiting = phase == Phase::Ready
            || (phase == Phase::AwaitingAnswer && self.listener == 0 && !self.listen_wanted);
        self.open && self.wake_word && waiting && !self.state.muted() && !self.state.paused()
    }

    pub(super) fn quiet(&self, now: Instant) -> bool {
        self.played >= self.said && now >= self.tones_until
    }

    /// Starts listening or closes the audio once haex is quiet, and publishes a changed state.
    pub(super) fn settle(&mut self, now: Instant, ports: &mut dyn Ports) {
        if self.open && self.quiet(now) {
            if self.listen_wanted {
                self.listen_wanted = false;
                self.listeners += 1;
                self.listener = self.listeners;
                if std::mem::take(&mut self.preroll_next) {
                    ports.listen_after_barge_in(self.listener);
                } else {
                    ports.listen(self.listener);
                }
            } else if self.close_when_quiet
                && self.state.conversation.is_none()
                && self.wake_word
                && self.state.mode != Mode::Off
            {
                // With the wake word, haex waits for the next conversation.
                self.close_when_quiet = false;
            } else if self.close_when_quiet && self.state.conversation.is_none() {
                self.close_when_quiet = false;
                // After a pause the conversation-end tone has said it all: no mode tone too.
                for effect in self.state.handle(Event::SwitchOff, now) {
                    if effect != Effect::Tone(ToneId::ModeOff) {
                        self.apply(effect, now, ports);
                    }
                }
                self.close(ports);
            }
        }
        // While haex speaks over a stream that cancels its echo, a watcher waits for the user.
        let watch = self.open && self.barge_in && self.state.phase() == Phase::Speaking;
        if watch && self.watcher == 0 {
            self.watchers += 1;
            self.watcher = self.watchers;
            ports.watch_barge_in(self.watcher);
        } else if !watch && self.watcher != 0 {
            self.watcher = 0;
            ports.stop_watching();
        }
        // While haex is "bereit", or waits for the answer to an open question, the wake word
        // watcher runs (FR-011, FR-040).
        // It starts once haex is quiet, so it never hears haex's own tones and goodbye.
        let wake = self.waits_for_wake_word() && self.quiet(now) && !self.close_when_quiet;
        if wake && self.wake_watcher == 0 {
            self.wake_watchers += 1;
            self.wake_watcher = self.wake_watchers;
            ports.watch_wake_word(self.wake_watcher);
        } else if !self.waits_for_wake_word() && self.wake_watcher != 0 {
            self.wake_watcher = 0;
            ports.stop_wake_word();
        }
        let mut wire = StateWire::of(&self.state);
        if self.barge_in {
            wire.echo_mode = EchoMode::Full;
        }
        if self.published.as_ref() != Some(&wire) {
            ports.publish(&wire);
            self.published = Some(wire);
        }
    }

    pub(super) fn close(&mut self, ports: &mut dyn Ports) {
        self.stop_listener(ports);
        if self.watcher != 0 {
            self.watcher = 0;
            ports.stop_watching();
        }
        if self.wake_watcher != 0 {
            self.wake_watcher = 0;
            ports.stop_wake_word();
        }
        self.listen_wanted = false;
        self.close_when_quiet = false;
        self.speak_answer = false;
        if self.open {
            self.open = false;
            ports.close_audio();
        }
    }
}
