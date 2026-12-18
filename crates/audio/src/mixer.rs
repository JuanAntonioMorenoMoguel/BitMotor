//! The mixer: sound effects, the music (two slots for the crossfade), the notes of play_note, the buses and
//! the pause filter. Everything here is shared by the main thread and the audio thread behind one lock: the
//! audio thread takes it once per block, the main thread for each call. The audio thread never frees
//! memory: what ends is handed back to the main thread (update) to drop.
use crate::music::SongPosition;
use crate::synth::{self, LowPass};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

pub const MIX_RATE: u32 = 48000;
pub(crate) const MIX_VOICES: usize = 64;
const BLOCK: usize = 256;
pub(crate) const SAMPLE_TIME: f32 = 1.0 / MIX_RATE as f32;
/// Gains move this much of the way to their target each sample (about 10 ms): no clicks when they change.
const GAIN_SMOOTHING: f32 = 0.002;
/// The music's low-pass while paused.
const PAUSED_MUFFLE: f32 = 0.05;
/// play_note at a time.
const NOTE_VOICES: usize = 16;

/// The state of one copy of a synthesized sound while it plays. The function is free to use the phases,
/// filters and noise as it likes.
#[derive(Clone, Debug)]
pub struct Voice {
    /// Seconds since it started, and the sound's duration.
    pub time: f32,
    pub duration: f32,
    /// As given to play.
    pub volume: f32,
    pub pitch: f32,
    pub phase: [f32; 4],
    pub filter: [LowPass; 2],
    pub noise: synth::Noise,
    pub extra: f32,
}

impl Default for Voice {
    fn default() -> Self {
        Self { time: 0.0, duration: 1.0, volume: 1.0, pitch: 1.0, phase: [0.0; 4], filter: [LowPass::default(); 2], noise: synth::Noise::default(), extra: 0.0 }
    }
}

impl Voice {
    /// Advances oscillator `index` (0..3) at `hz` times the voice's pitch, and returns its phase.
    pub fn advance(&mut self, index: usize, hz: f32, dt: f32) -> f32 {
        synth::advance(&mut self.phase[index & 3], hz * self.pitch, dt)
    }
}

/// One sample (-1..1) of a synthesized sound. `u` is time / duration (0..1), `dt` one sample in seconds.
pub type SoundFunction = Box<dyn Fn(&mut Voice, f32, f32) -> f32 + Send + Sync>;

pub(crate) struct SoundData {
    /// Decoded files and baked sounds: stereo, interleaved, at MIX_RATE.
    pub samples: Vec<f32>,
    /// Synthesized sounds.
    pub function: Option<SoundFunction>,
    pub duration: f32,
    pub max_voices: AtomicI32,
}

impl SoundData {
    pub fn frames(&self) -> usize {
        self.samples.len() / 2
    }
}

/// Something that makes music, one block at a time. It runs on the audio thread.
pub(crate) trait MusicSource: Send {
    /// Adds `frames` stereo frames to `out` (interleaved). false once it has nothing more to play.
    fn render(&mut self, out: &mut [f32], frames: usize) -> bool;
    /// For beat and pulse.
    fn bpm(&self) -> f64;
    fn set_bpm(&mut self, bpm: f64);
    /// Songs: the channels muted with music::mute, set by the mixer before each render.
    fn set_muted(&mut self, _muted: u64) {}
    /// Procedural music: music::set_param's values, set by the mixer before each render.
    fn set_params(&mut self, _params: &[f32; 8]) {}
    /// Where the song is, and a channel's peak in the last block.
    fn position(&self) -> SongPosition {
        SongPosition::default()
    }
    fn level(&self, _channel: usize) -> f32 {
        0.0
    }
    /// A single note (play_note): starts its release.
    fn release(&mut self) {}
}

#[derive(Default)]
struct Playing {
    sound: Option<Arc<SoundData>>,
    voice: Voice,
    /// Frames into sound.samples.
    position: f64,
    volume: f32,
    pitch: f32,
    left: f32,
    right: f32,
    order: u64,
}

#[derive(Default)]
struct Slot {
    source: Option<Box<dyn MusicSource>>,
    gain: f32,
    target: f32,
    step: f32,
}

#[derive(Default)]
struct NoteVoice {
    source: Option<Box<dyn MusicSource>>,
    id: i32,
}

pub(crate) struct Mixer {
    voices: Vec<Playing>,
    counter: u64,
    current: Slot,
    old: Slot,
    retired_sounds: Vec<Arc<SoundData>>,
    retired_music: Vec<Box<dyn MusicSource>>,
    pub params: [f32; 8],
    /// Song channels muted with music::mute.
    pub muted: u64,
    notes: Vec<NoteVoice>,
    note_counter: i32,
    /// The volumes (settings times set_volume) and where they are on their way to them.
    master_target: f32,
    music_target: f32,
    sound_target: f32,
    master: f32,
    music_gain: f32,
    sound_gain: f32,
    pub paused: bool,
    muffle: f32,
    muffle_left: LowPass,
    muffle_right: LowPass,
    music_samples: u64,
    /// Mixing without a device: seconds not mixed yet.
    pending: f64,
    /// The game's own bus volumes.
    pub buses: [f32; 3],
    sounds: Vec<f32>,
    music: Vec<f32>,
    scratch: Vec<f32>,
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            voices: (0..MIX_VOICES).map(|_| Playing::default()).collect(),
            counter: 0,
            current: Slot::default(),
            old: Slot::default(),
            retired_sounds: Vec::with_capacity(MIX_VOICES * 2),
            retired_music: Vec::with_capacity(8),
            params: [0.0; 8],
            muted: 0,
            notes: (0..NOTE_VOICES).map(|_| NoteVoice::default()).collect(),
            note_counter: 0,
            master_target: 1.0,
            music_target: 1.0,
            sound_target: 1.0,
            master: 1.0,
            music_gain: 1.0,
            sound_gain: 1.0,
            paused: false,
            muffle: 1.0,
            muffle_left: LowPass::default(),
            muffle_right: LowPass::default(),
            music_samples: 0,
            pending: 0.0,
            buses: [1.0; 3],
            sounds: vec![0.0; 2 * BLOCK],
            music: vec![0.0; 2 * BLOCK],
            scratch: vec![0.0; 2 * BLOCK],
        }
    }
}

static MIXER: LazyLock<Mutex<Mixer>> = LazyLock::new(|| Mutex::new(Mixer::default()));

/// The mixer, locked. A panic on the audio thread must not silence the game for good: the lock is taken
/// back even if it was poisoned.
pub(crate) fn mixer() -> MutexGuard<'static, Mixer> {
    MIXER.lock().unwrap_or_else(|e| e.into_inner())
}

/// Loud mixes are bent smoothly instead of cut: below 0.8 nothing changes.
fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.8 {
        return x;
    }
    (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh()).copysign(x)
}

/// One voice, `frames` frames, added to `out`. false once it has ended.
fn render_voice(v: &mut Playing, out: &mut [f32], frames: usize) -> bool {
    let Some(data) = v.sound.as_ref() else { return false };
    let left = v.volume * v.left;
    let right = v.volume * v.right;
    if let Some(function) = &data.function {
        for i in 0..frames {
            if v.voice.time >= v.voice.duration {
                return false;
            }
            let u = if v.voice.duration > 0.0 { v.voice.time / v.voice.duration } else { 1.0 };
            let s = function(&mut v.voice, u, SAMPLE_TIME);
            let s = if s.is_finite() { s } else { 0.0 };
            v.voice.time += SAMPLE_TIME;
            out[2 * i] += s * left;
            out[2 * i + 1] += s * right;
        }
        return true;
    }
    let count = data.frames();
    let samples = &data.samples;
    for i in 0..frames {
        if v.position >= count as f64 {
            return false;
        }
        let at = v.position as usize;
        let t = (v.position - at as f64) as f32;
        let next = (at + 1).min(count - 1);
        let l = samples[2 * at] + (samples[2 * next] - samples[2 * at]) * t;
        let r = samples[2 * at + 1] + (samples[2 * next + 1] - samples[2 * at + 1]) * t;
        out[2 * i] += l * left;
        out[2 * i + 1] += r * right;
        v.position += v.pitch as f64;
    }
    true
}

/// One music slot into `out`, with its fade. false once it has finished or faded out.
fn render_slot(slot: &mut Slot, scratch: &mut [f32], out: &mut [f32], frames: usize) -> bool {
    let Some(source) = slot.source.as_mut() else { return false };
    scratch[..2 * frames].fill(0.0);
    let alive = source.render(&mut scratch[..2 * frames], frames);
    for i in 0..frames {
        if slot.gain < slot.target {
            slot.gain = slot.target.min(slot.gain + slot.step);
        } else if slot.gain > slot.target {
            slot.gain = slot.target.max(slot.gain - slot.step);
        }
        out[2 * i] += scratch[2 * i] * slot.gain;
        out[2 * i + 1] += scratch[2 * i + 1] * slot.gain;
    }
    alive && !(slot.target <= 0.0 && slot.gain <= 0.0)
}

impl Mixer {
    fn retire_voice(&mut self, index: usize) {
        if let Some(sound) = self.voices[index].sound.take() {
            self.retired_sounds.push(sound);
        }
    }
    fn retire_slot(slot: &mut Slot, retired: &mut Vec<Box<dyn MusicSource>>) {
        if let Some(source) = slot.source.take() {
            retired.push(source);
        }
        *slot = Slot::default();
    }
    fn retire_note(&mut self, index: usize) {
        if let Some(source) = self.notes[index].source.take() {
            self.retired_music.push(source);
        }
        self.notes[index] = NoteVoice::default();
    }

    fn mix_block(&mut self, out: &mut [f32], frames: usize) {
        let mut sounds = std::mem::take(&mut self.sounds);
        let mut music = std::mem::take(&mut self.music);
        let mut scratch = std::mem::take(&mut self.scratch);
        sounds[..2 * frames].fill(0.0);
        music[..2 * frames].fill(0.0);
        for i in 0..self.voices.len() {
            if self.voices[i].sound.is_some() && !render_voice(&mut self.voices[i], &mut sounds, frames) {
                self.retire_voice(i);
            }
        }
        let (muted, params) = (self.muted, self.params);
        for slot in [&mut self.current, &mut self.old] {
            if let Some(source) = slot.source.as_mut() {
                source.set_muted(muted);
                source.set_params(&params);
            }
        }
        if self.current.source.is_some() && !render_slot(&mut self.current, &mut scratch, &mut music, frames) {
            Self::retire_slot(&mut self.current, &mut self.retired_music);
        }
        if self.old.source.is_some() && !render_slot(&mut self.old, &mut scratch, &mut music, frames) {
            Self::retire_slot(&mut self.old, &mut self.retired_music);
        }
        for i in 0..self.notes.len() {
            if let Some(source) = self.notes[i].source.as_mut() {
                if !source.render(&mut music[..2 * frames], frames) {
                    self.retire_note(i);
                }
            }
        }
        self.music_samples += frames as u64;

        let muffle_target = if self.paused { PAUSED_MUFFLE } else { 1.0 };
        for i in 0..frames {
            self.master += (self.master_target - self.master) * GAIN_SMOOTHING;
            self.music_gain += (self.music_target - self.music_gain) * GAIN_SMOOTHING;
            self.sound_gain += (self.sound_target - self.sound_gain) * GAIN_SMOOTHING;
            self.muffle += (muffle_target - self.muffle) * GAIN_SMOOTHING;
            let (mut l, mut r) = (music[2 * i], music[2 * i + 1]);
            // The filter always runs, so that it starts from the right value when the game pauses.
            let fl = self.muffle_left.process(l, self.muffle);
            let fr = self.muffle_right.process(r, self.muffle);
            if self.muffle < 0.999 {
                l = fl;
                r = fr;
            }
            out[2 * i] += soft_clip(self.master * (l * self.music_gain + sounds[2 * i] * self.sound_gain));
            out[2 * i + 1] += soft_clip(self.master * (r * self.music_gain + sounds[2 * i + 1] * self.sound_gain));
        }
        self.sounds = sounds;
        self.music = music;
        self.scratch = scratch;
    }

    /// Adds what is playing to `out` (stereo, interleaved).
    pub fn mix(&mut self, out: &mut [f32], frames: usize) {
        let mut done = 0;
        while done < frames {
            let n = BLOCK.min(frames - done);
            self.mix_block(&mut out[2 * done..2 * (done + n)], n);
            done += n;
        }
    }

    pub fn play_sound(&mut self, sound: &Arc<SoundData>, volume: f32, pitch: f32, pan: f32) {
        // A copy of the same sound to take over when it already has max_voices; otherwise a free one;
        // otherwise the oldest of all.
        let (mut chosen, mut oldest_same, mut oldest) = (None, None::<usize>, None::<usize>);
        let mut same = 0;
        for (i, v) in self.voices.iter().enumerate() {
            let Some(s) = &v.sound else {
                chosen = chosen.or(Some(i));
                continue;
            };
            if Arc::ptr_eq(s, sound) {
                same += 1;
                if oldest_same.is_none_or(|o| v.order < self.voices[o].order) {
                    oldest_same = Some(i);
                }
            }
            if oldest.is_none_or(|o| v.order < self.voices[o].order) {
                oldest = Some(i);
            }
        }
        if same >= sound.max_voices.load(Ordering::Relaxed).max(1) {
            chosen = oldest_same;
        }
        let Some(index) = chosen.or(oldest) else { return };
        self.retire_voice(index);
        self.counter += 1;
        let pan = pan.clamp(-1.0, 1.0);
        let noise = (0x9E3779B9u32 ^ (self.counter as u32).wrapping_mul(2654435761)) | 1;
        self.voices[index] = Playing {
            sound: Some(sound.clone()),
            voice: Voice { duration: sound.duration, volume, pitch, noise: synth::Noise { state: noise }, ..Default::default() },
            position: 0.0,
            volume,
            pitch,
            left: (1.0 - pan).min(1.0),
            right: (1.0 + pan).min(1.0),
            order: self.counter,
        };
    }

    pub fn stop_sound(&mut self, sound: &Arc<SoundData>) {
        for i in 0..self.voices.len() {
            if self.voices[i].sound.as_ref().is_some_and(|s| Arc::ptr_eq(s, sound)) {
                self.retire_voice(i);
            }
        }
    }

    pub fn stop_sounds(&mut self) {
        for i in 0..self.voices.len() {
            self.retire_voice(i);
        }
    }

    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.sound.is_some()).count()
    }

    pub fn play_music(&mut self, source: Option<Box<dyn MusicSource>>, fade: f32) {
        let step = if fade > 0.0 { 1.0 / (fade * MIX_RATE as f32) } else { 1.0 };
        Self::retire_slot(&mut self.old, &mut self.retired_music);
        if self.current.source.is_some() {
            if fade > 0.0 {
                self.old = std::mem::take(&mut self.current);
                self.old.target = 0.0;
                self.old.step = step;
            }
            Self::retire_slot(&mut self.current, &mut self.retired_music);
        }
        let Some(source) = source else { return };
        self.current = Slot { source: Some(source), gain: if fade > 0.0 { 0.0 } else { 1.0 }, target: 1.0, step };
        self.music_samples = 0;
    }

    pub fn music_playing(&self) -> bool {
        self.current.source.is_some()
    }

    pub fn current_music(&mut self) -> Option<&mut Box<dyn MusicSource>> {
        self.current.source.as_mut()
    }

    pub fn beat(&self) -> f64 {
        self.current.source.as_ref().map_or(0.0, |s| self.music_samples as f64 / MIX_RATE as f64 * s.bpm() / 60.0)
    }

    pub fn play_note(&mut self, source: Box<dyn MusicSource>) -> i32 {
        // A free voice, or the oldest.
        let index = self
            .notes
            .iter()
            .position(|n| n.source.is_none())
            .unwrap_or_else(|| self.notes.iter().enumerate().min_by_key(|(_, n)| n.id).map_or(0, |(i, _)| i));
        self.retire_note(index);
        self.note_counter += 1;
        self.notes[index] = NoteVoice { source: Some(source), id: self.note_counter };
        self.note_counter
    }

    pub fn release_note(&mut self, id: Option<i32>) {
        for note in &mut self.notes {
            if let Some(source) = note.source.as_mut() {
                if id.is_none_or(|id| note.id == id) {
                    source.release();
                }
            }
        }
    }

    /// Main thread, once per frame: the volumes and, without a device, mixing `real_dt` seconds in silence so
    /// that sounds end and the beat advances. Returns what ended, to drop outside the lock.
    fn update(&mut self, real_dt: f64, device: bool, settings: (f32, f32, f32)) -> (Vec<Arc<SoundData>>, Vec<Box<dyn MusicSource>>) {
        self.master_target = (settings.0 * self.buses[0]).max(0.0);
        self.music_target = (settings.1 * self.buses[1]).max(0.0);
        self.sound_target = (settings.2 * self.buses[2]).max(0.0);
        if !device {
            // In silence, at the speed of real time (at most a quarter of a second each frame).
            self.pending = (self.pending + real_dt.max(0.0)).min(0.25);
            let frames = (self.pending * MIX_RATE as f64) as usize;
            self.pending -= frames as f64 / MIX_RATE as f64;
            if frames > 0 {
                let mut discard = vec![0.0; frames * 2];
                self.mix(&mut discard, frames);
            }
        }
        (std::mem::replace(&mut self.retired_sounds, Vec::with_capacity(MIX_VOICES * 2)), std::mem::replace(&mut self.retired_music, Vec::with_capacity(8)))
    }
}

/// Main thread, once per frame (the audio module does it).
pub(crate) fn update(real_dt: f64) {
    let s = bitmotor_core::settings::get();
    let device = crate::device::open();
    let retired = mixer().update(real_dt, device, (s.master_volume, s.music_volume, s.sound_volume));
    drop(retired); // freed here, outside the lock
}

/// Forgets every sound, the music and the volumes (tests).
pub(crate) fn reset() {
    let old = std::mem::take(&mut *mixer());
    drop(old);
}
