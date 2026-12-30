//! Handy Reader: first-reader loop around a safe selection, with M2
//! write-back, clipboard, hold, and silent-follow-up hardening.
//!
//! Fn / Ctrl+Fn stay on the existing dictation paths. Ctrl+Option reads the
//! current selection, shows a non-focus card, and never writes unless the
//! user explicitly adopts a candidate.

mod card;
mod clip_mutex;
mod clipboard_backup;
mod editability;
mod hold;
mod identity;
mod live;
mod mutex;
mod offset;
mod pointer;
mod prompt;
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
use card::{emit_state, hide_card, phase_name, show_card, ReaderCardState};
use hold::{effective_hold_ms, HoldDecision, HoldEvent, HoldGate, DEFAULT_HOLD_MS};
use mutex::{release, try_acquire};
use pointer::{PointerGuard, PointerKind};
use prompt::{
    candidate_for_follow_up, first_read_user_prompt, follow_up_user_prompt, parse_model_output,
    user_asked_for_replacement, FIRST_READ_SYSTEM, FOLLOW_UP_SYSTEM,
};
use selection::read_and_classify;
use session::{CardPhase, ReaderSession, RoundToken};
use speech::FollowUpAudio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::{AppHandle, Manager};
use writeback::{RefuseReason, TargetSnapshot, WriteOutcome};

const READER_BINDING: &str = "reader_followup";

pub struct ReaderRuntime {
    session: Mutex<ReaderSession>,
    target: Mutex<Option<TargetSnapshot>>,
    last_spoken: Mutex<Option<String>>,
    hold: Mutex<HoldGate>,
    pointer: Mutex<PointerGuard>,
}

impl ReaderRuntime {
    pub fn new() -> Self {
        Self {
            session: Mutex::new(ReaderSession::new()),
            target: Mutex::new(None),
            last_spoken: Mutex::new(None),
            hold: Mutex::new(HoldGate::new(DEFAULT_HOLD_MS)),
            pointer: Mutex::new(PointerGuard::new()),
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
                | CardPhase::RecordingFollowUp
                | CardPhase::ShowingReply
                | CardPhase::WriteUnconfirmed
                | CardPhase::Occupied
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
        CardPhase::Hidden => begin_first_read(app),
        CardPhase::ShowingReply | CardPhase::WriteUnconfirmed | CardPhase::Occupied => {
            begin_follow_up_recording(app)
        }
        CardPhase::RecordingFollowUp => finish_follow_up_recording(app),
        CardPhase::Reading | CardPhase::WaitingModel | CardPhase::Written => {}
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
    }
    cancel_reader_recording(app);
    if let Some(runtime) = app.try_state::<ReaderRuntime>() {
        runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dismiss();
        *runtime.target.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    clip_mutex::release_any();
    hide_card(app);
}

pub fn cancel_if_active(app: &AppHandle) {
    if card_visible(app) || reader_holds_mic() {
        dismiss(app);
    }
}

fn begin_first_read(app: &AppHandle) {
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
    {
        let mut session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
        if session.begin_follow_up().is_none() {
            release(MicOwner::Reader);
            return;
        }
    }

    let rm = app.state::<Arc<AudioRecordingManager>>();
    if let Err(e) = rm.try_start_recording(READER_BINDING, VadPolicy::Offline) {
        log::warn!("Reader follow-up could not start recording: {e}");
        release(MicOwner::Reader);
        publish_status(app, Some("record-failed"));
        return;
    }
    crate::shortcut::register_cancel_shortcut(app);
    publish(app);
}

fn finish_follow_up_recording(app: &AppHandle) {
    let rm = app.state::<Arc<AudioRecordingManager>>();
    let generation = rm.cancel_generation();
    let samples = rm.stop_recording(READER_BINDING, generation);
    let digital_silence = rm.last_input_silent();
    crate::shortcut::unregister_cancel_shortcut(app);
    release(MicOwner::Reader);

    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };
    let (token, selection) = {
        let session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
        (
            session.current_token(),
            session.selection().map(str::to_string),
        )
    };
    let Some(selection) = selection else {
        return;
    };

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let spoken = match samples {
            Some(samples) if !samples.is_empty() => {
                let tm = app.state::<Arc<TranscriptionManager>>();
                tm.transcribe(samples).unwrap_or_default()
            }
            _ => String::new(),
        };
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
            }
            publish_status(&app, Some("empty-speech"));
            return;
        }
        if let Some(runtime) = app.try_state::<ReaderRuntime>() {
            *runtime
                .last_spoken
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(spoken.clone());
        }
        let allow_candidate = user_asked_for_replacement(&spoken);
        ask_model(
            &app,
            token,
            follow_up_user_prompt(&selection, &spoken),
            FOLLOW_UP_SYSTEM,
            allow_candidate,
        )
        .await;
    });
}

async fn ask_model(
    app: &AppHandle,
    token: RoundToken,
    user_prompt: String,
    system: &str,
    allow_candidate: bool,
) {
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
        publish_status(app, Some("no-model"));
        return;
    };
    let model = settings
        .post_process_models
        .get(&provider.id)
        .cloned()
        .unwrap_or_default();
    if model.trim().is_empty() {
        publish_status(app, Some("no-model"));
        return;
    }
    let api_key = settings
        .post_process_api_keys
        .get(&provider.id)
        .cloned()
        .unwrap_or_default();

    let result = llm_client::send_chat_completion_with_schema(
        &provider,
        api_key,
        &model,
        user_prompt,
        Some(system.to_string()),
        None,
        true,
    )
    .await;

    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };
    match result {
        Ok(Some(raw)) => {
            let parsed = parse_model_output(&raw, allow_candidate);
            let spoken = runtime
                .last_spoken
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .unwrap_or_default();
            let candidate = if allow_candidate {
                candidate_for_follow_up(&spoken, parsed.candidate.clone()).or_else(|| {
                    if parsed.candidate.is_none() && user_asked_for_replacement(&spoken) {
                        Some(parsed.reply.clone())
                    } else {
                        parsed.candidate.clone()
                    }
                })
            } else {
                None
            };
            let accepted = runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .apply_reply(token, parsed.reply, candidate);
            if accepted {
                publish(app);
            }
        }
        _ => {
            if runtime
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .token_is_current(token)
            {
                publish_status(app, Some("model-failed"));
            }
        }
    }
}

fn cancel_reader_recording(app: &AppHandle) {
    if reader_holds_mic() {
        let rm = app.state::<Arc<AudioRecordingManager>>();
        rm.cancel_recording();
        crate::shortcut::unregister_cancel_shortcut(app);
        mutex::release_any();
    }
}

fn publish(app: &AppHandle) {
    publish_status(app, None);
}

fn publish_status(app: &AppHandle, status: Option<&str>) {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };
    let session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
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
        if !session.writable() {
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
            publish_status(&app, Some("unconfirmed"));
            show_card(&app, None);
            Ok("unconfirmed".into())
        }
    }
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
