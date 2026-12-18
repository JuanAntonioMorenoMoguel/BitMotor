#![allow(dead_code)]
use std::sync::{Mutex, MutexGuard};

/// The mixer is shared by the whole process: tests that use it take turns.
pub fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    bitmotor_audio::detail::reset();
    guard
}

/// 120 beats per minute, 4 rows per beat: a row is 0.125 s, 6000 samples.
pub const ROW: usize = 6000;

/// The loudest sample of a channel between two frames.
pub fn peak(samples: &[f32], from: usize, to: usize, channel: usize) -> f32 {
    let to = to.min(samples.len() / 2);
    (from..to).map(|i| samples[2 * i + channel].abs()).fold(0.0, f32::max)
}

/// The loudest sample of both channels from a frame on.
pub fn peak_all(samples: &[f32]) -> f32 {
    samples.iter().map(|s| s.abs()).fold(0.0, f32::max)
}

/// Zero crossings from - to + between two frames: the frequency of a plain wave.
pub fn rises(samples: &[f32], from: usize, to: usize) -> i32 {
    ((from + 1)..to).filter(|&i| samples[2 * (i - 1)] < 0.0 && samples[2 * i] >= 0.0).count() as i32
}

/// A 16-bit mono WAV file in memory.
pub fn wav(rate: u32, samples: &[i16]) -> Vec<u8> {
    let mut out = Vec::new();
    let bytes = samples.len() as u32 * 2;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&bytes.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

pub fn temp_folder(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join("BitMotorRustTests").join(name);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

pub fn near(a: f32, b: f32, tolerance: f32) -> bool {
    (a - b).abs() <= tolerance
}
