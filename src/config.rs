use serde::{Deserialize, Serialize};

/// Runtime calibration + display settings (persisted to JSON).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadarSettings {
    pub scale_mul: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub dot_size_player: f32,
    pub dot_size_monster: f32,
    pub dot_size_object: f32,
    pub show_minimap: bool,
}

impl Default for RadarSettings {
    fn default() -> Self {
        Self {
            scale_mul: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
            dot_size_player: 6.0,
            dot_size_monster: 4.0,
            dot_size_object: 3.0,
            show_minimap: true,
        }
    }
}

impl RadarSettings {
    pub fn load(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)?)
    }
}
