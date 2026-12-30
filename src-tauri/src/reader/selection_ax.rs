//! macOS accessibility read of the focused selection.
//!
//! Uses AX attributes only. Does not copy, does not read the clipboard,
//! and does not walk the whole page.

#![cfg(target_os = "macos")]

use super::selection::RawSelection;
use super::writeback::{TargetSnapshot, TextRange};
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::string::{CFString, CFStringRef};
use std::ffi::c_void;
use std::ptr;

type AXUIElementRef = *const c_void;
type AXError = i32;
type CFIndex = isize;

const AX_ERROR_SUCCESS: AXError = 0;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXUIElementCreateSystemWide() -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> AXError;
    fn AXUIElementGetPid(element: AXUIElementRef, pid: *mut i32) -> AXError;
    fn AXValueGetValue(value: CFTypeRef, the_type: u32, value_ptr: *mut c_void) -> u8;
    fn AXUIElementIsAttributeSettable(
        element: AXUIElementRef,
        attribute: CFStringRef,
        settable: *mut u8,
    ) -> AXError;
}

const K_AX_VALUE_CF_RANGE: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct CFRange {
    location: CFIndex,
    length: CFIndex,
}

pub fn is_trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

pub fn read_focused_selection() -> RawSelection {
    match focused_snapshot() {
        Ok(snapshot) => RawSelection {
            accessibility_trusted: true,
            secure_input: crate::secure_input::is_enabled_now(),
            readable: true,
            role: snapshot.role,
            subrole: snapshot.subrole,
            selected_text: snapshot.selected_text,
        },
        Err(untrusted) => RawSelection {
            accessibility_trusted: !untrusted,
            secure_input: crate::secure_input::is_enabled_now(),
            readable: false,
            ..RawSelection::default()
        },
    }
}

pub type CaptureResult = Result<(TargetSnapshot, Option<(f64, f64, f64, f64)>), String>;

pub fn capture_target() -> CaptureResult {
    let focused = focused_elements()?;
    let pid = element_pid(focused.application).unwrap_or(0);
    let bundle = format!("pid:{pid}");
    let role = copy_string(focused.element, "AXRole").unwrap_or_default();
    let subrole = copy_string(focused.element, "AXSubrole").unwrap_or_default();
    if super::selection::is_sensitive(&RawSelection {
        accessibility_trusted: true,
        secure_input: crate::secure_input::is_enabled_now(),
        readable: true,
        role: Some(role.clone()),
        subrole: Some(subrole.clone()),
        selected_text: None,
    }) {
        return Err("sensitive".into());
    }

    let selected = copy_string(focused.element, "AXSelectedText").unwrap_or_default();
    let ax_range = copy_range(focused.element, "AXSelectedTextRange")
        .ok_or_else(|| "no selected range".to_string())?;
    if ax_range.length <= 0 {
        return Err("empty range".into());
    }
    let document = copy_string(focused.element, "AXValue").unwrap_or_else(|| selected.clone());
    let hint =
        super::offset::slice_utf16(&document, ax_range.location as i64, ax_range.length as i64)
            .ok()
            .and_then(|_| {
                super::offset::ax_range_to_utf8(
                    &document,
                    ax_range.location as i64,
                    ax_range.length as i64,
                )
                .ok()
            });
    let (start, end) = super::offset::locate_selection(&document, &selected, hint)
        .map_err(|err| format!("unsafe selection range: {err:?}"))?;
    let range = super::writeback::TextRange::new(start, end)
        .ok_or_else(|| "invalid selected range".to_string())?;
    let start = range.start;
    let end = range.end;
    super::offset::utf8_to_utf16(&document, start)
        .map_err(|err| format!("utf16 start: {err:?}"))?;
    super::offset::utf8_to_utf16(&document, end).map_err(|err| format!("utf16 end: {err:?}"))?;
    let _ = super::offset::utf16_len(&document);
    if document.contains('\r') {
        let _ = super::offset::map_normalized_index_to_original(&document, 0);
    }
    let enabled = copy_bool(focused.element, "AXEnabled");
    let editability =
        super::editability::classify_editability(&super::editability::EditabilityInput {
            enabled,
            role: Some(role.clone()),
            subrole: Some(subrole.clone()),
            value_settable: attribute_settable(focused.element, "AXValue"),
            selected_text_settable: attribute_settable(focused.element, "AXSelectedText"),
        });
    let writable = editability.allows_adopt();
    let control_id = format!(
        "{pid}:{role}:{subrole}:{start}:{end}:{}",
        copy_string(focused.element, "AXTitle").unwrap_or_default()
    );
    let bounds = copy_bounds_for_range(focused.element, ax_range);
    Ok((
        TargetSnapshot {
            app_id: bundle,
            control_id,
            document,
            range: TextRange { start, end },
            selected_text: selected,
            writable,
        },
        bounds,
    ))
}

pub fn read_document() -> Result<String, String> {
    let focused = focused_elements()?;
    copy_string(focused.element, "AXValue").ok_or_else(|| "unreadable value".into())
}

struct Focused {
    application: AXUIElementRef,
    element: AXUIElementRef,
}

struct SnapshotBits {
    role: Option<String>,
    subrole: Option<String>,
    selected_text: Option<String>,
}

fn focused_snapshot() -> Result<SnapshotBits, bool> {
    if !is_trusted() {
        return Err(true);
    }
    let focused = focused_elements().map_err(|_| false)?;
    Ok(SnapshotBits {
        role: copy_string(focused.element, "AXRole"),
        subrole: copy_string(focused.element, "AXSubrole"),
        selected_text: copy_string(focused.element, "AXSelectedText"),
    })
}

fn focused_elements() -> Result<Focused, String> {
    if !is_trusted() {
        return Err("accessibility not trusted".into());
    }
    unsafe {
        let system = AXUIElementCreateSystemWide();
        if system.is_null() {
            return Err("no system element".into());
        }
        let application = copy_element(system, "AXFocusedApplication")
            .ok_or_else(|| "no focused application".to_string())?;
        let element = copy_element(application, "AXFocusedUIElement")
            .ok_or_else(|| "no focused element".to_string())?;
        Ok(Focused {
            application,
            element,
        })
    }
}

unsafe fn copy_element(element: AXUIElementRef, attribute: &str) -> Option<AXUIElementRef> {
    let mut value: CFTypeRef = ptr::null();
    let attr = CFString::new(attribute);
    let err = AXUIElementCopyAttributeValue(element, attr.as_concrete_TypeRef(), &mut value);
    if err != AX_ERROR_SUCCESS || value.is_null() {
        return None;
    }
    Some(value as AXUIElementRef)
}

fn copy_string(element: AXUIElementRef, attribute: &str) -> Option<String> {
    unsafe {
        let mut value: CFTypeRef = ptr::null();
        let attr = CFString::new(attribute);
        let err = AXUIElementCopyAttributeValue(element, attr.as_concrete_TypeRef(), &mut value);
        if err != AX_ERROR_SUCCESS || value.is_null() {
            return None;
        }
        let cf = CFType::wrap_under_create_rule(value);
        cf.downcast::<CFString>().map(|s| s.to_string())
    }
}

fn attribute_settable(element: AXUIElementRef, attribute: &str) -> Option<bool> {
    unsafe {
        let attr = CFString::new(attribute);
        let mut settable: u8 = 0;
        let err =
            AXUIElementIsAttributeSettable(element, attr.as_concrete_TypeRef(), &mut settable);
        (err == AX_ERROR_SUCCESS).then_some(settable != 0)
    }
}

fn copy_bool(element: AXUIElementRef, attribute: &str) -> Option<bool> {
    unsafe {
        let mut value: CFTypeRef = ptr::null();
        let attr = CFString::new(attribute);
        let err = AXUIElementCopyAttributeValue(element, attr.as_concrete_TypeRef(), &mut value);
        if err != AX_ERROR_SUCCESS || value.is_null() {
            return None;
        }
        let cf = CFType::wrap_under_create_rule(value);
        cf.downcast::<core_foundation::boolean::CFBoolean>()
            .map(|b| b.into())
    }
}

fn copy_range(element: AXUIElementRef, attribute: &str) -> Option<CFRange> {
    unsafe {
        let mut value: CFTypeRef = ptr::null();
        let attr = CFString::new(attribute);
        let err = AXUIElementCopyAttributeValue(element, attr.as_concrete_TypeRef(), &mut value);
        if err != AX_ERROR_SUCCESS || value.is_null() {
            return None;
        }
        let mut range = CFRange::default();
        let ok = AXValueGetValue(
            value,
            K_AX_VALUE_CF_RANGE,
            &mut range as *mut _ as *mut c_void,
        );
        let _ = CFType::wrap_under_create_rule(value);
        (ok != 0).then_some(range)
    }
}

fn copy_bounds_for_range(element: AXUIElementRef, range: CFRange) -> Option<(f64, f64, f64, f64)> {
    let _ = (element, range);
    None
}

fn element_pid(element: AXUIElementRef) -> Option<i32> {
    unsafe {
        let mut pid = 0;
        (AXUIElementGetPid(element, &mut pid) == AX_ERROR_SUCCESS).then_some(pid)
    }
}
