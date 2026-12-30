//! Decide whether the current selection is safe to send to the reader model.
//!
//! Classification is pure so unit tests can cover empty, blank, unreadable,
//! and password/sensitive fields without touching the real accessibility API
//! or the clipboard.

/// Snapshot of whatever the platform could read about the focused selection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RawSelection {
    pub accessibility_trusted: bool,
    pub secure_input: bool,
    pub readable: bool,
    pub role: Option<String>,
    pub subrole: Option<String>,
    pub selected_text: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectReason {
    NoSelection,
    Blank,
    Unreadable,
    Sensitive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectionDecision {
    Accept { text: String },
    Reject(RejectReason),
}

impl SelectionDecision {
    pub fn accepted_text(&self) -> Option<&str> {
        match self {
            Self::Accept { text } => Some(text),
            Self::Reject(_) => None,
        }
    }
}

/// Classify a platform snapshot. Never falls back to the clipboard or to
/// reading the whole page.
pub fn classify_selection(raw: &RawSelection) -> SelectionDecision {
    if is_sensitive(raw) {
        return SelectionDecision::Reject(RejectReason::Sensitive);
    }
    if !raw.accessibility_trusted || !raw.readable {
        return SelectionDecision::Reject(RejectReason::Unreadable);
    }
    let Some(text) = raw.selected_text.as_deref() else {
        return SelectionDecision::Reject(RejectReason::NoSelection);
    };
    if text.is_empty() {
        return SelectionDecision::Reject(RejectReason::NoSelection);
    }
    if text.trim().is_empty() {
        return SelectionDecision::Reject(RejectReason::Blank);
    }
    SelectionDecision::Accept {
        text: text.to_string(),
    }
}

pub fn is_sensitive(raw: &RawSelection) -> bool {
    if raw.secure_input {
        return true;
    }
    role_is_sensitive(raw.role.as_deref()) || role_is_sensitive(raw.subrole.as_deref())
}

fn role_is_sensitive(role: Option<&str>) -> bool {
    let Some(role) = role else {
        return false;
    };
    let lowered = role.to_ascii_lowercase();
    lowered.contains("secure")
        || lowered.contains("password")
        || lowered == "axsecuretextfield"
        || lowered.contains("credit")
}

/// Read the current selection through the platform adapter, then classify it.
pub fn read_and_classify() -> (RawSelection, SelectionDecision) {
    let raw = platform_read();
    let decision = classify_selection(&raw);
    (raw, decision)
}

fn platform_read() -> RawSelection {
    #[cfg(target_os = "macos")]
    {
        super::selection_ax::read_focused_selection()
    }
    #[cfg(not(target_os = "macos"))]
    {
        RawSelection {
            accessibility_trusted: false,
            readable: false,
            ..RawSelection::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn readable(text: Option<&str>) -> RawSelection {
        RawSelection {
            accessibility_trusted: true,
            secure_input: false,
            readable: true,
            role: Some("AXTextArea".into()),
            subrole: None,
            selected_text: text.map(str::to_string),
        }
    }

    #[test]
    fn accepts_a_normal_non_blank_selection() {
        let decision = classify_selection(&readable(Some("The river cut through the valley.")));
        assert_eq!(
            decision,
            SelectionDecision::Accept {
                text: "The river cut through the valley.".into()
            }
        );
    }

    #[test]
    fn rejects_missing_selection_without_calling_a_model() {
        assert_eq!(
            classify_selection(&readable(None)),
            SelectionDecision::Reject(RejectReason::NoSelection)
        );
        assert_eq!(
            classify_selection(&readable(Some(""))),
            SelectionDecision::Reject(RejectReason::NoSelection)
        );
    }

    #[test]
    fn rejects_whitespace_only_selection() {
        assert_eq!(
            classify_selection(&readable(Some("  \n\t  "))),
            SelectionDecision::Reject(RejectReason::Blank)
        );
    }

    #[test]
    fn rejects_unreadable_or_untrusted_targets() {
        let mut raw = readable(Some("secret notes"));
        raw.readable = false;
        assert_eq!(
            classify_selection(&raw),
            SelectionDecision::Reject(RejectReason::Unreadable)
        );

        raw.readable = true;
        raw.accessibility_trusted = false;
        assert_eq!(
            classify_selection(&raw),
            SelectionDecision::Reject(RejectReason::Unreadable)
        );
    }

    #[test]
    fn rejects_password_and_secure_fields() {
        let mut raw = readable(Some("hunter2"));
        raw.subrole = Some("AXSecureTextField".into());
        assert_eq!(
            classify_selection(&raw),
            SelectionDecision::Reject(RejectReason::Sensitive)
        );

        raw.subrole = None;
        raw.role = Some("AXSecureTextField".into());
        assert_eq!(
            classify_selection(&raw),
            SelectionDecision::Reject(RejectReason::Sensitive)
        );

        raw.role = Some("AXTextField".into());
        raw.secure_input = true;
        assert_eq!(
            classify_selection(&raw),
            SelectionDecision::Reject(RejectReason::Sensitive)
        );
    }

    #[test]
    fn sensitive_check_wins_over_unreadable() {
        let raw = RawSelection {
            accessibility_trusted: false,
            secure_input: true,
            readable: false,
            selected_text: Some("should-not-leak".into()),
            ..RawSelection::default()
        };
        assert_eq!(
            classify_selection(&raw),
            SelectionDecision::Reject(RejectReason::Sensitive)
        );
    }
}
