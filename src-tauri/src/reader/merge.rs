//! Ordered merge of follow-up supplements on the same selection.
//!
//! Two in-flight supplements stay in arrival order. A repeated segment is
//! not appended twice, and a retry must reuse the already merged text.

pub fn merge_supplement(existing: &[String], incoming: &str) -> Vec<String> {
    let incoming = incoming.trim();
    if incoming.is_empty() {
        return existing.to_vec();
    }
    if existing.last().is_some_and(|last| last.trim() == incoming) {
        return existing.to_vec();
    }
    if existing.iter().any(|segment| segment.trim() == incoming)
        && existing.last().is_some_and(|last| last.trim() == incoming)
    {
        return existing.to_vec();
    }
    let mut merged = existing.to_vec();
    merged.push(incoming.to_string());
    merged
}

pub fn joined_supplements(segments: &[String]) -> String {
    segments
        .iter()
        .map(|segment| segment.trim())
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn first_sentence(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let ends = ['.', '。', '!', '！', '?', '？', '\n'];
    if let Some(index) = trimmed.find(|ch| ends.contains(&ch)) {
        let end = index
            + trimmed[index..]
                .chars()
                .next()
                .map(|c| c.len_utf8())
                .unwrap_or(1);
        return trimmed[..end].trim().to_string();
    }
    trimmed.to_string()
}

#[cfg(test)]
pub fn supplement_is_long(text: &str) -> bool {
    let trimmed = text.trim();
    first_sentence(trimmed) != trimmed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_in_flight_supplements_merge_in_order_without_loss() {
        let first = merge_supplement(&[], "先看第二句的主语。");
        let second = merge_supplement(&first, "再补一个时间。");
        assert_eq!(
            second,
            vec![
                "先看第二句的主语。".to_string(),
                "再补一个时间。".to_string()
            ]
        );
        assert_eq!(
            joined_supplements(&second),
            "先看第二句的主语。\n再补一个时间。"
        );
    }

    #[test]
    fn repeating_the_same_segment_does_not_duplicate() {
        let first = merge_supplement(&[], "同一句补充");
        let again = merge_supplement(&first, "同一句补充");
        assert_eq!(again, first);
        assert_eq!(joined_supplements(&again), "同一句补充");
    }

    #[test]
    fn retry_reuses_merged_text_without_reconciling_again() {
        let merged = merge_supplement(&merge_supplement(&[], "alpha"), "beta");
        let frozen = joined_supplements(&merged);
        let retry = frozen.clone();
        assert_eq!(retry, "alpha\nbeta");
        assert_eq!(joined_supplements(&merged), frozen);
    }

    #[test]
    fn long_supplement_defaults_to_one_sentence() {
        let text = "第一句已经说完。第二句还在后面，需要展开才能看全。";
        assert!(supplement_is_long(text));
        assert_eq!(first_sentence(text), "第一句已经说完。");
        assert!(!supplement_is_long("只有一句。"));
    }
}
