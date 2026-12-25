//! Post-process prompt names: persist a collapsed form, compare ignoring
//! English case, keep stored duplicates unique on load, and reject collisions
//! on create or update.

use crate::settings::LLMPrompt;
use std::collections::{HashMap, HashSet};

/// Trim ends and collapse every whitespace run to a single ASCII space.
pub fn normalize_prompt_name(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comparison key: normalized name with ASCII letters lowercased.
pub fn prompt_name_key(name: &str) -> String {
    normalize_prompt_name(name)
        .chars()
        .map(|c| {
            if c.is_ascii_alphabetic() {
                c.to_ascii_lowercase()
            } else {
                c
            }
        })
        .collect()
}

pub fn prompt_names_match(a: &str, b: &str) -> bool {
    prompt_name_key(a) == prompt_name_key(b)
}

pub fn prompt_bodies_match(a: &str, b: &str) -> bool {
    a.trim() == b.trim()
}

pub fn find_name_conflict<'a>(
    prompts: &'a [LLMPrompt],
    name: &str,
    exclude_id: Option<&str>,
) -> Option<&'a LLMPrompt> {
    let key = prompt_name_key(name);
    if key.is_empty() {
        return None;
    }
    prompts.iter().find(|prompt| {
        exclude_id != Some(prompt.id.as_str()) && prompt_names_match(&prompt.name, name)
    })
}

pub fn find_reusable_prompt<'a>(
    prompts: &'a [LLMPrompt],
    name: &str,
    body: &str,
) -> Option<&'a LLMPrompt> {
    let key = prompt_name_key(name);
    if key.is_empty() {
        return None;
    }
    prompts.iter().find(|prompt| {
        prompt_name_key(&prompt.name) == key && prompt_bodies_match(&prompt.prompt, body)
    })
}

pub fn unique_prompt_id(existing: &[LLMPrompt], millis: i64) -> String {
    let base = format!("prompt_{millis}");
    if !existing.iter().any(|prompt| prompt.id == base) {
        return base;
    }
    let mut n = 1;
    loop {
        let candidate = format!("prompt_{millis}_{n}");
        if !existing.iter().any(|prompt| prompt.id == candidate) {
            return candidate;
        }
        n += 1;
    }
}

fn occupied_keys(prompts: &[LLMPrompt]) -> HashSet<String> {
    prompts
        .iter()
        .map(|prompt| prompt_name_key(&prompt.name))
        .filter(|key| !key.is_empty())
        .collect()
}

fn next_disambiguated_name(base_name: &str, occupied: &HashSet<String>) -> String {
    let base = normalize_prompt_name(base_name);
    let mut n = 2;
    loop {
        let candidate = format!("{base} ({n})");
        if !occupied.contains(&prompt_name_key(&candidate)) {
            return candidate;
        }
        n += 1;
    }
}

/// Keep the selected prompt in a duplicate-name group, otherwise the first.
/// Remaining members get ` (2)`, ` (3)`, … skipping every occupied name.
/// IDs and bodies stay unchanged. Returns whether any name changed.
pub fn disambiguate_prompt_names(
    prompts: &mut [LLMPrompt],
    selected_id: Option<&str>,
) -> bool {
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for (index, prompt) in prompts.iter().enumerate() {
        let key = prompt_name_key(&prompt.name);
        if key.is_empty() {
            continue;
        }
        groups
            .entry(key.clone())
            .and_modify(|members| members.push(index))
            .or_insert_with(|| {
                order.push(key);
                vec![index]
            });
    }

    let mut occupied = occupied_keys(prompts);
    let mut changed = false;

    for key in order {
        let members = match groups.get(&key) {
            Some(members) if members.len() > 1 => members.clone(),
            _ => continue,
        };
        let keeper = selected_id
            .and_then(|id| {
                members
                    .iter()
                    .copied()
                    .find(|&index| prompts[index].id == id)
            })
            .unwrap_or(members[0]);

        for index in members {
            if index == keeper {
                continue;
            }
            let new_name = next_disambiguated_name(&prompts[index].name, &occupied);
            occupied.insert(prompt_name_key(&new_name));
            prompts[index].name = new_name;
            changed = true;
        }
    }

    changed
}

pub fn add_prompt(
    prompts: &mut Vec<LLMPrompt>,
    name: String,
    prompt: String,
    millis: i64,
) -> Result<LLMPrompt, String> {
    let name = normalize_prompt_name(&name);
    let prompt = prompt.trim().to_string();
    if name.is_empty() || prompt.is_empty() {
        return Err("Prompt name and instructions cannot be blank".to_string());
    }

    if let Some(existing) = find_reusable_prompt(prompts, &name, &prompt) {
        return Ok(existing.clone());
    }
    if find_name_conflict(prompts, &name, None).is_some() {
        return Err("A prompt with this name already exists".to_string());
    }

    let new_prompt = LLMPrompt {
        id: unique_prompt_id(prompts, millis),
        name,
        prompt,
    };
    prompts.push(new_prompt.clone());
    Ok(new_prompt)
}

pub fn update_prompt(
    prompts: &mut [LLMPrompt],
    id: &str,
    name: String,
    prompt: String,
) -> Result<(), String> {
    let name = normalize_prompt_name(&name);
    let prompt = prompt.trim().to_string();
    if name.is_empty() || prompt.is_empty() {
        return Err("Prompt name and instructions cannot be blank".to_string());
    }
    if find_name_conflict(prompts, &name, Some(id)).is_some() {
        return Err("A prompt with this name already exists".to_string());
    }
    if let Some(existing) = prompts.iter_mut().find(|item| item.id == id) {
        existing.name = name;
        existing.prompt = prompt;
        Ok(())
    } else {
        Err(format!("Prompt with id '{id}' not found"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt(id: &str, name: &str, body: &str) -> LLMPrompt {
        LLMPrompt {
            id: id.to_string(),
            name: name.to_string(),
            prompt: body.to_string(),
        }
    }

    #[test]
    fn normalize_trims_and_collapses_whitespace() {
        assert_eq!(normalize_prompt_name("  Foo   Bar  "), "Foo Bar");
        assert_eq!(normalize_prompt_name("\tFoo\nBar\t"), "Foo Bar");
    }

    #[test]
    fn name_compare_ignores_english_case_only() {
        assert!(prompt_names_match("Alpha", "alpha"));
        assert!(prompt_names_match("  ALPHA  PROMPT ", "alpha prompt"));
        assert!(!prompt_names_match("Alpha", "Beta"));
    }

    #[test]
    fn body_compare_trims_then_matches_exactly() {
        assert!(prompt_bodies_match("  hello  ", "hello"));
        assert!(!prompt_bodies_match("Hello", "hello"));
        assert!(!prompt_bodies_match("hello world", "hello  world"));
    }

    #[test]
    fn add_rejects_blank_and_conflicting_names() {
        let mut prompts = vec![prompt("a", "Alpha", "Body A")];
        assert!(add_prompt(&mut prompts, "   ".into(), "Body".into(), 1).is_err());
        assert!(add_prompt(&mut prompts, "Alpha".into(), "   ".into(), 1).is_err());
        assert!(add_prompt(&mut prompts, "  ALPHA  ".into(), "Other".into(), 1).is_err());
        assert_eq!(prompts.len(), 1);
        assert_eq!(prompts[0].name, "Alpha");
    }

    #[test]
    fn add_reuses_same_name_and_body() {
        let mut prompts = vec![prompt("a", "Alpha", "Body A")];
        let reused = add_prompt(
            &mut prompts,
            "  alpha  ".into(),
            "  Body A  ".into(),
            99,
        )
        .unwrap();
        assert_eq!(reused.id, "a");
        assert_eq!(prompts.len(), 1);
    }

    #[test]
    fn add_persists_normalized_unique_name() {
        let mut prompts = vec![prompt("a", "Alpha", "Body A")];
        let created = add_prompt(
            &mut prompts,
            "  Beta   Prompt  ".into(),
            "  Body B  ".into(),
            42,
        )
        .unwrap();
        assert_eq!(created.id, "prompt_42");
        assert_eq!(created.name, "Beta Prompt");
        assert_eq!(created.prompt, "Body B");
        assert_eq!(prompts.len(), 2);
    }

    #[test]
    fn update_allows_self_case_and_space_changes() {
        let mut prompts = vec![
            prompt("a", "Alpha", "Body A"),
            prompt("b", "Beta", "Body B"),
        ];
        update_prompt(&mut prompts, "b", "  BETA  ".into(), "Body B".into()).unwrap();
        assert_eq!(prompts[1].name, "BETA");
        update_prompt(&mut prompts, "b", "Beta".into(), "  New body  ".into()).unwrap();
        assert_eq!(prompts[1].prompt, "New body");
    }

    #[test]
    fn update_rejects_other_prompt_name_even_when_body_matches() {
        let mut prompts = vec![
            prompt("a", "Alpha", "Same"),
            prompt("b", "Beta", "Same"),
        ];
        assert!(update_prompt(&mut prompts, "b", "alpha".into(), "Same".into()).is_err());
        assert_eq!(prompts[1].name, "Beta");
        assert_eq!(prompts[0].name, "Alpha");
    }

    #[test]
    fn same_millisecond_ids_stay_unique() {
        let existing = vec![prompt("prompt_7", "Alpha", "A")];
        assert_eq!(unique_prompt_id(&existing, 7), "prompt_7_1");
        let existing = vec![
            prompt("prompt_7", "Alpha", "A"),
            prompt("prompt_7_1", "Beta", "B"),
        ];
        assert_eq!(unique_prompt_id(&existing, 7), "prompt_7_2");
    }

    #[test]
    fn load_keeps_selected_original_name_and_skips_taken_suffix() {
        let mut prompts = vec![
            prompt("a", "Note", "A"),
            prompt("b", "note", "B"),
            prompt("c", "Note (2)", "C"),
        ];
        assert!(disambiguate_prompt_names(&mut prompts, Some("b")));
        assert_eq!(prompts[1].name, "note");
        assert_eq!(prompts[0].name, "Note (3)");
        assert_eq!(prompts[2].name, "Note (2)");
        assert_eq!(prompts[0].id, "a");
        assert_eq!(prompts[0].prompt, "A");
        assert_eq!(prompts[1].prompt, "B");
    }

    #[test]
    fn load_without_selected_keeps_first_and_is_idempotent() {
        let mut prompts = vec![
            prompt("a", "Dup", "A"),
            prompt("b", "dup", "B"),
        ];
        assert!(disambiguate_prompt_names(&mut prompts, None));
        assert_eq!(prompts[0].name, "Dup");
        assert_eq!(prompts[1].name, "dup (2)");
        assert!(!disambiguate_prompt_names(&mut prompts, None));
        assert_eq!(prompts[1].name, "dup (2)");
    }

    #[test]
    fn load_both_orderings_keep_first_when_unselected() {
        let mut first = vec![
            prompt("a", "Same", "A"),
            prompt("b", "same", "B"),
        ];
        disambiguate_prompt_names(&mut first, None);
        assert_eq!(first[0].name, "Same");
        assert_eq!(first[1].name, "same (2)");

        let mut second = vec![
            prompt("b", "same", "B"),
            prompt("a", "Same", "A"),
        ];
        disambiguate_prompt_names(&mut second, None);
        assert_eq!(second[0].name, "same");
        assert_eq!(second[1].name, "Same (2)");
    }
}
