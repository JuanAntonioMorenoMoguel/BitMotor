//! WAV, FLAC, MP3 and OGG Vorbis with symphonia, turned into stereo at the mix rate (48000) with linear
//! resampling: whole (sounds) or as they play (music).
use crate::mixer::{MusicSource, MIX_RATE};
use std::io::Cursor;
use std::sync::Arc;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// The longest decoded sound: an hour at 48000 stereo (a hostile file cannot ask for more memory).
const MOST_FRAMES: usize = MIX_RATE as usize * 3600;

/// A decoder reading from bytes in memory, giving stereo frames at 48000.
pub(crate) struct Stream {
    bytes: Arc<[u8]>,
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track: u32,
    /// Source frames per output frame.
    step: f64,
    /// Decoded stereo frames at the source's rate, and where the next output frame is in them.
    buffer: Vec<f32>,
    position: f64,
    ended: bool,
    scratch: Option<SampleBuffer<f32>>,
}

const NOT_AUDIO: &str = "not a WAV, FLAC, MP3 or OGG file";

impl Stream {
    pub fn open(bytes: Arc<[u8]>) -> Result<Stream, String> {
        // symphonia panics on a WAV whose sample rate is 0 (a broken file, not a reason to stop the game).
        if wav_rate_is_zero(&bytes) {
            return Err("its sample rate is 0".into());
        }
        let source = MediaSourceStream::new(Box::new(Cursor::new(bytes.clone())), MediaSourceStreamOptions::default());
        let probed = symphonia::default::get_probe()
            .format(&Hint::new(), source, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
            .map_err(|_| NOT_AUDIO.to_string())?;
        let format = probed.format;
        let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or_else(|| NOT_AUDIO.to_string())?;
        let rate = track.codec_params.sample_rate.unwrap_or(MIX_RATE).clamp(1000, 384_000);
        let decoder = symphonia::default::get_codecs()
            .make(&track.codec_params, &DecoderOptions::default())
            .map_err(|e| format!("cannot decode it ({e})"))?;
        let track = track.id;
        Ok(Stream { bytes, format, decoder, track, step: rate as f64 / MIX_RATE as f64, buffer: Vec::new(), position: 0.0, ended: false, scratch: None })
    }

    /// Decodes the next packet into the buffer. false at the end (or on an error that ends the stream).
    fn decode_more(&mut self) -> bool {
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(_) => return false,
            };
            if packet.track_id() != self.track {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    let spec = *decoded.spec();
                    let channels = spec.channels.count().max(1);
                    let frames = decoded.frames();
                    if self.scratch.as_ref().is_none_or(|s| s.capacity() < frames * channels) {
                        self.scratch = Some(SampleBuffer::new(decoded.capacity() as u64, spec));
                    }
                    let scratch = self.scratch.as_mut().unwrap();
                    scratch.copy_interleaved_ref(decoded);
                    let samples = scratch.samples();
                    for f in 0..samples.len() / channels {
                        let l = samples[f * channels];
                        let r = if channels > 1 { samples[f * channels + 1] } else { l };
                        self.buffer.push(if l.is_finite() { l } else { 0.0 });
                        self.buffer.push(if r.is_finite() { r } else { 0.0 });
                    }
                    return true;
                }
                Err(Error::DecodeError(_)) => continue, // a damaged packet: skip it
                Err(_) => return false,
            }
        }
    }

    /// Adds (or writes, with `add` false) up to `frames` stereo frames to `out`. Returns how many: fewer at the end.
    pub fn read(&mut self, out: &mut [f32], frames: usize, add: bool) -> usize {
        let mut done = 0;
        while done < frames {
            let at = self.position as usize;
            while !self.ended && at + 1 >= self.buffer.len() / 2 {
                if !self.decode_more() {
                    self.ended = true;
                }
            }
            let available = self.buffer.len() / 2;
            if at >= available {
                break;
            }
            let t = (self.position - at as f64) as f32;
            let next = (at + 1).min(available - 1);
            let l = self.buffer[2 * at] + (self.buffer[2 * next] - self.buffer[2 * at]) * t;
            let r = self.buffer[2 * at + 1] + (self.buffer[2 * next + 1] - self.buffer[2 * at + 1]) * t;
            if add {
                out[2 * done] += l;
                out[2 * done + 1] += r;
            } else {
                out[2 * done] = l;
                out[2 * done + 1] = r;
            }
            done += 1;
            self.position += self.step;
            // Forget what was played, now and then.
            let used = self.position as usize;
            if used > 8192 {
                self.buffer.drain(..used * 2);
                self.position -= used as f64;
            }
        }
        done
    }

    /// Back to the start (a new decoder over the same bytes).
    pub fn rewind(&mut self) -> bool {
        match Stream::open(self.bytes.clone()) {
            Ok(fresh) => {
                *self = fresh;
                true
            }
            Err(_) => false,
        }
    }
}

/// Decodes WAV, FLAC, MP3 or OGG into stereo at 48000.
pub(crate) fn decode_audio(bytes: &[u8]) -> Result<Vec<f32>, String> {
    let mut stream = Stream::open(Arc::from(bytes))?;
    let mut out = Vec::new();
    let mut block = vec![0.0f32; 2 * 4096];
    loop {
        let read = stream.read(&mut block, 4096, false);
        out.extend_from_slice(&block[..read * 2]);
        if read < 4096 || out.len() / 2 >= MOST_FRAMES {
            break;
        }
    }
    if out.is_empty() {
        return Err("it has no sound in it".into());
    }
    Ok(out)
}

/// A file streamed as it plays.
pub(crate) struct FileSource {
    stream: Stream,
    looped: bool,
    bpm: f64,
}

impl FileSource {
    pub fn new(bytes: Vec<u8>, looped: bool) -> Result<FileSource, String> {
        Ok(FileSource { stream: Stream::open(Arc::from(bytes))?, looped, bpm: 120.0 })
    }
}

impl MusicSource for FileSource {
    fn render(&mut self, out: &mut [f32], frames: usize) -> bool {
        let mut done = 0;
        let mut rewound = false;
        while done < frames {
            let read = self.stream.read(&mut out[done * 2..], frames - done, true);
            done += read;
            if done < frames {
                // The end: back to the start, unless it plays once (or is empty and would loop forever).
                if !self.looped || (read == 0 && rewound) || !self.stream.rewind() {
                    return false;
                }
                rewound = read == 0;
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
}

/// A RIFF/WAVE header whose "fmt " chunk says 0 samples per second. symphonia looks for the header anywhere
/// in the data, so every "RIFF....WAVE" counts.
fn wav_rate_is_zero(bytes: &[u8]) -> bool {
    (0..bytes.len().saturating_sub(11)).any(|start| {
        if &bytes[start..start + 4] != b"RIFF" || &bytes[start + 8..start + 12] != b"WAVE" {
            return false;
        }
        let mut at = start + 12;
        while at + 8 <= bytes.len() {
            let size = u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]]) as usize;
            if &bytes[at..at + 4] == b"fmt " {
                return bytes.get(at + 12..at + 16).is_some_and(|r| r == [0, 0, 0, 0]);
            }
            at = at.saturating_add(8).saturating_add(size).saturating_add(size & 1);
        }
        false
    })
}
