// The BitMusic format (.bitmusic): reading, writing and the synthesizer that plays it.
// docs/BitMusic.md describes the format and the synthesizer exactly; keep both in step.
#include "Audio/AudioInternal.h"
#include "Audio/Effects.h"

#include "BitMotor/Core/Data.h"
#include "BitMotor/Core/Files.h"
#include "BitMotor/Core/Log.h"

#include <algorithm>
#include <array>
#include <cctype>
#include <charconv>
#include <cmath>

namespace BitMotor {

namespace Detail {

namespace {

enum class Wave { Sine, Square, Saw, Triangle, Noise, Sample };

std::optional<Wave> ParseWave(std::string_view name) {
    if (name == "sine") return Wave::Sine;
    if (name == "square") return Wave::Square;
    if (name == "saw") return Wave::Saw;
    if (name == "triangle") return Wave::Triangle;
    if (name == "noise") return Wave::Noise;
    if (name == "sample") return Wave::Sample;
    return std::nullopt;
}

std::optional<StateVariableFilter::Mode> ParseFilter(std::string_view name) {
    if (name == "lowpass") return StateVariableFilter::Mode::LowPass;
    if (name == "highpass") return StateVariableFilter::Mode::HighPass;
    if (name == "bandpass") return StateVariableFilter::Mode::BandPass;
    return std::nullopt;
}

using Event = NoteEntry;
using Effect = NoteEffect;

constexpr int MaxChord = 8;
constexpr int MaxVoices = 8;

std::string_view Trim(std::string_view text) {
    while (!text.empty() && std::isspace(static_cast<unsigned char>(text.front()))) text.remove_prefix(1);
    while (!text.empty() && std::isspace(static_cast<unsigned char>(text.back()))) text.remove_suffix(1);
    return text;
}

std::optional<float> ParseFloat(std::string_view text) {
    float value = 0;
    auto [end, error] = std::from_chars(text.data(), text.data() + text.size(), value);
    if (error != std::errc() || end != text.data() + text.size() || !std::isfinite(value)) return std::nullopt;
    return value;
}

std::string FloatText(float value) {
    char buffer[32];
    auto [end, error] = std::to_chars(buffer, buffer + sizeof buffer, value);
    return error == std::errc() ? std::string(buffer, end) : std::string("0");
}

constexpr std::array<std::pair<std::string_view, Effect::Control>, 4> EffectNames{{
    {"vol", Effect::Control::Volume},
    {"pan", Effect::Control::Pan},
    {"cut", Effect::Control::Cutoff},
    {"bend", Effect::Control::Bend},
}};

// "vol=0.5", "pan>-1", "cut>2@16". nullopt if it is not one.
std::optional<Effect> ParseEffect(std::string_view text) {
    const std::size_t sign = text.find_first_of("=>");
    if (sign == std::string_view::npos) return std::nullopt;
    Effect effect;
    auto name = std::find_if(EffectNames.begin(), EffectNames.end(),
                             [&](auto& entry) { return entry.first == text.substr(0, sign); });
    if (name == EffectNames.end()) return std::nullopt;
    effect.Target = name->second;
    effect.Ramp = text[sign] == '>';
    std::string_view value = text.substr(sign + 1);
    if (const std::size_t at = value.find('@'); at != std::string_view::npos) {
        if (!effect.Ramp) return std::nullopt;
        std::optional<float> rows = ParseFloat(value.substr(at + 1));
        if (!rows || *rows <= 0) return std::nullopt;
        effect.Rows = *rows;
        value = value.substr(0, at);
    }
    std::optional<float> number = ParseFloat(value);
    if (!number) return std::nullopt;
    effect.Value = *number;
    return effect;
}

// One entry of Notes. nullopt if it is not valid.
std::optional<Event> ParseEvent(std::string_view text) {
    text = Trim(text);
    // The notes come first; the effects follow, each after a space.
    std::string_view head = text;
    std::string_view rest;
    if (const std::size_t space = text.find_first_of(" \t"); space != std::string_view::npos) {
        head = text.substr(0, space);
        rest = Trim(text.substr(space));
    }
    if (head.find_first_of("=>") != std::string_view::npos) { // effects only
        rest = text;
        head = {};
    }
    Event event;
    if (head.empty() || head == "---" || head == ".") {
        event.Type = Event::Kind::Keep;
    } else if (head == "off") {
        event.Type = Event::Kind::Off;
    } else {
        event.Type = Event::Kind::On;
        if (std::size_t colon = head.find(':'); colon != std::string_view::npos) {
            std::optional<float> volume = ParseFloat(Trim(head.substr(colon + 1)));
            if (!volume || *volume < 0) return std::nullopt;
            event.Volume = *volume;
            head = Trim(head.substr(0, colon));
        }
        int count = 0;
        while (true) {
            const std::size_t plus = head.find('+');
            std::optional<float> note = ParseNote(head.substr(0, plus));
            if (!note || ++count > MaxChord) return std::nullopt;
            if (count == 1)
                event.Note = *note;
            else
                event.Chord.push_back(*note);
            if (plus == std::string_view::npos) break;
            head = head.substr(plus + 1);
        }
    }
    while (!rest.empty()) {
        const std::size_t space = rest.find_first_of(" \t");
        std::optional<Effect> effect = ParseEffect(rest.substr(0, space));
        if (!effect) return std::nullopt;
        event.Effects.push_back(*effect);
        rest = space == std::string_view::npos ? std::string_view{} : Trim(rest.substr(space));
    }
    return event;
}

struct CompiledInstrument {
    Instrument Settings;
    Wave Shape = Wave::Square;
    StateVariableFilter::Mode FilterMode = StateVariableFilter::Mode::LowPass;
    // Wave::Sample: the file, mono at MixRate, and the frequency it was recorded at.
    std::shared_ptr<const std::vector<float>> Sample;
    float SampleHz = 0;
    // Unison: each voice's frequency ratio, pan and starting phase, and the gain that keeps them as loud as one.
    int Voices = 1;
    bool Stereo = false;
    std::array<float, MaxVoices> Ratio{}, Pan{}, StartPhase{};
    float Gain = 1;
};

struct CompiledTrack {
    int Instrument = -1;
    std::vector<Event> Events;
};

struct CompiledPattern {
    int Length = 0;
    std::vector<CompiledTrack> Tracks;
};

CompiledInstrument CompileInstrument(const Instrument& instrument, const Song* song = nullptr) {
    CompiledInstrument compiled;
    compiled.Settings = instrument;
    compiled.Settings.Attack = std::max(0.0f, instrument.Attack);
    compiled.Settings.Decay = std::max(0.0f, instrument.Decay);
    compiled.Settings.Sustain = std::clamp(instrument.Sustain, 0.0f, 1.0f);
    compiled.Settings.Release = std::max(0.0f, instrument.Release);
    compiled.Settings.Cutoff = std::max(0.0f, instrument.Cutoff);
    compiled.Settings.Glide = std::max(0.0f, instrument.Glide);
    compiled.Settings.Reverb = std::clamp(instrument.Reverb, 0.0f, 1.0f);
    compiled.Settings.Delay = std::clamp(instrument.Delay, 0.0f, 1.0f);
    compiled.Shape = ParseWave(instrument.Wave).value_or(Wave::Square);
    compiled.FilterMode = ParseFilter(instrument.Filter).value_or(StateVariableFilter::Mode::LowPass);
    if (compiled.Shape == Wave::Sample) {
        if (song) {
            if (auto found = song->Samples.find(instrument.Sample); found != song->Samples.end())
                compiled.Sample = found->second;
        }
        compiled.SampleHz = Synth::NoteToHz(instrument.SampleNote);
    }
    // Noise and samples have one voice; the others spread theirs evenly over Detune and Spread.
    const bool unison = compiled.Shape != Wave::Noise && compiled.Shape != Wave::Sample;
    compiled.Voices = unison ? std::clamp(instrument.Voices, 1, MaxVoices) : 1;
    compiled.Ratio.fill(1.0f);
    if (compiled.Voices > 1) {
        const float spread = std::clamp(instrument.Spread, 0.0f, 1.0f);
        compiled.Stereo = spread > 0;
        for (int v = 0; v < compiled.Voices; ++v) {
            const float position = float(v) / float(compiled.Voices - 1); // 0..1
            compiled.Ratio[std::size_t(v)] = std::pow(2.0f, instrument.Detune * (position - 0.5f) / 1200.0f);
            compiled.Pan[std::size_t(v)] = spread * (2.0f * position - 1.0f);
            const float golden = float(v) * 0.61803398875f;
            compiled.StartPhase[std::size_t(v)] = golden - std::floor(golden);
        }
        compiled.Gain = 1.0f / std::sqrt(float(compiled.Voices));
    }
    return compiled;
}

// A control a row effect changes: a value that can move linearly towards a target.
struct Control {
    float Value = 0, Target = 0, Step = 0;
    double Left = 0; // samples of the ramp still to go

    void Reset(float value) {
        Value = Target = value;
        Step = 0;
        Left = 0;
    }
    void Apply(const Effect& effect, double samplesPerRow) {
        const double samples = effect.Ramp ? double(effect.Rows) * samplesPerRow : 0;
        if (samples < 1) {
            Reset(effect.Value);
            return;
        }
        Target = effect.Value;
        Step = float(double(Target - Value) / samples);
        Left = samples;
    }
    void Tick() {
        if (Left <= 0) return;
        Left -= 1;
        Value = Left <= 0 ? Target : Value + Step;
    }
};

// One note of a channel (a chord has several): its pitch and its oscillators.
struct Voice {
    float Note = 0;
    std::array<float, MaxVoices> Phase{};
    double SampleAt = 0; // Wave::Sample: the position in the file, in samples
};

// One channel of the song: the notes it plays and their envelope.
struct Channel {
    const CompiledInstrument* Instrument = nullptr;
    std::array<Voice, MaxChord> Notes{};
    int Count = 0;
    float Velocity = 1;
    float Time = 0;
    bool Sounding = false, Releasing = false;
    float Level = 0, ReleaseFrom = 0, ReleaseTime = 0;
    float Held = 0; // the noise value
    // Glide: semitones the pitch starts away from the note, going to 0 over the instrument's Glide.
    float GlideFrom = 0;
    // The filters of each side (the left one alone when the channel is mono).
    std::array<Synth::LowPass, 2> Filter;
    std::array<Synth::Bitcrush, 2> Crush;
    std::array<StateVariableFilter, 2> Resonant;
    Synth::Noise Noise;
    // Row effects: vol, pan, cut and bend.
    Control Volume, Pan, Cutoff, Bend;
    // The loudest sample since the mixer last asked (Peak), and the one it was told (Meter).
    float Peak = 0, Meter = 0;

    Channel() { Volume.Reset(1); }

    void Start(const CompiledInstrument* instrument, const Event& event, float velocity) {
        // Glide from the pitch that was sounding (the first note of the chord, with its glide so far).
        GlideFrom = 0;
        if (instrument->Settings.Glide > 0 && Sounding && Count > 0)
            GlideFrom = CurrentGlide() + Notes[0].Note - event.Note;
        Instrument = instrument;
        Count = 1 + int(std::min<std::size_t>(event.Chord.size(), MaxChord - 1));
        for (int n = 0; n < Count; ++n) {
            Voice& voice = Notes[std::size_t(n)];
            voice.Note = n == 0 ? event.Note : event.Chord[std::size_t(n - 1)];
            voice.Phase = instrument->StartPhase;
            voice.SampleAt = 0;
        }
        Velocity = velocity;
        Time = 0;
        Sounding = true;
        Releasing = false;
        Filter = {};
        Crush = {};
        Resonant = {};
    }

    void Release() {
        if (!Sounding || Releasing) return;
        Releasing = true;
        ReleaseFrom = Level;
        ReleaseTime = 0;
    }

    void Apply(const Effect& effect, double samplesPerRow) {
        switch (effect.Target) {
        case Effect::Control::Volume:
            return Volume.Apply(effect, samplesPerRow);
        case Effect::Control::Pan:
            return Pan.Apply(effect, samplesPerRow);
        case Effect::Control::Cutoff:
            return Cutoff.Apply(effect, samplesPerRow);
        default:
            return Bend.Apply(effect, samplesPerRow);
        }
    }

    float CurrentGlide() const {
        if (GlideFrom == 0 || !Instrument) return 0;
        const float glide = Instrument->Settings.Glide;
        return glide > 0 ? GlideFrom * std::max(0.0f, 1.0f - Time / glide) : 0.0f;
    }

    // The envelope at Time (and ReleaseTime), 0..1.
    float Envelope() const {
        const BitMotor::Instrument& in = Instrument->Settings;
        if (Releasing) return in.Release > 0 ? ReleaseFrom * std::max(0.0f, 1.0f - ReleaseTime / in.Release) : 0.0f;
        if (Time < in.Attack) return Time / in.Attack;
        if (Time < in.Attack + in.Decay) return 1.0f + (in.Sustain - 1.0f) * (Time - in.Attack) / in.Decay;
        return in.Sustain;
    }

    float Oscillator(Voice& voice, int v, float hz, float dt) {
        const BitMotor::Instrument& in = Instrument->Settings;
        float& phaseRef = voice.Phase[std::size_t(v)];
        const float phase = phaseRef;
        Synth::Advance(phaseRef, hz, dt);
        switch (Instrument->Shape) {
        case Wave::Sine:
            return Synth::Sine(phase);
        case Wave::Square:
            return Synth::Square(phase, in.Width);
        case Wave::Saw:
            return Synth::Saw(phase);
        default:
            return Synth::Triangle(phase);
        }
    }

    float SampleWave(Voice& voice, float hz) {
        const std::vector<float>* data = Instrument->Sample.get();
        if (!data || data->empty()) return 0;
        const double size = double(data->size());
        if (voice.SampleAt >= size) {
            if (!Instrument->Settings.SampleLoop) return 0;
            voice.SampleAt = std::fmod(voice.SampleAt, size);
        }
        const std::size_t i = std::size_t(voice.SampleAt);
        const float frac = float(voice.SampleAt - double(i));
        std::size_t next = i + 1;
        float b = 0;
        if (next < data->size())
            b = (*data)[next];
        else if (Instrument->Settings.SampleLoop)
            b = (*data)[0];
        const float value = (*data)[i] + ((b - (*data)[i]) * frac);
        voice.SampleAt += double(hz / Instrument->SampleHz);
        return value;
    }

    // One sample, left and right, and what goes to the reverb and the delay (`sends`: reverb left, right,
    // delay left, right). A muted channel plays the same but adds and sends nothing.
    void Render(float& left, float& right, float* sends, float dt, bool muted = false) {
        Volume.Tick();
        Pan.Tick();
        Cutoff.Tick();
        Bend.Tick();
        if (!Sounding) return;
        const CompiledInstrument& ci = *Instrument;
        const BitMotor::Instrument& in = ci.Settings;
        Level = Envelope();
        if (Releasing && Level <= 0) {
            Sounding = false;
            return;
        }
        // What moves the pitch of every note: sweep, bend, vibrato and glide.
        float shift = 0;
        bool shifted = false;
        if (in.Sweep != 0) {
            shift += in.Sweep * (in.SweepTime > 0 ? std::min(1.0f, Time / in.SweepTime) : 1.0f);
            shifted = true;
        }
        if (Bend.Value != 0) {
            shift += Bend.Value;
            shifted = true;
        }
        if (in.Vibrato != 0) {
            const float fade = in.VibratoDelay > 0 ? std::min(1.0f, Time / in.VibratoDelay) : 1.0f;
            shift += in.Vibrato * fade * std::sin(Synth::Tau * in.VibratoRate * Time);
            shifted = true;
        }
        if (GlideFrom != 0) {
            shift += CurrentGlide();
            shifted = true;
        }

        float waveLeft = 0, waveRight = 0;
        for (int n = 0; n < Count; ++n) {
            Voice& voice = Notes[std::size_t(n)];
            float note = voice.Note + in.Transpose;
            if (shifted) note += shift;
            const float hz = Synth::NoteToHz(note);
            if (ci.Shape == Wave::Noise) {
                if (n > 0) continue; // noise follows the first note only
                // A new random value 16 times per cycle of the note: higher notes, brighter noise.
                const float before = voice.Phase[0];
                Synth::Advance(voice.Phase[0], hz * 16.0f, dt);
                if (voice.Phase[0] < before || Time == 0) Held = Noise();
                waveLeft += Held;
            } else if (ci.Shape == Wave::Sample) {
                waveLeft += SampleWave(voice, hz);
            } else if (ci.Voices == 1) {
                waveLeft += Oscillator(voice, 0, hz, dt);
            } else {
                for (int v = 0; v < ci.Voices; ++v) {
                    const float w = Oscillator(voice, v, hz * ci.Ratio[std::size_t(v)], dt) * ci.Gain;
                    if (ci.Stereo) {
                        const float pan = ci.Pan[std::size_t(v)];
                        waveLeft += w * std::min(1.0f, 1.0f - pan);
                        waveRight += w * std::min(1.0f, 1.0f + pan);
                    } else {
                        waveLeft += w;
                    }
                }
            }
        }
        const int sides = ci.Stereo ? 2 : 1;
        float out[2] = {waveLeft, waveRight};
        const float cutoff = in.Cutoff > 0 ? in.Cutoff * std::exp2(in.FilterEnv * Level + Cutoff.Value) : 0.0f;
        for (int side = 0; side < sides; ++side) {
            float s = out[side] * Level * in.Volume * Velocity;
            if (Volume.Value != 1) s *= std::max(0.0f, Volume.Value);
            if (cutoff > 0) s = Resonant[std::size_t(side)](s, cutoff, in.Resonance, ci.FilterMode, float(MixRate));
            if (in.LowPass < 1) s = Filter[std::size_t(side)](s, std::max(in.LowPass, 0.0f));
            if (in.Crush > 0 || in.Downsample > 1)
                s = Crush[std::size_t(side)](s, std::max(1, in.Downsample), float(in.Crush));
            out[side] = s;
        }
        const float pan = std::clamp(Pan.Value != 0 ? in.Pan + Pan.Value : in.Pan, -1.0f, 1.0f);
        const float l = out[0] * std::min(1.0f, 1.0f - pan);
        const float r = (sides == 2 ? out[1] : out[0]) * std::min(1.0f, 1.0f + pan);
        if (!muted) {
            left += l;
            right += r;
            Peak = std::max(Peak, sides == 2 ? std::max(std::abs(out[0]), std::abs(out[1])) : std::abs(out[0]));
            if (sends) {
                sends[0] += l * in.Reverb;
                sends[1] += r * in.Reverb;
                sends[2] += l * in.Delay;
                sends[3] += r * in.Delay;
            }
        }
        Time += dt;
        if (Releasing) ReleaseTime += dt;
    }
};

// A row's entry waiting for its moment (swing and humanize start it a little late).
struct PendingEvent {
    const Event* Entry = nullptr;
    int Instrument = -1;
    float Volume = 1;
    double Samples = 0;
};

// A fixed random number 0..1 for a row of a channel (humanize): the same every time the row plays.
float RowRandom(int order, int row, int channel, std::uint32_t salt) {
    std::uint32_t x = 0x9E3779B9u ^ (std::uint32_t(order) * 73856093u) ^ (std::uint32_t(row) * 19349663u) ^
                      (std::uint32_t(channel) * 83492791u) ^ (salt * 2654435761u);
    for (int i = 0; i < 3; ++i) {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
    }
    return float(x & 0xFFFFFF) / float(0x1000000);
}

struct SongSource final : MusicSource {
    std::vector<CompiledInstrument> Instruments;
    std::vector<CompiledPattern> Order;
    // For each pattern of Order, its position in the song's Order (which also counts unknown names).
    std::vector<int> SongIndex;
    std::vector<Channel> Channels;
    std::vector<PendingEvent> Pending;
    double SamplesPerRow = 0, ToNextRow = 0;
    float Volume = 1;
    float Swing = 0, HumanizeTime = 0, HumanizeVolume = 0;
    int Loop = -1;
    int Position = 0, Row = 0;
    // Passes through Order still to start from Loop (-1: forever).
    int PassesLeft = -1;
    // The row that sounds now (-1 before the first).
    int PlayedPosition = -1, PlayedRow = 0;
    // Frames rendered until the song ended (Song::Render).
    std::uint64_t Frames = 0;
    // Last: the last row has started and the song ends when it is over. Ended: it is over.
    bool Last = false, Ended = false;
    // The song's effects, when an instrument sends to them.
    SongReverb ReverbSettings;
    SongDelay DelaySettings;
    bool UseReverb = false, UseDelay = false;
    Detail::Reverb ReverbEffect;
    Detail::Delay DelayEffect;

    void Trigger(std::size_t t, const Event& event, int instrument, float volume) {
        Channel& channel = Channels[t];
        if (event.Type == Event::Kind::Off)
            channel.Release();
        else if (event.Type == Event::Kind::On && instrument >= 0)
            channel.Start(&Instruments[std::size_t(instrument)], event, event.Volume * volume);
        for (const Effect& effect : event.Effects) channel.Apply(effect, SamplesPerRow);
    }

    void Flush(std::size_t t) {
        PendingEvent& pending = Pending[t];
        if (!pending.Entry) return;
        const Event* entry = pending.Entry;
        pending.Entry = nullptr;
        Trigger(t, *entry, pending.Instrument, pending.Volume);
    }

    void PlayRow() {
        const CompiledPattern& pattern = Order[std::size_t(Position)];
        PlayedPosition = SongIndex[std::size_t(Position)];
        PlayedRow = Row;
        const double swing = Row % 2 == 1 ? double(Swing) * SamplesPerRow : 0.0;
        for (std::size_t t = 0; t < pattern.Tracks.size(); ++t) {
            const CompiledTrack& track = pattern.Tracks[t];
            if (std::size_t(Row) >= track.Events.size()) continue;
            const Event& event = track.Events[std::size_t(Row)];
            if (event.Type == Event::Kind::Keep && event.Effects.empty()) continue;
            double late = swing;
            float volume = 1;
            if (HumanizeTime > 0)
                late += double(RowRandom(PlayedPosition, Row, int(t), 1) * HumanizeTime) * double(MixRate);
            if (HumanizeVolume > 0 && event.Type == Event::Kind::On)
                volume = 1.0f - HumanizeVolume * RowRandom(PlayedPosition, Row, int(t), 2);
            Flush(t);
            late = std::min(late, SamplesPerRow - 1);
            if (late < 1)
                Trigger(t, event, track.Instrument, volume);
            else
                Pending[t] = {&event, track.Instrument, volume, late};
        }
        Advance();
    }

    // The next row: the next pattern at the end of one, then back to Loop, or the end of the song.
    void Advance() {
        ++Row;
        std::size_t skipped = 0;
        while (Row >= Order[std::size_t(Position)].Length) {
            Row = 0;
            if (++Position >= int(Order.size())) {
                if (Loop < 0 || PassesLeft == 0) {
                    Last = true;
                    return;
                }
                if (PassesLeft > 0) --PassesLeft;
                Position = Loop;
            }
            if (++skipped > Order.size()) { // nothing but empty patterns
                Ended = true;
                return;
            }
        }
    }

    bool Quiet() const {
        if (std::any_of(Channels.begin(), Channels.end(), [](auto& c) { return c.Sounding; })) return false;
        if (std::any_of(Pending.begin(), Pending.end(), [](auto& p) { return p.Entry != nullptr; })) return false;
        return (!UseReverb || ReverbEffect.Silent()) && (!UseDelay || DelayEffect.Silent());
    }

    bool Render(float* out, int frames) override {
        const float dt = 1.0f / float(MixRate);
        for (std::size_t c = 0; c < Channels.size(); ++c) {
            Channels[c].Meter = Channels[c].Peak;
            Channels[c].Peak = 0;
        }
        const bool effects = UseReverb || UseDelay;
        for (int i = 0; i < frames; ++i) {
            if (!Ended) {
                while (ToNextRow <= 0) {
                    if (Last) { // the last row is over: the notes are released
                        Ended = true;
                        for (std::size_t c = 0; c < Channels.size(); ++c) {
                            Flush(c);
                            Channels[c].Release();
                        }
                        break;
                    }
                    PlayRow();
                    ToNextRow += SamplesPerRow;
                    if (Ended) break;
                }
                ToNextRow -= 1;
            }
            for (std::size_t c = 0; c < Pending.size(); ++c)
                if (Pending[c].Entry && (Pending[c].Samples -= 1) <= 0) Flush(c);
            float left = 0, right = 0;
            float sends[4] = {0, 0, 0, 0};
            for (std::size_t c = 0; c < Channels.size(); ++c)
                Channels[c].Render(left, right, sends, dt, c < 64 && ((Muted >> c) & 1u) != 0);
            if (effects) {
                if (UseReverb)
                    ReverbEffect.Process(sends[0], sends[1], ReverbSettings.Size, ReverbSettings.Damping,
                                         ReverbSettings.Width, ReverbSettings.Volume, left, right);
                if (UseDelay)
                    DelayEffect.Process(sends[2], sends[3], DelaySettings.Feedback, DelaySettings.Damping,
                                        DelaySettings.PingPong, DelaySettings.Volume, left, right);
            }
            out[2 * i] += left * Volume;
            out[2 * i + 1] += right * Volume;
            ++Frames;
            if (Ended && Quiet()) return false;
        }
        return true;
    }

    SongPosition CurrentPosition() const override {
        if (PlayedPosition < 0) return {SongIndex.empty() ? 0 : SongIndex[std::size_t(Position)], Row};
        return {PlayedPosition, PlayedRow};
    }

    float Level(int channel) const override {
        if (channel < 0 || channel >= int(Channels.size())) return 0;
        return Channels[std::size_t(channel)].Meter * Volume;
    }
};

// Music::PlayNote: one channel playing one note until it is released and has faded.
struct NoteSource final : MusicSource {
    CompiledInstrument Instrument;
    Channel Voice;

    bool Render(float* out, int frames) override {
        const float dt = 1.0f / float(MixRate);
        for (int i = 0; i < frames; ++i) {
            if (!Voice.Sounding) return false;
            float left = 0, right = 0;
            Voice.Render(left, right, nullptr, dt);
            out[2 * i] += left;
            out[2 * i + 1] += right;
        }
        return Voice.Sounding;
    }

    void Release() override { Voice.Release(); }
};

std::unique_ptr<SongSource> Compile(const Song& song, bool loop, int startOrder = 0, int startRow = 0,
                                    int passes = -1) {
    auto source = std::make_unique<SongSource>();
    std::map<std::string, int> instruments;
    for (const auto& [name, instrument] : song.Instruments) {
        instruments[name] = int(source->Instruments.size());
        source->Instruments.push_back(CompileInstrument(instrument, &song));
    }
    std::size_t channels = 0;
    for (std::size_t index = 0; index < song.Order.size(); ++index) {
        auto found = song.Patterns.find(song.Order[index]);
        if (found == song.Patterns.end()) continue; // reported by Validate
        source->SongIndex.push_back(int(index));
        CompiledPattern pattern;
        pattern.Length = std::max(0, found->second.Length);
        for (const SongTrack& track : found->second.Tracks) {
            CompiledTrack compiled;
            auto instrument = instruments.find(track.Instrument);
            compiled.Instrument = instrument == instruments.end() ? -1 : instrument->second;
            for (const std::string& note : track.Notes) compiled.Events.push_back(ParseEvent(note).value_or(Event{}));
            pattern.Tracks.push_back(std::move(compiled));
        }
        channels = std::max(channels, pattern.Tracks.size());
        source->Order.push_back(std::move(pattern));
    }
    source->PassesLeft = passes < 0 ? -1 : std::max(0, passes - 1);
    source->Channels.resize(channels);
    source->Pending.resize(channels);
    for (std::size_t i = 0; i < channels; ++i) source->Channels[i].Noise.State = 0x9E3779B9u + std::uint32_t(i) * 7919u;
    source->Bpm = song.Bpm > 0 ? song.Bpm : 120;
    const int rows = std::max(1, song.Rows);
    source->SamplesPerRow = double(MixRate) * 60.0 / (source->Bpm * rows);
    source->Volume = song.Volume;
    source->Swing = std::clamp(song.Swing, 0.0f, 0.75f);
    source->HumanizeTime = std::clamp(song.HumanizeTime, 0.0f, 0.05f);
    source->HumanizeVolume = std::clamp(song.HumanizeVolume, 0.0f, 1.0f);
    // The effects run only when something is sent to them.
    source->ReverbSettings = song.Reverb;
    source->DelaySettings = song.Delay;
    for (const CompiledInstrument& instrument : source->Instruments) {
        source->UseReverb |= instrument.Settings.Reverb > 0 && song.Reverb.Volume > 0;
        source->UseDelay |= instrument.Settings.Delay > 0 && song.Delay.Volume > 0;
    }
    if (source->UseReverb) source->ReverbEffect.Prepare(float(MixRate));
    if (source->UseDelay) {
        const double length = std::clamp(double(song.Delay.Rows), 0.0, 64.0) * source->SamplesPerRow;
        source->DelayEffect.Prepare(std::size_t(std::clamp(std::round(length), 1.0, 4.0 * MixRate)));
    }
    // Loop counts in the song's Order; the compiled Order skips unknown patterns, so it is mapped.
    source->Loop = -1;
    if (loop && song.Loop >= 0 && song.Loop < int(song.Order.size())) {
        int skipped = 0;
        for (int i = 0; i < song.Loop; ++i)
            if (!song.Patterns.contains(song.Order[std::size_t(i)])) ++skipped;
        source->Loop = std::min(song.Loop - skipped, int(source->Order.size()) - 1);
    }
    if (source->Order.empty() ||
        std::all_of(source->Order.begin(), source->Order.end(), [](auto& p) { return p.Length <= 0; })) {
        source->Ended = true;
        return source;
    }
    // The start: the first pattern at or after `startOrder` that exists (none: the beginning), and a row of it.
    if (startOrder > 0) {
        auto at = std::lower_bound(source->SongIndex.begin(), source->SongIndex.end(), startOrder);
        source->Position = at == source->SongIndex.end() ? 0 : int(at - source->SongIndex.begin());
    }
    const int length = source->Order[std::size_t(source->Position)].Length;
    source->Row = startRow > 0 && startRow < length ? startRow : 0;
    return source;
}

// false (logged) if it is not a song; what it refers to that does not exist is only a warning, and playing
// skips it.
bool Validate(const Song& song, std::string_view name) {
    if (song.Format != "bitmusic") {
        Log::Error("{}: not a BitMusic song (Format is \"{}\")", name, song.Format);
        return false;
    }
    if (song.Version > 2)
        Log::Warn("{}: made by a newer BitMusic (version {}); it may not sound right", name, song.Version);
    if (song.Bpm <= 0 || song.Rows <= 0) {
        Log::Error("{}: Bpm and Rows must be more than 0", name);
        return false;
    }
    if (song.Beats <= 0) Log::Warn("{}: Beats must be more than 0 (it is {})", name, song.Beats);
    for (const auto& [id, instrument] : song.Instruments) {
        if (!ParseWave(instrument.Wave)) {
            Log::Warn("{}: instrument \"{}\" has an unknown Wave \"{}\" (square is used)", name, id, instrument.Wave);
        }
        if (!ParseFilter(instrument.Filter)) {
            Log::Warn("{}: instrument \"{}\" has an unknown Filter \"{}\" (lowpass is used)", name, id,
                      instrument.Filter);
        }
        if (instrument.Wave == "sample" && instrument.Sample.empty())
            Log::Warn("{}: instrument \"{}\" is a sample without a Sample file (it is silent)", name, id);
    }
    for (const auto& [id, pattern] : song.Patterns)
        for (std::size_t t = 0; t < pattern.Tracks.size(); ++t) {
            const SongTrack& track = pattern.Tracks[t];
            if (!song.Instruments.contains(track.Instrument)) {
                Log::Warn("{}: pattern \"{}\", track {}: no instrument \"{}\"", name, id, t, track.Instrument);
            }
            for (std::size_t row = 0; row < track.Notes.size(); ++row)
                if (!ParseEvent(track.Notes[row])) {
                    Log::Warn("{}: pattern \"{}\", track {}, row {}: \"{}\" is not a note", name, id, t, row,
                              track.Notes[row]);
                }
        }
    for (const std::string& id : song.Order)
        if (!song.Patterns.contains(id)) {
            Log::Warn("{}: Order names a pattern \"{}\" that does not exist", name, id);
        }
    return true;
}

} // namespace

std::optional<float> ParseNote(std::string_view text) {
    text = Trim(text);
    if (text.empty()) return std::nullopt;
    if (std::isdigit(static_cast<unsigned char>(text[0]))) {
        std::optional<float> number = ParseFloat(text);
        if (!number || *number > 127) return std::nullopt;
        return number;
    }
    static constexpr int Semitones[7] = {9, 11, 0, 2, 4, 5, 7}; // A B C D E F G
    const char letter = char(std::toupper(static_cast<unsigned char>(text[0])));
    if (letter < 'A' || letter > 'G') return std::nullopt;
    int note = Semitones[letter - 'A'];
    text.remove_prefix(1);
    if (!text.empty() && (text[0] == '#' || text[0] == 'b')) {
        note += text[0] == '#' ? 1 : -1;
        text.remove_prefix(1);
    }
    int octave = 0;
    auto [end, error] = std::from_chars(text.data(), text.data() + text.size(), octave);
    if (text.empty() || error != std::errc() || end != text.data() + text.size() || octave < -1 || octave > 9)
        return std::nullopt;
    return float((octave + 1) * 12 + note);
}

std::unique_ptr<MusicSource> MakeSongSource(const Song& song, bool loop, int order, int row, int passes) {
    return Compile(song, loop, order, row, passes);
}

std::unique_ptr<MusicSource> MakeNoteSource(const Instrument& instrument, float note, float volume, const Song* song) {
    auto source = std::make_unique<NoteSource>();
    source->Instrument = CompileInstrument(instrument, song);
    source->Voice.Noise.State = 0x9E3779B9u;
    Event event{.Type = Event::Kind::On, .Note = note};
    source->Voice.Start(&source->Instrument, event, std::max(0.0f, volume));
    return source;
}

std::vector<float> RenderSong(const Song& song, double seconds) {
    auto source = Compile(song, false);
    const int frames = int(seconds * MixRate);
    std::vector<float> out(std::size_t(frames) * 2, 0.0f);
    source->Render(out.data(), frames);
    return out;
}

} // namespace Detail

std::optional<NoteEntry> NoteEntry::Parse(std::string_view text) { return Detail::ParseEvent(text); }

std::string NoteEntry::ToString() const {
    std::string text;
    if (Type == Kind::Off) text = "off";
    if (Type == Kind::On) {
        text = NoteName(Note);
        for (float note : Chord) text += "+" + NoteName(note);
        if (Volume != 1) text += ":" + Detail::FloatText(Volume);
    }
    for (const NoteEffect& effect : Effects) {
        auto name = std::find_if(Detail::EffectNames.begin(), Detail::EffectNames.end(),
                                 [&](auto& entry) { return entry.second == effect.Target; });
        if (!text.empty()) text += ' ';
        text += std::string(name->first) + (effect.Ramp ? ">" : "=") + Detail::FloatText(effect.Value);
        if (effect.Ramp && effect.Rows != 1) text += "@" + Detail::FloatText(effect.Rows);
    }
    return text;
}

std::optional<float> ParseNote(std::string_view text) { return Detail::ParseNote(text); }

std::string NoteName(float note) {
    static constexpr const char* Names[12] = {"C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"};
    if (note >= 0 && note <= 127 && note == std::floor(note)) {
        const int n = int(note);
        return Names[n % 12] + std::to_string(n / 12 - 1);
    }
    return Detail::FloatText(note);
}

std::vector<float> Song::Render(int passes, std::uint64_t muted) const {
    auto source = Detail::Compile(*this, passes > 1, 0, 0, std::max(1, passes));
    source->Muted = muted;
    constexpr int Block = 4096;
    constexpr std::uint64_t Longest = std::uint64_t(Detail::MixRate) * 3600;
    std::vector<float> out;
    bool playing = true;
    while (playing && source->Frames < Longest) {
        const std::size_t at = out.size();
        out.resize(at + 2 * Block, 0.0f);
        playing = source->Render(out.data() + at, Block);
    }
    out.resize(std::size_t(std::min(source->Frames, Longest)) * 2);
    return out;
}

std::optional<Song> Song::Load(const std::filesystem::path& path) {
    const std::filesystem::path full = path.is_absolute() ? path : Files::AssetPath(path);
    std::optional<std::string> text = Files::Read(full);
    if (!text) {
        Log::Error("Song {}: cannot read the file", path.string());
        return std::nullopt;
    }
    std::optional<Song> song = Parse(*text, path.string());
    if (song) song->LoadSamples(full.parent_path());
    return song;
}

bool Song::LoadSamples(const std::filesystem::path& folder) {
    const std::filesystem::path base = folder.is_absolute() ? folder : Files::AssetPath(folder);
    bool ok = true;
    for (const auto& [id, instrument] : Instruments) {
        if (instrument.Wave != "sample" || instrument.Sample.empty() || Samples.contains(instrument.Sample)) continue;
        const std::filesystem::path file = base / std::filesystem::path(instrument.Sample);
        std::optional<std::vector<std::uint8_t>> bytes = Files::ReadBytes(file);
        std::string error = "cannot read the file";
        std::optional<std::vector<float>> stereo;
        if (bytes) stereo = Detail::DecodeAudio(*bytes, &error);
        if (!stereo) {
            Log::Error("Song: sample \"{}\" of instrument \"{}\": {}", instrument.Sample, id, error);
            ok = false;
            continue;
        }
        auto mono = std::make_shared<std::vector<float>>(stereo->size() / 2);
        for (std::size_t i = 0; i < mono->size(); ++i) (*mono)[i] = ((*stereo)[2 * i] + (*stereo)[2 * i + 1]) * 0.5f;
        Samples[instrument.Sample] = std::move(mono);
    }
    return ok;
}

std::optional<Song> Song::Parse(std::string_view json, std::string_view name) {
    std::optional<Song> song = Data::FromJson<Song>(json, name);
    if (!song) return std::nullopt;
    if (!Detail::Validate(*song, name)) return std::nullopt;
    return song;
}

bool Song::Save(const std::filesystem::path& path) const {
    const std::filesystem::path full = path.is_absolute() ? path : Files::SavePath(path);
    return Files::Write(full, Data::ToJson(*this));
}

double Song::Duration() const {
    if (Bpm <= 0 || Rows <= 0) return 0;
    long long rows = 0;
    for (const std::string& id : Order)
        if (auto found = Patterns.find(id); found != Patterns.end()) rows += std::max(0, found->second.Length);
    return double(rows) * 60.0 / (double(Bpm) * Rows);
}

} // namespace BitMotor
