//! Microphone ownership between dictation and the reader follow-up.
//!
//! The later request never steals the mic, never queues, and never writes
//! into the other path. After stop, cancel, or failure the next request
//! can start.

use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MicOwner {
    Dictation,
    Reader,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MicRequest {
    Dictation,
    Reader,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MicDecision {
    Granted,
    Occupied { holder: MicOwner },
}

#[derive(Debug, Default)]
pub struct MicMutex {
    owner: Option<MicOwner>,
}

impl MicMutex {
    #[cfg(test)]
    pub fn new() -> Self {
        Self { owner: None }
    }

    pub fn owner(&self) -> Option<MicOwner> {
        self.owner
    }

    pub fn try_acquire(&mut self, request: MicRequest) -> MicDecision {
        let wanted = match request {
            MicRequest::Dictation => MicOwner::Dictation,
            MicRequest::Reader => MicOwner::Reader,
        };
        match self.owner {
            None => {
                self.owner = Some(wanted);
                MicDecision::Granted
            }
            Some(holder) if holder == wanted => MicDecision::Granted,
            Some(holder) => MicDecision::Occupied { holder },
        }
    }

    pub fn release(&mut self, owner: MicOwner) {
        if self.owner == Some(owner) {
            self.owner = None;
        }
    }

    #[cfg(test)]
    pub fn release_any(&mut self) {
        self.owner = None;
    }
}

static GLOBAL: Mutex<MicMutex> = Mutex::new(MicMutex { owner: None });

fn with_global<T>(f: impl FnOnce(&mut MicMutex) -> T) -> T {
    let mut guard = GLOBAL.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

pub fn try_acquire(request: MicRequest) -> MicDecision {
    with_global(|mutex| mutex.try_acquire(request))
}

pub fn release(owner: MicOwner) {
    with_global(|mutex| mutex.release(owner));
}

#[cfg(test)]
pub fn release_any() {
    with_global(|mutex| mutex.release_any());
}

pub fn current_owner() -> Option<MicOwner> {
    with_global(|mutex| mutex.owner())
}

/// Card visible or waiting on the model must not block cursor fill.
#[cfg(test)]
pub fn dictation_paste_allowed_while_reader_card(
    card_visible: bool,
    reader_holding_mic: bool,
) -> bool {
    let _ = card_visible;
    !reader_holding_mic
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictation_first_blocks_reader_without_queueing() {
        let mut mutex = MicMutex::new();
        assert_eq!(
            mutex.try_acquire(MicRequest::Dictation),
            MicDecision::Granted
        );
        assert_eq!(
            mutex.try_acquire(MicRequest::Reader),
            MicDecision::Occupied {
                holder: MicOwner::Dictation
            }
        );
        assert_eq!(mutex.owner(), Some(MicOwner::Dictation));
        mutex.release(MicOwner::Dictation);
        assert_eq!(mutex.try_acquire(MicRequest::Reader), MicDecision::Granted);
    }

    #[test]
    fn reader_first_blocks_dictation_without_stealing() {
        let mut mutex = MicMutex::new();
        assert_eq!(mutex.try_acquire(MicRequest::Reader), MicDecision::Granted);
        assert_eq!(
            mutex.try_acquire(MicRequest::Dictation),
            MicDecision::Occupied {
                holder: MicOwner::Reader
            }
        );
        assert_eq!(mutex.owner(), Some(MicOwner::Reader));
        mutex.release(MicOwner::Reader);
        assert_eq!(
            mutex.try_acquire(MicRequest::Dictation),
            MicDecision::Granted
        );
    }

    #[test]
    fn cancel_or_failure_releases_the_mic_for_the_next_turn() {
        let mut mutex = MicMutex::new();
        mutex.try_acquire(MicRequest::Reader);
        mutex.release_any();
        release_any();
        assert_eq!(mutex.owner(), None);
        assert_eq!(
            mutex.try_acquire(MicRequest::Dictation),
            MicDecision::Granted
        );
        mutex.release(MicOwner::Dictation);
        assert_eq!(mutex.try_acquire(MicRequest::Reader), MicDecision::Granted);
    }

    #[test]
    fn visible_card_does_not_block_direct_fill_unless_reader_holds_the_mic() {
        assert!(dictation_paste_allowed_while_reader_card(true, false));
        assert!(!dictation_paste_allowed_while_reader_card(true, true));
        assert!(dictation_paste_allowed_while_reader_card(false, false));
    }
}
