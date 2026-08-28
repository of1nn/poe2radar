//! ImGui overlay renderer — reads `RadarState` with minimal locking.

use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::Vec2;
use hudhook::hooks::dx11::{ImGuiDx11Hooks, ImGuiRenderLoop};
use hudhook::imgui::{self, Condition, DrawListMut, ImColor32, WindowFlags};
use hudhook::{HudhookBuilder};
use parking_lot::RwLock;

use crate::game::entity::{EntityCategory, Rarity, ScreenDot};
use crate::math::projection::{grid_to_map_point, ProjectionConfig};
use crate::state::{RadarState, SharedRadarState};

const TARGET_HZ: u32 = 144;

/// Control channel from overlay → main (hotkey-adjusted settings).
#[derive(Debug, Default)]
pub struct OverlayControl {
    pub overlay_visible: bool,
    pub scale_mul: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub shutdown: bool,
}

struct RadarOverlay {
    state: SharedRadarState,
    control: Arc<RwLock<OverlayControl>>,
    last_key: Instant,
}

impl RadarOverlay {
    fn new(state: SharedRadarState, control: Arc<RwLock<OverlayControl>>) -> Self {
        Self {
            state,
            control,
            last_key: Instant::now(),
        }
    }

    fn handle_hotkeys(&mut self) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

        let now = Instant::now();
        if now.duration_since(self.last_key) < Duration::from_millis(40) {
            return;
        }

        unsafe fn down(vk: i32) -> bool {
            unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
        }

        let mut ctrl = self.control.write();
        let mut changed = false;

        // PageUp / PageDown — scale
        if unsafe { down(0x21) } {
            ctrl.scale_mul *= 1.03;
            changed = true;
        } else if unsafe { down(0x22) } {
            ctrl.scale_mul /= 1.03;
            changed = true;
        }
        // Arrow keys — offset
        else if unsafe { down(0x25) } {
            ctrl.offset_x -= 4.0;
            changed = true;
        } else if unsafe { down(0x27) } {
            ctrl.offset_x += 4.0;
            changed = true;
        } else if unsafe { down(0x26) } {
            ctrl.offset_y -= 4.0;
            changed = true;
        } else if unsafe { down(0x28) } {
            ctrl.offset_y += 4.0;
            changed = true;
        }
        // Home — reset calibration
        else if unsafe { down(0x24) } {
            ctrl.scale_mul = 1.0;
            ctrl.offset_x = 0.0;
            ctrl.offset_y = 0.0;
            changed = true;
        }
        // F10 — toggle overlay
        else if unsafe { down(0x79) } {
            ctrl.overlay_visible = !ctrl.overlay_visible;
            changed = true;
        }

        if changed {
            self.last_key = now;
            log::info!(
                "calib: scale={:.3} off=({:.0},{:.0}) visible={}",
                ctrl.scale_mul,
                ctrl.offset_x,
                ctrl.offset_y,
                ctrl.overlay_visible
            );
        }
    }

    fn build_screen_dots(state: &RadarState) -> Vec<ScreenDot> {
        let mut dots = Vec::with_capacity(state.entities.len() + 1);
        let map_center = Vec2::new(state.window_width * 0.5, state.window_height * 0.5);
        let map_scale = if state.map.zoom > 0.05 { state.map.zoom } else { 0.5 };

        let config = ProjectionConfig {
            map_scale,
            scale_mul: state.settings.scale_mul,
            offset_x: state.settings.offset_x,
            offset_y: state.settings.offset_y,
            map_center,
        };

        for entity in state.entities.iter() {
            if !entity.is_alive() {
                continue;
            }
            let screen = if state.map.visible {
                grid_to_map_point(entity.grid, state.player_grid, &config, entity.world.z)
            } else if let Some(m) = state.camera_matrix {
                crate::math::projection::world_to_screen(
                    entity.world,
                    &m,
                    state.window_width,
                    state.window_height,
                )
                .unwrap_or(entity.grid)
            } else {
                continue;
            };

            dots.push(ScreenDot {
                screen,
                color: dot_color(entity.category, entity.rarity),
                radius: dot_radius(entity.category, &state.settings),
                category: entity.category,
                rarity: entity.rarity,
            });
        }

        // Player blip
        let player_screen = grid_to_map_point(
            state.player_grid,
            state.player_grid,
            &config,
            0.0,
        );
        dots.push(ScreenDot {
            screen: player_screen,
            color: [0.30, 0.95, 1.00, 1.00],
            radius: state.settings.dot_size_player,
            category: EntityCategory::Player,
            rarity: Rarity::NonMonster,
        });

        dots
    }
}

impl ImGuiRenderLoop for RadarOverlay {
    fn render(&mut self, ui: &imgui::Ui) {
        self.handle_hotkeys();

        let ctrl = self.control.read();
        if ctrl.shutdown {
            std::process::exit(0);
        }

        let snapshot = {
            let mut guard = self.state.write();
            guard.settings.scale_mul = ctrl.scale_mul;
            guard.settings.offset_x = ctrl.offset_x;
            guard.settings.offset_y = ctrl.offset_y;
            guard.overlay_visible = ctrl.overlay_visible;
            guard.screen_dots = Arc::from(Self::build_screen_dots(&guard));
            guard.clone()
        };

        drop(ctrl);

        if !snapshot.in_game || !snapshot.overlay_visible {
            return;
        }

        let display = ui.io().display_size;
        let draw = ui.get_background_draw_list();

        draw_status_panel(ui, &snapshot);
        draw_dots(draw, &snapshot);

        let _ = display;
    }
}

fn draw_status_panel(ui: &imgui::Ui, state: &RadarState) {
    ui.window("POE2Radar")
        .flags(WindowFlags::NO_TITLE_BAR | WindowFlags::ALWAYS_AUTO_RESIZE | WindowFlags::NO_INPUTS)
        .position([10.0, 10.0], Condition::Always)
        .build(|| {
            ui.text(format!(
                "entities={}  area={}  lvl={}  map={}",
                state.entities.len(),
                state.area_hash,
                state.area_level,
                if state.map.visible { "open" } else { "closed" }
            ));
            ui.text("Hotkeys: PgUp/Dn scale, arrows offset, Home reset, F10 toggle");
        });
}

fn draw_dots(draw: &DrawListMut, state: &RadarState) {
    for dot in state.screen_dots.iter() {
        let col = ImColor32::from_rgba(
            (dot.color[0] * 255.0) as u8,
            (dot.color[1] * 255.0) as u8,
            (dot.color[2] * 255.0) as u8,
            (dot.color[3] * 255.0) as u8,
        );
        draw.add_circle(
            [dot.screen.x, dot.screen.y],
            dot.radius,
            col,
        )
        .filled(true)
        .build();
    }
}

fn dot_color(category: EntityCategory, rarity: Rarity) -> [f32; 4] {
    match category {
        EntityCategory::Player => [0.30, 0.95, 1.00, 1.00],
        EntityCategory::Monster => match rarity {
            Rarity::Magic => [0.45, 0.65, 1.00, 0.97],
            Rarity::Rare => [1.00, 0.85, 0.15, 1.00],
            Rarity::Unique => [1.00, 0.45, 0.00, 1.00],
            _ => [1.00, 0.20, 0.20, 0.95],
        },
        EntityCategory::Npc => [1.00, 0.85, 0.20, 0.95],
        EntityCategory::Chest => [0.95, 0.55, 0.10, 0.95],
        EntityCategory::Transition => [0.40, 1.00, 0.60, 0.95],
        EntityCategory::Object => [0.55, 0.75, 1.00, 0.70],
        EntityCategory::Other => [0.70, 0.70, 0.70, 0.60],
    }
}

fn dot_radius(category: EntityCategory, settings: &crate::config::RadarSettings) -> f32 {
    match category {
        EntityCategory::Player => settings.dot_size_player,
        EntityCategory::Monster => settings.dot_size_monster,
        EntityCategory::Chest | EntityCategory::Transition | EntityCategory::Object => {
            settings.dot_size_object
        }
        _ => settings.dot_size_object,
    }
}

/// Run the render thread (blocks until overlay exits). Intended for dedicated thread spawn.
pub fn run_overlay_loop(state: SharedRadarState, control: Arc<RwLock<OverlayControl>>) {
    let hook = HudhookBuilder::default()
        .with::<ImGuiDx11Hooks<_>>(RadarOverlay::new(state, control))
        .build();

    if let Err(e) = hook.apply() {
        log::error!("Failed to apply hudhook: {e:?}");
    }
}
