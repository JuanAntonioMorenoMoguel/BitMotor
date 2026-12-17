//! Port of tests/Core/*.cpp (Args, Log, Events, Time, Files, Data, Services, Tasks, Settings).
//! Most engine state is per thread and each test runs on its own thread, but the log and the arguments are
//! global: every test here takes `serial()` so the counts of problems do not mix.
use bitmotor_core::math::{ease, vec2, Vec2};
use bitmotor_core::*;
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard};

fn serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn near(a: f64, b: f64, epsilon: f64) {
    assert!((a - b).abs() <= epsilon, "{a} != {b} (±{epsilon})");
}

fn test_folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join("BitMotorRustTests").join(name);
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

// ---------------------------------------------------------------- Args

#[test]
fn args_has_and_get() {
    let _s = serial();
    args::set(strings(&["--debug", "--level", "3", "--lang=es", "--speed", "1.5", "--offset", "-4", "--last"]));
    assert!(args::has("--debug"));
    assert!(args::has("--lang"));
    assert!(args::has("--last"));
    assert!(!args::has("--missing"));
    assert!(!args::has("--lan"));
    assert_eq!(args::get_i32("--level", 1), 3);
    assert_eq!(args::get("--lang", "en"), "es");
    near(args::get_f32("--speed", 1.0) as f64, 1.5, 1e-6);
    assert_eq!(args::get_i32("--offset", 0), -4);
    assert_eq!(args::get_i32("--missing", 7), 7);
    assert_eq!(args::get("--debug", "x"), "");
    assert_eq!(args::get("--last", "x"), "");
    assert_eq!(args::all().len(), 9);
    args::set(Vec::new());
}

#[test]
fn args_bad_numbers_warn_and_use_the_fallback() {
    let _s = serial();
    args::set(strings(&["--level", "three", "--speed", "1.5x"]));
    let before = log::problems();
    assert_eq!(args::get_i32("--level", 1), 1);
    near(args::get_f32("--speed", 2.0) as f64, 2.0, 1e-6);
    assert_eq!(log::problems(), before + 2);
    args::set(Vec::new());
}

// ---------------------------------------------------------------- Log

#[test]
fn log_counts_warnings_and_errors_but_not_info() {
    let _s = serial();
    let before = log::problems();
    info!("just information");
    assert_eq!(log::problems(), before);
    warn!("a warning about {}", "something");
    error!("an error with code {}", 42);
    assert_eq!(log::problems(), before + 2);
}

#[test]
fn log_keeps_recent_messages_newest_first() {
    let _s = serial();
    info!("first {}", 1);
    warn!("second {}", 2);
    assert!(log::recent_count() >= 2);
    assert_eq!(log::recent(0), "[warn] second 2");
    assert_eq!(log::recent(1), "[info] first 1");
    assert_eq!(log::recent(1000), "");
}

#[test]
fn log_ring_keeps_only_the_latest_64() {
    let _s = serial();
    for i in 0..100 {
        info!("message {i}");
    }
    assert_eq!(log::recent_count(), 64);
    assert_eq!(log::recent(0), "[info] message 99");
    assert_eq!(log::recent(63), "[info] message 36");
}

// ---------------------------------------------------------------- Events

struct Hit {
    damage: i32,
}
struct Other;

#[test]
fn events_emit_reaches_every_listener_in_order() {
    let _s = serial();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let (a_seen, b_seen) = (seen.clone(), seen.clone());
    let _a = events::on(move |e: &Hit| a_seen.borrow_mut().push(e.damage));
    let _b = events::on(move |e: &Hit| b_seen.borrow_mut().push(e.damage * 10));
    events::emit(&Hit { damage: 3 });
    events::emit(&Other);
    assert_eq!(*seen.borrow(), vec![3, 30]);
    assert_eq!(events::listeners::<Hit>(), 2);
}

#[test]
fn events_subscription_stops_when_dropped_or_cancelled() {
    let _s = serial();
    let count = Rc::new(Cell::new(0));
    {
        let c = count.clone();
        let _s = events::on(move |_: &Hit| c.set(c.get() + 1));
        events::emit(&Hit { damage: 0 });
    }
    events::emit(&Hit { damage: 0 });
    assert_eq!(count.get(), 1);
    let c = count.clone();
    let mut s = events::on(move |_: &Hit| c.set(c.get() + 1));
    assert!(s.active());
    events::emit(&Hit { damage: 0 });
    s.cancel();
    assert!(!s.active());
    events::emit(&Hit { damage: 0 });
    assert_eq!(count.get(), 2);
    assert_eq!(events::listeners::<Hit>(), 0);
}

#[test]
fn events_listeners_can_cancel_and_subscribe_while_delivering() {
    let _s = serial();
    let (first, second, late) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let b: Rc<RefCell<Subscription>> = Rc::default();
    let added: Rc<RefCell<Subscription>> = Rc::default();
    let (f, b2, added2, late2) = (first.clone(), b.clone(), added.clone(), late.clone());
    let _a = events::on(move |_: &Hit| {
        f.set(f.get() + 1);
        b2.borrow_mut().cancel();
        if !added2.borrow().active() {
            let l = late2.clone();
            *added2.borrow_mut() = events::on(move |_: &Hit| l.set(l.get() + 1));
        }
    });
    let s2 = second.clone();
    *b.borrow_mut() = events::on(move |_: &Hit| s2.set(s2.get() + 1));
    events::emit(&Hit { damage: 0 });
    assert_eq!(first.get(), 1);
    assert_eq!(second.get(), 0);
    assert_eq!(late.get(), 0);
    events::emit(&Hit { damage: 0 });
    assert_eq!(late.get(), 1);
}

#[test]
fn events_queue_waits_for_the_end_of_the_frame() {
    let _s = serial();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let s = seen.clone();
    let _sub = events::on(move |e: &Hit| {
        s.borrow_mut().push(e.damage);
        if e.damage == 1 {
            events::queue(Hit { damage: 2 });
        }
    });
    events::queue(Hit { damage: 1 });
    assert!(seen.borrow().is_empty());
    events::flush();
    assert_eq!(*seen.borrow(), vec![1]);
    events::flush();
    assert_eq!(*seen.borrow(), vec![1, 2]);
}

// ---------------------------------------------------------------- Time

fn run_frames(frames: i32, seconds: f64) -> i32 {
    let mut updates = 0;
    for _ in 0..frames {
        let n = time::begin_frame(seconds);
        for _ in 0..n {
            time::begin_update();
        }
        time::begin_draw();
        updates += n;
    }
    updates
}

#[test]
fn time_fixed_step_is_exact() {
    let _s = serial();
    time::reset(60);
    assert_eq!(run_frames(60, 1.0 / 60.0), 60);
    assert_eq!(time::tick(), 60);
    assert_eq!(time::frame(), 60);
    near(time::total(), 1.0, 1e-9);
    time::begin_update();
    near(time::delta() as f64, 1.0 / 60.0, 1e-7);
    time::reset(120);
    assert_eq!(run_frames(60, 1.0 / 60.0), 120);
    time::reset(60);
    assert_eq!(run_frames(144, 1.0 / 144.0), 60);
}

#[test]
fn time_alpha_and_catch_up_limit() {
    let _s = serial();
    time::reset(10);
    assert_eq!(time::begin_frame(0.15), 1);
    near(time::alpha() as f64, 0.5, 1e-5);
    time::reset(60);
    assert_eq!(time::begin_frame(5.0), time::MAX_UPDATES_PER_FRAME);
    near(time::real_delta() as f64, 0.25, 1e-6);
}

#[test]
fn time_scale_and_hit_stop() {
    let _s = serial();
    time::reset(60);
    time::set_scale(0.5);
    assert_eq!(run_frames(60, 1.0 / 60.0), 30);
    near(time::total(), 0.5, 1e-9);
    near(time::real_total(), 1.0, 1e-9);
    time::begin_draw();
    near(time::delta() as f64, 0.5 / 60.0, 1e-7);
    time::set_scale(-3.0);
    assert_eq!(time::scale(), 0.0);
    time::reset(64);
    time::hit_stop(0.125);
    time::hit_stop(0.05);
    assert!(time::in_hit_stop());
    assert_eq!(run_frames(8, 1.0 / 64.0), 0);
    assert!(!time::in_hit_stop());
    assert_eq!(run_frames(8, 1.0 / 64.0), 8);
    time::reset(60);
}

#[test]
fn time_variable_step() {
    let _s = serial();
    time::reset(0);
    assert_eq!(time::begin_frame(0.02), 1);
    time::begin_update();
    near(time::delta() as f64, 0.02, 1e-7);
    near(time::alpha() as f64, 1.0, 1e-7);
    time::set_scale(0.0);
    assert_eq!(time::begin_frame(0.02), 0);
    time::reset(60);
}

#[test]
fn timer_counts_down() {
    let _s = serial();
    let mut timer = time::Timer::new(1.0);
    assert!(!timer.done());
    assert!(!timer.update_by(0.4));
    near(timer.progress() as f64, 0.4, 1e-6);
    near(timer.remaining() as f64, 0.6, 1e-6);
    assert!(timer.update_by(0.7));
    assert!(timer.done());
    assert!(!timer.update_by(0.1));
    near(timer.progress() as f64, 1.0, 1e-6);
    timer.restart(2.0);
    assert!(!timer.done());
    timer.finish();
    assert!(timer.done());
    assert!(time::Timer::default().done());
}

// ---------------------------------------------------------------- Files

#[test]
fn files_write_and_read_back() {
    let _s = serial();
    let folder = test_folder("Files");
    let file = folder.join("deep").join("inside").join("notes.txt");
    assert!(!files::exists(&file));
    assert!(files::read(&file).is_none());
    assert!(files::write(&file, "line 1\r\nline 2\n"));
    assert!(files::exists(&file));
    assert_eq!(files::read(&file).unwrap(), "line 1\r\nline 2\n");
    assert!(files::write(&file, "replaced"));
    assert_eq!(files::read(&file).unwrap(), "replaced");
    assert!(!files::exists(file.with_extension("txt.tmp")));
    let bytes = vec![0u8, 1, 2, 255, 0, 10];
    assert!(files::write_bytes(folder.join("data.bin"), &bytes));
    assert_eq!(files::read_bytes(folder.join("data.bin")).unwrap(), bytes);
    assert!(files::write(folder.join("empty.txt"), ""));
    assert_eq!(files::read(folder.join("empty.txt")).unwrap(), "");
}

#[test]
fn files_save_path_uses_the_chosen_folder() {
    let _s = serial();
    let folder = test_folder("Saves");
    files::detail::set_save_path(folder.clone());
    assert_eq!(files::save_path("slot1.json"), folder.join("slot1.json"));
    assert!(folder.is_dir());
}

#[test]
fn files_watch_sends_file_changed() {
    let _s = serial();
    let folder = test_folder("Watch");
    assert!(files::write(folder.join("a.txt"), "1"));
    files::watch(&folder);
    let changed = Rc::new(RefCell::new(Vec::<PathBuf>::new()));
    let c = changed.clone();
    let _sub = events::on(move |e: &files::FileChanged| c.borrow_mut().push(e.path.clone()));
    files::detail::update_watches(0.0, true);
    events::flush();
    assert!(changed.borrow().is_empty());
    assert!(files::write(folder.join("sub").join("b.txt"), "new file"));
    let a = std::fs::File::options().write(true).open(folder.join("a.txt")).unwrap();
    let later = std::fs::metadata(folder.join("a.txt")).unwrap().modified().unwrap() + std::time::Duration::from_secs(2);
    a.set_modified(later).unwrap();
    files::detail::update_watches(0.1, false);
    events::flush();
    assert!(changed.borrow().is_empty());
    files::detail::update_watches(0.5, false);
    events::flush();
    assert_eq!(changed.borrow().len(), 2);
    files::unwatch(&folder);
    assert!(files::write(folder.join("c.txt"), "ignored"));
    files::detail::update_watches(0.0, true);
    events::flush();
    assert_eq!(changed.borrow().len(), 2);
}

// ---------------------------------------------------------------- Data

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Difficulty {
    Easy,
    #[default]
    Normal,
    Hard,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Stats {
    health: i32,
    speed: f32,
}
impl Default for Stats {
    fn default() -> Self {
        Self { health: 10, speed: 1.5 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Progress {
    level: i32,
    mode: Difficulty,
    name: String,
    unlocked: Vec<String>,
    checkpoint: Vec2,
    tint: Color,
    best_time: Option<f32>,
    kills: BTreeMap<String, i32>,
    hero: Stats,
    allies: Vec<Stats>,
    finished: bool,
    lives: u8,
}
impl Default for Progress {
    fn default() -> Self {
        Self {
            level: 1,
            mode: Difficulty::Normal,
            name: "player".into(),
            unlocked: Vec::new(),
            checkpoint: Vec2::default(),
            tint: colors::WHITE,
            best_time: None,
            kills: BTreeMap::new(),
            hero: Stats::default(),
            allies: Vec::new(),
            finished: false,
            lives: 3,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Fixed {
    slots: [i32; 3],
    flags: [bool; 2],
    seen: BTreeSet<String>,
}

#[test]
fn data_reads_fields_with_fallbacks() {
    let _s = serial();
    let mut doc = data::parse_document(
        "heroes.json",
        r##"{
  "goblin": {"Health": 7, "Name": "Gob", "Position": [1, 2], "Tint": "#FF0000", "Tags": ["small", "green"]},
  "orc": {"Health": 20}
}"##,
    );
    assert!(doc.ok());
    assert_eq!(doc.name(), "heroes.json");
    assert_eq!(doc.keys(), strings(&["goblin", "orc"]));
    let mut goblin = doc.child("goblin");
    assert!(goblin.has("Health"));
    assert!(!goblin.has("Armor"));
    assert_eq!(goblin.get("Health", 10), 7);
    near(goblin.get("Health", 1.0f32) as f64, 7.0, 1e-6);
    assert_eq!(goblin.get("Armor", 3), 3);
    assert_eq!(goblin.get("Name", "?".to_string()), "Gob");
    assert_eq!(goblin.get("Position", Vec2::default()), vec2(1.0, 2.0));
    assert_eq!(goblin.get("Tint", colors::WHITE), colors::RED);
    assert_eq!(goblin.get("Tags", Vec::<String>::new()), strings(&["small", "green"]));
    let mut missing = doc.child("dragon");
    assert!(!missing.has("Health"));
    assert_eq!(missing.get("Health", 99), 99);
    assert_eq!(doc.child("orc").get("Health", 0), 20);
    assert!(doc.ok());
}

#[test]
fn data_wrong_types_are_errors_with_line() {
    let _s = serial();
    let before = log::problems();
    let doc = data::parse_document("items.json", "{\n  \"sword\": {\n    \"Damage\": \"lots\",\n    \"Weight\": 3\n  }\n}");
    let mut doc = doc;
    let mut sword = doc.child("sword");
    assert_eq!(sword.get("Damage", 5), 5);
    assert!(!doc.ok());
    assert_eq!(log::problems(), before + 1);
    assert_eq!(log::recent(0), "[error] items.json:3: 'sword.Damage' should be a whole number");
    assert_eq!(sword.get("Weight", 0), 3);
    assert_eq!(sword.get("Weight", 0i8), 3i8);
    let mut small = data::parse_document("small.json", r#"{"Value": 300}"#);
    assert_eq!(small.get("Value", 1u8), 1u8);
    assert!(!small.ok());
}

#[test]
fn data_reports_unknown_fields() {
    let _s = serial();
    let before = log::problems();
    {
        let mut doc = data::parse_document("enemy.json", "{\n  \"Health\": 3,\n  \"Speeed\": 2\n}");
        assert_eq!(doc.get("Health", 0), 3);
        near(doc.get("Speed", 1.0f32) as f64, 1.0, 1e-6);
    }
    assert_eq!(log::problems(), before + 1);
    assert_eq!(log::recent(0), "[warn] enemy.json:3: unknown field 'Speeed' (typo?)");
    {
        let _untouched = data::parse_document("x.json", r#"{"A": 1}"#);
        let mut listed = data::parse_document("y.json", r#"{"A": 1, "B": 2}"#);
        listed.keys();
    }
    assert_eq!(log::problems(), before + 1);
}

#[test]
fn data_lists_array_fields() {
    let _s = serial();
    let before = log::problems();
    let mut doc = data::parse_document("waves.json", "{\n  \"Waves\": [{\"Count\": 3}, {\"Count\": 5}],\n  \"Boss\": 7\n}");
    let mut waves = doc.list("Waves");
    assert_eq!(waves.len(), 2);
    assert_eq!(waves[1].get("Count", 0), 5);
    waves[0].get("Count", 0);
    assert!(doc.list("Extra").is_empty());
    assert!(doc.ok());
    assert!(doc.list("Boss").is_empty());
    assert!(!doc.ok());
    assert_eq!(log::problems(), before + 1);
    assert_eq!(log::recent(0), "[error] waves.json:3: 'Boss' should be an array [...]");
}

#[test]
fn data_broken_json_gives_a_line() {
    let _s = serial();
    let before = log::problems();
    let mut doc = data::parse_document("broken.json", "{\n  \"A\": 1,\n  \"B\": \n}");
    assert!(!doc.ok());
    assert_eq!(doc.get("A", 5), 5);
    assert_eq!(log::problems(), before + 1);
    assert!(log::recent(0).starts_with("[error] broken.json:4: broken JSON"), "{}", log::recent(0));
}

#[test]
fn data_structs_round_trip() {
    let _s = serial();
    let saved = Progress {
        level: 7,
        mode: Difficulty::Hard,
        name: "Ñenjis \"quoted\"".into(),
        unlocked: strings(&["axe", "bow"]),
        checkpoint: vec2(120.5, -3.0),
        tint: Color::hex(0x336699),
        best_time: Some(41.1),
        kills: [("goblin".to_string(), 12), ("orc".to_string(), 3)].into(),
        hero: Stats { health: 25, speed: 0.1 },
        allies: vec![Stats { health: 1, speed: 2.0 }, Stats { health: 3, speed: 4.0 }],
        finished: true,
        lives: 9,
    };
    let json = data::to_json(&saved);
    assert!(json.contains("\"Speed\": 0.1"), "{json}");
    assert!(json.contains("\"Checkpoint\": [120.5, -3.0]"), "{json}");
    assert!(json.contains("\"Tint\": \"#336699FF\""), "{json}");
    let loaded: Progress = data::from_json(&json).unwrap();
    assert_eq!(loaded, saved);
    assert_eq!(data::to_json(&loaded), json);
}

#[test]
fn data_arrays_and_sets_round_trip() {
    let _s = serial();
    let saved = Fixed { slots: [4, 5, 6], flags: [true, false], seen: ["reveal".to_string(), "intro".to_string()].into() };
    let json = data::to_json(&saved);
    assert!(json.contains("\"Seen\": [\"intro\", \"reveal\"]"), "{json}");
    assert_eq!(data::from_json::<Fixed>(&json).unwrap(), saved);
    // Unlike C++, serde wants fixed arrays complete: a shorter or longer one is an error, not a partial read.
    assert!(data::from_json::<Fixed>(r#"{"Slots": [9]}"#).is_none());
}

#[test]
fn data_missing_fields_keep_defaults() {
    let _s = serial();
    let old: Progress = data::from_json(r#"{"Level": 4, "BestTime": null}"#).unwrap();
    assert_eq!(old.level, 4);
    assert_eq!(old.name, "player");
    assert!(old.best_time.is_none());
    assert_eq!(old.hero.speed, 1.5);
    assert!(data::from_json::<Progress>("[1, 2]").is_none());
}

#[test]
fn data_save_and_load_files() {
    let _s = serial();
    let folder = test_folder("DataSaves");
    files::detail::set_save_path(folder.clone());
    assert!(data::load::<Progress>("progress.json").is_none());
    let progress = Progress { level: 12, ..Default::default() };
    assert!(data::save("progress.json", &progress));
    assert!(files::exists(folder.join("progress.json")));
    assert_eq!(data::load::<Progress>("progress.json").unwrap_or_default().level, 12);
    let before = log::problems();
    let missing = data::open(folder.join("nope.json"));
    assert!(!missing.ok());
    assert_eq!(log::problems(), before + 1);
}

// ---------------------------------------------------------------- Services

thread_local! {
    static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}
fn call(text: &str) {
    CALLS.with(|c| c.borrow_mut().push(text.to_string()));
}
fn calls() -> Vec<String> {
    CALLS.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

struct Score {
    points: i32,
}
impl services::Service for Score {
    fn start(&mut self) {
        call("Score.Start");
    }
    fn update(&mut self) {
        call("Score.Update");
    }
    fn stop(&mut self) {
        call("Score.Stop");
    }
}
struct Jukebox;
impl services::Service for Jukebox {
    fn start(&mut self) {
        call("Jukebox.Start");
    }
    fn update(&mut self) {
        call("Jukebox.Update");
    }
    fn stop(&mut self) {
        call("Jukebox.Stop");
    }
}
struct OneShot;
impl services::Service for OneShot {
    fn update(&mut self) {
        call("OneShot.Update");
        services::remove::<OneShot>();
    }
    fn stop(&mut self) {
        call("OneShot.Stop");
    }
}

#[test]
fn services_add_starts_and_get_finds() {
    let _s = serial();
    let score = services::add(Score { points: 5 });
    assert_eq!(score.borrow().points, 5);
    assert_eq!(calls(), strings(&["Score.Start"]));
    assert!(Rc::ptr_eq(&services::get::<Score>(), &score));
    assert!(services::has::<Score>());
    assert!(!services::has::<Jukebox>());
    assert!(services::find::<Jukebox>().is_none());
    services::with(|s: &mut Score| s.points += 1);
    assert_eq!(score.borrow().points, 6);
    services::stop_all();
}

#[test]
fn services_update_in_order_and_stop_in_reverse() {
    let _s = serial();
    services::add(Score { points: 0 });
    services::add(Jukebox);
    calls();
    services::update_all();
    assert_eq!(calls(), strings(&["Score.Update", "Jukebox.Update"]));
    services::stop_all();
    assert_eq!(calls(), strings(&["Jukebox.Stop", "Score.Stop"]));
    assert_eq!(services::count(), 0);
    assert!(!services::has::<Score>());
}

#[test]
fn services_remove_stops_it() {
    let _s = serial();
    services::add(Score { points: 0 });
    services::add(Jukebox);
    calls();
    assert!(services::remove::<Score>());
    assert_eq!(calls(), strings(&["Score.Stop"]));
    assert!(!services::remove::<Score>());
    assert!(!services::has::<Score>());
    services::add(Score { points: 0 });
    assert!(services::has::<Score>());
    services::stop_all();
}

#[test]
fn services_removed_while_updating_do_not_break_the_loop() {
    let _s = serial();
    services::add(OneShot);
    services::add(Jukebox);
    calls();
    services::update_all();
    assert_eq!(calls(), strings(&["OneShot.Update", "OneShot.Stop", "Jukebox.Update"]));
    assert_eq!(services::count(), 1);
    services::update_all();
    assert_eq!(calls(), strings(&["Jukebox.Update"]));
    services::stop_all();
}

// ---------------------------------------------------------------- Tasks

const STEP: f32 = 1.0 / 60.0;

fn ticks(list: &TaskList, n: i32) {
    for _ in 0..n {
        list.update(STEP);
    }
}
fn counter() -> (Rc<Cell<i32>>, impl FnMut() + 'static) {
    let c = Rc::new(Cell::new(0));
    let inner = c.clone();
    (c, move || inner.set(inner.get() + 1))
}
fn pusher<T: Clone + 'static>(log: &Rc<RefCell<Vec<T>>>, value: T) -> impl FnMut() + 'static {
    let log = log.clone();
    move || log.borrow_mut().push(value.clone())
}

#[test]
fn tasks_wait_then_run_at_the_exact_tick() {
    let _s = serial();
    let list = TaskList::new();
    let (fired, bump) = counter();
    let task = list.run(Sequence::new().wait(1.0).run(bump));
    ticks(&list, 59);
    assert_eq!(fired.get(), 0);
    assert!(!task.done());
    ticks(&list, 1);
    assert_eq!(fired.get(), 1);
    assert!(task.done());
    assert_eq!(list.count(), 0);
}

#[test]
fn tasks_leftover_time_passes_to_the_next_step() {
    let _s = serial();
    let list = TaskList::new();
    let (fired, bump) = counter();
    list.run(Sequence::new().wait(0.25).wait(0.25).wait(0.5).run(bump));
    ticks(&list, 59);
    assert_eq!(fired.get(), 0);
    ticks(&list, 1);
    assert_eq!(fired.get(), 1);
    let order = Rc::new(RefCell::new(Vec::new()));
    list.run(Sequence::new().wait(0.1).run(pusher(&order, 1)).wait(0.1).run(pusher(&order, 2)));
    list.update(0.5);
    assert_eq!(*order.borrow(), vec![1, 2]);
}

#[test]
fn tasks_run_steps_in_the_same_update() {
    let _s = serial();
    let list = TaskList::new();
    let order = Rc::new(RefCell::new(Vec::new()));
    list.run(Sequence::new().run(pusher(&order, 1)).run(pusher(&order, 2)).wait(STEP).run(pusher(&order, 3)));
    list.update(0.0);
    assert_eq!(*order.borrow(), vec![1, 2]);
    list.update(STEP);
    assert_eq!(*order.borrow(), vec![1, 2, 3]);
}

#[test]
fn tasks_wait_until() {
    let _s = serial();
    let list = TaskList::new();
    let ready = shared(false);
    let (fired, bump) = counter();
    let r = ready.clone();
    list.run(Sequence::new().wait_until(move || r.get()).run(bump));
    ticks(&list, 10);
    assert_eq!(fired.get(), 0);
    ready.set(true);
    ticks(&list, 1);
    assert_eq!(fired.get(), 1);
}

#[test]
fn tasks_tween_from_current_value() {
    let _s = serial();
    let list = TaskList::new();
    let x = shared(10.0f32);
    let position = shared(Vec2::default());
    list.run(Sequence::new().tween(&x, 20.0, 1.0, ease::linear).tween(&position, vec2(6.0, 3.0), 0.5, ease::linear));
    x.set(0.0);
    ticks(&list, 30);
    near(x.get() as f64, 10.0, 1e-4);
    ticks(&list, 30);
    near(x.get() as f64, 20.0, 1e-6);
    ticks(&list, 15);
    near(position.get().x as f64, 3.0, 1e-4);
    near(position.get().y as f64, 1.5, 1e-4);
    ticks(&list, 15);
    near(position.get().x as f64, 6.0, 1e-6);
    assert_eq!(list.count(), 0);
}

#[test]
fn tasks_parallel_waits_for_all() {
    let _s = serial();
    let list = TaskList::new();
    let order = Rc::new(RefCell::new(Vec::new()));
    list.run(
        Sequence::new()
            .parallel([
                Sequence::new().wait(0.5).run(pusher(&order, "short")),
                Sequence::new().wait(1.0).run(pusher(&order, "long")),
            ])
            .run(pusher(&order, "after")),
    );
    ticks(&list, 30);
    assert_eq!(*order.borrow(), vec!["short"]);
    ticks(&list, 30);
    assert_eq!(*order.borrow(), vec!["short", "long", "after"]);
}

#[test]
fn tasks_repeat() {
    let _s = serial();
    let list = TaskList::new();
    let (beats, beat) = counter();
    let (done, finish) = counter();
    list.run(Sequence::new().wait(0.5).run(beat).repeat(3).run(finish));
    ticks(&list, 89);
    assert_eq!(beats.get(), 2);
    ticks(&list, 1);
    assert_eq!(beats.get(), 3);
    assert_eq!(done.get(), 1);
    ticks(&list, 60);
    assert_eq!(beats.get(), 3);
}

#[test]
fn tasks_repeat_forever_until_cancelled() {
    let _s = serial();
    let list = TaskList::new();
    let (beats, beat) = counter();
    let (instant, spin_once) = counter();
    let task = list.run(Sequence::new().wait(0.25).run(beat).repeat(0));
    let spin = list.run(Sequence::new().run(spin_once).repeat(0));
    ticks(&list, 60);
    assert_eq!(beats.get(), 4);
    assert_eq!(instant.get(), 60);
    task.cancel();
    spin.cancel();
    ticks(&list, 60);
    assert_eq!(beats.get(), 4);
    assert!(task.done());
    assert_eq!(list.count(), 0);
}

#[test]
fn tasks_cancel_from_its_own_step() {
    let _s = serial();
    let list = TaskList::new();
    let me: Rc<RefCell<Task>> = Rc::default();
    let (after, bump) = counter();
    let m = me.clone();
    *me.borrow_mut() = list.run(Sequence::new().run(move || m.borrow().cancel()).run(bump));
    ticks(&list, 1);
    assert_eq!(after.get(), 0);
    assert!(me.borrow().done());
}

#[test]
fn tasks_sequence_can_run_twice_with_its_own_state() {
    let _s = serial();
    let list = TaskList::new();
    let (count, bump) = counter();
    let blink = Sequence::new().wait(0.5).run(bump);
    list.run(blink.clone());
    ticks(&list, 15);
    list.run(blink);
    ticks(&list, 15);
    assert_eq!(count.get(), 1);
    ticks(&list, 15);
    assert_eq!(count.get(), 2);
}

#[test]
fn tasks_started_during_update_begin_next_time() {
    let _s = serial();
    let list = Rc::new(TaskList::new());
    let (inner, bump) = counter();
    let bump = Rc::new(RefCell::new(bump));
    let l = list.clone();
    list.run(Sequence::new().run(move || {
        let b = bump.clone();
        l.run(Sequence::new().run(move || (b.borrow_mut())()));
    }));
    list.update(STEP);
    assert_eq!(inner.get(), 0);
    list.update(STEP);
    assert_eq!(inner.get(), 1);
}

#[test]
fn tasks_clear_cancels_all() {
    let _s = serial();
    let list = TaskList::new();
    let a = list.run(Sequence::new().wait(1.0));
    let b = list.run(Sequence::new().wait(2.0));
    assert_eq!(list.count(), 2);
    list.clear();
    assert!(a.done());
    assert!(b.done());
    assert_eq!(list.count(), 0);
    assert!(Task::default().done());
}

#[test]
fn tasks_global_run() {
    let _s = serial();
    tasks::cancel_all();
    let task = tasks::run(Sequence::new().wait(1.0));
    assert_eq!(tasks::count(), 1);
    tasks::cancel_all();
    assert!(task.done());
    assert_eq!(tasks::count(), 0);
}

// ---------------------------------------------------------------- Settings

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct MySettings {
    #[serde(flatten)]
    base: Settings,
    show_timer: bool,
    difficulty: i32,
}
bitmotor_core::game_settings!(MySettings, base);

fn fresh(name: &str) -> PathBuf {
    let folder = test_folder(name);
    files::detail::set_save_path(folder.clone());
    settings::detail::forget();
    settings::detail::set_defaults(false, true);
    folder
}

#[test]
fn game_settings_write_the_base_first() {
    let _s = serial();
    let mut mine = MySettings { difficulty: 1, ..Default::default() };
    mine.base.music_volume = 0.5;
    mine.show_timer = true;
    let json = data::to_json(&mine);
    assert!(json.contains("\"MusicVolume\": 0.5"), "{json}");
    assert!(json.contains("\"ShowTimer\": true"), "{json}");
    assert!(json.contains("\"VSync\": true"), "{json}");
    assert!(json.find("MasterVolume") < json.find("ShowTimer"));
    let back: MySettings = data::from_json(&json).unwrap();
    assert_eq!(back.base.music_volume, 0.5);
    assert!(back.show_timer);
}

#[test]
fn settings_defaults_come_from_config() {
    let _s = serial();
    fresh("SettingsDefaults");
    settings::detail::set_defaults(true, false);
    settings::detail::preload();
    assert!(settings::get().fullscreen);
    assert!(!settings::get().v_sync);
    assert_eq!(settings::get().master_volume, 1.0);
    settings::detail::forget();
}

#[test]
fn settings_adopt_reads_the_games_own_fields() {
    let _s = serial();
    let folder = fresh("SettingsAdopt");
    settings::adopt::<MySettings>();
    settings::with(|s: &mut MySettings| {
        s.difficulty = 3;
        s.base.sound_volume = 0.25;
    });
    assert_eq!(settings::get().sound_volume, 0.25);
    assert!(settings::save());
    assert!(files::exists(folder.join("settings.json")));
    settings::detail::forget();
    let before = log::problems();
    settings::detail::preload();
    assert_eq!(settings::get().sound_volume, 0.25);
    assert_eq!(log::problems(), before);
    settings::adopt::<MySettings>();
    settings::with(|s: &mut MySettings| {
        assert_eq!(s.difficulty, 3);
        assert_eq!(s.base.sound_volume, 0.25);
    });
    assert_eq!(log::problems(), before);
    settings::detail::forget();
}

#[test]
fn settings_apply_corrects_values() {
    let _s = serial();
    fresh("SettingsApply");
    settings::edit(|s| {
        s.master_volume = 3.0;
        s.vibration = -1.0;
        s.text_scale = 0.0;
        s.fullscreen = true;
    });
    settings::apply();
    let s = settings::get();
    assert_eq!(s.master_volume, 1.0);
    assert_eq!(s.vibration, 0.0);
    assert_eq!(s.text_scale, 0.5);
    assert!(s.fullscreen);
    settings::detail::set_window_flags(false, false);
    assert!(!settings::get().fullscreen);
    assert!(!settings::get().v_sync);
    settings::detail::forget();
}

#[test]
fn settings_reset_keeps_the_type() {
    let _s = serial();
    fresh("SettingsReset");
    settings::detail::set_defaults(true, true);
    settings::adopt::<MySettings>();
    settings::with(|s: &mut MySettings| {
        s.difficulty = 5;
        s.base.fullscreen = false;
        s.base.language = "es".into();
    });
    settings::reset();
    settings::with(|s: &mut MySettings| {
        assert_eq!(s.difficulty, 0);
        assert!(s.base.fullscreen);
        assert!(s.base.language.is_empty());
    });
    settings::detail::forget();
}

// ---------------------------------------------------------------- Scenes

use scenes::{Manager, Managers, Scene, SceneChanged, SceneContext, Side, Transition};

fn scene_tick() {
    time::begin_update();
    scenes::detail::update();
}
fn scene_ticks(n: i32) {
    for _ in 0..n {
        scene_tick();
    }
}
fn scenes_clean() {
    scenes::detail::shutdown();
    time::reset(60);
    calls();
}

#[derive(Default)]
struct Physics {
    steps: i32,
}
impl Manager for Physics {
    fn start(&mut self, _: &Managers) {
        call("Physics.Start");
    }
    fn update(&mut self, _: &Managers) {
        self.steps += 1;
        call("Physics.Update");
    }
    fn draw(&mut self, _: &Managers) {
        call("Physics.Draw");
    }
    fn stop(&mut self, _: &Managers) {
        call("Physics.Stop");
    }
}
struct Enemies {
    seen_steps: i32,
}
impl Manager for Enemies {
    fn start(&mut self, m: &Managers) {
        call("Enemies.Start");
        self.seen_steps = m.get::<Physics>().steps;
    }
    fn update(&mut self, _: &Managers) {
        call("Enemies.Update");
    }
    fn stop(&mut self, _: &Managers) {
        call("Enemies.Stop");
    }
}
struct Unused;
impl Manager for Unused {}

struct Named {
    name: &'static str,
    update_below: bool,
    draw_below: bool,
    managers: bool,
}
fn named(name: &'static str) -> Named {
    Named { name, update_below: false, draw_below: false, managers: false }
}
impl Scene for Named {
    fn init(&mut self, s: &mut SceneContext) {
        s.update_below = self.update_below;
        s.draw_below = self.draw_below;
        if self.managers {
            s.add(Physics::default());
            s.add(Enemies { seen_steps: -1 });
        }
    }
    fn enter(&mut self, _: &mut SceneContext) {
        call(&format!("{}.Enter", self.name));
    }
    fn exit(&mut self, _: &mut SceneContext) {
        call(&format!("{}.Exit", self.name));
    }
    fn resume(&mut self, _: &mut SceneContext) {
        call(&format!("{}.Resume", self.name));
    }
    fn update(&mut self, _: &mut SceneContext) {
        call(&format!("{}.Update", self.name));
    }
    fn draw(&mut self, _: &mut SceneContext) {
        call(&format!("{}.Draw", self.name));
    }
}
fn level() -> Named {
    Named { managers: true, ..named("Level") }
}

#[test]
fn scenes_push_enters_at_the_end_of_the_update() {
    let _s = serial();
    scenes_clean();
    scenes::push(level(), Transition::NONE);
    assert_eq!(scenes::count(), 0);
    assert!(calls().is_empty());
    scenes::detail::apply_changes();
    assert!(scenes::current_is::<Named>());
    assert!(!scenes::current_is::<Unused2>());
    assert_eq!(calls(), strings(&["Physics.Start", "Enemies.Start", "Level.Enter"]));
    scenes::with_current(|_: &mut Named, ctx| {
        assert!(ctx.running());
        assert_eq!(ctx.get::<Enemies>().seen_steps, 0);
    })
    .unwrap();
    scenes_clean();
}
struct Unused2;
impl Scene for Unused2 {}

#[test]
fn scenes_managers_update_and_draw_before_the_scene() {
    let _s = serial();
    scenes_clean();
    scenes::push(level(), Transition::NONE);
    scenes::detail::apply_changes();
    calls();
    scene_tick();
    assert_eq!(calls(), strings(&["Physics.Update", "Enemies.Update", "Level.Update"]));
    scenes::detail::draw();
    assert_eq!(calls(), strings(&["Physics.Draw", "Level.Draw"]));
    scenes::with_current(|_: &mut Named, ctx| ctx.managers.set_active::<Physics>(false));
    scene_tick();
    assert_eq!(calls(), strings(&["Enemies.Update", "Level.Update"]));
    scenes::detail::shutdown();
    assert_eq!(calls(), strings(&["Level.Exit", "Enemies.Stop", "Physics.Stop"]));
    scenes_clean();
}

#[test]
fn scenes_only_the_top_updates_unless_it_asks() {
    let _s = serial();
    scenes_clean();
    scenes::push(named("Game"), Transition::NONE);
    scenes::push(Named { draw_below: true, ..named("Pause") }, Transition::NONE);
    scenes::detail::apply_changes();
    assert_eq!(scenes::count(), 2);
    calls();
    scene_tick();
    assert_eq!(calls(), strings(&["Pause.Update"]));
    scenes::detail::draw();
    assert_eq!(calls(), strings(&["Game.Draw", "Pause.Draw"]));
    scenes::push(Named { update_below: true, ..named("Hud") }, Transition::NONE);
    scene_tick();
    calls();
    scene_tick();
    assert_eq!(calls(), strings(&["Pause.Update", "Hud.Update"]));
    scenes::detail::draw();
    assert_eq!(calls(), strings(&["Hud.Draw"]));
    scenes_clean();
}

#[test]
fn scenes_pop_resumes_and_replace_does_not() {
    let _s = serial();
    scenes_clean();
    scenes::push(named("Game"), Transition::NONE);
    scenes::push(named("Pause"), Transition::NONE);
    scenes::detail::apply_changes();
    calls();
    scenes::pop(Transition::NONE);
    scenes::detail::apply_changes();
    assert_eq!(calls(), strings(&["Pause.Exit", "Game.Resume"]));
    scenes::replace(named("Title"), Transition::NONE);
    scenes::detail::apply_changes();
    assert_eq!(calls(), strings(&["Game.Exit", "Title.Enter"]));
    assert_eq!(scenes::count(), 1);
    scenes::push(named("A"), Transition::NONE);
    scenes::clear(Transition::NONE);
    scenes::detail::apply_changes();
    assert_eq!(calls(), strings(&["A.Enter", "A.Exit", "Title.Exit"]));
    assert_eq!(scenes::count(), 0);
    scenes_clean();
}

struct Switcher;
impl Scene for Switcher {
    fn update(&mut self, _: &mut SceneContext) {
        call("Switcher.Update");
        scenes::replace(named("Next"), Transition::NONE);
        call(if scenes::current_is::<Switcher>() { "still me" } else { "gone" });
    }
    fn exit(&mut self, _: &mut SceneContext) {
        call("Switcher.Exit");
    }
}

#[test]
fn scenes_changes_from_update_wait_for_the_end() {
    let _s = serial();
    scenes_clean();
    scenes::push(Switcher, Transition::NONE);
    scenes::detail::apply_changes();
    calls();
    scene_tick();
    assert_eq!(calls(), strings(&["Switcher.Update", "still me", "Switcher.Exit", "Next.Enter"]));
    scenes_clean();
}

struct Late;
impl Scene for Late {
    fn init(&mut self, s: &mut SceneContext) {
        s.add(Physics::default());
    }
    fn enter(&mut self, s: &mut SceneContext) {
        call("Late.Enter");
        s.add(Enemies { seen_steps: -1 });
    }
}

#[test]
fn scenes_manager_added_later_starts_at_once() {
    let _s = serial();
    scenes_clean();
    scenes::push(Late, Transition::NONE);
    scenes::detail::apply_changes();
    assert_eq!(calls(), strings(&["Physics.Start", "Late.Enter", "Enemies.Start"]));
    scenes::with_current(|_: &mut Late, ctx| {
        assert!(ctx.find::<Enemies>().is_some());
        assert!(ctx.find::<Unused>().is_none());
    })
    .unwrap();
    scenes_clean();
}

#[test]
fn scenes_tasks_pause_with_the_scene_and_end_with_it() {
    let _s = serial();
    scenes_clean();
    scenes::push(named("Game"), Transition::NONE);
    scenes::detail::apply_changes();
    let (beats, beat) = counter();
    let task = scenes::with_current(|_: &mut Named, ctx| ctx.run(Sequence::new().wait(0.5).run(beat).repeat(0))).unwrap();
    scene_ticks(30);
    assert_eq!(beats.get(), 1);
    scenes::push(named("Pause"), Transition::NONE);
    scene_ticks(60);
    assert_eq!(beats.get(), 1);
    scenes::pop(Transition::NONE);
    scene_ticks(1);
    scene_ticks(30);
    assert_eq!(beats.get(), 2);
    scenes::pop(Transition::NONE);
    scene_ticks(1);
    assert!(task.done());
    scenes_clean();
}

#[test]
fn scenes_fade_changes_in_the_middle() {
    let _s = serial();
    scenes_clean();
    scenes::push(named("Title"), Transition::NONE);
    scenes::detail::apply_changes();
    scenes::replace(named("Level"), Transition::fade(1.0, colors::BLACK));
    scene_tick();
    assert!(scenes::in_transition());
    calls();
    scene_ticks(15);
    assert!(calls().is_empty());
    near(scenes::detail::fade() as f64, 0.5, 1e-3);
    scene_ticks(15);
    assert_eq!(calls(), strings(&["Title.Exit", "Level.Enter"]));
    near(scenes::detail::fade() as f64, 1.0, 1e-3);
    scene_ticks(15);
    assert_eq!(calls().len(), 15);
    near(scenes::detail::fade() as f64, 0.5, 1e-3);
    scene_ticks(15);
    assert!(!scenes::in_transition());
    near(scenes::detail::fade() as f64, 0.0, 1e-6);
    scenes_clean();
}

#[test]
fn scenes_changed_event() {
    let _s = serial();
    scenes_clean();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let s = seen.clone();
    let _on = events::on(move |e: &SceneChanged| s.borrow_mut().push(e.count));
    scenes::push(named("A"), Transition::NONE);
    scenes::push(named("B"), Transition::NONE);
    scenes::detail::apply_changes();
    assert_eq!(*seen.borrow(), vec![2]);
    scenes::pop(Transition::NONE);
    scenes::detail::apply_changes();
    assert_eq!(*seen.borrow(), vec![2, 1]);
    scenes_clean();
}

#[test]
fn scenes_wipe_like_a_fade() {
    let _s = serial();
    scenes_clean();
    scenes::push(named("Title"), Transition::NONE);
    scenes::detail::apply_changes();
    scenes::replace(named("Level"), Transition::wipe(1.0, Side::Down, colors::BLACK));
    scene_tick();
    calls();
    scene_ticks(15);
    assert!(calls().is_empty());
    near(scenes::detail::fade() as f64, 0.5, 1e-3);
    let (area, _) = scenes::detail::cover(vec2(100.0, 80.0)).unwrap();
    near(area.height as f64, 40.0, 0.1);
    near(area.y as f64, 0.0, 1e-6);
    scene_ticks(15);
    assert_eq!(calls(), strings(&["Title.Exit", "Level.Enter"]));
    scene_ticks(30);
    assert!(!scenes::in_transition());
    scenes_clean();
}

#[test]
fn scenes_slide_after_one_drawn_frame() {
    let _s = serial();
    scenes_clean();
    scenes::push(named("Title"), Transition::NONE);
    scenes::detail::apply_changes();
    scenes::replace(named("Options"), Transition::slide(0.5, Side::Right));
    scene_tick();
    assert!(scenes::in_transition());
    assert!(!scenes::detail::snapshot_wanted());
    calls();
    scene_ticks(3);
    assert!(calls().is_empty());
    scenes::detail::draw();
    assert!(scenes::detail::snapshot_wanted());
    assert!(scenes::detail::slide().is_none());
    calls();
    scene_tick();
    assert_eq!(calls(), strings(&["Title.Exit", "Options.Enter"]));
    assert!(!scenes::detail::snapshot_wanted());
    near(scenes::detail::fade() as f64, 0.0, 1e-6);
    scene_ticks(15);
    let (progress, towards) = scenes::detail::slide().unwrap();
    near(progress as f64, 0.5, 1e-3);
    assert_eq!(towards, Side::Right);
    scene_ticks(15);
    assert!(!scenes::in_transition());
    assert!(scenes::detail::slide().is_none());
    scenes_clean();
}

// ---------------------------------------------------------------- Input

use input::{Button, Control, InputRecording, Key, MouseButton, PadAxis};

#[derive(Clone, Copy)]
enum Action {
    Left,
    Right,
    Up,
    Down,
    Jump,
    Fire,
}
bitmotor_core::actions!(Action);

fn bind_all() {
    input::detail::reset();
    input::bind(Action::Left, "left", &[Key::A.into(), Key::Left.into(), Button::LeftStickLeft.into()]);
    input::bind(Action::Right, "right", &[Key::D.into(), Key::Right.into(), Button::LeftStickRight.into()]);
    input::bind(Action::Up, "up", &[Key::W.into(), Button::LeftStickUp.into()]);
    input::bind(Action::Down, "down", &[Key::S.into(), Button::LeftStickDown.into()]);
    input::bind(Action::Jump, "jump", &[Key::Space.into(), Button::South.into()]);
    input::bind(Action::Fire, "fire", &[MouseButton::Left.into(), Button::RightTrigger.into()]);
}
use input::detail::tick as input_tick;

#[test]
fn input_pressed_is_seen_by_exactly_one_update() {
    let _s = serial();
    bind_all();
    input::detail::key(Key::Space, true);
    input_tick();
    assert!(input::pressed(Action::Jump));
    assert!(input::down(Action::Jump));
    assert!(input::key_pressed(Key::Space));
    input_tick();
    assert!(!input::pressed(Action::Jump));
    assert!(input::down(Action::Jump));
    input::detail::key(Key::Space, false);
    input_tick();
    assert!(input::released(Action::Jump));
    assert!(!input::down(Action::Jump));
    input_tick();
    assert!(!input::released(Action::Jump));
}

#[test]
fn input_quick_tap_between_updates_is_not_lost() {
    let _s = serial();
    bind_all();
    input::detail::key(Key::Space, true);
    input::detail::key(Key::Space, false);
    input_tick();
    assert!(input::pressed(Action::Jump));
    input_tick();
    assert!(input::released(Action::Jump));
}

#[test]
fn input_any_control_of_an_action_works() {
    let _s = serial();
    bind_all();
    input::detail::pad_button(Button::South, true);
    input_tick();
    assert!(input::pressed(Action::Jump));
    assert!(input::using_gamepad());
    input::detail::mouse_button(MouseButton::Left, true);
    input_tick();
    assert!(input::pressed(Action::Fire));
    assert!(input::mouse_pressed(MouseButton::Left));
    assert!(!input::using_gamepad());
    assert!(!input::pressed(Action::Left));
    assert!(!input::down(42));
}

#[test]
fn input_axes_mix_keys_and_sticks() {
    let _s = serial();
    bind_all();
    input::detail::key(Key::D, true);
    input_tick();
    near(input::axis(Action::Left, Action::Right) as f64, 1.0, 1e-6);
    input::detail::key(Key::W, true);
    input_tick();
    let diagonal = input::axis2(Action::Left, Action::Right, Action::Up, Action::Down);
    near(diagonal.length() as f64, 1.0, 1e-5);
    assert!(diagonal.x > 0.0 && diagonal.y < 0.0);
    input::detail::key(Key::D, false);
    input::detail::key(Key::W, false);
    input::detail::pad_axis(PadAxis::LeftX, -0.6);
    input_tick();
    near(input::axis(Action::Left, Action::Right) as f64, -0.5, 1e-5);
    assert!(input::down(Action::Left));
    input::detail::pad_axis(PadAxis::LeftX, 0.1);
    input_tick();
    near(input::axis(Action::Left, Action::Right) as f64, 0.0, 1e-6);
    assert_eq!(input::left_stick(), Vec2::default());
    input::detail::pad_axis(PadAxis::RightTrigger, 0.7);
    input_tick();
    near(input::strength(Action::Fire) as f64, 0.7, 1e-6);
    assert!(input::pressed(Action::Fire));
}

#[test]
fn input_mouse_and_force() {
    let _s = serial();
    bind_all();
    input::detail::mouse_move(vec2(10.0, 20.0));
    input_tick();
    input::detail::mouse_move(vec2(15.0, 18.0));
    input::detail::mouse_wheel(1.0);
    input::detail::mouse_wheel(2.0);
    input_tick();
    assert_eq!(input::mouse(), vec2(15.0, 18.0));
    assert_eq!(input::mouse_delta(), vec2(5.0, -2.0));
    near(input::mouse_wheel() as f64, 3.0, 1e-6);
    input_tick();
    assert_eq!(input::mouse_delta(), Vec2::default());
    input::force(Action::Jump, true);
    input_tick();
    assert!(input::pressed(Action::Jump));
    input::force(Action::Jump, false);
    input_tick();
    assert!(input::released(Action::Jump));
}

#[test]
fn input_rebind_replaces_the_same_kind_of_control() {
    let _s = serial();
    bind_all();
    input::rebind(Action::Jump);
    assert!(input::is_rebinding());
    input::detail::key(Key::J, true);
    assert!(!input::is_rebinding());
    assert_eq!(input::key_name(Action::Jump), "J");
    assert_eq!(input::button_name(Action::Jump), "Pad South");
    assert_eq!(input::controls(Action::Jump).len(), 2);
    input::rebind(Action::Jump);
    input::detail::pad_axis(PadAxis::LeftTrigger, 0.9);
    assert_eq!(input::button_name(Action::Jump), "Pad Left Trigger");
    input::rebind(Action::Jump);
    input::detail::key(Key::Escape, true);
    assert!(!input::is_rebinding());
    assert_eq!(input::key_name(Action::Jump), "J");
    input::reset_bindings();
    assert_eq!(input::key_name(Action::Jump), "Space");
    assert_eq!(input::key_name(Action::Fire), "Mouse Left");
}

#[test]
fn input_names_round_trip() {
    let _s = serial();
    for &k in &Key::ALL[1..] {
        assert_eq!(Control::from_name(k.name()), Some(Control::Key(k)));
    }
    for &b in &Button::ALL {
        assert_eq!(Control::from_name(b.name()), Some(Control::Button(b)));
    }
    assert_eq!(Control::from_name("Mouse Right"), Some(Control::Mouse(MouseButton::Right)));
    assert_eq!(Control::from_name("Banana"), None);
}

#[test]
fn input_bindings_save_and_load() {
    let _s = serial();
    let folder = test_folder("Controls");
    files::detail::set_save_path(folder.clone());
    bind_all();
    assert!(!input::load_bindings("controls.json"));
    input::rebind(Action::Jump);
    input::detail::key(Key::K, true);
    assert!(input::save_bindings("controls.json"));
    bind_all();
    assert_eq!(input::key_name(Action::Jump), "Space");
    assert!(input::load_bindings("controls.json"));
    assert_eq!(input::key_name(Action::Jump), "K");
    assert_eq!(input::button_name(Action::Jump), "Pad South");
    assert!(files::write(folder.join("controls.json"), r#"{"jump": ["Spacee", "Pad East"], "fire": ["Mouse Right"]}"#));
    let before = log::problems();
    assert!(input::load_bindings("controls.json"));
    assert_eq!(log::problems(), before + 1);
    assert_eq!(input::key_name(Action::Jump), "-");
    assert_eq!(input::button_name(Action::Jump), "Pad East");
    assert_eq!(input::key_name(Action::Fire), "Mouse Right");
}

#[test]
fn input_record_and_replay() {
    let _s = serial();
    bind_all();
    input::start_recording();
    input_tick();
    input::detail::key(Key::Space, true);
    input_tick();
    input_tick();
    input::detail::key(Key::Space, false);
    input::detail::pad_axis(PadAxis::LeftX, 0.6);
    input_tick();
    let recording = input::stop_recording();
    assert!(!input::is_recording());
    assert_eq!(recording.ticks, 4);
    assert_eq!(recording.changes.len(), 3);
    let loaded: InputRecording = data::from_json(&data::to_json(&recording)).unwrap();
    assert_eq!(loaded, recording);
    bind_all();
    input::detail::key(Key::A, true);
    input::replay(&loaded);
    let (mut pressed, mut down) = (Vec::new(), Vec::new());
    for _ in 0..4 {
        input_tick();
        pressed.push(input::pressed(Action::Jump));
        down.push(input::down(Action::Jump));
        assert!(!input::down(Action::Left));
    }
    assert_eq!(pressed, vec![false, true, false, false]);
    assert_eq!(down, vec![false, true, true, false]);
    near(input::axis(Action::Left, Action::Right) as f64, 0.5, 1e-5);
    assert!(input::is_replaying());
    input_tick();
    assert!(!input::is_replaying());
    assert!(input::down(Action::Left));
}
