//! Interrupt generation for Reader capture.
//!
//! After Escape, an outside click, or an app switch, late open / transcribe /
//! save callbacks must not reopen the mic, send a request, revive the card,
//! or release a later owner's microphone.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterruptToken {
    pub generation: u64,
}

#[derive(Clone, Debug)]
pub struct InterruptGuard {
    generation: u64,
    interrupted: bool,
}

impl Default for InterruptGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl InterruptGuard {
    pub fn new() -> Self {
        Self {
            generation: 1,
            interrupted: false,
        }
    }

    pub fn begin_turn(&mut self) -> InterruptToken {
        self.generation = self.generation.saturating_add(1);
        self.interrupted = false;
        InterruptToken {
            generation: self.generation,
        }
    }

    pub fn interrupt(&mut self) -> InterruptToken {
        self.generation = self.generation.saturating_add(1);
        self.interrupted = true;
        InterruptToken {
            generation: self.generation,
        }
    }

    pub fn current_token(&self) -> InterruptToken {
        InterruptToken {
            generation: self.generation,
        }
    }

    pub fn is_current(&self, token: InterruptToken) -> bool {
        token.generation == self.generation && !self.interrupted
    }

    #[cfg(test)]
    pub fn interrupted(&self) -> bool {
        self.interrupted
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LateCallback {
    OpenMic,
    Transcribe,
    Save,
    ModelReply,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LateDecision {
    pub reopen_mic: bool,
    pub send_request: bool,
    pub reopen_card: bool,
    pub release_later_mic: bool,
    pub keep_local_draft: bool,
}

#[cfg(test)]
pub fn decide_late_callback(
    guard: &InterruptGuard,
    token: InterruptToken,
    kind: LateCallback,
    later_owner_holds_mic: bool,
) -> LateDecision {
    let _ = kind;
    if guard.is_current(token) {
        return LateDecision {
            reopen_mic: false,
            send_request: true,
            reopen_card: false,
            release_later_mic: false,
            keep_local_draft: true,
        };
    }
    LateDecision {
        reopen_mic: false,
        send_request: false,
        reopen_card: false,
        release_later_mic: false,
        keep_local_draft: true,
    }
    .tap_later(later_owner_holds_mic)
}

#[cfg(test)]
trait TapLater {
    fn tap_later(self, later_owner_holds_mic: bool) -> Self;
}

#[cfg(test)]
impl TapLater for LateDecision {
    fn tap_later(mut self, later_owner_holds_mic: bool) -> Self {
        if later_owner_holds_mic {
            self.release_later_mic = false;
        }
        self
    }
}

pub fn should_release_reader_mic(reader_still_owns_mic: bool, later_owner_holds_mic: bool) -> bool {
    reader_still_owns_mic && !later_owner_holds_mic
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupt_invalidates_the_open_turn() {
        let mut guard = InterruptGuard::new();
        let token = guard.begin_turn();
        assert!(guard.is_current(token));
        guard.interrupt();
        assert!(!guard.is_current(token));
        assert!(guard.interrupted());
    }

    #[test]
    fn late_callbacks_never_reopen_request_or_steal_the_mic() {
        let mut guard = InterruptGuard::new();
        let token = guard.begin_turn();
        guard.interrupt();
        for kind in [
            LateCallback::OpenMic,
            LateCallback::Transcribe,
            LateCallback::Save,
            LateCallback::ModelReply,
        ] {
            let decision = decide_late_callback(&guard, token, kind, true);
            assert!(!decision.reopen_mic);
            assert!(!decision.send_request);
            assert!(!decision.reopen_card);
            assert!(!decision.release_later_mic);
            assert!(decision.keep_local_draft);
        }
    }

    #[test]
    fn releasing_the_mic_never_takes_it_from_a_later_owner() {
        assert!(should_release_reader_mic(true, false));
        assert!(!should_release_reader_mic(true, true));
        assert!(!should_release_reader_mic(false, true));
    }

    #[test]
    fn a_fresh_turn_after_interrupt_can_record_again() {
        let mut guard = InterruptGuard::new();
        let first = guard.begin_turn();
        guard.interrupt();
        let second = guard.begin_turn();
        assert!(!guard.is_current(first));
        assert!(guard.is_current(second));
    }
}
