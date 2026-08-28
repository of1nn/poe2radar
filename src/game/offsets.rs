//! PoE2 memory offsets — ported from POE2Radar.Core/Game/Poe2Offsets.cs.
//!
//! Markers: ✓ = confirmed against live PoE2 in the C# project; (GH2) = from GameHelper2.
//! **These drift every game patch** — re-validate with POE2Radar.Research or manual probing.

pub mod poe2 {
    /// Tile→world = 250, tile→grid = 23 ⇒ world/grid ratio ≈ 10.8696. ✓
    pub const WORLD_TO_GRID_RATIO: f32 = 250.0 / 23.0;

    pub const NETWORK_BUBBLE_GRID: i32 = 150;

    pub mod game_state {
        pub const CURRENT_STATE_PTR: i64 = 0x08;
        pub const STATES: i64 = 0x48;
        pub const STATE_SLOT_STRIDE: i64 = 0x10;
        pub const STATE_SLOT_COUNT: i32 = 12;
    }

    pub mod in_game_state {
        pub const AREA_INSTANCE_DATA: i64 = 0x290;
        pub const UI_ROOT: i64 = 0x2F0;
        pub const CAMERA: i64 = 0x368;
        pub const WORLD_DATA: i64 = 0x310;
    }

    pub mod area_instance {
        pub const AREA_INFO_PTR: i64 = 0x0A0;
        pub const LOCAL_PLAYER: i64 = 0x5A0;
        pub const AWAKE_ENTITIES: i64 = 0x6C0;
        pub const SLEEPING_ENTITIES: i64 = 0x6D0;
        pub const TERRAIN_METADATA: i64 = 0x8A0;
        pub const CURRENT_AREA_LEVEL: i64 = 0x0C4;
        pub const CURRENT_AREA_HASH: i64 = 0x11C;
    }

    pub mod entity_list {
        pub const VISUAL_ID_THRESHOLD: u32 = 0x4000_0000;
    }

    pub mod std_map_node {
        pub const LEFT: i64 = 0x00;
        pub const PARENT: i64 = 0x08;
        pub const RIGHT: i64 = 0x10;
        pub const IS_NIL: i64 = 0x19;
        pub const KEY_ID: i64 = 0x20;
        pub const VALUE_ENTITY_PTR: i64 = 0x28;
        pub const NODE_READ_SIZE: usize = 0x30;
    }

    pub mod entity {
        pub const ENTITY_DETAILS_PTR: i64 = 0x08;
        pub const COMPONENT_LIST: i64 = 0x10;
        pub const ID: i64 = 0x80;
        pub const IS_VALID: i64 = 0x84;
    }

    pub mod entity_details {
        pub const NAME: i64 = 0x08;
        pub const COMPONENT_LOOKUP_PTR: i64 = 0x28;
    }

    pub mod component_lookup {
        pub const NAME_AND_INDEX_BUCKET: i64 = 0x28;
        pub const ENTRY_STRIDE: i64 = 0x10;
    }

    pub mod life {
        pub const HEALTH: i64 = 0x1B0;
        pub const MANA: i64 = 0x208;
        pub const ENERGY_SHIELD: i64 = 0x248;
    }

    pub mod vital {
        pub const MAX: i64 = 0x2C;
        pub const CURRENT: i64 = 0x30;
    }

    pub mod render {
        pub const CURRENT_WORLD_POSITION: i64 = 0x138;
    }

    pub mod camera {
        pub const WORLD_TO_SCREEN_MATRIX: i64 = 0x1A0;
        pub const ZOOM: i64 = 0x528;
    }

    pub mod object_magic_properties {
        pub const RARITY: i64 = 0x144;
    }

    pub mod positioned {
        pub const REACTION: i64 = 0x1E0;
        pub const SCALE: i64 = 0x74;
    }

    pub mod chest {
        pub const OPEN_STATE: i64 = 0x168;
    }

    pub mod map_ui_element {
        pub const SHIFT: i64 = 0x368;
        pub const DEFAULT_SHIFT: i64 = 0x370;
        pub const ZOOM: i64 = 0x3A8;
    }

    pub mod ui_element {
        pub const CHILDREN: i64 = 0x10;
        pub const FLAGS: i64 = 0x180;
        pub const FLAG_VISIBLE_BIT: u32 = 0x0B;
    }
}
