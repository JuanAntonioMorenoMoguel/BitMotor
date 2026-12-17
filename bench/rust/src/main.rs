//! BitMotor benchmarks (Rust). The same scenarios, with the same names and sizes, as bench/cpp, so that
//! bench/compare.py can put both side by side.
//!     cargo run --release -p bitmotor-bench                          every scenario
//!     cargo run --release -p bitmotor-bench -- --filter audio        only names that contain "audio"
//!     cargo run --release -p bitmotor-bench -- --reps 15 --out rust.json
//! Run from the repository root (it reads example assets).
use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::Instant;

use bitmotor_audio::{detail as audio, synth, Song, Sound};
use bitmotor_core::math::{ease, noise_1d, vec2, Mat4, Quat, Random, Vec2, Vec3, TAU};
use bitmotor_core::render::model::ModelFile;
use bitmotor_core::render::sprite::{self, detail as sprites};
use bitmotor_core::render::{Layer, ParticleRange, ParticleStyle, Particles, Sprite2D};
use bitmotor_core::scenes::{self, Manager, Managers, Scene, SceneContext, Transition};
use bitmotor_core::services::{self, Service};
use bitmotor_core::tasks::{shared, Sequence, TaskList};
use bitmotor_core::{data, events, time};
use bitmotor_ui::text::{self, detail::bake_ttf, TtfOptions};
use bitmotor_ui::TextStyle;
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------- harness (as bench/cpp/Bench.h)

struct Result {
    name: String,
    ops: f64,
    median: f64,
    p95: f64,
    best: f64,
}

struct Bench {
    reps: usize,
    filter: String,
    results: Vec<Result>,
}

impl Bench {
    /// Runs `body` (which does `ops` operations) once to warm up, then `reps` timed times.
    fn run(&mut self, name: &str, ops: f64, mut body: impl FnMut()) {
        if !self.filter.is_empty() && !name.contains(&self.filter) {
            return;
        }
        body();
        let mut times: Vec<f64> = (0..self.reps)
            .map(|_| {
                let start = Instant::now();
                body();
                start.elapsed().as_nanos() as f64 / ops
            })
            .collect();
        times.sort_by(f64::total_cmp);
        let r = Result {
            name: name.into(),
            ops,
            median: times[times.len() / 2],
            p95: times[(times.len() - 1).min(times.len() * 95 / 100)],
            best: times[0],
        };
        println!("{:<28} {:>14.1} ns/op  (p95 {:.1}, best {:.1})", r.name, r.median, r.p95, r.best);
        self.results.push(r);
    }

    fn write_json(&self, path: &str) -> bool {
        let mut out = format!("{{\n  \"language\": \"rust\",\n  \"reps\": {},\n  \"results\": [\n", self.reps);
        for (i, r) in self.results.iter().enumerate() {
            out += &format!(
                "    {{\"name\": \"{}\", \"ops\": {:.0}, \"median_ns\": {:.3}, \"p95_ns\": {:.3}, \"best_ns\": {:.3}}}{}\n",
                r.name,
                r.ops,
                r.median,
                r.p95,
                r.best,
                if i + 1 < self.results.len() { "," } else { "" }
            );
        }
        out += "  ]\n}\n";
        std::fs::write(path, out).is_ok()
    }
}

fn read(path: &str) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e} (run from the repository root)"))
}

// ---------------------------------------------------------------- data

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Item {
    id: i32,
    name: String,
    weight: f32,
    position: Vec2,
    tags: Vec<i32>,
    rare: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Inventory {
    owner: String,
    gold: i32,
    items: Vec<Item>,
    counters: BTreeMap<String, i32>,
}

fn make_inventory(count: i32) -> Inventory {
    let mut inv = Inventory { owner: "bench".into(), gold: 12345, ..Default::default() };
    for i in 0..count {
        inv.items.push(Item {
            id: i,
            name: format!("item_{i}"),
            weight: i as f32 * 0.25,
            position: vec2(i as f32, -i as f32),
            tags: vec![i % 7, i % 11, i % 13],
            rare: i % 10 == 0,
        });
        if i % 100 == 0 {
            inv.counters.insert(format!("counter_{i}"), i);
        }
    }
    inv
}

// ---------------------------------------------------------------- events / services / scenes

struct Hit {
    damage: i32,
}

#[derive(Default)]
struct Counter {
    value: i32,
}
impl Service for Counter {}

#[derive(Default)]
struct Physics {
    steps: i32,
}
impl Manager for Physics {
    fn update(&mut self, _m: &Managers) {
        self.steps += 1;
    }
}
struct Enemies;
impl Manager for Enemies {
    fn update(&mut self, m: &Managers) {
        m.get::<Physics>().steps += 2;
    }
}
struct Hud;
impl Manager for Hud {}

struct Level;
impl Scene for Level {
    fn init(&mut self, s: &mut SceneContext) {
        s.add(Physics::default());
        s.add(Enemies);
        s.add(Hud);
    }
}

fn math_benches(b: &mut Bench) {
    b.run("math.vec2", 1e7, || {
        let mut v = vec2(1.0, 2.0);
        let mut sum = 0.0;
        for _ in 0..10_000_000 {
            v = (v.rotate(0.001) + vec2(0.5, 0.25)).normalize();
            sum += v.dot(vec2(0.3, 0.7));
        }
        black_box(sum);
    });
    b.run("math.mat4_mul", 1e6, || {
        let mut m = Mat4::IDENTITY;
        let step = Mat4::transform(Vec3::new(1.0, 2.0, 3.0), Quat::from_euler(0.01, 0.02, 0.03), Vec3::splat(1.0));
        let mut p = Vec3::ZERO;
        for _ in 0..1_000_000 {
            m = m * step;
            p = m.transform_point(p) * 0.5;
        }
        black_box(p);
    });
    b.run("math.mat4_inverse", 1e6, || {
        let m = Mat4::perspective(1.0, 16.0 / 9.0, 0.1, 100.0) * Mat4::look_at(Vec3::new(1.0, 2.0, 3.0), Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
        let mut sum = 0.0;
        for i in 0..1_000_000 {
            let inv = black_box(m).inverse();
            sum += inv.transform_point(Vec3::new((i & 7) as f32, 1.0, 2.0)).x;
        }
        black_box(sum);
    });
    b.run("math.random", 1e7, || {
        let mut random = Random::new(42);
        let mut sum = 0.0;
        for _ in 0..10_000_000 {
            sum += random.unit();
        }
        black_box(sum);
    });
    b.run("math.noise", 1e7, || {
        let mut sum = 0.0;
        for i in 0..10_000_000 {
            sum += noise_1d(i as f32 * 0.01, 7);
        }
        black_box(sum);
    });
    b.run("math.ease", 1e7, || {
        let eases: [ease::Function; 5] = [ease::in_out_sine, ease::out_back, ease::out_bounce, ease::in_out_elastic, ease::in_out_cubic];
        let eases = black_box(eases);
        let mut sum = 0.0;
        for i in 0..10_000_000 {
            sum += eases[i % 5]((i % 1000) as f32 * 0.001);
        }
        black_box(sum);
    });
}

fn core_benches(b: &mut Bench) {
    b.run("events.emit", 1e5, || {
        let total = std::rc::Rc::new(std::cell::Cell::new(0));
        let subs: Vec<_> = (0..100)
            .map(|_| {
                let total = total.clone();
                events::on(move |h: &Hit| total.set(total.get() + h.damage))
            })
            .collect();
        for i in 0..100_000 {
            events::emit(&Hit { damage: i & 3 });
        }
        black_box(total.get());
        drop(subs);
    });
    b.run("events.subscribe", 1e5, || {
        let total = std::rc::Rc::new(std::cell::Cell::new(0));
        for _ in 0..100_000 {
            let t = total.clone();
            let s = events::on(move |h: &Hit| t.set(t.get() + h.damage));
            black_box(&s);
        }
        black_box(total.get());
    });
    services::add(Counter::default());
    b.run("services.get", 1e7, || {
        for _ in 0..10_000_000 {
            let c = services::get::<Counter>();
            c.borrow_mut().value += 1;
            black_box(&c);
        }
    });
    services::remove::<Counter>();

    b.run("tasks.tween", 600.0, || {
        let list = TaskList::new();
        let done = shared(0);
        let values: Vec<_> = (0..10_000).map(|_| shared(0.0f32)).collect();
        for v in &values {
            let d = done.clone();
            list.run(
                Sequence::new()
                    .wait(0.1)
                    .tween(v, 100.0, 2.0, ease::out_back)
                    .parallel([Sequence::new().tween(v, 0.0, 1.0, ease::linear), Sequence::new().wait(0.5)])
                    .run(move || d.set(d.get() + 1)),
            );
        }
        for _ in 0..600 {
            list.update(1.0 / 60.0);
        }
        black_box(done.get());
    });

    time::reset(60);
    b.run("scenes.push_pop", 1e4, || {
        for _ in 0..10_000 {
            scenes::push(Level, Transition::NONE);
            scenes::detail::apply_changes();
            time::begin_update();
            scenes::detail::update();
            scenes::pop(Transition::NONE);
            scenes::detail::apply_changes();
        }
    });
    scenes::detail::shutdown();

    let inventory = make_inventory(10_000);
    let json = data::to_json(&inventory);
    b.run("data.to_json", 1e4, || {
        black_box(data::to_json(&inventory));
    });
    b.run("data.from_json", 1e4, || {
        let back: Option<Inventory> = data::from_json(&json);
        black_box(back.map(|b| b.items.len()));
    });
}

fn render_benches(b: &mut Bench) {
    time::reset(60);
    b.run("sprites.build", 1e5, || {
        sprites::reset();
        for i in 0..100_000 {
            sprite::draw(&Sprite2D {
                position: vec2((i % 640) as f32, (i % 360) as f32),
                rotation: i as f32 * 0.01,
                layer: if i % 4 == 0 { Layer::Hud } else { Layer::World },
                depth: (i % 97) as f32,
                ..Default::default()
            });
        }
        black_box(sprites::build());
        sprites::reset();
    });
    b.run("particles.update", 20_000.0 * 300.0, || {
        let mut particles = Particles::new(20_000, 3);
        let style = ParticleStyle {
            life: ParticleRange { min: 4.0, max: 6.0 },
            speed: ParticleRange { min: 20.0, max: 80.0 },
            spread: TAU,
            gravity: vec2(0.0, 30.0),
            drag: 0.5,
            spin: ParticleRange { min: -2.0, max: 2.0 },
            ..Default::default()
        };
        particles.emit(&style, vec2(320.0, 180.0), 20_000);
        for _ in 0..300 {
            time::begin_update();
            particles.update();
        }
        sprites::reset();
        particles.draw();
        black_box(sprites::queued().len());
        sprites::reset();
    });
    let model = String::from_utf8(read("examples/12_3D/Assets/robot.bitmodel")).expect("utf-8");
    b.run("model.parse", 100.0, || {
        for _ in 0..100 {
            black_box(ModelFile::parse(&model, "robot").is_some());
        }
    });
}

fn text_benches(b: &mut Bench) {
    let line = "The quick brown fox jumps over the lazy dog, 0123456789!";
    b.run("text.layout", 1e4, || {
        let mut glyphs = 0;
        for _ in 0..10_000 {
            glyphs += text::layout(line, Vec2::ZERO, &TextStyle::default(), 160.0).len();
        }
        black_box(glyphs);
    });
    let ttf = read("examples/13_Extras/Assets/fonts/PressStart2P.ttf");
    b.run("text.bake_ttf", 20.0, || {
        for _ in 0..20 {
            let baked = bake_ttf(&ttf, &TtfOptions { size: 16.0, ..Default::default() });
            black_box(baked.map(|b| b.glyphs.len()).unwrap_or(0));
        }
    });
}

fn audio_benches(b: &mut Bench) {
    // 64 voices mixed for 10 s at 48 kHz, as the device thread would.
    let tone = Sound::synth(2.0, 64, |v, _, dt| synth::square(synth::advance(&mut v.phase[0], 220.0, dt), 0.5) * 0.1);
    const RATE: usize = 48_000;
    const SECONDS: usize = 10;
    const BLOCK: usize = 512;
    b.run("audio.mix", (RATE * SECONDS) as f64, || {
        audio::reset();
        let mut out = vec![0.0f32; BLOCK * 2];
        let mut f = 0;
        while f < RATE * SECONDS {
            if f % (RATE / 4) < BLOCK {
                for v in 0..16 {
                    tone.play(0.5, 1.0 + v as f32 * 0.01, (v % 3 - 1) as f32 * 0.5);
                }
            }
            out.fill(0.0);
            audio::mix_into(&mut out, BLOCK);
            black_box(out[0]);
            f += BLOCK;
        }
        audio::reset();
    });
    let ogg = read("examples/09_Audio/Assets/chirp.ogg");
    b.run("audio.decode_ogg", 50.0, || {
        for _ in 0..50 {
            black_box(audio::decode_audio(&ogg).map(|s| s.len()).unwrap_or(0));
        }
    });
    let song = Song::parse(&String::from_utf8(read("examples/09_Audio/Assets/song.bitmusic")).expect("utf-8"), "song");
    b.run("audio.song_render", (RATE * 30) as f64, || {
        if let Some(song) = &song {
            black_box(audio::render_song(song, 30.0).len());
        }
    });
}

fn main() {
    let mut bench = Bench { reps: 7, filter: String::new(), results: Vec::new() };
    let mut out = "bench-rust.json".to_string();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match (args[i].as_str(), args.get(i + 1)) {
            ("--filter", Some(v)) => bench.filter = v.clone(),
            ("--reps", Some(v)) => bench.reps = v.parse().unwrap_or(7).max(1),
            ("--out", Some(v)) => out = v.clone(),
            _ => {
                i += 1;
                continue;
            }
        }
        i += 2;
    }
    math_benches(&mut bench);
    core_benches(&mut bench);
    render_benches(&mut bench);
    text_benches(&mut bench);
    audio_benches(&mut bench);
    if !bench.write_json(&out) {
        println!("cannot write {out}");
        std::process::exit(1);
    }
    println!("written {out}");
}
