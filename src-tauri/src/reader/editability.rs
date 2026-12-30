//! Decide whether the focused control can accept a replacement.
//!
//! `AXEnabled` alone is not enough. Read-only pages may still be read,
//! followed up, and copied. Adopt stays hidden unless writability is
//! confirmed.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditabilityInput {
    pub enabled: Option<bool>,
    pub role: Option<String>,
    pub subrole: Option<String>,
    pub value_settable: Option<bool>,
    pub selected_text_settable: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Editability {
    Writable,
    ReadOnly,
    Unknown,
}

impl Editability {
    pub fn allows_adopt(self) -> bool {
        matches!(self, Self::Writable)
    }
}

fn role_looks_readonly(role: Option<&str>) -> bool {
    let Some(role) = role else {
        return false;
    };
    let lowered = role.to_ascii_lowercase();
    lowered.contains("static")
        || lowered.contains("heading")
        || lowered == "axwebarea"
        || lowered == "aximage"
        || lowered.contains("link")
}

fn role_looks_text_input(role: Option<&str>) -> bool {
    let Some(role) = role else {
        return false;
    };
    let lowered = role.to_ascii_lowercase();
    lowered.contains("textarea")
        || lowered.contains("textfield")
        || lowered.contains("combobox")
        || lowered.contains("text")
}

/// Classify writability. Unknown never allows adopt.
pub fn classify_editability(input: &EditabilityInput) -> Editability {
    if input.enabled == Some(false) {
        return Editability::ReadOnly;
    }
    if role_looks_readonly(input.role.as_deref()) || role_looks_readonly(input.subrole.as_deref()) {
        // A web area can still host a contenteditable field. Only treat it as
        // writable when a settable attribute was confirmed.
        if input.value_settable != Some(true) && input.selected_text_settable != Some(true) {
            return Editability::ReadOnly;
        }
    }
    if input.value_settable == Some(true) || input.selected_text_settable == Some(true) {
        return Editability::Writable;
    }
    if input.value_settable == Some(false) && input.selected_text_settable != Some(true) {
        return Editability::ReadOnly;
    }
    if input.selected_text_settable == Some(false) && input.value_settable != Some(true) {
        return Editability::ReadOnly;
    }
    // AXEnabled true, or a text-like role, still does not prove writability.
    let _ = role_looks_text_input(input.role.as_deref());
    Editability::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled_text_area() -> EditabilityInput {
        EditabilityInput {
            enabled: Some(true),
            role: Some("AXTextArea".into()),
            subrole: None,
            value_settable: None,
            selected_text_settable: None,
        }
    }

    #[test]
    fn ax_enabled_alone_does_not_prove_writable() {
        assert_eq!(
            classify_editability(&enabled_text_area()),
            Editability::Unknown
        );
        assert!(!classify_editability(&enabled_text_area()).allows_adopt());
    }

    #[test]
    fn settable_value_is_writable() {
        let mut input = enabled_text_area();
        input.value_settable = Some(true);
        assert_eq!(classify_editability(&input), Editability::Writable);
        assert!(classify_editability(&input).allows_adopt());
    }

    #[test]
    fn readonly_web_selection_cannot_adopt() {
        let input = EditabilityInput {
            enabled: Some(true),
            role: Some("AXWebArea".into()),
            subrole: None,
            value_settable: Some(false),
            selected_text_settable: Some(false),
        };
        assert_eq!(classify_editability(&input), Editability::ReadOnly);
        assert!(!classify_editability(&input).allows_adopt());
    }

    #[test]
    fn disabled_control_is_readonly() {
        let mut input = enabled_text_area();
        input.enabled = Some(false);
        input.value_settable = Some(true);
        assert_eq!(classify_editability(&input), Editability::ReadOnly);
    }

    #[test]
    fn writable_then_readonly_must_refuse_adopt() {
        let mut input = enabled_text_area();
        input.value_settable = Some(true);
        assert!(classify_editability(&input).allows_adopt());
        input.value_settable = Some(false);
        input.selected_text_settable = Some(false);
        assert!(!classify_editability(&input).allows_adopt());
    }

    #[test]
    fn unknown_settable_flags_do_not_allow_adopt() {
        let input = EditabilityInput {
            enabled: None,
            role: Some("AXTextField".into()),
            ..EditabilityInput::default()
        };
        assert_eq!(classify_editability(&input), Editability::Unknown);
        assert!(!Editability::Unknown.allows_adopt());
    }
}
