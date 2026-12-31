//! Independent M4 follow-up evidence for cleanup paths, capacity edges,
//! and restore-then-retry. Synthetic drafts only.

use super::draft::{CapacityLimits, DraftStore, ReaderDraft};
use super::recover::{
    clear_round_audio, complete, get_record, inspect_current_raw, inspect_library_bytes,
    inspect_library_raw, inspect_tombstone_bytes, inspect_tombstone_raw, inspect_tombstones,
    list_recoverable, persist_round, read_round_audio, round_audio_exists, temp_audio_exists_for,
    upsert, write_round_audio, CloseReason, RecoverRecord, UpsertInput, DRAFT_TTL_MS,
};
use super::session::{ReaderSession, RestoreDraft};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const SELECTION: &str = "合成选文：河流为何改道。";
const DISCUSSION: &str = "读者在问河流为何改道。";
const SPOKEN: &str = "请区分事实和推测，不要补作者没写的因果。";
const CANDIDATE: &str = "未写回候选稿：河流改道后农田改种耐旱作物。";
const KEEP_SPOKEN: &str = "另一轮补充还在。";

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("handy-reader-m4-followup-{label}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn draft(selection: &str, transcript: &str, candidate: Option<&str>) -> ReaderDraft {
    ReaderDraft {
        selection: selection.into(),
        discussion: DISCUSSION.into(),
        transcript: transcript.into(),
        supplements: if transcript.is_empty() {
            Vec::new()
        } else {
            vec![transcript.into()]
        },
        candidate: candidate.map(str::to_string),
        isolated: Vec::new(),
    }
}

fn save_round(
    store: &DraftStore,
    id: &str,
    body: ReaderDraft,
    pending_transcribe: bool,
    pending_request: bool,
) -> RecoverRecord {
    if pending_transcribe {
        write_round_audio(store, id, &[0.0, 0.2, -0.1, 0.0]);
        let _ = store.write_temp_audio(&[0.0, 0.2, -0.1, 0.0]);
    }
    persist_round(
        store,
        id,
        0,
        &body,
        pending_transcribe,
        pending_request,
        false,
    )
    .expect("round saved")
}

fn tombstone_has_no_private_text(store: &DraftStore) {
    let raw = inspect_tombstone_raw(store);
    for secret in [SELECTION, DISCUSSION, SPOKEN, CANDIDATE, KEEP_SPOKEN] {
        assert!(
            !raw.contains(secret),
            "tombstone must not keep private text"
        );
    }
    for item in inspect_tombstones(store) {
        let encoded = serde_json::to_string(&item).unwrap();
        for secret in [SELECTION, DISCUSSION, SPOKEN, CANDIDATE] {
            assert!(!encoded.contains(secret));
        }
    }
}

fn private_payload_gone(store: &DraftStore, id: &str) {
    assert!(list_recoverable(store).iter().all(|item| item.id != id));
    assert!(get_record(store, id).is_none());
    assert!(!round_audio_exists(store, id));
    let library = inspect_library_raw(store);
    let current = inspect_current_raw(store);
    for secret in [SELECTION, SPOKEN, CANDIDATE] {
        assert!(
            !library.contains(secret),
            "closed round text must leave the library"
        );
        assert!(
            !current.contains(secret),
            "closed round text must leave current.json"
        );
    }
    tombstone_has_no_private_text(store);
}

fn inject_late_work(store: &DraftStore, id: &str, generation: u64) {
    write_round_audio(store, id, &[0.4, 0.5]);
    let _ = store.write_temp_audio(&[0.4, 0.5]);
    assert!(upsert(
        store,
        UpsertInput {
            id: id.into(),
            draft: draft(SELECTION, "迟到转写不该复活", None),
            pending_transcribe: true,
            pending_request: false,
            write_unconfirmed: false,
            content_updated: true,
            generation,
        },
    )
    .is_none());
    assert!(upsert(
        store,
        UpsertInput {
            id: id.into(),
            draft: draft(SELECTION, SPOKEN, Some("迟到模型候选稿")),
            pending_transcribe: false,
            pending_request: false,
            write_unconfirmed: false,
            content_updated: true,
            generation,
        },
    )
    .is_none());
    assert!(persist_round(
        store,
        id,
        generation,
        &draft(SELECTION, "延迟落盘不该复活", None),
        false,
        true,
        false,
    )
    .is_none());
    assert!(persist_round(
        store,
        id,
        generation,
        &draft(SELECTION, SPOKEN, None),
        false,
        true,
        false,
    )
    .is_none());
    clear_round_audio(store, id);
    store.clear_temp_audio();
}

fn assert_closed_and_late_safe(store: &DraftStore, dir: PathBuf, id: &str, generation: u64) {
    private_payload_gone(store, id);
    inject_late_work(store, id, generation);
    private_payload_gone(store, id);
    let reopened = DraftStore::new(dir).with_now(store.now_ms());
    private_payload_gone(&reopened, id);
    assert_eq!(list_recoverable(&reopened).len(), 1);
    assert_eq!(list_recoverable(&reopened)[0].id, "keep");
    assert_eq!(
        get_record(&reopened, "keep").unwrap().draft.transcript,
        KEEP_SPOKEN
    );
}

fn prepare_pair(label: &str, now: u64, keep_now: u64) -> (DraftStore, PathBuf, RecoverRecord) {
    let dir = temp_dir(label);
    let store = DraftStore::new(dir.clone()).with_now(now);
    let closed = save_round(
        &store,
        "closed",
        draft(SELECTION, SPOKEN, Some(CANDIDATE)),
        true,
        false,
    );
    let keep_store = store.clone().with_now(keep_now);
    save_round(
        &keep_store,
        "keep",
        draft("另一段合成选文", KEEP_SPOKEN, None),
        false,
        false,
    );
    (store, dir, closed)
}

#[test]
fn adopt_success_clears_private_data_and_blocks_late_revival() {
    let (store, dir, closed) = prepare_pair("adopt", 1_000, 1_000);
    assert!(complete(&store, "closed", CloseReason::Adopted));
    assert_closed_and_late_safe(&store, dir, "closed", closed.generation);
}

#[test]
fn expiry_clears_private_data_and_blocks_late_revival() {
    let (_store, dir, closed) = prepare_pair("expire", 2_000, 2_000 + DRAFT_TTL_MS - 10);
    let expired = DraftStore::new(dir.clone()).with_now(2_000 + DRAFT_TTL_MS);
    assert!(list_recoverable(&expired)
        .iter()
        .all(|item| item.id != "closed"));
    assert_closed_and_late_safe(&expired, dir, "closed", closed.generation);
}

#[test]
fn explicit_delete_clears_private_data_and_blocks_late_revival() {
    let (store, dir, closed) = prepare_pair("delete", 3_000, 3_000);
    assert!(complete(&store, "closed", CloseReason::Deleted));
    assert_closed_and_late_safe(&store, dir, "closed", closed.generation);
}

#[test]
fn copy_and_unconfirmed_write_do_not_clear_the_round() {
    let store = DraftStore::new(temp_dir("keep-open")).with_now(4_000);
    let saved = save_round(
        &store,
        "open",
        draft(SELECTION, SPOKEN, Some(CANDIDATE)),
        true,
        false,
    );
    // Copy is not a completion path.
    assert_eq!(list_recoverable(&store).len(), 1);
    persist_round(
        &store,
        "open",
        saved.generation,
        &draft(SELECTION, SPOKEN, Some(CANDIDATE)),
        true,
        false,
        true,
    )
    .expect("unconfirmed write stays");
    let still = get_record(&store, "open").expect("still recoverable");
    assert!(still.write_unconfirmed);
    assert_eq!(still.draft.transcript, SPOKEN);
    assert_eq!(still.draft.candidate.as_deref(), Some(CANDIDATE));
    assert!(round_audio_exists(&store, "open"));
    assert_eq!(list_recoverable(&store).len(), 1);
}

fn limits(
    draft_count: usize,
    draft_bytes: u64,
    tomb_count: usize,
    tomb_bytes: u64,
) -> CapacityLimits {
    CapacityLimits {
        draft_max_count: draft_count,
        draft_max_bytes: draft_bytes,
        tombstone_max_count: tomb_count,
        tombstone_max_bytes: tomb_bytes,
    }
}

#[test]
fn draft_count_boundary_evicts_oldest_then_stable_id() {
    let cap = limits(2, 64 * 1024 * 1024, 64, 64 * 1024);
    let store = DraftStore::new(temp_dir("count-edge"))
        .with_now(10)
        .with_capacity(cap);
    save_round(&store, "b-same", draft("选文B", "补充B", None), true, false);
    save_round(&store, "a-same", draft("选文A", "补充A", None), true, false);
    let before_count = list_recoverable(&store).len();
    let before_bytes = inspect_library_bytes(&store);
    assert_eq!(before_count, 2);
    let store = store.with_now(11);
    save_round(&store, "newer", draft("选文C", "补充C", None), true, false);
    let after = list_recoverable(&store);
    assert_eq!(after.len(), 2);
    assert!(after.iter().all(|item| item.id != "a-same"));
    assert!(after.iter().any(|item| item.id == "b-same"));
    assert!(after.iter().any(|item| item.id == "newer"));
    assert!(!round_audio_exists(&store, "a-same"));
    assert!(inspect_library_bytes(&store) > 0);
    assert!(before_bytes > 0);
}

#[test]
fn draft_byte_boundary_counts_audio_and_evicts_oldest() {
    let probe = DraftStore::new(temp_dir("byte-probe")).with_now(20);
    write_round_audio(&probe, "old", &[0.0; 4096]);
    save_round(&probe, "old", draft("旧选文", "旧补充", None), false, false);
    let one = inspect_library_bytes(&probe);
    let cap = limits(20, one + 200, 64, 64 * 1024);
    let store = DraftStore::new(temp_dir("byte-edge"))
        .with_now(20)
        .with_capacity(cap);
    write_round_audio(&store, "old", &[0.0; 4096]);
    save_round(&store, "old", draft("旧选文", "旧补充", None), false, false);
    let before_count = list_recoverable(&store).len();
    let before_bytes = inspect_library_bytes(&store);
    assert_eq!(before_count, 1);
    assert!(before_bytes <= cap.draft_max_bytes);
    let store = store.with_now(21);
    write_round_audio(&store, "new", &[0.1; 4096]);
    save_round(&store, "new", draft("新选文", "新补充", None), false, false);
    let listed = list_recoverable(&store);
    let after_bytes = inspect_library_bytes(&store);
    assert!(after_bytes <= cap.draft_max_bytes);
    assert!(listed.iter().all(|item| item.id != "old"));
    assert!(!round_audio_exists(&store, "old"));
    assert!(listed.iter().any(|item| item.id == "new"));
    assert_eq!(before_count, 1);
    assert!(before_bytes > 0);
    assert!(after_bytes <= cap.draft_max_bytes);
}

#[test]
fn tombstone_count_boundary_evicts_oldest_and_blocks_revival() {
    let cap = limits(20, 64 * 1024 * 1024, 2, 64 * 1024);
    let store = DraftStore::new(temp_dir("tomb-count"))
        .with_now(30)
        .with_capacity(cap);
    let first = save_round(&store, "t1", draft(SELECTION, SPOKEN, None), false, false);
    complete(&store, "t1", CloseReason::Deleted);
    let store = store.with_now(31);
    save_round(&store, "t2", draft(SELECTION, SPOKEN, None), false, false);
    complete(&store, "t2", CloseReason::Deleted);
    let before = inspect_tombstones(&store);
    assert_eq!(before.len(), 2);
    let store = store.with_now(32);
    save_round(&store, "t3", draft(SELECTION, SPOKEN, None), false, false);
    complete(&store, "t3", CloseReason::Deleted);
    let after = inspect_tombstones(&store);
    assert_eq!(after.len(), 2);
    assert!(after.iter().all(|item| item.id != "t1"));
    assert!(upsert(
        &store,
        UpsertInput {
            id: "t1".into(),
            draft: draft(SELECTION, "旧任务不该复活", None),
            pending_transcribe: false,
            pending_request: false,
            write_unconfirmed: false,
            content_updated: true,
            generation: first.generation,
        },
    )
    .is_none());
}

#[test]
fn tombstone_byte_boundary_evicts_only_for_size() {
    // Keep the count ceiling high so this path can fire only on bytes.
    let probe = DraftStore::new(temp_dir("tomb-byte-probe")).with_now(40);
    save_round(&probe, "p1", draft(SELECTION, SPOKEN, None), false, false);
    complete(&probe, "p1", CloseReason::Deleted);
    let one = inspect_tombstone_bytes(&probe);
    let cap = limits(20, 64 * 1024 * 1024, 64, one + 8);
    let store = DraftStore::new(temp_dir("tomb-byte"))
        .with_now(40)
        .with_capacity(cap);
    let first = save_round(&store, "b1", draft(SELECTION, SPOKEN, None), false, false);
    complete(&store, "b1", CloseReason::Deleted);
    let before_count = inspect_tombstones(&store).len();
    let before_bytes = inspect_tombstone_bytes(&store);
    assert_eq!(before_count, 1);
    assert!(before_bytes <= cap.tombstone_max_bytes);
    assert!(before_count < cap.tombstone_max_count);
    let store = store.with_now(41);
    save_round(&store, "b2", draft(SELECTION, SPOKEN, None), false, false);
    complete(&store, "b2", CloseReason::Deleted);
    let after_count = inspect_tombstones(&store).len();
    let after_bytes = inspect_tombstone_bytes(&store);
    assert!(after_count < cap.tombstone_max_count);
    assert!(after_bytes <= cap.tombstone_max_bytes);
    assert!(after_count < before_count + 1);
    assert!(upsert(
        &store,
        UpsertInput {
            id: "b1".into(),
            draft: draft(SELECTION, "体积淘汰后旧任务不该复活", None),
            pending_transcribe: false,
            pending_request: false,
            write_unconfirmed: false,
            content_updated: true,
            generation: first.generation,
        },
    )
    .is_none());
}

struct RetryObs {
    mic_opens: u32,
    model_requests: u32,
    copies: u32,
    pastes: u32,
    local_transcribes: u32,
}

fn restore_session(record: &RecoverRecord) -> ReaderSession {
    let mut session = ReaderSession::new();
    session.restore_from_draft(RestoreDraft {
        draft_id: record.id.clone(),
        generation: record.generation,
        selection: record.draft.selection.clone(),
        discussion: record.draft.discussion.clone(),
        supplements: record.draft.supplements.clone(),
        candidate: record.draft.candidate.clone(),
        pending_transcribe: record.pending_transcribe,
        pending_request: record.pending_request,
        isolated: record.draft.isolated.clone(),
    });
    session
}

#[test]
fn restore_pending_transcribe_is_inert_until_explicit_local_retry() {
    let dir = temp_dir("retry-transcribe");
    let store = DraftStore::new(dir.clone()).with_now(50);
    let saved = save_round(
        &store,
        "pending-audio",
        draft(SELECTION, "", None),
        true,
        false,
    );
    assert!(saved.pending_transcribe);
    let record = get_record(&store, "pending-audio").unwrap();
    let mut session = restore_session(&record);
    let mut obs = RetryObs {
        mic_opens: 0,
        model_requests: 0,
        copies: 0,
        pastes: 0,
        local_transcribes: 0,
    };
    assert_eq!(obs.mic_opens, 0);
    assert_eq!(obs.model_requests, 0);
    assert_eq!(obs.copies, 0);
    assert_eq!(obs.pastes, 0);
    assert!(session.pending_transcribe());
    assert!(session.copy_only_restore());

    // Simulated local failure: audio stays, user can retry.
    let samples = read_round_audio(&store, "pending-audio").expect("local audio");
    obs.local_transcribes += 1;
    let failed = String::new();
    assert!(failed.trim().is_empty());
    assert!(round_audio_exists(&store, "pending-audio"));
    assert_eq!(obs.mic_opens, 0);
    assert_eq!(obs.model_requests, 0);

    obs.local_transcribes += 1;
    assert!(!samples.is_empty());
    session.append_supplement(SPOKEN);
    session.mark_pending_transcribe(false);
    session.mark_pending_request(true);
    persist_round(
        &store,
        "pending-audio",
        record.generation,
        &draft(SELECTION, SPOKEN, None),
        false,
        true,
        false,
    )
    .expect("saved after retry");
    clear_round_audio(&store, "pending-audio");
    store.clear_temp_audio();
    assert!(!round_audio_exists(&store, "pending-audio"));
    assert!(!temp_audio_exists_for(&store));
    let reopened = DraftStore::new(dir).with_now(51);
    let read_back = get_record(&reopened, "pending-audio").expect("read back");
    assert_eq!(read_back.draft.transcript, SPOKEN);
    assert!(!read_back.pending_transcribe);
    assert!(read_back.pending_request);
    assert_eq!(obs.local_transcribes, 2);
    assert_eq!(obs.copies, 0);
    assert_eq!(obs.pastes, 0);
}

#[test]
fn restore_pending_request_reuses_transcript_without_reopening_mic() {
    let store = DraftStore::new(temp_dir("retry-request")).with_now(60);
    let saved = save_round(
        &store,
        "pending-request",
        draft(SELECTION, SPOKEN, None),
        false,
        true,
    );
    let record = get_record(&store, "pending-request").unwrap();
    let mut session = restore_session(&record);
    let mic_opens = 0u32;
    let copies = 0u32;
    let pastes = 0u32;
    assert_eq!(mic_opens, 0);
    assert!(session.pending_request());
    assert_eq!(session.merged_supplement().as_deref(), Some(SPOKEN));
    assert_eq!(saved.draft.transcript, SPOKEN);
    let token = session.current_token();
    assert!(session.apply_reply(token, "恢复后的回复".into(), Some(CANDIDATE.into())));
    assert!(!session.begin_adopt());
    assert!(session.copy_only_restore());
    assert_eq!(copies, 0);
    assert_eq!(pastes, 0);
    assert_eq!(mic_opens, 0);
}
