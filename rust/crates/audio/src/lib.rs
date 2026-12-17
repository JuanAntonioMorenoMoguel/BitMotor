//! BitMotor's audio: sound effects (files or synthesized), music (WAV, FLAC, MP3, OGG streamed, .bitmusic
//! songs played by the synthesizer, or procedural), the buses and the pause muffle.
//!     bitmotor_audio::install();                     // before bitmotor_core::run
//!     let coin = Sound::load("sounds/coin.wav", 8);
//!     coin.play(1.0, 1.0, 0.0);
//!     music::play("music/level1.bitmusic", 0.5, true);
//! Without an audio device (or the "device" feature) everything plays in silence, and nothing else changes.
mod decode;
mod device;
mod effects;
mod mixer;
pub mod music;
pub mod song;
mod sound;
pub mod synth;

pub use mixer::{SoundFunction, Voice};
pub use music::{MusicState, SongPosition};
pub use song::{
    note_name, parse_note, EffectControl, Instrument, NoteEffect, NoteEntry, NoteKind, Pattern, Song, SongDelay, SongReverb, SongTrack,
};
pub use sound::{available, is_paused, sample_rate, set_paused, set_volume, stop_sounds, volume, Bus, Sound};

/// The audio in the game loop: opens the device at the start, updates the volumes every frame (and mixes in
/// silence without a device), closes it at the end.
#[cfg(feature = "game")]
pub struct Module;

#[cfg(feature = "game")]
impl bitmotor_core::Module for Module {
    fn start(&mut self) {
        device::start();
    }
    fn frame(&mut self, real_dt: f64) {
        mixer::update(real_dt);
    }
    fn stop(&mut self) {
        device::stop();
        mixer::reset();
    }
}

/// Adds the audio to the game loop (before bitmotor_core::run).
#[cfg(feature = "game")]
pub fn install() {
    bitmotor_core::add_module(Module);
}

/// For tests and tools: the mixer without the game loop.
pub mod detail {
    pub use crate::mixer::MIX_RATE;
    pub const MIX_VOICES: usize = crate::mixer::MIX_VOICES;

    /// Forgets every sound, the music, the volumes and the buses.
    pub fn reset() {
        crate::mixer::reset();
    }
    /// Once per frame without the loop: the volumes, and `real_dt` seconds mixed in silence without a device.
    pub fn update(real_dt: f64) {
        crate::mixer::update(real_dt);
    }
    /// Mixes `frames` frames as the device would and returns them (stereo, interleaved).
    pub fn mix(frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        crate::mixer::mixer().mix(&mut out, frames);
        out
    }
    /// The same into `out` (stereo, interleaved; it adds to what is there).
    pub fn mix_into(out: &mut [f32], frames: usize) {
        crate::mixer::mixer().mix(out, frames);
    }
    pub fn active_voices() -> usize {
        crate::mixer::mixer().active_voices()
    }
    /// Decodes WAV, FLAC, MP3 or OGG into stereo at 48000.
    pub fn decode_audio(bytes: &[u8]) -> Result<Vec<f32>, String> {
        crate::decode::decode_audio(bytes)
    }
    /// The first `seconds` of a song (stereo, interleaved, at 48000), without the mixer.
    pub fn render_song(song: &crate::Song, seconds: f64) -> Vec<f32> {
        crate::song::render_song(song, seconds)
    }
    /// Music rendered by hand, without the mixer.
    pub struct Source(Box<dyn crate::mixer::MusicSource>);

    impl Source {
        /// Adds `frames` stereo frames to `out`. false once it has nothing more to play.
        pub fn render(&mut self, out: &mut [f32], frames: usize) -> bool {
            self.0.render(&mut out[..frames * 2], frames)
        }
        pub fn position(&self) -> crate::SongPosition {
            self.0.position()
        }
        pub fn release(&mut self) {
            self.0.release();
        }
    }

    /// A song from `order` (a position in song.order) and `row`; `passes` through order (-1 forever).
    pub fn song_source(song: &crate::Song, looped: bool, order: i32, row: i32, passes: i32) -> Source {
        Source(Box::new(crate::song::compile(song, looped, order, row, passes)))
    }
    /// One note of an instrument, until it is released and has faded (music::play_note).
    pub fn note_source(instrument: &crate::Instrument, note: f32, volume: f32, song: Option<&crate::Song>) -> Source {
        Source(Box::new(crate::song::note_source(instrument, note, volume, song)))
    }
}
