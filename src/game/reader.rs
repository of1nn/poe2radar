//! Live PoE2 game-state reader — ported from Poe2Live.cs with batch memory reads.

use std::collections::{HashMap, HashSet, VecDeque};

use glam::{Vec2, Vec3};

use crate::game::entity::{EntityCategory, EntityDot, MapUi, MetadataId, Rarity};
use crate::game::offsets::poe2;
use crate::game::structs::{StdVector, Vector3, VitalStruct};
use crate::memory::ProcessHandle;

#[inline]
fn addr(base: u64, offset: i64) -> u64 {
    base.wrapping_add(offset as u64)
}

/// Address of the global GameState pointer slot (resolved via AOB at startup).
pub type GameStateSlot = u64;

const NODE_BUF_SIZE: usize = poe2::std_map_node::NODE_READ_SIZE;

pub struct Poe2Reader {
    game_state_slot: u64,
    health_off: i64,

    // Per-area entity caches (memory thread only — not shared with render).
    ent_cache_key: u64,
    render_addr: HashMap<u64, u64>,
    life_addr: HashMap<u64, u64>,
    pos_addr: HashMap<u64, u64>,
    omp_addr: HashMap<u64, u64>,
    chest_addr: HashMap<u64, u64>,
    category: HashMap<u64, EntityCategory>,
    meta_strings: HashMap<u64, MetadataId>,
    meta_table: Vec<String>,
    meta_index: HashMap<String, MetadataId>,
    id_at: HashMap<u64, u32>,

    node_buf: [u8; NODE_BUF_SIZE],
    ent_queue: VecDeque<u64>,
    ent_visited: HashSet<u64>,
    cam_bytes: [u8; 64],
    cam_matrix: [f32; 16],

    map_cache_key: u64,
    map_elements: Vec<u64>,
}

impl Poe2Reader {
    pub fn new(game_state_slot: u64) -> Self {
        Self {
            game_state_slot,
            health_off: poe2::life::HEALTH,
            ent_cache_key: 0,
            render_addr: HashMap::new(),
            life_addr: HashMap::new(),
            pos_addr: HashMap::new(),
            omp_addr: HashMap::new(),
            chest_addr: HashMap::new(),
            category: HashMap::new(),
            meta_strings: HashMap::new(),
            meta_table: Vec::new(),
            meta_index: HashMap::new(),
            id_at: HashMap::new(),
            node_buf: [0; NODE_BUF_SIZE],
            ent_queue: VecDeque::new(),
            ent_visited: HashSet::new(),
            cam_bytes: [0; 64],
            cam_matrix: [0.0; 16],
            map_cache_key: 0,
            map_elements: Vec::new(),
        }
    }

    pub fn metadata_table(&self) -> &[String] {
        &self.meta_table
    }

    /// Resolve in-game chain. Returns `(in_game_state, area_instance, local_player)`.
    pub fn try_resolve(&self, proc: &mut ProcessHandle) -> Option<(u64, u64, u64)> {
        let game_state = self.ptr(proc, self.game_state_slot).ok()?;
        if game_state == 0 {
            return None;
        }

        let mut candidates = Vec::with_capacity(13);
        if let Ok(vec_first) = proc.read_ptr(addr(game_state, poe2::game_state::CURRENT_STATE_PTR)) {
            if vec_first != 0 {
                if let Ok(igs) = proc.read_ptr(vec_first) {
                    if igs != 0 {
                        candidates.push(igs);
                    }
                }
            }
        }
        for i in 0..poe2::game_state::STATE_SLOT_COUNT {
            let off = poe2::game_state::STATES + i as i64 * poe2::game_state::STATE_SLOT_STRIDE;
            if let Ok(igs) = proc.read_ptr(addr(game_state, off)) {
                if igs != 0 {
                    candidates.push(igs);
                }
            }
        }

        for igs in candidates {
            let ai = self.ptr(proc, addr(igs, poe2::in_game_state::AREA_INSTANCE_DATA)).ok()?;
            if ai == 0 {
                continue;
            }
            let lp = self.ptr(proc, addr(ai, poe2::area_instance::LOCAL_PLAYER)).ok()?;
            if lp == 0 {
                continue;
            }
            let meta = self.read_metadata(proc, lp).unwrap_or_default();
            if meta.starts_with("Metadata/") {
                return Some((igs, ai, lp));
            }
        }
        None
    }

    pub fn player_grid(&mut self, proc: &mut ProcessHandle, local_player: u64) -> Option<Vec2> {
        self.entity_world(proc, local_player)
            .map(|w| Vec2::new(w.x / poe2::WORLD_TO_GRID_RATIO, w.y / poe2::WORLD_TO_GRID_RATIO))
    }

    pub fn area_hash(&self, proc: &mut ProcessHandle, area: u64) -> u32 {
        proc.read_pod::<u32>(addr(area, poe2::area_instance::CURRENT_AREA_HASH))
            .unwrap_or(0)
    }

    pub fn area_level(&self, proc: &mut ProcessHandle, area: u64) -> i32 {
        proc.read_pod::<i32>(addr(area, poe2::area_instance::CURRENT_AREA_LEVEL))
            .unwrap_or(0)
    }

    pub fn camera_matrix(&mut self, proc: &mut ProcessHandle, in_game_state: u64) -> Option<[f32; 16]> {
        let cam = self.ptr(proc, addr(in_game_state, poe2::in_game_state::CAMERA)).ok()?;
        if cam == 0 {
            return None;
        }
        proc.read_bytes(addr(cam, poe2::camera::WORLD_TO_SCREEN_MATRIX), &mut self.cam_bytes)
            .ok()?;
        for i in 0..16 {
            let b = i * 4;
            self.cam_matrix[i] = f32::from_le_bytes([
                self.cam_bytes[b],
                self.cam_bytes[b + 1],
                self.cam_bytes[b + 2],
                self.cam_bytes[b + 3],
            ]);
        }
        Some(self.cam_matrix)
    }

    pub fn read_map(&mut self, proc: &mut ProcessHandle, in_game_state: u64, area: u64) -> MapUi {
        if area != self.map_cache_key || self.map_elements.is_empty() {
            self.map_cache_key = area;
            self.map_elements.clear();
            self.discover_map_elements(proc, in_game_state);
        }

        let mut visible_count = 0i32;
        let mut any = MapUi::default();
        let mut have_any = false;

        for &el in &self.map_elements.clone() {
            if let Some(ui) = self.try_read_map_element(proc, el) {
                if ui.visible {
                    visible_count += 1;
                }
                if !have_any {
                    any = ui;
                    have_any = true;
                }
            }
        }

        if !have_any {
            return MapUi::default();
        }
        if visible_count >= 2 {
            any.visible = true;
        }
        any
    }

    /// Walk awake-entity std::map and produce render-ready dots.
    pub fn entities(&mut self, proc: &mut ProcessHandle, area: u64) -> Vec<EntityDot> {
        if area != self.ent_cache_key {
            self.clear_entity_cache();
            self.ent_cache_key = area;
        }

        let mut dots = Vec::with_capacity(256);
        let head = self.ptr(proc, addr(area, poe2::area_instance::AWAKE_ENTITIES)).unwrap_or(0);
        let size: i32 = proc
            .read_pod(addr(area, poe2::area_instance::AWAKE_ENTITIES) + 8)
            .unwrap_or(0);
        if head == 0 || size <= 0 || size > 100_000 {
            return dots;
        }

        let root = self.ptr(proc, addr(head, poe2::std_map_node::PARENT)).unwrap_or(0);
        self.ent_queue.clear();
        self.ent_visited.clear();
        self.ent_queue.push_back(root);

        while let Some(node) = self.ent_queue.pop_front() {
            if node == 0 || node == head || !self.ent_visited.insert(node) {
                continue;
            }
            if self.ent_visited.len() > 200_000 {
                break;
            }

            if proc.read_bytes(node, &mut self.node_buf).is_err() {
                continue;
            }
            if self.node_buf[poe2::std_map_node::IS_NIL as usize] != 0 {
                continue;
            }

            let id = u32::from_le_bytes(self.node_buf[0x20..0x24].try_into().unwrap());
            let entity = u64::from_le_bytes(self.node_buf[0x28..0x30].try_into().unwrap());
            let left = u64::from_le_bytes(self.node_buf[0x00..0x08].try_into().unwrap());
            let right = u64::from_le_bytes(self.node_buf[0x10..0x18].try_into().unwrap());

            self.ent_queue.push_back(left);
            self.ent_queue.push_back(right);

            if entity == 0 || id >= poe2::entity_list::VISUAL_ID_THRESHOLD {
                continue;
            }

            if let Some(prev) = self.id_at.get(&entity) {
                if *prev != id {
                    self.evict_entity(entity);
                }
            }
            self.id_at.insert(entity, id);

            let Some(world) = self.entity_world(proc, entity) else {
                continue;
            };
            let grid = Vec2::new(
                world.x / poe2::WORLD_TO_GRID_RATIO,
                world.y / poe2::WORLD_TO_GRID_RATIO,
            );

            let cat = self.categorize(proc, entity);
            let (hp_cur, hp_max) = if matches!(cat, EntityCategory::Monster | EntityCategory::Player) {
                self.read_hp(proc, entity)
            } else {
                (0, 0)
            };
            let rarity = if matches!(cat, EntityCategory::Monster | EntityCategory::Chest) {
                self.read_rarity(proc, entity)
            } else {
                Rarity::NonMonster
            };
            let opened = if cat == EntityCategory::Chest {
                self.read_chest_opened(proc, entity)
            } else {
                false
            };

            dots.push(EntityDot {
                id,
                address: entity,
                grid,
                world: Vec3::new(world.x, world.y, world.z),
                category: cat,
                metadata_id: self.meta_strings.get(&entity).copied().unwrap_or(MetadataId(0)),
                hp_cur,
                hp_max,
                poi: false,
                reaction: self.read_reaction(proc, entity),
                rarity,
                opened,
            });
        }

        dots
    }

    fn clear_entity_cache(&mut self) {
        self.render_addr.clear();
        self.life_addr.clear();
        self.pos_addr.clear();
        self.omp_addr.clear();
        self.chest_addr.clear();
        self.category.clear();
        self.meta_strings.clear();
        self.id_at.clear();
    }

    fn evict_entity(&mut self, entity: u64) {
        self.render_addr.remove(&entity);
        self.life_addr.remove(&entity);
        self.pos_addr.remove(&entity);
        self.omp_addr.remove(&entity);
        self.chest_addr.remove(&entity);
        self.category.remove(&entity);
        self.meta_strings.remove(&entity);
    }

    fn ptr(&self, proc: &mut ProcessHandle, address: u64) -> Result<u64, crate::memory::MemoryError> {
        Ok(crate::memory::valid_user_ptr(proc.read_u64(address)?))
    }

    fn resolve_render(&mut self, proc: &mut ProcessHandle, entity: u64) -> u64 {
        if let Some(&v) = self.render_addr.get(&entity) {
            return v;
        }
        let v = self.resolve_component(proc, entity, "Render").unwrap_or(0);
        self.render_addr.insert(entity, v);
        v
    }

    fn resolve_life(&mut self, proc: &mut ProcessHandle, entity: u64) -> u64 {
        if let Some(&v) = self.life_addr.get(&entity) {
            return v;
        }
        let v = self.resolve_component(proc, entity, "Life").unwrap_or(0);
        self.life_addr.insert(entity, v);
        v
    }

    fn resolve_omp(&mut self, proc: &mut ProcessHandle, entity: u64) -> u64 {
        if let Some(&v) = self.omp_addr.get(&entity) {
            return v;
        }
        let v = self
            .resolve_component(proc, entity, "ObjectMagicProperties")
            .unwrap_or(0);
        self.omp_addr.insert(entity, v);
        v
    }

    fn resolve_positioned(&mut self, proc: &mut ProcessHandle, entity: u64) -> u64 {
        if let Some(&v) = self.pos_addr.get(&entity) {
            return v;
        }
        let v = self.resolve_component(proc, entity, "Positioned").unwrap_or(0);
        self.pos_addr.insert(entity, v);
        v
    }

    fn resolve_chest(&mut self, proc: &mut ProcessHandle, entity: u64) -> u64 {
        if let Some(&v) = self.chest_addr.get(&entity) {
            return v;
        }
        let v = self.resolve_component(proc, entity, "Chest").unwrap_or(0);
        self.chest_addr.insert(entity, v);
        v
    }

    fn entity_world(&mut self, proc: &mut ProcessHandle, entity: u64) -> Option<Vector3> {
        let render = self.resolve_render(proc, entity);
        if render == 0 {
            return None;
        }
        proc.read_pod::<Vector3>(addr(render, poe2::render::CURRENT_WORLD_POSITION))
            .ok()
    }

    fn read_hp(&mut self, proc: &mut ProcessHandle, entity: u64) -> (i32, i32) {
        let life = self.resolve_life(proc, entity);
        if life == 0 {
            return (0, 0);
        }
        if let Ok(v) = proc.read_pod::<VitalStruct>(addr(life, self.health_off)) {
            if v.looks_valid() {
                return (v.current, v.max);
            }
        }
        (0, 0)
    }

    fn read_rarity(&mut self, proc: &mut ProcessHandle, entity: u64) -> Rarity {
        let omp = self.resolve_omp(proc, entity);
        if omp == 0 {
            return Rarity::Normal;
        }
        let r: i32 = proc
            .read_pod(addr(omp, poe2::object_magic_properties::RARITY))
            .unwrap_or(0);
        Rarity::from_i32(r)
    }

    fn read_reaction(&mut self, proc: &mut ProcessHandle, entity: u64) -> u8 {
        let pos = self.resolve_positioned(proc, entity);
        if pos == 0 {
            return 0;
        }
        proc.read_pod(addr(pos, poe2::positioned::REACTION))
            .unwrap_or(0)
    }

    fn read_chest_opened(&mut self, proc: &mut ProcessHandle, entity: u64) -> bool {
        let c = self.resolve_chest(proc, entity);
        if c == 0 {
            return false;
        }
        proc.read_pod::<u8>(addr(c, poe2::chest::OPEN_STATE))
            .map(|b| b == 0)
            .unwrap_or(false)
    }

    fn categorize(&mut self, proc: &mut ProcessHandle, entity: u64) -> EntityCategory {
        if let Some(&c) = self.category.get(&entity) {
            return c;
        }
        let meta = self.read_metadata(proc, entity).unwrap_or_default();
        let id = self.intern_metadata(&meta);
        self.meta_strings.insert(entity, id);

        let cat = classify_metadata(&meta);
        self.category.insert(entity, cat);
        cat
    }

    fn intern_metadata(&mut self, meta: &str) -> MetadataId {
        if let Some(&id) = self.meta_index.get(meta) {
            return id;
        }
        let id = MetadataId(self.meta_table.len() as u32);
        self.meta_table.push(meta.to_string());
        self.meta_index.insert(meta.to_string(), id);
        id
    }

    fn read_metadata(&self, proc: &mut ProcessHandle, entity: u64) -> Result<String, crate::memory::MemoryError> {
        let details = self.ptr(proc, addr(entity, poe2::entity::ENTITY_DETAILS_PTR))?;
        if details == 0 {
            return Ok(String::new());
        }
        self.read_std_wstring(proc, addr(details, poe2::entity_details::NAME))
    }

    fn read_std_wstring(&self, proc: &mut ProcessHandle, addr: u64) -> Result<String, crate::memory::MemoryError> {
        let len: i32 = proc.read_pod(addr + 0x10)?;
        if len <= 0 || len > 1024 {
            return Ok(String::new());
        }
        if len < 8 {
            return proc.read_utf16(addr, len as usize);
        }
        let ptr = self.ptr(proc, addr)?;
        proc.read_utf16(ptr, len as usize)
    }

    fn resolve_component(
        &self,
        proc: &mut ProcessHandle,
        entity: u64,
        name: &str,
    ) -> Result<u64, crate::memory::MemoryError> {
        let details = self.ptr(proc, addr(entity, poe2::entity::ENTITY_DETAILS_PTR))?;
        if details == 0 {
            return Ok(0);
        }
        let lookup = self.ptr(proc, addr(details, poe2::entity_details::COMPONENT_LOOKUP_PTR))?;
        if lookup == 0 {
            return Ok(0);
        }

        let comp_list: StdVector = proc.read_pod(addr(entity, poe2::entity::COMPONENT_LIST))?;
        let comp_count = comp_list.count(8);
        if comp_count <= 0 || comp_count > 256 {
            return Ok(0);
        }

        let b_first = self.ptr(proc, addr(lookup, poe2::component_lookup::NAME_AND_INDEX_BUCKET))?;
        let b_last: u64 = proc.read_pod(addr(lookup, poe2::component_lookup::NAME_AND_INDEX_BUCKET) + 8)?;
        let entries = ((b_last.wrapping_sub(b_first)) / poe2::component_lookup::ENTRY_STRIDE as u64) as i64;
        if b_first == 0 || entries <= 0 || entries > 256 {
            return Ok(0);
        }

        for i in 0..entries {
            let e = b_first + i as u64 * poe2::component_lookup::ENTRY_STRIDE as u64;
            let name_ptr = self.ptr(proc, e)?;
            let index: i32 = proc.read_pod(e + 8)?;
            if index < 0 || index as i64 >= comp_count {
                continue;
            }
            if proc.read_utf8(name_ptr, 32)? == name {
                return self.ptr(proc, comp_list.first + index as u64 * 8);
            }
        }
        Ok(0)
    }

    fn discover_map_elements(&mut self, proc: &mut ProcessHandle, in_game_state: u64) {
        let ui_root = self.ptr(proc, addr(in_game_state, poe2::in_game_state::UI_ROOT)).unwrap_or(0);
        if ui_root == 0 {
            return;
        }

        let mut queue = VecDeque::new();
        let mut visited = HashSet::new();
        queue.push_back(ui_root);

        let body_len = (poe2::map_ui_element::ZOOM + 8) as usize;
        let mut body = vec![0u8; body_len];

        while let Some(el) = queue.pop_front() {
            if el == 0 || !visited.insert(el) || visited.len() > 30_000 {
                continue;
            }

            let first = self.ptr(proc, addr(el, poe2::ui_element::CHILDREN)).unwrap_or(0);
            let last: u64 = proc.read_pod(addr(el, poe2::ui_element::CHILDREN) + 8).unwrap_or(0);
            if first != 0 && last > first {
                let n = ((last - first) / 8).min(8192);
                for k in 0..n {
                    if let Ok(child) = self.ptr(proc, first + k * 8) {
                        queue.push_back(child);
                    }
                }
            }

            if proc.read_bytes(el, &mut body).is_err() {
                continue;
            }
            let dsx = f32::from_le_bytes(body[poe2::map_ui_element::DEFAULT_SHIFT as usize..][..4].try_into().unwrap());
            let dsy = f32::from_le_bytes(body[poe2::map_ui_element::DEFAULT_SHIFT as usize + 4..][..4].try_into().unwrap());
            if dsx != 0.0 || dsy != -20.0 {
                continue;
            }
            let zoom = f32::from_le_bytes(body[poe2::map_ui_element::ZOOM as usize..][..4].try_into().unwrap());
            if zoom <= 0.05 || zoom >= 8.0 {
                continue;
            }
            self.map_elements.push(el);
        }
    }

    fn try_read_map_element(&self, proc: &mut ProcessHandle, el: u64) -> Option<MapUi> {
        let dsy: f32 = proc.read_pod(addr(el, poe2::map_ui_element::DEFAULT_SHIFT) + 4).ok()?;
        if dsy != -20.0 {
            return None;
        }
        let shift_x: f32 = proc.read_pod(addr(el, poe2::map_ui_element::SHIFT)).ok()?;
        let shift_y: f32 = proc.read_pod(addr(el, poe2::map_ui_element::SHIFT) + 4).ok()?;
        let zoom: f32 = proc.read_pod(addr(el, poe2::map_ui_element::ZOOM)).ok()?;
        let flags: u32 = proc.read_pod(addr(el, poe2::ui_element::FLAGS)).ok()?;
        let visible = (flags & (1 << poe2::ui_element::FLAG_VISIBLE_BIT)) != 0;
        Some(MapUi {
            visible,
            shift_x,
            shift_y,
            zoom,
        })
    }
}

fn classify_metadata(meta: &str) -> EntityCategory {
    if meta.contains("/Monsters/") && !is_non_combat(meta) {
        EntityCategory::Monster
    } else if meta.contains("/Characters/") {
        EntityCategory::Player
    } else if meta.contains("/NPC/") {
        EntityCategory::Npc
    } else if meta.contains("/Chests") && !is_breakable_prop(meta) {
        EntityCategory::Chest
    } else if meta.contains("Transition") {
        EntityCategory::Transition
    } else if meta.contains("/Terrain/") {
        EntityCategory::Object
    } else {
        EntityCategory::Other
    }
}

fn is_non_combat(meta: &str) -> bool {
    meta.contains("MonsterMods")
        || meta.contains("Summoned")
        || meta.contains("/Daemon/")
        || meta.contains("Invisible")
}

fn is_breakable_prop(meta: &str) -> bool {
    ["Urn", "Vase", "Pot", "Jar", "Sack", "Barrel", "Crate", "Debris", "Rubble", "Basket", "Coffin"]
        .iter()
        .any(|p| meta.contains(p))
}
