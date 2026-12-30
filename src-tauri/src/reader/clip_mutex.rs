//! Clipboard and paste critical-section ownership.
//!
//! Dictation paste and Reader adopt/copy share this lock. The later request
//! fails immediately: no focus steal, no wait, no queue, no cross-paste.

use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipOwner {
    Dictation,
    ReaderAdopt,
    ReaderCopy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipDecision {
    Granted,
    Occupied { holder: ClipOwner },
}

#[derive(Debug, Default)]
pub struct ClipMutex {
    owner: Option<ClipOwner>,
}

impl ClipMutex {
    #[cfg(test)]
    pub fn new() -> Self {
        Self { owner: None }
    }

    #[cfg(test)]
    pub fn owner(&self) -> Option<ClipOwner> {
        self.owner
    }

    pub fn try_acquire(&mut self, wanted: ClipOwner) -> ClipDecision {
        match self.owner {
            None => {
                self.owner = Some(wanted);
                ClipDecision::Granted
            }
            Some(holder) if holder == wanted => ClipDecision::Granted,
            Some(holder) => ClipDecision::Occupied { holder },
        }
    }

    pub fn release(&mut self, owner: ClipOwner) {
        if self.owner == Some(owner) {
            self.owner = None;
        }
    }

    pub fn release_any(&mut self) {
        self.owner = None;
    }
}

static GLOBAL: Mutex<ClipMutex> = Mutex::new(ClipMutex { owner: None });

fn with_global<T>(f: impl FnOnce(&mut ClipMutex) -> T) -> T {
    let mut guard = GLOBAL.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

pub fn try_acquire(owner: ClipOwner) -> ClipDecision {
    with_global(|mutex| mutex.try_acquire(owner))
}

pub fn release(owner: ClipOwner) {
    with_global(|mutex| mutex.release(owner));
}

pub fn release_any() {
    with_global(|mutex| mutex.release_any());
}

/// RAII occupancy. Dropping always releases, including cancel and panic paths
/// that unwind.
pub struct ClipGuard {
    owner: ClipOwner,
}

impl ClipGuard {
    pub fn try_acquire(owner: ClipOwner) -> Result<Self, ClipOwner> {
        match try_acquire(owner) {
            ClipDecision::Granted => Ok(Self { owner }),
            ClipDecision::Occupied { holder } => Err(holder),
        }
    }
}

impl Drop for ClipGuard {
    fn drop(&mut self) {
        release(self.owner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictation_first_blocks_reader_adopt_and_copy() {
        let mut mutex = ClipMutex::new();
        assert_eq!(
            mutex.try_acquire(ClipOwner::Dictation),
            ClipDecision::Granted
        );
        assert_eq!(
            mutex.try_acquire(ClipOwner::ReaderAdopt),
            ClipDecision::Occupied {
                holder: ClipOwner::Dictation
            }
        );
        assert_eq!(
            mutex.try_acquire(ClipOwner::ReaderCopy),
            ClipDecision::Occupied {
                holder: ClipOwner::Dictation
            }
        );
        mutex.release(ClipOwner::Dictation);
        assert_eq!(
            mutex.try_acquire(ClipOwner::ReaderAdopt),
            ClipDecision::Granted
        );
    }

    #[test]
    fn reader_first_blocks_dictation_without_queueing() {
        let mut mutex = ClipMutex::new();
        assert_eq!(
            mutex.try_acquire(ClipOwner::ReaderCopy),
            ClipDecision::Granted
        );
        assert_eq!(
            mutex.try_acquire(ClipOwner::Dictation),
            ClipDecision::Occupied {
                holder: ClipOwner::ReaderCopy
            }
        );
        mutex.release(ClipOwner::ReaderCopy);
        assert_eq!(
            mutex.try_acquire(ClipOwner::Dictation),
            ClipDecision::Granted
        );
    }

    #[test]
    fn success_refuse_cancel_and_drop_all_release() {
        let mut mutex = ClipMutex::new();
        mutex.try_acquire(ClipOwner::ReaderAdopt);
        mutex.release(ClipOwner::ReaderAdopt);
        assert_eq!(mutex.owner(), None);

        mutex.try_acquire(ClipOwner::Dictation);
        mutex.release_any();
        assert_eq!(mutex.owner(), None);

        mutex.try_acquire(ClipOwner::ReaderCopy);
        mutex.release(ClipOwner::ReaderCopy);
        assert_eq!(
            mutex.try_acquire(ClipOwner::Dictation),
            ClipDecision::Granted
        );
    }
}
