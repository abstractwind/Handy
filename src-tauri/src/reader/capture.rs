//! Reader follow-up capture: open mic, listen, long-form timing, levels.
//!
//! There is no Reader duration cap. Natural pauses keep the session open.
//! The UI stays on "opening" until the first audio frame actually arrives.

#[cfg(test)]
pub const SAMPLE_RATE_HZ: u32 = 16_000;
/// Quiet input below this RMS is treated as no useful signal.
pub const SIGNAL_RMS: f32 = 0.012;
/// After this much listening with no useful signal, hint to check the mic.
pub const NO_SIGNAL_HINT_MS: u64 = 8_000;
/// Level falls back toward zero while the room is quiet.
pub const LEVEL_DECAY: f32 = 0.65;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapturePhase {
    Idle,
    Opening,
    Listening,
    Stopped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CaptureSnapshot {
    pub phase: CapturePhase,
    pub elapsed_ms: u64,
    pub elapsed_label: String,
    pub level: f32,
    pub heard_signal: bool,
    pub check_microphone: bool,
    pub auto_submitted: bool,
}

#[derive(Clone, Debug)]
pub struct CaptureSession {
    phase: CapturePhase,
    started_at_ms: Option<u64>,
    last_signal_at_ms: Option<u64>,
    elapsed_ms: u64,
    level: f32,
    heard_signal: bool,
    frames: u64,
}

impl Default for CaptureSession {
    fn default() -> Self {
        Self::new()
    }
}

impl CaptureSession {
    pub fn new() -> Self {
        Self {
            phase: CapturePhase::Idle,
            started_at_ms: None,
            last_signal_at_ms: None,
            elapsed_ms: 0,
            level: 0.0,
            heard_signal: false,
            frames: 0,
        }
    }

    pub fn phase(&self) -> CapturePhase {
        self.phase
    }

    #[cfg(test)]
    pub fn elapsed_ms(&self) -> u64 {
        self.elapsed_ms
    }

    #[cfg(test)]
    pub fn level(&self) -> f32 {
        self.level
    }

    /// Begin opening the microphone. The clock starts here so a slow device
    /// still counts, but the UI must not say "listening" yet.
    pub fn begin_opening(&mut self, at_ms: u64) {
        self.phase = CapturePhase::Opening;
        self.started_at_ms = Some(at_ms);
        self.last_signal_at_ms = None;
        self.elapsed_ms = 0;
        self.level = 0.0;
        self.heard_signal = false;
        self.frames = 0;
    }

    /// First real audio frame. Silence counts: readiness is not speech.
    pub fn on_first_frame(&mut self, at_ms: u64) {
        if self.phase != CapturePhase::Opening {
            return;
        }
        self.phase = CapturePhase::Listening;
        self.advance_clock(at_ms);
        self.frames = self.frames.saturating_add(1);
    }

    pub fn on_levels(&mut self, at_ms: u64, levels: &[f32]) {
        if !matches!(self.phase, CapturePhase::Opening | CapturePhase::Listening) {
            return;
        }
        if self.phase == CapturePhase::Opening {
            self.on_first_frame(at_ms);
        } else {
            self.advance_clock(at_ms);
        }
        let peak = levels
            .iter()
            .copied()
            .fold(0.0_f32, f32::max)
            .clamp(0.0, 1.0);
        if peak >= SIGNAL_RMS {
            self.level = peak;
            self.heard_signal = true;
            self.last_signal_at_ms = Some(at_ms);
        } else {
            self.level *= LEVEL_DECAY;
            if self.level < 0.01 {
                self.level = 0.0;
            }
        }
    }

    #[cfg(test)]
    pub fn on_pcm(&mut self, at_ms: u64, samples: &[f32]) {
        let rms = rms(samples);
        self.on_levels(at_ms, &[rms]);
        self.frames = self.frames.saturating_add(1);
    }

    /// Drive the clock from a synthetic or wall timestamp. Pauses never submit.
    pub fn tick(&mut self, at_ms: u64) {
        if matches!(self.phase, CapturePhase::Opening | CapturePhase::Listening) {
            self.advance_clock(at_ms);
            let quiet = self
                .last_signal_at_ms
                .is_none_or(|last| at_ms.saturating_sub(last) >= 200);
            if quiet {
                while self.level >= 0.05 {
                    self.level *= LEVEL_DECAY;
                }
                if self.level < 0.01 {
                    self.level = 0.0;
                }
            }
        }
    }

    pub fn stop(&mut self, at_ms: u64) {
        if matches!(self.phase, CapturePhase::Opening | CapturePhase::Listening) {
            self.advance_clock(at_ms);
            self.phase = CapturePhase::Stopped;
            self.level = 0.0;
        }
    }

    pub fn snapshot(&self) -> CaptureSnapshot {
        CaptureSnapshot {
            phase: self.phase,
            elapsed_ms: self.elapsed_ms,
            elapsed_label: format_elapsed(self.elapsed_ms),
            level: self.level,
            heard_signal: self.heard_signal,
            check_microphone: self.should_hint_microphone(),
            auto_submitted: false,
        }
    }

    fn should_hint_microphone(&self) -> bool {
        if self.phase != CapturePhase::Listening {
            return false;
        }
        if self.heard_signal {
            return false;
        }
        self.elapsed_ms >= NO_SIGNAL_HINT_MS
    }

    fn advance_clock(&mut self, at_ms: u64) {
        if let Some(start) = self.started_at_ms {
            self.elapsed_ms = at_ms.saturating_sub(start);
        }
    }
}

pub fn format_elapsed(elapsed_ms: u64) -> String {
    let total_secs = elapsed_ms / 1_000;
    let minutes = total_secs / 60;
    let seconds = total_secs % 60;
    format!("{minutes:02}:{seconds:02}")
}

#[cfg(test)]
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f32 = samples.iter().map(|sample| sample * sample).sum();
    (sum / samples.len() as f32).sqrt()
}

/// Reader never installs a duration cap. A caller asking for one is refused.
pub fn reader_duration_cap_ms() -> Option<u64> {
    None
}

#[cfg(test)]
pub fn samples_for_ms(ms: u64) -> usize {
    (SAMPLE_RATE_HZ as u64 * ms / 1_000) as usize
}

#[cfg(test)]
pub fn tone(ms: u64, amplitude: f32) -> Vec<f32> {
    let n = samples_for_ms(ms);
    (0..n)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE_HZ as f32;
            (t * 440.0 * std::f32::consts::TAU).sin() * amplitude
        })
        .collect()
}

#[cfg(test)]
pub fn silence(ms: u64) -> Vec<f32> {
    vec![0.0; samples_for_ms(ms)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_is_not_listening_until_the_first_frame() {
        let mut session = CaptureSession::new();
        session.begin_opening(0);
        assert_eq!(session.phase(), CapturePhase::Opening);
        session.tick(40);
        assert_eq!(session.snapshot().phase, CapturePhase::Opening);
        session.on_first_frame(80);
        assert_eq!(session.phase(), CapturePhase::Listening);
        assert_eq!(session.snapshot().elapsed_label, "00:00");
    }

    #[test]
    fn long_recording_crosses_120s_and_shows_04_12_at_252s() {
        assert_eq!(reader_duration_cap_ms(), None);
        let mut session = CaptureSession::new();
        session.begin_opening(0);
        session.on_first_frame(10);
        session.on_pcm(1_000, &tone(20, 0.2));
        session.tick(120_000);
        assert_eq!(session.phase(), CapturePhase::Listening);
        assert!(!session.snapshot().auto_submitted);
        session.tick(252_000);
        let snap = session.snapshot();
        assert_eq!(snap.phase, CapturePhase::Listening);
        assert_eq!(session.elapsed_ms(), 252_000);
        assert_eq!(snap.elapsed_ms, 252_000);
        assert_eq!(snap.elapsed_label, "04:12");
        assert!(!snap.auto_submitted);
        session.tick(300_000);
        assert_eq!(session.phase(), CapturePhase::Listening);
        assert_eq!(session.snapshot().elapsed_label, "05:00");
    }

    #[test]
    fn natural_pause_does_not_stop_or_submit() {
        let mut session = CaptureSession::new();
        session.begin_opening(0);
        session.on_pcm(5, &tone(30, 0.3));
        session.on_pcm(2_000, &silence(1_500));
        session.tick(8_000);
        let snap = session.snapshot();
        assert_eq!(snap.phase, CapturePhase::Listening);
        assert!(!snap.auto_submitted);
        assert!(snap.level < 0.05, "quiet input must let the level fall");
        session.on_pcm(8_200, &tone(30, 0.4));
        assert!(session.level() > 0.05);
        assert_eq!(session.phase(), CapturePhase::Listening);
    }

    #[test]
    fn sustained_silence_hints_to_check_the_mic_without_ending() {
        let mut session = CaptureSession::new();
        session.begin_opening(0);
        session.on_first_frame(0);
        session.on_pcm(100, &silence(50));
        session.tick(NO_SIGNAL_HINT_MS);
        let snap = session.snapshot();
        assert!(snap.check_microphone);
        assert_eq!(snap.phase, CapturePhase::Listening);
        assert!(!snap.auto_submitted);
    }

    #[test]
    fn format_elapsed_uses_minutes_and_seconds() {
        assert_eq!(format_elapsed(0), "00:00");
        assert_eq!(format_elapsed(61_000), "01:01");
        assert_eq!(format_elapsed(252_000), "04:12");
    }
}
