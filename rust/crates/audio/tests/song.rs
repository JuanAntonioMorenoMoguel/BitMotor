//! Ported from tests/Audio/SongTests.cpp.
mod common;
use bitmotor_audio::{detail, music, note_name, parse_note, Instrument, NoteEntry, NoteKind, Pattern, Song, SongTrack};
use common::*;

const SIMPLE: &str = r#"{
  "Format": "bitmusic", "Version": 1, "Bpm": 120, "Rows": 4, "Volume": 1, "Loop": -1,
  "Instruments": {
    "lead": {"Wave": "square", "Volume": 0.5, "Attack": 0, "Decay": 0, "Sustain": 1, "Release": 0}
  },
  "Patterns": {
    "a": {"Length": 4, "Tracks": [{"Instrument": "lead", "Notes": ["A4", "", "off", "C4:0.5"]}]}
  },
  "Order": ["a", "a"]
}"#;

fn simple() -> Song {
    Song::parse(SIMPLE, "song").expect("the simple song")
}

/// The same song as SIMPLE, built in code.
fn simple_song() -> Song {
    let mut song = Song { loop_to: -1, ..Default::default() };
    let lead = Instrument { attack: 0.0, decay: 0.0, release: 0.0, sustain: 1.0, ..Default::default() };
    song.instruments.insert("lead".into(), lead);
    let notes = ["A4", "", "off", "C4:0.5"].map(String::from).to_vec();
    song.patterns.insert("a".into(), Pattern { length: 4, tracks: vec![SongTrack { instrument: "lead".into(), notes }] });
    song.order = vec!["a".into(), "a".into()];
    song
}

#[test]
fn notes_have_names() {
    assert_eq!(parse_note("C4"), Some(60.0));
    assert_eq!(parse_note("A4"), Some(69.0));
    assert_eq!(parse_note("F#3"), Some(54.0));
    assert_eq!(parse_note("Bb2"), Some(46.0));
    assert_eq!(parse_note("c-1"), Some(0.0));
    assert_eq!(parse_note("60"), Some(60.0));
    assert_eq!(parse_note("61.5"), Some(61.5));
    for bad in ["H4", "C", "C10", "200", "", "C+4"] {
        assert_eq!(parse_note(bad), None, "{bad}");
    }
}

#[test]
fn songs_are_read_and_written() {
    let song = simple();
    assert_eq!(song.bpm, 120.0);
    assert_eq!(song.instruments.len(), 1);
    assert_eq!(song.instruments["lead"].wave, "square");
    assert_eq!(song.instruments["lead"].width, 0.5); // missing fields keep their defaults
    assert_eq!(song.patterns["a"].tracks[0].notes[3], "C4:0.5");
    assert!((song.duration() - 1.0).abs() < 1e-9); // 8 rows of 0.125 s

    let file = temp_folder("Songs").join("simple.bitmusic");
    assert!(song.save(&file));
    let again = Song::load(&file).expect("saved song");
    assert_eq!(again.order.len(), 2);
    assert_eq!(again.patterns["a"].length, 4);
    assert_eq!(again.instruments["lead"].volume, 0.5);
    assert_eq!(again, song);
    // Not a song, a broken one, or one that cannot play.
    assert!(Song::parse(r#"{"Format": "bitsprite"}"#, "song").is_none());
    assert!(Song::parse("{", "song").is_none());
    assert!(Song::parse(r#"{"Format": "bitmusic", "Bpm": 0}"#, "song").is_none());
    assert!(Song::load(file.parent().unwrap().join("missing.bitmusic")).is_none());
    // Unknown names and notes are only warnings: playing skips them.
    let odd = Song::parse(
        r#"{"Format": "bitmusic",
        "Patterns": {"p": {"Length": 2, "Tracks": [{"Instrument": "nobody", "Notes": ["X9"]}]}},
        "Order": ["p", "missing"]}"#,
        "song",
    )
    .expect("odd song");
    assert!((odd.duration() - 0.25).abs() < 1e-9);
}

#[test]
fn songs_play_their_notes() {
    let out = detail::render_song(&simple(), 1.2);
    // Row 0: A4 (440 Hz) at the instrument's volume.
    assert!(near(peak(&out, 0, ROW, 0), 0.5, 1e-5));
    assert!((rises(&out, 0, 2 * ROW) - 110).abs() <= 1); // 0.25 s at 440 Hz
    // Row 1 keeps it; row 2 releases it (release 0: silence at once).
    assert!(near(peak(&out, ROW, 2 * ROW, 0), 0.5, 1e-5));
    assert_eq!(peak(&out, 2 * ROW + 1, 3 * ROW, 0), 0.0);
    // Row 3: C4 at half volume, which goes on into the next pattern's row 0, where A4 starts again.
    assert!(near(peak(&out, 3 * ROW + 10, 4 * ROW, 0), 0.25, 1e-5));
    assert!((rises(&out, 3 * ROW, 4 * ROW) - 33).abs() <= 1); // 0.125 s at 261.6 Hz
    assert!(near(peak(&out, 4 * ROW + 10, 5 * ROW, 0), 0.5, 1e-5));
    // Loop -1: after the order, the last note is released and the song is over.
    assert_eq!(peak(&out, 8 * ROW + 1, out.len() / 2, 0), 0.0);
}

#[test]
fn songs_loop_and_end() {
    let mut song = simple();
    let mut block = vec![0.0; 2 * (48000 + 100)];
    let mut once = detail::song_source(&song, true, 0, 0, -1); // the song's loop is -1: it ends anyway
    assert!(!once.render(&mut block, 48000 + 100));
    song.loop_to = 1;
    let mut looping = detail::song_source(&song, true, 0, 0, -1);
    assert!(looping.render(&mut block, 48000));
    block.fill(0.0);
    assert!(looping.render(&mut block, 48000)); // still playing pattern "a" again
    assert!(near(peak(&block, 0, ROW, 0), 0.5, 1e-5));
    let mut unlooped = detail::song_source(&song, false, 0, 0, -1); // music::play_song(song, fade, false)
    let mut longer = vec![0.0; 2 * 60000];
    assert!(!unlooped.render(&mut longer, 60000));
    // An empty song ends at once.
    assert!(!detail::song_source(&Song::default(), true, 0, 0, -1).render(&mut block, 10));
}

#[test]
fn instruments_shape_the_sound() {
    let mut song = simple();
    let set = |song: &mut Song, lead: Instrument| {
        song.instruments.insert("lead".into(), lead);
    };
    // An envelope: 0.1 s up, 0.1 s down to half, then held.
    let lead = Instrument { attack: 0.1, decay: 0.1, sustain: 0.5, wave: "sine".into(), ..song.instruments["lead"].clone() };
    set(&mut song, lead);
    let out = detail::render_song(&song, 0.25);
    assert!(peak(&out, 0, 480, 0) < 0.06); // the first 10 ms: still rising
    assert!(peak(&out, 4500, 5000, 0) > 0.45); // the top, at 0.1 s
    assert!(near(peak(&out, 11000, 12000, 0), 0.25, 0.005)); // held at half
    // Panned right: nothing on the left.
    set(&mut song, Instrument { pan: 1.0, ..Default::default() });
    let out = detail::render_song(&song, 0.1);
    assert_eq!(peak(&out, 0, 4800, 0), 0.0);
    assert!(peak(&out, 0, 4800, 1) > 0.4);
    // A sweep down: fewer cycles in the same time.
    let lead = Instrument { sustain: 1.0, wave: "square".into(), ..Default::default() };
    set(&mut song, lead.clone());
    let plain = detail::render_song(&song, 0.1);
    set(&mut song, Instrument { sweep: -12.0, sweep_time: 0.01, ..lead.clone() });
    let swept = detail::render_song(&song, 0.1);
    assert!((rises(&plain, 0, 4800) - 44).abs() <= 1);
    assert!((rises(&swept, 0, 4800) - 23).abs() <= 2); // an octave down after 10 ms
    // Noise, crushed: few distinct levels.
    set(&mut song, Instrument { wave: "noise".into(), crush: 2, ..lead });
    let out = detail::render_song(&song, 0.05);
    for i in 100..2400 {
        assert!((out[2 * i] * 2.0 - (out[2 * i] * 2.0).round()).abs() < 1e-4); // -0.5, 0 or 0.5
    }
}

#[test]
fn note_entries_are_read_and_written() {
    let c = NoteEntry::parse(" C4:0.5 ").expect("C4:0.5");
    assert_eq!(c.kind, NoteKind::On);
    assert_eq!(c.note, 60.0);
    assert_eq!(c.volume, 0.5);
    assert_eq!(c.to_string(), "C4:0.5");
    assert_eq!(NoteEntry::parse("off").unwrap().kind, NoteKind::Off);
    assert_eq!(NoteEntry::parse("").unwrap().kind, NoteKind::Keep);
    assert_eq!(NoteEntry::parse("---").unwrap().kind, NoteKind::Keep);
    assert!(NoteEntry::parse("X9").is_none());
    assert!(NoteEntry::parse("C4:-1").is_none());
    assert_eq!(NoteEntry::parse("Bb2").unwrap().to_string(), "A#2");
    assert_eq!(NoteEntry::default().to_string(), "");
    assert_eq!(NoteEntry { kind: NoteKind::Off, ..Default::default() }.to_string(), "off");
    assert_eq!(note_name(60.0), "C4");
    assert_eq!(note_name(61.0), "C#4");
    assert_eq!(note_name(0.0), "C-1");
    assert_eq!(note_name(127.0), "G9");
    assert_eq!(note_name(61.5), "61.5");
    assert_eq!(parse_note(&note_name(69.0)), Some(69.0));
}

#[test]
fn songs_keep_their_beats() {
    let mut song = simple_song();
    assert_eq!(song.beats, 4);
    song.beats = 3;
    let file = temp_folder("Songs").join("beats.bitmusic");
    assert!(song.save(&file));
    assert_eq!(Song::load(&file).map(|s| s.beats), Some(3));
    // It does not change the sound.
    assert!(song.render(1, 0) == simple_song().render(1, 0));
}

#[test]
fn songs_render_whole() {
    let mut song = simple_song();
    let once = song.render(1, 0);
    // 8 rows of 6000 samples; the last note is released when its row is over (release 0: at once).
    assert_eq!(once.len(), 2 * (8 * ROW + 1));
    assert!(near(peak(&once, 7 * ROW + 10, 8 * ROW, 0), 0.25, 1e-5));
    // The same samples as playing it.
    let played = detail::render_song(&song, 1.0);
    assert_eq!(played[..], once[..played.len()]);
    // Repeats: again from loop_to.
    song.loop_to = 1;
    assert_eq!(song.render(1, 0).len(), 2 * (8 * ROW + 1));
    assert_eq!(song.render(3, 0).len(), 2 * (16 * ROW + 1));
    song.loop_to = -1;
    assert_eq!(song.render(3, 0).len(), once.len());
    // The same input, the same samples.
    assert!(song.render(1, 0) == once);
}

#[test]
fn songs_start_anywhere() {
    let mut song = simple_song();
    song.order = vec!["a".into(), "missing".into(), "a".into()];
    let mut block = vec![0.0; 2 * (ROW + 10)];
    // From the second "a" (position 2 in the file's order), row 3: C4 at half volume.
    let mut source = detail::song_source(&song, false, 2, 3, -1);
    assert_eq!((source.position().order, source.position().row), (2, 3));
    assert!(source.render(&mut block, ROW));
    assert!(near(peak(&block, 10, ROW, 0), 0.25, 1e-5));
    assert_eq!((source.position().order, source.position().row), (2, 3));
    // Position 1 does not exist: it starts at the next one that does.
    assert_eq!(detail::song_source(&song, false, 1, 0, -1).position().order, 2);
    // Out of range: the beginning.
    let mut start = detail::song_source(&song, false, 9, 99, -1);
    assert_eq!((start.position().order, start.position().row), (0, 0));
    // Rows go by.
    block.fill(0.0);
    start.render(&mut block, ROW + 10);
    assert_eq!(start.position().row, 1);
}

#[test]
fn song_channels_mute_and_measure() {
    let _l = lock();
    let mut song = simple_song();
    song.loop_to = 0;
    music::play_song(&song, 0.0, true, 0, 0);
    assert_eq!(music::position().order, 0);
    music::mute(0, true);
    assert!(music::muted(0));
    let out = detail::mix(1024);
    assert_eq!(peak(&out, 0, 1024, 0), 0.0);
    assert_eq!(music::level(0), 0.0);
    music::mute(0, false);
    assert!(!music::muted(0));
    let out = detail::mix(1024);
    assert!(near(peak(&out, 0, 1024, 0), 0.5, 1e-3));
    assert!(near(music::level(0), 0.5, 1e-3));
    assert_eq!(music::level(5), 0.0);
    music::mute(99, true); // out of range: ignored
    assert!(!music::muted(99));
    music::stop(0.0);
    assert_eq!(music::position().order, -1);
}

#[test]
fn single_notes_play_and_release() {
    let _l = lock();
    let lead = Instrument { attack: 0.0, decay: 0.0, release: 0.0, sustain: 1.0, ..Default::default() };
    let id = music::play_note(&lead, 69.0, 1.0, None);
    let out = detail::mix(4800);
    assert!(near(peak(&out, 0, 4800, 0), 0.5, 1e-3));
    assert!((rises(&out, 0, 4800) - 44).abs() <= 1); // 0.1 s at 440 Hz
    music::release_note(id);
    assert_eq!(peak(&detail::mix(4800), 2, 4800, 0), 0.0);
    // Two at once, then all released.
    music::play_note(&lead, 60.0, 0.5, None);
    music::play_note(&lead, 64.0, 0.5, None);
    assert!(peak(&detail::mix(4800), 0, 4800, 0) > 0.3);
    music::release_notes();
    assert_eq!(peak(&detail::mix(4800), 2, 4800, 0), 0.0);
}
