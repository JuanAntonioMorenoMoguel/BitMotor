//! Translations and numbers in the player's language. Each language is a JSON file in the game's assets,
//! lang/<code>.json, with plain or nested keys:
//!
//!     lang/es.json: {"menu": {"play": "Jugar"}, "score": "Puntos: {0}"}
//!     text::draw(&tr("menu.play"), pos, &style);
//!     text::draw(&tr_with("score", &[&text::number(points as f64, 0)]), pos, &style);
//!
//! The language comes from Settings::language, or the system's when it is empty (falling back to English).
//! A key missing in that language is looked for in English (lang/en.json), and if it is not there either,
//! tr returns the key itself, so a missing translation shows up but never breaks anything.

use bitmotor_core::{events, files, settings};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Sent after the language changes (set_language, or settings::apply with another Settings::language).
#[derive(Clone, Debug, PartialEq)]
pub struct LanguageChanged {
    pub language: String,
}

type Strings = BTreeMap<String, String>;

struct State {
    resolved: bool,
    /// What the settings asked for ("" = the system's).
    requested: String,
    code: String,
    current: Strings,
    english: Strings,
    /// Tests replace lang/.
    folder: Option<PathBuf>,
    hooked: bool,
}

impl Default for State {
    fn default() -> Self {
        Self { resolved: false, requested: String::new(), code: "en".into(), current: Strings::new(), english: Strings::new(), folder: None, hooked: false }
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn folder() -> PathBuf {
    STATE.with(|s| s.borrow().folder.clone()).unwrap_or_else(|| files::asset_path("lang"))
}

fn file_for(code: &str) -> PathBuf {
    folder().join(format!("{code}.json"))
}

/// {"menu": {"play": "Jugar"}} -> "menu.play" = "Jugar". Numbers and booleans are kept as text.
fn flatten(value: &Value, prefix: &str, out: &mut Strings) {
    match value {
        Value::Object(map) => {
            for (key, v) in map {
                let name = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
                flatten(v, &name, out);
            }
        }
        Value::String(s) => {
            out.insert(prefix.to_string(), s.clone());
        }
        Value::Null => {}
        other => {
            out.insert(prefix.to_string(), other.to_string());
        }
    }
}

fn read(code: &str) -> Option<Strings> {
    let text = files::read(file_for(code))?;
    match serde_json::from_str::<Value>(&text) {
        Ok(json @ Value::Object(_)) => {
            let mut strings = Strings::new();
            flatten(&json, "", &mut strings);
            Some(strings)
        }
        _ => {
            bitmotor_core::error!("lang/{code}.json is not a valid JSON object");
            None
        }
    }
}

fn available(code: &str) -> bool {
    !code.is_empty() && files::exists(file_for(code))
}

/// The file to use for a request: itself, its base language ("pt-BR" -> "pt"), or nothing.
fn matching(code: &str) -> String {
    if available(code) {
        return code.to_string();
    }
    let base = code.split(['-', '_']).next().unwrap_or("");
    if available(base) { base.to_string() } else { String::new() }
}

fn system_language() -> String {
    for locale in sys_locale::get_locales() {
        let found = matching(&locale.replace('_', "-"));
        if !found.is_empty() {
            return found;
        }
    }
    String::new()
}

fn hook() {
    let first = STATE.with(|s| !std::mem::replace(&mut s.borrow_mut().hooked, true));
    if first {
        settings::detail::on_apply(|s| apply_language_setting(&s.language));
    }
}

fn load(requested: &str) {
    hook();
    let mut code = if requested.is_empty() { system_language() } else { matching(requested) };
    if code.is_empty() && !requested.is_empty() {
        bitmotor_core::warn!("There is no lang/{requested}.json: using English");
    }
    if code.is_empty() {
        code = "en".into();
    }
    let english = read("en").unwrap_or_default();
    let current = if code == "en" { english.clone() } else { read(&code).unwrap_or_default() };
    let changed = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let changed = s.resolved && code != s.code;
        s.requested = requested.to_string();
        s.code = code.clone();
        s.english = english;
        s.current = current;
        s.resolved = true;
        changed
    });
    if changed {
        events::emit(&LanguageChanged { language: code });
    }
}

fn ensure() {
    if !STATE.with(|s| s.borrow().resolved) {
        load(&settings::get().language);
    }
}

/// settings::apply: loads another language if Settings::language changed.
fn apply_language_setting(requested: &str) {
    let needed = STATE.with(|s| {
        let s = s.borrow();
        !s.resolved || requested != s.requested
    });
    if needed {
        load(requested);
    }
}

/// Where the lang/ files are (tests), and forgets the loaded language. None: files::asset_path("lang").
pub fn set_language_folder(path: Option<PathBuf>) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let hooked = s.hooked;
        *s = State { folder: path, hooked, ..Default::default() };
    });
}

/// The text for `key` in the current language.
pub fn tr(key: &str) -> String {
    tr_with(key, &[])
}

/// The text for `key` in the current language; {0}, {1}... are replaced by the arguments.
pub fn tr_with(key: &str, arguments: &[&dyn std::fmt::Display]) -> String {
    ensure();
    let mut text = STATE.with(|s| {
        let s = s.borrow();
        s.current.get(key).or_else(|| s.english.get(key)).cloned().unwrap_or_else(|| key.to_string())
    });
    for (index, argument) in arguments.iter().enumerate() {
        text = text.replace(&format!("{{{index}}}"), &argument.to_string());
    }
    text
}

/// "es", "en", "pt-BR"... (the name of a file in lang/). Empty: the system's language. Also sets
/// Settings::language, without saving.
pub fn set_language(code: &str) {
    settings::edit(|s| s.language = code.to_string());
    load(code);
}

/// The language in use (the file that was found; "en" when there is none).
pub fn language() -> String {
    ensure();
    STATE.with(|s| s.borrow().code.clone())
}

/// The languages the game has: the files in lang/, sorted ("en", "es"...).
pub fn languages() -> Vec<String> {
    let mut codes: Vec<String> = std::fs::read_dir(folder())
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().is_file() && e.path().extension().is_some_and(|x| x == "json"))
                .filter_map(|e| e.path().file_stem().map(|s| s.to_string_lossy().into_owned()))
                .collect()
        })
        .unwrap_or_default();
    codes.sort();
    codes
}

/// The language's own name, from the "language" key of its file ("Español"); the code if it has none.
pub fn language_name(code: &str) -> String {
    read(code).and_then(|s| s.get("language").cloned()).unwrap_or_else(|| code.to_string())
}

/// How the language writes numbers: the thousands separator and the decimal mark.
fn marks_for(code: &str) -> (&'static str, char) {
    let base = code.split(['-', '_']).next().unwrap_or("");
    if ["es", "de", "it", "pt", "nl", "da", "tr", "id", "el", "ro", "hr", "sl", "sr", "ca"].contains(&base) {
        return (".", ',');
    }
    if ["fr", "ru", "pl", "cs", "sk", "sv", "fi", "nb", "no", "uk", "hu", "bg", "lt", "lv", "et"].contains(&base) {
        return (" ", ',');
    }
    (",", '.')
}

/// Numbers written the way the language does: number(12500, 0) is "12,500" in English, "12.500" in Spanish.
pub fn number(value: f64, decimals: i32) -> String {
    if !value.is_finite() {
        return if value.is_nan() { "NaN".into() } else if value > 0.0 { "∞".into() } else { "-∞".into() };
    }
    let decimals = decimals.clamp(0, 9) as usize;
    let (thousands, decimal) = marks_for(&language());
    let digits = format!("{:.*}", decimals, value.abs());
    let (whole, fraction) = match digits.split_once('.') {
        Some((w, f)) => (w, f),
        None => (digits.as_str(), ""),
    };
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped += thousands;
        }
        grouped.push(c);
    }
    let negative = value < 0.0 && digits.bytes().any(|b| (b'1'..=b'9').contains(&b));
    let mut out = if negative { format!("-{grouped}") } else { grouped };
    if !fraction.is_empty() {
        out.push(decimal);
        out += fraction;
    }
    out
}

/// Big numbers shortened: 950 -> "950", 12500 -> "12.5K", 3400000 -> "3.4M" (K, M, B, T).
pub fn short_number(value: f64) -> String {
    if !value.is_finite() || value.abs() < 1000.0 {
        return number(value.round(), 0);
    }
    const UNITS: [&str; 4] = ["K", "M", "B", "T"];
    let mut scaled = value.abs();
    let mut unit: i32 = -1;
    while unit < 3 && (scaled * 10.0).round() / 10.0 >= 1000.0 {
        scaled /= 1000.0;
        unit += 1;
    }
    if unit < 0 {
        return number(value.round(), 0);
    }
    let rounded = (scaled * 10.0).round() / 10.0;
    let whole = rounded == rounded.floor() || rounded >= 100.0;
    number(if value < 0.0 { -rounded } else { rounded }, if whole { 0 } else { 1 }) + UNITS[unit as usize]
}

/// 0.42 -> "42%".
pub fn percent(fraction: f64, decimals: i32) -> String {
    number(fraction * 100.0, decimals) + "%"
}

/// Seconds as a clock: 65 -> "1:05", 3725 -> "1:02:05"; with hundredths, 65.32 -> "1:05.32".
pub fn clock(seconds: f64, hundredths: bool) -> String {
    if !seconds.is_finite() {
        return "-:--".into();
    }
    let total = seconds.abs();
    let centis = if hundredths { (total * 100.0 + 1e-6).floor() as i64 } else { (total + 1e-6).floor() as i64 * 100 };
    let whole = centis / 100;
    let (h, m, s) = (whole / 3600, (whole / 60) % 60, whole % 60);
    let mut out = if seconds < 0.0 { "-".to_string() } else { String::new() };
    out += &if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") };
    if hundredths {
        out += &format!(".{:02}", centis % 100);
    }
    out
}
