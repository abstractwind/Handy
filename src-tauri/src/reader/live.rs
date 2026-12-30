//! Live adopt path: backup clipboard, paste once, read back, restore only
//! if this turn still owns the clipboard.

use super::writeback::{
    adopt_once, can_backup_clipboard, clipboard_restore_decision, verify_target, ClipboardBackup,
    RestoreDecision, TargetSnapshot, WriteOutcome,
};
use crate::input::{self, EnigoState};
use std::sync::mpsc;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;

pub fn backup_clipboard(app: &AppHandle) -> ClipboardBackup {
    let clipboard = app.clipboard();
    match clipboard.read_text() {
        Ok(text) if !text.is_empty() => ClipboardBackup::Text(text),
        Ok(_) => {
            if clipboard.read_image().is_ok() {
                ClipboardBackup::Unsafe
            } else {
                ClipboardBackup::Empty
            }
        }
        Err(_) => {
            if clipboard.read_image().is_ok() {
                ClipboardBackup::Unsafe
            } else {
                ClipboardBackup::Empty
            }
        }
    }
}

pub fn current_target() -> Result<TargetSnapshot, String> {
    #[cfg(target_os = "macos")]
    {
        super::selection_ax::capture_target().map(|(snapshot, _)| snapshot)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("selection write-back is only available on macOS".into())
    }
}

pub fn adopt_candidate(
    app: &AppHandle,
    original: &TargetSnapshot,
    candidate: &str,
) -> WriteOutcome {
    let current = match current_target() {
        Ok(snapshot) => snapshot,
        Err(_) => {
            return WriteOutcome::Refused(super::writeback::RefuseReason::Verify(
                super::writeback::VerifyFailure::ControlChanged,
            ))
        }
    };
    if let Err(failure) = verify_target(original, &current) {
        return WriteOutcome::Refused(super::writeback::RefuseReason::Verify(failure));
    }
    let backup = backup_clipboard(app);
    if !can_backup_clipboard(&backup) {
        return WriteOutcome::Refused(super::writeback::RefuseReason::ClipboardUnsafe);
    }

    let outcome = adopt_once(original, &current, candidate, &backup, || {
        paste_once(app, candidate).map_err(|_| ())
    });

    restore_clipboard_if_owned(app, candidate, &backup);
    outcome
}

fn paste_once(app: &AppHandle, candidate: &str) -> Result<String, String> {
    app.clipboard()
        .write_text(candidate)
        .map_err(|e| format!("clipboard write failed: {e}"))?;
    std::thread::sleep(Duration::from_millis(40));
    inject_paste(app)?;
    std::thread::sleep(Duration::from_millis(180));
    #[cfg(target_os = "macos")]
    {
        super::selection_ax::read_document()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("read-back unavailable".into())
    }
}

fn restore_clipboard_if_owned(app: &AppHandle, temporary: &str, backup: &ClipboardBackup) {
    let current = app.clipboard().read_text().ok();
    if clipboard_restore_decision(current.as_deref(), temporary) != RestoreDecision::RestoreBackup {
        return;
    }
    match backup {
        ClipboardBackup::Text(text) => {
            let _ = app.clipboard().write_text(text);
        }
        ClipboardBackup::Empty => {
            let _ = app.clipboard().clear();
        }
        ClipboardBackup::Unsafe => {}
    }
}

fn inject_paste(app: &AppHandle) -> Result<(), String> {
    let (tx, rx) = mpsc::sync_channel(1);
    let app_clone = app.clone();
    app.run_on_main_thread(move || {
        let result = (|| {
            let enigo_state = app_clone
                .try_state::<EnigoState>()
                .ok_or("Enigo state not initialized")?;
            let mut enigo = enigo_state
                .0
                .lock()
                .map_err(|e| format!("Failed to lock Enigo: {e}"))?;
            input::send_paste_ctrl_v(&mut enigo, 40)
        })();
        let _ = tx.send(result);
    })
    .map_err(|e| format!("Failed to run paste on the main thread: {e}"))?;
    rx.recv()
        .map_err(|_| "Main thread dropped the paste request".to_string())?
}

pub fn copy_candidate_only(app: &AppHandle, candidate: &str) -> Result<(), String> {
    app.clipboard()
        .write_text(candidate)
        .map_err(|e| format!("Failed to copy candidate: {e}"))
}
