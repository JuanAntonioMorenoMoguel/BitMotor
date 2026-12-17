// BitMotor benchmarks (C++). The same scenarios, with the same names and sizes, are in bench/rust, so that
// bench/compare.py can put both side by side.
//     BitMotorBench                       every scenario
//     BitMotorBench --filter audio        only names that contain "audio"
//     BitMotorBench --reps 15 --out cpp.json
// Run from the repository root (it reads example assets).
#include "Bench.h"

#include "Audio/AudioInternal.h"
#include "Core/ScenesInternal.h"
#include "Core/TimeInternal.h"
#include "Render/SpritesInternal.h"
#include "Text/FontInternal.h"

#include <BitMotor/BitMotor.h>

#include <cstring>
#include <fstream>
#include <iterator>
#include <map>
#include <string>
#include <vector>

using namespace BitMotor;

namespace {

std::vector<std::uint8_t> ReadBytes(const char* path) {
    std::ifstream file(path, std::ios::binary);
    return {std::istreambuf_iterator<char>(file), {}};
}

std::string ReadText(const char* path) {
    std::ifstream file(path, std::ios::binary);
    return {std::istreambuf_iterator<char>(file), {}};
}

// ---------------------------------------------------------------- data
struct Item {
    int Id = 0;
    std::string Name;
    float Weight = 0;
    Vec2 Position;
    std::vector<int> Tags;
    bool Rare = false;
};
BITMOTOR_FIELDS(Item, Id, Name, Weight, Position, Tags, Rare)

struct Inventory {
    std::string Owner;
    int Gold = 0;
    std::vector<Item> Items;
    std::map<std::string, int> Counters;
};
BITMOTOR_FIELDS(Inventory, Owner, Gold, Items, Counters)

Inventory MakeInventory(int count) {
    Inventory inv{.Owner = "bench", .Gold = 12345};
    for (int i = 0; i < count; ++i) {
        inv.Items.push_back(Item{.Id = i,
                                 .Name = "item_" + std::to_string(i),
                                 .Weight = float(i) * 0.25f,
                                 .Position = {float(i), float(-i)},
                                 .Tags = {i % 7, i % 11, i % 13},
                                 .Rare = i % 10 == 0});
        if (i % 100 == 0) inv.Counters["counter_" + std::to_string(i)] = i;
    }
    return inv;
}

// ---------------------------------------------------------------- events / services / scenes
struct Hit {
    int Damage;
};

struct Counter : Service {
    int Value = 0;
};

struct Physics : Manager {
    int Steps = 0;
    void Update() override { ++Steps; }
};
struct Enemies : Manager {
    void Update() override { Get<Physics>().Steps += 2; }
};
struct Hud : Manager {};
struct Level : Scene {
    Level() {
        Add<Physics>();
        Add<Enemies>();
        Add<Hud>();
    }
};

void MathBenches() {
    Bench::Run("math.vec2", 1e7, [] {
        Vec2 v{1, 2};
        float sum = 0;
        for (int i = 0; i < 10'000'000; ++i) {
            v = Normalize(Rotate(v, 0.001f) + Vec2{0.5f, 0.25f});
            sum += Dot(v, {0.3f, 0.7f});
        }
        Bench::Keep(sum);
    });
    Bench::Run("math.mat4_mul", 1e6, [] {
        Mat4 m = Mat4::Identity();
        Mat4 step = Mat4::Transform({1, 2, 3}, Quat::FromEuler(0.01f, 0.02f, 0.03f), {1, 1, 1});
        Vec3 p{0, 0, 0};
        for (int i = 0; i < 1'000'000; ++i) {
            m = m * step;
            p = m.TransformPoint(p) * 0.5f;
        }
        Bench::Keep(p);
    });
    Bench::Run("math.mat4_inverse", 1e6, [] {
        Mat4 m = Mat4::Perspective(1.0f, 16.0f / 9.0f, 0.1f, 100.0f) * Mat4::LookAt({1, 2, 3}, {0, 0, 0});
        float sum = 0;
        for (int i = 0; i < 1'000'000; ++i) {
            Mat4 inv = m.Inverse();
            sum += inv.TransformPoint(Vec3{float(i & 7), 1, 2}).X;
        }
        Bench::Keep(sum);
    });
    Bench::Run("math.random", 1e7, [] {
        Random random(42);
        float sum = 0;
        for (int i = 0; i < 10'000'000; ++i) sum += random.Unit();
        Bench::Keep(sum);
    });
    Bench::Run("math.noise", 1e7, [] {
        float sum = 0;
        for (int i = 0; i < 10'000'000; ++i) sum += Noise1D(float(i) * 0.01f, 7);
        Bench::Keep(sum);
    });
    Bench::Run("math.ease", 1e7, [] {
        const Ease::Function eases[] = {Ease::InOutSine, Ease::OutBack, Ease::OutBounce, Ease::InOutElastic,
                                        Ease::InOutCubic};
        float sum = 0;
        for (int i = 0; i < 10'000'000; ++i) sum += eases[i % 5](float(i % 1000) * 0.001f);
        Bench::Keep(sum);
    });
}

void CoreBenches() {
    Bench::Run("events.emit", 1e5, [] {
        int total = 0;
        std::vector<Subscription> subs;
        for (int i = 0; i < 100; ++i) subs.push_back(Events::On<Hit>([&total](const Hit& h) { total += h.Damage; }));
        for (int i = 0; i < 100'000; ++i) Events::Emit(Hit{i & 3});
        Bench::Keep(total);
    });
    Bench::Run("events.subscribe", 1e5, [] {
        int total = 0;
        for (int i = 0; i < 100'000; ++i) {
            Subscription s = Events::On<Hit>([&total](const Hit& h) { total += h.Damage; });
            Bench::Keep(s);
        }
        Bench::Keep(total);
    });
    Services::Add<Counter>();
    Bench::Run("services.get", 1e7, [] {
        for (int i = 0; i < 10'000'000; ++i) {
            Counter& c = Services::Get<Counter>();
            c.Value += 1;
            Bench::Keep(c);
        }
    });
    Services::Remove<Counter>();

    Bench::Run("tasks.tween", 600, [] {
        Detail::TaskList list;
        std::vector<float> values(10'000, 0.0f);
        int done = 0;
        for (float& v : values)
            list.Run(Sequence()
                         .Wait(0.1f)
                         .Tween(v, 100.0f, 2.0f, Ease::OutBack)
                         .Parallel(Sequence().Tween(v, 0.0f, 1.0f), Sequence().Wait(0.5f))
                         .Do([&done] { ++done; }));
        for (int t = 0; t < 600; ++t) list.Update(1.0f / 60.0f);
        Bench::Keep(done);
    });

    Detail::ResetTime(60);
    Bench::Run("scenes.push_pop", 1e4, [] {
        for (int i = 0; i < 10'000; ++i) {
            Scenes::Push(MakeScene<Level>());
            Detail::ApplySceneChanges();
            Detail::BeginUpdate();
            Detail::UpdateScenes();
            Scenes::Pop();
            Detail::ApplySceneChanges();
        }
    });
    Detail::ShutdownScenes();

    const Inventory inventory = MakeInventory(10'000);
    const std::string json = Data::ToJson(inventory);
    Bench::Run("data.to_json", 1e4, [&] { Bench::Keep(Data::ToJson(inventory)); });
    Bench::Run("data.from_json", 1e4, [&] {
        auto back = Data::FromJson<Inventory>(json);
        Bench::Keep(back->Items.size());
    });
}

void RenderBenches() {
    Detail::ResetTime(60);
    Bench::Run("sprites.build", 1e5, [] {
        Detail::ResetSprites();
        for (int i = 0; i < 100'000; ++i)
            Screen::Draw(Sprite2D{.Position = {float(i % 640), float(i % 360)},
                                  .Rotation = float(i) * 0.01f,
                                  .Layer = i % 4 == 0 ? Layer::Hud : Layer::World,
                                  .Depth = float(i % 97)});
        std::vector<Detail::SpriteInstance> instances;
        std::vector<Detail::SpriteBatch> batches;
        Detail::BuildSprites(Detail::SpriteQueue(), instances, batches);
        Bench::Keep(instances.size());
        Detail::ResetSprites();
    });
    Bench::Run("particles.update", 20'000.0 * 300, [] {
        Particles particles(20'000, 3);
        ParticleStyle style{.Life = {4, 6}, .Speed = {20, 80}, .Spread = Tau, .Gravity = {0, 30}, .Drag = 0.5f,
                            .Spin = {-2, 2}};
        particles.Emit(style, {320, 180}, 20'000);
        for (int i = 0; i < 300; ++i) {
            Detail::BeginUpdate();
            particles.Update();
        }
        Detail::ResetSprites();
        particles.Draw();
        Bench::Keep(Detail::SpriteQueue().size());
        Detail::ResetSprites();
    });
    const std::string model = ReadText("examples/12_3D/Assets/robot.bitmodel");
    Bench::Run("model.parse", 100, [&] {
        for (int i = 0; i < 100; ++i) {
            auto file = ModelFile::Parse(model, "robot");
            Bench::Keep(file.has_value());
        }
    });
}

void TextBenches() {
    const std::string line = "The quick brown fox jumps over the lazy dog, 0123456789!";
    Bench::Run("text.layout", 1e4, [&] {
        std::size_t glyphs = 0;
        for (int i = 0; i < 10'000; ++i) glyphs += Text::Layout(line, {0, 0}, {}, 160).size();
        Bench::Keep(glyphs);
    });
    const std::vector<std::uint8_t> ttf = ReadBytes("examples/13_Extras/Assets/fonts/PressStart2P.ttf");
    Bench::Run("text.bake_ttf", 20, [&] {
        for (int i = 0; i < 20; ++i) {
            Detail::BakedFont baked;
            std::string error;
            Detail::BakeTtf(ttf, {.Size = 16}, baked, error);
            Bench::Keep(baked.Glyphs.size());
        }
    });
}

void AudioBenches() {
    // 64 voices mixed for 10 s at 48 kHz, as the device thread would.
    Sound tone = Sound::Synth(2.0f, [](Voice& v, float, float dt) { return Synth::Square(Synth::Advance(v.Phase[0], 220.0f, dt)) * 0.1f; }, 64);
    constexpr int Rate = 48'000, Seconds = 10, Block = 512;
    Bench::Run("audio.mix", double(Rate) * Seconds, [&] {
        Detail::ResetAudio();
        std::vector<float> out(Block * 2);
        for (int f = 0; f < Rate * Seconds; f += Block) {
            if (f % (Rate / 4) < Block)
                for (int v = 0; v < 16; ++v) tone.Play(0.5f, 1.0f + float(v) * 0.01f, float(v % 3 - 1) * 0.5f);
            std::memset(out.data(), 0, out.size() * sizeof(float));
            Detail::MixAudio(out.data(), Block);
            Bench::Keep(out[0]);
        }
        Detail::ResetAudio();
    });
    const std::vector<std::uint8_t> ogg = ReadBytes("examples/09_Audio/Assets/chirp.ogg");
    Bench::Run("audio.decode_ogg", 50, [&] {
        for (int i = 0; i < 50; ++i) Bench::Keep(Detail::DecodeAudio(ogg)->size());
    });
    std::optional<Song> song = Song::Parse(ReadText("examples/09_Audio/Assets/song.bitmusic"), "song");
    Bench::Run("audio.song_render", double(Rate) * 30, [&] {
        if (song) Bench::Keep(Detail::RenderSong(*song, 30.0).size());
    });
}

} // namespace

int main(int argc, char** argv) {
    std::string out = "bench-cpp.json";
    for (int i = 1; i < argc; ++i) {
        std::string arg = argv[i];
        if (arg == "--filter" && i + 1 < argc) Bench::Settings().Filter = argv[++i];
        else if (arg == "--reps" && i + 1 < argc) Bench::Settings().Reps = std::max(1, std::atoi(argv[++i]));
        else if (arg == "--out" && i + 1 < argc) out = argv[++i];
    }
    MathBenches();
    CoreBenches();
    RenderBenches();
    TextBenches();
    AudioBenches();
    if (!Bench::WriteJson(out, "cpp")) {
        std::printf("cannot write %s\n", out.c_str());
        return 1;
    }
    std::printf("written %s\n", out.c_str());
    return 0;
}
