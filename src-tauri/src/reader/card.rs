//! Non-activating reader card window. It must not steal focus from the
//! original control or change the selected text.

use super::session::CardPhase;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl};

#[cfg(target_os = "macos")]
use tauri_nspanel::{tauri_panel, CollectionBehavior, PanelBuilder, PanelLevel, StyleMask};

const CARD_LABEL: &str = "reader_card";
const CARD_WIDTH: f64 = 320.0;
const CARD_HEIGHT: f64 = 460.0;

#[cfg(target_os = "macos")]
tauri_panel! {
    panel!(ReaderCardPanel {
        config: {
            can_become_key_window: false,
            is_floating_panel: true
        }
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct ReaderCardState {
    pub phase: String,
    pub selection: Option<String>,
    pub reply: Option<String>,
    pub candidate: Option<String>,
    pub status: Option<String>,
    pub writable: bool,
    pub round: u64,
    pub request: u64,
    pub pinned_question: Option<String>,
    pub question_is_excerpt: bool,
    pub supplement: Option<String>,
    pub elapsed_ms: u64,
    pub elapsed_label: Option<String>,
    pub level: f32,
    pub check_microphone: bool,
    pub copy_only_restore: bool,
    pub pending_transcribe: bool,
    pub isolated: Vec<super::isolate::IsolatedFragment>,
    pub privacy_notice: bool,
    pub can_stop_send: bool,
}

pub fn create_card(app: &AppHandle) {
    if app.get_webview_window(CARD_LABEL).is_some() {
        return;
    }

    #[cfg(target_os = "macos")]
    {
        match PanelBuilder::<_, ReaderCardPanel>::new(app, CARD_LABEL)
            .url(WebviewUrl::App("src/reader/index.html".into()))
            .title("Handy Reader")
            .level(PanelLevel::Status)
            .size(tauri::Size::Logical(tauri::LogicalSize {
                width: CARD_WIDTH,
                height: CARD_HEIGHT,
            }))
            .has_shadow(true)
            .transparent(true)
            .no_activate(true)
            .corner_radius(12.0)
            .style_mask(StyleMask::empty().borderless().nonactivating_panel())
            .with_window(|w| w.decorations(false).transparent(true).focusable(false))
            .collection_behavior(
                CollectionBehavior::new()
                    .can_join_all_spaces()
                    .full_screen_auxiliary(),
            )
            .build()
        {
            Ok(panel) => {
                panel.hide();
            }
            Err(e) => log::error!("Failed to create reader card: {e}"),
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        let builder = tauri::WebviewWindowBuilder::new(
            app,
            CARD_LABEL,
            WebviewUrl::App("src/reader/index.html".into()),
        )
        .title("Handy Reader")
        .inner_size(CARD_WIDTH, CARD_HEIGHT)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .focusable(false)
        .focused(false)
        .visible(false)
        .accept_first_mouse(true);
        if let Err(e) = builder.build() {
            log::error!("Failed to create reader card: {e}");
        }
    }
}

pub fn show_card(app: &AppHandle, near: Option<(f64, f64)>) {
    create_card(app);
    if let Some(window) = app.get_webview_window(CARD_LABEL) {
        if let Some((x, y)) = near.or_else(|| cursor_near(app)) {
            let _ = window.set_position(tauri::LogicalPosition::new(x, y));
        }
        let _ = window.show();
        // Keep the original control focused.
        let _ = window.set_focusable(false);
    }
    crate::shortcut::register_cancel_shortcut(app);
    start_outside_click_watch(app);
}

pub fn hide_card(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(CARD_LABEL) {
        let _ = window.hide();
    }
    let recording = app
        .try_state::<std::sync::Arc<crate::managers::audio::AudioRecordingManager>>()
        .map(|manager| manager.is_recording())
        .unwrap_or(false);
    // Hidden cards drop Reader's Escape intercept immediately. Dictation
    // keeps the cancel shortcut only while it is actually recording.
    if !recording {
        crate::shortcut::unregister_cancel_shortcut(app);
    }
}

fn start_outside_click_watch(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        macos_watch_outside_click(app.clone());
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
    }
}

#[cfg(target_os = "macos")]
fn macos_watch_outside_click(app: AppHandle) {
    use objc2_app_kit::{NSEvent, NSEventMask};
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicBool, Ordering};

    static WATCHING: AtomicBool = AtomicBool::new(false);
    if WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }

    let _ = app.run_on_main_thread({
        let app = app.clone();
        move || {
            let click_app = app.clone();
            let handler = block2::RcBlock::new(move |_event: NonNull<NSEvent>| {
                if !crate::reader::card_visible(&click_app) {
                    return;
                }
                if let Some(window) = click_app.get_webview_window(CARD_LABEL) {
                    if let (Ok(cursor), Ok(position), Ok(size)) = (
                        window.cursor_position(),
                        window.outer_position(),
                        window.outer_size(),
                    ) {
                        let inside = cursor.x >= position.x as f64
                            && cursor.y >= position.y as f64
                            && cursor.x <= (position.x + size.width as i32) as f64
                            && cursor.y <= (position.y + size.height as i32) as f64;
                        if inside {
                            crate::reader::note_inside_click_for(&click_app);
                            return;
                        }
                    }
                }
                if crate::reader::should_ignore_outside_click_for(&click_app) {
                    return;
                }
                crate::reader::on_outside_or_app_switch(&click_app);
            });
            NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
                NSEventMask::LeftMouseDown
                    | NSEventMask::RightMouseDown
                    | NSEventMask::OtherMouseDown,
                &handler,
            );
            std::mem::forget(handler);

            let scroll_app = app.clone();
            let scroll_handler = block2::RcBlock::new(move |_event: NonNull<NSEvent>| {
                crate::reader::note_reader_scroll(&scroll_app);
            });
            NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
                NSEventMask::ScrollWheel,
                &scroll_handler,
            );
            std::mem::forget(scroll_handler);

            let switch_app = app.clone();
            let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
            let center = workspace.notificationCenter();
            let switch_handler = block2::RcBlock::new(
                move |_note: std::ptr::NonNull<objc2_foundation::NSNotification>| {
                    if crate::reader::card_visible(&switch_app) {
                        crate::reader::on_app_switch(&switch_app);
                    }
                },
            );
            let name = objc2_foundation::NSString::from_str(
                "NSWorkspaceDidActivateApplicationNotification",
            );
            unsafe {
                center.addObserverForName_object_queue_usingBlock(
                    Some(&name),
                    None,
                    None,
                    &switch_handler,
                );
            }
            std::mem::forget(switch_handler);
        }
    });
}

pub fn emit_state(app: &AppHandle, state: ReaderCardState) {
    if let Err(e) = app.emit("reader-card-state", state) {
        log::warn!("Failed to emit reader card state: {e}");
    }
}

pub fn phase_name(phase: &CardPhase) -> &'static str {
    match phase {
        CardPhase::Hidden => "hidden",
        CardPhase::Reading => "reading",
        CardPhase::WaitingModel => "waiting",
        CardPhase::ShowingReply => "reply",
        CardPhase::OpeningMic => "opening",
        CardPhase::RecordingFollowUp => "recording",
        CardPhase::Transcribing => "transcribing",
        CardPhase::Retryable => "retry",
        CardPhase::Occupied => "occupied",
        CardPhase::WriteUnconfirmed => "unconfirmed",
        CardPhase::Written => "written",
        CardPhase::PrivacyConfirm => "privacy",
    }
}

fn cursor_near(app: &AppHandle) -> Option<(f64, f64)> {
    crate::input::get_cursor_position(app).map(|(x, y)| (x as f64 + 12.0, y as f64 + 16.0))
}
