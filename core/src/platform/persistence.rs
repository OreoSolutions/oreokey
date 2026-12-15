//! Single writer for menu/settings transactions and coalesced hotkey
//! changes. Never wait for a reply while holding the runtime lock.
use super::with_runtime;
use crate::config::{self, Settings};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Sender},
    OnceLock,
};

enum Request {
    Toggle,
    Apply(Box<Settings>, bool, Sender<bool>),
    Flush(Sender<()>),
}

static QUEUED: AtomicBool = AtomicBool::new(false);
static WRITER: OnceLock<Sender<Request>> = OnceLock::new();

fn writer() -> &'static Sender<Request> {
    WRITER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("oreokey-settings".into())
            .spawn(move || {
                for request in rx {
                    match request {
                        Request::Toggle => {
                            // Clear before taking the latest snapshot so a new
                            // toggle during I/O is always queued behind this one.
                            QUEUED.store(false, Ordering::Release);
                            let settings = super::current_settings();
                            if config::save(&settings).is_err() {
                                report_failure();
                            }
                        }
                        Request::Apply(mut next, keep_macros, reply) => {
                            let (previous, enabled) = with_runtime(|rt| rt.snapshot());
                            next.enabled = enabled;
                            if keep_macros {
                                next.macros.clone_from(&previous.macros);
                            }
                            let ok = config::save(&next).is_ok();
                            if ok {
                                // A concurrent toggle already queued its own
                                // write. Keep its enabled flag on the live copy.
                                let table = (!keep_macros && previous.macros != next.macros)
                                    .then(|| next.macro_table());
                                with_runtime(|rt| rt.install(*next, table));
                            }
                            let _ = reply.send(ok);
                        }
                        Request::Flush(reply) => {
                            let _ = reply.send(());
                        }
                    }
                }
            });
        tx
    })
}

pub fn schedule() {
    if !QUEUED.swap(true, Ordering::AcqRel) && writer().send(Request::Toggle).is_err() {
        QUEUED.store(false, Ordering::Release);
        report_failure();
    }
}

pub fn apply(next: Settings, keep_macros: bool) -> bool {
    let (tx, rx) = mpsc::channel();
    writer()
        .send(Request::Apply(Box::new(next), keep_macros, tx))
        .is_ok()
        && rx.recv().unwrap_or(false)
}

pub fn flush() {
    let (tx, rx) = mpsc::channel();
    if writer().send(Request::Flush(tx)).is_ok() {
        let _ = rx.recv();
    }
}

pub type ErrorCallback = extern "C" fn();
pub static ON_ERROR: OnceLock<ErrorCallback> = OnceLock::new();

fn report_failure() {
    if let Some(cb) = ON_ERROR.get() {
        cb();
    } else {
        eprintln!("OreoKey could not save the language switch");
    }
}
