# BitMotor

A Rust library to make simple games: 2D (sprites, atlas, camera, lights, particles), text and an immediate UI,
audio with the BitMusic synthesizer, local achievements and stats, custom renderers on wgpu and basic 3D.
It is the base that ProjectEGIDA, MONOCHROME and RogueInvasion will migrate to. The design (modules, API and
history) is in [docs/BitMotor.md](docs/BitMotor.md).

> The C++ version (SDL_GPU, CMake) is kept at the tag `cpp-final`. The C++ games still build against that tag
> until they are migrated.
> Not included yet: Steam, local multiplayer and online features.

## Using it

A game depends on the facade crate, from git (it is not published on crates.io):

```toml
[dependencies]
bitmotor = { git = "https://github.com/JuanAntonioMorenoMoguel/BitMotor" }
# or, with the repo next to the game: bitmotor = { path = "../BitMotor/crates/bitmotor" }
```

```rust
use bitmotor::input::{key_pressed, Key};
use bitmotor::prelude::*;

struct MyGame;

impl Game for MyGame {
    fn update(&mut self) {
        if key_pressed(Key::Escape) {
            bitmotor::quit();
        }
    }
}

fn main() {
    let config = Config { title: "My game".into(), ..Default::default() };
    std::process::exit(bitmotor::run(config, MyGame));
}
```

Modules are used as functions (`input::pressed`, `time::delta`, `music::play`): there are no managers to pass
around. The game holds Services (global) and a stack of Scenes with their Managers; Events decouple them and
Tasks run sequences.

## Crates

| Crate | Contents |
|---|---|
| `bitmotor-core` | Math, Colors, Core (loop, input, scenes, services, events, tasks, data, settings, files) and Render (wgpu: sprites, atlas, camera, lighting, particles, render textures, `render::gpu` for custom renderers and compute, 3D with the `3d` feature, debug panel with `debug`) |
| `bitmotor-ui` | Text (fonts, rich text, typewriter, translations with `tr`) and the immediate UI, with `ui::jfx` for the look of JavaFX's Modena theme (see [docs/JFxStyle.md](docs/JFxStyle.md)) |
| `bitmotor-audio` | Sounds, music with crossfades, procedural music and BitMusic songs (see [docs/BitMusic.md](docs/BitMusic.md)) |
| `bitmotor-platform` | Achievements, statistics, leaderboards and DLC, stored locally |
| `bitmotor` | The facade that games use: re-exports the others by feature and has `prelude` |

Features of `bitmotor`: `ui`, `audio`, `device` (the sound card), `platform` and `debug` (F1 or `--debug`) are on
by default; `3d` is off.

## Building

Needs Rust 1.87 or newer. On Linux also `libudev-dev`, `libxkbcommon-x11-0` and a Vulkan driver.

```sh
cargo test --workspace --all-features
cargo run --release --example 04_sprites
cargo run --release --features 3d --example 12_3d
```

Every example accepts `--frames N` (quit after N frames of 1/60 s) and `--screenshot file.png` (save the last
frame), plus `--debug` to open the debug panel.

## Layout

| Path | Contents |
|---|---|
| `crates/` | The five crates. Each one has its tests in `tests/` |
| `crates/bitmotor/examples/` | Examples `00_window` to `16_materials`, with their assets in the folders next to them |
| `bench/` | Speed benchmarks (`bench/rust`), fuzzing and the corpus of broken files (`bench/security`), size metrics and the results compared with the C++ version (`bench/results`) |
| `docs/` | Design document and the file formats (BitMusic, BitSprite, BitModel) |

## Dependencies

| Crate | Used for |
|---|---|
| wgpu, winit, gilrs | GPU, window and gamepads |
| image | Reading and writing images |
| serde, serde_json | `data` (saves, settings, every JSON format) |
| ab_glyph | TrueType fonts |
| symphonia, cpal | Decoding WAV, FLAC, MP3 and OGG; the sound card |
| egui, egui-winit | The debug panel |
| chrono, dirs, arboard, sys-locale, pollster, bytemuck | Dates, user folders, clipboard, language, small helpers |
