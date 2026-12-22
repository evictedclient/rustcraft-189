//! Entity metadata helpers for 1.8.9 data-watcher indices.
//!
//! 1.8.9 metadata uses fixed indices per entity class with class-specific
//! overrides (living entities use 6 for health, mobs add 12-16, and so on).
//! This module stores a normalized index -> value map that a protocol layer
//! can translate directly into `entity_metadata` packets.

use rc_game::ItemStack;
use std::collections::BTreeMap;

/// Shared entity flags stored in metadata index 0 (`EntityFlag` bits).
pub const FLAG_ON_FIRE: u8 = 0x01;
pub const FLAG_SNEAKING: u8 = 0x02;
pub const FLAG_SPRINTING: u8 = 0x04;
pub const FLAG_USING_ITEM: u8 = 0x08;
pub const FLAG_INVISIBLE: u8 = 0x10;

/// Standard metadata indices used by 1.8.9 base classes.
pub const INDEX_FLAGS: u8 = 0;
pub const INDEX_AIR: u8 = 1;
pub const INDEX_CUSTOM_NAME: u8 = 2;
pub const INDEX_NAME_VISIBLE: u8 = 3;
pub const INDEX_SILENT: u8 = 4;
pub const INDEX_NO_GRAVITY: u8 = 5;
pub const INDEX_HEALTH: u8 = 6;
pub const INDEX_POTION_AMBIENT: u8 = 7;
pub const INDEX_POTION_COLOR: u8 = 8;
pub const INDEX_SHOW_ARROWS: u8 = 9;

/// Mobs in 1.8.9 use index 12+ for their subtype data.
pub const INDEX_MOB_FLAGS: u8 = 12;
pub const INDEX_SKELETON_TYPE: u8 = 13;
pub const INDEX_ZOMBIE_BABY: u8 = 12;
pub const INDEX_ZOMBIE_VILLAGER: u8 = 13;
pub const INDEX_ZOMBIE_CONVERTING: u8 = 14;
pub const INDEX_CREEPER_STATE: u8 = 16;
pub const INDEX_CREEPER_POWERED: u8 = 17;
pub const INDEX_CREEPER_IGNITED: u8 = 18;
pub const INDEX_SLIME_SIZE: u8 = 16;
pub const INDEX_BAT_HANGING: u8 = 16;
pub const INDEX_ITEM_FRAME_ITEM: u8 = 8;
pub const INDEX_ITEM_FRAME_ROTATION: u8 = 9;

/// One metadata value. Mirrors the 1.8.9 data-watcher value types.
#[derive(Clone, Debug, PartialEq)]
pub enum MetadataValue {
    Byte(i8),
    Short(i16),
    Int(i32),
    Float(f32),
    String(String),
    Slot(Option<ItemStack>),
    /// Three fixed-point integers (protocol `Position`).
    Position([i32; 3]),
    /// Two floats (protocol `Rotation`).
    Rotation([f32; 2]),
}

impl MetadataValue {
    pub fn as_byte(&self) -> Option<i8> {
        match self {
            MetadataValue::Byte(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_short(&self) -> Option<i16> {
        match self {
            MetadataValue::Short(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i32> {
        match self {
            MetadataValue::Int(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_float(&self) -> Option<f32> {
        match self {
            MetadataValue::Float(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            MetadataValue::String(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_slot(&self) -> Option<&Option<ItemStack>> {
        match self {
            MetadataValue::Slot(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_position(&self) -> Option<[i32; 3]> {
        match self {
            MetadataValue::Position(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_rotation(&self) -> Option<[f32; 2]> {
        match self {
            MetadataValue::Rotation(v) => Some(*v),
            _ => None,
        }
    }
}

/// Ordered metadata map. Iteration order is ascending index, matching the
/// wire format.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EntityMetadata {
    entries: BTreeMap<u8, MetadataValue>,
}

impl EntityMetadata {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_pairs<I: IntoIterator<Item = (u8, MetadataValue)>>(pairs: I) -> Self {
        let mut meta = Self::new();
        for (index, value) in pairs {
            meta.set(index, value);
        }
        meta
    }

    pub fn set(&mut self, index: u8, value: MetadataValue) -> Option<MetadataValue> {
        self.entries.insert(index, value)
    }

    pub fn set_byte(&mut self, index: u8, value: i8) {
        self.set(index, MetadataValue::Byte(value));
    }

    pub fn set_short(&mut self, index: u8, value: i16) {
        self.set(index, MetadataValue::Short(value));
    }

    pub fn set_int(&mut self, index: u8, value: i32) {
        self.set(index, MetadataValue::Int(value));
    }

    pub fn set_float(&mut self, index: u8, value: f32) {
        self.set(index, MetadataValue::Float(value));
    }

    pub fn set_string(&mut self, index: u8, value: impl Into<String>) {
        self.set(index, MetadataValue::String(value.into()));
    }

    pub fn remove(&mut self, index: u8) -> Option<MetadataValue> {
        self.entries.remove(&index)
    }

    pub fn get(&self, index: u8) -> Option<&MetadataValue> {
        self.entries.get(&index)
    }

    pub fn get_byte(&self, index: u8) -> Option<i8> {
        self.get(index).and_then(MetadataValue::as_byte)
    }

    pub fn get_short(&self, index: u8) -> Option<i16> {
        self.get(index).and_then(MetadataValue::as_short)
    }

    pub fn get_int(&self, index: u8) -> Option<i32> {
        self.get(index).and_then(MetadataValue::as_int)
    }

    pub fn get_float(&self, index: u8) -> Option<f32> {
        self.get(index).and_then(MetadataValue::as_float)
    }

    pub fn get_str(&self, index: u8) -> Option<&str> {
        self.get(index).and_then(MetadataValue::as_str)
    }

    /// Apply the bitmask flags at index 0 without clobbering other bits.
    pub fn apply_flags(&mut self, bits: u8) {
        let current = self.get_byte(INDEX_FLAGS).unwrap_or(0) as u8;
        self.set_byte(INDEX_FLAGS, (current | bits) as i8);
    }

    pub fn clear_flags(&mut self, bits: u8) {
        let current = self.get_byte(INDEX_FLAGS).unwrap_or(0) as u8;
        self.set_byte(INDEX_FLAGS, (current & !bits) as i8);
    }

    pub fn has_flag(&self, bit: u8) -> bool {
        (self.get_byte(INDEX_FLAGS).unwrap_or(0) as u8 & bit) != 0
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (u8, &MetadataValue)> {
        self.entries.iter().map(|(k, v)| (*k, v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_roundtrip_and_type_check() {
        let mut meta = EntityMetadata::new();
        meta.set_byte(0, 3);
        meta.set_short(1, 300);
        meta.set_int(7, -42);
        meta.set_float(6, 17.5);
        meta.set_string(2, "Bob");
        meta.set(8, MetadataValue::Slot(Some(ItemStack::new(264, 2, 0))));
        meta.set(9, MetadataValue::Position([1, 2, 3]));
        meta.set(10, MetadataValue::Rotation([90.0, 0.0]));

        assert_eq!(meta.get_byte(0), Some(3));
        assert_eq!(meta.get_short(1), Some(300));
        assert_eq!(meta.get_int(7), Some(-42));
        assert_eq!(meta.get_float(6), Some(17.5));
        assert_eq!(meta.get_str(2), Some("Bob"));
        assert_eq!(
            meta.get(8).and_then(MetadataValue::as_slot),
            Some(&Some(ItemStack::new(264, 2, 0)))
        );
        assert_eq!(
            meta.get(9).and_then(MetadataValue::as_position),
            Some([1, 2, 3])
        );
        assert_eq!(
            meta.get(10).and_then(MetadataValue::as_rotation),
            Some([90.0, 0.0])
        );
        // Cross-type getters return None.
        assert_eq!(meta.get_byte(1), None);
        assert_eq!(meta.get_str(0), None);
        assert_eq!(meta.get_float(7), None);
        assert_eq!(meta.len(), 8);
        assert!(!meta.is_empty());
    }

    #[test]
    fn iteration_is_sorted_by_index() {
        let meta = EntityMetadata::from_pairs([
            (16, MetadataValue::Byte(1)),
            (0, MetadataValue::Byte(0)),
            (6, MetadataValue::Float(20.0)),
            (1, MetadataValue::Short(300)),
        ]);
        let order: Vec<u8> = meta.iter().map(|(i, _)| i).collect();
        assert_eq!(order, vec![0, 1, 6, 16]);
    }

    #[test]
    fn flags_manipulate_only_requested_bits() {
        let mut meta = EntityMetadata::new();
        meta.apply_flags(FLAG_ON_FIRE | FLAG_SNEAKING);
        assert!(meta.has_flag(FLAG_ON_FIRE));
        assert!(meta.has_flag(FLAG_SNEAKING));
        assert!(!meta.has_flag(FLAG_SPRINTING));
        meta.apply_flags(FLAG_SPRINTING);
        assert_eq!(meta.get_byte(INDEX_FLAGS), Some(0x07));
        meta.clear_flags(FLAG_ON_FIRE | FLAG_SPRINTING);
        assert_eq!(meta.get_byte(INDEX_FLAGS), Some(FLAG_SNEAKING as i8));
        assert_eq!(meta.remove(INDEX_FLAGS), Some(MetadataValue::Byte(2)));
        assert_eq!(meta.get_byte(INDEX_FLAGS), None);
        assert!(meta.is_empty());
    }
}
