//! The song synthesizer's building blocks that keep buffers or need more than one sample of state: the
//! resonant filter of an instrument and the song's reverb and delay. docs/BitMusic.md describes exactly what
//! they do; keep both in step. They run on the audio thread: they only allocate in prepare.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum FilterMode {
    #[default]
    LowPass,
    HighPass,
    BandPass,
}

/// A state-variable filter (topology-preserving transform): low-pass, high-pass or band-pass with resonance.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct StateVariableFilter {
    ic1: f32,
    ic2: f32,
}

impl StateVariableFilter {
    /// `hz`: the cutoff (clamped to 20 Hz .. 0.45 of the rate); `resonance` 0..1.
    pub fn process(&mut self, x: f32, hz: f32, resonance: f32, mode: FilterMode, rate: f32) -> f32 {
        let fc = hz.max(20.0).min(0.45 * rate);
        let g = (std::f32::consts::PI * fc / rate).tan();
        let k = 2.0 * (1.0 - 0.97 * resonance.clamp(0.0, 1.0));
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        match mode {
            FilterMode::HighPass => x - k * v1 - v2,
            FilterMode::BandPass => v1,
            FilterMode::LowPass => v2,
        }
    }
}

#[derive(Clone, Default)]
struct CombFilter {
    buffer: Vec<f32>,
    at: usize,
    store: f32,
}

impl CombFilter {
    fn process(&mut self, input: f32, feedback: f32, damp: f32) -> f32 {
        let output = self.buffer[self.at];
        self.store = output * (1.0 - damp) + self.store * damp;
        self.buffer[self.at] = input + self.store * feedback;
        self.at += 1;
        if self.at >= self.buffer.len() {
            self.at = 0;
        }
        output
    }
}

#[derive(Clone, Default)]
struct AllpassFilter {
    buffer: Vec<f32>,
    at: usize,
}

impl AllpassFilter {
    fn process(&mut self, input: f32) -> f32 {
        let buffered = self.buffer[self.at];
        self.buffer[self.at] = input + buffered * 0.5;
        self.at += 1;
        if self.at >= self.buffer.len() {
            self.at = 0;
        }
        buffered - input
    }
}

/// A stereo reverb after Freeverb (Jezar at Dreampoint, public domain): eight parallel comb filters with
/// damping and four allpass filters per side, the right side's delays 23 samples longer.
#[derive(Clone, Default)]
pub(crate) struct Reverb {
    comb: [[CombFilter; 8]; 2],
    allpass: [[AllpassFilter; 4]; 2],
    quiet: usize,
}

impl Reverb {
    pub fn prepare(&mut self, rate: f32) {
        const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
        const ALLPASSES: [usize; 4] = [556, 441, 341, 225];
        let scale = rate / 44100.0;
        for side in 0..2 {
            let spread = if side == 0 { 0 } else { 23 };
            for (i, &c) in COMBS.iter().enumerate() {
                self.comb[side][i] = CombFilter { buffer: vec![0.0; (((c + spread) as f32 * scale) as usize).max(1)], ..Default::default() };
            }
            for (i, &a) in ALLPASSES.iter().enumerate() {
                self.allpass[side][i] = AllpassFilter { buffer: vec![0.0; (((a + spread) as f32 * scale) as usize).max(1)], at: 0 };
            }
        }
    }

    /// `size`, `damping` and `width` 0..1. Adds the reverb of the input (left and right summed) to `left`
    /// and `right`.
    #[allow(clippy::too_many_arguments)]
    pub fn process(&mut self, in_left: f32, in_right: f32, size: f32, damping: f32, width: f32, volume: f32, left: &mut f32, right: &mut f32) {
        let input = (in_left + in_right) * 0.015;
        let feedback = size.clamp(0.0, 1.0) * 0.28 + 0.7;
        let damp = damping.clamp(0.0, 1.0) * 0.4;
        let mut out = [0.0f32; 2];
        for side in 0..2 {
            for comb in &mut self.comb[side] {
                out[side] += comb.process(input, feedback, damp);
            }
            for allpass in &mut self.allpass[side] {
                out[side] = allpass.process(out[side]);
            }
        }
        let w = width.clamp(0.0, 1.0);
        let wet = 3.0 * volume;
        let wet1 = wet * (w / 2.0 + 0.5);
        let wet2 = wet * ((1.0 - w) / 2.0);
        let l = out[0] * wet1 + out[1] * wet2;
        let r = out[1] * wet1 + out[0] * wet2;
        self.quiet = if l.abs() + r.abs() < 1e-6 { self.quiet + 1 } else { 0 };
        *left += l;
        *right += r;
    }

    /// It has been silent for longer than its longest comb: nothing is left in it.
    pub fn silent(&self) -> bool {
        self.quiet > self.comb[1][7].buffer.len() + 64
    }
}

/// A stereo echo of `length` samples with feedback and darkening repeats; ping-pong bounces it left to right.
#[derive(Clone, Default)]
pub(crate) struct Delay {
    left: Vec<f32>,
    right: Vec<f32>,
    length: usize,
    at: usize,
    quiet: usize,
    damp_left: f32,
    damp_right: f32,
}

impl Delay {
    pub fn prepare(&mut self, length: usize) {
        self.length = length.max(1);
        self.left = vec![0.0; self.length];
        self.right = vec![0.0; self.length];
        self.at = 0;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn process(&mut self, in_left: f32, in_right: f32, feedback: f32, damping: f32, ping_pong: bool, volume: f32, left: &mut f32, right: &mut f32) {
        let fb = feedback.clamp(0.0, 0.95);
        let k = 1.0 - 0.9 * damping.clamp(0.0, 1.0);
        let (l, r) = (self.left[self.at], self.right[self.at]);
        self.damp_left += (l - self.damp_left) * k;
        self.damp_right += (r - self.damp_right) * k;
        let (write_left, write_right) = if ping_pong {
            ((in_left + in_right) * 0.5 + self.damp_right * fb, self.damp_left * fb)
        } else {
            (in_left + self.damp_left * fb, in_right + self.damp_right * fb)
        };
        self.left[self.at] = write_left;
        self.right[self.at] = write_right;
        self.at += 1;
        if self.at >= self.length {
            self.at = 0;
        }
        self.quiet = if write_left.abs() + write_right.abs() < 1e-6 { self.quiet + 1 } else { 0 };
        *left += l * volume;
        *right += r * volume;
    }

    /// Everything in the line has been silent for a whole turn.
    pub fn silent(&self) -> bool {
        self.quiet > self.length
    }
}
