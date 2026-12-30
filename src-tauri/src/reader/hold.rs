//! Ctrl+Option hold gate.
//!
//! A short brush, a passing combo, or modifier-scroll must not open the
//! card or start/stop recording. One press-release cycle fires at most once.

use std::sync::atomic::{AtomicU64, Ordering};

pub const DEFAULT_HOLD_MS: u64 = 100;

static HOLD_MS_OVERRIDE: AtomicU64 = AtomicU64::new(u64::MAX);

/// Test injection. Pass `None` to clear the override.
#[cfg(test)]
pub fn set_hold_ms_override(hold_ms: Option<u64>) {
    HOLD_MS_OVERRIDE.store(hold_ms.unwrap_or(u64::MAX), Ordering::SeqCst);
}

pub fn effective_hold_ms(configured: u64) -> u64 {
    if let Ok(raw) = std::env::var("HANDY_READER_HOLD_MS") {
        if let Ok(value) = raw.parse::<u64>() {
            return value;
        }
    }
    let override_ms = HOLD_MS_OVERRIDE.load(Ordering::SeqCst);
    if override_ms == u64::MAX {
        configured
    } else {
        override_ms
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldEvent {
    Press { at_ms: u64 },
    Release { at_ms: u64 },
    ExtraKey { at_ms: u64 },
    Scroll { at_ms: u64 },
    Tick { at_ms: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldDecision {
    Idle,
    Armed,
    Fire,
    Cancelled,
}

#[derive(Clone, Debug)]
pub struct HoldGate {
    hold_ms: u64,
    pressed_at: Option<u64>,
    fired: bool,
}

impl HoldGate {
    pub fn new(hold_ms: u64) -> Self {
        Self {
            hold_ms,
            pressed_at: None,
            fired: false,
        }
    }

    pub fn set_hold_ms(&mut self, hold_ms: u64) {
        self.hold_ms = hold_ms;
    }

    pub fn on_event(&mut self, event: HoldEvent) -> HoldDecision {
        match event {
            HoldEvent::Press { at_ms } => {
                self.pressed_at = Some(at_ms);
                self.fired = false;
                HoldDecision::Armed
            }
            HoldEvent::Release { at_ms } => {
                let pressed_at = self.pressed_at.take();
                if self.fired {
                    self.fired = false;
                    return HoldDecision::Idle;
                }
                match pressed_at {
                    Some(start) if at_ms.saturating_sub(start) >= self.hold_ms => {
                        // Held long enough but the tick never arrived: still
                        // count as one fire on release so a slow timer cannot
                        // drop a real hold. Tests drive Tick explicitly.
                        HoldDecision::Fire
                    }
                    Some(_) => HoldDecision::Cancelled,
                    None => HoldDecision::Idle,
                }
            }
            HoldEvent::ExtraKey { .. } | HoldEvent::Scroll { .. } => {
                if self.pressed_at.is_some() && !self.fired {
                    self.pressed_at = None;
                    HoldDecision::Cancelled
                } else {
                    HoldDecision::Idle
                }
            }
            HoldEvent::Tick { at_ms } => {
                let Some(start) = self.pressed_at else {
                    return HoldDecision::Idle;
                };
                if self.fired {
                    return HoldDecision::Idle;
                }
                if at_ms.saturating_sub(start) >= self.hold_ms {
                    self.fired = true;
                    HoldDecision::Fire
                } else {
                    HoldDecision::Armed
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ninety_nine_ms_does_not_fire() {
        let mut gate = HoldGate::new(DEFAULT_HOLD_MS);
        assert_eq!(
            gate.on_event(HoldEvent::Press { at_ms: 0 }),
            HoldDecision::Armed
        );
        assert_eq!(
            gate.on_event(HoldEvent::Tick { at_ms: 99 }),
            HoldDecision::Armed
        );
        assert_eq!(
            gate.on_event(HoldEvent::Release { at_ms: 99 }),
            HoldDecision::Cancelled
        );
    }

    #[test]
    fn one_hundred_ms_fires_once() {
        let mut gate = HoldGate::new(DEFAULT_HOLD_MS);
        gate.on_event(HoldEvent::Press { at_ms: 0 });
        assert_eq!(
            gate.on_event(HoldEvent::Tick { at_ms: 100 }),
            HoldDecision::Fire
        );
        assert_eq!(
            gate.on_event(HoldEvent::Tick { at_ms: 180 }),
            HoldDecision::Idle
        );
        assert_eq!(
            gate.on_event(HoldEvent::Release { at_ms: 200 }),
            HoldDecision::Idle
        );
    }

    #[test]
    fn injected_threshold_is_honored() {
        set_hold_ms_override(Some(40));
        let hold = effective_hold_ms(DEFAULT_HOLD_MS);
        assert_eq!(hold, 40);
        let mut gate = HoldGate::new(hold);
        gate.on_event(HoldEvent::Press { at_ms: 0 });
        assert_eq!(
            gate.on_event(HoldEvent::Tick { at_ms: 39 }),
            HoldDecision::Armed
        );
        assert_eq!(
            gate.on_event(HoldEvent::Tick { at_ms: 40 }),
            HoldDecision::Fire
        );
        set_hold_ms_override(None);
        assert_eq!(effective_hold_ms(DEFAULT_HOLD_MS), DEFAULT_HOLD_MS);
    }

    #[test]
    fn passing_combo_and_modifier_scroll_cancel() {
        let mut gate = HoldGate::new(DEFAULT_HOLD_MS);
        gate.on_event(HoldEvent::Press { at_ms: 0 });
        assert_eq!(
            gate.on_event(HoldEvent::ExtraKey { at_ms: 20 }),
            HoldDecision::Cancelled
        );
        gate.on_event(HoldEvent::Press { at_ms: 300 });
        assert_eq!(
            gate.on_event(HoldEvent::Scroll { at_ms: 320 }),
            HoldDecision::Cancelled
        );
        assert_eq!(
            gate.on_event(HoldEvent::Tick { at_ms: 450 }),
            HoldDecision::Idle
        );
    }

    #[test]
    fn one_cycle_fires_at_most_once() {
        let mut gate = HoldGate::new(DEFAULT_HOLD_MS);
        gate.on_event(HoldEvent::Press { at_ms: 0 });
        assert_eq!(
            gate.on_event(HoldEvent::Tick { at_ms: 100 }),
            HoldDecision::Fire
        );
        assert_eq!(
            gate.on_event(HoldEvent::Tick { at_ms: 100 }),
            HoldDecision::Idle
        );
        gate.on_event(HoldEvent::Release { at_ms: 140 });
        gate.on_event(HoldEvent::Press { at_ms: 400 });
        assert_eq!(
            gate.on_event(HoldEvent::Tick { at_ms: 500 }),
            HoldDecision::Fire
        );
    }
}
