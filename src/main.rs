//! POE2Radar — high-performance Rust rewrite.
//!
//! Two-thread decoupled architecture:
//! - Memory worker (~25 Hz): batch reads, entity traversal, writes `RadarState`
//! - Render worker (~144 Hz): reads state, draws transparent overlay

use std::path::PathBuf;

#[cfg(windows)]
use std::sync::Arc;
#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
use parking_lot::RwLock;
#[cfg(windows)]
use poe2radar::config::RadarSettings;
#[cfg(windows)]
use poe2radar::game::{resolve_game_state_slot, Poe2Reader};
#[cfg(windows)]
use poe2radar::memory::ProcessHandle;
#[cfg(windows)]
use poe2radar::state::{new_shared_state, RadarState, SharedRadarState};

#[cfg(windows)]
use poe2radar::overlay::{run_overlay_loop, OverlayControl};

#[cfg(windows)]
const MEMORY_HZ: u32 = 25;

#[cfg(windows)]
const RENDER_HZ: u32 = 144;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    log::info!("POE2Radar Rust MVP — two-thread architecture");

    #[cfg(not(windows))]
    {
        log::error!("This binary requires Windows (Path of Exile 2 + D3D11 overlay).");
        log::info!("Project structure validates on Linux via `cargo check`. Build on Windows with:");
        log::info!("  rustup target add x86_64-pc-windows-msvc");
        log::info!("  cargo build --release --target x86_64-pc-windows-msvc");
        std::process::exit(1);
    }

    #[cfg(windows)]
    run();
}

#[cfg(windows)]
fn run() {
    let settings_path = config_path("radar_settings.json");
    let settings = RadarSettings::load(&settings_path);

    let mut proc = match ProcessHandle::attach_to_poe() {
        Ok(p) => p,
        Err(e) => {
            log::error!("{e}");
            log::error!("Start Path of Exile 2 and re-run (admin may be required).");
            std::process::exit(1);
        }
    };

    let info = proc.info().clone();
    log::info!(
        "Attached pid={} module={} base=0x{:X} size=0x{:X}",
        info.pid,
        info.name,
        info.base_address,
        info.module_size
    );

    let game_state_slot = match resolve_game_state_slot(&mut proc, info.base_address, info.module_size)
    {
        Some(slot) => slot,
        None => {
            log::error!("GameState AOB scan failed — load into a zone (not login screen).");
            std::process::exit(1);
        }
    };

    let shared: SharedRadarState = new_shared_state();
    let control = Arc::new(RwLock::new(OverlayControl {
        overlay_visible: true,
        scale_mul: settings.scale_mul,
        offset_x: settings.offset_x,
        offset_y: settings.offset_y,
        ..Default::default()
    }));

    // Thread 1 — Memory worker
    let mem_pid = info.pid;
    let mem_state = Arc::clone(&shared);
    let mem_control = Arc::clone(&control);
    let mem_settings_path = settings_path.clone();
    let memory_handle = thread::Builder::new()
        .name("memory-worker".into())
        .spawn(move || memory_worker(game_state_slot, mem_pid, mem_state, mem_control, mem_settings_path))
        .expect("spawn memory worker");

    // Thread 2 — Render worker (hudhook D3D11 loop @ ~144 Hz target)
    let _render_hz = RENDER_HZ;
    let render_state = Arc::clone(&shared);
    let render_control = Arc::clone(&control);
    let render_handle = thread::Builder::new()
        .name("render-worker".into())
        .spawn(move || run_overlay_loop(render_state, render_control))
        .expect("spawn render worker");

    // Wait for either thread to finish
    let _ = memory_handle.join();
    let _ = render_handle.join();
}

#[cfg(windows)]
fn memory_worker(
    game_state_slot: u64,
    pid: u32,
    shared: SharedRadarState,
    control: Arc<RwLock<OverlayControl>>,
    settings_path: PathBuf,
) {
    let interval = Duration::from_secs_f64(1.0 / MEMORY_HZ as f64);
    let mut proc = match ProcessHandle::attach_pid(pid, None) {
        Ok(p) => p,
        Err(e) => {
            log::error!("Memory worker failed to attach pid={pid}: {e}");
            return;
        }
    };

    let mut reader = Poe2Reader::new(game_state_slot);
    let mut tick = Instant::now();

    loop {
        let ctrl = control.read();
        if ctrl.shutdown {
            break;
        }

        if let Some((igs, area, player)) = reader.try_resolve(&mut proc) {
            let player_grid = reader.player_grid(&mut proc, player).unwrap_or_default();
            let entities = reader.entities(&mut proc, area);
            let map = reader.read_map(&mut proc, igs, area);
            let camera = reader.camera_matrix(&mut proc, igs);
            let metadata: Arc<[String]> = Arc::from(reader.metadata_table().to_vec());

            let mut settings = RadarSettings::load(&settings_path);
            settings.scale_mul = ctrl.scale_mul;
            settings.offset_x = ctrl.offset_x;
            settings.offset_y = ctrl.offset_y;

            let state = RadarState {
                in_game: true,
                area_hash: reader.area_hash(&mut proc, area),
                area_level: reader.area_level(&mut proc, area),
                map,
                player_grid: player_grid.into(),
                entities: Arc::from(entities),
                screen_dots: Arc::new([]),
                metadata,
                camera_matrix: camera,
                settings,
                overlay_visible: ctrl.overlay_visible,
                window_width: 1920.0,
                window_height: 1080.0,
            };

            *shared.write() = state;
        } else {
            let mut guard = shared.write();
            guard.in_game = false;
        }

        drop(ctrl);

        let elapsed = tick.elapsed();
        if elapsed < interval {
            thread::sleep(interval - elapsed);
        }
        tick = Instant::now();

        let (reads, bytes, fails) = proc.stats();
        if reads % (MEMORY_HZ as u64 * 10) == 0 && reads > 0 {
            log::debug!("mem stats: reads={reads} bytes={bytes} fails={fails}");
        }
    }
}

#[cfg(windows)]
fn config_path(name: &str) -> PathBuf {
    let mut path = PathBuf::from("config");
    path.push(name);
    path
}
