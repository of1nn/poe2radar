//! Transparent DirectX 11 overlay via hudhook + Dear ImGui (Windows only).

mod renderer;

pub use renderer::{run_overlay_loop, OverlayControl};
