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
    OpeningMic,
    RecordingFollowUp,
    Transcribing,
    Retryable,
    Occupied,
    WriteUnconfirmed,
    Written,
    PrivacyConfirm,
}

#[derive(Clone, Debug)]
pub struct RestoreDraft {
    pub draft_id: String,
    pub generation: u64,
    pub selection: String,
    pub discussion: String,
    pub supplements: Vec<String>,
    pub candidate: Option<String>,
    pub pending_transcribe: bool,
    pub pending_request: bool,
    pub isolated: Vec<super::isolate::IsolatedFragment>,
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
    pinned_question: Option<String>,
    question_is_excerpt: bool,
    supplements: Vec<String>,
    draft_id: String,
    generation: u64,
    copy_only_restore: bool,
    pending_transcribe: bool,
    pending_request: bool,
    isolated: Vec<super::isolate::IsolatedFragment>,
    pending_fragment: Option<String>,
    last_round_generated: bool,
    privacy_selection: Option<String>,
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
            pinned_question: None,
            question_is_excerpt: false,
            supplements: Vec::new(),
            draft_id: String::new(),
            generation: 0,
            copy_only_restore: false,
            pending_transcribe: false,
            pending_request: false,
            isolated: Vec::new(),
            pending_fragment: None,
            last_round_generated: false,
            privacy_selection: None,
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

    pub fn pinned_question(&self) -> Option<&str> {
        self.pinned_question.as_deref()
    }

    pub fn question_is_excerpt(&self) -> bool {
        self.question_is_excerpt
    }

    pub fn supplements(&self) -> &[String] {
        &self.supplements
    }

    pub fn merged_supplement(&self) -> Option<String> {
        let joined = super::merge::joined_supplements(&self.supplements);
        if joined.is_empty() {
            None
        } else {
            Some(joined)
        }
    }

    pub fn has_voice_supplement(&self) -> bool {
        !self.supplements.is_empty()
    }

    pub fn draft_id(&self) -> &str {
        &self.draft_id
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn copy_only_restore(&self) -> bool {
        self.copy_only_restore
    }

    pub fn pending_transcribe(&self) -> bool {
        self.pending_transcribe
    }

    pub fn pending_request(&self) -> bool {
        self.pending_request
    }

    pub fn isolated(&self) -> &[super::isolate::IsolatedFragment] {
        &self.isolated
    }

    pub fn pending_fragment(&self) -> Option<&str> {
        self.pending_fragment.as_deref()
    }

    pub fn last_round_generated(&self) -> bool {
        self.last_round_generated
    }

    pub fn privacy_selection(&self) -> Option<&str> {
        self.privacy_selection.as_deref()
    }

    pub fn begin_privacy_confirm(&mut self, selection: String) {
        self.phase = CardPhase::PrivacyConfirm;
        self.privacy_selection = Some(selection.clone());
        self.selection = Some(selection.clone());
        self.pinned_question = Some(selection);
        self.question_is_excerpt = true;
        self.reply = None;
        self.candidate = None;
    }

    pub fn set_pending_fragment(&mut self, spoken: &str) {
        let spoken = spoken.trim();
        self.pending_fragment = if spoken.is_empty() {
            None
        } else {
            Some(spoken.to_string())
        };
    }

    pub fn isolate_pending_fragment(&mut self) {
        if let Some(pending) = self.pending_fragment.take() {
            self.isolated = super::isolate::isolate_fragment(&self.isolated, &pending);
        }
    }

    pub fn commit_pending_fragment(&mut self) {
        if let Some(pending) = self.pending_fragment.take() {
            self.supplements = super::merge::merge_supplement(&self.supplements, &pending);
        }
        self.last_round_generated = true;
    }

    pub fn drop_isolated(&mut self, id: &str) {
        self.isolated.retain(|item| item.id != id);
    }

    pub fn outbound_for_turn(&self, retry_fragment_id: Option<&str>) -> String {
        super::isolate::outbound_spoken(
            &self.supplements,
            &self.isolated,
            self.pending_fragment.as_deref().unwrap_or(""),
            self.last_round_generated,
            retry_fragment_id,
        )
    }

    pub fn set_generation(&mut self, generation: u64) {
        self.generation = generation;
    }

    pub fn mark_pending_transcribe(&mut self, pending: bool) {
        self.pending_transcribe = pending;
    }

    pub fn mark_pending_request(&mut self, pending: bool) {
        self.pending_request = pending;
    }

    pub fn reader_holds_capture(&self) -> bool {
        matches!(
            self.phase,
            CardPhase::OpeningMic | CardPhase::RecordingFollowUp | CardPhase::Transcribing
        )
    }

    pub fn writable(&self) -> bool {
        self.writable
    }

    pub fn set_writable(&mut self, writable: bool) {
        self.writable = writable && !self.copy_only_restore;
    }

    /// Start a new first-read round. Previous replies become stale.
    pub fn begin_read(&mut self, selection: String) -> RoundToken {
        self.round = self.round.saturating_add(1);
        self.request = self.request.saturating_add(1);
        self.phase = CardPhase::Reading;
        self.selection = Some(selection.clone());
        self.reply = None;
        self.candidate = None;
        self.writable = false;
        self.adopting = false;
        self.pinned_question = Some(selection);
        self.question_is_excerpt = true;
        self.supplements.clear();
        self.draft_id = format!("round-{}", self.round);
        self.generation = 0;
        self.copy_only_restore = false;
        self.pending_transcribe = false;
        self.pending_request = false;
        self.isolated.clear();
        self.pending_fragment = None;
        self.last_round_generated = false;
        self.privacy_selection = None;
        self.current_token()
    }

    /// Restore a saved round into the non-focus card. Old write-back is refused.
    pub fn restore_from_draft(&mut self, input: RestoreDraft) -> RoundToken {
        let RestoreDraft {
            draft_id,
            generation,
            selection,
            discussion,
            supplements,
            candidate,
            pending_transcribe,
            pending_request,
            isolated,
        } = input;
        self.round = self.round.saturating_add(1);
        self.request = self.request.saturating_add(1);
        self.selection = Some(selection);
        self.reply = if discussion.trim().is_empty() {
            None
        } else {
            Some(discussion.clone())
        };
        self.candidate = candidate;
        self.writable = false;
        self.adopting = false;
        self.pinned_question = if discussion.trim().is_empty() {
            self.selection.clone()
        } else {
            Some(discussion)
        };
        self.question_is_excerpt = self.reply.is_none();
        self.supplements = supplements;
        self.draft_id = draft_id;
        self.generation = generation;
        self.copy_only_restore = true;
        self.pending_transcribe = pending_transcribe;
        self.pending_request = pending_request;
        self.isolated = isolated;
        self.pending_fragment = None;
        self.last_round_generated = self.reply.is_some();
        self.privacy_selection = None;
        self.phase = if pending_request || pending_transcribe {
            CardPhase::Retryable
        } else {
            CardPhase::ShowingReply
        };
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
        if matches!(
            self.phase,
            CardPhase::OpeningMic
                | CardPhase::RecordingFollowUp
                | CardPhase::Transcribing
                | CardPhase::PrivacyConfirm
        ) {
            return None;
        }
        self.pin_question_for_speech();
        self.request = self.request.saturating_add(1);
        self.phase = CardPhase::OpeningMic;
        Some(self.current_token())
    }

    pub fn mark_listening(&mut self) {
        if matches!(self.phase, CardPhase::OpeningMic) {
            self.phase = CardPhase::RecordingFollowUp;
        }
    }

    pub fn mark_transcribing(&mut self) {
        if matches!(
            self.phase,
            CardPhase::OpeningMic | CardPhase::RecordingFollowUp
        ) {
            self.phase = CardPhase::Transcribing;
        }
    }

    fn pin_question_for_speech(&mut self) {
        if let Some(reply) = self.reply.clone() {
            self.pinned_question = Some(reply);
            self.question_is_excerpt = false;
        } else if let Some(selection) = self.selection.clone() {
            self.pinned_question = Some(excerpt(&selection));
            self.question_is_excerpt = true;
        }
    }

    pub fn append_supplement(&mut self, spoken: &str) {
        self.supplements = super::merge::merge_supplement(&self.supplements, spoken);
    }

    pub fn mark_retryable(&mut self) {
        if self.is_visible() {
            self.phase = CardPhase::Retryable;
        }
    }

    pub fn interrupt_keep_card(&mut self) {
        if self.is_visible() {
            self.isolate_pending_fragment();
            self.last_round_generated = false;
            self.request = self.request.saturating_add(1);
            self.phase =
                if self.reply.is_some() || self.has_voice_supplement() || !self.isolated.is_empty()
                {
                    CardPhase::ShowingReply
                } else {
                    CardPhase::Reading
                };
        }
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
        if matches!(
            self.phase,
            CardPhase::OpeningMic | CardPhase::RecordingFollowUp | CardPhase::Transcribing
        ) {
            return false;
        }
        self.reply = Some(reply);
        self.candidate = candidate;
        self.commit_pending_fragment();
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
        self.pinned_question = None;
        self.question_is_excerpt = false;
        self.supplements.clear();
        self.draft_id.clear();
        self.generation = 0;
        self.copy_only_restore = false;
        self.pending_transcribe = false;
        self.pending_request = false;
        self.isolated.clear();
        self.pending_fragment = None;
        self.last_round_generated = false;
        self.privacy_selection = None;
    }

    /// Empty follow-up speech keeps the selection, discussion, and candidate.
    pub fn restore_after_empty_speech(&mut self) {
        if matches!(
            self.phase,
            CardPhase::OpeningMic
                | CardPhase::RecordingFollowUp
                | CardPhase::Transcribing
                | CardPhase::WaitingModel
                | CardPhase::Occupied
                | CardPhase::Retryable
        ) {
            self.phase = if self.reply.is_some() {
                CardPhase::ShowingReply
            } else {
                CardPhase::Reading
            };
        }
    }

    /// One in-flight adopt. A second click is ignored.
    pub fn begin_adopt(&mut self) -> bool {
        if self.adopting || self.candidate.is_none() || !self.is_visible() {
            return false;
        }
        if !self.writable || self.copy_only_restore {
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

fn excerpt(selection: &str) -> String {
    let trimmed = selection.trim();
    super::merge::first_sentence(trimmed)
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
        session.mark_listening();
        session.mark_transcribing();
        session.mark_waiting(follow);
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
        session.mark_listening();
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
    fn restored_round_is_copy_only_and_cannot_adopt() {
        let mut session = ReaderSession::new();
        session.restore_from_draft(RestoreDraft {
            draft_id: "round-keep".into(),
            generation: 3,
            selection: "合成选文".into(),
            discussion: "读者在问河流为何改道。".into(),
            supplements: vec!["请区分事实和推测。".into()],
            candidate: Some("未写回候选稿".into()),
            pending_transcribe: false,
            pending_request: false,
            isolated: Vec::new(),
        });
        session.set_writable(true);
        assert!(session.copy_only_restore());
        assert!(!session.writable());
        assert!(!session.begin_adopt());
        assert_eq!(session.candidate(), Some("未写回候选稿"));
        assert_eq!(
            session.merged_supplement().as_deref(),
            Some("请区分事实和推测。")
        );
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

    #[test]
    fn follow_up_can_start_before_the_first_reply() {
        let mut session = ReaderSession::new();
        let first = session.begin_read("合成选文第一句。后面还有。".into());
        session.mark_waiting(first);
        let follow = session.begin_follow_up().expect("card visible");
        assert_eq!(session.phase(), &CardPhase::OpeningMic);
        assert!(session.question_is_excerpt());
        assert_eq!(session.pinned_question(), Some("合成选文第一句。"));
        session.mark_listening();
        assert!(!session.apply_reply(first, "迟到首答不该换题".into(), None));
        assert_eq!(session.pinned_question(), Some("合成选文第一句。"));
        assert_eq!(session.reply(), None);
        assert_eq!(follow.round, first.round);
    }

    #[test]
    fn opening_the_mic_pins_the_arrived_first_reply() {
        let mut session = ReaderSession::new();
        let first = session.begin_read("source text".into());
        session.apply_reply(first, "读者在问河流为何改道。".into(), None);
        session.begin_follow_up().expect("visible");
        assert!(!session.question_is_excerpt());
        assert_eq!(session.pinned_question(), Some("读者在问河流为何改道。"));
    }

    #[test]
    fn consecutive_supplements_merge_in_order() {
        let mut session = ReaderSession::new();
        let first = session.begin_read("source".into());
        session.apply_reply(first, "summary".into(), None);
        session.append_supplement("先补充主语");
        session.append_supplement("再补充时间");
        session.append_supplement("再补充时间");
        assert_eq!(
            session.merged_supplement().as_deref(),
            Some("先补充主语\n再补充时间")
        );
    }

    #[test]
    fn late_reply_cannot_revive_or_overwrite_after_interrupt() {
        let mut session = ReaderSession::new();
        let token = session.begin_read("keep".into());
        session.mark_waiting(token);
        let follow = session.begin_follow_up().expect("visible");
        session.interrupt_keep_card();
        assert!(!session.apply_reply(follow, "late".into(), None));
        assert!(session.is_visible());
        session.dismiss();
        assert!(!session.apply_reply(follow, "revive".into(), None));
        assert!(!session.is_visible());
    }

    #[test]
    fn stop_send_isolates_pending_speech_from_the_next_outbound() {
        let mut session = ReaderSession::new();
        let first = session.begin_read("合成选文：河流为何改道。".into());
        session.apply_reply(first, "核心是河流为何改道。".into(), None);
        session.set_pending_fragment("这段先停发。");
        session.interrupt_keep_card();
        assert_eq!(session.isolated().len(), 1);
        assert!(session.merged_supplement().is_none());
        session.set_pending_fragment("下一轮只问层次。");
        let outbound = session.outbound_for_turn(None);
        assert_eq!(outbound, "下一轮只问层次。");
        assert!(!outbound.contains("这段先停发。"));
        let retry = session.outbound_for_turn(Some("iso-1"));
        assert_eq!(retry, "这段先停发。");
    }
}
