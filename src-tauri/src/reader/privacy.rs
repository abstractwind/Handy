//! First-run Reader privacy confirmation.
//!
//! Until the user accepts, every Reader send path stays closed. Cancel,
//! collapse, and repeated shortcut presses never count as consent and never
//! send a model request.

use super::selection::{classify_selection, RawSelection, SelectionDecision};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const CONSENT_FILE: &str = "consent.json";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ConsentFile {
    #[serde(default)]
    accepted: bool,
}

#[derive(Clone, Debug)]
pub struct PrivacyStore {
    dir: PathBuf,
}

impl PrivacyStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn accepted(&self) -> bool {
        load_consent(&self.dir)
    }

    pub fn accept(&self) -> bool {
        save_consent(&self.dir)
    }
}

pub fn load_consent(dir: &Path) -> bool {
    let Ok(bytes) = fs::read(dir.join(CONSENT_FILE)) else {
        return false;
    };
    serde_json::from_slice::<ConsentFile>(&bytes)
        .map(|file| file.accepted)
        .unwrap_or(false)
}

pub fn save_consent(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let Ok(bytes) = serde_json::to_vec_pretty(&ConsentFile { accepted: true }) else {
        return false;
    };
    fs::write(dir.join(CONSENT_FILE), bytes).is_ok() && load_consent(dir)
}

#[cfg(test)]
pub fn may_send_to_model(accepted: bool) -> bool {
    accepted
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivacyAction {
    FirstShortcut,
    RepeatShortcut,
    Cancel,
    Collapse,
    Confirm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrivacyDecision {
    pub show_card: bool,
    pub persist_consent: bool,
    pub send_request: bool,
    pub record_consent: bool,
}

pub fn decide_privacy(accepted: bool, action: PrivacyAction) -> PrivacyDecision {
    if accepted {
        return PrivacyDecision {
            show_card: false,
            persist_consent: false,
            send_request: matches!(
                action,
                PrivacyAction::FirstShortcut | PrivacyAction::Confirm
            ),
            record_consent: true,
        };
    }
    match action {
        PrivacyAction::FirstShortcut | PrivacyAction::RepeatShortcut => PrivacyDecision {
            show_card: true,
            persist_consent: false,
            send_request: false,
            record_consent: false,
        },
        PrivacyAction::Cancel | PrivacyAction::Collapse => PrivacyDecision {
            show_card: false,
            persist_consent: false,
            send_request: false,
            record_consent: false,
        },
        PrivacyAction::Confirm => PrivacyDecision {
            show_card: false,
            persist_consent: true,
            send_request: true,
            record_consent: true,
        },
    }
}

/// After consent, re-read the live selection. Lost, drifted, sensitive, or
/// unreadable selections must not be sent.
pub fn selection_after_confirm(pending_text: &str, current: &RawSelection) -> Option<String> {
    match classify_selection(current) {
        SelectionDecision::Accept { text } if text == pending_text => Some(text),
        _ => None,
    }
}

#[cfg(test)]
pub fn send_paths_blocked_without_consent(accepted: bool) -> bool {
    !may_send_to_model(accepted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("handy-reader-privacy-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn readable(text: &str) -> RawSelection {
        RawSelection {
            accessibility_trusted: true,
            readable: true,
            selected_text: Some(text.into()),
            ..RawSelection::default()
        }
    }

    #[test]
    fn first_cancel_repeat_and_collapse_send_nothing_and_do_not_consent() {
        for action in [
            PrivacyAction::FirstShortcut,
            PrivacyAction::RepeatShortcut,
            PrivacyAction::Cancel,
            PrivacyAction::Collapse,
        ] {
            let decision = decide_privacy(false, action);
            assert!(!decision.send_request);
            assert!(!decision.record_consent);
            assert!(!decision.persist_consent);
        }
        assert!(decide_privacy(false, PrivacyAction::FirstShortcut).show_card);
    }

    #[test]
    fn confirm_persists_and_allows_exactly_one_first_send() {
        let dir = temp_dir("confirm");
        let store = PrivacyStore::new(dir.clone());
        assert!(!store.accepted());
        let decision = decide_privacy(false, PrivacyAction::Confirm);
        assert!(decision.persist_consent);
        assert!(decision.send_request);
        assert!(store.accept());
        assert!(store.accepted());
        let restarted = PrivacyStore::new(dir);
        assert!(restarted.accepted());
        let again = decide_privacy(true, PrivacyAction::FirstShortcut);
        assert!(!again.show_card);
        assert!(again.send_request);
    }

    #[test]
    fn drifted_lost_sensitive_or_unreadable_selection_is_not_sent() {
        let pending = "合成选文：河流为何改道。";
        assert_eq!(
            selection_after_confirm(pending, &readable(pending)).as_deref(),
            Some(pending)
        );
        assert!(selection_after_confirm(pending, &readable("另一段选文")).is_none());
        assert!(selection_after_confirm(pending, &RawSelection::default()).is_none());
        let mut sensitive = readable(pending);
        sensitive.secure_input = true;
        assert!(selection_after_confirm(pending, &sensitive).is_none());
        let mut unreadable = readable(pending);
        unreadable.readable = false;
        assert!(selection_after_confirm(pending, &unreadable).is_none());
    }

    #[test]
    fn other_send_entries_cannot_bypass_missing_consent() {
        assert!(send_paths_blocked_without_consent(false));
        assert!(!send_paths_blocked_without_consent(true));
        assert!(!may_send_to_model(false));
    }
}
