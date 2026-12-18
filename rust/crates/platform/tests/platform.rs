//! Ported from tests/Platform/PlatformTests.cpp.
use bitmotor_core::{events, files};
use bitmotor_platform as platform;
use platform::{AchievementUnlocked, LeaderboardOptions};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

fn fresh_platform(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join("BitMotorRustTests").join(name);
    let _ = std::fs::remove_dir_all(&folder);
    files::detail::set_save_path(folder.clone());
    platform::detail::reset();
    folder
}

#[test]
fn achievements_unlock_once_and_send_an_event() {
    fresh_platform("PlatformUnlock");
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = seen.clone();
    let _s = events::on(move |a: &AchievementUnlocked| log.borrow_mut().push(a.id.clone()));
    assert!(!platform::unlocked("first"));
    assert!(platform::unlock("first"));
    assert!(!platform::unlock("first"));
    assert!(platform::unlocked("first"));
    assert_eq!(*seen.borrow(), vec!["first".to_string()]);
    assert_eq!(platform::unlocked_on("first").len(), 10); // YYYY-MM-DD
    assert!(platform::unlocked_on("other").is_empty());
    assert!(!platform::unlock(""));
}

#[test]
fn achievements_progress_unlocks_at_the_target() {
    fresh_platform("PlatformProgress");
    assert!(!platform::progress("runs", 3, 5));
    assert_eq!(platform::progress_of("runs"), 3);
    assert!(platform::progress("runs", 5, 5));
    assert!(!platform::progress("runs", 6, 5)); // already unlocked
    assert!(platform::unlock("b"));
    assert_eq!(platform::achievements(), vec!["runs".to_string(), "b".to_string()]); // unlock order
    platform::reset_achievements("runs");
    assert!(!platform::unlocked("runs"));
    platform::reset_achievements("");
    assert!(platform::achievements().is_empty());
}

#[test]
fn stats_add_set_and_max() {
    fresh_platform("PlatformStats");
    assert_eq!(platform::stat("kills", 0), 0);
    assert_eq!(platform::stat("kills", 7), 7);
    assert_eq!(platform::add_stat("kills", 1), 1);
    assert_eq!(platform::add_stat("kills", 10), 11);
    platform::set_stat("kills", 2);
    assert_eq!(platform::stat("kills", 0), 2);
    assert_eq!(platform::max_stat("wave", 4), 4);
    assert_eq!(platform::max_stat("wave", 2), 4);
    assert_eq!(platform::max_stat("wave", 9), 9);
}

#[test]
fn leaderboards_rank_and_keep_the_best() {
    fresh_platform("PlatformBoards");
    platform::configure_board("score", LeaderboardOptions { keep: 3, ..Default::default() });
    assert_eq!(platform::submit("score", 100, "a"), Some(0));
    assert_eq!(platform::submit("score", 300, "b"), Some(0));
    assert_eq!(platform::submit("score", 200, "c"), Some(1));
    assert_eq!(platform::submit("score", 200, "d"), Some(2)); // after the earlier 200
    assert_eq!(platform::submit("score", 50, "e"), None);
    let names: Vec<String> = platform::top("score", 0).into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["b", "c", "d"]);
    assert_eq!(platform::top("score", 1).len(), 1);
    assert_eq!(platform::best("score", 0), 300);
    assert_eq!(platform::best("none", -1), -1);

    platform::configure_board("time", LeaderboardOptions { keep: 2, lowest_first: true });
    platform::submit("time", 90, "");
    assert_eq!(platform::submit("time", 60, ""), Some(0));
    assert_eq!(platform::best("time", 0), 60);
    platform::clear_board("time");
    assert!(platform::top("time", 0).is_empty());
}

#[test]
fn platform_survives_a_restart() {
    let folder = fresh_platform("PlatformFile");
    platform::unlock("kept");
    platform::set_stat("coins", 42);
    platform::submit("score", 10, "me");
    platform::save();
    assert!(folder.join("platform.json").exists());
    platform::detail::reset(); // a new run of the game
    assert!(platform::unlocked("kept"));
    assert_eq!(platform::stat("coins", 0), 42);
    let top = platform::top("score", 0);
    assert_eq!(top.len(), 1);
    assert_eq!(top[0].name, "me");
    assert_eq!(platform::name(), "local");
}

#[test]
fn dlc_is_owned_only_when_its_folder_exists() {
    assert!(!platform::owns_dlc(""));
    assert!(!platform::owns_dlc("this_dlc_does_not_exist"));
    assert!(!platform::owns_dlc("../.."));
}
