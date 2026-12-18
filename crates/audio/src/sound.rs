//! Sound effects: from files (WAV, FLAC, MP3 or OGG) or made by a function, sample by sample.
//!     let jump = Sound::load("sounds/jump.wav", 8);              // relative paths: files::asset_path
//!     let blip = Sound::synth(0.12, 5, |v, u, dt| synth::square(v.advance(0, 880.0, dt), 0.5) * synth::fall(u, 1.0) * 0.25);
//!     jump.play(1.0, 1.0, 0.0);
//!     blip.play(0.8, random.range(0.9, 1.1), -0.5);              // volume, pitch, pan (left -1 .. right 1)
//!
//! Each sound plays at most max_voices copies at once (the oldest one stops for a new one), so a hundred
//! coins picked up in one frame do not deafen anyone. Everything is mixed on the audio thread: synthesized
//! sounds call their function there, so it must only use its Voice (and its own captured constants).
//! The volumes are the settings' master_volume and sound_volume times audio::set_volume. Without an audio
//! device (a server, a CI machine) sounds play in silence, and nothing else changes.
use crate::decode::decode_audio;
use crate::mixer::{mixer, SoundData, Voice, MIX_RATE};
use bitmotor_core::files;
use std::path::Path;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;

/// A sound effect. Cloning it is cheap: the copies are the same sound.
#[derive(Clone, Default)]
pub struct Sound(Option<Arc<SoundData>>);

impl PartialEq for Sound {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl std::fmt::Debug for Sound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Sound({:.3} s)", self.duration())
    }
}

pub(crate) fn asset_file(path: &Path) -> std::path::PathBuf {
    if path.is_absolute() { path.to_path_buf() } else { files::asset_path(path) }
}

fn from_samples(samples: Vec<f32>, max_voices: i32) -> Sound {
    let duration = (samples.len() / 2) as f32 / MIX_RATE as f32;
    Sound(Some(Arc::new(SoundData { samples, function: None, duration, max_voices: AtomicI32::new(max_voices.max(1)) })))
}

impl Sound {
    /// WAV, FLAC, MP3 or OGG Vorbis, decoded once into memory. Empty (and a log error) if it cannot be read.
    pub fn load(path: impl AsRef<Path>, max_voices: i32) -> Sound {
        let path = path.as_ref();
        let Some(bytes) = files::read_bytes(asset_file(path)) else {
            bitmotor_core::error!("Sound {}: cannot read the file", path.display());
            return Sound::default();
        };
        match decode_audio(&bytes) {
            Ok(samples) => from_samples(samples, max_voices),
            Err(error) => {
                bitmotor_core::error!("Sound {}: {error}", path.display());
                Sound::default()
            }
        }
    }

    /// From encoded bytes (any of those formats) already in memory.
    pub fn from_memory(bytes: &[u8], max_voices: i32) -> Sound {
        match decode_audio(bytes) {
            Ok(samples) => from_samples(samples, max_voices),
            Err(error) => {
                bitmotor_core::error!("Sound from memory: {error}");
                Sound::default()
            }
        }
    }

    /// From stereo samples at audio::sample_rate(), interleaved (left, right, left...).
    pub fn from_samples(samples: Vec<f32>, max_voices: i32) -> Sound {
        if samples.len() < 2 {
            return Sound::default();
        }
        from_samples(samples, max_voices)
    }

    /// A sound made by `function`, `duration` seconds long, computed live each time it plays.
    pub fn synth(duration: f32, max_voices: i32, function: impl Fn(&mut Voice, f32, f32) -> f32 + Send + Sync + 'static) -> Sound {
        if duration <= 0.0 || !duration.is_finite() {
            return Sound::default();
        }
        Sound(Some(Arc::new(SoundData { samples: Vec::new(), function: Some(Box::new(function)), duration, max_voices: AtomicI32::new(max_voices.max(1)) })))
    }

    /// The synthesized sound computed once into samples (cheaper to play many times; every copy sounds the
    /// same, and pitch then changes the speed too). A sound from a file is returned as it is.
    pub fn bake(&self) -> Sound {
        let Some(data) = &self.0 else { return Sound::default() };
        let Some(function) = &data.function else { return self.clone() };
        let frames = (data.duration as f64 * MIX_RATE as f64).ceil() as usize;
        let mut voice = Voice { duration: data.duration, ..Default::default() };
        let dt = 1.0 / MIX_RATE as f32;
        let mut samples = vec![0.0; frames * 2];
        for i in 0..frames {
            let u = voice.time / voice.duration;
            let s = function(&mut voice, u, dt);
            voice.time += dt;
            samples[2 * i] = s;
            samples[2 * i + 1] = s;
        }
        Sound(Some(Arc::new(SoundData { samples, function: None, duration: data.duration, max_voices: AtomicI32::new(data.max_voices.load(Ordering::Relaxed)) })))
    }

    /// Plays one copy. Volume 0..1 (more is allowed), pitch 1 normal (2 an octave up, faster), pan -1..1.
    pub fn play(&self, volume: f32, pitch: f32, pan: f32) {
        let Some(data) = &self.0 else { return };
        if !(volume > 0.0) || !(pitch > 0.0) || (data.function.is_none() && data.samples.is_empty()) {
            return;
        }
        mixer().play_sound(data, volume, pitch, if pan.is_finite() { pan } else { 0.0 });
    }

    /// Stops every copy of this sound that is playing.
    pub fn stop(&self) {
        if let Some(data) = &self.0 {
            mixer().stop_sound(data);
        }
    }

    pub fn set_max_voices(&self, voices: i32) {
        if let Some(data) = &self.0 {
            data.max_voices.store(voices.max(1), Ordering::Relaxed);
        }
    }

    pub fn max_voices(&self) -> i32 {
        self.0.as_ref().map_or(0, |d| d.max_voices.load(Ordering::Relaxed))
    }

    /// Seconds.
    pub fn duration(&self) -> f32 {
        self.0.as_ref().map_or(0.0, |d| d.duration)
    }

    /// False for an empty sound (play does nothing).
    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }

    /// The decoded or baked samples (stereo, interleaved; empty for a synthesized sound).
    pub fn samples(&self) -> &[f32] {
        self.0.as_ref().map_or(&[], |d| &d.samples)
    }
}

/// The three volumes: everything, the music, the sound effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bus {
    Master,
    Music,
    Sound,
}

/// The game's own volume of a bus (0..1, default 1), on top of the player's settings: for ducking the music
/// under a dialogue, or muting effects in a cutscene.
pub fn set_volume(bus: Bus, volume: f32) {
    mixer().buses[bus as usize] = if volume.is_finite() { volume.max(0.0) } else { 1.0 };
}

pub fn volume(bus: Bus) -> f32 {
    mixer().buses[bus as usize]
}

/// Paused: the music sounds muffled, as if behind a door (sound effects, like the menu's, still play).
pub fn set_paused(paused: bool) {
    mixer().paused = paused;
}

pub fn is_paused() -> bool {
    mixer().paused
}

/// Stops every sound effect (not the music).
pub fn stop_sounds() {
    mixer().stop_sounds();
}

/// There is an audio device: false means everything plays in silence.
pub fn available() -> bool {
    crate::device::open()
}

/// Samples per second of the mix (48000).
pub fn sample_rate() -> u32 {
    MIX_RATE
}
