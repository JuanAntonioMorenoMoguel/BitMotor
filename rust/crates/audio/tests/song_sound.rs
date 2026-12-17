//! Ported from tests/Audio/SongSoundTests.cpp: version 2 of the BitMusic format (chords, row effects, the
//! resonant filter, unison, vibrato, glide, samples, swing, humanize, reverb, delay and stems).
mod common;
use bitmotor_audio::{detail, synth, EffectControl, Instrument, NoteEffect, NoteEntry, NoteKind, Pattern, Song, SongTrack};
use bitmotor_core::files;
use common::*;

/// How much the slope of the sound changes from one sample to the next: bright sounds change much more.
fn roughness(samples: &[f32], from: usize, to: usize) -> f32 {
    ((from + 2)..to).map(|i| (samples[2 * i] - 2.0 * samples[2 * (i - 1)] + samples[2 * (i - 2)]).abs()).sum()
}

fn flat(wave: &str) -> Instrument {
    Instrument { wave: wave.into(), attack: 0.0, decay: 0.0, release: 0.0, sustain: 1.0, ..Default::default() }
}

fn track(instrument: &str, notes: &[&str]) -> SongTrack {
    SongTrack { instrument: instrument.into(), notes: notes.iter().map(|n| n.to_string()).collect() }
}

/// One track of `notes` with `instrument`, played once.
fn one_track(instrument: Instrument, notes: &[&str]) -> Song {
    let mut song = Song { loop_to: -1, ..Default::default() };
    song.instruments.insert("lead".into(), instrument);
    song.patterns.insert("a".into(), Pattern { length: notes.len() as i32, tracks: vec![track("lead", notes)] });
    song.order = vec!["a".into()];
    song
}

fn render(song: &Song) -> Vec<f32> {
    song.render(1, 0)
}

fn is_mono(samples: &[f32]) -> bool {
    samples.chunks_exact(2).all(|f| f[0] == f[1])
}

#[test]
fn chords_and_row_effects_are_read_and_written() {
    let chord = NoteEntry::parse("C4+E4+G4:0.6 vol>0@4 pan=-0.5").expect("a chord");
    assert_eq!(chord.kind, NoteKind::On);
    assert_eq!(chord.note, 60.0);
    assert_eq!(chord.volume, 0.6);
    assert_eq!(chord.chord, vec![64.0, 67.0]);
    assert_eq!(
        chord.effects,
        vec![
            NoteEffect { target: EffectControl::Volume, value: 0.0, ramp: true, rows: 4.0 },
            NoteEffect { target: EffectControl::Pan, value: -0.5, ramp: false, rows: 1.0 },
        ]
    );
    assert_eq!(chord.to_string(), "C4+E4+G4:0.6 vol>0@4 pan=-0.5");
    // Effects alone, after "off", and every control.
    let fade = NoteEntry::parse("cut>-2 bend=0.5").expect("effects");
    assert!(fade.kind == NoteKind::Keep && fade.effects.len() == 2);
    assert_eq!(fade.to_string(), "cut>-2 bend=0.5");
    assert_eq!(NoteEntry::parse("off  vol=0").unwrap().to_string(), "off vol=0");
    assert_eq!(NoteEntry::parse("--- bend>12@0.5").unwrap().to_string(), "bend>12@0.5");
    // Not entries.
    for bad in ["C4+", "C4+X4", "C4+D4+E4+F4+G4+A4+B4+C5+D5", "C4 loud=1", "C4 vol=", "C4 vol=0@4", "C4 vol>0@0", "C4 garbage"] {
        assert!(NoteEntry::parse(bad).is_none(), "{bad}");
    }
}

#[test]
fn chords_play_every_note() {
    let sine = Instrument { volume: 0.25, ..flat("sine") };
    let chord = render(&one_track(sine.clone(), &["A4+E5", "off"]));
    let a = render(&one_track(sine.clone(), &["A4", "off"]));
    let e = render(&one_track(sine.clone(), &["E5", "off"]));
    assert_eq!(chord.len(), a.len());
    let n = chord.len().min(a.len()).min(e.len());
    let worst = (0..n).map(|i| (chord[i] - (a[i] + e[i])).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-5);
    // A new note cuts the whole chord.
    let cut = render(&one_track(sine, &["A4+E5", "A2", "off"]));
    assert!((rises(&cut, ROW + 100, 2 * ROW) - 13).abs() <= 1); // only A2 (110 Hz)
}

#[test]
fn row_effects_move_the_controls() {
    // A fade over 4 rows: loud at first, gone at the end.
    let out = render(&one_track(flat("sine"), &["A4 vol>0@4", "", "", "", "", "off"]));
    assert!(peak(&out, 0, 1000, 0) > 0.45);
    assert!(peak(&out, 2 * ROW - 500, 2 * ROW, 0) < 0.3);
    assert!(peak(&out, 4 * ROW + 10, 5 * ROW, 0) < 1e-6);
    // It stays at 0 for the next note, until it is set again.
    let out = render(&one_track(flat("sine"), &["A4 vol=0", "A4", "A4 vol=1", "off"]));
    assert_eq!(peak(&out, 0, 2 * ROW, 0), 0.0);
    assert!(peak(&out, 2 * ROW + 10, 3 * ROW, 0) > 0.45);
    // Pan: all to the left.
    let out = render(&one_track(flat("sine"), &["A4 pan=-1", "off"]));
    assert_eq!(peak(&out, 0, ROW, 1), 0.0);
    assert!(peak(&out, 0, ROW, 0) > 0.45);
    // Bend an octave up: twice the cycles.
    let out = render(&one_track(flat("square"), &["A4 bend=12", "off"]));
    assert!((rises(&out, 0, 4800) - 88).abs() <= 1);
}

#[test]
fn the_resonant_filter_shapes_the_sound() {
    let saw = flat("saw");
    let open = render(&one_track(saw.clone(), &["A3", "off"]));
    let closed = render(&one_track(Instrument { cutoff: 400.0, ..saw.clone() }, &["A3", "off"]));
    assert!(roughness(&closed, 1000, ROW) < 0.5 * roughness(&open, 1000, ROW));
    // Resonance makes it ring louder around the cutoff.
    let ringing = render(&one_track(Instrument { cutoff: 400.0, resonance: 0.9, ..saw }, &["A3", "off"]));
    assert!(peak(&ringing, 1000, ROW, 0) > peak(&closed, 1000, ROW, 0));
    // A high-pass takes away the lows: a low sine almost disappears.
    let low = Instrument { cutoff: 2000.0, filter: "highpass".into(), ..flat("sine") };
    assert!(peak(&render(&one_track(low, &["A2", "off"])), 1000, ROW, 0) < 0.05);
    // The envelope opens the filter: brighter at the start than once it has decayed.
    let pluck = Instrument { decay: 0.1, sustain: 0.5, cutoff: 300.0, filter_env: 4.0, ..flat("saw") };
    let plucked = render(&one_track(pluck, &["A3", "", "", "off"]));
    assert!(roughness(&plucked, 0, 2000) > roughness(&plucked, 2 * ROW, 2 * ROW + 2000));
}

#[test]
fn unison_voices_spread_and_detune() {
    let mono = render(&one_track(flat("saw"), &["A3", "off"]));
    assert!(is_mono(&mono));
    let wide = Instrument { voices: 4, detune: 20.0, spread: 1.0, ..flat("saw") };
    let stereo = render(&one_track(wide.clone(), &["A3", "off"]));
    let difference = stereo.chunks_exact(2).map(|f| (f[0] - f[1]).abs()).fold(0.0, f32::max);
    assert!(difference > 0.05);
    // As loud as one voice, more or less.
    assert!(peak(&stereo, 0, ROW, 0) < 2.5 * peak(&mono, 0, ROW, 0));
    // Detuned without spread: still mono.
    assert!(is_mono(&render(&one_track(Instrument { spread: 0.0, ..wide }, &["A3", "off"]))));
}

#[test]
fn vibrato_and_glide_move_the_pitch() {
    let square = Instrument { glide: 0.1, ..flat("square") };
    // From A4 to A5 in 0.1 s: fewer cycles while it slides up than once it has arrived.
    let out = render(&one_track(square.clone(), &["A4", "A5", "", "off"]));
    let gliding = rises(&out, ROW, ROW + 2400);
    let arrived = rises(&out, ROW + 4800, ROW + 7200);
    assert!(gliding < arrived - 5);
    assert!((arrived - 44).abs() <= 1);
    // Without glide it jumps at once.
    let square = Instrument { glide: 0.0, ..square };
    let out = render(&one_track(square.clone(), &["A4", "A5", "", "off"]));
    assert!((rises(&out, ROW, ROW + 2400) - 44).abs() <= 1);
    // Vibrato: the pitch wobbles, so short windows count different cycles.
    let square = Instrument { vibrato: 2.0, vibrato_rate: 4.0, ..square };
    let out = render(&one_track(square, &["A4", "", "", "", "", "", "", "off"]));
    let (fast, slow) = (rises(&out, 0, 6000), rises(&out, 6000, 12000));
    assert!((fast - slow).abs() >= 3);
}

#[test]
fn swing_and_humanize_move_the_notes() {
    let mut song = one_track(flat("square"), &["", "A4", "off"]);
    let straight = render(&song);
    assert!(peak(&straight, ROW + 10, ROW + 100, 0) > 0.4);
    song.swing = 0.5;
    let swung = render(&song);
    assert_eq!(peak(&swung, ROW + 10, ROW + ROW / 2 - 10, 0), 0.0); // half a row late
    assert!(peak(&swung, ROW + ROW / 2 + 10, 2 * ROW, 0) > 0.4);
    // Even rows are not moved.
    let mut song = one_track(flat("square"), &["A4", "off"]);
    song.swing = 0.5;
    assert!(peak(&render(&song), 10, 100, 0) > 0.4);
    // Humanize: a little late and softer, the same every time.
    let mut song = one_track(flat("square"), &["A4", "A4", "A4", "A4", "off"]);
    let plain = render(&song);
    song.humanize_time = 0.02;
    song.humanize_volume = 0.5;
    let human = render(&song);
    assert!(human == render(&song));
    assert!(human != plain);
    assert!(peak(&human, 0, 4 * ROW, 0) <= peak(&plain, 0, 4 * ROW, 0));
}

#[test]
fn reverb_and_delay_leave_a_tail() {
    let click = flat("square");
    let mut song = one_track(click.clone(), &["A4", "off"]);
    let dry = render(&song).len() / 2;
    // The reverb: it goes on after the note, and then it ends.
    song.instruments.get_mut("lead").unwrap().reverb = 0.5;
    let wet = render(&song);
    assert!(wet.len() / 2 > dry + 4800);
    assert!(peak(&wet, ROW + 100, ROW + 4800, 0) > 0.01);
    assert!(peak(&wet, wet.len() / 2 - 100, wet.len() / 2, 0) < 0.001);
    // Without a send there is no reverb, even with its settings.
    song.instruments.get_mut("lead").unwrap().reverb = 0.0;
    song.reverb.size = 1.0;
    assert_eq!(render(&song).len() / 2, dry);
    // The delay: an echo every 3 rows, first on the left and then on the right.
    let mut song = one_track(Instrument { delay: 1.0, ..click }, &["A4", "off"]);
    song.delay.feedback = 0.5;
    song.delay.damping = 0.0;
    let echo = render(&song);
    assert!(peak(&echo, 3 * ROW + 100, 4 * ROW, 0) > 0.2);
    assert!(peak(&echo, 3 * ROW + 100, 4 * ROW, 1) < 1e-6);
    assert!(peak(&echo, 6 * ROW + 100, 7 * ROW, 1) > 0.1);
    assert!(peak(&echo, 6 * ROW + 100, 7 * ROW, 0) < 1e-6);
    assert!(echo.len() / 2 > 9 * ROW);
}

#[test]
fn songs_render_stems() {
    let mut song = Song { loop_to: -1, ..Default::default() };
    song.instruments.insert("a".into(), Instrument { reverb: 0.3, ..flat("square") });
    song.instruments.insert("b".into(), Instrument { delay: 0.4, ..flat("saw") });
    song.patterns.insert("p".into(), Pattern { length: 4, tracks: vec![track("a", &["A4", "", "off"]), track("b", &["", "C4", "", "off"])] });
    song.order = vec!["p".into()];
    let all = render(&song);
    let (first, second) = (song.render(1, 0b10), song.render(1, 0b01));
    let worst = (0..all.len())
        .map(|i| (all[i] - (first.get(i).copied().unwrap_or(0.0) + second.get(i).copied().unwrap_or(0.0))).abs())
        .fold(0.0, f32::max);
    assert!(worst < 1e-4);
}

#[test]
fn samples_play_at_their_pitch() {
    // A 16-bit WAV of 0.5 s of a 440 Hz sine at 48000 Hz, next to the song.
    let folder = temp_folder("Samples");
    let tone: Vec<i16> = (0..24000).map(|i| (16000.0 * (synth::TAU as f64 * 440.0 * i as f64 / 48000.0).sin()).round() as i16).collect();
    assert!(files::write_bytes(folder.join("drums").join("tone.wav"), &wav(48000, &tone)));

    let tone = Instrument { sample: "drums/tone.wav".into(), sample_note: 69.0, volume: 1.0, ..flat("sample") };
    let song = one_track(tone.clone(), &["A5", "", "", "off"]);
    assert!(song.save(folder.join("song.bitmusic")));
    let mut loaded = Song::load(folder.join("song.bitmusic")).expect("the song");
    assert_eq!(loaded.samples.len(), 1);
    let out = render(&loaded);
    assert!((rises(&out, 100, 4900) - 88).abs() <= 2); // A5: twice as fast
    assert!(peak(&out, 100, 4900, 0) > 0.4);
    // At twice the speed the 0.5 s file lasts 0.25 s: silence after it, unless it loops.
    assert!(peak(&out, 12000 + 100, 3 * ROW, 0) < 1e-6);
    loaded.instruments.get_mut("lead").unwrap().sample_loop = true;
    assert!(peak(&render(&loaded), 12000 + 100, 3 * ROW, 0) > 0.4);
    // A single note of it (an editor trying the instrument) plays the song's file.
    let mut note = vec![0.0; 2 * 4800];
    detail::note_source(&loaded.instruments["lead"], 69.0, 1.0, Some(&loaded)).render(&mut note, 4800);
    assert!((rises(&note, 100, 4800) - 43).abs() <= 2);
    note.fill(0.0);
    detail::note_source(&loaded.instruments["lead"], 69.0, 1.0, None).render(&mut note, 4800);
    assert_eq!(peak(&note, 0, 4800, 0), 0.0);
    // Without its file it is silent (and the song still loads).
    assert_eq!(peak(&render(&one_track(tone, &["A4", "off"])), 0, ROW, 0), 0.0);
}
