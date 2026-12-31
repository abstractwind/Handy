//! Distinguish a real outside click from scroll, inertia, and modifier scroll.
//!
//! During reading, waiting, recording, and showing a candidate, those scroll
//! events must not dismiss the card or drop state.

pub const SCROLL_GUARD_MS: u64 = 280;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardStage {
    Reading,
    Waiting,
    Recording,
    ShowingReply,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    OutsideClick,
    InsideClick,
    Wheel,
    Trackpad,
    Inertia,
    ModifierScroll,
    Escape,
}

#[derive(Clone, Debug, Default)]
pub struct PointerGuard {
    last_scroll_ms: Option<u64>,
}

impl PointerGuard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn note_scroll(&mut self, at_ms: u64) {
        self.last_scroll_ms = Some(at_ms);
    }

    fn recent_scroll(&self, at_ms: u64) -> bool {
        self.last_scroll_ms
            .is_some_and(|last| at_ms.saturating_sub(last) <= SCROLL_GUARD_MS)
    }

    /// True when the card should dismiss.
    pub fn should_dismiss(
        &mut self,
        stage: CardStage,
        kind: PointerKind,
        at_ms: u64,
        modifiers_held: bool,
    ) -> bool {
        match kind {
            PointerKind::Wheel
            | PointerKind::Trackpad
            | PointerKind::Inertia
            | PointerKind::ModifierScroll => {
                self.note_scroll(at_ms);
                false
            }
            PointerKind::InsideClick => false,
            PointerKind::Escape => true,
            PointerKind::OutsideClick => {
                if modifiers_held || self.recent_scroll(at_ms) {
                    return false;
                }
                let _ = stage;
                true
            }
        }
    }
}

pub fn scroll_kind(momentum: bool, modifiers_held: bool, trackpad: bool) -> PointerKind {
    if modifiers_held {
        PointerKind::ModifierScroll
    } else if momentum {
        PointerKind::Inertia
    } else if trackpad {
        PointerKind::Trackpad
    } else {
        PointerKind::Wheel
    }
}

pub fn stage_from_phase(phase: &str) -> CardStage {
    match phase {
        "reading" => CardStage::Reading,
        "waiting" => CardStage::Waiting,
        "opening" | "recording" | "transcribing" => CardStage::Recording,
        "reply" | "unconfirmed" | "occupied" => CardStage::ShowingReply,
        _ => CardStage::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAGES: [CardStage; 4] = [
        CardStage::Reading,
        CardStage::Waiting,
        CardStage::Recording,
        CardStage::ShowingReply,
    ];

    #[test]
    fn four_stages_ignore_wheel_trackpad_inertia_and_modifier_scroll() {
        for stage in STAGES {
            let mut guard = PointerGuard::new();
            for kind in [
                PointerKind::Wheel,
                PointerKind::Trackpad,
                PointerKind::Inertia,
                PointerKind::ModifierScroll,
            ] {
                assert!(
                    !guard.should_dismiss(stage, kind, 10, false),
                    "{stage:?} {kind:?} must keep the card"
                );
            }
        }
    }

    #[test]
    fn outside_click_after_scroll_is_not_a_dismiss() {
        let mut guard = PointerGuard::new();
        assert!(!guard.should_dismiss(CardStage::Reading, PointerKind::Wheel, 0, false));
        assert!(!guard.should_dismiss(CardStage::Reading, PointerKind::OutsideClick, 40, false));
    }

    #[test]
    fn real_outside_click_and_escape_still_dismiss() {
        let mut guard = PointerGuard::new();
        assert!(guard.should_dismiss(
            CardStage::ShowingReply,
            PointerKind::OutsideClick,
            1_000,
            false
        ));
        assert!(guard.should_dismiss(CardStage::Recording, PointerKind::Escape, 1_100, false));
    }

    #[test]
    fn modifier_held_outside_click_does_not_dismiss() {
        let mut guard = PointerGuard::new();
        assert!(!guard.should_dismiss(CardStage::Waiting, PointerKind::OutsideClick, 5, true));
    }

    #[test]
    fn inertia_extends_the_scroll_guard() {
        let mut guard = PointerGuard::new();
        guard.should_dismiss(CardStage::Recording, PointerKind::Trackpad, 0, false);
        guard.should_dismiss(CardStage::Recording, PointerKind::Inertia, 200, false);
        assert!(!guard.should_dismiss(CardStage::Recording, PointerKind::OutsideClick, 400, false));
        assert!(guard.should_dismiss(
            CardStage::Recording,
            PointerKind::OutsideClick,
            200 + SCROLL_GUARD_MS + 1,
            false
        ));
    }
}
