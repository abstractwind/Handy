//! Local Reader drafts. Persist selection, discussion, and transcript
//! before any post-process request. Audio stays on disk only as a temp
//! recovery file and is deleted after a successful read-back.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReaderDraft {
    pub selection: String,
    pub discussion: String,
    pub transcript: String,
    pub supplements: Vec<String>,
    #[serde(default)]
    pub candidate: Option<String>,
    #[serde(default)]
    pub isolated: Vec<super::isolate::IsolatedFragment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PersistOutcome {
    Saved(ReaderDraft),
    Failed,
}

#[derive(Clone, Copy, Debug)]
pub struct CapacityLimits {
    pub draft_max_count: usize,
    pub draft_max_bytes: u64,
    pub tombstone_max_count: usize,
    pub tombstone_max_bytes: u64,
}

impl CapacityLimits {
    pub fn production() -> Self {
        Self {
            draft_max_count: super::recover::DRAFT_MAX_COUNT,
            draft_max_bytes: super::recover::DRAFT_MAX_BYTES,
            tombstone_max_count: super::recover::TOMBSTONE_MAX_COUNT,
            tombstone_max_bytes: super::recover::TOMBSTONE_MAX_BYTES,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DraftStore {
    dir: PathBuf,
    now_override_ms: Option<u64>,
    capacity_override: Option<CapacityLimits>,
    active_round_id: Option<String>,
}

impl DraftStore {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            now_override_ms: None,
            capacity_override: None,
            active_round_id: None,
        }
    }

    pub fn active_round_id(&self) -> Option<&str> {
        self.active_round_id.as_deref()
    }

    pub fn set_active_round_id(&mut self, id: Option<String>) {
        self.active_round_id = id.filter(|value| !value.is_empty());
    }

    #[cfg(test)]
    pub fn with_active_round(mut self, id: impl Into<String>) -> Self {
        self.set_active_round_id(Some(id.into()));
        self
    }

    pub fn capacity(&self) -> CapacityLimits {
        self.capacity_override
            .unwrap_or_else(CapacityLimits::production)
    }

    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    pub fn now_ms(&self) -> u64 {
        self.now_override_ms.unwrap_or_else(super::recover::now_ms)
    }

    #[cfg(test)]
    pub fn with_now(mut self, now_ms: u64) -> Self {
        self.now_override_ms = Some(now_ms);
        self
    }

    #[cfg(test)]
    pub fn with_capacity(mut self, limits: CapacityLimits) -> Self {
        self.capacity_override = Some(limits);
        self
    }

    pub fn draft_path(&self) -> PathBuf {
        self.dir.join("current.json")
    }

    pub fn temp_audio_path(&self) -> PathBuf {
        self.dir.join("pending.wav")
    }

    pub fn persist_and_read_back(&self, draft: &ReaderDraft) -> PersistOutcome {
        if fs::create_dir_all(&self.dir).is_err() {
            return PersistOutcome::Failed;
        }
        let path = self.draft_path();
        let tmp = self.dir.join("current.json.tmp");
        let Ok(bytes) = serde_json::to_vec_pretty(draft) else {
            return PersistOutcome::Failed;
        };
        if fs::write(&tmp, &bytes).is_err() {
            return PersistOutcome::Failed;
        }
        if fs::rename(&tmp, &path).is_err() {
            let _ = fs::remove_file(&tmp);
            return PersistOutcome::Failed;
        }
        match self.read() {
            Some(loaded) if loaded == *draft => PersistOutcome::Saved(loaded),
            _ => PersistOutcome::Failed,
        }
    }

    pub fn read(&self) -> Option<ReaderDraft> {
        let bytes = fs::read(self.draft_path()).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub fn write_temp_audio(&self, samples: &[f32]) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        let path = self.temp_audio_path();
        crate::audio_toolkit::save_wav_file(&path, samples)
            .map_err(|e| io::Error::other(e.to_string()))?;
        Ok(path)
    }

    pub fn clear_temp_audio(&self) {
        let _ = fs::remove_file(self.temp_audio_path());
    }

    #[cfg(test)]
    pub fn temp_audio_exists(&self) -> bool {
        self.temp_audio_path().exists()
    }

    #[cfg(test)]
    pub fn write_round_audio_for_test(&self, id: &str, samples: &[f32]) -> io::Result<PathBuf> {
        if super::recover::write_round_audio(self, id, samples) {
            Ok(super::recover::round_audio_path(self.dir(), id))
        } else {
            Err(io::Error::other("round audio write failed"))
        }
    }
}

/// A request may leave the machine only after a successful read-back.
pub fn may_request_model(outcome: &PersistOutcome, speech_valid: bool) -> bool {
    speech_valid && matches!(outcome, PersistOutcome::Saved(_))
}

#[cfg(test)]
pub fn retry_payload(store: &DraftStore) -> Option<ReaderDraft> {
    store.read()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("handy-reader-draft-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_draft() -> ReaderDraft {
        ReaderDraft {
            selection: "合成选文：河流改道。".into(),
            discussion: "这段在问什么？".into(),
            transcript: "请区分事实和推测。".into(),
            supplements: vec!["请区分事实和推测。".into()],
            candidate: None,
            isolated: Vec::new(),
        }
    }

    #[test]
    fn persist_then_read_back_before_any_request() {
        let store = DraftStore::new(temp_dir("ok"));
        let draft = sample_draft();
        let outcome = store.persist_and_read_back(&draft);
        assert_eq!(outcome, PersistOutcome::Saved(draft.clone()));
        assert!(may_request_model(&outcome, true));
        assert_eq!(store.read(), Some(draft));
    }

    #[test]
    fn persist_failure_blocks_the_model_request() {
        let blocker = temp_dir("fail");
        let file_as_dir = blocker.join("not-a-dir");
        fs::write(&file_as_dir, b"x").unwrap();
        let store = DraftStore::new(file_as_dir);
        let outcome = store.persist_and_read_back(&sample_draft());
        assert_eq!(outcome, PersistOutcome::Failed);
        assert!(!may_request_model(&outcome, true));
        assert!(store.read().is_none());
    }

    #[test]
    fn blank_speech_never_requests_even_if_a_draft_exists() {
        let store = DraftStore::new(temp_dir("blank"));
        let outcome = store.persist_and_read_back(&sample_draft());
        assert!(!may_request_model(&outcome, false));
    }

    #[test]
    fn successful_persist_clears_temp_audio() {
        let store = DraftStore::new(temp_dir("audio"));
        store
            .write_temp_audio(&[0.0, 0.1, -0.1, 0.0])
            .expect("temp wav");
        assert!(store.temp_audio_exists());
        let outcome = store.persist_and_read_back(&sample_draft());
        assert!(matches!(outcome, PersistOutcome::Saved(_)));
        store.clear_temp_audio();
        assert!(!store.temp_audio_exists());
    }

    #[test]
    fn retry_reuses_the_persisted_transcript() {
        let store = DraftStore::new(temp_dir("retry"));
        let draft = sample_draft();
        store.persist_and_read_back(&draft);
        let reused = retry_payload(&store).expect("draft");
        assert_eq!(reused.transcript, draft.transcript);
        assert_eq!(reused.selection, draft.selection);
        assert_eq!(reused.discussion, draft.discussion);
    }
}
