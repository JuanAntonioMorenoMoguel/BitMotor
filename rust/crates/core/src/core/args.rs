//! The program's command-line options. Both "--name value" and "--name=value" are accepted.
//!     if args::has("--debug") { ... }
//!     let level = args::get_i32("--level", 1);
//!     let lang = args::get("--lang", "en");

use std::sync::{OnceLock, RwLock};

fn storage() -> &'static RwLock<Vec<String>> {
    static ARGS: OnceLock<RwLock<Vec<String>>> = OnceLock::new();
    ARGS.get_or_init(|| RwLock::new(std::env::args().skip(1).collect()))
}

/// Replaces the arguments (tests, or a game that builds its own).
pub fn set(args: Vec<String>) {
    *storage().write().unwrap_or_else(|e| e.into_inner()) = args;
}

fn find(name: &str) -> Option<String> {
    let args = storage().read().unwrap_or_else(|e| e.into_inner());
    for (i, arg) in args.iter().enumerate() {
        if arg == name {
            let value = args.get(i + 1).filter(|next| !(next.len() > 1 && next.starts_with("--")));
            return Some(value.cloned().unwrap_or_default());
        }
        if let Some(rest) = arg.strip_prefix(name) {
            if let Some(value) = rest.strip_prefix('=') {
                return Some(value.to_string());
            }
        }
    }
    None
}

pub fn has(name: &str) -> bool {
    find(name).is_some()
}

/// The value after `name`, or `fallback` if the option is missing.
pub fn get(name: &str, fallback: &str) -> String {
    find(name).unwrap_or_else(|| fallback.to_string())
}

fn number<T: std::str::FromStr>(name: &str, fallback: T) -> T {
    match find(name) {
        None => fallback,
        Some(text) => text.parse().unwrap_or_else(|_| {
            crate::warn!("{name} needs a number, got '{text}'");
            fallback
        }),
    }
}

/// A value that is not a valid number logs a warning and gives the fallback.
pub fn get_i32(name: &str, fallback: i32) -> i32 {
    number(name, fallback)
}

pub fn get_f32(name: &str, fallback: f32) -> f32 {
    number(name, fallback)
}

/// Every argument, in order, without the executable.
pub fn all() -> Vec<String> {
    storage().read().unwrap_or_else(|e| e.into_inner()).clone()
}
