//! Reader prompts and the rule that a candidate draft appears only when
//! the user explicitly asked to turn the selection into replacement text.

use serde::Deserialize;

pub const FIRST_READ_SYSTEM: &str = "You are a careful first reader. Restate the core meaning of the selected passage in one or two short sentences, or point out one key question the passage leaves open. Do not finish the author's conclusion, do not rewrite the passage, and do not add facts that are not in the selection. Reply in the same language as the selection.";

pub const FOLLOW_UP_SYSTEM: &str = "You are a careful first reader continuing from a selected passage. First restate your understanding of the user's spoken supplement. Distinguish facts in the passage from speculation. Do not invent causal links the author did not write. Choose only the single most useful response: a restatement for confirmation, or one distinguishing question, or one smoothing sentence, or a full candidate draft only when the user explicitly asked to replace the text. Do not adopt the candidate or correct the original text yourself. If they did not ask for replacement text, do not provide a candidate draft. Reply in the same language as the selection.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReaderModelOutput {
    pub reply: String,
    pub candidate: Option<String>,
}

#[derive(Deserialize)]
struct StructuredReply {
    reply: Option<String>,
    candidate: Option<String>,
    offer_candidate: Option<bool>,
}

pub fn first_read_user_prompt(selection: &str) -> String {
    format!("Selected passage:\n{selection}")
}

#[cfg(test)]
pub fn follow_up_user_prompt(selection: &str, spoken: &str) -> String {
    follow_up_user_prompt_with_context(selection, "", spoken)
}

pub fn follow_up_user_prompt_with_context(
    selection: &str,
    discussion: &str,
    spoken: &str,
) -> String {
    if discussion.trim().is_empty() {
        format!("Selected passage:\n{selection}\n\nSpoken follow-up:\n{spoken}")
    } else {
        format!(
            "Selected passage:\n{selection}\n\nDiscussion so far:\n{discussion}\n\nSpoken follow-up:\n{spoken}"
        )
    }
}

/// True only when the user clearly asked to produce replacement text.
pub fn user_asked_for_replacement(spoken: &str) -> bool {
    let text = spoken.trim().to_lowercase();
    if text.is_empty() {
        return false;
    }
    const NEEDLES: &[&str] = &[
        "整理成替换文本",
        "整理成可替换",
        "做成替换文本",
        "改成替换",
        "替换文本",
        "替换成",
        "改写成可替换",
        "写成替换稿",
        "replacement text",
        "replace with",
        "rewrite as replacement",
        "turn this into replacement",
        "make a replacement",
        "draft a replacement",
    ];
    NEEDLES.iter().any(|needle| text.contains(needle))
}

pub fn parse_model_output(raw: &str, allow_candidate: bool) -> ReaderModelOutput {
    let trimmed = raw.trim();
    if let Ok(parsed) = serde_json::from_str::<StructuredReply>(trimmed) {
        let reply = parsed
            .reply
            .unwrap_or_else(|| trimmed.to_string())
            .trim()
            .to_string();
        let candidate = if allow_candidate && parsed.offer_candidate.unwrap_or(true) {
            parsed
                .candidate
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty())
        } else {
            None
        };
        return ReaderModelOutput { reply, candidate };
    }
    ReaderModelOutput {
        reply: trimmed.to_string(),
        candidate: None,
    }
}

pub fn candidate_for_follow_up(spoken: &str, model_candidate: Option<String>) -> Option<String> {
    if user_asked_for_replacement(spoken) {
        model_candidate.filter(|text| !text.trim().is_empty())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_read_never_treats_the_selection_as_a_replacement_request() {
        assert!(!user_asked_for_replacement(""));
        assert!(!user_asked_for_replacement("这段在说什么"));
    }

    #[test]
    fn candidate_requires_an_explicit_replacement_request() {
        assert!(user_asked_for_replacement("请整理成替换文本"));
        assert!(user_asked_for_replacement(
            "Please turn this into replacement text"
        ));
        assert!(!user_asked_for_replacement("再解释一下第二句"));
        assert_eq!(
            candidate_for_follow_up("再解释一下", Some("rewritten".into())),
            None
        );
        assert_eq!(
            candidate_for_follow_up("整理成替换文本", Some("rewritten".into())),
            Some("rewritten".into())
        );
    }

    #[test]
    fn structured_candidate_is_dropped_unless_allowed() {
        let raw =
            r#"{"reply":"核心是河流改道。","candidate":"改写后的句子","offer_candidate":true}"#;
        let denied = parse_model_output(raw, false);
        assert_eq!(denied.reply, "核心是河流改道。");
        assert_eq!(denied.candidate, None);

        let allowed = parse_model_output(raw, true);
        assert_eq!(allowed.candidate.as_deref(), Some("改写后的句子"));
    }

    #[test]
    fn follow_up_prompt_requires_understanding_and_one_useful_reply() {
        assert!(FOLLOW_UP_SYSTEM.contains("restate your understanding"));
        assert!(FOLLOW_UP_SYSTEM.contains("Distinguish facts"));
        assert!(FOLLOW_UP_SYSTEM.contains("Do not invent causal links"));
        assert!(FOLLOW_UP_SYSTEM.contains("single most useful response"));
        assert!(FOLLOW_UP_SYSTEM.contains("Do not adopt"));
        let prompt = follow_up_user_prompt("选文", "再问一句");
        assert!(prompt.contains("Spoken follow-up"));
        let prompt = follow_up_user_prompt_with_context("选文", "先确认理解", "再问一句");
        assert!(prompt.contains("Discussion so far"));
        assert!(prompt.contains("再问一句"));
    }
}
