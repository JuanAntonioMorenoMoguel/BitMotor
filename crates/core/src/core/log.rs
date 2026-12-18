//! Messages to the console, with a counter of problems and a ring of recent messages.
//!     bitmotor::info!("Loaded {} enemies", count);
//!     bitmotor::warn!("Unknown field '{name}'");

use std::io::Write as _;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

struct State {
    ring: Vec<String>,
    count: usize,
    problems: usize,
}

const RING: usize = 64;
static STATE: Mutex<State> = Mutex::new(State { ring: Vec::new(), count: 0, problems: 0 });

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn write(level: Level, message: &str) {
    let prefix = match level {
        Level::Info => "[info] ",
        Level::Warning => "[warn] ",
        Level::Error => "[error] ",
    };
    let mut s = state();
    if level != Level::Info {
        s.problems += 1;
    }
    if level == Level::Error {
        let _ = writeln!(std::io::stderr(), "{prefix}{message}");
    } else {
        let _ = writeln!(std::io::stdout(), "{prefix}{message}");
    }
    let line = format!("{prefix}{message}");
    let index = s.count % RING;
    if s.ring.len() < RING {
        s.ring.push(line);
    } else {
        s.ring[index] = line;
    }
    s.count += 1;
}

/// How many warnings and errors so far.
pub fn problems() -> usize {
    state().problems
}

/// How many recent messages are kept (at most 64).
pub fn recent_count() -> usize {
    state().count.min(RING)
}

/// Latest messages, newest first: recent(0) is the newest; out of range gives "".
pub fn recent(index: usize) -> String {
    let s = state();
    if index >= s.count.min(RING) {
        return String::new();
    }
    s.ring[(s.count - 1 - index) % RING].clone()
}

#[macro_export]
macro_rules! info {
    ($($arg:tt)*) => { $crate::log::write($crate::log::Level::Info, &format!($($arg)*)) };
}
#[macro_export]
macro_rules! warn {
    ($($arg:tt)*) => { $crate::log::write($crate::log::Level::Warning, &format!($($arg)*)) };
}
#[macro_export]
macro_rules! error {
    ($($arg:tt)*) => { $crate::log::write($crate::log::Level::Error, &format!($($arg)*)) };
}
