//! Small building blocks to make sounds and music out of numbers, sample by sample. They run on the audio
//! thread (inside sound and procedural music functions), so they are tiny and never allocate.
//!     let phase = synth::advance(&mut voice.phase[0], synth::note_to_hz(69.0), dt);  // 440 Hz
//!     let sample = synth::square(phase, 0.5) * synth::fall(u, 1.0);

pub const TAU: f32 = std::f32::consts::TAU;

/// MIDI note number to frequency: 69 is A4 (440 Hz), 60 is middle C, +12 is an octave up.
pub fn note_to_hz(note: f32) -> f32 {
    440.0 * 2f32.powf((note - 69.0) / 12.0)
}

/// Moves an oscillator's phase (0..1) forward by `hz` for `dt` seconds and returns it.
pub fn advance(phase: &mut f32, hz: f32, dt: f32) -> f32 {
    *phase += hz * dt;
    *phase -= phase.floor();
    *phase
}

/// Waves over a phase in 0..1, from -1 to 1.
pub fn sine(phase: f32) -> f32 {
    (phase * TAU).sin()
}
pub fn saw(phase: f32) -> f32 {
    phase * 2.0 - 1.0
}
/// `width`: the part of the cycle that is up (0.5 square, 0.25 or 0.125 the thinner NES pulses).
pub fn square(phase: f32, width: f32) -> f32 {
    if phase < width { 1.0 } else { -1.0 }
}
pub fn triangle(phase: f32) -> f32 {
    1.0 - 4.0 * (phase - 0.5).abs()
}

/// Fast white noise, -1..1, with its own state (xorshift).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Noise {
    pub state: u32,
}

impl Default for Noise {
    fn default() -> Self {
        Self { state: 0x9E3779B9 }
    }
}

impl Noise {
    pub fn next(&mut self) -> f32 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 17;
        self.state ^= self.state << 5;
        (self.state & 0xFFFFFF) as f32 / 0x7FFFFF as f32 - 1.0
    }
}

/// One-pole low-pass. `k` in (0, 1]: 1 lets everything through, near 0 keeps only the lows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LowPass {
    pub y: f32,
}

impl LowPass {
    pub fn process(&mut self, x: f32, k: f32) -> f32 {
        self.y += (x - self.y) * k;
        self.y
    }
}

/// One-pole high-pass: near 0 keeps only the highs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HighPass {
    pub low: LowPass,
}

impl HighPass {
    pub fn process(&mut self, x: f32, k: f32) -> f32 {
        x - self.low.process(x, k)
    }
}

/// Fewer levels and a lower sample rate: the "8-bit" crunch. Holds each value `step` samples.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bitcrush {
    pub held: f32,
    pub counter: i32,
}

impl Bitcrush {
    pub fn process(&mut self, x: f32, step: i32, levels: f32) -> f32 {
        self.counter += 1;
        if self.counter >= step {
            self.counter = 0;
            self.held = if levels > 0.0 { (x * levels).round() / levels } else { x };
        }
        self.held
    }
}

/// Envelopes over u = time / duration (0..1).
/// 1 down to 0; `curve` > 1 falls faster at the start (percussive), < 1 holds and then drops.
pub fn fall(u: f32, curve: f32) -> f32 {
    (1.0 - u).max(0.0).powf(curve)
}

/// Up during the first `attack` of the sound, then down to 0 at the end.
pub fn attack_release(u: f32, attack: f32) -> f32 {
    if u < attack { u / attack } else { (1.0 - (u - attack) / (1.0 - attack)).max(0.0) }
}

/// Exponential decay over `seconds`: e^(-seconds * speed).
pub fn decay(seconds: f32, speed: f32) -> f32 {
    (-seconds * speed).exp()
}
