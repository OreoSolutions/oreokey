//! One retained AX element per edit. A known mismatch is not permission
//! to delete text via synthetic keys. Never replay an uncertain write.
use super::profiles::ResolvedProfile;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use core_foundation::base::{CFRange, CFType, CFTypeRef, TCFType};
use core_foundation::string::{CFString, CFStringRef};

type AXUIElementRef = *const c_void;
type AXError = i32;

const K_AX_VALUE_TYPE_CFRANGE: u32 = 4;
const AX_SUCCESS: AXError = 0;
/// kAXErrorCannotComplete: the call timed out (app busy/hung). The message
/// is still queued in the target app and may be applied later.
const AX_ERROR_CANNOT_COMPLETE: AXError = -25204;

extern "C" {
    fn AXUIElementCreateSystemWide() -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> AXError;
    fn AXUIElementCopyParameterizedAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        parameter: CFTypeRef,
        value: *mut CFTypeRef,
    ) -> AXError;
    fn AXUIElementSetAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: CFTypeRef,
    ) -> AXError;
    fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, timeout: f32) -> AXError;
    fn AXValueCreate(value_type: u32, value_ptr: *const c_void) -> CFTypeRef;
    fn AXValueGetValue(value: CFTypeRef, value_type: u32, out: *mut c_void) -> u8;
    fn AXUIElementGetPid(element: AXUIElementRef, pid: *mut i32) -> AXError;
    pub fn AXIsProcessTrusted() -> u8;
    // libproc (libSystem)
    fn proc_name(pid: i32, buffer: *mut c_void, buffersize: u32) -> i32;
}

// One budget for the entire sequence of preflight reads. After selecting
// text we must finish or collapse the selection, even if reads ran late.
pub const AX_BUDGET: Duration = Duration::from_millis(200);
const WRITE_BUDGET: Duration = Duration::from_millis(300);
const CLEANUP_BUDGET: Duration = Duration::from_millis(50);

pub fn is_trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxFail {
    Unsupported,
    Timeout,
    Mismatch,
    Selection,
    Unknown,
}

fn check(err: AXError) -> Result<(), AxFail> {
    match err {
        AX_SUCCESS => Ok(()),
        AX_ERROR_CANNOT_COMPLETE => Err(AxFail::Timeout),
        _ => Err(AxFail::Unsupported),
    }
}

fn set_budget(element: &CFType, deadline: Instant) -> Result<(), AxFail> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining < Duration::from_micros(100) {
        return Err(AxFail::Timeout);
    }
    check(unsafe {
        AXUIElementSetMessagingTimeout(element.as_CFTypeRef(), remaining.as_secs_f32())
    })
}

fn attribute(element: &CFType, name: &'static str, deadline: Instant) -> Result<CFType, AxFail> {
    set_budget(element, deadline)?;
    let mut out = std::ptr::null();
    unsafe {
        check(AXUIElementCopyAttributeValue(
            element.as_CFTypeRef(),
            CFString::from_static_string(name).as_concrete_TypeRef(),
            &mut out,
        ))?;
        if out.is_null() {
            return Err(AxFail::Unsupported);
        }
        Ok(CFType::wrap_under_create_rule(out))
    }
}

fn range_value(range: CFRange) -> Result<CFType, AxFail> {
    unsafe {
        let raw = AXValueCreate(K_AX_VALUE_TYPE_CFRANGE, (&range as *const CFRange).cast());
        if raw.is_null() {
            return Err(AxFail::Unsupported);
        }
        Ok(CFType::wrap_under_create_rule(raw))
    }
}

fn focused(deadline: Instant) -> Result<CFType, AxFail> {
    let system = unsafe {
        let raw = AXUIElementCreateSystemWide();
        if raw.is_null() {
            return Err(AxFail::Unsupported);
        }
        CFType::wrap_under_create_rule(raw)
    };
    attribute(&system, "AXFocusedUIElement", deadline)
}

pub struct Focus {
    element: CFType,
    pub proc_name: Option<String>,
    pub caret: Result<CFRange, AxFail>,
}

impl Focus {
    pub fn read(deadline: Instant) -> Result<Self, AxFail> {
        let element = focused(deadline)?;
        let mut pid = 0;
        check(unsafe { AXUIElementGetPid(element.as_CFTypeRef(), &mut pid) })?;
        // AX reads against our own SwiftUI process on the tap thread can
        // re-enter TSM off the main queue. Inject instead.
        if pid <= 0 || pid == unsafe { libc::getpid() } {
            return Err(AxFail::Unsupported);
        }
        let mut buf = [0; 128];
        let n = unsafe { proc_name(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
        let name = buf
            .get(..n as usize)
            .and_then(|v| std::str::from_utf8(v).ok())
            .map(String::from);
        let mut focus = Self {
            element,
            proc_name: name,
            caret: Err(AxFail::Unsupported),
        };
        focus.caret = focus.selection(deadline);
        Ok(focus)
    }

    pub fn still_focused(&self, deadline: Instant) -> Result<bool, AxFail> {
        Ok(focused(deadline)? == self.element)
    }

    // Retry only a stale/too-short caret. Fast profiles need the prior
    // passthrough key to reach the field before trusting this reading.
    pub fn retry_short_caret(&self, old: &str, deadline: Instant) -> bool {
        self.still_focused(deadline) == Ok(true)
            && self.selection(deadline).is_ok_and(|r| {
                r.length == 0
                    && r.location >= old.encode_utf16().count() as isize
                    && verify_tail(self, r, old, deadline).is_ok()
            })
    }

    // A browser bundle alone does not identify an omnibox. Check the field
    // type as well as the actual prefix before touching selected text.
    pub fn autocomplete(
        &self,
        profile: &ResolvedProfile,
        old: &str,
        deadline: Instant,
    ) -> Result<bool, AxFail> {
        let caret = self.caret?;
        if caret.length <= 0 {
            return Ok(false);
        }
        let known = completion_field(profile, |key| {
            match attribute(&self.element, key, deadline) {
                Ok(value) => Ok(value.downcast::<CFString>().map(|s| s.to_string())),
                Err(AxFail::Unsupported) => Ok(None),
                Err(e) => Err(e),
            }
        })?;
        if !known || old.is_empty() {
            return Ok(false);
        }
        // Only a trailing suggestion may be cleared. Some address bars
        // expose AXValue but not AXStringForRange.
        let value = attribute(&self.element, "AXValue", deadline)?
            .downcast::<CFString>()
            .ok_or(AxFail::Unsupported)?
            .to_string();
        if !matches_completion(&value, caret, old) {
            return Ok(false);
        }
        Ok(self.still_focused(deadline)? && self.selection(deadline)? == caret)
    }
}

fn completion_field(
    profile: &ResolvedProfile,
    mut read: impl FnMut(&'static str) -> Result<Option<String>, AxFail>,
) -> Result<bool, AxFail> {
    if !profile.browser_fix {
        return Ok(false);
    }
    // Dia exposes its native command bar as AXTextArea, just like a
    // regular editor. Never broaden the allowed roles to all text areas.
    if let Some(id) = profile.autocomplete_id.as_deref() {
        return Ok(read("AXIdentifier")?.as_deref() == Some(id));
    }
    for key in ["AXSubrole", "AXRole", "AXIdentifier"] {
        if matches!(
            read(key)?.as_deref(),
            Some(
                "AXSearchField"
                    | "AXComboBox"
                    | "AXURLField"
                    | "address and search bar"
                    | "WEB_BROWSER_ADDRESS_AND_SEARCH_FIELD"
            )
        ) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn matches_completion(value: &str, caret: CFRange, old: &str) -> bool {
    if caret.length <= 0 || caret.location < 0 || old.is_empty() {
        return false;
    }
    let mut units = value.encode_utf16();
    let n = old.encode_utf16().count();
    if (caret.location as usize) < n {
        return false;
    }
    units
        .by_ref()
        .skip(caret.location as usize - n)
        .take(n)
        .eq(old.encode_utf16())
        && units.count() == caret.length as usize
}

trait Field {
    fn selection(&self, deadline: Instant) -> Result<CFRange, AxFail>;
    fn string(&self, range: CFRange, deadline: Instant) -> Result<String, AxFail>;
    fn select(&self, range: CFRange, deadline: Instant) -> Result<(), AxFail>;
    fn write(&self, text: &str, deadline: Instant) -> Result<(), AxFail>;
}

impl Field for Focus {
    fn selection(&self, deadline: Instant) -> Result<CFRange, AxFail> {
        let value = attribute(&self.element, "AXSelectedTextRange", deadline)?;
        let mut range = CFRange::init(0, 0);
        if unsafe {
            AXValueGetValue(
                value.as_CFTypeRef(),
                K_AX_VALUE_TYPE_CFRANGE,
                (&mut range as *mut CFRange).cast(),
            )
        } == 0
        {
            return Err(AxFail::Unsupported);
        }
        if range.location < 0 || range.length < 0 {
            return Err(AxFail::Mismatch);
        }
        Ok(range)
    }

    fn string(&self, range: CFRange, deadline: Instant) -> Result<String, AxFail> {
        let range = range_value(range)?;
        set_budget(&self.element, deadline)?;
        let mut raw = std::ptr::null();
        unsafe {
            check(AXUIElementCopyParameterizedAttributeValue(
                self.element.as_CFTypeRef(),
                CFString::from_static_string("AXStringForRange").as_concrete_TypeRef(),
                range.as_CFTypeRef(),
                &mut raw,
            ))?;
            if raw.is_null() {
                return Err(AxFail::Unsupported);
            }
            CFType::wrap_under_create_rule(raw)
                .downcast::<CFString>()
                .map(|s| s.to_string())
                .ok_or(AxFail::Unsupported)
        }
    }

    fn select(&self, range: CFRange, deadline: Instant) -> Result<(), AxFail> {
        let value = range_value(range)?;
        set_budget(&self.element, deadline)?;
        check(unsafe {
            AXUIElementSetAttributeValue(
                self.element.as_CFTypeRef(),
                CFString::from_static_string("AXSelectedTextRange").as_concrete_TypeRef(),
                value.as_CFTypeRef(),
            )
        })
    }

    fn write(&self, text: &str, deadline: Instant) -> Result<(), AxFail> {
        let value = CFString::new(text);
        set_budget(&self.element, deadline)?;
        check(unsafe {
            AXUIElementSetAttributeValue(
                self.element.as_CFTypeRef(),
                CFString::from_static_string("AXSelectedText").as_concrete_TypeRef(),
                value.as_CFTypeRef(),
            )
        })
    }
}

fn verify_tail(
    field: &impl Field,
    caret: CFRange,
    old: &str,
    deadline: Instant,
) -> Result<CFRange, AxFail> {
    if caret.length != 0 {
        return Err(AxFail::Selection);
    }
    let len = old.encode_utf16().count() as isize;
    if caret.location < len {
        return Err(AxFail::Mismatch);
    }
    let range = CFRange::init(caret.location - len, len);
    if len > 0 && field.string(range, deadline)? != old {
        return Err(AxFail::Mismatch);
    }
    Ok(range)
}

pub fn replace_tail(
    focus: &Focus,
    old: &str,
    text: &str,
    deadline: Instant,
    current: &impl Fn() -> bool,
) -> Result<(), AxFail> {
    let mut caret = focus.caret?;
    let target = match verify_tail(focus, caret, old, deadline) {
        // A passthrough key can still be on its way. Retry once on the
        // same element. A failed retry must not enable blind injection.
        Err(AxFail::Mismatch) => {
            let mut retry = || {
                if !focus.still_focused(deadline)? {
                    return Err(AxFail::Mismatch);
                }
                caret = focus.selection(deadline)?;
                verify_tail(focus, caret, old, deadline)
            };
            retry().map_err(|_| AxFail::Mismatch)?
        }
        result => result?,
    };
    // A slow prefix read can outlive focus changes inside one app.
    if deadline.saturating_duration_since(Instant::now())
        < AX_BUDGET.saturating_sub(Duration::from_millis(45))
        && (focus.still_focused(deadline) != Ok(true) || focus.selection(deadline) != Ok(caret))
    {
        return Err(AxFail::Mismatch);
    }
    if !current() {
        return Err(AxFail::Mismatch);
    }
    if Instant::now() >= deadline {
        return Err(AxFail::Timeout);
    }
    edit(focus, caret, target, text, current)
}

fn edit(
    field: &impl Field,
    caret: CFRange,
    target: CFRange,
    text: &str,
    current: &impl Fn() -> bool,
) -> Result<(), AxFail> {
    let deadline = Instant::now() + WRITE_BUDGET;
    let abandon = |location, uncertain: bool| {
        let cleanup = Instant::now() + CLEANUP_BUDGET;
        let restore = CFRange::init(location, 0);
        if field.select(restore, cleanup).is_ok()
            && !uncertain
            && field.selection(cleanup) == Ok(restore)
        {
            AxFail::Unsupported
        } else {
            AxFail::Unknown
        }
    };
    match field.select(target, deadline) {
        Ok(()) => (),
        Err(AxFail::Timeout) => return Err(abandon(caret.location, true)),
        Err(e) => return Err(e),
    }
    match field.selection(deadline) {
        Ok(range) if range == target && current() => (),
        Ok(range) if range == caret && current() => return Err(AxFail::Unsupported),
        Err(e) => return Err(abandon(caret.location, e == AxFail::Timeout)),
        _ => return Err(abandon(caret.location, true)),
    }
    let written = CFRange::init(target.location, text.encode_utf16().count() as isize);
    match field.write(text, deadline) {
        Err(AxFail::Timeout) => {
            return Err(abandon(
                written.location.saturating_add(written.length),
                true,
            ))
        }
        Err(_) => return Err(abandon(caret.location, false)),
        Ok(()) => (),
    }
    // Some apps acknowledge a write without updating the text. A stale
    // read after a successful write never authorizes a second edit.
    match field.string(written, deadline) {
        Ok(actual) if actual == text => Ok(()),
        Err(AxFail::Unsupported) => Ok(()),
        Err(AxFail::Timeout) => Err(AxFail::Unknown),
        _ => Err(abandon(caret.location, true)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    struct Mock {
        position: Cell<CFRange>,
        text: Cell<&'static str>,
        error: Option<AxFail>,
        writes: Cell<usize>,
    }
    impl Field for Mock {
        fn selection(&self, _: Instant) -> Result<CFRange, AxFail> {
            Ok(self.position.get())
        }
        fn string(&self, _: CFRange, _: Instant) -> Result<String, AxFail> {
            Ok(self.text.get().into())
        }
        fn select(&self, r: CFRange, _: Instant) -> Result<(), AxFail> {
            self.position.set(r);
            Ok(())
        }
        fn write(&self, _: &str, _: Instant) -> Result<(), AxFail> {
            self.writes.set(self.writes.get() + 1);
            if let Some(e) = self.error {
                return Err(e);
            }
            self.text.set("á");
            Ok(())
        }
    }
    fn field(error: Option<AxFail>) -> Mock {
        Mock {
            position: Cell::new(CFRange::init(1, 0)),
            text: Cell::new("a"),
            error,
            writes: Cell::new(0),
        }
    }

    #[test]
    fn dia_first_word_with_inline_completion() {
        use crate::platform::profiles::Profiles;
        let profiles = Profiles::load_default();
        let accepts = |bundle: &str, id: &str| {
            let profile = profiles.resolve(bundle, &Default::default(), None);
            completion_field(&profile, |key| {
                Ok(match key {
                    "AXIdentifier" => Some(id.into()),
                    "AXRole" => Some("AXTextArea".into()),
                    _ => None,
                })
            })
            .unwrap()
        };
        // Dia 1.62, "qua" followed by a selected 31-unit suggestion.
        let text = format!("qua{}", "x".repeat(31));
        assert!(accepts("company.thebrowser.dia", "commandBarTextField"));
        assert!(matches_completion(&text, CFRange::init(3, 31), "a"));
        assert!(!matches_completion(&text, CFRange::init(3, 30), "a"));
        assert!(!matches_completion(&text, CFRange::init(3, 31), "o"));
        assert!(!accepts("company.thebrowser.dia", "pageEditor"));
        assert!(!accepts("com.google.Chrome", "commandBarTextField"));
        assert!(!accepts("other.app", "commandBarTextField"));
    }

    #[test]
    fn only_a_matching_trailing_suggestion_can_be_cleared() {
        assert!(matches_completion("😃 aBC", CFRange::init(4, 2), "a"));
        assert!(!matches_completion("😃 aBC", CFRange::init(4, 1), "a"));
        assert!(!matches_completion("😃 aBC", CFRange::init(4, 2), "o"));
        assert!(!matches_completion("😃 aBC", CFRange::init(0, 6), "a"));
    }

    #[test]
    fn never_select_a_mismatched_tail() {
        let f = field(None);
        for (r, old, why) in [
            (CFRange::init(1, 10), "a", AxFail::Selection),
            (CFRange::init(0, 0), "a", AxFail::Mismatch),
            (CFRange::init(1, 0), "o", AxFail::Mismatch),
        ] {
            assert_eq!(verify_tail(&f, r, old, Instant::now()), Err(why));
        }
        assert_eq!(f.writes.get(), 0);
    }

    #[test]
    fn verify_writes_and_restore_on_failure() {
        for (error, result) in [
            (None, Ok(())),
            (Some(AxFail::Timeout), Err(AxFail::Unknown)),
            (Some(AxFail::Unsupported), Err(AxFail::Unsupported)),
        ] {
            let f = field(error);
            let caret = f.position.get();
            let target = verify_tail(&f, caret, "a", Instant::now()).unwrap();
            assert_eq!(edit(&f, caret, target, "á", &|| true), result);
            assert_eq!(f.writes.get(), 1);
            if error.is_some() {
                assert_eq!(f.position.get(), caret);
            }
        }
    }

    #[test]
    fn context_changed_after_selection() {
        let f = field(None);
        let caret = f.position.get();
        assert_eq!(
            edit(&f, caret, CFRange::init(0, 1), "á", &|| false),
            Err(AxFail::Unknown)
        );
        assert_eq!(f.writes.get(), 0);
        assert_eq!(f.position.get(), caret);
    }
}
