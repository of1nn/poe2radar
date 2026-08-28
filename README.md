# POE2Radar (Rust)

High-performance Rust rewrite of [POE2Radar](https://github.com/NattKh/POE2Radar) — an external-memory radar overlay for **Path of Exile 2**.

This MVP replaces the C# original's per-frame allocation pressure and thousands of sequential `ReadProcessMemory` calls with a **two-thread, batch-read architecture** and zero-allocation render hot paths.

## Architecture

```
┌─────────────────────┐         Arc<RwLock<RadarState>>         ┌─────────────────────┐
│   Memory Worker     │  ───── write @ ~25 Hz ────────────────► │   Render Worker     │
│   (std::thread)     │  ◄──── read @ ~144 Hz (minimal lock) ─ │   (hudhook + ImGui) │
└─────────────────────┘                                       └─────────────────────┘
         │                                                              │
         ▼                                                              ▼
  ReadProcessMemory (batched)                              Transparent D3D11 overlay
  Entity std::map walk (48 B / node)                       Isometric map projection
  Component cache per area                                 Colored entity dots
```

### Modules

| Path | Role |
|------|------|
| `src/memory/process.rs` | Process attach, batched `ReadProcessMemory`, pointer chains |
| `src/game/offsets.rs` | PoE2 offset constants (from C# `Poe2Offsets.cs`) |
| `src/game/structs.rs` | Blittable memory layouts (`StdVector`, `VitalStruct`, …) |
| `src/game/reader.rs` | Live game reader — entity list, components, map UI |
| `src/game/aob.rs` | GameState AOB pattern scan at startup |
| `src/math/projection.rs` | Isometric grid→screen projection (38.7° camera) |
| `src/overlay/renderer.rs` | hudhook D3D11 + Dear ImGui overlay |
| `src/state.rs` | Shared `RadarState` snapshot |
| `src/main.rs` | Thread spawn + integration |

### Design choices vs C# original

| C# pain point | Rust approach |
|---------------|---------------|
| Thousands of sequential RPM calls | Batch reads (48-byte std::map nodes in one syscall) |
| GC pressure from `List<>`/`string` per frame | `Arc<[EntityDot]>` snapshots; `MetadataId` index in hot path |
| Single-threaded 144 Hz tick doing memory + render | Decoupled memory (25 Hz) / render (144 Hz) threads |
| WinForms + HTTP dashboard on hot path | **Excluded from v1** — overlay only |

## Build (Windows)

Requires **Windows 10/11**, **Path of Exile 2** running, and **Rust stable**.

```powershell
rustup target add x86_64-pc-windows-msvc
cargo build --release
```

Run from an **elevated** prompt if `OpenProcess` returns access denied:

```powershell
cargo run --release
```

Load into a **zone** (not login / character select) so the GameState AOB resolves.

### Cross-check on Linux (structure only)

```bash
cargo check
```

The binary exits on non-Windows targets; this validates the crate graph and non-platform modules.

## Hotkeys

| Key | Action |
|-----|--------|
| **PgUp / PgDn** | Scale map projection multiplier |
| **← ↑ ↓ →** | Offset overlay calibration |
| **Home** | Reset scale + offset |
| **F10** | Toggle overlay visibility |

Settings persist to `config/radar_settings.json`.

## Entity dots

| Color | Meaning |
|-------|---------|
| Cyan | Player |
| Red | Normal monster |
| Blue | Magic monster |
| Gold | Rare monster |
| Orange | Unique monster |
| Yellow | NPC |
| Amber | Chest |
| Green | Area transition |
| Light blue | Terrain object |

## Offset constants

All offsets live in `src/game/offsets.rs`, ported from the C# project's live-validated `Poe2` class.

**These drift every game patch.** Markers in the source:

- ✓ = confirmed live in the C# repo
- (GH2) = GameHelper2 source, may need re-validation

After a PoE2 patch, re-run [POE2Radar.Research](https://github.com/NattKh/POE2Radar) `--discover-aob` / `--hp` or update offsets manually.

Key chains:

```
GameState slot (AOB)
  → InGameState (+0x290 AreaInstance)
    → LocalPlayer (+0x5A0)
    → AwakeEntities std::map (+0x6C0)
      → Entity (+0x10 ComponentList)
        → Render (+CurrentWorldPosition @ +0x138)
        → Life (+Health @ +0x1B0)
        → ObjectMagicProperties (+Rarity @ +0x144)
```

## Excluded from v1

- Web dashboard / HTTP server (`ApiServer`, port 7777)
- WinForms settings UI
- AOB memory patching / auto-flasks / cheat manager
- A* pathfinding / terrain bitmap / landmark scanning
- Watched-entity filters / exploration tracker

These remain in the C# reference implementation for future ports.

## Limitations (MVP)

- **Windows-only** runtime (WinAPI + D3D11 hook)
- Offsets are **not auto-updated** on patch day
- Overlay attaches via hudhook to the D3D11 swap chain — may need adjustment for exclusive fullscreen
- Window size defaults to 1920×1080 until hooked display metrics are wired
- No anti-cheat evasion; use at your own risk

## License

MIT — see [LICENSE](LICENSE).

## Reference

Original C# project: https://github.com/NattKh/POE2Radar
