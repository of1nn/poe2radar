use glam::Vec2;

/// Fixed-size metadata handle — no heap allocation in the render hot path.
/// The memory thread resolves metadata strings once and stores them in a side cache;
/// render reads only the stable `metadata_id` index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MetadataId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityCategory {
    Player,
    Monster,
    Npc,
    Chest,
    Transition,
    Object,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rarity {
    Normal = 0,
    Magic = 1,
    Rare = 2,
    Unique = 3,
    NonMonster = -1,
}

impl Rarity {
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Normal,
            1 => Self::Magic,
            2 => Self::Rare,
            3 => Self::Unique,
            _ => Self::Normal,
        }
    }
}

/// Render-ready entity dot — all fields are POD; no `String` in the hot path.
#[derive(Debug, Clone, Copy)]
pub struct EntityDot {
    pub id: u32,
    pub address: u64,
    pub grid: Vec2,
    pub world: glam::Vec3,
    pub category: EntityCategory,
    pub metadata_id: MetadataId,
    pub hp_cur: i32,
    pub hp_max: i32,
    pub poi: bool,
    pub reaction: u8,
    pub rarity: Rarity,
    pub opened: bool,
}

impl EntityDot {
    pub fn is_alive(&self) -> bool {
        self.hp_max <= 0 || self.hp_cur > 0
    }

    pub fn is_friendly(&self) -> bool {
        (self.reaction & 0x7F) == 1
    }

    pub fn hp_fraction(&self) -> f32 {
        if self.hp_max > 0 {
            (self.hp_cur as f32 / self.hp_max as f32).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MapUi {
    pub visible: bool,
    pub shift_x: f32,
    pub shift_y: f32,
    pub zoom: f32,
}

/// Screen-space projected dot for the render thread (precomputed where possible).
#[derive(Debug, Clone, Copy)]
pub struct ScreenDot {
    pub screen: glam::Vec2,
    pub color: [f32; 4],
    pub radius: f32,
    pub category: EntityCategory,
    pub rarity: Rarity,
}
