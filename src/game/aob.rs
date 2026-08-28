//! AOB pattern scanner — resolves GameState global pointer slot at startup.
//! Ported from AobPatterns.cs + AobScanner.cs (simplified for MVP).

use crate::game::reader::{GameStateSlot, Poe2Reader};
use crate::memory::ProcessHandle;

pub struct AobPattern {
    pub bytes: &'static [Option<u8>],
    pub disp_offset: usize,
    pub instr_len: usize,
}

/// PoE2 "Game States" pattern (GameHelper2):
/// `48 39 2D ?? ?? ?? ?? 0F 85 16 01 00 00`
pub const GAME_STATE_REFS: &[AobPattern] = &[AobPattern {
    bytes: &[
        Some(0x48),
        Some(0x39),
        Some(0x2D),
        None,
        None,
        None,
        None,
        Some(0x0F),
        Some(0x85),
        Some(0x16),
        Some(0x01),
        Some(0x00),
        Some(0x00),
    ],
    disp_offset: 3,
    instr_len: 7,
}];

pub fn resolve_game_state_slot(
    proc: &mut ProcessHandle,
    module_base: u64,
    module_size: u32,
) -> Option<GameStateSlot> {
    for pattern in GAME_STATE_REFS {
        for match_addr in scan_module(proc, module_base, module_size, pattern) {
            if let Some(slot) = resolve_rip_relative(proc, match_addr, pattern) {
                let reader = Poe2Reader::new(slot);
                if reader.try_resolve(proc).is_some() {
                    log::info!("GameState slot resolved: 0x{slot:X}");
                    return Some(slot);
                }
            }
        }
    }
    None
}

fn resolve_rip_relative(
    proc: &mut ProcessHandle,
    match_addr: u64,
    pattern: &AobPattern,
) -> Option<u64> {
    let disp_addr = match_addr + pattern.disp_offset as u64;
    let disp: i32 = proc.read_pod(disp_addr).ok()?;
    let slot = match_addr
        .wrapping_add(pattern.instr_len as u64)
        .wrapping_add(disp as u64);
    Some(slot)
}

fn scan_module(
    proc: &mut ProcessHandle,
    base: u64,
    size: u32,
    pattern: &AobPattern,
) -> Vec<u64> {
    let mut matches = Vec::new();
    let chunk_size = 256 * 1024;
    let mut buf = vec![0u8; chunk_size];
    let end = base + size as u64;

    let mut addr = base;
    while addr < end {
        let to_read = chunk_size.min((end - addr) as usize);
        if proc.read_bytes(addr, &mut buf[..to_read]).is_err() {
            addr += chunk_size as u64;
            continue;
        }
        for i in 0..to_read.saturating_sub(pattern.bytes.len()) {
            if pattern_matches(&buf[i..], pattern.bytes) {
                matches.push(addr + i as u64);
            }
        }
        addr += chunk_size as u64;
    }
    matches
}

fn pattern_matches(data: &[u8], pattern: &[Option<u8>]) -> bool {
    if data.len() < pattern.len() {
        return false;
    }
    pattern
        .iter()
        .enumerate()
        .all(|(i, &b)| b.map(|v| v == data[i]).unwrap_or(true))
}
