//! The BitMusic format (.bitmusic): reading, writing and the synthesizer that plays it.
//! docs/BitMusic.md describes the format and the synthesizer exactly; keep both in step.
//!
//! A song for BitMotor's synthesizer, as BitMusic saves it. It is JSON with these structs' fields:
//!     {
//!       "Format": "bitmusic", "Version": 2, "Bpm": 120, "Rows": 4, "Beats": 4, "Volume": 0.8, "Loop": 0,
//!       "Instruments": {"bass": {"Wave": "triangle", "Volume": 0.6, "Decay": 0.2, "Sustain": 0.5}},
//!       "Patterns": {"intro": {"Length": 16, "Tracks": [{"Instrument": "bass", "Notes": ["C2", "", "off"]}]}},
//!       "Order": ["intro", "intro"]
//!     }
//! Each entry of Notes is one row: a note ("C4", "F#3", "Bb2", "60") with an optional ":volume", chords joined
//! by "+", "off" to release, "" (or "---", ".") to keep what plays; after a space, row effects ("vol=0.5",
//! "pan>-1", "cut>2@16", "bend>12").
use crate::decode::decode_audio;
use crate::effects::{Delay, FilterMode, Reverb, StateVariableFilter};
use crate::mixer::{MusicSource, MIX_RATE};
use crate::music::SongPosition;
use crate::sound::asset_file;
use crate::synth::{self, Bitcrush, LowPass, Noise};
use bitmotor_core::{data, files};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

const MAX_CHORD: usize = 8;
const MAX_VOICES: usize = 8;

// ---------------------------------------------------------------- notes

/// What a row effect changes. vol: volume (times, 1 at the start); pan: added to the instrument's Pan; cut:
/// octaves added to the instrument's Cutoff; bend: semitones added to the notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EffectControl {
    #[default]
    Volume,
    Pan,
    Cutoff,
    Bend,
}

/// A row effect: changes one of the track's controls at the row, at once or in a ramp.
///     "vol=0.5" {Volume, 0.5};  "cut>-2" {Cutoff, -2, ramp over 1 row};  "bend>12@8" {Bend, 12, ramp, 8 rows}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteEffect {
    pub target: EffectControl,
    pub value: f32,
    /// false: the value is set when the row starts; true: it moves there linearly over `rows` rows.
    pub ramp: bool,
    pub rows: f32,
}

impl Default for NoteEffect {
    fn default() -> Self {
        Self { target: EffectControl::Volume, value: 0.0, ramp: false, rows: 1.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NoteKind {
    #[default]
    Keep,
    On,
    Off,
}

/// One entry of a track's Notes, read as the synthesizer reads it:
///     NoteEntry::parse("C4:0.5") -> {On, 60, 0.5};  NoteEntry::parse("off") -> {Off}
///     NoteEntry::parse("C4+E4+G4 vol>0") -> {On, 60, 1, chord [64, 67], effects [{Volume, 0, ramp}]}
#[derive(Clone, Debug, PartialEq)]
pub struct NoteEntry {
    pub kind: NoteKind,
    /// For On: the MIDI note (60 is C4) and its volume.
    pub note: f32,
    pub volume: f32,
    /// For On: the other notes of a chord, played with `note` (up to 7 more).
    pub chord: Vec<f32>,
    /// The row's effects (any kind of entry can have them: "vol>0" alone fades what is playing).
    pub effects: Vec<NoteEffect>,
}

impl Default for NoteEntry {
    fn default() -> Self {
        Self { kind: NoteKind::Keep, note: 0.0, volume: 1.0, chord: Vec::new(), effects: Vec::new() }
    }
}

const EFFECT_NAMES: [(&str, EffectControl); 4] =
    [("vol", EffectControl::Volume), ("pan", EffectControl::Pan), ("cut", EffectControl::Cutoff), ("bend", EffectControl::Bend)];

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c')
}

fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// A plain decimal number, as C++'s from_chars reads it: no sign but '-', finite.
fn parse_float(text: &str) -> Option<f32> {
    let first = text.chars().next()?;
    if first == '+' || !(first == '-' || first == '.' || first.is_ascii_digit()) {
        return None;
    }
    let value: f32 = text.parse().ok()?;
    value.is_finite().then_some(value)
}

pub(crate) fn float_text(value: f32) -> String {
    format!("{value}")
}

fn parse_effect(text: &str) -> Option<NoteEffect> {
    let sign = text.find(['=', '>'])?;
    let target = EFFECT_NAMES.iter().find(|(name, _)| *name == &text[..sign])?.1;
    let ramp = text.as_bytes()[sign] == b'>';
    let mut value = &text[sign + 1..];
    let mut rows = 1.0;
    if let Some(at) = value.find('@') {
        if !ramp {
            return None;
        }
        rows = parse_float(&value[at + 1..]).filter(|r| *r > 0.0)?;
        value = &value[..at];
    }
    Some(NoteEffect { target, value: parse_float(value)?, ramp, rows })
}

fn parse_event(text: &str) -> Option<NoteEntry> {
    let text = trim(text);
    // The notes come first; the effects follow, each after a space.
    let (mut head, mut rest) = match text.find([' ', '\t']) {
        Some(space) => (&text[..space], trim(&text[space..])),
        None => (text, ""),
    };
    if head.contains(['=', '>']) {
        // effects only
        rest = text;
        head = "";
    }
    let mut event = NoteEntry::default();
    if head.is_empty() || head == "---" || head == "." {
        event.kind = NoteKind::Keep;
    } else if head == "off" {
        event.kind = NoteKind::Off;
    } else {
        event.kind = NoteKind::On;
        if let Some(colon) = head.find(':') {
            event.volume = parse_float(trim(&head[colon + 1..])).filter(|v| *v >= 0.0)?;
            head = trim(&head[..colon]);
        }
        let mut count = 0;
        loop {
            let plus = head.find('+');
            let note = parse_note(&head[..plus.unwrap_or(head.len())])?;
            count += 1;
            if count > MAX_CHORD {
                return None;
            }
            if count == 1 {
                event.note = note;
            } else {
                event.chord.push(note);
            }
            match plus {
                Some(plus) => head = &head[plus + 1..],
                None => break,
            }
        }
    }
    while !rest.is_empty() {
        let space = rest.find([' ', '\t']);
        event.effects.push(parse_effect(&rest[..space.unwrap_or(rest.len())])?);
        rest = match space {
            Some(space) => trim(&rest[space..]),
            None => "",
        };
    }
    Some(event)
}

impl NoteEntry {
    /// None if the text is not a valid entry (it sounds as "" and the song warns when it is loaded).
    pub fn parse(text: &str) -> Option<NoteEntry> {
        parse_event(text)
    }
}

impl std::fmt::Display for NoteEntry {
    /// "" (Keep), "off", or the notes with ":volume" when the volume is not 1, then the effects: "C#4",
    /// "C4:0.5", "61.5", "C4+E4+G4", "C4 vol>0@4".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut text = String::new();
        match self.kind {
            NoteKind::Off => text.push_str("off"),
            NoteKind::On => {
                text = note_name(self.note);
                for note in &self.chord {
                    text.push('+');
                    text.push_str(&note_name(*note));
                }
                if self.volume != 1.0 {
                    text.push(':');
                    text.push_str(&float_text(self.volume));
                }
            }
            NoteKind::Keep => {}
        }
        for effect in &self.effects {
            let name = EFFECT_NAMES.iter().find(|(_, c)| *c == effect.target).map_or("vol", |e| e.0);
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(name);
            text.push(if effect.ramp { '>' } else { '=' });
            text.push_str(&float_text(effect.value));
            if effect.ramp && effect.rows != 1.0 {
                text.push('@');
                text.push_str(&float_text(effect.rows));
            }
        }
        f.write_str(&text)
    }
}

/// A note's MIDI number: "C4" (60), "A4" (69), "F#3", "Bb2", octaves -1..9, or the number itself ("60",
/// "61.5"; 0..127). None if it is not one.
pub fn parse_note(text: &str) -> Option<f32> {
    let text = trim(text);
    let first = *text.as_bytes().first()?;
    if first.is_ascii_digit() {
        return parse_float(text).filter(|n| *n <= 127.0);
    }
    const SEMITONES: [i32; 7] = [9, 11, 0, 2, 4, 5, 7]; // A B C D E F G
    let letter = first.to_ascii_uppercase();
    if !(b'A'..=b'G').contains(&letter) {
        return None;
    }
    let mut note = SEMITONES[(letter - b'A') as usize];
    let mut text = &text[1..];
    if let Some(accidental @ (b'#' | b'b')) = text.as_bytes().first() {
        note += if *accidental == b'#' { 1 } else { -1 };
        text = &text[1..];
    }
    if text.is_empty() || text.starts_with('+') {
        return None;
    }
    let octave: i32 = text.parse().ok()?;
    if !(-1..=9).contains(&octave) {
        return None;
    }
    Some(((octave + 1) * 12 + note) as f32)
}

/// The name of a MIDI note with sharps: 60 "C4", 61 "C#4", -1..9 octaves; a fraction or a note out of
/// 0..127 is written as a number ("61.5").
pub fn note_name(note: f32) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    if (0.0..=127.0).contains(&note) && note == note.floor() {
        let n = note as i32;
        return format!("{}{}", NAMES[(n % 12) as usize], n / 12 - 1);
    }
    float_text(note)
}

// ---------------------------------------------------------------- the format

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Instrument {
    /// "sine", "square", "saw", "triangle", "noise" or "sample" (the file in `sample`).
    pub wave: String,
    pub volume: f32,
    /// The square's duty cycle (0.5, 0.25, 0.125...).
    pub width: f32,
    /// The envelope, in seconds; sustain is a level 0..1 held while the note is on.
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    /// One-pole low-pass: 1 off, smaller is darker.
    pub low_pass: f32,
    /// Bitcrush: levels (0 off, 8 is crunchy) and samples each value is held.
    pub crush: i32,
    pub downsample: i32,
    /// -1 left .. 1 right.
    pub pan: f32,
    /// Pitch slide from the note's start, in semitones over sweep_time seconds (a kick: -24 over 0.08).
    pub sweep: f32,
    pub sweep_time: f32,
    /// Semitones added to every note.
    pub transpose: f32,
    // ---- version 2
    /// Resonant filter: cutoff in Hz (0 off), resonance 0..1, filter_env octaves the envelope opens it by,
    /// and filter "lowpass", "highpass" or "bandpass".
    pub cutoff: f32,
    pub resonance: f32,
    pub filter_env: f32,
    pub filter: String,
    /// Unison: voices oscillators per note (1..8), spread over detune cents and over spread (0..1) of the stereo.
    pub voices: i32,
    pub detune: f32,
    pub spread: f32,
    /// Vibrato: semitones of depth, at vibrato_rate Hz, fading in over vibrato_delay seconds.
    pub vibrato: f32,
    pub vibrato_rate: f32,
    pub vibrato_delay: f32,
    /// Seconds a new note takes to slide from the pitch of the one that was sounding (portamento).
    pub glide: f32,
    /// How much goes to the song's reverb and delay (0..1).
    pub reverb: f32,
    pub delay: f32,
    /// For wave "sample": a WAV, FLAC, MP3 or OGG file (relative to the song's folder), the note it was
    /// recorded at, and whether it repeats while the note lasts.
    pub sample: String,
    pub sample_note: f32,
    pub sample_loop: bool,
}

impl Default for Instrument {
    fn default() -> Self {
        Self {
            wave: "square".into(),
            volume: 0.5,
            width: 0.5,
            attack: 0.005,
            decay: 0.1,
            sustain: 0.7,
            release: 0.1,
            low_pass: 1.0,
            crush: 0,
            downsample: 1,
            pan: 0.0,
            sweep: 0.0,
            sweep_time: 0.1,
            transpose: 0.0,
            cutoff: 0.0,
            resonance: 0.0,
            filter_env: 0.0,
            filter: "lowpass".into(),
            voices: 1,
            detune: 0.0,
            spread: 0.0,
            vibrato: 0.0,
            vibrato_rate: 5.0,
            vibrato_delay: 0.0,
            glide: 0.0,
            reverb: 0.0,
            delay: 0.0,
            sample: String::new(),
            sample_note: 60.0,
            sample_loop: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct SongTrack {
    pub instrument: String,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Pattern {
    pub length: i32,
    pub tracks: Vec<SongTrack>,
}

impl Default for Pattern {
    fn default() -> Self {
        Self { length: 16, tracks: Vec::new() }
    }
}

/// The song's reverb, fed by the instruments' reverb.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct SongReverb {
    /// Room size, how quickly the highs die (both 0..1), stereo width (0..1) and the reverb's volume.
    pub size: f32,
    pub damping: f32,
    pub width: f32,
    pub volume: f32,
}

impl Default for SongReverb {
    fn default() -> Self {
        Self { size: 0.6, damping: 0.5, width: 1.0, volume: 1.0 }
    }
}

/// The song's echo, fed by the instruments' delay. It follows the tempo: one echo every `rows` rows.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct SongDelay {
    pub rows: f32,
    /// How much of each echo comes back (0..0.95), how much darker each one is (0..1), and its volume.
    pub feedback: f32,
    pub damping: f32,
    pub volume: f32,
    /// The echoes bounce from left to right.
    pub ping_pong: bool,
}

impl Default for SongDelay {
    fn default() -> Self {
        Self { rows: 3.0, feedback: 0.35, damping: 0.3, volume: 1.0, ping_pong: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Song {
    pub format: String,
    pub version: i32,
    pub bpm: f32,
    /// Rows per beat (4: each row is a sixteenth note in 4/4).
    pub rows: i32,
    /// Beats per bar. Only for editors and other formats: the sound does not use it.
    pub beats: i32,
    pub volume: f32,
    /// The position in order the song goes back to when it ends (-1: it stops).
    #[serde(rename = "Loop")]
    pub loop_to: i32,
    pub instruments: BTreeMap<String, Instrument>,
    pub patterns: BTreeMap<String, Pattern>,
    pub order: Vec<String>,
    /// The odd rows of each pattern start this part of a row late (0..0.75; 0.33 is a triplet feel).
    pub swing: f32,
    /// Each note starts up to humanize_time seconds late (0..0.05) and up to humanize_volume (0..1) quieter,
    /// by a fixed random amount for each row and channel: it sounds the same every time.
    pub humanize_time: f32,
    pub humanize_volume: f32,
    pub reverb: SongReverb,
    pub delay: SongDelay,
    /// The decoded files of the instruments with wave "sample", by their `sample` (not saved: load fills it,
    /// and load_samples reads them again after a change). An instrument whose file is not here is silent.
    #[serde(skip)]
    pub samples: BTreeMap<String, Arc<Vec<f32>>>,
}

impl Default for Song {
    fn default() -> Self {
        Self {
            format: "bitmusic".into(),
            version: 2,
            bpm: 120.0,
            rows: 4,
            beats: 4,
            volume: 1.0,
            loop_to: 0,
            instruments: BTreeMap::new(),
            patterns: BTreeMap::new(),
            order: Vec::new(),
            swing: 0.0,
            humanize_time: 0.0,
            humanize_volume: 0.0,
            reverb: SongReverb::default(),
            delay: SongDelay::default(),
            samples: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wave {
    Sine,
    Square,
    Saw,
    Triangle,
    Noise,
    Sample,
}

fn parse_wave(name: &str) -> Option<Wave> {
    Some(match name {
        "sine" => Wave::Sine,
        "square" => Wave::Square,
        "saw" => Wave::Saw,
        "triangle" => Wave::Triangle,
        "noise" => Wave::Noise,
        "sample" => Wave::Sample,
        _ => return None,
    })
}

fn parse_filter(name: &str) -> Option<FilterMode> {
    Some(match name {
        "lowpass" => FilterMode::LowPass,
        "highpass" => FilterMode::HighPass,
        "bandpass" => FilterMode::BandPass,
        _ => return None,
    })
}

/// false (logged) if it is not a song; what it refers to that does not exist is only a warning, and playing
/// skips it.
fn validate(song: &Song, name: &str) -> bool {
    use bitmotor_core::{error, warn};
    if song.format != "bitmusic" {
        error!("{name}: not a BitMusic song (Format is \"{}\")", song.format);
        return false;
    }
    if song.version > 2 {
        warn!("{name}: made by a newer BitMusic (version {}); it may not sound right", song.version);
    }
    if song.bpm <= 0.0 || song.rows <= 0 {
        error!("{name}: Bpm and Rows must be more than 0");
        return false;
    }
    if song.beats <= 0 {
        warn!("{name}: Beats must be more than 0 (it is {})", song.beats);
    }
    for (id, instrument) in &song.instruments {
        if parse_wave(&instrument.wave).is_none() {
            warn!("{name}: instrument \"{id}\" has an unknown Wave \"{}\" (square is used)", instrument.wave);
        }
        if parse_filter(&instrument.filter).is_none() {
            warn!("{name}: instrument \"{id}\" has an unknown Filter \"{}\" (lowpass is used)", instrument.filter);
        }
        if instrument.wave == "sample" && instrument.sample.is_empty() {
            warn!("{name}: instrument \"{id}\" is a sample without a Sample file (it is silent)");
        }
    }
    for (id, pattern) in &song.patterns {
        for (t, track) in pattern.tracks.iter().enumerate() {
            if !song.instruments.contains_key(&track.instrument) {
                warn!("{name}: pattern \"{id}\", track {t}: no instrument \"{}\"", track.instrument);
            }
            for (row, note) in track.notes.iter().enumerate() {
                if parse_event(note).is_none() {
                    warn!("{name}: pattern \"{id}\", track {t}, row {row}: \"{note}\" is not a note");
                }
            }
        }
    }
    for id in &song.order {
        if !song.patterns.contains_key(id) {
            warn!("{name}: Order names a pattern \"{id}\" that does not exist");
        }
    }
    true
}

impl Song {
    /// Reads a .bitmusic file (relative paths: files::asset_path), and the instruments' samples from its
    /// folder. None if it cannot be read (logged).
    pub fn load(path: impl AsRef<Path>) -> Option<Song> {
        let path = path.as_ref();
        let full = asset_file(path);
        let Some(text) = files::read(&full) else {
            bitmotor_core::error!("Song {}: cannot read the file", path.display());
            return None;
        };
        let mut song = Song::parse(&text, &path.display().to_string())?;
        if let Some(folder) = full.parent() {
            song.load_samples(folder);
        }
        Some(song)
    }

    /// From JSON text. `name` is for the log.
    pub fn parse(json: &str, name: &str) -> Option<Song> {
        let song: Song = data::from_json_named(json, name)?;
        validate(&song, name).then_some(song)
    }

    /// Reads the files of the instruments with wave "sample" that are not in `samples` yet, from `folder`
    /// (relative paths: files::asset_path). false if one cannot be read (logged; it stays silent).
    pub fn load_samples(&mut self, folder: impl AsRef<Path>) -> bool {
        let base = asset_file(folder.as_ref());
        let mut ok = true;
        for (id, instrument) in &self.instruments {
            if instrument.wave != "sample" || instrument.sample.is_empty() || self.samples.contains_key(&instrument.sample) {
                continue;
            }
            let decoded = match files::read_bytes(base.join(&instrument.sample)) {
                Some(bytes) => decode_audio(&bytes),
                None => Err("cannot read the file".to_string()),
            };
            match decoded {
                Ok(stereo) => {
                    let mono = stereo.chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5).collect();
                    self.samples.insert(instrument.sample.clone(), Arc::new(mono));
                }
                Err(error) => {
                    bitmotor_core::error!("Song: sample \"{}\" of instrument \"{id}\": {error}", instrument.sample);
                    ok = false;
                }
            }
        }
        ok
    }

    /// Writes it as JSON (relative paths: files::save_path).
    pub fn save(&self, path: impl AsRef<Path>) -> bool {
        data::save(path, self)
    }

    /// Seconds of one pass through order.
    pub fn duration(&self) -> f64 {
        if self.bpm <= 0.0 || self.rows <= 0 {
            return 0.0;
        }
        let rows: i64 = self.order.iter().filter_map(|id| self.patterns.get(id)).map(|p| p.length.max(0) as i64).sum();
        rows as f64 * 60.0 / (self.bpm as f64 * self.rows as f64)
    }

    /// The song as samples, without the mixer or the player's volumes: stereo, interleaved, at 48000, exactly
    /// as music::play_song makes it. `passes` 1 plays order once; 2 or more then plays it again from loop_to
    /// that many times more minus one. After the last pass the notes are released and it ends when they, the
    /// reverb and the echoes have faded. At most an hour. `muted`: channels (bit N is channel N) that play in
    /// silence, sending nothing to the effects.
    pub fn render(&self, passes: i32, muted: u64) -> Vec<f32> {
        let mut source = compile(self, passes > 1, 0, 0, passes.max(1));
        source.muted = muted;
        const BLOCK: usize = 4096;
        let longest = MIX_RATE as u64 * 3600;
        let mut out = Vec::new();
        let mut playing = true;
        while playing && source.frames < longest {
            let at = out.len();
            out.resize(at + 2 * BLOCK, 0.0);
            playing = source.render(&mut out[at..], BLOCK);
        }
        out.truncate(source.frames.min(longest) as usize * 2);
        out
    }
}

// ---------------------------------------------------------------- the synthesizer

pub(crate) struct CompiledInstrument {
    settings: Instrument,
    shape: Wave,
    filter_mode: FilterMode,
    /// Wave::Sample: the file, mono at 48000, and the frequency it was recorded at.
    sample: Option<Arc<Vec<f32>>>,
    sample_hz: f32,
    /// Unison: each voice's frequency ratio, pan and starting phase, and the gain that keeps them as loud as one.
    voices: usize,
    stereo: bool,
    ratio: [f32; MAX_VOICES],
    pan: [f32; MAX_VOICES],
    start_phase: [f32; MAX_VOICES],
    gain: f32,
}

fn compile_instrument(instrument: &Instrument, song: Option<&Song>) -> CompiledInstrument {
    let mut settings = instrument.clone();
    settings.attack = instrument.attack.max(0.0);
    settings.decay = instrument.decay.max(0.0);
    settings.sustain = instrument.sustain.clamp(0.0, 1.0);
    settings.release = instrument.release.max(0.0);
    settings.cutoff = instrument.cutoff.max(0.0);
    settings.glide = instrument.glide.max(0.0);
    settings.reverb = instrument.reverb.clamp(0.0, 1.0);
    settings.delay = instrument.delay.clamp(0.0, 1.0);
    let shape = parse_wave(&instrument.wave).unwrap_or(Wave::Square);
    let mut compiled = CompiledInstrument {
        settings,
        shape,
        filter_mode: parse_filter(&instrument.filter).unwrap_or(FilterMode::LowPass),
        sample: None,
        sample_hz: 0.0,
        voices: 1,
        stereo: false,
        ratio: [1.0; MAX_VOICES],
        pan: [0.0; MAX_VOICES],
        start_phase: [0.0; MAX_VOICES],
        gain: 1.0,
    };
    if shape == Wave::Sample {
        compiled.sample = song.and_then(|s| s.samples.get(&instrument.sample).cloned());
        compiled.sample_hz = synth::note_to_hz(instrument.sample_note);
    }
    // Noise and samples have one voice; the others spread theirs evenly over detune and spread.
    let unison = shape != Wave::Noise && shape != Wave::Sample;
    compiled.voices = if unison { instrument.voices.clamp(1, MAX_VOICES as i32) as usize } else { 1 };
    if compiled.voices > 1 {
        let spread = instrument.spread.clamp(0.0, 1.0);
        compiled.stereo = spread > 0.0;
        for v in 0..compiled.voices {
            let position = v as f32 / (compiled.voices - 1) as f32; // 0..1
            compiled.ratio[v] = 2f32.powf(instrument.detune * (position - 0.5) / 1200.0);
            compiled.pan[v] = spread * (2.0 * position - 1.0);
            let golden = v as f32 * 0.618_034;
            compiled.start_phase[v] = golden - golden.floor();
        }
        compiled.gain = 1.0 / (compiled.voices as f32).sqrt();
    }
    compiled
}

/// A control a row effect changes: a value that can move linearly towards a target.
#[derive(Clone, Copy, Default)]
struct Control {
    value: f32,
    target: f32,
    step: f32,
    /// Samples of the ramp still to go.
    left: f64,
}

impl Control {
    fn reset(&mut self, value: f32) {
        *self = Control { value, target: value, step: 0.0, left: 0.0 };
    }
    fn apply(&mut self, effect: &NoteEffect, samples_per_row: f64) {
        let samples = if effect.ramp { effect.rows as f64 * samples_per_row } else { 0.0 };
        if samples < 1.0 {
            self.reset(effect.value);
            return;
        }
        self.target = effect.value;
        self.step = ((self.target - self.value) as f64 / samples) as f32;
        self.left = samples;
    }
    fn tick(&mut self) {
        if self.left <= 0.0 {
            return;
        }
        self.left -= 1.0;
        self.value = if self.left <= 0.0 { self.target } else { self.value + self.step };
    }
}

/// One note of a channel (a chord has several): its pitch and its oscillators.
#[derive(Clone, Copy, Default)]
struct NoteVoice {
    note: f32,
    phase: [f32; MAX_VOICES],
    /// Wave::Sample: the position in the file, in samples.
    sample_at: f64,
}

/// One channel of the song: the notes it plays and their envelope. Its instrument is an index into the
/// source's instruments.
#[derive(Clone)]
struct Channel {
    instrument: Option<usize>,
    notes: [NoteVoice; MAX_CHORD],
    count: usize,
    velocity: f32,
    time: f32,
    sounding: bool,
    releasing: bool,
    level: f32,
    release_from: f32,
    release_time: f32,
    /// The noise value.
    held: f32,
    /// Glide: semitones the pitch starts away from the note, going to 0 over the instrument's glide.
    glide_from: f32,
    /// The filters of each side (the left one alone when the channel is mono).
    filter: [LowPass; 2],
    crush: [Bitcrush; 2],
    resonant: [StateVariableFilter; 2],
    noise: Noise,
    /// Row effects: vol, pan, cut and bend.
    volume: Control,
    pan: Control,
    cutoff: Control,
    bend: Control,
    /// The loudest sample since the mixer last asked (peak), and the one it was told (meter).
    peak: f32,
    meter: f32,
}

impl Default for Channel {
    fn default() -> Self {
        let mut volume = Control::default();
        volume.reset(1.0);
        Self {
            instrument: None,
            notes: [NoteVoice::default(); MAX_CHORD],
            count: 0,
            velocity: 1.0,
            time: 0.0,
            sounding: false,
            releasing: false,
            level: 0.0,
            release_from: 0.0,
            release_time: 0.0,
            held: 0.0,
            glide_from: 0.0,
            filter: Default::default(),
            crush: Default::default(),
            resonant: Default::default(),
            noise: Noise::default(),
            volume,
            pan: Control::default(),
            cutoff: Control::default(),
            bend: Control::default(),
            peak: 0.0,
            meter: 0.0,
        }
    }
}

impl Channel {
    fn start(&mut self, instruments: &[CompiledInstrument], index: usize, event: &NoteEntry, velocity: f32) {
        let instrument = &instruments[index];
        // Glide from the pitch that was sounding (the first note of the chord, with its glide so far).
        let mut glide_from = 0.0;
        if instrument.settings.glide > 0.0 && self.sounding && self.count > 0 {
            glide_from = self.current_glide(instruments) + self.notes[0].note - event.note;
        }
        self.glide_from = glide_from;
        self.instrument = Some(index);
        self.count = 1 + event.chord.len().min(MAX_CHORD - 1);
        for n in 0..self.count {
            let voice = &mut self.notes[n];
            voice.note = if n == 0 { event.note } else { event.chord[n - 1] };
            voice.phase = instrument.start_phase;
            voice.sample_at = 0.0;
        }
        self.velocity = velocity;
        self.time = 0.0;
        self.sounding = true;
        self.releasing = false;
        self.filter = Default::default();
        self.crush = Default::default();
        self.resonant = Default::default();
    }

    fn release(&mut self) {
        if !self.sounding || self.releasing {
            return;
        }
        self.releasing = true;
        self.release_from = self.level;
        self.release_time = 0.0;
    }

    fn apply(&mut self, effect: &NoteEffect, samples_per_row: f64) {
        match effect.target {
            EffectControl::Volume => self.volume.apply(effect, samples_per_row),
            EffectControl::Pan => self.pan.apply(effect, samples_per_row),
            EffectControl::Cutoff => self.cutoff.apply(effect, samples_per_row),
            EffectControl::Bend => self.bend.apply(effect, samples_per_row),
        }
    }

    fn current_glide(&self, instruments: &[CompiledInstrument]) -> f32 {
        let Some(index) = self.instrument else { return 0.0 };
        if self.glide_from == 0.0 {
            return 0.0;
        }
        let glide = instruments[index].settings.glide;
        if glide > 0.0 { self.glide_from * (1.0 - self.time / glide).max(0.0) } else { 0.0 }
    }

    /// The envelope at time (and release_time), 0..1.
    fn envelope(&self, i: &Instrument) -> f32 {
        if self.releasing {
            return if i.release > 0.0 { self.release_from * (1.0 - self.release_time / i.release).max(0.0) } else { 0.0 };
        }
        if self.time < i.attack {
            return self.time / i.attack;
        }
        if self.time < i.attack + i.decay {
            return 1.0 + (i.sustain - 1.0) * (self.time - i.attack) / i.decay;
        }
        i.sustain
    }

    /// One sample, left and right, and what goes to the reverb and the delay (`sends`: reverb left, right,
    /// delay left, right). A muted channel plays the same but adds and sends nothing.
    fn render(&mut self, instruments: &[CompiledInstrument], left: &mut f32, right: &mut f32, sends: Option<&mut [f32; 4]>, dt: f32, muted: bool) {
        self.volume.tick();
        self.pan.tick();
        self.cutoff.tick();
        self.bend.tick();
        if !self.sounding {
            return;
        }
        let Some(index) = self.instrument else { return };
        let ci = &instruments[index];
        let i = &ci.settings;
        self.level = self.envelope(i);
        if self.releasing && self.level <= 0.0 {
            self.sounding = false;
            return;
        }
        // What moves the pitch of every note: sweep, bend, vibrato and glide.
        let mut shift = 0.0;
        let mut shifted = false;
        if i.sweep != 0.0 {
            shift += i.sweep * if i.sweep_time > 0.0 { (self.time / i.sweep_time).min(1.0) } else { 1.0 };
            shifted = true;
        }
        if self.bend.value != 0.0 {
            shift += self.bend.value;
            shifted = true;
        }
        if i.vibrato != 0.0 {
            let fade = if i.vibrato_delay > 0.0 { (self.time / i.vibrato_delay).min(1.0) } else { 1.0 };
            shift += i.vibrato * fade * (synth::TAU * i.vibrato_rate * self.time).sin();
            shifted = true;
        }
        if self.glide_from != 0.0 {
            shift += self.current_glide(instruments);
            shifted = true;
        }

        let (mut wave_left, mut wave_right) = (0.0f32, 0.0f32);
        for n in 0..self.count {
            let mut note = self.notes[n].note + i.transpose;
            if shifted {
                note += shift;
            }
            let hz = synth::note_to_hz(note);
            match ci.shape {
                Wave::Noise => {
                    if n > 0 {
                        continue; // noise follows the first note only
                    }
                    // A new random value 16 times per cycle of the note: higher notes, brighter noise.
                    let phase = &mut self.notes[n].phase[0];
                    let before = *phase;
                    synth::advance(phase, hz * 16.0, dt);
                    if *phase < before || self.time == 0.0 {
                        self.held = self.noise.next();
                    }
                    wave_left += self.held;
                }
                Wave::Sample => wave_left += sample_wave(ci, &mut self.notes[n], hz),
                _ if ci.voices == 1 => wave_left += oscillator(ci, &mut self.notes[n].phase[0], hz, dt),
                _ => {
                    for v in 0..ci.voices {
                        let w = oscillator(ci, &mut self.notes[n].phase[v], hz * ci.ratio[v], dt) * ci.gain;
                        if ci.stereo {
                            let pan = ci.pan[v];
                            wave_left += w * (1.0 - pan).min(1.0);
                            wave_right += w * (1.0 + pan).min(1.0);
                        } else {
                            wave_left += w;
                        }
                    }
                }
            }
        }
        let sides = if ci.stereo { 2 } else { 1 };
        let mut out = [wave_left, wave_right];
        let cutoff = if i.cutoff > 0.0 { i.cutoff * (i.filter_env * self.level + self.cutoff.value).exp2() } else { 0.0 };
        for (side, s) in out.iter_mut().enumerate().take(sides) {
            let mut x = *s * self.level * i.volume * self.velocity;
            if self.volume.value != 1.0 {
                x *= self.volume.value.max(0.0);
            }
            if cutoff > 0.0 {
                x = self.resonant[side].process(x, cutoff, i.resonance, ci.filter_mode, MIX_RATE as f32);
            }
            if i.low_pass < 1.0 {
                x = self.filter[side].process(x, i.low_pass.max(0.0));
            }
            if i.crush > 0 || i.downsample > 1 {
                x = self.crush[side].process(x, i.downsample.max(1), i.crush as f32);
            }
            *s = x;
        }
        let pan = (if self.pan.value != 0.0 { i.pan + self.pan.value } else { i.pan }).clamp(-1.0, 1.0);
        let l = out[0] * (1.0 - pan).min(1.0);
        let r = (if sides == 2 { out[1] } else { out[0] }) * (1.0 + pan).min(1.0);
        if !muted {
            *left += l;
            *right += r;
            let loudest = if sides == 2 { out[0].abs().max(out[1].abs()) } else { out[0].abs() };
            self.peak = self.peak.max(loudest);
            if let Some(sends) = sends {
                sends[0] += l * i.reverb;
                sends[1] += r * i.reverb;
                sends[2] += l * i.delay;
                sends[3] += r * i.delay;
            }
        }
        self.time += dt;
        if self.releasing {
            self.release_time += dt;
        }
    }
}

fn oscillator(ci: &CompiledInstrument, phase: &mut f32, hz: f32, dt: f32) -> f32 {
    let before = *phase;
    synth::advance(phase, hz, dt);
    match ci.shape {
        Wave::Sine => synth::sine(before),
        Wave::Square => synth::square(before, ci.settings.width),
        Wave::Saw => synth::saw(before),
        _ => synth::triangle(before),
    }
}

fn sample_wave(ci: &CompiledInstrument, voice: &mut NoteVoice, hz: f32) -> f32 {
    let Some(data) = ci.sample.as_deref() else { return 0.0 };
    if data.is_empty() {
        return 0.0;
    }
    let size = data.len() as f64;
    if voice.sample_at >= size {
        if !ci.settings.sample_loop {
            return 0.0;
        }
        voice.sample_at %= size;
    }
    let i = voice.sample_at as usize;
    let frac = (voice.sample_at - i as f64) as f32;
    let b = if i + 1 < data.len() {
        data[i + 1]
    } else if ci.settings.sample_loop {
        data[0]
    } else {
        0.0
    };
    let value = data[i] + (b - data[i]) * frac;
    voice.sample_at += (hz / ci.sample_hz) as f64;
    value
}

struct CompiledTrack {
    instrument: Option<usize>,
    events: Vec<NoteEntry>,
}

struct CompiledPattern {
    length: i32,
    tracks: Vec<CompiledTrack>,
}

/// A row's entry waiting for its moment (swing and humanize start it a little late): the pattern of the
/// compiled order, the track and the row.
#[derive(Clone, Copy, Default)]
struct PendingEvent {
    entry: Option<(usize, usize, usize)>,
    volume: f32,
    samples: f64,
}

/// A fixed random number 0..1 for a row of a channel (humanize): the same every time the row plays.
pub(crate) fn row_random(order: i32, row: i32, channel: i32, salt: u32) -> f32 {
    let mut x = 0x9E3779B9u32
        ^ (order as u32).wrapping_mul(73856093)
        ^ (row as u32).wrapping_mul(19349663)
        ^ (channel as u32).wrapping_mul(83492791)
        ^ salt.wrapping_mul(2654435761);
    for _ in 0..3 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
    }
    (x & 0xFFFFFF) as f32 / 0x1000000 as f32
}

pub(crate) struct SongSource {
    instruments: Vec<CompiledInstrument>,
    order: Vec<CompiledPattern>,
    /// For each pattern of order, its position in the song's order (which also counts unknown names).
    song_index: Vec<i32>,
    channels: Vec<Channel>,
    pending: Vec<PendingEvent>,
    samples_per_row: f64,
    to_next_row: f64,
    volume: f32,
    swing: f32,
    humanize_time: f32,
    humanize_volume: f32,
    loop_to: i32,
    position: i32,
    row: i32,
    /// Passes through order still to start from loop_to (-1: forever).
    passes_left: i32,
    /// The row that sounds now (-1 before the first).
    played_position: i32,
    played_row: i32,
    /// Frames rendered until the song ended (Song::render).
    pub frames: u64,
    /// last: the last row has started and the song ends when it is over. ended: it is over.
    last: bool,
    ended: bool,
    reverb_settings: SongReverb,
    delay_settings: SongDelay,
    use_reverb: bool,
    use_delay: bool,
    reverb: Reverb,
    delay: Delay,
    bpm: f64,
    pub muted: u64,
}

fn trigger(channel: &mut Channel, instruments: &[CompiledInstrument], samples_per_row: f64, event: &NoteEntry, instrument: Option<usize>, volume: f32) {
    match (event.kind, instrument) {
        (NoteKind::Off, _) => channel.release(),
        (NoteKind::On, Some(index)) => channel.start(instruments, index, event, event.volume * volume),
        _ => {}
    }
    for effect in &event.effects {
        channel.apply(effect, samples_per_row);
    }
}

impl SongSource {
    fn flush(&mut self, t: usize) {
        let Some((p, track, row)) = self.pending[t].entry.take() else { return };
        let track = &self.order[p].tracks[track];
        trigger(&mut self.channels[t], &self.instruments, self.samples_per_row, &track.events[row], track.instrument, self.pending[t].volume);
    }

    fn play_row(&mut self) {
        let p = self.position as usize;
        self.played_position = self.song_index[p];
        self.played_row = self.row;
        let row = self.row as usize;
        let swing = if self.row % 2 == 1 { self.swing as f64 * self.samples_per_row } else { 0.0 };
        for t in 0..self.order[p].tracks.len() {
            let track = &self.order[p].tracks[t];
            let Some(event) = track.events.get(row) else { continue };
            if event.kind == NoteKind::Keep && event.effects.is_empty() {
                continue;
            }
            let mut late = swing;
            let mut volume = 1.0;
            if self.humanize_time > 0.0 {
                late += (row_random(self.played_position, self.row, t as i32, 1) * self.humanize_time) as f64 * MIX_RATE as f64;
            }
            if self.humanize_volume > 0.0 && event.kind == NoteKind::On {
                volume = 1.0 - self.humanize_volume * row_random(self.played_position, self.row, t as i32, 2);
            }
            self.flush(t);
            let late = late.min(self.samples_per_row - 1.0);
            if late < 1.0 {
                let track = &self.order[p].tracks[t];
                trigger(&mut self.channels[t], &self.instruments, self.samples_per_row, &track.events[row], track.instrument, volume);
            } else {
                self.pending[t] = PendingEvent { entry: Some((p, t, row)), volume, samples: late };
            }
        }
        self.advance();
    }

    /// The next row: the next pattern at the end of one, then back to loop_to, or the end of the song.
    fn advance(&mut self) {
        self.row += 1;
        let mut skipped = 0;
        while self.row >= self.order[self.position as usize].length {
            self.row = 0;
            self.position += 1;
            if self.position >= self.order.len() as i32 {
                if self.loop_to < 0 || self.passes_left == 0 {
                    self.last = true;
                    return;
                }
                if self.passes_left > 0 {
                    self.passes_left -= 1;
                }
                self.position = self.loop_to;
            }
            skipped += 1;
            if skipped > self.order.len() {
                // nothing but empty patterns
                self.ended = true;
                return;
            }
        }
    }

    fn quiet(&self) -> bool {
        if self.channels.iter().any(|c| c.sounding) || self.pending.iter().any(|p| p.entry.is_some()) {
            return false;
        }
        (!self.use_reverb || self.reverb.silent()) && (!self.use_delay || self.delay.silent())
    }
}

impl MusicSource for SongSource {
    fn render(&mut self, out: &mut [f32], frames: usize) -> bool {
        let dt = 1.0 / MIX_RATE as f32;
        for c in &mut self.channels {
            c.meter = c.peak;
            c.peak = 0.0;
        }
        let effects = self.use_reverb || self.use_delay;
        for i in 0..frames {
            if !self.ended {
                while self.to_next_row <= 0.0 {
                    if self.last {
                        // the last row is over: the notes are released
                        self.ended = true;
                        for c in 0..self.channels.len() {
                            self.flush(c);
                            self.channels[c].release();
                        }
                        break;
                    }
                    self.play_row();
                    self.to_next_row += self.samples_per_row;
                    if self.ended {
                        break;
                    }
                }
                self.to_next_row -= 1.0;
            }
            for c in 0..self.pending.len() {
                if self.pending[c].entry.is_some() {
                    self.pending[c].samples -= 1.0;
                    if self.pending[c].samples <= 0.0 {
                        self.flush(c);
                    }
                }
            }
            let (mut left, mut right) = (0.0f32, 0.0f32);
            let mut sends = [0.0f32; 4];
            for (c, channel) in self.channels.iter_mut().enumerate() {
                let muted = c < 64 && (self.muted >> c) & 1 != 0;
                channel.render(&self.instruments, &mut left, &mut right, Some(&mut sends), dt, muted);
            }
            if effects {
                if self.use_reverb {
                    let r = &self.reverb_settings;
                    self.reverb.process(sends[0], sends[1], r.size, r.damping, r.width, r.volume, &mut left, &mut right);
                }
                if self.use_delay {
                    let d = &self.delay_settings;
                    self.delay.process(sends[2], sends[3], d.feedback, d.damping, d.ping_pong, d.volume, &mut left, &mut right);
                }
            }
            out[2 * i] += left * self.volume;
            out[2 * i + 1] += right * self.volume;
            self.frames += 1;
            if self.ended && self.quiet() {
                return false;
            }
        }
        true
    }
    fn bpm(&self) -> f64 {
        self.bpm
    }
    fn set_bpm(&mut self, bpm: f64) {
        self.bpm = bpm;
    }
    fn set_muted(&mut self, muted: u64) {
        self.muted = muted;
    }
    fn position(&self) -> SongPosition {
        if self.played_position < 0 {
            let order = if self.song_index.is_empty() { 0 } else { self.song_index[self.position as usize] };
            return SongPosition { order, row: self.row };
        }
        SongPosition { order: self.played_position, row: self.played_row }
    }
    fn level(&self, channel: usize) -> f32 {
        self.channels.get(channel).map_or(0.0, |c| c.meter * self.volume)
    }
}

/// A song from `start_order` (a position in song.order) and `start_row`. `passes`: how many times it goes
/// through order (from loop_to after the first) before it ends; -1 forever (with `looped`).
pub(crate) fn compile(song: &Song, looped: bool, start_order: i32, start_row: i32, passes: i32) -> SongSource {
    let mut indices = BTreeMap::new();
    let mut instruments = Vec::with_capacity(song.instruments.len());
    for (name, instrument) in &song.instruments {
        indices.insert(name.as_str(), instruments.len());
        instruments.push(compile_instrument(instrument, Some(song)));
    }
    let mut order = Vec::new();
    let mut song_index = Vec::new();
    let mut channels = 0;
    for (index, id) in song.order.iter().enumerate() {
        let Some(pattern) = song.patterns.get(id) else { continue }; // reported by validate
        song_index.push(index as i32);
        let tracks: Vec<CompiledTrack> = pattern
            .tracks
            .iter()
            .map(|track| CompiledTrack {
                instrument: indices.get(track.instrument.as_str()).copied(),
                events: track.notes.iter().map(|n| parse_event(n).unwrap_or_default()).collect(),
            })
            .collect();
        channels = channels.max(tracks.len());
        order.push(CompiledPattern { length: pattern.length.max(0), tracks });
    }
    let bpm = if song.bpm > 0.0 { song.bpm as f64 } else { 120.0 };
    let samples_per_row = MIX_RATE as f64 * 60.0 / (bpm * song.rows.max(1) as f64);
    let mut source = SongSource {
        instruments,
        order,
        song_index,
        channels: (0..channels)
            .map(|i| Channel { noise: Noise { state: 0x9E3779B9u32.wrapping_add((i as u32).wrapping_mul(7919)) }, ..Default::default() })
            .collect(),
        pending: vec![PendingEvent::default(); channels],
        samples_per_row,
        to_next_row: 0.0,
        volume: song.volume,
        swing: song.swing.clamp(0.0, 0.75),
        humanize_time: song.humanize_time.clamp(0.0, 0.05),
        humanize_volume: song.humanize_volume.clamp(0.0, 1.0),
        loop_to: -1,
        position: 0,
        row: 0,
        passes_left: if passes < 0 { -1 } else { (passes - 1).max(0) },
        played_position: -1,
        played_row: 0,
        frames: 0,
        last: false,
        ended: false,
        reverb_settings: song.reverb,
        delay_settings: song.delay,
        use_reverb: false,
        use_delay: false,
        reverb: Reverb::default(),
        delay: Delay::default(),
        bpm,
        muted: 0,
    };
    // The effects run only when something is sent to them.
    for instrument in &source.instruments {
        source.use_reverb |= instrument.settings.reverb > 0.0 && song.reverb.volume > 0.0;
        source.use_delay |= instrument.settings.delay > 0.0 && song.delay.volume > 0.0;
    }
    if source.use_reverb {
        source.reverb.prepare(MIX_RATE as f32);
    }
    if source.use_delay {
        let length = (song.delay.rows as f64).clamp(0.0, 64.0) * samples_per_row;
        source.delay.prepare(length.round().clamp(1.0, 4.0 * MIX_RATE as f64) as usize);
    }
    // loop_to counts in the song's order; the compiled order skips unknown patterns, so it is mapped.
    if looped && song.loop_to >= 0 && (song.loop_to as usize) < song.order.len() {
        let skipped = song.order[..song.loop_to as usize].iter().filter(|id| !song.patterns.contains_key(*id)).count() as i32;
        source.loop_to = (song.loop_to - skipped).min(source.order.len() as i32 - 1);
    }
    if source.order.iter().all(|p| p.length <= 0) {
        source.ended = true;
        return source;
    }
    // The start: the first pattern at or after `start_order` that exists (none: the beginning), and a row of it.
    if start_order > 0 {
        let at = source.song_index.partition_point(|i| *i < start_order);
        source.position = if at == source.song_index.len() { 0 } else { at as i32 };
    }
    let length = source.order[source.position as usize].length;
    source.row = if start_row > 0 && start_row < length { start_row } else { 0 };
    source
}

/// music::play_note: one channel playing one note until it is released and has faded.
pub(crate) struct NoteSource {
    instrument: [CompiledInstrument; 1],
    voice: Channel,
}

pub(crate) fn note_source(instrument: &Instrument, note: f32, volume: f32, song: Option<&Song>) -> NoteSource {
    let mut source = NoteSource { instrument: [compile_instrument(instrument, song)], voice: Channel::default() };
    source.voice.noise.state = 0x9E3779B9;
    let event = NoteEntry { kind: NoteKind::On, note, ..Default::default() };
    source.voice.start(&source.instrument, 0, &event, volume.max(0.0));
    source
}

impl MusicSource for NoteSource {
    fn render(&mut self, out: &mut [f32], frames: usize) -> bool {
        let dt = 1.0 / MIX_RATE as f32;
        for i in 0..frames {
            if !self.voice.sounding {
                return false;
            }
            let (mut left, mut right) = (0.0, 0.0);
            self.voice.render(&self.instrument, &mut left, &mut right, None, dt, false);
            out[2 * i] += left;
            out[2 * i + 1] += right;
        }
        self.voice.sounding
    }
    fn bpm(&self) -> f64 {
        120.0
    }
    fn set_bpm(&mut self, _bpm: f64) {}
    fn release(&mut self) {
        self.voice.release();
    }
}

/// The first `seconds` of a song as samples (stereo, interleaved, at 48000), without the mixer: for tests.
pub(crate) fn render_song(song: &Song, seconds: f64) -> Vec<f32> {
    let mut source = compile(song, false, 0, 0, -1);
    let frames = (seconds * MIX_RATE as f64) as usize;
    let mut out = vec![0.0; frames * 2];
    source.render(&mut out, frames);
    out
}
