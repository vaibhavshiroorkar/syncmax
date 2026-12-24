//! What Syncmax says about its own work: one line per event, to stderr
//! unless the app sends it to a file ([`set_sink`]).
//!
//! A line has two parts. *What* happened is a string literal, so it can
//! never hold anything of the user's; the macro takes nothing else. The
//! *detail* may hold paths, names, ids and addresses. A diagnostic report
//! keeps the first part and drops the second (docs/SECURITY.md, row 22).

use std::fmt::Arguments;
use std::sync::OnceLock;

type Sink = Box<dyn Fn(&str, &str) + Send + Sync>;

static SINK: OnceLock<Sink> = OnceLock::new();

/// Send every later line to `f` as (what, detail) instead of stderr.
/// The first caller in a process wins; returns whether this one did.
pub fn set_sink(f: impl Fn(&str, &str) + Send + Sync + 'static) -> bool {
    SINK.set(Box::new(f)).is_ok()
}

/// Use [`log!`](crate::log!), which keeps `what` a literal.
#[doc(hidden)]
pub fn write(what: &'static str, detail: Arguments) {
    let detail = detail.to_string();
    match SINK.get() {
        Some(f) => f(what, &detail),
        None if detail.is_empty() => eprintln!("syncmax: {what}"),
        None => eprintln!("syncmax: {what}: {detail}"),
    }
}

/// `log!("what happened")`, or `log!("what happened", "{path}: {e}")`
/// with the private detail as a format string and its arguments.
#[macro_export]
macro_rules! log {
    ($what:literal $(,)?) => {
        $crate::log::write($what, ::std::format_args!(""))
    };
    ($what:literal, $($detail:tt)+) => {
        $crate::log::write($what, ::std::format_args!($($detail)+))
    };
}
