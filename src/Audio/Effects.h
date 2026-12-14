#pragma once
// The song synthesizer's building blocks that keep buffers or need more than one sample of state: the
// resonant filter of an instrument and the song's reverb and delay. docs/BitMusic.md describes exactly what
// they do; keep both in step. They run on the audio thread: they only allocate in Prepare.
#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
#include <vector>

namespace BitMotor::Detail {

// A state-variable filter (topology-preserving transform): low-pass, high-pass or band-pass with resonance.
struct StateVariableFilter {
    enum class Mode { LowPass, HighPass, BandPass };
    float Ic1 = 0, Ic2 = 0;

    // `hz`: the cutoff (clamped to 20 Hz .. 0.45 of the rate); `resonance` 0..1.
    float operator()(float x, float hz, float resonance, Mode mode, float rate) {
        constexpr float Pi = 3.14159265359f;
        const float fc = std::clamp(hz, 20.0f, 0.45f * rate);
        const float g = std::tan(Pi * fc / rate);
        const float k = 2.0f * (1.0f - 0.97f * std::clamp(resonance, 0.0f, 1.0f));
        const float a1 = 1.0f / (1.0f + g * (g + k)), a2 = g * a1, a3 = g * a2;
        const float v3 = x - Ic2;
        const float v1 = a1 * Ic1 + a2 * v3;
        const float v2 = Ic2 + a2 * Ic1 + a3 * v3;
        Ic1 = 2.0f * v1 - Ic1;
        Ic2 = 2.0f * v2 - Ic2;
        switch (mode) {
        case Mode::HighPass:
            return x - k * v1 - v2;
        case Mode::BandPass:
            return v1;
        default:
            return v2;
        }
    }
};

// A stereo reverb after Freeverb (Jezar at Dreampoint, public domain): eight parallel comb filters with damping
// and four allpass filters per side, the right side's delays 23 samples longer.
class Reverb {
public:
    void Prepare(float rate) {
        static constexpr std::array<int, 8> Combs{1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617};
        static constexpr std::array<int, 4> Allpasses{556, 441, 341, 225};
        const float scale = rate / 44100.0f;
        for (int side = 0; side < 2; ++side) {
            const int spread = side == 0 ? 0 : 23;
            for (std::size_t i = 0; i < Combs.size(); ++i)
                Comb[side][i].Buffer.assign(std::size_t(float(Combs[i] + spread) * scale), 0.0f);
            for (std::size_t i = 0; i < Allpasses.size(); ++i)
                Allpass[side][i].Buffer.assign(std::size_t(float(Allpasses[i] + spread) * scale), 0.0f);
        }
    }

    // `size`, `damping` and `width` 0..1. Adds the reverb of `in` (left and right summed) to `left` and `right`.
    void Process(float inLeft, float inRight, float size, float damping, float width, float volume, float& left,
                 float& right) {
        const float input = (inLeft + inRight) * 0.015f;
        const float feedback = std::clamp(size, 0.0f, 1.0f) * 0.28f + 0.7f;
        const float damp = std::clamp(damping, 0.0f, 1.0f) * 0.4f;
        float out[2] = {0, 0};
        for (int side = 0; side < 2; ++side) {
            for (CombFilter& comb : Comb[side]) out[side] += comb.Process(input, feedback, damp);
            for (AllpassFilter& allpass : Allpass[side]) out[side] = allpass.Process(out[side]);
        }
        const float w = std::clamp(width, 0.0f, 1.0f), wet = 3.0f * volume;
        const float wet1 = wet * (w / 2.0f + 0.5f), wet2 = wet * ((1.0f - w) / 2.0f);
        const float l = out[0] * wet1 + out[1] * wet2, r = out[1] * wet1 + out[0] * wet2;
        Quiet = std::abs(l) + std::abs(r) < 1e-6f ? Quiet + 1 : 0;
        left += l;
        right += r;
    }

    // It has been silent for longer than its longest comb: nothing is left in it.
    bool Silent() const { return Quiet > Comb[1].back().Buffer.size() + 64; }

private:
    struct CombFilter {
        std::vector<float> Buffer;
        std::size_t At = 0;
        float Store = 0;
        float Process(float input, float feedback, float damp) {
            const float output = Buffer[At];
            Store = output * (1.0f - damp) + Store * damp;
            Buffer[At] = input + Store * feedback;
            if (++At >= Buffer.size()) At = 0;
            return output;
        }
    };
    struct AllpassFilter {
        std::vector<float> Buffer;
        std::size_t At = 0;
        float Process(float input) {
            const float buffered = Buffer[At];
            Buffer[At] = input + buffered * 0.5f;
            if (++At >= Buffer.size()) At = 0;
            return buffered - input;
        }
    };
    std::array<std::array<CombFilter, 8>, 2> Comb;
    std::array<std::array<AllpassFilter, 4>, 2> Allpass;
    std::size_t Quiet = 0;
};

// A stereo echo of `length` samples with feedback and darkening repeats; ping-pong bounces it left to right.
class Delay {
public:
    void Prepare(std::size_t length) {
        Length = std::max<std::size_t>(1, length);
        Left.assign(Length, 0.0f);
        Right.assign(Length, 0.0f);
        At = 0;
    }

    void Process(float inLeft, float inRight, float feedback, float damping, bool pingPong, float volume, float& left,
                 float& right) {
        const float fb = std::clamp(feedback, 0.0f, 0.95f);
        const float k = 1.0f - 0.9f * std::clamp(damping, 0.0f, 1.0f);
        const float l = Left[At], r = Right[At];
        DampLeft += (l - DampLeft) * k;
        DampRight += (r - DampRight) * k;
        float writeLeft, writeRight;
        if (pingPong) {
            writeLeft = (inLeft + inRight) * 0.5f + DampRight * fb;
            writeRight = DampLeft * fb;
        } else {
            writeLeft = inLeft + DampLeft * fb;
            writeRight = inRight + DampRight * fb;
        }
        Left[At] = writeLeft;
        Right[At] = writeRight;
        if (++At >= Length) At = 0;
        Quiet = std::abs(writeLeft) + std::abs(writeRight) < 1e-6f ? Quiet + 1 : 0;
        left += l * volume;
        right += r * volume;
    }

    // Everything in the line has been silent for a whole turn.
    bool Silent() const { return Quiet > Length; }

private:
    std::vector<float> Left, Right;
    std::size_t Length = 1, At = 0, Quiet = 0;
    float DampLeft = 0, DampRight = 0;
};

} // namespace BitMotor::Detail
