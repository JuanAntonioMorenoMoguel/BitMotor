// Without the "game" feature nothing starts or stops the device.
#![cfg_attr(not(feature = "game"), allow(dead_code, unused_imports))]
//! The sound card, through cpal. Without one (or without the "device" feature) everything mixes in silence.
#[cfg(feature = "device")]
mod real {
    use crate::mixer::{mixer, MIX_RATE};
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::cell::RefCell;

    thread_local! {
        // cpal's stream is not Send: it lives on the main thread, and the callback on the audio thread.
        static STREAM: RefCell<Option<cpal::Stream>> = const { RefCell::new(None) };
    }

    fn open_stream() -> Result<cpal::Stream, String> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or("no output device")?;
        let config = cpal::StreamConfig { channels: 2, sample_rate: cpal::SampleRate(MIX_RATE), buffer_size: cpal::BufferSize::Default };
        let stream = device
            .build_output_stream(
                &config,
                |out: &mut [f32], _| {
                    out.fill(0.0);
                    let frames = out.len() / 2;
                    mixer().mix(out, frames);
                },
                |error| bitmotor_core::warn!("Audio device: {error}"),
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(stream)
    }

    pub fn start() -> bool {
        if open() {
            return true;
        }
        match open_stream() {
            Ok(stream) => {
                STREAM.with(|s| *s.borrow_mut() = Some(stream));
                true
            }
            Err(error) => {
                bitmotor_core::warn!("No audio device ({error}): the game plays in silence");
                false
            }
        }
    }

    pub fn stop() {
        STREAM.with(|s| s.borrow_mut().take()); // stops it and waits for the audio thread
    }

    pub fn open() -> bool {
        STREAM.with(|s| s.borrow().is_some())
    }
}

#[cfg(not(feature = "device"))]
mod real {
    pub fn start() -> bool {
        false
    }
    pub fn stop() {}
    pub fn open() -> bool {
        false
    }
}

pub(crate) use real::{open, start, stop};
