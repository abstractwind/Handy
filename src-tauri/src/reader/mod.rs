//! Handy Reader M1: first-reader loop around a safe selection.
//!
//! Fn / Ctrl+Fn stay on the existing dictation paths. Ctrl+Option reads the
//! current selection, shows a non-focus card, and never writes unless the
//! user explicitly adopts a candidate.

mod card;
mod identity;
mod live;
mod mutex;
mod prompt;
mod selection;
mod session;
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
pub use mutex::{MicDecision, MicOwner, MicRequest};

use crate::audio_toolkit::VadPolicy;
use crate::llm_client;
use crate::managers::audio::AudioRecordingManager;
use crate::managers::transcription::TranscriptionManager;
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::settings::get_settings;
use card::{emit_state, hide_card, phase_name, show_card, ReaderCardState};
use mutex::{release, try_acquire};
use prompt::{
    candidate_for_follow_up, first_read_user_prompt, follow_up_user_prompt, parse_model_output,
    user_asked_for_replacement, FIRST_READ_SYSTEM, FOLLOW_UP_SYSTEM,
};
use selection::read_and_classify;
use session::{CardPhase, ReaderSession, RoundToken};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager};
use writeback::{TargetSnapshot, WriteOutcome};

const READER_BINDING: &str = "reader_followup";

pub struct ReaderRuntime {
    session: Mutex<ReaderSession>,
    target: Mutex<Option<TargetSnapshot>>,
    last_spoken: Mutex<Option<String>>,
}

impl ReaderRuntime {
    pub fn new() -> Self {
        Self {
            session: Mutex::new(ReaderSession::new()),
            target: Mutex::new(None),
            last_spoken: Mutex::new(None),
        }
    }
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

pub fn on_shortcut(app: &AppHandle, is_pressed: bool) {
    if !is_active() || !is_pressed {
        return;
    }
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

pub fn dismiss(app: &AppHandle) {
    cancel_reader_recording(app);
    if let Some(runtime) = app.try_state::<ReaderRuntime>() {
        runtime
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dismiss();
        *runtime.target.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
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
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return;
    };
    let token = {
        let mut session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
        session.begin_read(text.clone())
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
        if spoken.trim().is_empty() {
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
    live::copy_candidate_only(&app, &candidate)
}

#[tauri::command]
#[specta::specta]
pub fn reader_adopt_candidate(app: AppHandle) -> Result<String, String> {
    let Some(runtime) = app.try_state::<ReaderRuntime>() else {
        return Err("reader inactive".into());
    };
    let (token, candidate) = {
        let session = runtime.session.lock().unwrap_or_else(|e| e.into_inner());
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

    match live::adopt_candidate(&app, &original, &candidate) {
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
        WriteOutcome::Unconfirmed | WriteOutcome::Refused(_) => {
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
