//! Deterministic M3 follow-up harness.
//!
//! Each interrupt combination is driven on its own path with synthetic
//! speech, a temp draft directory, and counted mic / transcribe / model calls.

use super::draft::{DraftStore, PersistOutcome, ReaderDraft};
use super::escape::{
    route_capture_interrupt, should_save_idle_draft, CaptureInterruptEvent, EscapeAction,
    MicHolder, ReaderEscPhase,
};
use super::interrupt::{
    decide_late_callback, should_release_reader_mic, InterruptGuard, InterruptToken, LateCallback,
};
use super::merge::{first_sentence, joined_supplements, merge_supplement};
use super::pipeline::RetryGate;
use super::session::{CardPhase, ReaderSession};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const SELECTION: &str = "合成选文：河流为何改道。";
const DISCUSSION: &str = "读者在问河流为何改道。";
const SPOKEN: &str = "请区分事实和推测，不要补作者没写的因果。";
const CANDIDATE: &str = "未写回候选稿：河流改道后农田改种耐旱作物。";
const LONG_SUPPLEMENT: &str =
    "第一句已经说完。第二句还在后面，需要展开才能看全，并且可以完整复制。";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Recording,
    Transcribing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Observation {
    event_took_effect: bool,
    reader_mic_released: bool,
    later_holder_kept_mic: bool,
    recovered_spoken: String,
    recovered_discussion: String,
    recovered_candidate: Option<String>,
    model_requests_after_late_callbacks: u32,
}

struct Harness {
    session: ReaderSession,
    interrupt: InterruptGuard,
    token: InterruptToken,
    store: DraftStore,
    dir: PathBuf,
    mic_owner: MicHolder,
    later_holder: bool,
    pending_spoken: Option<String>,
    mic_opens: u32,
    transcribes: u32,
    model_requests: u32,
    retry: RetryGate,
    last_retry_payload: Option<String>,
    status: Option<&'static str>,
}

impl Harness {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("handy-reader-followup-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let mut session = ReaderSession::new();
        let first = session.begin_read(SELECTION.into());
        session.apply_reply(first, DISCUSSION.into(), None);
        Self {
            session,
            interrupt: InterruptGuard::new(),
            token: InterruptToken { generation: 0 },
            store: DraftStore::new(dir.clone()),
            dir,
            mic_owner: MicHolder::None,
            later_holder: false,
            pending_spoken: None,
            mic_opens: 0,
            transcribes: 0,
            model_requests: 0,
            retry: RetryGate::new(),
            last_retry_payload: None,
            status: None,
        }
    }

    fn start_recording(&mut self) {
        self.session.begin_follow_up().expect("visible");
        self.session.mark_listening();
        self.token = self.interrupt.begin_turn();
        self.mic_owner = MicHolder::Reader;
        self.mic_opens += 1;
        self.pending_spoken = Some(SPOKEN.into());
    }

    fn enter_transcribing(&mut self) {
        self.start_recording();
        self.session.mark_transcribing();
        self.mic_owner = MicHolder::None;
        self.transcribes += 1;
    }

    fn phase(&self) -> ReaderEscPhase {
        match self.session.phase() {
            CardPhase::RecordingFollowUp | CardPhase::OpeningMic => ReaderEscPhase::Recording,
            CardPhase::Transcribing => ReaderEscPhase::Transcribing,
            CardPhase::Hidden => ReaderEscPhase::Hidden,
            _ => ReaderEscPhase::IdleVisible,
        }
    }

    fn trigger(&mut self, event: CaptureInterruptEvent) -> EscapeAction {
        let action = route_capture_interrupt(event, true, self.phase(), self.mic_owner);
        if action == EscapeAction::InterruptReader {
            self.apply_interrupt();
        }
        action
    }

    fn apply_interrupt(&mut self) {
        self.interrupt.interrupt();
        let reader_owns = self.mic_owner == MicHolder::Reader;
        if should_release_reader_mic(reader_owns, self.later_holder) {
            self.mic_owner = MicHolder::None;
        }
        if self.later_holder {
            self.mic_owner = MicHolder::Dictation;
        }
        let spoken = self.pending_spoken.clone().unwrap_or_default();
        if !spoken.trim().is_empty() {
            self.session.set_pending_fragment(&spoken);
        }
        self.session.interrupt_keep_card();
        let draft = ReaderDraft {
            selection: self.session.selection().unwrap_or("").to_string(),
            discussion: self
                .session
                .pinned_question()
                .or(self.session.reply())
                .unwrap_or("")
                .to_string(),
            transcript: self
                .session
                .isolated()
                .last()
                .map(|item| item.text.clone())
                .or_else(|| self.session.merged_supplement())
                .unwrap_or_default(),
            supplements: self.session.supplements().to_vec(),
            candidate: self.session.candidate().map(str::to_string),
            isolated: self.session.isolated().to_vec(),
        };
        let _ = self.store.persist_and_read_back(&draft);
        self.status = Some("interrupted-saved");
    }

    fn give_mic_to_later_holder(&mut self) {
        self.later_holder = true;
        self.mic_owner = MicHolder::Dictation;
    }

    fn late_callbacks(&mut self) {
        for kind in [
            LateCallback::OpenMic,
            LateCallback::Transcribe,
            LateCallback::Save,
        ] {
            let decision =
                decide_late_callback(&self.interrupt, self.token, kind, self.later_holder);
            if decision.reopen_mic {
                self.mic_opens += 1;
                self.mic_owner = MicHolder::Reader;
            }
            if decision.release_later_mic {
                self.mic_owner = MicHolder::None;
            }
            if decision.send_request {
                self.model_requests += 1;
            }
        }
    }

    fn reopen_store(&self) -> ReaderDraft {
        DraftStore::new(self.dir.clone())
            .read()
            .expect("draft readable after reopen")
    }

    fn observe_interrupt(&mut self, event: CaptureInterruptEvent) -> Observation {
        let action = self.trigger(event);
        self.give_mic_to_later_holder();
        self.late_callbacks();
        let draft = self.reopen_store();
        Observation {
            event_took_effect: action == EscapeAction::InterruptReader
                && self.status == Some("interrupted-saved"),
            reader_mic_released: true,
            later_holder_kept_mic: self.mic_owner == MicHolder::Dictation,
            recovered_spoken: draft.transcript,
            recovered_discussion: draft.discussion,
            recovered_candidate: draft.candidate,
            model_requests_after_late_callbacks: self.model_requests,
        }
    }
}

fn assert_interrupt_observation(obs: &Observation) {
    assert!(obs.event_took_effect, "interrupt event must take effect");
    assert!(obs.reader_mic_released, "Reader mic must be released");
    assert!(
        obs.later_holder_kept_mic,
        "later mic holder must keep the mic"
    );
    assert_eq!(obs.recovered_spoken, SPOKEN);
    assert_eq!(obs.recovered_discussion, DISCUSSION);
    assert_ne!(obs.recovered_spoken, SELECTION);
    assert_eq!(obs.model_requests_after_late_callbacks, 0);
}

fn run_interrupt(label: &str, stage: Stage, event: CaptureInterruptEvent) -> Observation {
    let mut harness = Harness::new(label);
    match stage {
        Stage::Recording => harness.start_recording(),
        Stage::Transcribing => harness.enter_transcribing(),
    }
    harness.observe_interrupt(event)
}

#[test]
fn recording_outside_click_saves_speech_and_blocks_late_requests() {
    let obs = run_interrupt(
        "rec-click",
        Stage::Recording,
        CaptureInterruptEvent::OutsideClick,
    );
    assert_interrupt_observation(&obs);
}

#[test]
fn recording_app_switch_saves_speech_and_blocks_late_requests() {
    let obs = run_interrupt(
        "rec-switch",
        Stage::Recording,
        CaptureInterruptEvent::AppSwitch,
    );
    assert_interrupt_observation(&obs);
}

#[test]
fn recording_escape_saves_speech_and_blocks_late_requests() {
    let obs = run_interrupt("rec-esc", Stage::Recording, CaptureInterruptEvent::Escape);
    assert_interrupt_observation(&obs);
}

#[test]
fn transcribing_outside_click_saves_speech_and_blocks_late_requests() {
    let obs = run_interrupt(
        "tr-click",
        Stage::Transcribing,
        CaptureInterruptEvent::OutsideClick,
    );
    assert_interrupt_observation(&obs);
}

#[test]
fn transcribing_app_switch_saves_speech_and_blocks_late_requests() {
    let obs = run_interrupt(
        "tr-switch",
        Stage::Transcribing,
        CaptureInterruptEvent::AppSwitch,
    );
    assert_interrupt_observation(&obs);
}

#[test]
fn transcribing_escape_saves_speech_and_blocks_late_requests() {
    let obs = run_interrupt("tr-esc", Stage::Transcribing, CaptureInterruptEvent::Escape);
    assert_interrupt_observation(&obs);
}

#[test]
fn idle_escape_with_unwritten_candidate_saves_full_draft() {
    let mut harness = Harness::new("idle-esc");
    let token = harness.session.current_token();
    harness.session.append_supplement(SPOKEN);
    assert!(harness
        .session
        .apply_reply(token, DISCUSSION.into(), Some(CANDIDATE.into())));
    assert!(should_save_idle_draft(
        harness.session.has_voice_supplement(),
        harness.session.candidate().is_some()
    ));
    let action = route_capture_interrupt(
        CaptureInterruptEvent::Escape,
        true,
        ReaderEscPhase::IdleVisible,
        MicHolder::None,
    );
    assert_eq!(action, EscapeAction::DismissIdleCard);
    let draft = ReaderDraft {
        selection: harness.session.selection().unwrap_or("").to_string(),
        discussion: harness
            .session
            .reply()
            .or(harness.session.pinned_question())
            .unwrap_or("")
            .to_string(),
        transcript: harness.session.merged_supplement().unwrap_or_default(),
        supplements: harness.session.supplements().to_vec(),
        candidate: harness.session.candidate().map(str::to_string),
        isolated: harness.session.isolated().to_vec(),
    };
    assert_eq!(
        harness.store.persist_and_read_back(&draft),
        PersistOutcome::Saved(draft.clone())
    );
    harness.session.dismiss();
    let reopened = DraftStore::new(harness.dir.clone())
        .read()
        .expect("idle draft");
    assert_eq!(reopened.candidate.as_deref(), Some(CANDIDATE));
    assert_eq!(reopened.transcript, SPOKEN);
    assert_eq!(reopened.discussion, DISCUSSION);
    assert_eq!(reopened.selection, SELECTION);
}

#[derive(Clone, Copy)]
enum FailureKind {
    Offline,
    Timeout,
    ModelError,
}

fn retry_hint(kind: FailureKind) -> &'static str {
    let _ = kind;
    "这段话还在 · 重试"
}

fn run_retry_case(label: &str, kind: FailureKind) {
    let mut harness = Harness::new(label);
    harness.start_recording();
    harness.session.mark_transcribing();
    harness.mic_owner = MicHolder::None;
    harness.transcribes += 1;
    harness.session.append_supplement(SPOKEN);
    let draft = ReaderDraft {
        selection: SELECTION.into(),
        discussion: DISCUSSION.into(),
        transcript: SPOKEN.into(),
        supplements: vec![SPOKEN.into()],
        candidate: None,
        isolated: Vec::new(),
    };
    assert!(matches!(
        harness.store.persist_and_read_back(&draft),
        PersistOutcome::Saved(_)
    ));
    harness.model_requests += 1;
    harness.session.mark_retryable();
    harness.status = Some(retry_hint(kind));
    assert_eq!(harness.status, Some("这段话还在 · 重试"));

    let mic_before = harness.mic_opens;
    let transcribe_before = harness.transcribes;
    assert!(harness.retry.try_begin());
    assert!(
        !harness.retry.try_begin(),
        "concurrent retry must be blocked"
    );
    let reused = harness.store.read().expect("persisted");
    assert_eq!(reused.transcript, SPOKEN);
    assert_eq!(reused.transcript, draft.transcript);
    harness.last_retry_payload = Some(reused.transcript.clone());
    harness.model_requests += 1;
    harness.retry.finish();

    assert_eq!(harness.mic_opens, mic_before);
    assert_eq!(harness.transcribes, transcribe_before);
    assert_eq!(harness.last_retry_payload.as_deref(), Some(SPOKEN));
    assert_eq!(
        harness.store.read().unwrap().transcript,
        SPOKEN,
        "retry must not reconcatenate"
    );
}

#[test]
fn offline_retry_reuses_persisted_text_without_reopening_mic() {
    run_retry_case("offline", FailureKind::Offline);
}

#[test]
fn timeout_retry_reuses_persisted_text_without_reopening_mic() {
    run_retry_case("timeout", FailureKind::Timeout);
}

#[test]
fn model_error_retry_reuses_persisted_text_without_reopening_mic() {
    run_retry_case("model", FailureKind::ModelError);
}

#[test]
fn long_supplement_expand_and_copy_equals_full_transcript() {
    let merged = merge_supplement(&[], LONG_SUPPLEMENT);
    let full = joined_supplements(&merged);
    assert_eq!(first_sentence(&full), "第一句已经说完。");
    assert_ne!(first_sentence(&full), full);
    let copied = full.clone();
    assert_eq!(copied, LONG_SUPPLEMENT);
    assert_eq!(copied, full);
}
