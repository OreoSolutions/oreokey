//! CGEventTap: chặn phím toàn hệ thống, đưa qua engine, thực hiện sửa
//! chữ. Chạy trên thread riêng có CFRunLoop; tự phục hồi khi macOS tắt
//! tap vì timeout.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Instant;

use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop};
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventTapProxy, CGEventType, EventField,
};

use crate::config::Hotkey;
use crate::engine::{Action, KeyInput};

use super::{inject, with_runtime};

extern "C" {
    fn CGEventGetTimestamp(event: *const c_void) -> u64;
    fn CGEventTapEnable(tap: *mut c_void, enable: bool);
    fn CFRunLoopStop(rl: *mut c_void);
    fn CGEventKeyboardGetUnicodeString(
        event: *mut c_void,
        max_len: libc::c_ulong,
        actual_len: *mut libc::c_ulong,
        buf: *mut u16,
    );
    fn IsSecureEventInputEnabled() -> u8;
}

static TAP_PORT: AtomicUsize = AtomicUsize::new(0);
static RUN_LOOP: AtomicUsize = AtomicUsize::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);
static TAP_THREAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

/// Khởi động event tap trên thread riêng. Trả về false nếu không tạo
/// được tap (thường do chưa cấp quyền Accessibility).
pub fn start() -> bool {
    if RUNNING.load(Ordering::SeqCst) {
        return true;
    }
    // Serialize the full create/ready handshake. This prevents two callers
    // from both observing a stopped tap and creating independent run loops.
    let mut thread = TAP_THREAD.lock().unwrap_or_else(|e| e.into_inner());
    if RUNNING.load(Ordering::SeqCst) {
        return true;
    }
    if let Some(previous) = thread.take() {
        let _ = previous.join();
    }
    let (tx, rx) = mpsc::channel::<bool>();
    let Ok(handle) = std::thread::Builder::new()
        .name("oreokey-tap".into())
        .spawn(move || {
            let tap = CGEventTap::new(
                CGEventTapLocation::HID,
                CGEventTapPlacement::HeadInsertEventTap,
                CGEventTapOptions::Default,
                vec![
                    CGEventType::KeyDown,
                    CGEventType::LeftMouseDown,
                    CGEventType::RightMouseDown,
                    CGEventType::OtherMouseDown,
                ],
                callback,
            );
            let tap = match tap {
                Ok(t) => t,
                Err(()) => {
                    let _ = tx.send(false);
                    return;
                }
            };
            let source = match tap.mach_port().create_runloop_source(0) {
                Ok(s) => s,
                Err(()) => {
                    let _ = tx.send(false);
                    return;
                }
            };
            use core_foundation::base::TCFType;
            TAP_PORT.store(
                tap.mach_port().as_concrete_TypeRef() as usize,
                Ordering::SeqCst,
            );
            let rl = CFRunLoop::get_current();
            RUN_LOOP.store(rl.as_concrete_TypeRef() as usize, Ordering::SeqCst);
            unsafe { rl.add_source(&source, kCFRunLoopCommonModes) };
            tap.enable();
            RUNNING.store(true, Ordering::SeqCst);
            let _ = tx.send(true);
            CFRunLoop::run_current();
            // Run loop dừng (ok_stop) → dọn dẹp.
            RUNNING.store(false, Ordering::SeqCst);
            TAP_PORT.store(0, Ordering::SeqCst);
            RUN_LOOP.store(0, Ordering::SeqCst);
            drop(tap);
        })
    else {
        return false;
    };
    *thread = Some(handle);
    rx.recv().unwrap_or(false)
}

pub fn stop() {
    let rl = RUN_LOOP.load(Ordering::SeqCst);
    if rl != 0 {
        unsafe { CFRunLoopStop(rl as *mut c_void) };
    }
    // Wait for cleanup before returning so an immediate start creates a new
    // tap instead of reporting success for a run loop that is stopping.
    let handle = TAP_THREAD.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(handle) = handle {
        let _ = handle.join();
    }
}

pub fn is_running() -> bool {
    RUNNING.load(Ordering::SeqCst)
}

fn callback(proxy: CGEventTapProxy, etype: CGEventType, event: &CGEvent) -> CallbackKeep {
    match etype {
        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput => {
            // macOS tắt tap khi callback chậm → bật lại ngay. Event đang
            // xử lý dở bị hệ thống giao lại (phím nhân đôi kiểu "masster")
            // — bộ lọc `ghost` bên dưới nhận diện và nuốt bản sao đó.
            super::dlog(&format!("TAP DISABLED ({etype:?}) — re-enabling"));
            let port = TAP_PORT.load(Ordering::SeqCst);
            if port != 0 {
                unsafe { CGEventTapEnable(port as *mut c_void, true) };
            }
            // Keys were lost while the tap was off; the buffer no longer
            // matches what is on screen.
            with_runtime(|rt| rt.reset_context());
            CallbackKeep::Keep
        }
        CGEventType::LeftMouseDown | CGEventType::RightMouseDown | CGEventType::OtherMouseDown => {
            // Click chuột: con trỏ có thể đã dời — bỏ theo dõi từ hiện tại.
            with_runtime(|rt| rt.reset_context());
            CallbackKeep::Keep
        }
        CGEventType::KeyDown => handle_key(proxy, event),
        _ => CallbackKeep::Keep,
    }
}

// Alias để thân callback đọc gọn hơn.
use core_graphics::event::CallbackResult as CallbackKeep;

fn handle_key(proxy: CGEventTapProxy, event: &CGEvent) -> CallbackKeep {
    // Secure Input can cover password fields. Do this before extracting or
    // logging any event data; debug logs must never become a keylogger.
    if unsafe { IsSecureEventInputEnabled() } != 0 {
        with_runtime(|rt| rt.reset_context());
        return CallbackKeep::Keep;
    }

    let user_data = event.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA);
    let keycode = event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE) as u16;
    let autorepeat = event.get_integer_value_field(EventField::KEYBOARD_EVENT_AUTOREPEAT) != 0;
    let ev_ts = {
        use foreign_types::ForeignType;
        unsafe { CGEventGetTimestamp(event.as_ptr() as *const c_void) }
    };
    // Bỏ qua event do chính mình bơm ra.
    if user_data == inject::MAGIC {
        return CallbackKeep::Keep;
    }

    let flags = event.get_flags();

    let identity = key_identity(keycode, flags);
    let mut pending = None;
    let action = with_runtime(|rt| {
        // Phím bóng ma: bản sao keydown WindowServer giao lại sau một
        // Replace chậm (cùng keycode, chênh timestamp phần cứng vài chục
        // ms). Nuốt trước mọi xử lý khác. Chỉ khớp phím đã thực sự bị nuốt
        // gần đây nên không đụng phím gõ lặp có chủ đích (≥130ms).
        if !autorepeat && rt.ghost.is_ghost(identity, ev_ts) {
            super::dlog("  ghost re-delivery suppressed");
            return CallbackKeep::Drop;
        }
        // Hotkey bật/tắt tiếng Việt.
        if matches_hotkey(&rt.settings.hotkey, keycode, flags) {
            // Holding the hotkey must not toggle (and write to disk) per repeat.
            if !autorepeat {
                if rt.toggle() {
                    super::persistence::schedule();
                }
                // A re-delivered hotkey must not toggle back.
                rt.ghost.record_drop(identity, ev_ts);
            }
            return CallbackKeep::Drop;
        }
        if !rt.effective_enabled() {
            return CallbackKeep::Keep;
        }
        // Phím tắt hệ thống (⌘/⌃/⌥/fn): không xử lý, bỏ theo dõi từ.
        if flags.intersects(
            CGEventFlags::CGEventFlagCommand
                | CGEventFlags::CGEventFlagControl
                | CGEventFlags::CGEventFlagAlternate
                | CGEventFlags::CGEventFlagSecondaryFn,
        ) {
            rt.reset_context();
            return CallbackKeep::Keep;
        }

        let input = match keycode {
            51 => {
                // Backspace: autorepeat vẫn phải đồng bộ buffer từng lần.
                KeyInput::Backspace
            }
            // Enter: ngắt từ không bung gõ tắt, nhưng đánh dấu đầu câu.
            36 | 76 => KeyInput::Newline,
            // Esc: có thể hoàn từ về phím gốc (tùy chọn).
            53 => KeyInput::Escape,
            48 | 115 | 116 | 117 | 119 | 121 | 123 | 124 | 125 | 126 => {
                // Tab, Home/End/PgUp/PgDn, Forward-Delete, mũi tên.
                // Chỉ kết thúc từ (WordBreak(None) không mang ký tự phân
                // cách) nên KHÔNG kích hoạt gõ tắt / bộ lọc từ.
                KeyInput::WordBreak(None)
            }
            _ => {
                if autorepeat {
                    // Giữ phím lặp ký tự: không phải gõ tiếng Việt.
                    rt.engine.reset();
                    return CallbackKeep::Keep;
                }
                match event_char(event) {
                    EventText::One(c) if c.is_ascii_alphanumeric() => KeyInput::Char(c),
                    EventText::One(c) if !c.is_control() => KeyInput::WordBreak(Some(c)),
                    // Text expanders / IMEs deliver several characters in
                    // one event; feeding just the first would desync.
                    EventText::Many => {
                        rt.engine.reset();
                        return CallbackKeep::Keep;
                    }
                    _ => KeyInput::WordBreak(None),
                }
            }
        };

        if input == KeyInput::WordBreak(None) {
            rt.reset_context();
            return CallbackKeep::Keep;
        }
        match rt.engine.on_key(input) {
            Action::PassThrough => CallbackKeep::Keep,
            Action::Replace { old, text } => {
                let recent = |t: &Instant| t.elapsed() < inject::AX_RETRY;
                let availability = inject::Availability {
                    hung: rt.ax_hung.get(&rt.current_bundle).is_some_and(recent),
                    blocked: rt.ax_failed.get(&rt.current_bundle).is_some_and(recent),
                };
                let ax_only = rt.settings.per_app_mode.get(&rt.current_bundle)
                    == Some(&crate::config::FixMode::AxOnly);
                pending = Some((
                    ax_only,
                    rt.generation,
                    rt.current_bundle.clone(),
                    old,
                    text,
                    availability,
                ));
                CallbackKeep::Drop
            }
        }
    });
    let Some((ax_only, generation, bundle, old, text, availability)) = pending else {
        return action;
    };

    let started = Instant::now();
    let deadline = started + super::ax::AX_BUDGET;
    let mut failure = None;
    let focus = if (old.is_empty() && !ax_only) || availability.hung {
        None
    } else {
        match super::ax::Focus::read(deadline) {
            Ok(f) => {
                if matches!(f.caret, Err(super::ax::AxFail::Timeout)) {
                    failure = Some(super::ax::AxFail::Timeout);
                }
                Some(f)
            }
            Err(e) => {
                if e == super::ax::AxFail::Timeout {
                    failure = Some(e);
                }
                None
            }
        }
    };
    let read_us = started.elapsed().as_micros();
    let Some((profile, user_mode)) = with_runtime(|rt| {
        (generation == rt.generation).then(|| {
            (
                rt.profiles.resolve(
                    &bundle,
                    &rt.settings.per_app_mode,
                    focus.as_ref().and_then(|f| f.proc_name.as_deref()),
                ),
                rt.settings.per_app_mode.contains_key(&bundle),
            )
        })
    }) else {
        return CallbackKeep::Keep;
    };
    let edit = inject::Edit {
        old: &old,
        text: &text,
        profile: &profile,
        user_mode,
        availability,
    };
    let outcome = edit.apply(
        proxy,
        focus.as_ref(),
        deadline,
        || {
            with_runtime(|rt| rt.generation == generation)
                && unsafe { IsSecureEventInputEnabled() == 0 }
        },
        |err| failure = Some(err),
    );
    if super::debug_enabled() {
        super::dlog(&format!(
            "replace mode={:?} result={outcome:?} ax={failure:?} focus_us={read_us} total_us={}",
            profile.mode,
            started.elapsed().as_micros()
        ));
    }
    with_runtime(|rt| {
        if let Some(err) = failure {
            if matches!(err, super::ax::AxFail::Timeout | super::ax::AxFail::Unknown) {
                rt.ax_hung.insert(bundle.clone(), Instant::now());
            }
            rt.ax_failed.insert(bundle, Instant::now());
        }
        if generation == rt.generation {
            if outcome != inject::Outcome::Done {
                rt.engine.reset();
            }
            if outcome != inject::Outcome::Failed {
                rt.ghost.record_drop(identity, ev_ts);
            }
        }
    });
    if outcome == inject::Outcome::Failed {
        CallbackKeep::Keep
    } else {
        CallbackKeep::Drop
    }
}

fn key_identity(code: u16, flags: CGEventFlags) -> u64 {
    let modifiers = CGEventFlags::CGEventFlagControl
        | CGEventFlags::CGEventFlagShift
        | CGEventFlags::CGEventFlagAlternate
        | CGEventFlags::CGEventFlagCommand
        | CGEventFlags::CGEventFlagSecondaryFn
        | CGEventFlags::CGEventFlagAlphaShift;
    u64::from(code) | (flags & modifiers).bits()
}

#[test]
fn space_after_macro_is_distinct_from_hotkey() {
    let mut guard = super::ghost::GhostGuard::new(70);
    let space = key_identity(49, CGEventFlags::CGEventFlagNull);
    guard.record_drop(space, 100);
    assert!(guard.is_ghost(space, 115));
    assert!(!guard.is_ghost(
        key_identity(
            49,
            CGEventFlags::CGEventFlagControl | CGEventFlags::CGEventFlagShift
        ),
        115
    ));
    guard.clear();
    assert!(!guard.is_ghost(space, 115));
    guard.record_drop(space, 0);
    assert!(!guard.is_ghost(space, 0));
}

enum EventText {
    None,
    One(char),
    Many,
}

/// Ký tự unicode của event theo layout bàn phím hiện tại.
fn event_char(event: &CGEvent) -> EventText {
    use foreign_types::ForeignType;
    let mut buf = [0u16; 8];
    let mut len: libc::c_ulong = 0;
    unsafe {
        CGEventKeyboardGetUnicodeString(
            event.as_ptr() as *mut c_void,
            buf.len() as libc::c_ulong,
            &mut len,
            buf.as_mut_ptr(),
        );
    }
    // `len` is the full length even if it exceeds the buffer.
    let n = (len as usize).min(buf.len());
    let mut chars = char::decode_utf16(buf[..n].iter().copied());
    match (chars.next(), chars.next()) {
        (None, _) => EventText::None,
        (Some(Ok(c)), None) if len as usize <= buf.len() => EventText::One(c),
        (Some(_), None) => EventText::None, // lone surrogate
        _ => EventText::Many,
    }
}

fn matches_hotkey(hk: &Hotkey, keycode: u16, flags: CGEventFlags) -> bool {
    let Some(hk_code) = hk.keycode else {
        return false;
    };
    if keycode != hk_code {
        return false;
    }
    let want = |on: bool, flag: CGEventFlags| flags.contains(flag) == on;
    want(hk.ctrl, CGEventFlags::CGEventFlagControl)
        && want(hk.shift, CGEventFlags::CGEventFlagShift)
        && want(hk.alt, CGEventFlags::CGEventFlagAlternate)
        && want(hk.cmd, CGEventFlags::CGEventFlagCommand)
}
