//! Everything that draws (feature "render"): textures, sprites, the camera, lights and the GPU renderer.
pub mod atlas;
pub mod camera;
#[cfg(feature = "debug")]
pub mod debug_panel;
pub mod gpu;
pub mod light;
#[cfg(feature = "3d")]
pub mod model;
pub mod particles;
pub(crate) mod renderer;
pub mod sprite;
pub mod sprite_file;
pub mod texture;

pub use gpu::{CustomRenderer, Frame};
pub use camera::{current_camera, set_camera, Camera2D};
pub use light::{lighting, Light2D, ScreenEffects, ToneMap};
pub use renderer::{linear_color, to_linear};
pub use sprite::{Layer, RenderTexture, Sprite2D};
pub use texture::{Filter, Image, Region, Texture};
pub use atlas::{Animation, Atlas, Socket};
pub use particles::{ParticleRange, ParticleStyle, Particles};
pub use sprite_file::{pack_sprites, BakedFrame, PackedAtlas, SpriteFile};
#[cfg(test)]
mod tests;
