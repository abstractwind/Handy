//! Keep stop-send fragments out of later outbound discussion payloads.
//!
//! A new spoken turn may merge earlier supplements only when the previous
//! round generated normally. Isolated fragments leave the machine only when
//! the user retries that specific fragment.

use serde::{Deserialize, Serialize};

use super::merge::joined_supplements;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IsolatedFragment {
    pub id: String,
    pub text: String,
}

pub fn isolate_fragment(existing: &[IsolatedFragment], text: &str) -> Vec<IsolatedFragment> {
    let text = text.trim();
    if text.is_empty() {
        return existing.to_vec();
    }
    if existing.iter().any(|item| item.text.trim() == text) {
        return existing.to_vec();
    }
    let mut next = existing.to_vec();
    next.push(IsolatedFragment {
        id: format!("iso-{}", next.len() + 1),
        text: text.to_string(),
    });
    next
}

pub fn fragment_by_id<'a>(
    isolated: &'a [IsolatedFragment],
    id: &str,
) -> Option<&'a IsolatedFragment> {
    isolated.iter().find(|item| item.id == id)
}

/// Build the spoken payload that may leave the machine.
pub fn outbound_spoken(
    sendable: &[String],
    isolated: &[IsolatedFragment],
    pending: &str,
    previous_round_generated: bool,
    retry_fragment_id: Option<&str>,
) -> String {
    if let Some(id) = retry_fragment_id {
        return fragment_by_id(isolated, id)
            .map(|item| item.text.clone())
            .unwrap_or_default();
    }
    let pending = pending.trim();
    if previous_round_generated {
        let mut segments = sendable.to_vec();
        if !pending.is_empty() {
            segments.push(pending.to_string());
        }
        joined_supplements(&segments)
    } else if pending.is_empty() {
        String::new()
    } else {
        pending.to_string()
    }
}

pub fn outbound_contains_isolated(outbound: &str, isolated: &[IsolatedFragment]) -> bool {
    isolated
        .iter()
        .any(|item| !item.text.trim().is_empty() && outbound.contains(item.text.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopped_fragment_stays_out_of_later_speech() {
        let isolated = isolate_fragment(&[], "这段先停发，不要带出去。");
        let outbound = outbound_spoken(&[], &isolated, "下一轮只问层次。", false, None);
        assert_eq!(outbound, "下一轮只问层次。");
        assert!(!outbound_contains_isolated(&outbound, &isolated));
    }

    #[test]
    fn explicit_retry_sends_only_the_named_fragment() {
        let isolated = isolate_fragment(&isolate_fragment(&[], "停发片段甲"), "停发片段乙");
        let outbound = outbound_spoken(
            &["已经正常讨论过的补充".into()],
            &isolated,
            "不该夹带的新口述",
            true,
            Some("iso-1"),
        );
        assert_eq!(outbound, "停发片段甲");
        assert!(!outbound.contains("停发片段乙"));
        assert!(!outbound.contains("已经正常讨论过的补充"));
        assert!(!outbound.contains("不该夹带的新口述"));
    }

    #[test]
    fn normal_follow_up_still_merges_in_order() {
        let outbound = outbound_spoken(
            &["先看第二句的主语。".into()],
            &[],
            "再补一个时间。",
            true,
            None,
        );
        assert_eq!(outbound, "先看第二句的主语。\n再补一个时间。");
    }

    #[test]
    fn retry_payload_and_history_cannot_silently_include_isolated_text() {
        let isolated = isolate_fragment(&[], "未发出的停发片段");
        let history = outbound_spoken(&["正常补充".into()], &isolated, "", true, None);
        assert!(!history.contains("未发出的停发片段"));
        let retry_other = outbound_spoken(&[], &isolated, "", false, Some("missing"));
        assert!(retry_other.is_empty());
    }
}
