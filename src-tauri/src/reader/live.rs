//! Live adopt path: backup clipboard, paste once, read back, restore only
//! if this turn still owns the clipboard.

use super::clip_mutex::{ClipGuard, ClipOwner};
use super::clipboard_backup::{
    contents_unchanged_since_backup, should_restore, BackupDecision, ClipboardFormat,
    ClipboardItem, ClipboardSnapshot,
};
use super::writeback::{
    adopt_once, can_backup_clipboard, verify_target, ClipboardBackup, RefuseReason, TargetSnapshot,
    WriteOutcome,
};
use crate::input::{self, EnigoState};
use std::sync::mpsc;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;

pub fn backup_clipboard(app: &AppHandle) -> (ClipboardBackup, Option<RichBackup>) {
    match snapshot_clipboard(app) {
        Ok(snapshot) => match super::clipboard_backup::classify_snapshot(&snapshot) {
            BackupDecision::Empty => (
                ClipboardBackup::Empty,
                Some(RichBackup::empty(snapshot.change_count)),
            ),
            BackupDecision::Snapshot(stored) => {
                let text = stored.items[0]
                    .formats
                    .iter()
                    .find(|format| {
                        let uti = format.uti.to_ascii_lowercase();
                        uti.contains("utf8-plain-text") || uti.contains("utf16") || uti == "text"
                    })
                    .and_then(|format| String::from_utf8(format.bytes.clone()).ok())
                    .unwrap_or_default();
                let backup = if text.is_empty() {
                    ClipboardBackup::Empty
                } else {
                    ClipboardBackup::Text(text)
                };
                (
                    backup,
                    Some(RichBackup {
                        formats: stored.items[0].formats.clone(),
                        change_count: stored.change_count,
                    }),
                )
            }
            BackupDecision::Refuse(_) => (ClipboardBackup::Unsafe, None),
        },
        Err(_) => fallback_text_backup(app),
    }
}

fn fallback_text_backup(app: &AppHandle) -> (ClipboardBackup, Option<RichBackup>) {
    let clipboard = app.clipboard();
    match clipboard.read_text() {
        Ok(text) if !text.is_empty() => (
            ClipboardBackup::Text(text.clone()),
            Some(RichBackup {
                formats: vec![ClipboardFormat::new(
                    "public.utf8-plain-text",
                    text.into_bytes(),
                )],
                change_count: current_change_count(),
            }),
        ),
        Ok(_) => {
            if clipboard.read_image().is_ok() {
                (ClipboardBackup::Unsafe, None)
            } else {
                (
                    ClipboardBackup::Empty,
                    Some(RichBackup::empty(current_change_count())),
                )
            }
        }
        Err(_) => (ClipboardBackup::Unsafe, None),
    }
}

#[derive(Clone, Debug)]
pub struct RichBackup {
    pub formats: Vec<ClipboardFormat>,
    pub change_count: i64,
}

impl RichBackup {
    fn empty(change_count: i64) -> Self {
        Self {
            formats: Vec::new(),
            change_count,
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
    let _guard = match ClipGuard::try_acquire(ClipOwner::ReaderAdopt) {
        Ok(guard) => guard,
        Err(_) => return WriteOutcome::Refused(RefuseReason::ClipboardBusy),
    };

    let current = match current_target() {
        Ok(snapshot) => snapshot,
        Err(_) => {
            return WriteOutcome::Refused(RefuseReason::Verify(
                super::writeback::VerifyFailure::ControlChanged,
            ))
        }
    };
    if let Err(failure) = verify_target(original, &current) {
        return WriteOutcome::Refused(RefuseReason::Verify(failure));
    }
    let (backup, rich) = backup_clipboard(app);
    if !can_backup_clipboard(&backup) {
        return WriteOutcome::Refused(RefuseReason::ClipboardUnsafe);
    }
    let Some(rich) = rich else {
        return WriteOutcome::Refused(RefuseReason::ClipboardUnsafe);
    };
    if !contents_unchanged_since_backup(rich.change_count, current_change_count()) {
        return WriteOutcome::Refused(RefuseReason::ClipboardUnsafe);
    }

    let mut our_change_count = rich.change_count;
    let outcome = adopt_once(original, &current, candidate, &backup, || {
        paste_once(app, candidate, &mut our_change_count).map_err(|_| ())
    });

    restore_clipboard_if_owned(app, candidate, our_change_count, &rich);
    outcome
}

fn paste_once(
    app: &AppHandle,
    candidate: &str,
    our_change_count: &mut i64,
) -> Result<String, String> {
    app.clipboard()
        .write_text(candidate)
        .map_err(|e| format!("clipboard write failed: {e}"))?;
    *our_change_count = current_change_count();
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

fn restore_clipboard_if_owned(
    app: &AppHandle,
    temporary: &str,
    our_change_count: i64,
    backup: &RichBackup,
) {
    if !should_restore(
        backup.change_count,
        our_change_count,
        current_change_count(),
    ) {
        return;
    }
    let current_text = app.clipboard().read_text().ok();
    if super::writeback::clipboard_restore_decision(current_text.as_deref(), temporary)
        != super::writeback::RestoreDecision::RestoreBackup
        && current_text.as_deref() != Some(temporary)
    {
        // Change count is the ownership source of truth. The text check only
        // blocks restore when the pasteboard no longer holds this turn's write.
        if current_text.is_some() {
            return;
        }
    }
    if backup.formats.is_empty() {
        let _ = app.clipboard().clear();
        return;
    }
    if restore_formats(&backup.formats).is_ok() {
        return;
    }
    if let Some(text) = backup.formats.iter().find_map(|format| {
        let uti = format.uti.to_ascii_lowercase();
        if uti.contains("utf8-plain-text") || uti == "text" {
            String::from_utf8(format.bytes.clone()).ok()
        } else {
            None
        }
    }) {
        let _ = app.clipboard().write_text(&text);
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
    let _guard =
        ClipGuard::try_acquire(ClipOwner::ReaderCopy).map_err(|_| "clipboard busy".to_string())?;
    app.clipboard()
        .write_text(candidate)
        .map_err(|e| format!("Failed to copy candidate: {e}"))
}

fn current_change_count() -> i64 {
    #[cfg(target_os = "macos")]
    {
        macos_pasteboard::change_count()
    }
    #[cfg(not(target_os = "macos"))]
    {
        0
    }
}

fn snapshot_clipboard(_app: &AppHandle) -> Result<ClipboardSnapshot, String> {
    #[cfg(target_os = "macos")]
    {
        macos_pasteboard::snapshot()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = _app;
        Err("rich clipboard snapshot is only available on macOS".into())
    }
}

fn restore_formats(formats: &[ClipboardFormat]) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        macos_pasteboard::restore(formats)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = formats;
        Err("rich clipboard restore is only available on macOS".into())
    }
}

#[cfg(target_os = "macos")]
mod macos_pasteboard {
    use super::{ClipboardFormat, ClipboardItem, ClipboardSnapshot};
    use objc2::rc::Retained;
    use objc2_app_kit::NSPasteboard;
    use objc2_foundation::{NSArray, NSData, NSString};

    pub fn change_count() -> i64 {
        NSPasteboard::generalPasteboard().changeCount() as i64
    }

    pub fn snapshot() -> Result<ClipboardSnapshot, String> {
        let pasteboard = NSPasteboard::generalPasteboard();
        let change_count = pasteboard.changeCount() as i64;
        let items = pasteboard.pasteboardItems();
        let Some(items) = items else {
            return Ok(ClipboardSnapshot {
                items: Vec::new(),
                change_count,
            });
        };
        if items.count() == 0 {
            return Ok(ClipboardSnapshot {
                items: Vec::new(),
                change_count,
            });
        }
        let mut copied_items = Vec::new();
        for item_index in 0..items.count() {
            let item = items.objectAtIndex(item_index);
            let types = item.types();
            let mut formats = Vec::new();
            for index in 0..types.count() {
                let uti = types.objectAtIndex(index);
                let uti_string = uti.to_string();
                let data = item.dataForType(&uti).unwrap_or_else(NSData::new);
                formats.push(ClipboardFormat::new(uti_string, data.to_vec()));
            }
            copied_items.push(ClipboardItem { formats });
        }
        if let Some(board_types) = pasteboard.types() {
            if let Some(first) = copied_items.first_mut() {
                for index in 0..board_types.count() {
                    let uti = board_types.objectAtIndex(index).to_string();
                    if !first.formats.iter().any(|format| format.uti == uti) {
                        let data = pasteboard
                            .dataForType(&NSString::from_str(&uti))
                            .map(|data| data.to_vec())
                            .unwrap_or_default();
                        first.formats.push(ClipboardFormat::new(uti, data));
                    }
                }
            }
        }
        Ok(ClipboardSnapshot {
            items: copied_items,
            change_count,
        })
    }

    pub fn restore(formats: &[ClipboardFormat]) -> Result<(), String> {
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        let types: Vec<Retained<NSString>> = formats
            .iter()
            .map(|format| NSString::from_str(&format.uti))
            .collect();
        let type_array = NSArray::from_retained_slice(&types);
        unsafe {
            pasteboard.declareTypes_owner(&type_array, None);
        }
        for format in formats {
            let data = NSData::with_bytes(&format.bytes);
            let ok = pasteboard.setData_forType(Some(&data), &NSString::from_str(&format.uti));
            if !ok {
                return Err(format!("failed to restore {}", format.uti));
            }
        }
        Ok(())
    }
}
