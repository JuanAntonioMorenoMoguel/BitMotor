// Writes valid example files (the seeds) that make_corpus.py breaks into the corpus: what the engine's own
// writers produce, so they are always in the current format.
//     BitMotorSeeds bench/security/seeds
#include <BitMotor/BitMotor.h>

#include <filesystem>
#include <fstream>
#include <iterator>

using namespace BitMotor;
namespace fs = std::filesystem;

namespace {

std::string ReadText(const fs::path& path) {
    std::ifstream file(path, std::ios::binary);
    return {std::istreambuf_iterator<char>(file), {}};
}

void Write(const fs::path& path, const void* data, std::size_t size) {
    fs::create_directories(path.parent_path());
    std::ofstream(path, std::ios::binary).write(static_cast<const char*>(data), std::streamsize(size));
}

void Write(const fs::path& path, const std::string& text) { Write(path, text.data(), text.size()); }

} // namespace

int main(int argc, char** argv) {
    const fs::path out = argc > 1 ? argv[1] : "bench/security/seeds";
    auto model = ModelFile::Parse(ReadText("examples/12_3D/Assets/robot.bitmodel"), "robot");
    if (!model) return 1;
    Write(out / "model" / "robot.bitmodel", model->ToJson());
    std::vector<std::uint8_t> glb = Modeling::ExportGlb(*model);
    Write(out / "gltf" / "robot.glb", glb.data(), glb.size());
    Modeling::ObjFiles obj = Modeling::ExportObj(*model);
    Write(out / "obj" / "robot.obj", obj.Obj + std::string(1, '\0') + obj.Mtl);

    SpriteFile sprite;
    sprite.Size = {8, 8};
    sprite.Palette = {{.Name = "ink", .Color = Color::Hex(0x202030)}, {.Name = "skin", .Color = Color::Hex(0xf0c090)}};
    sprite.Layers = {SpriteLayer{.Name = "body"}};
    sprite.Frames = {SpriteFrame{.Duration = 100}, SpriteFrame{.Duration = 100}};
    std::vector<std::uint8_t> pixels(64);
    for (std::size_t i = 0; i < pixels.size(); ++i) pixels[i] = std::uint8_t(i % 3);
    for (int f = 0; f < 2; ++f) {
        SpriteCel cel{.Layer = 0, .Frame = f};
        cel.SetIndices({0, 0}, {8, 8}, pixels);
        sprite.Cels.push_back(cel);
    }
    sprite.Tags = {SpriteTag{.Name = "walk", .From = 0, .To = 1}};
    Write(out / "sprite" / "hero.bitsprite", sprite.ToJson());

    return 0;
}
