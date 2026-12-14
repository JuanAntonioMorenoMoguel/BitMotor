// Version 2 of the BitMusic format: chords, row effects, the resonant filter, unison, vibrato, glide, samples,
// swing, humanize, the song's reverb and delay, and stems.
#include "Printing.h"
#include "Testing.h"

#include "Audio/AudioInternal.h"

#include <BitMotor/BitMotor.h>

#include <cmath>
#include <cstring>
#include <filesystem>

using namespace BitMotor;
namespace fs = std::filesystem;

namespace {

// 120 beats per minute, 4 rows per beat: a row is 0.125 s, 6000 samples.
constexpr int Row = 6000;

float Peak(const std::vector<float>& samples, std::size_t from, std::size_t to, int channel = 0) {
    float peak = 0;
    to = std::min(to, samples.size() / 2);
    for (std::size_t i = from; i < to; ++i) peak = std::max(peak, std::abs(samples[2 * i + std::size_t(channel)]));
    return peak;
}

int Rises(const std::vector<float>& samples, std::size_t from, std::size_t to) {
    int rises = 0;
    for (std::size_t i = from + 1; i < to; ++i)
        if (samples[2 * (i - 1)] < 0 && samples[2 * i] >= 0) ++rises;
    return rises;
}

// How much the slope of the sound changes from one sample to the next: bright sounds change much more.
float Roughness(const std::vector<float>& samples, std::size_t from, std::size_t to) {
    float total = 0;
    for (std::size_t i = from + 2; i < to; ++i)
        total += std::abs(samples[2 * i] - 2 * samples[2 * (i - 1)] + samples[2 * (i - 2)]);
    return total;
}

Instrument Flat(const char* wave = "sine") {
    Instrument instrument;
    instrument.Wave = wave;
    instrument.Attack = instrument.Decay = instrument.Release = 0;
    instrument.Sustain = 1;
    return instrument;
}

// One track of `notes` with `instrument`, played once.
Song OneTrack(const Instrument& instrument, std::vector<std::string> notes) {
    Song song;
    song.Loop = -1;
    song.Instruments["lead"] = instrument;
    const int length = int(notes.size());
    song.Patterns["a"] = {length, {{"lead", std::move(notes)}}};
    song.Order = {"a"};
    return song;
}

} // namespace

TEST(ChordsAndRowEffectsAreReadAndWritten) {
    std::optional<NoteEntry> chord = NoteEntry::Parse("C4+E4+G4:0.6 vol>0@4 pan=-0.5");
    CHECK(chord.has_value());
    if (chord) {
        CHECK(chord->Type == NoteEntry::Kind::On);
        CHECK_EQ(chord->Note, 60.0f);
        CHECK_EQ(chord->Volume, 0.6f);
        CHECK_EQ(chord->Chord.size(), std::size_t(2));
        if (chord->Chord.size() == 2) {
            CHECK_EQ(chord->Chord[0], 64.0f);
            CHECK_EQ(chord->Chord[1], 67.0f);
        }
        CHECK_EQ(chord->Effects.size(), std::size_t(2));
        if (chord->Effects.size() == 2) {
            CHECK(chord->Effects[0] == (NoteEffect{NoteEffect::Control::Volume, 0, true, 4}));
            CHECK(chord->Effects[1] == (NoteEffect{NoteEffect::Control::Pan, -0.5f, false, 1}));
        }
        CHECK_EQ(chord->ToString(), std::string("C4+E4+G4:0.6 vol>0@4 pan=-0.5"));
    }
    // Effects alone, after "off", and every control.
    std::optional<NoteEntry> fade = NoteEntry::Parse("cut>-2 bend=0.5");
    CHECK(fade && fade->Type == NoteEntry::Kind::Keep && fade->Effects.size() == 2);
    CHECK_EQ(fade->ToString(), std::string("cut>-2 bend=0.5"));
    CHECK_EQ(NoteEntry::Parse("off  vol=0")->ToString(), std::string("off vol=0"));
    CHECK_EQ(NoteEntry::Parse("--- bend>12@0.5")->ToString(), std::string("bend>12@0.5"));
    // Not entries.
    CHECK(!NoteEntry::Parse("C4+"));
    CHECK(!NoteEntry::Parse("C4+X4"));
    CHECK(!NoteEntry::Parse("C4+D4+E4+F4+G4+A4+B4+C5+D5")); // 9 notes: at most 8
    CHECK(!NoteEntry::Parse("C4 loud=1"));
    CHECK(!NoteEntry::Parse("C4 vol="));
    CHECK(!NoteEntry::Parse("C4 vol=0@4")); // @ only with a ramp
    CHECK(!NoteEntry::Parse("C4 vol>0@0"));
    CHECK(!NoteEntry::Parse("C4 garbage"));
}

TEST(ChordsPlayEveryNote) {
    Instrument sine = Flat();
    sine.Volume = 0.25f;
    const std::vector<float> chord = OneTrack(sine, {"A4+E5", "off"}).Render();
    const std::vector<float> a = OneTrack(sine, {"A4", "off"}).Render();
    const std::vector<float> e = OneTrack(sine, {"E5", "off"}).Render();
    CHECK_EQ(chord.size(), a.size());
    float worst = 0;
    for (std::size_t i = 0; i < std::min({chord.size(), a.size(), e.size()}); ++i)
        worst = std::max(worst, std::abs(chord[i] - (a[i] + e[i])));
    CHECK(worst < 1e-5f);
    // A new note cuts the whole chord.
    const std::vector<float> cut = OneTrack(sine, {"A4+E5", "A2", "off"}).Render();
    CHECK(std::abs(Rises(cut, Row + 100, 2 * Row) - 13) <= 1); // only A2 (110 Hz): 13.5 cycles in 5900 samples
}

TEST(RowEffectsMoveTheControls) {
    // A fade over 4 rows: loud at first, gone at the end.
    std::vector<float> out = OneTrack(Flat(), {"A4 vol>0@4", "", "", "", "", "off"}).Render();
    CHECK(Peak(out, 0, 1000) > 0.45f);
    CHECK(Peak(out, 2 * Row - 500, 2 * Row) < 0.3f);
    CHECK(Peak(out, 4 * Row + 10, 5 * Row) < 1e-6f);
    // It stays at 0 for the next note, until it is set again.
    out = OneTrack(Flat(), {"A4 vol=0", "A4", "A4 vol=1", "off"}).Render();
    CHECK_EQ(Peak(out, 0, 2 * Row), 0.0f);
    CHECK(Peak(out, 2 * Row + 10, 3 * Row) > 0.45f);
    // Pan: all to the left.
    out = OneTrack(Flat(), {"A4 pan=-1", "off"}).Render();
    CHECK_EQ(Peak(out, 0, Row, 1), 0.0f);
    CHECK(Peak(out, 0, Row, 0) > 0.45f);
    // Bend an octave up: twice the cycles.
    Instrument square = Flat("square");
    out = OneTrack(square, {"A4 bend=12", "off"}).Render();
    CHECK(std::abs(Rises(out, 0, 4800) - 88) <= 1);
}

TEST(TheResonantFilterShapesTheSound) {
    Instrument saw = Flat("saw");
    const std::vector<float> open = OneTrack(saw, {"A3", "off"}).Render();
    saw.Cutoff = 400;
    const std::vector<float> closed = OneTrack(saw, {"A3", "off"}).Render();
    CHECK(Roughness(closed, 1000, Row) < 0.5f * Roughness(open, 1000, Row));
    // Resonance makes it ring louder around the cutoff.
    saw.Resonance = 0.9f;
    const std::vector<float> ringing = OneTrack(saw, {"A3", "off"}).Render();
    CHECK(Peak(ringing, 1000, Row) > Peak(closed, 1000, Row));
    // A high-pass takes away the lows: a low sine almost disappears.
    Instrument low = Flat();
    low.Cutoff = 2000;
    low.Filter = "highpass";
    CHECK(Peak(OneTrack(low, {"A2", "off"}).Render(), 1000, Row) < 0.05f);
    // The envelope opens the filter: brighter at the start than once it has decayed.
    Instrument pluck = Flat("saw");
    pluck.Decay = 0.1f;
    pluck.Sustain = 0.5f;
    pluck.Cutoff = 300;
    pluck.FilterEnv = 4;
    const std::vector<float> plucked = OneTrack(pluck, {"A3", "", "", "off"}).Render();
    CHECK(Roughness(plucked, 0, 2000) > Roughness(plucked, 2 * Row, 2 * Row + 2000));
}

TEST(UnisonVoicesSpreadAndDetune) {
    Instrument wide = Flat("saw");
    std::vector<float> mono = OneTrack(wide, {"A3", "off"}).Render();
    bool same = true;
    for (std::size_t i = 0; i < mono.size(); i += 2) same = same && mono[i] == mono[i + 1];
    CHECK(same);
    wide.Voices = 4;
    wide.Detune = 20;
    wide.Spread = 1;
    std::vector<float> stereo = OneTrack(wide, {"A3", "off"}).Render();
    float difference = 0;
    for (std::size_t i = 0; i < stereo.size(); i += 2)
        difference = std::max(difference, std::abs(stereo[i] - stereo[i + 1]));
    CHECK(difference > 0.05f);
    // As loud as one voice, more or less.
    CHECK(Peak(stereo, 0, Row) < 2.5f * Peak(mono, 0, Row));
    // Detuned without spread: still mono.
    wide.Spread = 0;
    stereo = OneTrack(wide, {"A3", "off"}).Render();
    same = true;
    for (std::size_t i = 0; i < stereo.size(); i += 2) same = same && stereo[i] == stereo[i + 1];
    CHECK(same);
}

TEST(VibratoAndGlideMoveThePitch) {
    Instrument square = Flat("square");
    square.Glide = 0.1f;
    // From A4 to A5 in 0.1 s: fewer cycles while it slides up than once it has arrived.
    std::vector<float> out = OneTrack(square, {"A4", "A5", "", "off"}).Render();
    const int gliding = Rises(out, Row, Row + 2400);        // 0..50 ms of the slide
    const int arrived = Rises(out, Row + 4800, Row + 7200); // after it
    CHECK(gliding < arrived - 5);
    CHECK(std::abs(arrived - 44) <= 1);
    // Without Glide it jumps at once.
    square.Glide = 0;
    out = OneTrack(square, {"A4", "A5", "", "off"}).Render();
    CHECK(std::abs(Rises(out, Row, Row + 2400) - 44) <= 1);
    // Vibrato: the pitch wobbles, so short windows count different cycles.
    square.Vibrato = 2;
    square.VibratoRate = 4;
    out = OneTrack(square, {"A4", "", "", "", "", "", "", "off"}).Render();
    const int fast = Rises(out, 0, 6000), slow = Rises(out, 6000, 12000); // rising, then falling, half a wobble
    CHECK(std::abs(fast - slow) >= 3);
}

TEST(SwingAndHumanizeMoveTheNotes) {
    Song song = OneTrack(Flat("square"), {"", "A4", "off"});
    std::vector<float> straight = song.Render();
    CHECK(Peak(straight, Row + 10, Row + 100) > 0.4f);
    song.Swing = 0.5f;
    std::vector<float> swung = song.Render();
    CHECK_EQ(Peak(swung, Row + 10, Row + Row / 2 - 10), 0.0f); // half a row late
    CHECK(Peak(swung, Row + Row / 2 + 10, 2 * Row) > 0.4f);
    // Even rows are not moved.
    song = OneTrack(Flat("square"), {"A4", "off"});
    song.Swing = 0.5f;
    CHECK(Peak(song.Render(), 10, 100) > 0.4f);
    // Humanize: a little late and softer, the same every time.
    song = OneTrack(Flat("square"), {"A4", "A4", "A4", "A4", "off"});
    std::vector<float> plain = song.Render();
    song.HumanizeTime = 0.02f;
    song.HumanizeVolume = 0.5f;
    std::vector<float> human = song.Render();
    CHECK(human == song.Render());
    CHECK(human != plain);
    CHECK(Peak(human, 0, 4 * Row) <= Peak(plain, 0, 4 * Row));
}

TEST(ReverbAndDelayLeaveATail) {
    Instrument click = Flat("square");
    Song song = OneTrack(click, {"A4", "off"});
    const std::size_t dry = song.Render().size() / 2;
    // The reverb: it goes on after the note, and then it ends.
    song.Instruments["lead"].Reverb = 0.5f;
    std::vector<float> wet = song.Render();
    CHECK(wet.size() / 2 > dry + 4800);
    CHECK(Peak(wet, Row + 100, Row + 4800) > 0.01f);
    CHECK(Peak(wet, wet.size() / 2 - 100, wet.size() / 2) < 0.001f);
    // Without a send there is no reverb, even with its settings.
    song.Instruments["lead"].Reverb = 0;
    song.Reverb.Size = 1;
    CHECK_EQ(song.Render().size() / 2, dry);
    // The delay: an echo every 3 rows (Delay.Rows), first on the left and then on the right.
    song = OneTrack(click, {"A4", "off"});
    song.Instruments["lead"].Delay = 1;
    song.Delay.Feedback = 0.5f;
    song.Delay.Damping = 0;
    std::vector<float> echo = song.Render();
    CHECK(Peak(echo, 3 * Row + 100, 4 * Row, 0) > 0.2f);
    CHECK(Peak(echo, 3 * Row + 100, 4 * Row, 1) < 1e-6f);
    CHECK(Peak(echo, 6 * Row + 100, 7 * Row, 1) > 0.1f);
    CHECK(Peak(echo, 6 * Row + 100, 7 * Row, 0) < 1e-6f);
    CHECK(echo.size() / 2 > 9 * Row);
}

TEST(SongsRenderStems) {
    Song song;
    song.Loop = -1;
    Instrument a = Flat("square"), b = Flat("saw");
    a.Reverb = 0.3f;
    b.Delay = 0.4f;
    song.Instruments = {{"a", a}, {"b", b}};
    song.Patterns["p"] = {4, {{"a", {"A4", "", "off"}}, {"b", {"", "C4", "", "off"}}}};
    song.Order = {"p"};
    const std::vector<float> all = song.Render();
    const std::vector<float> first = song.Render(1, 0b10), second = song.Render(1, 0b01);
    float worst = 0;
    for (std::size_t i = 0; i < all.size(); ++i) {
        const float x = (i < first.size() ? first[i] : 0.0f) + (i < second.size() ? second[i] : 0.0f);
        worst = std::max(worst, std::abs(all[i] - x));
    }
    CHECK(worst < 1e-4f);
}

TEST(SamplesPlayAtTheirPitch) {
    // A 16-bit WAV of 0.5 s of a 440 Hz sine at 48000 Hz, next to the song.
    const fs::path folder = fs::temp_directory_path() / "BitMotorTests" / "Samples";
    std::vector<std::uint8_t> wav;
    auto put = [&](std::uint32_t value, int size) {
        for (int i = 0; i < size; ++i) wav.push_back(std::uint8_t((value >> (8 * i)) & 0xFF));
    };
    auto tag = [&](const char* text) { wav.insert(wav.end(), text, text + 4); };
    const std::uint32_t frames = 24000;
    tag("RIFF");
    put(36 + frames * 2, 4);
    tag("WAVE");
    tag("fmt ");
    put(16, 4);
    put(1, 2);
    put(1, 2);
    put(48000, 4);
    put(96000, 4);
    put(2, 2);
    put(16, 2);
    tag("data");
    put(frames * 2, 4);
    for (std::uint32_t i = 0; i < frames; ++i)
        put(std::uint16_t(std::int16_t(std::lround(16000.0 * std::sin(Synth::Tau * 440.0 * i / 48000.0)))), 2);
    CHECK(Files::WriteBytes(folder / "drums" / "tone.wav", wav));

    Instrument tone = Flat("sample");
    tone.Sample = "drums/tone.wav";
    tone.SampleNote = 69; // recorded as A4
    tone.Volume = 1;
    Song song = OneTrack(tone, {"A5", "", "", "off"});
    CHECK(song.Save(folder / "song.bitmusic"));
    std::optional<Song> loaded = Song::Load(folder / "song.bitmusic");
    CHECK(loaded.has_value());
    if (!loaded) return;
    CHECK_EQ(loaded->Samples.size(), std::size_t(1));
    std::vector<float> out = loaded->Render();
    CHECK(std::abs(Rises(out, 100, 4900) - 88) <= 2); // A5: twice as fast
    CHECK(Peak(out, 100, 4900) > 0.4f);
    // At twice the speed the 0.5 s file lasts 0.25 s: silence after it, unless it loops.
    CHECK(Peak(out, 12000 + 100, 3 * Row) < 1e-6f);
    loaded->Instruments["lead"].SampleLoop = true;
    CHECK(Peak(loaded->Render(), 12000 + 100, 3 * Row) > 0.4f);
    // A single note of it (an editor trying the instrument) plays the song's file.
    std::vector<float> note(2 * 4800, 0.0f);
    Detail::MakeNoteSource(loaded->Instruments["lead"], 69, 1, &*loaded)->Render(note.data(), 4800);
    CHECK(std::abs(Rises(note, 100, 4800) - 43) <= 2);
    std::fill(note.begin(), note.end(), 0.0f);
    Detail::MakeNoteSource(loaded->Instruments["lead"], 69, 1)->Render(note.data(), 4800);
    CHECK_EQ(Peak(note, 0, 4800), 0.0f);
    // Without its file it is silent (and the song still loads).
    Song missing = OneTrack(tone, {"A4", "off"});
    CHECK_EQ(Peak(missing.Render(), 0, Row), 0.0f);
}
