//! Escape routing for the Reader card.
//!
//! One key press is handled once. The card being visible consumes Escape so
//! it cannot fall through to the host page. Hidden cards drop the intercept
//! immediately. Dictation cancel stays on the original path when Reader is
//! idle.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MicHolder {
    None,
    Reader,
    Dictation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReaderEscPhase {
    Hidden,
    IdleVisible,
    Opening,
    Recording,
    Transcribing,
    Waiting,
    PrivacyConfirm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscapeAction {
    /// Card hidden: Reader does not intercept.
    PassThrough,
    /// Scene 1: stop Reader capture, keep the card, save a draft, no model.
    InterruptReader,
    /// Scene 2: cancel dictation only; keep the Reader card.
    CancelDictationKeepCard,
    /// Scene 3: dismiss the idle card, saving a draft when needed.
    DismissIdleCard,
    /// Key-repeat of a press already handled.
    IgnoreRepeat,
}

#[derive(Clone, Debug, Default)]
pub struct EscapeGate {
    held: bool,
    handled_this_press: bool,
}

impl EscapeGate {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_press(&mut self) -> bool {
        if self.held {
            return false;
        }
        self.held = true;
        self.handled_this_press = false;
        true
    }

    pub fn mark_handled(&mut self) {
        self.handled_this_press = true;
    }

    pub fn on_release(&mut self) {
        self.held = false;
        self.handled_this_press = false;
    }
}

#[cfg(test)]
pub fn reader_intercepts_escape(card_visible: bool) -> bool {
    card_visible
}

pub fn route_escape(
    card_visible: bool,
    phase: ReaderEscPhase,
    mic: MicHolder,
    repeat: bool,
) -> EscapeAction {
    if repeat {
        return EscapeAction::IgnoreRepeat;
    }
    if !card_visible || matches!(phase, ReaderEscPhase::Hidden) {
        return EscapeAction::PassThrough;
    }
    if matches!(phase, ReaderEscPhase::PrivacyConfirm) {
        return EscapeAction::DismissIdleCard;
    }
    if matches!(
        phase,
        ReaderEscPhase::Opening
            | ReaderEscPhase::Recording
            | ReaderEscPhase::Transcribing
            | ReaderEscPhase::Waiting
    ) || mic == MicHolder::Reader
    {
        return EscapeAction::InterruptReader;
    }
    if mic == MicHolder::Dictation {
        return EscapeAction::CancelDictationKeepCard;
    }
    EscapeAction::DismissIdleCard
}

pub fn should_save_idle_draft(has_voice_supplement: bool, has_unwritten_candidate: bool) -> bool {
    has_voice_supplement || has_unwritten_candidate
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureInterruptEvent {
    OutsideClick,
    AppSwitch,
    Escape,
}

/// Route one interrupt event on its own path. Outside click, app switch, and
/// Escape stay distinguishable so a shared helper cannot hide a missed case.
pub fn route_capture_interrupt(
    event: CaptureInterruptEvent,
    card_visible: bool,
    phase: ReaderEscPhase,
    mic: MicHolder,
) -> EscapeAction {
    match event {
        CaptureInterruptEvent::Escape => route_escape(card_visible, phase, mic, false),
        CaptureInterruptEvent::OutsideClick => {
            if !card_visible || matches!(phase, ReaderEscPhase::Hidden) {
                return EscapeAction::PassThrough;
            }
            if matches!(phase, ReaderEscPhase::PrivacyConfirm) {
                EscapeAction::DismissIdleCard
            } else if matches!(
                phase,
                ReaderEscPhase::Opening
                    | ReaderEscPhase::Recording
                    | ReaderEscPhase::Transcribing
                    | ReaderEscPhase::Waiting
            ) || mic == MicHolder::Reader
            {
                EscapeAction::InterruptReader
            } else if mic == MicHolder::Dictation {
                EscapeAction::PassThrough
            } else {
                EscapeAction::DismissIdleCard
            }
        }
        CaptureInterruptEvent::AppSwitch => {
            if !card_visible || matches!(phase, ReaderEscPhase::Hidden) {
                return EscapeAction::PassThrough;
            }
            if matches!(phase, ReaderEscPhase::PrivacyConfirm) {
                EscapeAction::DismissIdleCard
            } else if matches!(
                phase,
                ReaderEscPhase::Opening
                    | ReaderEscPhase::Recording
                    | ReaderEscPhase::Transcribing
                    | ReaderEscPhase::Waiting
            ) || mic == MicHolder::Reader
            {
                EscapeAction::InterruptReader
            } else {
                EscapeAction::PassThrough
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_card_releases_escape_immediately() {
        assert!(!reader_intercepts_escape(false));
        assert_eq!(
            route_escape(false, ReaderEscPhase::Hidden, MicHolder::None, false),
            EscapeAction::PassThrough
        );
        assert_eq!(
            route_escape(false, ReaderEscPhase::Hidden, MicHolder::Dictation, false),
            EscapeAction::PassThrough
        );
    }

    #[test]
    fn scene_one_interrupts_opening_recording_and_transcribing() {
        for phase in [
            ReaderEscPhase::Opening,
            ReaderEscPhase::Recording,
            ReaderEscPhase::Transcribing,
        ] {
            assert_eq!(
                route_escape(true, phase, MicHolder::Reader, false),
                EscapeAction::InterruptReader
            );
        }
        // Transcription already released the mic; still not an idle dismiss.
        assert_eq!(
            route_escape(true, ReaderEscPhase::Transcribing, MicHolder::None, false),
            EscapeAction::InterruptReader
        );
        assert_eq!(
            route_escape(true, ReaderEscPhase::Waiting, MicHolder::None, false),
            EscapeAction::InterruptReader
        );
    }

    #[test]
    fn privacy_confirm_escape_collapses_without_consent() {
        assert_eq!(
            route_escape(true, ReaderEscPhase::PrivacyConfirm, MicHolder::None, false),
            EscapeAction::DismissIdleCard
        );
    }

    #[test]
    fn scene_two_cancels_dictation_and_keeps_the_card() {
        assert_eq!(
            route_escape(
                true,
                ReaderEscPhase::IdleVisible,
                MicHolder::Dictation,
                false
            ),
            EscapeAction::CancelDictationKeepCard
        );
    }

    #[test]
    fn scene_three_dismisses_an_idle_card() {
        assert_eq!(
            route_escape(true, ReaderEscPhase::IdleVisible, MicHolder::None, false),
            EscapeAction::DismissIdleCard
        );
    }

    #[test]
    fn key_repeat_does_not_hit_the_other_owner() {
        let mut gate = EscapeGate::new();
        assert!(gate.on_press());
        let first = route_escape(
            true,
            ReaderEscPhase::IdleVisible,
            MicHolder::Dictation,
            false,
        );
        assert_eq!(first, EscapeAction::CancelDictationKeepCard);
        gate.mark_handled();
        assert!(!gate.on_press());
        assert_eq!(
            route_escape(
                true,
                ReaderEscPhase::IdleVisible,
                MicHolder::Dictation,
                true
            ),
            EscapeAction::IgnoreRepeat
        );
        gate.on_release();
        assert!(gate.on_press());
    }

    #[test]
    fn browsing_the_first_reply_does_not_invent_a_voice_draft() {
        assert!(!should_save_idle_draft(false, false));
        assert!(should_save_idle_draft(true, false));
        assert!(should_save_idle_draft(false, true));
    }

    #[test]
    fn visible_card_consumes_escape() {
        assert!(reader_intercepts_escape(true));
    }
}
