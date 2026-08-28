//! Blittable structs mirroring PoE2 memory layout (from GameStructs.cs).

use std::mem::size_of;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct StdVector {
    pub first: u64,
    pub last: u64,
    pub end: u64,
}

impl StdVector {
    pub fn count(&self, elem_size: i64) -> i64 {
        if self.first == 0 || self.last < self.first || elem_size <= 0 {
            0
        } else {
            ((self.last - self.first) / elem_size as u64) as i64
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Vector3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// Health / Mana / ES pool layout (Max@0x2C, Current@0x30). ✓ validated in C# project.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct VitalStruct {
    _pad0: [u8; 0x10],
    pub reserved_flat: i32,
    pub reserved_fraction: i32,
    _pad1: [u8; 0x10],
    pub regen: f32,
    pub max: i32,
    pub current: i32,
}

impl VitalStruct {
    pub fn looks_valid(&self) -> bool {
        if self.max <= 0 || self.max > 10_000_000 {
            return false;
        }
        if self.current < -self.max || self.current > self.max + 1 {
            return false;
        }
        self.reserved_flat >= 0 && self.reserved_flat <= self.max
    }
}

const _: () = assert!(size_of::<VitalStruct>() == 0x34);
