//! Replacement stays on the tap thread. No runtime lock crosses AX,
//! CGEvent construction, event delivery, or a compatibility delay.
use super::{
    ax::{self, AxFail},
    profiles::ResolvedProfile,
};
use crate::config::FixMode;
use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapProxy, EventField};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use std::time::{Duration, Instant};

pub const MAGIC: i64 = 0x4F52_454F;
pub const AX_RETRY: Duration = Duration::from_secs(60);
const KEY_BACKSPACE: u16 = 51;
const KEY_SPACE: u16 = 49;
const KEY_LEFT_ARROW: u16 = 123;
const CHUNK_UTF16: usize = 8;
// Bound allocations before doing anything destructive. Oversized edits
// can still use AX. Otherwise leave the original keystroke untouched.
const MAX_PAIRS: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Failed,  // Nothing sent. Keep the physical key.
    Unknown, // Partial or late delivery. Drop the key and forget composition.
}

#[derive(Default)]
pub struct Availability {
    pub blocked: bool,
    pub hung: bool,
}

pub struct Edit<'a> {
    pub old: &'a str,
    pub text: &'a str,
    pub profile: &'a ResolvedProfile,
    pub user_mode: bool,
    pub availability: Availability,
}

impl Edit<'_> {
    pub fn apply(
        &self,
        proxy: CGEventTapProxy,
        focus: Option<&ax::Focus>,
        deadline: Instant,
        current: impl Fn() -> bool,
        mut cache: impl FnMut(AxFail),
    ) -> Outcome {
        let mode = self.profile.mode;
        if focus.is_some_and(|f| matches!(f.caret, Err(AxFail::Mismatch))) {
            return Outcome::Failed;
        }
        let selected = focus
            .and_then(|f| f.caret.ok())
            .is_some_and(|r| r.length > 0);
        let mut clear = Clear::None;
        if selected {
            // Explicitly selected text is not necessarily a suggestion.
            if mode == FixMode::AxOnly {
                return Outcome::Failed;
            }
            match focus
                .unwrap()
                .autocomplete(self.profile, self.old, deadline)
            {
                Ok(true) => clear = Clear::Backspace,
                Err(AxFail::Timeout) => {
                    cache(AxFail::Timeout);
                    return Outcome::Failed;
                }
                _ => return Outcome::Failed,
            }
        } else if !self.old.is_empty() || mode == FixMode::AxOnly {
            if self.profile.force_clear {
                clear = Clear::SpaceBackspace;
            }
            // Only try a single verified write for long, default slow-mode
            // expansions. Explicit user injection overrides always win.
            let bulk = mode == FixMode::InjectSlow
                && !self.user_mode
                && self.text.encode_utf16().nth(64).is_some();
            let try_ax = mode == FixMode::AxOnly
                || ((mode == FixMode::Auto || bulk) && !self.availability.blocked);
            if try_ax && !self.availability.hung {
                let result = focus
                    .ok_or(AxFail::Unsupported)
                    .and_then(|f| ax::replace_tail(f, self.old, self.text, deadline, &current));
                match result {
                    Ok(()) => return Outcome::Done,
                    Err(AxFail::Selection | AxFail::Mismatch) => return Outcome::Failed,
                    Err(AxFail::Unknown) => {
                        cache(AxFail::Unknown);
                        return Outcome::Unknown;
                    }
                    Err(e) => cache(e),
                }
            }
            if mode == FixMode::AxOnly {
                return Outcome::Failed;
            }
        }

        if let Some(f) = focus {
            if f.caret
                .is_ok_and(|r| r.location < self.old.encode_utf16().count() as isize)
                && !f.retry_short_caret(self.old, deadline)
            {
                return Outcome::Failed;
            }
            if deadline.saturating_duration_since(Instant::now())
                < ax::AX_BUDGET.saturating_sub(Duration::from_millis(45))
                && f.still_focused(Instant::now() + Duration::from_millis(25)) != Ok(true)
            {
                return Outcome::Failed;
            }
        }
        let Some(plan) = plan(
            self.old.chars().count(),
            self.text,
            clear,
            self.profile.select_replace,
        ) else {
            return Outcome::Failed;
        };
        let Ok(source) = CGEventSource::new(CGEventSourceStateID::HIDSystemState) else {
            return Outcome::Failed;
        };
        let delay = if mode == FixMode::InjectSlow {
            Duration::from_millis(self.profile.delay_ms.max(1))
        } else {
            Duration::ZERO
        };
        let mut last_check = Instant::now();
        deliver(
            &plan,
            delay,
            |key, down| make_event(&source, key, down),
            |ev| ev.post_from_tap(proxy),
            std::thread::sleep,
            || {
                if !current() {
                    return false;
                }
                // Recheck the actual field during long macros, including
                // changes within one bundle that NSWorkspace cannot see.
                if last_check.elapsed() >= Duration::from_millis(45) {
                    last_check = Instant::now();
                    if let Some(f) = focus {
                        match f.still_focused(last_check + Duration::from_millis(25)) {
                            Ok(true) => (),
                            Err(AxFail::Timeout) => {
                                cache(AxFail::Timeout);
                                return false;
                            }
                            _ => return false,
                        }
                    }
                }
                true
            },
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clear {
    None,
    Backspace,
    SpaceBackspace,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Key<'a> {
    code: u16,
    text: &'a str,
    shift: bool,
}

fn plan(backspaces: usize, text: &str, clear: Clear, select: bool) -> Option<Vec<Key<'_>>> {
    let mut keys = Vec::new();
    let back = Key {
        code: KEY_BACKSPACE,
        text: "",
        shift: false,
    };
    if backspaces > MAX_PAIRS {
        return None;
    }
    if select && backspaces > 0 {
        keys.resize(
            backspaces,
            Key {
                code: KEY_LEFT_ARROW,
                text: "",
                shift: true,
            },
        );
    } else if backspaces > 0 {
        if clear == Clear::SpaceBackspace {
            keys.push(Key {
                code: KEY_SPACE,
                text: " ",
                shift: false,
            });
        }
        if clear != Clear::None {
            keys.push(back);
        }
        keys.resize(keys.len() + backspaces, back);
    }
    let (mut start, mut units) = (0, 0);
    for (index, c) in text.char_indices() {
        if units + c.len_utf16() > CHUNK_UTF16 {
            keys.push(Key {
                code: 0,
                text: &text[start..index],
                shift: false,
            });
            if keys.len() >= MAX_PAIRS {
                return None;
            }
            units = 0;
            start = index;
        }
        units += c.len_utf16();
    }
    if start < text.len() {
        keys.push(Key {
            code: 0,
            text: &text[start..],
            shift: false,
        });
    }
    (keys.len() <= MAX_PAIRS).then_some(keys)
}

fn make_event(source: &CGEventSource, key: Key<'_>, down: bool) -> Result<CGEvent, ()> {
    let ev = CGEvent::new_keyboard_event(source.clone(), key.code, down)?;
    if key.shift {
        ev.set_flags(CGEventFlags::CGEventFlagShift);
    }
    if down && !key.text.is_empty() {
        ev.set_string(key.text);
    }
    ev.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, MAGIC);
    Ok(ev)
}

fn deliver<E>(
    keys: &[Key<'_>],
    delay: Duration,
    mut create: impl FnMut(Key<'_>, bool) -> Result<E, ()>,
    mut post: impl FnMut(E),
    mut sleep: impl FnMut(Duration),
    mut current: impl FnMut() -> bool,
) -> Outcome {
    let mut pairs = Vec::with_capacity(keys.len());
    for &key in keys {
        let Ok(down) = create(key, true) else {
            return Outcome::Failed;
        };
        let Ok(up) = create(key, false) else {
            return Outcome::Failed;
        };
        pairs.push((down, up));
    }
    for (i, (down, up)) in pairs.into_iter().enumerate() {
        if i > 0 && !delay.is_zero() {
            sleep(delay);
        }
        if !current() {
            return if i == 0 {
                Outcome::Failed
            } else {
                Outcome::Unknown
            };
        }
        post(down);
        post(up);
    }
    Outcome::Done
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prepare_all_key_pairs_before_deleting() {
        let keys = plan(1, "1234567😃", Clear::None, false).unwrap();
        assert_eq!(keys.len(), 3);
        assert_eq!(keys[1].text, "1234567");
        assert_eq!(keys[2].text, "😃");
        for fail in 0..6 {
            let mut calls = 0;
            let r = deliver(
                &keys,
                Duration::ZERO,
                |_, _| {
                    calls += 1;
                    if calls == fail + 1 {
                        Err(())
                    } else {
                        Ok(())
                    }
                },
                |_| panic!("partial edit"),
                |_| panic!(),
                || true,
            );
            assert_eq!(r, Outcome::Failed);
        }
        assert!(plan(1, &"a".repeat(MAX_PAIRS * 8), Clear::None, false).is_none());
    }

    #[test]
    fn long_macro_keeps_delays_between_pairs_only() {
        let text = format!("{} ", "a".repeat(256));
        let keys = plan(2, &text, Clear::None, false).unwrap();
        assert_eq!(keys.len(), 35);
        let mut wait = Duration::ZERO;
        let outcome = deliver(
            &keys,
            Duration::from_millis(8),
            |_, _| Ok(()),
            |_| {},
            |delay| wait += delay,
            || true,
        );
        assert_eq!(wait, Duration::from_millis(272));
        assert_eq!(outcome, Outcome::Done);
    }

    #[test]
    fn compatibility_order_and_no_trailing_sleep() {
        for (clear, select, expected) in [
            (Clear::None, false, vec![51, 51, 0]),
            (Clear::Backspace, false, vec![51, 51, 51, 0]),
            (Clear::SpaceBackspace, false, vec![49, 51, 51, 51, 0]),
            (Clear::None, true, vec![123, 123, 0]),
        ] {
            let keys = plan(2, "ươ", clear, select).unwrap();
            let mut sent = Vec::new();
            let mut sleeps = 0;
            let r = deliver(
                &keys,
                Duration::from_millis(8),
                |k, d| Ok((k.code, k.shift, d)),
                |(code, shift, down)| {
                    if down {
                        sent.push(code);
                    }
                    assert_eq!(shift, code == 123);
                },
                |_| sleeps += 1,
                || true,
            );
            assert_eq!(sent, expected);
            assert_eq!(sleeps, expected.len() - 1);
            assert_eq!(r, Outcome::Done);
        }
    }

    #[test]
    fn context_change_stops_remaining_pairs() {
        for stop in 0..2 {
            let mut count = 0;
            let mut sent = 0;
            let keys = plan(1, "á", Clear::None, false).unwrap();
            let result = deliver(
                &keys,
                Duration::ZERO,
                |_, _| Ok(()),
                |_| sent += 1,
                |_| panic!(),
                || {
                    count += 1;
                    count <= stop
                },
            );
            assert_eq!(
                result,
                if stop == 0 {
                    Outcome::Failed
                } else {
                    Outcome::Unknown
                }
            );
            assert_eq!(sent, 2 * stop);
        }
    }
}
