//! Background music, one piece at a time (a new one fades in while the old one fades out):
//!     music::play("music/title.ogg", 0.5, true);          // WAV, FLAC, MP3, OGG (streamed) or a .bitmusic song
//!     music::procedural(|m, dt| { ... sample }, 0.5, 120.0);
//!     music::set_param(0, danger);                          // a procedural function reads it in m.params[0]
//!     music::stop(1.0);                                     // fading out over a second
//!     music::play_song(&song, 0.0, true, 2, 8);             // from order position 2, row 8 (an editor's cursor)
//!     let at = music::position();                           // the row of the song that is sounding
//!     music::mute(3, true);  let level = music::level(0);   // song channels, for an editor's mixer
//!     let id = music::play_note(&song.instruments["bass"], 48.0, 1.0, None);  music::release_note(id);
//!     let beat = music::pulse();                            // 1 on every beat, then falls
//! The volume is the settings' master_volume and music_volume times audio::set_volume(Bus::Music).
use crate::decode::FileSource;
use crate::mixer::{mixer, MusicSource, MIX_RATE, SAMPLE_TIME};
use crate::song::{compile, note_source, Instrument, Song};
use crate::sound::asset_file;
use crate::synth::Noise;
use bitmotor_core::files;
use std::path::Path;

/// Where a song is playing: the position in order (as in the file, counting entries that do not exist) and
/// the row of that pattern that is sounding. order is -1 when no song is playing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SongPosition {
    pub order: i32,
    pub row: i32,
}

impl Default for SongPosition {
    fn default() -> Self {
        Self { order: -1, row: 0 }
    }
}

/// What a procedural music function keeps between samples. It runs on the audio thread.
#[derive(Clone, Debug)]
pub struct MusicState {
    /// Set from the game with music::set_param.
    pub params: [f32; 8],
    /// Free for the function: oscillator phases, counters...
    pub memory: [f32; 16],
    pub noise: Noise,
    /// Samples since this music started, at sample_rate per second.
    pub sample: u64,
    pub sample_rate: f32,
}

impl Default for MusicState {
    fn default() -> Self {
        Self { params: [0.0; 8], memory: [0.0; 16], noise: Noise::default(), sample: 0, sample_rate: MIX_RATE as f32 }
    }
}

impl MusicState {
    pub fn seconds(&self) -> f64 {
        self.sample as f64 / self.sample_rate as f64
    }
    pub fn beat(&self, bpm: f64) -> f64 {
        self.seconds() * bpm / 60.0
    }
}

struct ProceduralSource<F> {
    function: F,
    state: MusicState,
    bpm: f64,
}

impl<F: FnMut(&mut MusicState, f32) -> f32 + Send> MusicSource for ProceduralSource<F> {
    fn render(&mut self, out: &mut [f32], frames: usize) -> bool {
        for i in 0..frames {
            let s = (self.function)(&mut self.state, SAMPLE_TIME);
            let s = if s.is_finite() { s } else { 0.0 };
            self.state.sample += 1;
            out[2 * i] += s;
            out[2 * i + 1] += s;
        }
        true
    }
    fn bpm(&self) -> f64 {
        self.bpm
    }
    fn set_bpm(&mut self, bpm: f64) {
        self.bpm = bpm;
    }
    fn set_params(&mut self, params: &[f32; 8]) {
        self.state.params = *params;
    }
}

/// A file: .bitmusic songs are synthesized, anything else is decoded (WAV, FLAC, MP3, OGG) as it plays.
/// `fade`: seconds of crossfade with what was playing. `looped` false plays it once. false if it cannot be
/// read (logged).
pub fn play(path: impl AsRef<Path>, fade: f32, looped: bool) -> bool {
    let path = path.as_ref();
    let song = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bitmusic"));
    if song {
        let Some(song) = Song::load(path) else { return false };
        play_song(&song, fade, looped, 0, 0);
        return true;
    }
    let Some(bytes) = files::read_bytes(asset_file(path)) else {
        bitmotor_core::error!("Music {}: cannot read the file", path.display());
        return false;
    };
    match FileSource::new(bytes, looped) {
        Ok(source) => {
            mixer().play_music(Some(Box::new(source)), fade);
            true
        }
        Err(error) => {
            bitmotor_core::error!("Music {}: {error}", path.display());
            false
        }
    }
}

/// A song, from a position in its order and a row of that pattern (0, 0 if they are out of range).
pub fn play_song(song: &Song, fade: f32, looped: bool, order: i32, row: i32) {
    let source = compile(song, looped, order, row, -1);
    mixer().play_music(Some(Box::new(source)), fade);
}

/// Music made by a function: one sample (-1..1) each call; `dt` is one sample in seconds. `bpm` is only for
/// beat and pulse.
pub fn procedural(function: impl FnMut(&mut MusicState, f32) -> f32 + Send + 'static, fade: f32, bpm: f64) {
    let source = ProceduralSource { function, state: MusicState::default(), bpm };
    mixer().play_music(Some(Box::new(source)), fade);
}

pub fn stop(fade: f32) {
    mixer().play_music(None, fade);
}

/// Something is playing (and not fading out).
pub fn is_playing() -> bool {
    mixer().music_playing()
}

// ---- for editors: songs played with play_song

/// The row of the song that is sounding now (order -1 when what plays is not a song).
pub fn position() -> SongPosition {
    mixer().current_music().map_or_else(SongPosition::default, |s| s.position())
}

/// Silences a channel of the songs (track N of every pattern is channel N; 0..63) without stopping it: it
/// goes on playing in silence, so unmuting it is seamless. It stays muted for the next songs too.
pub fn mute(channel: usize, muted: bool) {
    if channel >= 64 {
        bitmotor_core::warn!("music::mute: channel {channel} out of 0..63");
        return;
    }
    let mut m = mixer();
    let bit = 1u64 << channel;
    m.muted = if muted { m.muted | bit } else { m.muted & !bit };
}

pub fn muted(channel: usize) -> bool {
    channel < 64 && (mixer().muted >> channel) & 1 != 0
}

/// How loud a channel of the current song is: its peak in the last few milliseconds (0 when muted or silent).
pub fn level(channel: usize) -> f32 {
    let mut m = mixer();
    if channel < 64 && (m.muted >> channel) & 1 != 0 {
        return 0.0;
    }
    m.current_music().map_or(0.0, |s| s.level(channel))
}

/// Plays one note of an instrument at once, over the music and on its bus: to try instruments, or to play
/// them from the keyboard. Up to 16 at a time (a new one takes over the oldest). Returns an id for
/// release_note. A "sample" instrument plays its file from `song`'s samples (without a song it is silent).
/// Notes have no reverb or delay.
pub fn play_note(instrument: &Instrument, note: f32, volume: f32, song: Option<&Song>) -> i32 {
    let source = note_source(instrument, note, volume, song);
    mixer().play_note(Box::new(source))
}

/// Starts the release of a note of play_note.
pub fn release_note(id: i32) {
    mixer().release_note(Some(id));
}

pub fn release_notes() {
    mixer().release_note(None);
}

/// Parameters for procedural music (MusicState::params, 8 of them).
pub fn set_param(index: usize, value: f32) {
    if index >= 8 {
        bitmotor_core::warn!("music::set_param: index {index} out of 0..7");
        return;
    }
    mixer().params[index] = value;
}

pub fn param(index: usize) -> f32 {
    if index >= 8 { 0.0 } else { mixer().params[index] }
}

/// Beats since the current music started, at its tempo: a song's bpm, procedural's bpm, or set_tempo for
/// files (120 by default).
pub fn beat() -> f64 {
    mixer().beat()
}

/// 1 on each beat, falling quickly to 0 before the next.
pub fn pulse() -> f32 {
    let beat = beat();
    if !is_playing() {
        return 0.0;
    }
    (-(beat - beat.floor()) * 6.0).exp() as f32
}

pub fn set_tempo(bpm: f64) {
    if !(bpm > 0.0) {
        return;
    }
    if let Some(source) = mixer().current_music() {
        source.set_bpm(bpm);
    }
}
