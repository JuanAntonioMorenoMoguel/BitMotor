// Fuzz targets (libFuzzer) for every reader of files that come from outside: one executable per target,
// chosen with BITMOTOR_FUZZ_TARGET. The same targets, with the same names, exist in bench/security/rust.
//     BitMotorFuzz_song corpus/song -max_total_time=60     fuzz for a minute
//     BitMotorFuzz_song corpus/song/*                     only run the broken-file corpus once
#include "Audio/AudioInternal.h"
#include "Render/ImageInternal.h"
#include "Text/FontInternal.h"

#include <BitMotor/BitMotor.h>

#include <cstdint>
#include <span>
#include <string>
#include <string_view>

using namespace BitMotor;

namespace {

struct Entry {
    std::string Name;
    float Value = 0;
    std::vector<int> List;
    Vec2 Where;
    Color Tint;
};
BITMOTOR_FIELDS(Entry, Name, Value, List, Where, Tint)

struct Document_ {
    int Version = 0;
    std::vector<Entry> Entries;
    std::map<std::string, float> Table;
    std::optional<std::string> Note;
};
BITMOTOR_FIELDS(Document_, Version, Entries, Table, Note)

void Run(std::span<const std::uint8_t> bytes) {
    std::string_view text(reinterpret_cast<const char*>(bytes.data()), bytes.size());
#if BITMOTOR_FUZZ_TARGET == 1 // data: any JSON through Document and Data::FromJson
    auto doc = ParseDocument("fuzz", text);
    if (doc.Ok()) {
        for (const std::string& key : doc.Keys()) (void)doc.Get<std::string>(key, "");
        auto value = Data::FromJson<Document_>(text);
        if (value) (void)Data::ToJson(*value);
    }
#elif BITMOTOR_FUZZ_TARGET == 2 // song: .bitmusic, then render a little of it
    if (auto song = Song::Parse(text)) {
        (void)Detail::RenderSong(*song, 0.05);
        (void)Data::ToJson(*song);
    }
#elif BITMOTOR_FUZZ_TARGET == 3 // notes: the note cells of a song
    (void)NoteEntry::Parse(text);
    (void)Detail::ParseNote(text);
#elif BITMOTOR_FUZZ_TARGET == 4 // model: .bitmodel, then export it again
    if (auto model = ModelFile::Parse(text)) {
        (void)model->ToJson();
        (void)Modeling::ExportGlb(*model);
        (void)Modeling::ExportObj(*model);
    }
#elif BITMOTOR_FUZZ_TARGET == 5 // sprite: .bitsprite, bake its first frame
    if (auto sprite = SpriteFile::Parse(text)) {
        if (!sprite->Frames.empty()) (void)sprite->Bake(0);
        (void)sprite->ToJson();
    }
#elif BITMOTOR_FUZZ_TARGET == 6 // gltf: .glb or .gltf text
    (void)Modeling::ImportGltf(bytes);
#elif BITMOTOR_FUZZ_TARGET == 7 // obj: .obj, with the part after a NUL byte as its .mtl
    std::size_t split = text.find('\0');
    (void)Modeling::ImportObj(text.substr(0, split), split == std::string_view::npos ? "" : text.substr(split + 1));
#elif BITMOTOR_FUZZ_TARGET == 8 // audio: WAV, FLAC, MP3 or OGG
    (void)Detail::DecodeAudio(bytes);
#elif BITMOTOR_FUZZ_TARGET == 9 // image: PNG and the rest stb reads
    (void)Detail::DecodeImage(bytes);
#elif BITMOTOR_FUZZ_TARGET == 10 // font: TTF/OTF baking
    Detail::BakedFont baked;
    std::string error;
    (void)Detail::BakeTtf(bytes, {.Size = 12}, baked, error);
#elif BITMOTOR_FUZZ_TARGET == 11 // text: UTF-8 and rich-text markup
    (void)Detail::Encode(Detail::Decode(text));
    (void)Text::Strip(text);
    (void)Text::RichLayout(text, {0, 0}, {}, 120);
    (void)Text::Wrap(text, 80);
#else
#error "Unknown BITMOTOR_FUZZ_TARGET"
#endif
}

} // namespace

extern "C" int LLVMFuzzerTestOneInput(const std::uint8_t* data, std::size_t size) {
    Run({data, size});
    return 0;
}
