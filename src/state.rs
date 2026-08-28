use std::sync::Arc;

use glam::Vec2;
use parking_lot::RwLock;

use crate::config::RadarSettings;
use crate::game::{EntityDot, MapUi, ScreenDot};

/// Shared snapshot written by the memory thread and read by the render thread.
#[derive(Debug, Clone)]
pub struct RadarState {
    pub in_game: bool,
    pub area_hash: u32,
    pub area_level: i32,
    pub map: MapUi,
    pub player_grid: Vec2,
    pub entities: Arc<[EntityDot]>,
    pub screen_dots: Arc<[ScreenDot]>,
    pub metadata: Arc<[String]>,
    pub camera_matrix: Option<[f32; 16]>,
    pub settings: RadarSettings,
    pub overlay_visible: bool,
    pub window_width: f32,
    pub window_height: f32,
}

impl Default for RadarState {
    fn default() -> Self {
        Self {
            in_game: false,
            area_hash: 0,
            area_level: 0,
            map: MapUi::default(),
            player_grid: Vec2::ZERO,
            entities: Arc::new([]),
            screen_dots: Arc::new([]),
            metadata: Arc::new([]),
            camera_matrix: None,
            settings: RadarSettings::default(),
            overlay_visible: true,
            window_width: 1920.0,
            window_height: 1080.0,
        }
    }
}

pub type SharedRadarState = Arc<RwLock<RadarState>>;

pub fn new_shared_state() -> SharedRadarState {
    Arc::new(RwLock::new(RadarState::default()))
}
