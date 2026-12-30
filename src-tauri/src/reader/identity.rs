//! Handy Reader identity: a separate app name, bundle identifier, and
//! default shortcuts so this build can sit next to original Handy.

use std::sync::atomic::{AtomicBool, Ordering};

/// Bundle identifier used by the Handy Reader build config.
pub const READER_IDENTIFIER: &str = "com.handy.reader";
/// Product name shown in the tray, window title, and system permission lists.
pub const READER_PRODUCT_NAME: &str = "Handy Reader";
/// Original Handy identifier; Reader must never reuse it.
pub const ORIGINAL_IDENTIFIER: &str = "com.pais.handy";

static READER_ACTIVE: AtomicBool = AtomicBool::new(false);

/// True when this process was built or launched as Handy Reader.
pub fn reader_build_requested() -> bool {
    cfg!(feature = "reader")
        || std::env::var("HANDY_READER")
            .ok()
            .is_some_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
}

pub fn is_reader_identifier(identifier: &str) -> bool {
    identifier == READER_IDENTIFIER && identifier != ORIGINAL_IDENTIFIER
}

/// Mark this process as Handy Reader. Safe to call more than once.
pub fn activate() {
    READER_ACTIVE.store(true, Ordering::SeqCst);
}

pub fn activate_if_identifier(identifier: &str) {
    if is_reader_identifier(identifier) || reader_build_requested() {
        activate();
    }
}

pub fn is_active() -> bool {
    READER_ACTIVE.load(Ordering::SeqCst) || reader_build_requested()
}

pub fn product_name() -> &'static str {
    if is_active() {
        READER_PRODUCT_NAME
    } else {
        "Handy"
    }
}

/// Default dictation shortcuts for this identity.
///
/// Reader uses Fn / Ctrl+Fn so it does not fight original Handy's
/// Option+Space defaults when both apps are installed.
pub fn default_transcribe_shortcut() -> &'static str {
    default_transcribe_shortcut_for(is_active())
}

pub fn default_post_process_shortcut() -> &'static str {
    default_post_process_shortcut_for(is_active())
}

pub fn default_transcribe_shortcut_for(reader: bool) -> &'static str {
    if reader {
        #[cfg(target_os = "macos")]
        {
            return "fn";
        }
        #[cfg(not(target_os = "macos"))]
        {
            return "ctrl+space";
        }
    }
    original_handy_defaults().0
}

pub fn default_post_process_shortcut_for(reader: bool) -> &'static str {
    if reader {
        #[cfg(target_os = "macos")]
        {
            return "control+fn";
        }
        #[cfg(not(target_os = "macos"))]
        {
            return "ctrl+shift+space";
        }
    }
    original_handy_defaults().1
}

pub fn default_reader_shortcut() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "control+option"
    }
    #[cfg(not(target_os = "macos"))]
    {
        "ctrl+alt"
    }
}

/// Original Handy defaults, used to prove Reader shortcuts do not overlap.
pub fn original_handy_defaults() -> (&'static str, &'static str) {
    #[cfg(target_os = "macos")]
    {
        ("option+space", "option+shift+space")
    }
    #[cfg(target_os = "windows")]
    {
        ("ctrl+space", "ctrl+shift+space")
    }
    #[cfg(target_os = "linux")]
    {
        ("ctrl+alt+space", "ctrl+alt+shift+space")
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        ("alt+space", "alt+shift+space")
    }
}

#[cfg(test)]
pub fn shortcuts_overlap(a: &str, b: &str) -> bool {
    normalize_shortcut(a) == normalize_shortcut(b)
}

#[cfg(test)]
fn normalize_shortcut(raw: &str) -> String {
    let mut parts: Vec<String> = raw
        .split('+')
        .map(|part| match part.trim().to_lowercase().as_str() {
            "ctrl" => "control".to_string(),
            "cmd" | "meta" | "super" | "win" | "windows" => "command".to_string(),
            "alt" => "option".to_string(),
            other => other.to_string(),
        })
        .collect();
    parts.sort();
    parts.join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_identifier_is_distinct_from_original_handy() {
        assert_ne!(READER_IDENTIFIER, ORIGINAL_IDENTIFIER);
        assert!(is_reader_identifier(READER_IDENTIFIER));
        assert!(!is_reader_identifier(ORIGINAL_IDENTIFIER));
    }

    #[test]
    fn reader_defaults_do_not_steal_original_handy_shortcuts() {
        let (original_dictate, original_polish) = original_handy_defaults();
        assert!(!shortcuts_overlap(
            default_transcribe_shortcut_for(true),
            original_dictate
        ));
        assert!(!shortcuts_overlap(
            default_post_process_shortcut_for(true),
            original_polish
        ));
        assert!(!shortcuts_overlap(
            default_reader_shortcut(),
            default_transcribe_shortcut_for(true)
        ));
        assert!(!shortcuts_overlap(
            default_reader_shortcut(),
            default_post_process_shortcut_for(true)
        ));
        assert!(!shortcuts_overlap(
            default_reader_shortcut(),
            original_dictate
        ));
        assert_eq!(default_transcribe_shortcut_for(false), original_dictate);
        assert_eq!(default_post_process_shortcut_for(false), original_polish);
    }

    #[test]
    fn shortcut_aliases_normalize_before_overlap_check() {
        assert!(shortcuts_overlap("ctrl+option", "control+alt"));
        assert!(!shortcuts_overlap("fn", "control+fn"));
    }
}
