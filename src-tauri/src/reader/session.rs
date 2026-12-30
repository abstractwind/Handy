//! Reader card rounds and request tokens.
//!
//! A stale model reply must not overwrite a newer round or trigger a write.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoundToken {
    pub round: u64,
    pub request: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardPhase {
    Hidden,
    Reading,
    WaitingModel,
    ShowingReply,
    RecordingFollowUp,
    Occupied,
    WriteUnconfirmed,
    Written,
}

#[derive(Clone, Debug)]
pub struct ReaderSession {
    round: u64,
    request: u64,
    phase: CardPhase,
    selection: Option<String>,
    reply: Option<String>,
    candidate: Option<String>,
    writable: bool,
    adopting: bool,
}

impl Default for ReaderSession {
    fn default() -> Self {
        Self {
            round: 0,
            request: 0,
            phase: CardPhase::Hidden,
            selection: None,
            reply: None,
            candidate: None,
            writable: false,
            adopting: false,
        }
    }
}

impl ReaderSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn phase(&self) -> &CardPhase {
        &self.phase
    }

    pub fn is_visible(&self) -> bool {
        !matches!(self.phase, CardPhase::Hidden)
    }

    pub fn current_token(&self) -> RoundToken {
        RoundToken {
            round: self.round,
            request: self.request,
        }
    }

    pub fn selection(&self) -> Option<&str> {
        self.selection.as_deref()
    }

    pub fn candidate(&self) -> Option<&str> {
        self.candidate.as_deref()
    }

    pub fn reply(&self) -> Option<&str> {
        self.reply.as_deref()
    }

    pub fn writable(&self) -> bool {
        self.writable
    }

    pub fn set_writable(&mut self, writable: bool) {
        self.writable = writable;
    }

    /// Start a new first-read round. Previous replies become stale.
    pub fn begin_read(&mut self, selection: String) -> RoundToken {
        self.round = self.round.saturating_add(1);
        self.request = self.request.saturating_add(1);
        self.phase = CardPhase::Reading;
        self.selection = Some(selection);
        self.reply = None;
        self.candidate = None;
        self.writable = false;
        self.adopting = false;
        self.current_token()
    }

    pub fn mark_waiting(&mut self, token: RoundToken) -> bool {
        if !self.token_is_current(token) {
            return false;
        }
        self.phase = CardPhase::WaitingModel;
        true
    }

    pub fn begin_follow_up(&mut self) -> Option<RoundToken> {
        if !self.is_visible() || self.selection.is_none() {
            return None;
        }
        self.request = self.request.saturating_add(1);
        self.phase = CardPhase::RecordingFollowUp;
        Some(self.current_token())
    }

    pub fn mark_occupied(&mut self) {
        if self.is_visible() {
            self.phase = CardPhase::Occupied;
        }
    }

    /// Apply a model reply only when the token still matches this round.
    pub fn apply_reply(
        &mut self,
        token: RoundToken,
        reply: String,
        candidate: Option<String>,
    ) -> bool {
        if !self.token_is_current(token) {
            return false;
        }
        self.reply = Some(reply);
        self.candidate = candidate;
        self.phase = CardPhase::ShowingReply;
        true
    }

    pub fn dismiss(&mut self) {
        self.round = self.round.saturating_add(1);
        self.request = self.request.saturating_add(1);
        self.phase = CardPhase::Hidden;
        self.selection = None;
        self.reply = None;
        self.candidate = None;
        self.writable = false;
        self.adopting = false;
    }

    /// Empty follow-up speech keeps the selection, discussion, and candidate.
    pub fn restore_after_empty_speech(&mut self) {
        if matches!(
            self.phase,
            CardPhase::RecordingFollowUp | CardPhase::WaitingModel | CardPhase::Occupied
        ) {
            self.phase = CardPhase::ShowingReply;
        }
    }

    /// One in-flight adopt. A second click is ignored.
    pub fn begin_adopt(&mut self) -> bool {
        if self.adopting || self.candidate.is_none() || !self.is_visible() {
            return false;
        }
        if !self.writable {
            return false;
        }
        self.adopting = true;
        true
    }

    pub fn end_adopt(&mut self) {
        self.adopting = false;
    }

    pub fn mark_write_unconfirmed(&mut self, token: RoundToken) -> bool {
        if !self.token_is_current(token) {
            return false;
        }
        self.phase = CardPhase::WriteUnconfirmed;
        true
    }

    pub fn mark_written(&mut self, token: RoundToken) -> bool {
        if !self.token_is_current(token) {
            return false;
        }
        self.phase = CardPhase::Written;
        true
    }

    pub fn token_is_current(&self, token: RoundToken) -> bool {
        token.round == self.round && token.request == self.request && self.is_visible()
    }
}

/// Drop a late reply when a newer round already started.
#[cfg(test)]
pub fn should_accept_reply(current: RoundToken, incoming: RoundToken, visible: bool) -> bool {
    visible && current == incoming
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_reply_cannot_overwrite_a_newer_round() {
        let mut session = ReaderSession::new();
        let first = session.begin_read("first passage".into());
        session.mark_waiting(first);
        let second = session.begin_read("second passage".into());
        session.mark_waiting(second);

        assert!(!session.apply_reply(first, "old answer".into(), None));
        assert_eq!(session.reply(), None);
        assert!(session.apply_reply(second, "new answer".into(), None));
        assert_eq!(session.reply(), Some("new answer"));
        assert_eq!(session.selection(), Some("second passage"));
    }

    #[test]
    fn dismiss_invalidates_in_flight_requests() {
        let mut session = ReaderSession::new();
        let token = session.begin_read("keep me".into());
        session.dismiss();
        assert!(!session.apply_reply(token, "late".into(), Some("draft".into())));
        assert!(!session.is_visible());
        assert!(!should_accept_reply(session.current_token(), token, false));
    }

    #[test]
    fn follow_up_bumps_request_without_losing_the_selection() {
        let mut session = ReaderSession::new();
        let first = session.begin_read("source text".into());
        session.apply_reply(first, "summary".into(), None);
        let follow = session.begin_follow_up().expect("card is visible");
        assert_ne!(first.request, follow.request);
        assert_eq!(first.round, follow.round);
        assert!(!session.apply_reply(first, "stale follow-up".into(), None));
        assert!(session.apply_reply(follow, "answered".into(), None));
        assert_eq!(session.selection(), Some("source text"));
    }

    #[test]
    fn writeback_cannot_run_on_a_stale_token() {
        let mut session = ReaderSession::new();
        let token = session.begin_read("text".into());
        session.apply_reply(token, "reply".into(), Some("draft".into()));
        session.dismiss();
        let next = session.begin_read("other".into());
        assert!(!session.mark_written(token));
        assert!(session.mark_write_unconfirmed(next));
    }

    #[test]
    fn empty_speech_keeps_selection_reply_and_candidate() {
        let mut session = ReaderSession::new();
        let token = session.begin_read("source text".into());
        session.apply_reply(token, "summary".into(), Some("draft".into()));
        session.begin_follow_up().expect("visible");
        session.restore_after_empty_speech();
        assert_eq!(session.phase(), &CardPhase::ShowingReply);
        assert_eq!(session.selection(), Some("source text"));
        assert_eq!(session.reply(), Some("summary"));
        assert_eq!(session.candidate(), Some("draft"));
        assert!(session.begin_follow_up().is_some());
    }

    #[test]
    fn second_adopt_click_is_ignored_while_the_first_is_in_flight() {
        let mut session = ReaderSession::new();
        let token = session.begin_read("text".into());
        session.set_writable(true);
        session.apply_reply(token, "reply".into(), Some("draft".into()));
        assert!(session.begin_adopt());
        assert!(!session.begin_adopt());
        session.end_adopt();
        assert!(session.begin_adopt());
    }

    #[test]
    fn readonly_session_cannot_begin_adopt() {
        let mut session = ReaderSession::new();
        let token = session.begin_read("web text".into());
        session.set_writable(false);
        session.apply_reply(token, "summary".into(), Some("draft".into()));
        assert!(!session.begin_adopt());
        assert_eq!(session.candidate(), Some("draft"));
    }
}
