//! Ported from tests/Audio/AudioTests.cpp.
mod common;
use bitmotor_audio::{detail, music, set_paused, set_volume, stop_sounds, synth, Bus, Sound};
use bitmotor_core::files;
use common::*;

fn constant(value: f32, duration: f32, max_voices: i32) -> Sound {
    Sound::synth(duration, max_voices, move |_, _, _| value)
}

#[test]
fn sounds_mix_with_volume_and_pan() {
    let _l = lock();
    let tone = constant(0.5, 0.01, 5); // 480 samples
    tone.play(1.0, 1.0, 0.0);
    let out = detail::mix(400);
    assert!(near(out[0], 0.5, 1e-4) && near(out[1], 0.5, 1e-4));
    assert_eq!(detail::active_voices(), 1);
    detail::mix(200); // past its end
    assert_eq!(detail::active_voices(), 0);
    assert_eq!(peak_all(&detail::mix(100)), 0.0);

    tone.play(0.5, 1.0, -1.0); // half as loud, all to the left
    let out = detail::mix(100);
    assert!(near(out[0], 0.25, 1e-4));
    assert_eq!(out[1], 0.0);
    stop_sounds();
    assert_eq!(detail::active_voices(), 0);
}

#[test]
fn sounds_keep_their_voice_limit() {
    let _l = lock();
    let coin = constant(0.1, 1.0, 2);
    for _ in 0..5 {
        coin.play(1.0, 1.0, 0.0);
    }
    assert_eq!(detail::active_voices(), 2); // the oldest copies made room for the new ones
    let other = constant(0.1, 1.0, 5);
    other.play(1.0, 1.0, 0.0);
    assert_eq!(detail::active_voices(), 3);
    coin.stop();
    assert_eq!(detail::active_voices(), 1);
    // More sounds than voices: the oldest of all stops.
    let many = constant(0.01, 1.0, 100);
    for _ in 0..detail::MIX_VOICES + 10 {
        many.play(1.0, 1.0, 0.0);
    }
    assert_eq!(detail::active_voices(), detail::MIX_VOICES);
    Sound::default().play(1.0, 1.0, 0.0); // empty: nothing
    detail::reset();
    assert_eq!(detail::active_voices(), 0);
}

#[test]
fn synthesized_sounds_use_their_voice() {
    let _l = lock();
    // A saw that rises once per cycle: the pitch makes it rise faster.
    let saw = Sound::synth(1.0, 8, |v, _, dt| v.advance(0, 100.0, dt));
    saw.play(1.0, 2.0, 0.0);
    let out = detail::mix(240); // 240 samples at 200 Hz: one cycle
    assert!(near(out[2 * 120], 0.5, 0.01));
    detail::reset();

    let baked = constant(0.25, 0.5, 5).bake();
    assert!(near(baked.duration(), 0.5, 1e-4));
    assert_eq!(baked.samples().len() / 2, 24000);
    assert_eq!(baked.samples()[100], 0.25);
    baked.play(1.0, 2.0, 0.0); // a baked sound plays faster with the pitch
    detail::mix(12001);
    assert_eq!(detail::active_voices(), 0);
}

#[test]
fn sounds_decode_wav_files() {
    let _l = lock();
    let sound = Sound::from_memory(&wav(48000, &[16384; 100]), 8);
    assert!(sound.is_some());
    assert_eq!(sound.samples().len() / 2, 100);
    assert!(near(sound.samples()[0], 0.5, 1e-3));
    assert!(near(sound.samples()[1], 0.5, 1e-3)); // mono becomes both channels
    // Another sample rate is converted to the mixer's.
    let sound = Sound::from_memory(&wav(24000, &[8192; 100]), 8);
    assert_eq!(sound.samples().len() / 2, 200);
    assert!(near(sound.duration(), 200.0 / 48000.0, 1e-6));

    assert!(!Sound::from_memory(&[1, 2, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 8).is_some());
    let folder = temp_folder("Audio");
    assert!(files::write_bytes(folder.join("beep.wav"), &wav(48000, &[3000; 4800])));
    let sound = Sound::load(folder.join("beep.wav"), 8);
    assert!(near(sound.duration(), 0.1, 1e-4));
    assert!(!Sound::load(folder.join("missing.wav"), 8).is_some());
}

#[test]
fn sounds_decode_ogg_flac_and_mp3() {
    let cases: [(&str, &[u8]); 3] = [
        ("ogg", include_bytes!("fixtures/sine.ogg")),
        ("flac", include_bytes!("fixtures/sine.flac")),
        ("mp3", include_bytes!("fixtures/sine.mp3")),
    ];
    for (name, bytes) in cases {
        let samples = detail::decode_audio(bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        // 0.1 s at 22050 Hz becomes about 4800 frames at 48000 (MP3 adds a little silence at the start).
        let frames = samples.len() / 2;
        assert!((4700..=6500).contains(&frames), "{name}: {frames} frames");
        let peak = peak_all(&samples);
        assert!(peak > 0.08 && peak < 0.2, "{name}: peak {peak}"); // ffmpeg's sine is at 1/8
    }
}

#[test]
fn buses_follow_the_settings() {
    let _l = lock();
    let tone = constant(0.5, 10.0, 5);
    tone.play(1.0, 1.0, 0.0);
    set_volume(Bus::Sound, 0.5);
    assert_eq!(bitmotor_audio::volume(Bus::Sound), 0.5);
    detail::update(0.0);
    detail::mix(48000); // the volume glides there in a few milliseconds
    assert!(near(detail::mix(10)[0], 0.25, 1e-3));
    set_volume(Bus::Master, 0.0);
    detail::update(0.0);
    detail::mix(48000);
    assert!(near(detail::mix(10)[0], 0.0, 1e-4));
    detail::reset();
    assert_eq!(bitmotor_audio::volume(Bus::Master), 1.0);
}

#[test]
fn loud_mixes_are_softened() {
    let _l = lock();
    let loud = constant(1.0, 1.0, 10);
    for _ in 0..4 {
        loud.play(1.0, 1.0, 0.0);
    }
    let out = detail::mix(10);
    assert!(out[0] <= 1.0 && out[0] > 0.95);
    detail::reset();
    constant(0.7, 1.0, 5).play(1.0, 1.0, 0.0);
    assert!(near(detail::mix(10)[0], 0.7, 1e-5)); // quiet ones are untouched
}

#[test]
fn procedural_music_reads_its_parameters() {
    let _l = lock();
    music::set_param(0, 0.3);
    music::procedural(|m, _| m.params[0], 0.0, 120.0);
    assert!(music::is_playing());
    assert!(near(detail::mix(10)[0], 0.3, 1e-5));
    music::set_param(0, -0.2);
    assert_eq!(music::param(0), -0.2);
    assert!(near(detail::mix(10)[1], -0.2, 1e-5));
    music::set_param(9, 1.0); // out of range: ignored
    // 120 beats per minute: two each second.
    detail::reset();
    music::procedural(|_, _| 0.0, 0.0, 120.0);
    detail::mix(48000);
    assert!((music::beat() - 2.0).abs() < 1e-9);
    assert!(near(music::pulse(), 1.0, 1e-5));
    detail::mix(12000);
    assert!(music::pulse() < 0.1);
    music::set_tempo(60.0);
    assert!((music::beat() - 1.25).abs() < 1e-9);
    music::stop(0.0);
    assert!(!music::is_playing());
    assert_eq!(music::beat(), 0.0);
    assert_eq!(peak_all(&detail::mix(10)), 0.0);
}

#[test]
fn music_crossfades() {
    let _l = lock();
    music::procedural(|_, _| 0.4, 0.0, 120.0);
    detail::mix(10);
    music::procedural(|_, _| -0.4, 1.0, 120.0); // one second
    let out = detail::mix(24000);
    assert!(near(*out.last().unwrap(), 0.0, 1e-3)); // half way: one as loud as the other
    detail::mix(24000);
    assert!(near(detail::mix(10)[0], -0.4, 1e-4));
    music::stop(0.5);
    assert!(!music::is_playing());
    detail::mix(24001);
    assert_eq!(peak_all(&detail::mix(10)), 0.0);
    detail::update(0.0); // what faded out is freed here
}

#[test]
fn pause_muffles() {
    let _l = lock();
    // The highest note there is: +0.5, -0.5, +0.5...
    music::procedural(|m, _| if m.sample % 2 == 1 { -0.5 } else { 0.5 }, 0.0, 120.0);
    assert!(peak_all(&detail::mix(1000)) > 0.45);
    set_paused(true);
    assert!(bitmotor_audio::is_paused());
    detail::mix(48000);
    assert!(peak_all(&detail::mix(1000)) < 0.05);
    // Sound effects are not muffled.
    constant(0.3, 1.0, 5).play(1.0, 1.0, 0.0);
    assert!(peak_all(&detail::mix(100)) > 0.25);
    set_paused(false);
}

#[test]
fn music_plays_files() {
    let _l = lock();
    let folder = temp_folder("Audio");
    assert!(files::write_bytes(folder.join("loop.wav"), &wav(48000, &[16384; 1000])));
    assert!(music::play(folder.join("loop.wav"), 0.0, true));
    let out = detail::mix(3000); // three times through
    assert!(near(out[2 * 2500], 0.5, 1e-3));
    assert!(music::is_playing());
    assert!(music::play(folder.join("loop.wav"), 0.0, false)); // once
    detail::mix(1500);
    assert!(!music::is_playing());
    assert!(!music::play(folder.join("missing.ogg"), 0.5, true));
    assert!(files::write(folder.join("bad.mp3"), "not music"));
    assert!(!music::play(folder.join("bad.mp3"), 0.5, true));
}

#[test]
fn without_a_device_time_still_passes() {
    let _l = lock();
    constant(0.1, 0.5, 5).play(1.0, 1.0, 0.0);
    music::procedural(|_, _| 0.0, 0.0, 120.0);
    for _ in 0..60 {
        detail::update(1.0 / 60.0);
    }
    assert!((music::beat() - 2.0).abs() < 0.01);
    assert_eq!(detail::active_voices(), 0);
    assert!(!bitmotor_audio::available());
    assert_eq!(bitmotor_audio::sample_rate(), 48000);
    let _ = synth::TAU;
}

#[test]
fn a_wav_with_sample_rate_zero_is_rejected_without_a_panic() {
    // Found by fuzzing (bench/security): symphonia panics on it.
    let bytes: &[u8] = &[82, 73, 70, 70, 100, 31, 0, 0, 87, 65, 86, 69, 102, 109, 116, 32, 16, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 65, 0, 2, 0, 16, 0, 100, 97, 116, 97, 64, 31, 0, 0, 0, 30, 3, 171, 4, 53, 6, 195, 246, 72, 245, 212, 243, 254, 0, 34, 86, 62, 0, 0, 31];
    assert!(bitmotor_audio::detail::decode_audio(bytes).is_err());
}

#[test]
fn a_wav_header_with_sample_rate_zero_after_other_bytes_is_rejected_too() {
    // Also found by fuzzing: symphonia finds a RIFF header anywhere in the data.
    let bytes: &[u8] = &[82, 73, 178, 185, 155, 224, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 65, 0, 2, 0, 34, 0, 255, 82, 73, 70, 70, 100, 31, 0, 0, 87, 65, 86, 69, 102, 109, 116, 32, 16, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 65, 0, 2, 0, 16, 0, 100, 31, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 222, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 65, 0, 2, 0, 16, 0, 100, 97, 116, 97, 66, 31, 0, 0, 0, 30, 3, 171, 4, 50, 6, 195, 246, 72, 245, 212, 243, 254, 0, 34, 86, 255, 255, 255, 0, 0, 0, 0, 0, 0, 65, 0, 2, 0, 34, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 82, 73, 70, 70, 100, 31, 0, 0, 87, 65, 86, 69, 102, 109, 116, 32, 16, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 62, 0, 255, 255, 255, 255, 255, 0, 31, 255, 255, 255, 0, 86, 62, 49, 0, 31];
    assert!(bitmotor_audio::detail::decode_audio(bytes).is_err());
}
