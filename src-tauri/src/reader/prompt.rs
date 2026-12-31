//! Reader prompts and structured first-read / follow-up parsing.
//!
//! Candidate drafts come only from a complete structured `replace` result.
//! Local keyword lists never decide whether replacement text is allowed.

use serde::Deserialize;

pub const FIRST_READ_MAX_CHARS: usize = 80;
#[cfg(test)]
pub const FIRST_READ_PREFERRED_CHARS: usize = 60;

pub const FIRST_READ_SYSTEM: &str = "You are a first reader, like a colleague who has just finished the selected passage. Reply with exactly one JSON object: {\"kind\":\"question\"|\"minimal_edit\"|\"angle\"|\"restate\",\"reply\":\"...\"}. The reply is one Chinese sentence when the selection is Chinese, preferably at most 60 characters and never more than 80, on a single line. No title, tags, greeting, generic praise, analysis process, multiple options, or full rewrite. Choose only one kind: question only when a key fact is missing and only the author can supply it, and do not repeat what the passage already answered; minimal_edit only when the meaning is clear but a local phrase is awkward, keeping tone, stance, and certainty; angle only when a connection, distinction, or hidden premise in the passage is worth pointing out, staying with the original wording and never presenting a guess as fact; restate when the passage is already clear and accurate, restating the core without forcing a problem. Do not add facts that are not in the selection.";

pub const FOLLOW_UP_SYSTEM: &str = "You are a careful first reader continuing from a selected passage. Use the selection, the approved discussion so far, and this turn's spoken intent. Return exactly one JSON object: {\"intent\":\"discuss\"|\"replace\",\"reply\":\"...\",\"candidate\":string|null}. If the user is only confirming understanding (for example 我说明白了吗 or 你听懂了吗), discussing the idea, saying 先别改, or key information is still missing, set intent to discuss, put one concrete Chinese sentence in reply that restates the core and layers, distinguishes lived fact from speculation, and does not invent causal links, and set candidate to null. If the user naturally asks to rewrite, polish, compress, delete, or edit, or a previous ambiguity is now answered, set intent to replace and put in candidate the full replacement text for the original selection, keeping unchanged wording, paragraphs, tone, and uncertainty, without adding facts, explanations, questions, labels, or wrapping quotes. If you cannot decide, set intent to discuss and candidate to null. Never put an explanation in candidate. Do not adopt or write back. Reply in the same language as the selection.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReaderModelOutput {
    pub reply: String,
    pub candidate: Option<String>,
    pub kind: Option<String>,
    pub intent: Option<String>,
}

#[derive(Deserialize)]
struct FirstReadReply {
    kind: Option<String>,
    reply: Option<String>,
}

#[derive(Deserialize)]
struct FollowUpReply {
    intent: Option<String>,
    reply: Option<String>,
    candidate: Option<String>,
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

pub fn first_read_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "kind": { "type": "string", "enum": ["question", "minimal_edit", "angle", "restate"] },
            "reply": { "type": "string" }
        },
        "required": ["kind", "reply"]
    })
}

pub fn follow_up_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "intent": { "type": "string", "enum": ["discuss", "replace"] },
            "reply": { "type": "string" },
            "candidate": { "type": ["string", "null"] }
        },
        "required": ["intent", "reply", "candidate"]
    })
}

fn collapse_to_single_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn char_count(text: &str) -> usize {
    text.chars().count()
}

fn truncate_chars(text: &str, max: usize) -> String {
    if char_count(text) <= max {
        return text.to_string();
    }
    text.chars().take(max).collect()
}

#[cfg(test)]
fn looks_like_forbidden_first_read(text: &str) -> bool {
    let lowered = text.to_lowercase();
    text.contains('\n')
        || lowered.contains("标题")
        || lowered.starts_with('#')
        || lowered.contains("总体来说写得很好")
        || lowered.contains("great job")
}

/// Keep a first-read reply to one line and at most 80 characters.
pub fn sanitize_first_read_reply(raw: &str) -> String {
    let line = collapse_to_single_line(raw.trim());
    truncate_chars(&line, FIRST_READ_MAX_CHARS)
}

#[cfg(test)]
pub fn first_read_reply_is_valid(reply: &str) -> bool {
    let trimmed = reply.trim();
    !trimmed.is_empty()
        && !trimmed.contains('\n')
        && char_count(trimmed) <= FIRST_READ_MAX_CHARS
        && !looks_like_forbidden_first_read(trimmed)
}

fn normalize_kind(kind: Option<&str>) -> Option<String> {
    match kind.map(str::trim) {
        Some("question" | "minimal_edit" | "angle" | "restate") => {
            kind.map(|value| value.trim().to_string())
        }
        _ => None,
    }
}

pub fn parse_first_read_output(raw: &str) -> ReaderModelOutput {
    let trimmed = raw.trim();
    if let Ok(parsed) = serde_json::from_str::<FirstReadReply>(trimmed) {
        let reply = sanitize_first_read_reply(parsed.reply.as_deref().unwrap_or(""));
        if !reply.is_empty() {
            return ReaderModelOutput {
                reply,
                candidate: None,
                kind: normalize_kind(parsed.kind.as_deref()),
                intent: None,
            };
        }
    }
    ReaderModelOutput {
        reply: sanitize_first_read_reply(trimmed),
        candidate: None,
        kind: None,
        intent: None,
    }
}

fn complete_candidate(candidate: Option<String>) -> Option<String> {
    candidate.and_then(|text| {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

/// Parse a follow-up model payload. Incomplete or undecidable results never
/// treat the explanation as a candidate draft.
pub fn parse_follow_up_output(raw: &str) -> ReaderModelOutput {
    let trimmed = raw.trim();
    let Ok(parsed) = serde_json::from_str::<FollowUpReply>(trimmed) else {
        return ReaderModelOutput {
            reply: trimmed.to_string(),
            candidate: None,
            kind: None,
            intent: None,
        };
    };
    let reply = parsed.reply.unwrap_or_default().trim().to_string();
    let intent = parsed
        .intent
        .as_deref()
        .map(str::trim)
        .filter(|value| *value == "discuss" || *value == "replace")
        .map(str::to_string);
    let candidate = if intent.as_deref() == Some("replace") {
        complete_candidate(parsed.candidate)
    } else {
        None
    };
    let reply = if reply.is_empty() {
        if candidate.is_some() {
            String::new()
        } else {
            trimmed.to_string()
        }
    } else {
        reply
    };
    ReaderModelOutput {
        reply,
        candidate,
        kind: None,
        intent,
    }
}

/// Compatibility wrapper used by older call sites. Candidate permission now
/// comes only from the structured payload.
#[cfg(test)]
pub fn parse_model_output(raw: &str, allow_candidate: bool) -> ReaderModelOutput {
    if allow_candidate {
        parse_follow_up_output(raw)
    } else {
        parse_first_read_output(raw)
    }
}

#[cfg(test)]
pub fn mock_first_read(kind: &str, reply: &str) -> String {
    serde_json::json!({ "kind": kind, "reply": reply }).to_string()
}

#[cfg(test)]
pub fn mock_follow_up(intent: &str, reply: &str, candidate: Option<&str>) -> String {
    serde_json::json!({
        "intent": intent,
        "reply": reply,
        "candidate": candidate,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_read_four_kinds_stay_single_line_and_within_eighty() {
        let cases = [
            ("question", "第二句的主语是谁？原文没写，只有作者能补。"),
            (
                "minimal_edit",
                "把“进行了讨论关于改道”收成“讨论了改道”，口气不变。",
            ),
            (
                "angle",
                "前文说河还在，后文却按已经改道来安排，这两处对不上。",
            ),
            ("restate", "核心是河流改道后，沿岸农田改种了耐旱作物。"),
        ];
        for (kind, reply) in cases {
            let parsed = parse_first_read_output(&mock_first_read(kind, reply));
            assert_eq!(parsed.kind.as_deref(), Some(kind));
            assert_eq!(parsed.candidate, None);
            assert!(first_read_reply_is_valid(&parsed.reply), "{}", parsed.reply);
            assert!(parsed.reply.chars().count() <= FIRST_READ_MAX_CHARS);
            assert!(!parsed.reply.contains('\n'));
        }
        const { assert!(FIRST_READ_PREFERRED_CHARS <= FIRST_READ_MAX_CHARS) };
    }

    #[test]
    fn first_read_sanitizer_flattens_and_caps_length() {
        let long = "一二三四五六七八九十".repeat(10);
        let parsed = parse_first_read_output(&format!("标题\n{long}"));
        assert!(!parsed.reply.contains('\n'));
        assert!(parsed.reply.chars().count() <= FIRST_READ_MAX_CHARS);
        assert_eq!(parsed.candidate, None);
    }

    #[test]
    fn natural_rewrite_uses_structured_replace_not_keywords() {
        let spoken = "这句话读着别扭，帮我顺一下，其余别动。";
        assert!(!spoken.contains("替换文本"));
        let raw = mock_follow_up("replace", "", Some("河流改道后，沿岸农田改种了耐旱作物。"));
        let parsed = parse_follow_up_output(&raw);
        assert_eq!(parsed.intent.as_deref(), Some("replace"));
        assert_eq!(
            parsed.candidate.as_deref(),
            Some("河流改道后，沿岸农田改种了耐旱作物。")
        );
    }

    #[test]
    fn unfamiliar_synonym_and_negation_do_not_use_a_local_whitelist() {
        let synonym = parse_follow_up_output(&mock_follow_up(
            "replace",
            "",
            Some("压缩后的完整选区正文。"),
        ));
        assert_eq!(synonym.candidate.as_deref(), Some("压缩后的完整选区正文。"));

        let negated = parse_follow_up_output(&mock_follow_up(
            "discuss",
            "你说先不要改写，我只复述核心：河流为何改道。",
            Some("不该出现的候选稿"),
        ));
        assert_eq!(negated.intent.as_deref(), Some("discuss"));
        assert_eq!(negated.candidate, None);
        assert!(negated.reply.contains("先不要改写"));
    }

    #[test]
    fn confirmation_and_hold_off_never_become_candidates() {
        for spoken_reply in [
            "你问我说明白了吗：核心是改道，层次是先因后果，这里不补因果。",
            "你听懂了吗：我听到的是先别改，只讨论层次。",
            "先别改。核心仍是河流改道，推测和亲历事实要分开。",
        ] {
            let parsed = parse_follow_up_output(&mock_follow_up(
                "discuss",
                spoken_reply,
                Some("误当作候选稿的解释"),
            ));
            assert_eq!(parsed.candidate, None);
            assert_eq!(parsed.reply, spoken_reply);
        }
    }

    #[test]
    fn clarification_then_replace_yields_a_full_draft() {
        let parsed = parse_follow_up_output(&mock_follow_up(
            "replace",
            "",
            Some("河流改道之后，下游村庄改从新河道取水。"),
        ));
        assert_eq!(
            parsed.candidate.as_deref(),
            Some("河流改道之后，下游村庄改从新河道取水。")
        );
    }

    #[test]
    fn incomplete_or_unstructured_output_never_promotes_explanation() {
        let incomplete = parse_follow_up_output(r#"{"reply":"核心是河流改道。"}"#);
        assert_eq!(incomplete.candidate, None);
        assert_eq!(incomplete.reply, "核心是河流改道。");

        let prose = parse_follow_up_output("核心是河流改道，建议把第二句写顺。");
        assert_eq!(prose.candidate, None);
        assert_eq!(prose.reply, "核心是河流改道，建议把第二句写顺。");

        let replace_without_body = parse_follow_up_output(
            r#"{"intent":"replace","reply":"可以改第二句。","candidate":""}"#,
        );
        assert_eq!(replace_without_body.candidate, None);
        assert_eq!(replace_without_body.reply, "可以改第二句。");
    }

    #[test]
    fn structured_candidate_is_dropped_unless_allowed() {
        let raw = mock_follow_up("replace", "核心是河流改道。", Some("改写后的句子"));
        let denied = parse_model_output(&raw, false);
        assert_eq!(denied.candidate, None);

        let allowed = parse_model_output(&raw, true);
        assert_eq!(allowed.candidate.as_deref(), Some("改写后的句子"));
    }

    #[test]
    fn follow_up_prompt_requires_structured_intent_and_approved_context() {
        assert!(FOLLOW_UP_SYSTEM.contains("intent"));
        assert!(FOLLOW_UP_SYSTEM.contains("discuss"));
        assert!(FOLLOW_UP_SYSTEM.contains("replace"));
        assert!(FOLLOW_UP_SYSTEM.contains("先别改"));
        assert!(
            FOLLOW_UP_SYSTEM.contains("Do not invent causal")
                || FOLLOW_UP_SYSTEM.contains("does not invent causal")
        );
        assert!(!FOLLOW_UP_SYSTEM.contains("explicitly asked to replace"));
        let prompt = follow_up_user_prompt("选文", "再问一句");
        assert!(prompt.contains("Spoken follow-up"));
        let prompt = follow_up_user_prompt_with_context("选文", "先确认理解", "再问一句");
        assert!(prompt.contains("Discussion so far"));
        assert!(prompt.contains("再问一句"));
        assert!(FIRST_READ_SYSTEM.contains("minimal_edit"));
        assert!(FIRST_READ_SYSTEM.contains("80"));
    }

    #[test]
    fn mock_payloads_are_local_and_do_not_call_a_real_model() {
        let raw = mock_follow_up("discuss", "只讨论，不改稿。", None);
        assert!(raw.contains("\"intent\":\"discuss\""));
        let parsed = parse_follow_up_output(&raw);
        assert_eq!(parsed.candidate, None);
    }
}
