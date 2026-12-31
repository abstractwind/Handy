//! M4.1 follow-up evidence for stop-send, Esc, and app-switch paths.
//!
//! Synthetic markers only. The mock service records the full prompt payload
//! and never calls a real model.

use super::draft::{DraftStore, ReaderDraft};
use super::escape::{
    route_capture_interrupt, CaptureInterruptEvent, EscapeAction, MicHolder, ReaderEscPhase,
};
use super::interrupt::{decide_late_callback, InterruptGuard, InterruptToken, LateCallback};
use super::isolate::outbound_contains_isolated;
use super::prompt::follow_up_user_prompt_with_context;
use super::recover::{get_record, persist_round};
use super::session::{CardPhase, ReaderSession, RestoreDraft};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const SELECTION: &str = "合成选文：河流为何改道。";
const FIRST_REPLY: &str = "核心是河流为何改道。";
const MARK_TRANSCRIBE_STOP: &str = "MARK_TX_STOP_A7";
const MARK_TRANSCRIBE_ESC: &str = "MARK_TX_ESC_B3";
const MARK_TRANSCRIBE_BLUR: &str = "MARK_TX_BLUR_C9";
const MARK_WAIT_STOP: &str = "MARK_WAIT_STOP_D2";
const MARK_WAIT_ESC: &str = "MARK_WAIT_ESC_E5";
const MARK_WAIT_BLUR: &str = "MARK_WAIT_BLUR_F8";
const MARK_ISO_ONE: &str = "MARK_ISO_ONE_G1";
const MARK_ISO_TWO: &str = "MARK_ISO_TWO_H4";
const MARK_NEW_SPEECH: &str = "MARK_NEW_SPEECH_J6";
const MARK_MERGE_ONE: &str = "MARK_MERGE_ONE_K2";
const MARK_MERGE_TWO: &str = "MARK_MERGE_TWO_L7";
const LATE_REPLY: &str = "LATE_MODEL_REPLY_SHOULD_DROP";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Transcribing,
    WaitingReply,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StopKind {
    ClickStopSend,
    Escape,
    AppSwitch,
}

#[derive(Clone, Debug)]
struct MockService {
    payloads: Vec<String>,
}

impl MockService {
    fn new() -> Self {
        Self {
            payloads: Vec::new(),
        }
    }

    fn send(&mut self, payload: String) {
        self.payloads.push(payload);
    }

    fn requests(&self) -> u32 {
        self.payloads.len() as u32
    }

    fn last(&self) -> Option<&str> {
        self.payloads.last().map(String::as_str)
    }
}

struct Harness {
    session: ReaderSession,
    interrupt: InterruptGuard,
    token: InterruptToken,
    store: DraftStore,
    dir: PathBuf,
    mock: MockService,
    request_already_sent: bool,
    late_reply_applied: bool,
    in_flight_token: super::session::RoundToken,
}

#[derive(Clone, Debug)]
struct Observation {
    requests: u32,
    marker_in_any_payload: bool,
    late_result_changed_round: bool,
    recovered_from_card: bool,
    recovered_from_draft: bool,
    isolated_count: usize,
    phase_visible: bool,
}

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("handy-reader-m41-followup-{label}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn session_draft(session: &ReaderSession) -> ReaderDraft {
    ReaderDraft {
        selection: session.selection().unwrap_or("").to_string(),
        discussion: session
            .reply()
            .or(session.pinned_question())
            .unwrap_or("")
            .to_string(),
        transcript: session
            .merged_supplement()
            .or_else(|| session.pending_fragment().map(str::to_string))
            .or_else(|| session.isolated().last().map(|item| item.text.clone()))
            .unwrap_or_default(),
        supplements: session.supplements().to_vec(),
        candidate: session.candidate().map(str::to_string),
        isolated: session.isolated().to_vec(),
    }
}

impl Harness {
    fn new(label: &str) -> Self {
        let dir = temp_dir(label);
        let mut session = ReaderSession::new();
        let first = session.begin_read(SELECTION.into());
        session.apply_reply(first, FIRST_REPLY.into(), None);
        let in_flight_token = session.current_token();
        let mut harness = Self {
            session,
            interrupt: InterruptGuard::new(),
            token: InterruptToken { generation: 0 },
            store: DraftStore::new(dir.clone()),
            dir,
            mock: MockService::new(),
            request_already_sent: false,
            late_reply_applied: false,
            in_flight_token,
        };
        harness.persist(false, false);
        harness
    }

    fn persist(&mut self, pending_transcribe: bool, pending_request: bool) {
        let id = self.session.draft_id().to_string();
        let generation = self.session.generation();
        let draft = session_draft(&self.session);
        if let Some(record) = persist_round(
            &self.store,
            &id,
            generation,
            &draft,
            pending_transcribe,
            pending_request,
            false,
        ) {
            self.session.set_generation(record.generation);
        }
    }

    fn enter_transcribing(&mut self) {
        self.session.begin_follow_up().expect("visible");
        self.session.mark_listening();
        self.session.mark_transcribing();
        self.token = self.interrupt.begin_turn();
        self.in_flight_token = self.session.current_token();
        self.request_already_sent = false;
        self.persist(true, false);
    }

    fn enter_waiting(&mut self, marker: &str) {
        self.session.begin_follow_up().expect("visible");
        self.session.mark_listening();
        self.session.mark_transcribing();
        self.token = self.interrupt.begin_turn();
        self.session.set_pending_fragment(marker);
        let outbound = self.session.outbound_for_turn(None);
        let discussion = self
            .session
            .reply()
            .or(self.session.pinned_question())
            .unwrap_or("")
            .to_string();
        let payload = follow_up_user_prompt_with_context(SELECTION, &discussion, &outbound);
        self.persist(false, true);
        self.mock.send(payload);
        self.request_already_sent = true;
        let token = self.session.current_token();
        self.in_flight_token = token;
        self.session.mark_waiting(token);
    }

    fn esc_phase(&self) -> ReaderEscPhase {
        match self.session.phase() {
            CardPhase::Transcribing => ReaderEscPhase::Transcribing,
            CardPhase::WaitingModel | CardPhase::Reading => ReaderEscPhase::Waiting,
            CardPhase::Hidden => ReaderEscPhase::Hidden,
            _ => ReaderEscPhase::IdleVisible,
        }
    }

    fn stop(&mut self, kind: StopKind) {
        let action = match kind {
            StopKind::ClickStopSend => EscapeAction::InterruptReader,
            StopKind::Escape => route_capture_interrupt(
                CaptureInterruptEvent::Escape,
                true,
                self.esc_phase(),
                MicHolder::None,
            ),
            StopKind::AppSwitch => route_capture_interrupt(
                CaptureInterruptEvent::AppSwitch,
                true,
                self.esc_phase(),
                MicHolder::None,
            ),
        };
        assert_eq!(action, EscapeAction::InterruptReader);
        self.interrupt.interrupt();
        self.session.interrupt_keep_card();
        self.persist(false, false);
    }

    fn late_transcribe(&mut self, marker: &str) {
        let decision =
            decide_late_callback(&self.interrupt, self.token, LateCallback::Transcribe, false);
        if !decision.send_request {
            if !marker.trim().is_empty() {
                self.session.set_pending_fragment(marker);
                self.session.interrupt_keep_card();
                self.persist(false, false);
            }
            return;
        }
        self.session.set_pending_fragment(marker);
        let outbound = self.session.outbound_for_turn(None);
        let payload = follow_up_user_prompt_with_context(SELECTION, FIRST_REPLY, &outbound);
        self.mock.send(payload);
    }

    fn late_model_reply(&mut self) {
        let decision =
            decide_late_callback(&self.interrupt, self.token, LateCallback::ModelReply, false);
        let token = self.in_flight_token;
        if decision.send_request {
            self.late_reply_applied = self.session.apply_reply(token, LATE_REPLY.into(), None);
        } else {
            let applied = self.session.apply_reply(token, LATE_REPLY.into(), None);
            assert!(!applied, "late model reply must not apply after stop");
        }
    }

    fn restore(&mut self) {
        let id = self.session.draft_id().to_string();
        let record = get_record(&self.store, &id).expect("draft recoverable");
        self.session.restore_from_draft(RestoreDraft {
            draft_id: record.id,
            generation: record.generation,
            selection: record.draft.selection,
            discussion: record.draft.discussion,
            supplements: record.draft.supplements,
            candidate: record.draft.candidate,
            pending_transcribe: record.pending_transcribe,
            pending_request: record.pending_request,
            isolated: record.draft.isolated,
        });
    }

    fn speak_and_maybe_send(&mut self, spoken: &str) -> String {
        self.session.begin_follow_up().expect("restored card");
        self.session.mark_listening();
        self.session.mark_transcribing();
        self.token = self.interrupt.begin_turn();
        self.in_flight_token = self.session.current_token();
        self.session.set_pending_fragment(spoken);
        let outbound = self.session.outbound_for_turn(None);
        let discussion = self
            .session
            .reply()
            .or(self.session.pinned_question())
            .unwrap_or("")
            .to_string();
        let payload = follow_up_user_prompt_with_context(SELECTION, &discussion, &outbound);
        self.mock.send(payload.clone());
        payload
    }

    fn retry_isolated(&mut self, id: &str) -> String {
        let outbound = self.session.outbound_for_turn(Some(id));
        let discussion = self
            .session
            .reply()
            .or(self.session.pinned_question())
            .unwrap_or("")
            .to_string();
        let payload = follow_up_user_prompt_with_context(SELECTION, &discussion, &outbound);
        self.mock.send(payload.clone());
        payload
    }

    fn observe(&self, marker: &str) -> Observation {
        let draft = get_record(&self.store, self.session.draft_id()).or_else(|| {
            DraftStore::new(self.dir.clone())
                .read()
                .map(|draft| super::recover::RecoverRecord {
                    id: self.session.draft_id().to_string(),
                    generation: self.session.generation(),
                    updated_at_ms: 0,
                    draft,
                    pending_transcribe: false,
                    pending_request: false,
                    write_unconfirmed: false,
                })
        });
        let recovered_from_draft = draft.as_ref().is_some_and(|record| {
            record.draft.isolated.iter().any(|item| item.text == marker)
                || record.draft.transcript.contains(marker)
        });
        Observation {
            requests: self.mock.requests(),
            marker_in_any_payload: self.mock.payloads.iter().any(|item| item.contains(marker)),
            late_result_changed_round: self.late_reply_applied
                || self.session.reply() == Some(LATE_REPLY),
            recovered_from_card: self
                .session
                .isolated()
                .iter()
                .any(|item| item.text == marker)
                || self.session.pending_fragment() == Some(marker),
            recovered_from_draft,
            isolated_count: self.session.isolated().len(),
            phase_visible: self.session.is_visible(),
        }
    }
}

fn marker_for(stage: Stage, kind: StopKind) -> &'static str {
    match (stage, kind) {
        (Stage::Transcribing, StopKind::ClickStopSend) => MARK_TRANSCRIBE_STOP,
        (Stage::Transcribing, StopKind::Escape) => MARK_TRANSCRIBE_ESC,
        (Stage::Transcribing, StopKind::AppSwitch) => MARK_TRANSCRIBE_BLUR,
        (Stage::WaitingReply, StopKind::ClickStopSend) => MARK_WAIT_STOP,
        (Stage::WaitingReply, StopKind::Escape) => MARK_WAIT_ESC,
        (Stage::WaitingReply, StopKind::AppSwitch) => MARK_WAIT_BLUR,
    }
}

fn run_stop_case(label: &str, stage: Stage, kind: StopKind) -> Observation {
    let marker = marker_for(stage, kind);
    let mut harness = Harness::new(label);
    match stage {
        Stage::Transcribing => {
            harness.enter_transcribing();
            harness.stop(kind);
            harness.late_transcribe(marker);
            harness.late_model_reply();
        }
        Stage::WaitingReply => {
            harness.enter_waiting(marker);
            harness.stop(kind);
            harness.late_model_reply();
        }
    }
    harness.observe(marker)
}

fn assert_transcribe_stop(obs: &Observation) {
    assert_eq!(obs.requests, 0, "unsent transcribe stop must send nothing");
    assert!(!obs.marker_in_any_payload);
    assert!(!obs.late_result_changed_round);
    assert!(obs.recovered_from_card);
    assert!(obs.recovered_from_draft);
    assert!(obs.phase_visible);
    assert_eq!(obs.isolated_count, 1);
}

fn assert_wait_stop(obs: &Observation) {
    assert_eq!(
        obs.requests, 1,
        "waiting stop keeps the already sent request count"
    );
    assert!(
        obs.marker_in_any_payload,
        "already delivered text stays in the earlier payload record"
    );
    assert!(!obs.late_result_changed_round);
    assert!(obs.recovered_from_card);
    assert!(obs.recovered_from_draft);
    assert!(obs.phase_visible);
}

#[test]
fn transcribing_click_stop_sends_zero_and_keeps_marker() {
    assert_transcribe_stop(&run_stop_case(
        "tx-stop",
        Stage::Transcribing,
        StopKind::ClickStopSend,
    ));
}

#[test]
fn transcribing_escape_sends_zero_and_keeps_marker() {
    assert_transcribe_stop(&run_stop_case(
        "tx-esc",
        Stage::Transcribing,
        StopKind::Escape,
    ));
}

#[test]
fn transcribing_app_switch_sends_zero_and_keeps_marker() {
    assert_transcribe_stop(&run_stop_case(
        "tx-blur",
        Stage::Transcribing,
        StopKind::AppSwitch,
    ));
}

#[test]
fn waiting_click_stop_discards_late_reply_without_claiming_recall() {
    assert_wait_stop(&run_stop_case(
        "wait-stop",
        Stage::WaitingReply,
        StopKind::ClickStopSend,
    ));
}

#[test]
fn waiting_escape_discards_late_reply_without_claiming_recall() {
    assert_wait_stop(&run_stop_case(
        "wait-esc",
        Stage::WaitingReply,
        StopKind::Escape,
    ));
}

#[test]
fn waiting_app_switch_discards_late_reply_without_claiming_recall() {
    assert_wait_stop(&run_stop_case(
        "wait-blur",
        Stage::WaitingReply,
        StopKind::AppSwitch,
    ));
}

#[test]
fn blur_late_callback_restore_then_new_speech_omits_isolated_markers() {
    let mut harness = Harness::new("blur-restore-speak");
    harness.enter_waiting(MARK_WAIT_BLUR);
    harness.stop(StopKind::AppSwitch);
    harness.late_model_reply();
    let after_stop = harness.observe(MARK_WAIT_BLUR);
    assert_eq!(after_stop.requests, 1);
    assert!(!after_stop.late_result_changed_round);

    harness.restore();
    assert!(harness
        .session
        .isolated()
        .iter()
        .any(|item| item.text == MARK_WAIT_BLUR));

    let payload = harness.speak_and_maybe_send(MARK_NEW_SPEECH);
    assert!(payload.contains(MARK_NEW_SPEECH));
    assert!(!payload.contains(MARK_WAIT_BLUR));
    assert!(!payload.contains(MARK_ISO_ONE));
    assert!(!outbound_contains_isolated(
        &payload,
        harness.session.isolated()
    ));
    assert_eq!(harness.mock.requests(), 2);
}

#[test]
fn explicit_retry_sends_only_the_named_isolated_marker() {
    let mut harness = Harness::new("retry-one");
    harness.enter_waiting(MARK_ISO_ONE);
    harness.stop(StopKind::ClickStopSend);
    harness.late_model_reply();
    harness.enter_waiting(MARK_ISO_TWO);
    harness.stop(StopKind::Escape);
    harness.late_model_reply();
    assert_eq!(harness.session.isolated().len(), 2);

    let before = harness.mock.requests();
    let payload = harness.retry_isolated("iso-1");
    assert_eq!(harness.mock.requests(), before + 1);
    assert!(payload.contains(MARK_ISO_ONE));
    assert!(!payload.contains(MARK_ISO_TWO));
    assert!(!payload.contains(MARK_NEW_SPEECH));
    let spoken = payload.split("Spoken follow-up:\n").nth(1).unwrap_or("");
    assert_eq!(spoken, MARK_ISO_ONE);
}

#[test]
fn normal_in_flight_follow_up_still_merges_in_order() {
    let mut harness = Harness::new("merge");
    harness.session.set_pending_fragment(MARK_MERGE_ONE);
    let token = harness.session.current_token();
    assert!(harness
        .session
        .apply_reply(token, "已合并第一句补充。".into(), None));
    harness.session.set_pending_fragment(MARK_MERGE_TWO);
    let outbound = harness.session.outbound_for_turn(None);
    assert_eq!(outbound, format!("{MARK_MERGE_ONE}\n{MARK_MERGE_TWO}"));
    let payload = follow_up_user_prompt_with_context(
        SELECTION,
        harness.session.reply().unwrap_or(""),
        &outbound,
    );
    harness.mock.send(payload.clone());
    assert!(payload.contains(MARK_MERGE_ONE));
    assert!(payload.contains(MARK_MERGE_TWO));
    assert_eq!(
        payload.find(MARK_MERGE_ONE).unwrap() < payload.find(MARK_MERGE_TWO).unwrap(),
        true
    );
}

#[test]
fn mock_service_records_history_summary_and_spoken_together() {
    let mut harness = Harness::new("payload-shape");
    harness.enter_waiting(MARK_WAIT_STOP);
    let payload = harness.mock.last().expect("payload");
    assert!(payload.contains("Selected passage:"));
    assert!(payload.contains(SELECTION));
    assert!(payload.contains("Discussion so far:"));
    assert!(payload.contains(FIRST_REPLY));
    assert!(payload.contains("Spoken follow-up:"));
    assert!(payload.contains(MARK_WAIT_STOP));
}
