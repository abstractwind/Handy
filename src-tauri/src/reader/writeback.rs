//! Safe adopt/write-back: verify the original target, paste once, read back,
//! and restore the clipboard only while this turn still owns it.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextRange {
    pub start: usize,
    pub end: usize,
}

impl TextRange {
    pub fn new(start: usize, end: usize) -> Option<Self> {
        (start <= end).then_some(Self { start, end })
    }

    pub fn slice<'a>(&self, text: &'a str) -> Option<&'a str> {
        text.get(self.start..self.end)
    }
}

/// Identity of the original focused control and selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetSnapshot {
    pub app_id: String,
    pub control_id: String,
    pub document: String,
    pub range: TextRange,
    pub selected_text: String,
    pub writable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardBackup {
    Empty,
    Text(String),
    /// Image, files, or mixed formats this baton cannot restore safely.
    Unsafe,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VerifyFailure {
    AppChanged,
    ControlChanged,
    SelectionMoved,
    TextChanged,
    NotWritable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteOutcome {
    Written,
    Unconfirmed,
    Refused(RefuseReason),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefuseReason {
    Verify(VerifyFailure),
    ClipboardUnsafe,
    PasteFailed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestoreDecision {
    RestoreBackup,
    KeepCurrent,
}

/// Distinguish identical strings that sit at different offsets.
pub fn verify_target(
    original: &TargetSnapshot,
    current: &TargetSnapshot,
) -> Result<(), VerifyFailure> {
    if original.app_id != current.app_id {
        return Err(VerifyFailure::AppChanged);
    }
    if original.control_id != current.control_id {
        return Err(VerifyFailure::ControlChanged);
    }
    if !current.writable {
        return Err(VerifyFailure::NotWritable);
    }
    if original.range != current.range {
        return Err(VerifyFailure::SelectionMoved);
    }
    if original.selected_text != current.selected_text {
        return Err(VerifyFailure::TextChanged);
    }
    match current.range.slice(&current.document) {
        Some(slice) if slice == original.selected_text => Ok(()),
        _ => Err(VerifyFailure::TextChanged),
    }
}

pub fn expected_document(original: &TargetSnapshot, replacement: &str) -> Option<String> {
    let prefix = original.document.get(..original.range.start)?;
    let suffix = original.document.get(original.range.end..)?;
    Some(format!("{prefix}{replacement}{suffix}"))
}

pub fn readback_matches(original: &TargetSnapshot, after: &str, replacement: &str) -> bool {
    expected_document(original, replacement).is_some_and(|expected| expected == after)
}

pub fn clipboard_restore_decision(current: Option<&str>, temporary: &str) -> RestoreDecision {
    match current {
        Some(text) if text == temporary => RestoreDecision::RestoreBackup,
        None if temporary.is_empty() => RestoreDecision::RestoreBackup,
        _ => RestoreDecision::KeepCurrent,
    }
}

pub fn can_backup_clipboard(backup: &ClipboardBackup) -> bool {
    !matches!(backup, ClipboardBackup::Unsafe)
}

/// One adopt attempt. `paste_once` must perform a single paste and never retry.
pub fn adopt_once(
    original: &TargetSnapshot,
    current: &TargetSnapshot,
    replacement: &str,
    clipboard: &ClipboardBackup,
    paste_once: impl FnOnce() -> Result<String, ()>,
) -> WriteOutcome {
    if let Err(failure) = verify_target(original, current) {
        return WriteOutcome::Refused(RefuseReason::Verify(failure));
    }
    if !can_backup_clipboard(clipboard) {
        return WriteOutcome::Refused(RefuseReason::ClipboardUnsafe);
    }
    match paste_once() {
        Ok(after) if readback_matches(original, &after, replacement) => WriteOutcome::Written,
        Ok(_) => WriteOutcome::Unconfirmed,
        Err(()) => WriteOutcome::Refused(RefuseReason::PasteFailed),
    }
}

/// Simulated document used by unit tests. Production write-back talks to AX.
#[cfg(test)]
#[derive(Clone, Debug)]
pub struct FakeTarget {
    pub snapshot: TargetSnapshot,
    pub ignore_paste: bool,
    pub paste_count: u32,
}

#[cfg(test)]
impl FakeTarget {
    pub fn paste_once(&mut self, replacement: &str) -> Result<String, ()> {
        self.paste_count = self.paste_count.saturating_add(1);
        if self.ignore_paste {
            return Ok(self.snapshot.document.clone());
        }
        let next = expected_document(&self.snapshot, replacement).ok_or(())?;
        let new_end = self.snapshot.range.start + replacement.len();
        self.snapshot.document = next.clone();
        self.snapshot.range = TextRange {
            start: self.snapshot.range.start,
            end: new_end,
        };
        self.snapshot.selected_text = replacement.to_string();
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(document: &str, start: usize, end: usize) -> TargetSnapshot {
        TargetSnapshot {
            app_id: "com.example.notes".into(),
            control_id: "field-1".into(),
            document: document.into(),
            range: TextRange::new(start, end).unwrap(),
            selected_text: document[start..end].into(),
            writable: true,
        }
    }

    #[test]
    fn normal_replace_keeps_surrounding_text() {
        let original = snapshot("Keep [OLD] tail", 6, 9);
        let mut target = FakeTarget {
            snapshot: original.clone(),
            ignore_paste: false,
            paste_count: 0,
        };
        let current = target.snapshot.clone();
        let outcome = adopt_once(
            &original,
            &current,
            "NEW",
            &ClipboardBackup::Text("user clip".into()),
            || target.paste_once("NEW").map_err(|_| ()),
        );
        assert_eq!(outcome, WriteOutcome::Written);
        assert_eq!(target.snapshot.document, "Keep [NEW] tail");
        assert_eq!(target.paste_count, 1);
    }

    #[test]
    fn drifted_target_is_refused_without_pasting() {
        let original = snapshot("alpha beta", 0, 5);
        let mut current = original.clone();
        current.app_id = "com.other.app".into();
        let mut paste_count = 0;
        let outcome = adopt_once(
            &original,
            &current,
            "ALPHA",
            &ClipboardBackup::Empty,
            || {
                paste_count += 1;
                Ok("ALPHA beta".into())
            },
        );
        assert_eq!(
            outcome,
            WriteOutcome::Refused(RefuseReason::Verify(VerifyFailure::AppChanged))
        );
        assert_eq!(paste_count, 0);
    }

    #[test]
    fn identical_text_at_different_offsets_is_not_the_same_selection() {
        let document = "repeat here and repeat there";
        let first = snapshot(document, 0, 6);
        let second = snapshot(document, 16, 22);
        assert_eq!(first.selected_text, second.selected_text);
        assert_eq!(
            verify_target(&first, &second),
            Err(VerifyFailure::SelectionMoved)
        );
        assert!(verify_target(&first, &first).is_ok());
    }

    #[test]
    fn ignored_paste_is_unconfirmed_and_never_retried() {
        let original = snapshot("Keep OLD tail", 5, 8);
        let mut target = FakeTarget {
            snapshot: original.clone(),
            ignore_paste: true,
            paste_count: 0,
        };
        let current = target.snapshot.clone();
        let outcome = adopt_once(&original, &current, "NEW", &ClipboardBackup::Empty, || {
            target.paste_once("NEW").map_err(|_| ())
        });
        assert_eq!(outcome, WriteOutcome::Unconfirmed);
        assert_eq!(target.paste_count, 1);
        assert_eq!(target.snapshot.document, "Keep OLD tail");
    }

    #[test]
    fn clipboard_restore_yields_to_a_newer_user_copy() {
        assert_eq!(
            clipboard_restore_decision(Some("TEMP"), "TEMP"),
            RestoreDecision::RestoreBackup
        );
        assert_eq!(
            clipboard_restore_decision(Some("user copied this"), "TEMP"),
            RestoreDecision::KeepCurrent
        );
    }

    #[test]
    fn unsafe_clipboard_backup_refuses_paste() {
        let original = snapshot("abc", 0, 3);
        let mut paste_count = 0;
        let outcome = adopt_once(
            &original,
            &original,
            "xyz",
            &ClipboardBackup::Unsafe,
            || {
                paste_count += 1;
                Ok("xyz".into())
            },
        );
        assert_eq!(
            outcome,
            WriteOutcome::Refused(RefuseReason::ClipboardUnsafe)
        );
        assert_eq!(paste_count, 0);
    }

    #[test]
    fn unwritable_target_is_refused() {
        let original = snapshot("abc", 0, 3);
        let mut current = original.clone();
        current.writable = false;
        assert_eq!(
            verify_target(&original, &current),
            Err(VerifyFailure::NotWritable)
        );
    }
}
