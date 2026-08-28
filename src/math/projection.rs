//! Isometric map projection — ported from MapProjection.cs / GridConstants.cs.
//!
//! PoE renders the map with a 38.7° camera tilt and a player-centered frame.

use glam::Vec2;

/// One grid cell = 250/23 ≈ 10.8696 world units.
pub const GRID_TO_WORLD: f32 = 250.0 / 23.0;
#[allow(dead_code)]
pub const WORLD_TO_GRID: f32 = 1.0 / GRID_TO_WORLD;

/// cos(38.7°) — PoE isometric map camera tilt
pub const CAMERA_COS: f32 = 0.780_737_1;
/// sin(38.7°)
pub const CAMERA_SIN: f32 = 0.624_869_35;

#[derive(Debug, Clone, Copy)]
pub struct ProjectionConfig {
    pub map_scale: f32,
    pub scale_mul: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub map_center: Vec2,
}

impl Default for ProjectionConfig {
    fn default() -> Self {
        Self {
            map_scale: 1.0,
            scale_mul: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
            map_center: Vec2::ZERO,
        }
    }
}

/// Convert grid delta (target − player) to screen-space delta on the map.
pub fn grid_delta_to_map_delta(delta: Vec2, map_scale: f32, delta_world_z: f32) -> Vec2 {
    let dz = delta_world_z / GRID_TO_WORLD;
    let scale = map_scale;
    Vec2::new(
        scale * (delta.x - delta.y) * CAMERA_COS,
        scale * (dz - (delta.x + delta.y)) * CAMERA_SIN,
    )
}

/// Project a grid cell to map pixel coordinates (window-relative).
pub fn grid_to_map_point(
    grid_cell: Vec2,
    player_grid: Vec2,
    config: &ProjectionConfig,
    delta_world_z: f32,
) -> Vec2 {
    let delta = grid_cell - player_grid;
    let effective_scale = config.map_scale * config.scale_mul;
    let md = grid_delta_to_map_delta(delta, effective_scale, delta_world_z);
    Vec2::new(
        config.map_center.x + md.x + config.offset_x,
        config.map_center.y + md.y + config.offset_y,
    )
}

/// World → screen via row-major 4×4 matrix from Camera.WorldToScreenMatrix.
pub fn world_to_screen(world: glam::Vec3, matrix: &[f32; 16], screen_w: f32, screen_h: f32) -> Option<Vec2> {
    let x = world.x;
    let y = world.y;
    let z = world.z;

    let clip_x = x * matrix[0] + y * matrix[4] + z * matrix[8] + matrix[12];
    let clip_y = x * matrix[1] + y * matrix[5] + z * matrix[9] + matrix[13];
    let clip_w = x * matrix[3] + y * matrix[7] + z * matrix[11] + matrix[15];

    if clip_w.abs() < 1e-6 {
        return None;
    }

    let ndc_x = clip_x / clip_w;
    let ndc_y = clip_y / clip_w;

    Some(Vec2::new(
        (ndc_x + 1.0) * 0.5 * screen_w,
        (1.0 - ndc_y) * 0.5 * screen_h,
    ))
}
