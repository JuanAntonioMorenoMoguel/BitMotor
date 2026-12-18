//! 09_Audio: sound effects, music and the volumes.
//! - 1..4 (or the buttons): sound effects made by functions, and one from a file (Assets/chirp.ogg).
//!   Pressed many times, each keeps its own limit of copies at once.
//! - Song: Assets/song.bitmusic, a BitMusic song played by BitMotor's synthesizer.
//!   Procedural: music computed sample by sample; "Danger" changes it as it plays.
//!   Changing music crossfades. The circle bounces on every beat (music::pulse).
//! - The volumes are the player's settings; "Pause" muffles the music, as a pause menu would.
//! Without an audio device everything goes on, in silence. Esc quits.
use bitmotor::audio;
use bitmotor::input::{self, Key};
use bitmotor::prelude::*;
use bitmotor::MusicState;

/// A jump: a square wave sliding up, louder at the start.
fn make_jump() -> Sound {
    Sound::synth(0.18, 5, |v, u, dt| synth::square(v.advance(0, 300.0 + 600.0 * u, dt), 0.25) * synth::fall(u, 2.0) * 0.25)
}

/// A coin: two notes, the second a fifth up.
fn make_coin() -> Sound {
    Sound::synth(0.25, 5, |v, u, dt| {
        let hz = if u < 0.3 { synth::note_to_hz(83.0) } else { synth::note_to_hz(90.0) };
        synth::square(v.advance(0, hz, dt), 0.5) * synth::fall(u, 1.0) * 0.2
    })
}

/// An explosion: noise getting darker as it fades, computed once (bake) since it is long.
fn make_boom() -> Sound {
    Sound::synth(0.8, 5, |v, u, _| {
        let noise = v.noise.next();
        v.filter[0].process(noise, 0.4 * (1.0 - u) + 0.02) * synth::fall(u, 1.5) * 0.8
    })
    .bake()
}

/// Arpeggios over a bass. params[0] is the danger (0..1): faster notes, a brighter filter, hi-hats.
fn arpeggio(m: &mut MusicState, dt: f32) -> f32 {
    const CHORD: [f32; 4] = [0.0, 3.0, 7.0, 10.0];
    let danger = m.params[0];
    let beat = m.beat(110.0);
    let steps = beat * if danger > 0.5 { 8.0 } else { 4.0 };
    let within = (steps - steps.floor()) as f32;
    let step = steps as i32 % 4;
    let note = 57.0 + CHORD[step as usize] + if (beat / 4.0) as i32 % 2 == 1 { 5.0 } else { 0.0 };
    let lead = synth::square(synth::advance(&mut m.memory[0], synth::note_to_hz(note), dt), 0.25) * (-within * 3.0).exp();
    // A one-pole low-pass kept in memory[2]: the danger opens it.
    m.memory[2] += (lead - m.memory[2]) * (0.05 + 0.6 * danger);
    let bass = synth::triangle(synth::advance(&mut m.memory[1], synth::note_to_hz(33.0), dt));
    let halves = beat * 2.0;
    let hat = m.noise.next() * (-((halves - halves.floor()) as f32) * 40.0).exp() * danger;
    m.memory[2] * 0.25 + bass * 0.25 + hat * 0.12
}

struct AudioExample {
    jump: Sound,
    coin: Sound,
    boom: Sound,
    chirp: Sound,
    click: Sound,
    song: Option<Song>,
    danger: f32,
    paused: bool,
    playing: &'static str,
}

impl AudioExample {
    fn play_song(&mut self) {
        let Some(song) = &self.song else { return };
        music::play_song(song, 1.0, true, 0, 0);
        self.playing = "song.bitmusic";
    }
}

impl Game for AudioExample {
    fn start(&mut self) {
        self.jump = make_jump();
        self.coin = make_coin();
        self.boom = make_boom();
        self.chirp = Sound::load("09_Audio/Assets/chirp.ogg", 3);
        self.click = Sound::synth(0.03, 5, |v, u, dt| synth::sine(v.advance(0, 1200.0, dt)) * synth::fall(u, 1.0) * 0.15);
        let click = self.click.clone();
        ui::on_click(move || click.play(1.0, 1.0, 0.0)); // every button and toggle of the UI
        self.song = Song::load("09_Audio/Assets/song.bitmusic");
        if let Some(song) = &self.song {
            bitmotor::info!("song.bitmusic: {} patterns, {:.1} s per pass", song.patterns.len(), song.duration());
            self.play_song();
        }
        if !audio::available() {
            bitmotor::warn!("No audio device: this example plays in silence");
        }
    }

    fn update(&mut self) {
        if input::key_pressed(Key::Escape) {
            bitmotor::quit();
        }
        if input::key_pressed(Key::Num1) {
            self.jump.play(1.0, 1.0, 0.0);
        }
        if input::key_pressed(Key::Num2) {
            self.coin.play(1.0, 1.0, 0.5);
        }
        if input::key_pressed(Key::Num3) {
            self.boom.play(1.0, 1.0, 0.0);
        }
        if input::key_pressed(Key::Num4) {
            self.chirp.play(1.0, 0.9 + 0.2 * (time::frame() % 3) as f32 / 2.0, 0.0);
        }
        music::set_param(0, self.danger);
    }

    fn draw(&mut self) {
        screen::clear(Color::hex(0x10121C));
        let mut s = settings::get();
        let h = 13.0;

        ui::panel(Rect::new(8.0, 8.0, 148.0, 92.0), "Sounds");
        if ui::button(Rect::new(16.0, 20.0, 64.0, h), "1 Jump", true) {
            self.jump.play(1.0, 1.0, 0.0);
        }
        if ui::button(Rect::new(84.0, 20.0, 64.0, h), "2 Coin", true) {
            self.coin.play(1.0, 1.0, 0.5);
        }
        if ui::button(Rect::new(16.0, 36.0, 64.0, h), "3 Boom", true) {
            self.boom.play(1.0, 1.0, 0.0);
        }
        if ui::button(Rect::new(84.0, 36.0, 64.0, h), "4 Chirp", self.chirp.is_some()) {
            self.chirp.play(1.0, 1.0, 0.0);
        }
        ui::tooltip("chirp.ogg, a file");
        let mut changed = ui::slider(Rect::new(16.0, 54.0, 132.0, h), "Master", &mut s.master_volume, 0.0, 1.0, 0.05, true);
        changed |= ui::slider(Rect::new(16.0, 68.0, 132.0, h), "Music", &mut s.music_volume, 0.0, 1.0, 0.05, true);
        changed |= ui::slider(Rect::new(16.0, 82.0, 132.0, h), "Sounds", &mut s.sound_volume, 0.0, 1.0, 0.05, true);
        if changed {
            settings::edit(|settings| *settings = s.clone());
            settings::apply();
        }

        ui::panel(Rect::new(164.0, 8.0, 148.0, 92.0), "Music");
        if ui::button(Rect::new(172.0, 20.0, 64.0, h), "Song", self.song.is_some()) {
            self.play_song();
        }
        if ui::button(Rect::new(240.0, 20.0, 64.0, h), "Procedural", true) {
            music::procedural(arpeggio, 1.0, 110.0);
            self.playing = "procedural";
        }
        if ui::button(Rect::new(172.0, 36.0, 64.0, h), "Stop", true) {
            music::stop(1.0);
            self.playing = "nothing";
        }
        if ui::toggle(Rect::new(240.0, 36.0, 64.0, h), "Pause", &mut self.paused, true) {
            audio::set_paused(self.paused);
        }
        ui::slider(Rect::new(172.0, 54.0, 132.0, h), "Danger", &mut self.danger, 0.0, 1.0, 0.05, true);
        ui::tooltip("music::set_param(0): the procedural music reads it");
        let plain = TextStyle::default();
        text::draw(&format!("Playing: {}", self.playing), vec2(172.0, 72.0), &plain);
        text::draw(&format!("Beat {}", text::number(music::beat().floor(), 0)), vec2(172.0, 84.0), &plain);

        // Something bouncing with the music.
        let pulse = music::pulse();
        ui::circle(vec2(160.0, 140.0), 10.0 + 10.0 * pulse, colors::AMBER.lerp(colors::WHITE, pulse), Layer::Hud, 0.0);
        let hint = if audio::available() { "1-4: sounds   Esc: quit" } else { "No audio device: playing in silence" };
        text::draw(hint, vec2(160.0, 166.0), &TextStyle { color: colors::GRAY, align: Align::Center, ..Default::default() });
    }
}

fn main() {
    bitmotor::set_source_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../examples"));
    let game = AudioExample {
        jump: Sound::default(),
        coin: Sound::default(),
        boom: Sound::default(),
        chirp: Sound::default(),
        click: Sound::default(),
        song: None,
        danger: 0.0,
        paused: false,
        playing: "nothing",
    };
    let config = Config { title: "BitMotor 09 - Audio".into(), width: 320, height: 180, window_width: 1280, window_height: 720, ..Default::default() };
    std::process::exit(bitmotor::run(config, game));
}
