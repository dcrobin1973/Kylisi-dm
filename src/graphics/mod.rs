//! Rendering: a wgpu quad pipeline, a glyph atlas and the draw list.

pub mod effects;
pub mod scene;
pub mod text;

mod renderer;

pub use renderer::{write_ppm, Renderer};
