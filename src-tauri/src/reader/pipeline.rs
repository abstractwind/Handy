//! Save-then-request gate and retry rules for Reader follow-up.

use super::draft::{may_request_model, DraftStore, PersistOutcome, ReaderDraft};
use super::speech::{should_call_follow_up_model, FollowUpAudio};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PipelineDecision {
    SkipModelEmptySpeech,
    PersistFailed,
    Request(ReaderDraft),
}

pub fn after_local_transcript(
    store: &DraftStore,
    audio: &FollowUpAudio,
    draft: ReaderDraft,
) -> PipelineDecision {
    if !should_call_follow_up_model(audio) {
        return PipelineDecision::SkipModelEmptySpeech;
    }
    match store.persist_and_read_back(&draft) {
        PersistOutcome::Saved(saved)
            if may_request_model(&PersistOutcome::Saved(saved.clone()), true) =>
        {
            store.clear_temp_audio();
            PipelineDecision::Request(saved)
        }
        _ => PipelineDecision::PersistFailed,
    }
}

#[derive(Clone, Debug, Default)]
pub struct RetryGate {
    in_flight: bool,
}

impl RetryGate {
    pub fn new() -> Self {
        Self { in_flight: false }
    }

    pub fn try_begin(&mut self) -> bool {
        if self.in_flight {
            return false;
        }
        self.in_flight = true;
        true
    }

    pub fn finish(&mut self) {
        self.in_flight = false;
    }
}

pub fn retry_uses_saved_text(saved: &ReaderDraft, incoming_spoken: Option<&str>) -> bool {
    incoming_spoken.is_none() && !saved.transcript.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::super::speech::FollowUpAudio;
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("handy-reader-pipe-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn valid_audio() -> FollowUpAudio {
        FollowUpAudio {
            transcript: "请区分事实和推测。".into(),
            digital_silence: false,
            no_speech: false,
        }
    }

    fn draft() -> ReaderDraft {
        ReaderDraft {
            selection: "合成选文".into(),
            discussion: "首答问题".into(),
            transcript: "请区分事实和推测。".into(),
            supplements: vec!["请区分事实和推测。".into()],
            candidate: None,
            isolated: Vec::new(),
        }
    }

    #[test]
    fn valid_speech_is_saved_and_read_back_before_request() {
        let store = DraftStore::new(temp_dir("ok"));
        store.write_temp_audio(&[0.0, 0.2, 0.0]).unwrap();
        match after_local_transcript(&store, &valid_audio(), draft()) {
            PipelineDecision::Request(saved) => {
                assert_eq!(saved.transcript, "请区分事实和推测。");
                assert!(!store.temp_audio_exists());
            }
            other => panic!("expected request, got {other:?}"),
        }
    }

    #[test]
    fn persist_failure_makes_zero_requests() {
        let blocker = temp_dir("fail");
        let file_as_dir = blocker.join("blocked");
        fs::write(&file_as_dir, b"x").unwrap();
        let store = DraftStore::new(file_as_dir);
        assert_eq!(
            after_local_transcript(&store, &valid_audio(), draft()),
            PipelineDecision::PersistFailed
        );
    }

    #[test]
    fn silence_keeps_the_m2_zero_request_guard() {
        let store = DraftStore::new(temp_dir("silent"));
        let audio = FollowUpAudio {
            transcript: String::new(),
            digital_silence: true,
            no_speech: true,
        };
        assert_eq!(
            after_local_transcript(&store, &audio, draft()),
            PipelineDecision::SkipModelEmptySpeech
        );
    }

    #[test]
    fn retry_reuses_saved_text_and_blocks_a_second_submit() {
        let saved = draft();
        assert!(retry_uses_saved_text(&saved, None));
        assert!(!retry_uses_saved_text(&saved, Some("新口述")));
        let mut gate = RetryGate::new();
        assert!(gate.try_begin());
        assert!(!gate.try_begin());
        gate.finish();
        assert!(gate.try_begin());
    }
}
