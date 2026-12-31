//! Handy Reader: first-reader loop around a safe selection, with M2
//! write-back, clipboard, hold, and silent-follow-up hardening, plus M3
//! long-form capture, draft-before-request, and interrupt routing.
//!
//! Fn / Ctrl+Fn stay on the existing dictation paths. Ctrl+Option reads the
//! current selection, shows a non-focus card, and never writes unless the
//! user explicitly adopts a candidate.

mod capture;
mod card;
mod clip_mutex;
mod clipboard_backup;
mod draft;
mod editability;
mod escape;
#[cfg(test)]
mod followup;
mod hold;
mod identity;
mod interrupt;
mod isolate;
mod live;
#[cfg(test)]
mod m41;
#[cfg(test)]
mod m41_followup;
mod merge;
mod mutex;
mod offset;
mod pipeline;
mod pointer;
mod privacy;
mod prompt;
mod recover;
#[cfg(test)]
mod recover_followup;
mod selection;
mod session;
mod speech;
mod writeback;

#[cfg(target_os = "macos")]
mod selection_ax;

pub use identity::{activate_if_identifier, is_active, product_name};

pub mod identity_defaults {
    pub fn transcribe() -> &'static str {
        super::identity::default_transcribe_shortcut()
    }
    pub fn post_process() -> &'static str {
        super::identity::default_post_process_shortcut()
    }
    pub fn reader() -> &'static str {
        super::identity::default_reader_shortcut()
    }
}
pub use clip_mutex::ClipGuard;
pub use mutex::{MicDecision, MicOwner, MicRequest};

pub fn try_acquire_dictation_clipboard() -> Result<ClipGuard, clip_mutex::ClipOwner> {
    ClipGuard::try_acquire(clip_mutex::ClipOwner::Dictation)
}

use crate::audio_toolkit::VadPolicy;
use crate::llm_client;
use crate::managers::audio::AudioRecordingManager;
use crate::managers::transcription::TranscriptionManager;
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::settings::get_settings;
use capture::CaptureSession;
use card::{emit_state, hide_card, phase_name, show_card, ReaderCardState};
use draft::{DraftStore, ReaderDraft};
use escape::{should_save_idle_draft, EscapeAction, EscapeGate, MicHolder, ReaderEscPhase};
use hold::{effective_hold_ms, HoldDecision, HoldEvent, HoldGate, DEFAULT_HOLD_MS};
use interrupt::{should_release_reader_mic, InterruptGuard, InterruptToken};
use mutex::{release, try_acquire};
use pipeline::{after_local_transcript, retry_uses_saved_text, PipelineDecision, RetryGate};
use pointer::{PointerGuard, PointerKind};
use privacy::{decide_privacy, selection_after_confirm, PrivacyAction, PrivacyStore};
use prompt::{
    first_read_schema, first_read_user_prompt, follow_up_schema,
    follow_up_user_prompt_with_context, parse_first_read_output, parse_follow_up_output,
    FIRST_READ_SYSTEM, FOLLOW_UP_SYSTEM,
};
use selection::read_and_classify;
use session::{CardPhase, ReaderSession, RoundToken};
use speech::FollowUpAudio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::{AppHandle, Manager};
use writeback::{RefuseReason, TargetSnapshot, WriteOutcome};

const READER_BINDING: &str = "reader_followup";

pub struct ReaderRuntime {
    session: Mutex<ReaderSession>,
    target: Mutex<Option<TargetSnapshot>>,
    last_spoken: Mutex<Option<String>>,
    pending_samples: Mutex<Option<Vec<f32>>>,
    pending_spoken: Mutex<Option<String>>,
    hold: Mutex<HoldGate>,
    pointer: Mutex<PointerGuard>,
    capture: Mutex<CaptureSession>,
    interrupt: Mutex<InterruptGuard>,
    escape: Mutex<EscapeGate>,
    retry: Mutex<RetryGate>,
    drafts: Mutex<Option<DraftStore>>,
    privacy: Mutex<Option<PrivacyStore>>,
    model_in_flight: AtomicBool,
    send_generation: AtomicU64,
}

impl ReaderRuntime {
    pub fn new() -> Self {
        Self {
            session: Mutex::new(ReaderSession::new()),
            target: Mutex::new(None),
            last_spoken: Mutex::new(None),
            pending_samples: Mutex::new(None),
            pending_spoken: Mutex::new(None),
            hold: Mutex::new(HoldGate::new(DEFAULT_HOLD_MS)),
            pointer: Mutex::new(PointerGuard::new()),
            capture: Mutex::new(CaptureSession::new()),
            interrupt: Mutex::new(InterruptGuard::new()),
            escape: Mutex::new(EscapeGate::new()),
            retry: Mutex::new(RetryGate::new()),
            drafts: Mutex::new(None),
            privacy: Mutex::new(None),
            model_in_flight: AtomicBool::new(false),
            send_generation: AtomicU64::new(1),
        }
    }
}

static HOLD_GENERATION: AtomicU64 = AtomicU64::new(0);
static CLOCK_START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

fn now_ms() -> u64 {
    CLOCK_START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

pub fn init(app: &AppHandle) {
    if !is_active() {
        activate_if_identifier(&app.config().identifier);
    }
    if !is_active() {
        return;
    }
    app.manage(ReaderRuntime::new());
    card::create_card(app);
    if let Some(store) = draft_store(app) {
        recover::maintain(&store);
    }
}

pub fn is_reader_binding(id: &str) -> bool {
    id == "reader"
}

pub fn card_visible(app: &AppHandle) -> bool {
    app.try_state::<ReaderRuntime>()
        .map(|runtime| {
            runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_visible()
        })
        .unwrap_or(false)
}

pub fn reader_holds_mic() -> bool {
    mutex::current_owner() == Some(MicOwner::Reader)
}

/// Dictation start gate. Returns false when the reader already holds the mic.
pub fn allow_dictation_start(app: &AppHandle) -> bool {
    if !is_active() {
        return true;
    }
    match try_acquire(MicRequest::Dictation) {
        MicDecision::Granted => true,
        MicDecision::Occupied { .. } => {
            notices::raise(
                app,
                Notice::new(NoticeCode::MicrophoneBusy, NoticeSource::Dictation),
            );
            false
        }
    }
}

pub fn release_dictation_mic() {
    if is_active() {
        release(MicOwner::Dictation);
    }
}

pub fn note_reader_scroll(app: &AppHandle) {
    if let Some(runtime) = app.try_state::<ReaderRuntime>() {
        let phase = runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .phase()
            .clone();
        let stage = pointer::stage_from_phase(card::phase_name(&phase));
        let _ = runtime
            .pointer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .should_dismiss(
                stage,
                pointer::scroll_kind(false, false, false),
                now_ms(),
                false,
            );
        let _ = runtime
            .hold
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_event(HoldEvent::Scroll { at_ms: now_ms() });
    }
}

pub fn note_reader_extra_key(app: &AppHandle) {
    if let Some(runtime) = app.try_state::<ReaderRuntime>() {
        let _ = runtime
            .hold
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_event(HoldEvent::ExtraKey { at_ms: now_ms() });
    }
}

pub fn note_inside_click_for(app: &AppHandle) {
    if let Some(runtime) = app.try_state::<ReaderRuntime>() {
        let phase = runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .phase()
            .clone();
        let stage = pointer::stage_from_phase(card::phase_name(&phase));
        let _ = runtime
            .pointer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .should_dismiss(stage, PointerKind::InsideClick, now_ms(), false);
    }
}

pub fn should_ignore_outside_click_for(app: &AppHandle) -> bool {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return false;
    };
    let phase = runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .phase()
        .clone();
    let stage = pointer::stage_from_phase(card::phase_name(&phase));
    let modifiers_held = false;
    let dismiss = runtime
        .pointer
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .should_dismiss(stage, PointerKind::OutsideClick, now_ms(), modifiers_held);
    !dismiss
        && matches!(
            phase,
            CardPhase::Reading
                | CardPhase::WaitingModel
                | CardPhase::OpeningMic
                | CardPhase::RecordingFollowUp
                | CardPhase::Transcribing
                | CardPhase::Retryable
                | CardPhase::ShowingReply
                | CardPhase::WriteUnconfirmed
                | CardPhase::Occupied
                | CardPhase::PrivacyConfirm
        )
}

pub fn on_shortcut(app: &AppHandle, is_pressed: bool) {
    if !is_active() {
        return;
    }
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };

    let configured = get_settings(app).reader_hold_ms;
    let hold_ms = effective_hold_ms(configured);
    runtime
        .hold
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .set_hold_ms(hold_ms);

    if is_pressed {
        let generation = HOLD_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        runtime
            .hold
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_event(HoldEvent::Press { at_ms: now_ms() });
        start_hold_watch(app);
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(hold_ms));
            if HOLD_GENERATION.load(Ordering::SeqCst) != generation {
                return;
            }
            let Some(runtime) = app.try_state::<ReaderRuntime>() else {
                return;
            };
            let decision = runtime
                .hold
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .on_event(HoldEvent::Tick { at_ms: now_ms() });
            if decision == HoldDecision::Fire {
                dispatch_reader_action(&app);
            }
        });
        return;
    }

    HOLD_GENERATION.fetch_add(1, Ordering::SeqCst);
    let decision = runtime
        .hold
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .on_event(HoldEvent::Release { at_ms: now_ms() });
    if decision == HoldDecision::Fire {
        dispatch_reader_action(app);
    }
}

fn dispatch_reader_action(app: &AppHandle) {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };

    let phase = runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .phase()
        .clone();

    match phase {
        CardPhase::Hidden => begin_first_read_or_privacy(app),
        CardPhase::PrivacyConfirm => {
            let _ = decide_privacy(false, PrivacyAction::RepeatShortcut);
        }
        CardPhase::ShowingReply
        | CardPhase::WriteUnconfirmed
        | CardPhase::Occupied
        | CardPhase::Reading
        | CardPhase::WaitingModel
        | CardPhase::Retryable => begin_follow_up_recording(app),
        CardPhase::OpeningMic | CardPhase::RecordingFollowUp => finish_follow_up_recording(app),
        CardPhase::Transcribing | CardPhase::Written => {}
    }
}

fn start_hold_watch(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        macos_hold_watch(app.clone());
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
    }
}

#[cfg(target_os = "macos")]
fn macos_hold_watch(app: AppHandle) {
    use objc2_app_kit::{NSEvent, NSEventMask};
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};

    static WATCHING: AtomicBool = AtomicBool::new(false);
    if WATCHING.swap(true, AtomicOrdering::SeqCst) {
        return;
    }
    let _ = app.run_on_main_thread({
        let app = app.clone();
        move || {
            let key_app = app.clone();
            let key_handler = block2::RcBlock::new(move |_event: NonNull<NSEvent>| {
                crate::reader::note_reader_extra_key(&key_app);
            });
            NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
                NSEventMask::KeyDown,
                &key_handler,
            );
            std::mem::forget(key_handler);

            let scroll_app = app.clone();
            let scroll_handler = block2::RcBlock::new(move |_event: NonNull<NSEvent>| {
                crate::reader::note_reader_scroll(&scroll_app);
            });
            NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
                NSEventMask::ScrollWheel,
                &scroll_handler,
            );
            std::mem::forget(scroll_handler);
        }
    });
}

pub fn dismiss(app: &AppHandle) {
    dismiss_idle_card(app, true);
}

fn dismiss_idle_card(app: &AppHandle, save_if_needed: bool) {
    if let Some(runtime) = app.try_state::<ReaderRuntime>() {
        let phase = runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .phase()
            .clone();
        let stage = pointer::stage_from_phase(card::phase_name(&phase));
        let _ = runtime
            .pointer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .should_dismiss(stage, PointerKind::Escape, now_ms(), false);
        if save_if_needed {
            save_idle_draft_if_needed(app);
        }
        runtime
            .interrupt
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .interrupt();
        runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dismiss();
        *runtime.target.lock().unwrap_or_else(|e| e.into_inner()) = None;
        runtime.model_in_flight.store(false, Ordering::SeqCst);
    }
    cancel_reader_recording(app);
    clip_mutex::release_any();
    hide_card(app);
}

pub fn cancel_if_active(app: &AppHandle) {
    // Dictation cancel must not destroy an idle Reader card.
    if reader_holds_mic() || reader_is_capturing(app) {
        interrupt_reader_turn(app);
    }
}

pub fn on_escape(app: &AppHandle, is_pressed: bool) -> bool {
    if !is_active() {
        return false;
    }
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return false;
    };
    if !is_pressed {
        runtime
            .escape
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_release();
        return card_visible(app);
    }
    let first = runtime
        .escape
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .on_press();
    let visible = card_visible(app);
    if !visible {
        return false;
    }
    if !first {
        return true;
    }
    let action = escape::route_capture_interrupt(
        escape::CaptureInterruptEvent::Escape,
        visible,
        escape_phase(app),
        current_mic_holder(app),
    );
    runtime
        .escape
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .mark_handled();
    match action {
        EscapeAction::PassThrough => false,
        EscapeAction::IgnoreRepeat => true,
        EscapeAction::InterruptReader => {
            interrupt_reader_turn(app);
            true
        }
        EscapeAction::CancelDictationKeepCard => {
            crate::utils::cancel_current_operation(app);
            true
        }
        EscapeAction::DismissIdleCard => {
            let privacy_open = app
                .try_state::<ReaderRuntime>()
                .map(|runtime| {
                    matches!(
                        runtime
                            .session
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .phase(),
                        CardPhase::PrivacyConfirm
                    )
                })
                .unwrap_or(false);
            if privacy_open {
                let _ = decide_privacy(false, PrivacyAction::Collapse);
                dismiss_idle_card(app, false);
            } else {
                dismiss_idle_card(app, true);
            }
            true
        }
    }
}

pub fn on_outside_or_app_switch(app: &AppHandle) {
    apply_capture_interrupt(app, escape::CaptureInterruptEvent::OutsideClick);
}

pub fn on_app_switch(app: &AppHandle) {
    apply_capture_interrupt(app, escape::CaptureInterruptEvent::AppSwitch);
}

fn apply_capture_interrupt(app: &AppHandle, event: escape::CaptureInterruptEvent) {
    let action = escape::route_capture_interrupt(
        event,
        card_visible(app),
        escape_phase(app),
        current_mic_holder(app),
    );
    match action {
        EscapeAction::InterruptReader => interrupt_reader_turn(app),
        EscapeAction::DismissIdleCard => dismiss_idle_card(app, true),
        EscapeAction::PassThrough
        | EscapeAction::IgnoreRepeat
        | EscapeAction::CancelDictationKeepCard => {}
    }
}

fn reader_is_capturing(app: &AppHandle) -> bool {
    app.try_state::<ReaderRuntime>()
        .map(|runtime| {
            runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reader_holds_capture()
        })
        .unwrap_or(false)
}

fn escape_phase(app: &AppHandle) -> ReaderEscPhase {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return ReaderEscPhase::Hidden;
    };
    let phase = runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .phase()
        .clone();
    match phase {
        CardPhase::Hidden => ReaderEscPhase::Hidden,
        CardPhase::OpeningMic => ReaderEscPhase::Opening,
        CardPhase::RecordingFollowUp => ReaderEscPhase::Recording,
        CardPhase::Transcribing => ReaderEscPhase::Transcribing,
        CardPhase::WaitingModel | CardPhase::Reading => ReaderEscPhase::Waiting,
        CardPhase::PrivacyConfirm => ReaderEscPhase::PrivacyConfirm,
        _ => ReaderEscPhase::IdleVisible,
    }
}

fn current_mic_holder(app: &AppHandle) -> MicHolder {
    match mutex::current_owner() {
        Some(MicOwner::Reader) => MicHolder::Reader,
        Some(MicOwner::Dictation) => MicHolder::Dictation,
        None => {
            let recording = app
                .try_state::<Arc<AudioRecordingManager>>()
                .map(|manager| manager.is_recording())
                .unwrap_or(false);
            if recording {
                MicHolder::Dictation
            } else {
                MicHolder::None
            }
        }
    }
}

fn privacy_store(app: &AppHandle) -> Option<PrivacyStore> {
    let runtime = app.try_state::<ReaderRuntime>()?;
    {
        let guard = runtime.privacy.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(store) = guard.as_ref() {
            return Some(store.clone());
        }
    }
    let dir = crate::portable::app_data_dir(app)
        .ok()?
        .join("reader-privacy");
    let store = PrivacyStore::new(dir);
    *runtime.privacy.lock().unwrap_or_else(|e| e.into_inner()) = Some(store.clone());
    Some(store)
}

fn privacy_accepted(app: &AppHandle) -> bool {
    privacy_store(app)
        .map(|store| store.accepted())
        .unwrap_or(false)
}

fn begin_first_read_or_privacy(app: &AppHandle) {
    if !privacy_accepted(app) {
        let privacy = decide_privacy(false, PrivacyAction::FirstShortcut);
        if !privacy.show_card || privacy.send_request {
            return;
        }
        let (_raw, decision) = read_and_classify();
        let Some(text) = decision.accepted_text().map(str::to_string) else {
            return;
        };
        let Some(runtime) = app.try_state::<ReaderRuntime>() else {
            return;
        };
        runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .begin_privacy_confirm(text);
        publish_status(app, Some("privacy"));
        show_card(app, None);
        return;
    }
    begin_first_read(app);
}

fn begin_first_read(app: &AppHandle) {
    if !privacy_accepted(app) {
        return;
    }
    let (_raw, decision) = read_and_classify();
    let Some(text) = decision.accepted_text().map(str::to_string) else {
        return;
    };

    let target = live::current_target().ok();
    let writable = target.as_ref().is_some_and(|snapshot| snapshot.writable);
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };
    let token = {
        let mut session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
        let token = session.begin_read(text.clone());
        session.set_writable(writable);
        token
    };
    *runtime.target.lock().unwrap_or_else(|e| e.into_inner()) = target;
    publish(app);
    show_card(app, None);

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        ask_model(
            &app,
            token,
            first_read_user_prompt(&text),
            FIRST_READ_SYSTEM,
            false,
            None,
        )
        .await;
    });
}

fn begin_follow_up_recording(app: &AppHandle) {
    match try_acquire(MicRequest::Reader) {
        MicDecision::Occupied { .. } => {
            if let Some(runtime) = app.try_state::<ReaderRuntime>() {
                runtime
                    .session
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .mark_occupied();
            }
            publish_status(app, Some("microphone-busy"));
            return;
        }
        MicDecision::Granted => {}
    }

    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        release(MicOwner::Reader);
        return;
    };
    let interrupt_token = {
        let mut session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
        if session.begin_follow_up().is_none() {
            release(MicOwner::Reader);
            return;
        }
        runtime
            .capture
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .begin_opening(now_ms());
        runtime
            .interrupt
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .begin_turn()
    };

    let rm = app.state::<Arc<AudioRecordingManager>>();
    let readiness = match rm.try_start_recording(READER_BINDING, VadPolicy::Offline) {
        Ok(ready) => ready,
        Err(e) => {
            log::warn!("Reader follow-up could not start recording: {e}");
            release(MicOwner::Reader);
            runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .restore_after_empty_speech();
            publish_status(app, Some("record-failed"));
            return;
        }
    };
    crate::shortcut::register_cancel_shortcut(app);
    publish_status(app, Some("opening-mic"));
    start_capture_ticker(app, interrupt_token);

    let app_ready = app.clone();
    std::thread::spawn(move || {
        let generation = readiness.generation();
        if !readiness.wait() {
            return;
        }
        let Some(runtime) = app_ready.try_state::<ReaderRuntime>() else {
            return;
        };
        let current = runtime
            .interrupt
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_current(interrupt_token);
        let rm = app_ready.state::<Arc<AudioRecordingManager>>();
        if !current || !rm.is_recording_readiness_current(generation) {
            return;
        }
        runtime
            .capture
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_first_frame(now_ms());
        runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .mark_listening();
        publish_status(&app_ready, Some("listening"));
    });
}

fn start_capture_ticker(app: &AppHandle, token: InterruptToken) {
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(200));
        let Some(runtime) = app.try_state::<ReaderRuntime>() else {
            break;
        };
        if !runtime
            .interrupt
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_current(token)
        {
            break;
        }
        let capturing = runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reader_holds_capture();
        if !capturing {
            break;
        }
        let _ = capture::reader_duration_cap_ms();
        runtime
            .capture
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tick(now_ms());
        publish(&app);
    });
}

fn finish_follow_up_recording(app: &AppHandle) {
    let interrupt_token = current_interrupt_token(app);
    let rm = app.state::<Arc<AudioRecordingManager>>();
    let generation = rm.cancel_generation();
    let samples = rm.stop_recording(READER_BINDING, generation);
    let digital_silence = rm.last_input_silent();
    if card_visible(app) {
        crate::shortcut::register_cancel_shortcut(app);
    } else {
        crate::shortcut::unregister_cancel_shortcut(app);
    }
    release_reader_mic_if_owned();

    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };
    runtime
        .capture
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .stop(now_ms());
    runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .mark_transcribing();
    publish_status(app, Some("transcribing"));

    let (token, selection, discussion) = {
        let session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
        (
            session.current_token(),
            session.selection().map(str::to_string),
            session
                .pinned_question()
                .or(session.reply())
                .unwrap_or("")
                .to_string(),
        )
    };
    let Some(selection) = selection else {
        return;
    };

    if let Some(samples) = samples.as_ref() {
        *runtime
            .pending_samples
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(samples.clone());
        if let Some(store) = draft_store(app) {
            let _ = store.write_temp_audio(samples);
            let id = runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .draft_id()
                .to_string();
            if !id.is_empty() {
                let _ = recover::write_round_audio(&store, &id, samples);
            }
        }
        persist_active_round(app, true, false, false);
    }

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if !interrupt_still_current(&app, interrupt_token) {
            preserve_interrupted_audio(&app, samples, digital_silence).await;
            return;
        }
        let spoken = match samples.clone() {
            Some(samples) if !samples.is_empty() => {
                let tm = app.state::<Arc<TranscriptionManager>>();
                tm.transcribe(samples).unwrap_or_default()
            }
            _ => String::new(),
        };
        if let Some(runtime) = app.try_state::<ReaderRuntime>() {
            *runtime
                .pending_spoken
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(spoken.clone());
        }
        if !interrupt_still_current(&app, interrupt_token) {
            preserve_transcript_without_request(&app, &selection, &discussion, &spoken);
            return;
        }
        complete_follow_up_after_transcript(
            &app,
            FollowUpTurn {
                token,
                interrupt_token,
                selection,
                discussion,
                spoken,
                digital_silence,
                interrupted: false,
            },
        )
        .await;
    });
}

struct FollowUpTurn {
    token: RoundToken,
    interrupt_token: InterruptToken,
    selection: String,
    discussion: String,
    spoken: String,
    digital_silence: bool,
    interrupted: bool,
}

async fn complete_follow_up_after_transcript(app: &AppHandle, turn: FollowUpTurn) {
    let FollowUpTurn {
        token,
        interrupt_token,
        selection,
        discussion,
        spoken,
        digital_silence,
        interrupted,
    } = turn;
    let audio = FollowUpAudio {
        transcript: spoken.clone(),
        digital_silence,
        no_speech: speech::looks_like_no_speech(&spoken),
    };
    if !speech::should_call_follow_up_model(&audio) {
        if let Some(runtime) = app.try_state::<ReaderRuntime>() {
            runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .restore_after_empty_speech();
            if let Some(store) = draft_store(app) {
                store.clear_temp_audio();
            }
        }
        publish_status(app, Some("empty-speech"));
        return;
    }

    if let Some(runtime) = app.try_state::<ReaderRuntime>() {
        runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_pending_fragment(&spoken);
    }
    let outbound = app
        .try_state::<ReaderRuntime>()
        .map(|runtime| {
            runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .outbound_for_turn(None)
        })
        .unwrap_or(spoken.clone());
    if let Some(runtime) = app.try_state::<ReaderRuntime>() {
        *runtime
            .last_spoken
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(outbound.clone());
    }

    let merged = outbound;
    let supplements = app
        .try_state::<ReaderRuntime>()
        .map(|runtime| {
            runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .supplements()
                .to_vec()
        })
        .unwrap_or_default();

    let draft = ReaderDraft {
        selection: selection.to_string(),
        discussion: discussion.to_string(),
        transcript: merged.clone(),
        supplements,
        candidate: None,
        isolated: app
            .try_state::<ReaderRuntime>()
            .map(|runtime| {
                runtime
                    .session
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .isolated()
                    .to_vec()
            })
            .unwrap_or_default(),
    };
    let Some(store) = draft_store(app) else {
        publish_status(app, Some("save-failed"));
        return;
    };
    match after_local_transcript(&store, &audio, draft) {
        PipelineDecision::SkipModelEmptySpeech => {
            publish_status(app, Some("empty-speech"));
        }
        PipelineDecision::PersistFailed => {
            if let Some(runtime) = app.try_state::<ReaderRuntime>() {
                runtime
                    .session
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .mark_retryable();
            }
            persist_active_round(app, false, true, false);
            publish_status(app, Some("save-failed"));
        }
        PipelineDecision::Request(saved) => {
            persist_active_round(app, false, true, false);
            let round_id = app
                .try_state::<ReaderRuntime>()
                .map(|runtime| {
                    runtime
                        .session
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .draft_id()
                        .to_string()
                })
                .unwrap_or_default();
            recover::clear_round_audio(&store, &round_id);
            if interrupted
                || !interrupt_still_current(app, interrupt_token)
                || !privacy_accepted(app)
            {
                if let Some(runtime) = app.try_state::<ReaderRuntime>() {
                    runtime
                        .session
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .interrupt_keep_card();
                }
                persist_active_round(app, false, false, false);
                publish_status(app, Some("stopped-send"));
                return;
            }
            ask_model(
                app,
                token,
                follow_up_user_prompt_with_context(
                    &saved.selection,
                    &saved.discussion,
                    &saved.transcript,
                ),
                FOLLOW_UP_SYSTEM,
                true,
                None,
            )
            .await;
        }
    }
}

async fn ask_model(
    app: &AppHandle,
    token: RoundToken,
    user_prompt: String,
    system: &str,
    allow_candidate: bool,
    retry_fragment_id: Option<String>,
) {
    if !privacy_accepted(app) {
        return;
    }
    let send_generation = if let Some(runtime) = app.try_state::<ReaderRuntime>() {
        if !runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .token_is_current(token)
        {
            return;
        }
        runtime.model_in_flight.store(true, Ordering::SeqCst);
        runtime.send_generation.load(Ordering::SeqCst)
    } else {
        return;
    };
    if let Some(runtime) = app.try_state::<ReaderRuntime>() {
        runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .mark_waiting(token);
    }
    publish(app);

    let settings = get_settings(app);
    let Some(provider) = settings.active_post_process_provider().cloned() else {
        if let Some(runtime) = app.try_state::<ReaderRuntime>() {
            runtime.model_in_flight.store(false, Ordering::SeqCst);
        }
        publish_status(app, Some("no-model"));
        return;
    };
    let model = settings
        .post_process_models
        .get(&provider.id)
        .cloned()
        .unwrap_or_default();
    if model.trim().is_empty() {
        if let Some(runtime) = app.try_state::<ReaderRuntime>() {
            runtime.model_in_flight.store(false, Ordering::SeqCst);
        }
        publish_status(app, Some("no-model"));
        return;
    }
    let api_key = settings
        .post_process_api_keys
        .get(&provider.id)
        .cloned()
        .unwrap_or_default();

    let schema = if allow_candidate {
        Some(follow_up_schema())
    } else {
        Some(first_read_schema())
    };
    let result = llm_client::send_chat_completion_with_schema(
        &provider,
        api_key,
        &model,
        user_prompt,
        Some(system.to_string()),
        schema,
        true,
    )
    .await;

    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };
    runtime.model_in_flight.store(false, Ordering::SeqCst);
    if runtime.send_generation.load(Ordering::SeqCst) != send_generation {
        return;
    }
    if !runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .token_is_current(token)
    {
        return;
    }
    match result {
        Ok(Some(raw)) => {
            let parsed = if allow_candidate {
                parse_follow_up_output(&raw)
            } else {
                parse_first_read_output(&raw)
            };
            let candidate = if allow_candidate {
                parsed.candidate.clone()
            } else {
                None
            };
            let accepted = runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .apply_reply(token, parsed.reply, candidate);
            if accepted {
                if let Some(id) = retry_fragment_id.as_deref() {
                    runtime
                        .session
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .drop_isolated(id);
                }
            }
            if accepted {
                persist_active_round(app, false, false, false);
                publish(app);
            }
        }
        _ => {
            let has_draft = {
                let session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
                session.has_voice_supplement()
                    || session.pending_fragment().is_some()
                    || !session.isolated().is_empty()
            };
            if has_draft {
                runtime
                    .session
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .mark_retryable();
                persist_active_round(app, false, true, false);
                publish_status(app, Some("retry"));
            } else {
                publish_status(app, Some("model-failed"));
            }
        }
    }
}

fn cancel_reader_recording(app: &AppHandle) {
    let later_owner = mutex::current_owner() == Some(MicOwner::Dictation);
    if should_release_reader_mic(reader_holds_mic(), later_owner) {
        let rm = app.state::<Arc<AudioRecordingManager>>();
        rm.cancel_recording();
        if !card_visible(app) {
            crate::shortcut::unregister_cancel_shortcut(app);
        }
        release(MicOwner::Reader);
    }
}

fn release_reader_mic_if_owned() {
    let later_owner = mutex::current_owner() == Some(MicOwner::Dictation);
    if should_release_reader_mic(reader_holds_mic(), later_owner) {
        release(MicOwner::Reader);
    }
}

fn current_interrupt_token(app: &AppHandle) -> InterruptToken {
    app.try_state::<ReaderRuntime>()
        .map(|runtime| {
            runtime
                .interrupt
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .current_token()
        })
        .unwrap_or(InterruptToken { generation: 0 })
}

fn interrupt_still_current(app: &AppHandle, token: InterruptToken) -> bool {
    app.try_state::<ReaderRuntime>()
        .map(|runtime| {
            runtime
                .interrupt
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_current(token)
        })
        .unwrap_or(false)
}

fn draft_store(app: &AppHandle) -> Option<DraftStore> {
    let runtime = app.try_state::<ReaderRuntime>()?;
    {
        let guard = runtime.drafts.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(store) = guard.as_ref() {
            return Some(store.clone());
        }
    }
    let dir = crate::portable::app_data_dir(app)
        .ok()?
        .join("reader-drafts");
    let store = DraftStore::new(dir);
    recover::maintain(&store);
    *runtime.drafts.lock().unwrap_or_else(|e| e.into_inner()) = Some(store.clone());
    Some(store)
}

fn session_draft(session: &ReaderSession) -> ReaderDraft {
    ReaderDraft {
        selection: session.selection().unwrap_or("").to_string(),
        discussion: session
            .reply()
            .or(session.pinned_question())
            .unwrap_or("")
            .to_string(),
        transcript: session
            .merged_supplement()
            .or_else(|| session.pending_fragment().map(str::to_string))
            .or_else(|| session.isolated().last().map(|item| item.text.clone()))
            .unwrap_or_default(),
        supplements: session.supplements().to_vec(),
        candidate: session.candidate().map(str::to_string),
        isolated: session.isolated().to_vec(),
    }
}

fn persist_active_round(
    app: &AppHandle,
    pending_transcribe: bool,
    pending_request: bool,
    write_unconfirmed: bool,
) -> bool {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return false;
    };
    let (id, generation, draft) = {
        let session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
        (
            session.draft_id().to_string(),
            session.generation(),
            session_draft(&session),
        )
    };
    if id.is_empty() {
        return false;
    }
    let Some(mut store) = draft_store(app) else {
        return false;
    };
    store.set_active_round_id(Some(id.clone()));
    if recover::late_upsert_blocked(&store, &id, generation) {
        recover::clear_round_audio(&store, &id);
        store.clear_temp_audio();
        return false;
    }
    match recover::persist_round(
        &store,
        &id,
        generation,
        &draft,
        pending_transcribe,
        pending_request,
        write_unconfirmed,
    ) {
        Some(record) => {
            runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .set_generation(record.generation);
            true
        }
        None => false,
    }
}

fn complete_active_round(app: &AppHandle, reason: recover::CloseReason) {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };
    let id = runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .draft_id()
        .to_string();
    if id.is_empty() {
        return;
    }
    if let Some(store) = draft_store(app) {
        recover::complete(&store, &id, reason);
    }
}

fn interrupt_reader_turn(app: &AppHandle) {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };
    runtime
        .interrupt
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .interrupt();
    runtime.send_generation.fetch_add(1, Ordering::SeqCst);
    runtime.model_in_flight.store(false, Ordering::SeqCst);

    let samples = if reader_holds_mic() {
        let rm = app.state::<Arc<AudioRecordingManager>>();
        let generation = rm.cancel_generation();
        let samples = rm.stop_recording(READER_BINDING, generation);
        release_reader_mic_if_owned();
        samples
    } else {
        runtime
            .pending_samples
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    };
    runtime
        .capture
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .stop(now_ms());

    if card_visible(app) {
        crate::shortcut::register_cancel_shortcut(app);
    }

    let digital_silence = app
        .try_state::<Arc<AudioRecordingManager>>()
        .map(|manager| manager.last_input_silent())
        .unwrap_or(false);
    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        preserve_interrupted_audio(&app_clone, samples, digital_silence).await;
    });
}

async fn preserve_interrupted_audio(
    app: &AppHandle,
    samples: Option<Vec<f32>>,
    digital_silence: bool,
) {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };
    let (selection, discussion) = {
        let session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
        (
            session.selection().unwrap_or("").to_string(),
            session
                .pinned_question()
                .or(session.reply())
                .unwrap_or("")
                .to_string(),
        )
    };
    if selection.is_empty() {
        runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .interrupt_keep_card();
        publish_status(app, Some("interrupted-saved"));
        return;
    }
    if let Some(samples) = samples.as_ref() {
        if let Some(store) = draft_store(app) {
            let _ = store.write_temp_audio(samples);
            let id = runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .draft_id()
                .to_string();
            if !id.is_empty() {
                let _ = recover::write_round_audio(&store, &id, samples);
            }
        }
        persist_active_round(app, true, false, false);
    }
    let spoken = match samples {
        Some(samples) if !samples.is_empty() && !digital_silence => {
            let tm = app.state::<Arc<TranscriptionManager>>();
            tm.transcribe(samples).unwrap_or_default()
        }
        _ => runtime
            .pending_spoken
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .or_else(|| {
                runtime
                    .last_spoken
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone()
            })
            .unwrap_or_default(),
    };
    preserve_transcript_without_request(app, &selection, &discussion, &spoken);
}

fn preserve_transcript_without_request(
    app: &AppHandle,
    _selection: &str,
    _discussion: &str,
    spoken: &str,
) {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };
    if !spoken.trim().is_empty() && !speech::looks_like_no_speech(spoken) {
        runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_pending_fragment(spoken);
    }
    runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .interrupt_keep_card();
    let session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
    let draft = session_draft(&session);
    drop(session);
    if !draft.transcript.trim().is_empty()
        || draft.candidate.is_some()
        || !draft.isolated.is_empty()
    {
        persist_active_round(
            app,
            draft.transcript.trim().is_empty() && draft.isolated.is_empty(),
            false,
            false,
        );
    } else {
        persist_active_round(app, true, false, false);
    }
    publish_status(app, Some("stopped-send"));
}

fn save_idle_draft_if_needed(app: &AppHandle) {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };
    let session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
    let save = should_save_idle_draft(
        session.has_voice_supplement() || !session.isolated().is_empty(),
        session.candidate().is_some(),
    );
    if !save {
        return;
    }
    let draft = session_draft(&session);
    drop(session);
    persist_active_round(app, false, false, false);
    let _ = draft;
}

pub fn note_reader_levels(app: &AppHandle, levels: &[f32]) {
    if !reader_holds_mic() {
        return;
    }
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };
    runtime
        .capture
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .on_levels(now_ms(), levels);
    let listening = matches!(
        runtime
            .capture
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .phase(),
        capture::CapturePhase::Listening
    );
    if listening {
        runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .mark_listening();
    }
    publish(app);
}

fn publish(app: &AppHandle) {
    publish_status(app, None);
}

fn publish_status(app: &AppHandle, status: Option<&str>) {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };
    let session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
    let status = status.or_else(|| {
        if session.pending_transcribe() {
            Some("retry-transcribe")
        } else if session.pending_request() {
            Some("retry")
        } else {
            None
        }
    });
    let capture = runtime.capture.lock().unwrap_or_else(|e| e.into_inner());
    let snap = capture.snapshot();
    let capturing = session.reader_holds_capture();
    emit_state(
        app,
        ReaderCardState {
            phase: phase_name(session.phase()).to_string(),
            selection: session.selection().map(str::to_string),
            reply: session.reply().map(str::to_string),
            candidate: session.candidate().map(str::to_string),
            status: status.map(str::to_string),
            writable: session.writable(),
            round: session.current_token().round,
            request: session.current_token().request,
            pinned_question: session.pinned_question().map(str::to_string),
            question_is_excerpt: session.question_is_excerpt(),
            supplement: session.merged_supplement(),
            elapsed_ms: if capturing { snap.elapsed_ms } else { 0 },
            elapsed_label: if capturing {
                Some(snap.elapsed_label)
            } else {
                None
            },
            level: if capturing { snap.level } else { 0.0 },
            check_microphone: capturing && snap.check_microphone,
            copy_only_restore: session.copy_only_restore(),
            pending_transcribe: session.pending_transcribe(),
            isolated: session.isolated().to_vec(),
            privacy_notice: matches!(session.phase(), CardPhase::PrivacyConfirm),
            can_stop_send: matches!(
                session.phase(),
                CardPhase::Transcribing | CardPhase::WaitingModel | CardPhase::Reading
            ),
        },
    );
}

#[tauri::command]
#[specta::specta]
pub fn reader_dismiss(app: AppHandle) {
    dismiss(&app);
}

#[tauri::command]
#[specta::specta]
pub fn reader_copy_supplement(app: AppHandle) -> Result<(), String> {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return Err("reader inactive".into());
    };
    let supplement = runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .merged_supplement()
        .ok_or_else(|| "no supplement".to_string())?;
    live::copy_candidate_only(&app, &supplement)
}

#[tauri::command]
#[specta::specta]
pub fn reader_retry_follow_up(app: AppHandle) -> Result<(), String> {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return Err("reader inactive".into());
    };
    {
        let mut retry = runtime.retry.lock().unwrap_or_else(|e| e.into_inner());
        if !retry.try_begin() {
            return Ok(());
        }
    }
    let store = draft_store(&app).ok_or_else(|| "draft missing".to_string())?;
    let draft_id = runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .draft_id()
        .to_string();
    let saved = recover::get_record(&store, &draft_id)
        .map(|record| record.draft)
        .or_else(|| store.read())
        .ok_or_else(|| "draft missing".to_string())?;
    if !privacy_accepted(&app) {
        runtime
            .retry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .finish();
        return Err("privacy".into());
    }
    let sendable = {
        let session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
        session.outbound_for_turn(None)
    };
    let payload = if sendable.trim().is_empty() {
        saved
            .supplements
            .iter()
            .map(|part| part.trim())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        sendable
    };
    if payload.trim().is_empty() || isolate::outbound_contains_isolated(&payload, &saved.isolated) {
        runtime
            .retry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .finish();
        return Err("draft empty".into());
    }
    let _ = retry_uses_saved_text(&saved, None);
    let token = runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .current_token();
    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        ask_model(
            &app_clone,
            token,
            follow_up_user_prompt_with_context(&saved.selection, &saved.discussion, &payload),
            FOLLOW_UP_SYSTEM,
            true,
            None,
        )
        .await;
        if let Some(runtime) = app_clone.try_state::<ReaderRuntime>() {
            runtime
                .retry
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .finish();
        }
    });
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn reader_copy_candidate(app: AppHandle) -> Result<(), String> {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return Err("reader inactive".into());
    };
    let candidate = runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .candidate()
        .map(str::to_string)
        .ok_or_else(|| "no candidate".to_string())?;
    match live::copy_candidate_only(&app, &candidate) {
        Ok(()) => Ok(()),
        Err(err) if err.contains("clipboard busy") => {
            publish_status(&app, Some("clipboard-busy"));
            Err(err)
        }
        Err(err) => Err(err),
    }
}

#[tauri::command]
#[specta::specta]
pub fn reader_adopt_candidate(app: AppHandle) -> Result<String, String> {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return Err("reader inactive".into());
    };
    let (token, candidate) = {
        let mut session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
        if session.copy_only_restore() || !session.writable() {
            publish_status(&app, Some("copy-only"));
            return Ok("copy-only".into());
        }
        if !session.begin_adopt() {
            return Ok("busy".into());
        }
        (
            session.current_token(),
            session
                .candidate()
                .map(str::to_string)
                .ok_or_else(|| "no candidate".to_string())?,
        )
    };
    let original = runtime
        .target
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .ok_or_else(|| "original target missing".to_string())?;

    let outcome = live::adopt_candidate(&app, &original, &candidate);
    runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .end_adopt();

    match outcome {
        WriteOutcome::Written => {
            runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .mark_written(token);
            complete_active_round(&app, recover::CloseReason::Adopted);
            publish_status(&app, Some("written"));
            hide_card(&app);
            runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .dismiss();
            Ok("written".into())
        }
        WriteOutcome::MaybeWritten => {
            runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .mark_write_unconfirmed(token);
            persist_active_round(&app, false, false, true);
            publish_status(&app, Some("maybe-written"));
            show_card(&app, None);
            Ok("maybe-written".into())
        }
        WriteOutcome::Unconfirmed => {
            runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .mark_write_unconfirmed(token);
            persist_active_round(&app, false, false, true);
            publish_status(&app, Some("unconfirmed"));
            show_card(&app, None);
            Ok("unconfirmed".into())
        }
        WriteOutcome::Refused(RefuseReason::ClipboardBusy) => {
            publish_status(&app, Some("clipboard-busy"));
            show_card(&app, None);
            Ok("clipboard-busy".into())
        }
        WriteOutcome::Refused(RefuseReason::ClipboardUnsafe) => {
            runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .mark_write_unconfirmed(token);
            persist_active_round(&app, false, false, true);
            publish_status(&app, Some("clipboard-unsafe"));
            show_card(&app, None);
            Ok("clipboard-unsafe".into())
        }
        WriteOutcome::Refused(_) => {
            runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .mark_write_unconfirmed(token);
            persist_active_round(&app, false, false, true);
            publish_status(&app, Some("unconfirmed"));
            show_card(&app, None);
            Ok("unconfirmed".into())
        }
    }
}

#[tauri::command]
#[specta::specta]
pub fn reader_list_recoverable(app: AppHandle) -> Result<Vec<recover::RecoverSummary>, String> {
    if !is_active() {
        return Ok(Vec::new());
    }
    Ok(draft_store(&app)
        .map(|store| recover::list_recoverable(&store))
        .unwrap_or_default())
}

#[tauri::command]
#[specta::specta]
pub fn reader_delete_recoverable(app: AppHandle, id: String) -> Result<(), String> {
    if !is_active() {
        return Err("reader inactive".into());
    }
    let store = draft_store(&app).ok_or_else(|| "draft missing".to_string())?;
    if recover::complete(&store, &id, recover::CloseReason::Deleted) {
        Ok(())
    } else {
        Err("delete failed".into())
    }
}

#[tauri::command]
#[specta::specta]
pub fn reader_restore_draft(app: AppHandle, id: String) -> Result<(), String> {
    if !is_active() {
        return Err("reader inactive".into());
    }
    if reader_holds_mic() || reader_is_capturing(&app) {
        return Err("recording".into());
    }
    let recording = app
        .try_state::<Arc<AudioRecordingManager>>()
        .map(|manager| manager.is_recording())
        .unwrap_or(false);
    if recording {
        return Err("recording".into());
    }
    let store = draft_store(&app).ok_or_else(|| "draft missing".to_string())?;
    let record = recover::get_record(&store, &id).ok_or_else(|| "draft missing".to_string())?;
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return Err("reader inactive".into());
    };
    runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .restore_from_draft(session::RestoreDraft {
            draft_id: record.id.clone(),
            generation: record.generation,
            selection: record.draft.selection.clone(),
            discussion: record.draft.discussion.clone(),
            supplements: record.draft.supplements.clone(),
            candidate: record.draft.candidate.clone(),
            pending_transcribe: record.pending_transcribe,
            pending_request: record.pending_request,
            isolated: record.draft.isolated.clone(),
        });
    *runtime.target.lock().unwrap_or_else(|e| e.into_inner()) = None;
    publish_status(
        &app,
        Some(if record.pending_transcribe {
            "retry-transcribe"
        } else if record.pending_request {
            "retry"
        } else {
            "copy-only"
        }),
    );
    show_card(&app, None);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn reader_retry_transcribe(app: AppHandle) -> Result<(), String> {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return Err("reader inactive".into());
    };
    if reader_holds_mic() || reader_is_capturing(&app) {
        return Err("recording".into());
    }
    let id = runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .draft_id()
        .to_string();
    let store = draft_store(&app).ok_or_else(|| "draft missing".to_string())?;
    let samples = recover::read_round_audio(&store, &id)
        .or_else(|| crate::audio_toolkit::read_wav_samples(store.temp_audio_path()).ok())
        .ok_or_else(|| "audio missing".to_string())?;
    let tm = app.state::<Arc<TranscriptionManager>>();
    let spoken = tm.transcribe(samples).unwrap_or_default();
    if spoken.trim().is_empty() || speech::looks_like_no_speech(&spoken) {
        return Err("empty speech".into());
    }
    let stopped = {
        let session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
        !session.last_round_generated() || !session.isolated().is_empty()
    };
    if stopped {
        runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_pending_fragment(&spoken);
        runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .isolate_pending_fragment();
        runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .mark_pending_transcribe(false);
        persist_active_round(&app, false, false, false);
        recover::clear_round_audio(&store, &id);
        store.clear_temp_audio();
        publish_status(&app, Some("isolated"));
        return Ok(());
    }
    runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .append_supplement(&spoken);
    runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .mark_pending_transcribe(false);
    runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .mark_pending_request(true);
    persist_active_round(&app, false, true, false);
    recover::clear_round_audio(&store, &id);
    store.clear_temp_audio();
    publish_status(&app, Some("retry"));
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn reader_privacy_confirm(app: AppHandle) -> Result<(), String> {
    if !is_active() {
        return Err("reader inactive".into());
    }
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return Err("reader inactive".into());
    };
    let pending = runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .privacy_selection()
        .unwrap_or("")
        .to_string();
    let decision = decide_privacy(privacy_accepted(&app), PrivacyAction::Confirm);
    if decision.persist_consent {
        if let Some(store) = privacy_store(&app) {
            let _ = store.accept();
        }
    }
    let (raw, _) = read_and_classify();
    if selection_after_confirm(&pending, &raw).is_none() {
        dismiss_idle_card(&app, false);
        return Ok(());
    }
    runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .dismiss();
    begin_first_read(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn reader_privacy_cancel(app: AppHandle) -> Result<(), String> {
    let privacy = decide_privacy(privacy_accepted(&app), PrivacyAction::Cancel);
    if privacy.send_request || privacy.record_consent {
        return Err("privacy".into());
    }
    dismiss_idle_card(&app, false);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn reader_stop_send(app: AppHandle) -> Result<(), String> {
    interrupt_reader_turn(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn reader_retry_isolated(app: AppHandle, id: String) -> Result<(), String> {
    if !privacy_accepted(&app) {
        return Err("privacy".into());
    }
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return Err("reader inactive".into());
    };
    let (token, selection, discussion, payload) = {
        let session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
        let payload = session.outbound_for_turn(Some(&id));
        (
            session.current_token(),
            session.selection().unwrap_or("").to_string(),
            session
                .reply()
                .or(session.pinned_question())
                .unwrap_or("")
                .to_string(),
            payload,
        )
    };
    if payload.trim().is_empty() {
        return Err("fragment missing".into());
    }
    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        ask_model(
            &app_clone,
            token,
            follow_up_user_prompt_with_context(&selection, &discussion, &payload),
            FOLLOW_UP_SYSTEM,
            true,
            Some(id),
        )
        .await;
    });
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn reader_copy_isolated(app: AppHandle, id: String) -> Result<(), String> {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return Err("reader inactive".into());
    };
    let text = runtime
        .session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .isolated()
        .iter()
        .find(|item| item.id == id)
        .map(|item| item.text.clone())
        .ok_or_else(|| "fragment missing".to_string())?;
    live::copy_candidate_only(&app, &text)
}

#[cfg(test)]
mod integration_tests {
    use super::selection::{classify_selection, RawSelection, RejectReason, SelectionDecision};

    #[test]
    fn abandoned_selection_never_becomes_a_model_request() {
        let raw = RawSelection {
            accessibility_trusted: true,
            readable: true,
            selected_text: Some("   ".into()),
            ..RawSelection::default()
        };
        assert_eq!(
            classify_selection(&raw),
            SelectionDecision::Reject(RejectReason::Blank)
        );
        assert!(classify_selection(&raw).accepted_text().is_none());
    }
}
