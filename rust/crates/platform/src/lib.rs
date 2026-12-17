//! Achievements, statistics, leaderboards and DLC (games often have their own types called Stats or
//! Achievements, so these are plain functions). For now they are kept on this computer (platform.json in
//! files::save_path, written at the end of the frame that changed something); a store such as Steam will plug
//! in behind the same calls, so games never need to change.
//!     if kills >= 100 { platform::unlock("hunter"); }                 // true the first time
//!     platform::progress("marathon", platform::add_stat("runs", 1), 100);   // unlocks itself at 100
//!     platform::max_stat("best_wave", wave);
//!     let rank = platform::submit("score", score, &player);           // Some(0) is the best
//!     for e in platform::top("score", 0) { ... }
//!     if platform::owns_dlc("desert") { ... }                         // locally: assets/dlc/desert exists
//!     let toast = events::on(|a: &AchievementUnlocked| show(&a.id));
use bitmotor_core::{data, events, files};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;

/// Sent (bitmotor_core::events) when an achievement is unlocked for the first time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AchievementUnlocked {
    pub id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct LeaderboardEntry {
    pub score: i64,
    pub name: String,
    /// "YYYY-MM-DD".
    pub date: String,
}

/// How a board ranks and how many entries it keeps. Boards that were never configured keep 10, highest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeaderboardOptions {
    pub keep: usize,
    /// Times: the fastest wins.
    pub lowest_first: bool,
}

impl Default for LeaderboardOptions {
    fn default() -> Self {
        Self { keep: 10, lowest_first: false }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct BoardData {
    keep: usize,
    lowest_first: bool,
    entries: Vec<LeaderboardEntry>,
}

impl Default for BoardData {
    fn default() -> Self {
        Self { keep: 10, lowest_first: false, entries: Vec::new() }
    }
}

impl BoardData {
    fn better(&self, a: i64, b: i64) -> bool {
        if self.lowest_first { a < b } else { a > b }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct PlatformData {
    /// In unlock order.
    achievements: Vec<String>,
    unlocked_on: BTreeMap<String, String>,
    progress: BTreeMap<String, i64>,
    stats: BTreeMap<String, i64>,
    leaderboards: BTreeMap<String, BoardData>,
}

const FILE_NAME: &str = "platform.json";

#[derive(Default)]
struct State {
    loaded: Option<PlatformData>,
    dirty: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// The data, read from platform.json the first time. `f` must not call back into this module.
fn with<R>(f: impl FnOnce(&mut PlatformData) -> R) -> R {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let data = s.loaded.get_or_insert_with(|| data::load::<PlatformData>(FILE_NAME).unwrap_or_default());
        f(data)
    })
}

fn changed() {
    STATE.with(|s| s.borrow_mut().dirty = true);
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Where the data lives: "local" for now.
pub fn name() -> &'static str {
    "local"
}

/// Writes now what changed (it also happens at the end of each frame and when the game closes).
pub fn save() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if !s.dirty {
            return;
        }
        let saved = s.loaded.as_ref().is_some_and(|data| data::save(FILE_NAME, data));
        if saved {
            s.dirty = false;
        }
    });
}

// ---------------------------------------------------------------- achievements

/// Unlocks it. True if it was not unlocked before.
pub fn unlock(id: &str) -> bool {
    if id.is_empty() || unlocked(id) {
        return false;
    }
    let date = today();
    with(|d| {
        d.achievements.push(id.to_string());
        d.unlocked_on.insert(id.to_string(), date);
    });
    changed();
    bitmotor_core::info!("Achievement unlocked: {id}");
    events::emit(&AchievementUnlocked { id: id.to_string() });
    true
}

pub fn unlocked(id: &str) -> bool {
    with(|d| d.achievements.iter().any(|a| a == id))
}

/// Records how close it is (shown by the store) and unlocks it once `value` reaches `target`. True if this
/// call unlocked it.
pub fn progress(id: &str, value: i64, target: i64) -> bool {
    let different = with(|d| {
        let stored = d.progress.entry(id.to_string()).or_insert(0);
        let different = *stored != value;
        *stored = value;
        different
    });
    if different {
        changed();
    }
    value >= target && unlock(id)
}

/// The last value given to progress (0 if none).
pub fn progress_of(id: &str) -> i64 {
    with(|d| d.progress.get(id).copied().unwrap_or(0))
}

/// When it was unlocked, "YYYY-MM-DD" in local time; empty while it is locked.
pub fn unlocked_on(id: &str) -> String {
    with(|d| d.unlocked_on.get(id).cloned().unwrap_or_default())
}

/// The unlocked ones, in the order they were unlocked.
pub fn achievements() -> Vec<String> {
    with(|d| d.achievements.clone())
}

/// Locks it again (or every one with an empty id): for testing and debug menus.
pub fn reset_achievements(id: &str) {
    with(|d| {
        if id.is_empty() {
            d.achievements.clear();
            d.unlocked_on.clear();
            d.progress.clear();
        } else {
            d.achievements.retain(|a| a != id);
            d.unlocked_on.remove(id);
            d.progress.remove(id);
        }
    });
    changed();
}

// ---------------------------------------------------------------- statistics

/// Its value, or `fallback` if it was never set.
pub fn stat(name: &str, fallback: i64) -> i64 {
    with(|d| d.stats.get(name).copied().unwrap_or(fallback))
}

pub fn set_stat(name: &str, value: i64) {
    let different = with(|d| d.stats.insert(name.to_string(), value) != Some(value));
    if different {
        changed();
    }
}

/// Adds `amount` and returns the new value.
pub fn add_stat(name: &str, amount: i64) -> i64 {
    let value = stat(name, 0) + amount;
    set_stat(name, value);
    value
}

/// Keeps the highest value seen (best scores, longest runs). Returns the value kept.
pub fn max_stat(name: &str, value: i64) -> i64 {
    match with(|d| d.stats.get(name).copied()) {
        Some(kept) if kept >= value => kept,
        _ => {
            set_stat(name, value);
            value
        }
    }
}

// ---------------------------------------------------------------- leaderboards

pub fn configure_board(board: &str, options: LeaderboardOptions) {
    let keep = options.keep.max(1);
    let different = with(|d| {
        let data = d.leaderboards.entry(board.to_string()).or_default();
        if data.keep == keep && data.lowest_first == options.lowest_first {
            return false;
        }
        data.keep = keep;
        data.lowest_first = options.lowest_first;
        let lowest_first = data.lowest_first;
        // Stable: equal scores keep their order.
        data.entries.sort_by(|a, b| if lowest_first { a.score.cmp(&b.score) } else { b.score.cmp(&a.score) });
        data.entries.truncate(keep);
        true
    });
    if different {
        changed();
    }
}

/// Adds a score. Returns its rank (Some(0) is the best), or None if it did not make the board.
pub fn submit(board: &str, score: i64, name: &str) -> Option<usize> {
    let date = today();
    let rank = with(|d| {
        let data = d.leaderboards.entry(board.to_string()).or_default();
        // After the entries with the same score: the first to reach it keeps the place.
        let rank = data.entries.iter().position(|e| data.better(score, e.score)).unwrap_or(data.entries.len());
        if rank >= data.keep {
            return None;
        }
        data.entries.insert(rank, LeaderboardEntry { score, name: name.to_string(), date });
        data.entries.truncate(data.keep);
        Some(rank)
    });
    if rank.is_some() {
        changed();
    }
    rank
}

/// The best `count` entries (all of them with 0), best first.
pub fn top(board: &str, count: usize) -> Vec<LeaderboardEntry> {
    with(|d| {
        let Some(data) = d.leaderboards.get(board) else { return Vec::new() };
        let n = if count > 0 { count.min(data.entries.len()) } else { data.entries.len() };
        data.entries[..n].to_vec()
    })
}

/// The best score, or `fallback` if the board is empty.
pub fn best(board: &str, fallback: i64) -> i64 {
    top(board, 1).first().map_or(fallback, |e| e.score)
}

pub fn clear_board(board: &str) {
    if with(|d| d.leaderboards.remove(board).is_some()) {
        changed();
    }
}

// ---------------------------------------------------------------- DLC

/// Whether the player has it. Locally: the folder dlc/<id> exists among the game's assets (files::asset_path).
pub fn owns_dlc(id: &str) -> bool {
    !id.is_empty() && !id.contains(['/', '\\']) && id != ".." && files::asset_path("dlc").join(id).is_dir()
}

/// Every DLC the player has, sorted.
pub fn dlcs() -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(files::asset_path("dlc")) else { return Vec::new() };
    let mut owned: Vec<String> =
        entries.flatten().filter(|e| e.path().is_dir()).filter_map(|e| e.file_name().into_string().ok()).collect();
    owned.sort();
    owned
}

/// The platform in the game loop: platform.json is written at the end of every frame that changed something,
/// and when the game stops.
#[cfg(feature = "game")]
pub struct Module;

#[cfg(feature = "game")]
impl bitmotor_core::Module for Module {
    fn frame(&mut self, _real_dt: f64) {
        save();
    }
    fn stop(&mut self) {
        save();
        detail::reset();
    }
}

/// Adds the platform to the game loop (before bitmotor_core::run).
#[cfg(feature = "game")]
pub fn install() {
    bitmotor_core::add_module(Module);
}

pub mod detail {
    /// Forgets everything in memory (the file is read again on the next call): when the game stops, and in tests.
    pub fn reset() {
        super::STATE.with(|s| *s.borrow_mut() = super::State::default());
    }
}
