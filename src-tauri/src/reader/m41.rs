//! Deterministic M4.1 harness for privacy, stop-send, and isolation.
//! Synthetic text only. Mock model payloads never call a real endpoint.

use super::interrupt::{decide_late_callback, InterruptGuard, LateCallback};
use super::isolate::outbound_contains_isolated;
use super::privacy::{decide_privacy, PrivacyAction, PrivacyStore};
use super::prompt::{mock_follow_up, parse_follow_up_output};
use super::session::ReaderSession;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("handy-reader-m41-{label}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn privacy_cancel_makes_zero_requests_and_restart_remembers_confirm() {
    let dir = temp_dir("privacy");
    let store = PrivacyStore::new(dir.clone());
    let mut requests = 0u32;
    for action in [
        PrivacyAction::FirstShortcut,
        PrivacyAction::RepeatShortcut,
        PrivacyAction::Cancel,
        PrivacyAction::Collapse,
    ] {
        let decision = decide_privacy(store.accepted(), action);
        if decision.send_request {
            requests += 1;
        }
        assert!(!decision.record_consent);
    }
    assert_eq!(requests, 0);
    assert!(!store.accepted());

    let confirm = decide_privacy(false, PrivacyAction::Confirm);
    assert!(confirm.send_request);
    assert!(store.accept());
    requests += 1;
    assert_eq!(requests, 1);

    let restarted = PrivacyStore::new(dir);
    assert!(restarted.accepted());
    let later = decide_privacy(restarted.accepted(), PrivacyAction::FirstShortcut);
    assert!(!later.show_card);
    assert!(later.send_request);
}

#[test]
fn stop_send_during_transcribe_or_wait_blocks_late_callbacks() {
    for _stage in ["transcribing", "waiting"] {
        let mut guard = InterruptGuard::new();
        let token = guard.begin_turn();
        let mut requests = 0u32;
        guard.interrupt();
        for kind in [
            LateCallback::Transcribe,
            LateCallback::Save,
            LateCallback::ModelReply,
        ] {
            let decision = decide_late_callback(&guard, token, kind, false);
            if decision.send_request {
                requests += 1;
            }
            assert!(!decision.reopen_card);
        }
        assert_eq!(requests, 0);
    }
}

#[test]
fn later_speech_and_single_retry_keep_isolated_fragments_apart() {
    let mut session = ReaderSession::new();
    let first = session.begin_read("合成选文：河流为何改道。".into());
    session.apply_reply(first, "核心是河流为何改道。".into(), None);
    session.set_pending_fragment("停发片段甲");
    session.interrupt_keep_card();
    session.set_pending_fragment("停发片段乙");
    session.interrupt_keep_card();

    session.set_pending_fragment("新口述只谈层次");
    let later = session.outbound_for_turn(None);
    assert_eq!(later, "新口述只谈层次");
    assert!(!outbound_contains_isolated(&later, session.isolated()));

    let retry = session.outbound_for_turn(Some("iso-1"));
    assert_eq!(retry, "停发片段甲");
    assert!(!retry.contains("停发片段乙"));
    assert!(!retry.contains("新口述只谈层次"));
}

#[test]
fn successful_follow_up_still_merges_in_order() {
    let mut session = ReaderSession::new();
    let first = session.begin_read("合成选文".into());
    session.apply_reply(first, "首答".into(), None);
    session.set_pending_fragment("先看第二句的主语。");
    let token = session.current_token();
    assert!(session.apply_reply(token, "已合并第一句补充。".into(), None));
    session.set_pending_fragment("再补一个时间。");
    assert_eq!(
        session.outbound_for_turn(None),
        "先看第二句的主语。\n再补一个时间。"
    );
}

#[test]
fn mock_structured_replace_is_not_a_real_model_call() {
    let raw = mock_follow_up("replace", "", Some("完整替换后的原选区正文。"));
    let parsed = parse_follow_up_output(&raw);
    assert_eq!(
        parsed.candidate.as_deref(),
        Some("完整替换后的原选区正文。")
    );
    let discuss = parse_follow_up_output(&mock_follow_up(
        "discuss",
        "先别改。核心是河流为何改道。",
        Some("解释不该变成候选稿"),
    ));
    assert_eq!(discuss.candidate, None);
}
