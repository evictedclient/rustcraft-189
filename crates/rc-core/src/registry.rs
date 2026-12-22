//! Embedded protocol-47 registry data.
//!
//! Data source: PrismarineJS/minecraft-data (MIT), `data/pc/1.8/*.json`.
//! These files contain factual game data only. No Mojang code or art is
//! embedded in this crate.

use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

pub const BLOCKS_JSON: &str = include_str!("../data/blocks.json");
pub const ITEMS_JSON: &str = include_str!("../data/items.json");
pub const BIOMES_JSON: &str = include_str!("../data/biomes.json");
pub const RECIPES_JSON: &str = include_str!("../data/recipes.json");

/// Recipe data, kept as JSON so the gameplay crate can parse and index it once.
pub fn recipes_json() -> &'static str {
    RECIPES_JSON
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawVariation {
    metadata: u8,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Variation {
    pub metadata: u8,
    pub display_name: String,
    pub name: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawBlock {
    id: u16,
    display_name: String,
    name: String,
    #[serde(default)]
    hardness: Option<f32>,
    #[serde(default)]
    resistance: f32,
    #[serde(default)]
    stack_size: u8,
    #[serde(default)]
    diggable: bool,
    #[serde(default)]
    bounding_box: String,
    #[serde(default)]
    transparent: bool,
    #[serde(default)]
    emit_light: u8,
    #[serde(default)]
    filter_light: u8,
    #[serde(default)]
    material: Option<String>,
    #[serde(default)]
    variations: Vec<RawVariation>,
    #[serde(default)]
    drops: Vec<serde_json::Value>,
}

/// Properties of one vanilla block id.
#[derive(Clone, Debug)]
pub struct BlockDef {
    pub id: u16,
    pub name: String,
    pub display_name: String,
    pub hardness: f32,
    pub resistance: f32,
    pub stack_size: u8,
    pub diggable: bool,
    /// True when the bounding box is the full unit cube (`"block"`).
    pub full_cube: bool,
    /// True when entities collide with this block.
    pub solid: bool,
    pub transparent: bool,
    pub emit_light: u8,
    pub filter_light: u8,
    pub material: Option<String>,
    pub variations: Vec<Variation>,
    pub drops: Vec<serde_json::Value>,
}

impl BlockDef {
    /// Display name for a metadata value, honouring flattened 1.8 variants.
    pub fn display_name_for_meta(&self, meta: u8) -> String {
        if let Some(v) = self.variations.iter().find(|v| v.metadata == meta) {
            if !v.display_name.is_empty() {
                return v.display_name.clone();
            }
        }
        self.display_name.clone()
    }

    pub fn variation_for_meta(&self, meta: u8) -> Option<&Variation> {
        self.variations.iter().find(|v| v.metadata == meta)
    }

    pub fn is_air(&self) -> bool {
        self.id == 0
    }

    pub fn is_liquid(&self) -> bool {
        matches!(
            self.name.as_str(),
            "water" | "flowing_water" | "lava" | "flowing_lava"
        )
    }

    pub fn is_plant(&self) -> bool {
        self.material.as_deref() == Some("plant")
    }

    pub fn is_leaves(&self) -> bool {
        self.material.as_deref() == Some("leaves")
    }

    /// Full cube that fully blocks light and hides touching faces.
    pub fn is_opaque_cube(&self) -> bool {
        self.full_cube && !self.transparent && self.filter_light >= 15
    }

    pub fn is_replaceable(&self) -> bool {
        self.is_air()
            || self.is_liquid()
            || matches!(
                self.name.as_str(),
                "tallgrass"
                    | "deadbush"
                    | "yellow_flower"
                    | "red_flower"
                    | "double_plant"
                    | "brown_mushroom"
                    | "red_mushroom"
            )
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawItem {
    id: u16,
    display_name: String,
    name: String,
    #[serde(default)]
    stack_size: u8,
    #[serde(default)]
    max_durability: Option<u16>,
    #[serde(default)]
    enchant_categories: Vec<String>,
    #[serde(default)]
    variations: Vec<RawVariation>,
}

/// Properties of one vanilla item id.
#[derive(Clone, Debug)]
pub struct ItemDef {
    pub id: u16,
    pub name: String,
    pub display_name: String,
    pub stack_size: u8,
    pub max_durability: Option<u16>,
    pub enchant_categories: Vec<String>,
    pub variations: Vec<Variation>,
}

impl ItemDef {
    pub fn display_name_for_meta(&self, meta: u8) -> String {
        if let Some(v) = self.variations.iter().find(|v| v.metadata == meta) {
            if !v.display_name.is_empty() {
                return v.display_name.clone();
            }
        }
        self.display_name.clone()
    }
}

#[derive(Clone, Debug)]
pub struct BlockRegistry {
    by_id: Vec<Option<BlockDef>>,
    by_name: HashMap<String, u16>,
}

impl BlockRegistry {
    fn load() -> Self {
        let raw: Vec<RawBlock> =
            serde_json::from_str(BLOCKS_JSON).expect("embedded blocks.json is valid");
        let max_id = raw.iter().map(|b| b.id).max().unwrap_or(0) as usize;
        let mut by_id = vec![None; max_id + 1];
        let mut by_name = HashMap::with_capacity(raw.len());
        for b in raw {
            let full_cube = b.bounding_box == "block";
            let def = BlockDef {
                id: b.id,
                name: b.name.clone(),
                display_name: b.display_name,
                hardness: b.hardness.unwrap_or(-1.0),
                resistance: b.resistance,
                stack_size: b.stack_size,
                diggable: b.diggable,
                full_cube,
                solid: full_cube,
                transparent: b.transparent,
                emit_light: b.emit_light,
                filter_light: b.filter_light,
                material: b.material,
                variations: b
                    .variations
                    .into_iter()
                    .map(|v| Variation {
                        metadata: v.metadata,
                        display_name: v.display_name,
                        name: v.name,
                    })
                    .collect(),
                drops: b.drops,
            };
            by_name.insert(def.name.clone(), def.id);
            if let Some(slot) = by_id.get_mut(def.id as usize) {
                *slot = Some(def);
            }
        }
        Self { by_id, by_name }
    }

    #[inline]
    pub fn by_id(&self, id: u16) -> Option<&BlockDef> {
        self.by_id.get(id as usize).and_then(|b| b.as_ref())
    }

    pub fn by_name(&self, name: &str) -> Option<&BlockDef> {
        self.by_name.get(name).and_then(|id| self.by_id(*id))
    }

    pub fn id_of(&self, name: &str) -> Option<u16> {
        self.by_name.get(name).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = &BlockDef> {
        self.by_id.iter().filter_map(|b| b.as_ref())
    }

    pub fn len(&self) -> usize {
        self.by_id.iter().filter(|b| b.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Clone, Debug)]
pub struct ItemRegistry {
    by_id: HashMap<u16, ItemDef>,
    by_name: HashMap<String, u16>,
    /// Reverse lookup from an item id that places a block to that block id.
    block_for_item: HashMap<u16, u16>,
}

impl ItemRegistry {
    fn load(blocks: &BlockRegistry) -> Self {
        let raw: Vec<RawItem> =
            serde_json::from_str(ITEMS_JSON).expect("embedded items.json is valid");
        let mut by_id = HashMap::with_capacity(raw.len());
        let mut by_name = HashMap::with_capacity(raw.len());
        let mut block_for_item = HashMap::new();
        for i in raw {
            let def = ItemDef {
                id: i.id,
                name: i.name.clone(),
                display_name: i.display_name,
                stack_size: i.stack_size,
                max_durability: i.max_durability,
                enchant_categories: i.enchant_categories,
                variations: i
                    .variations
                    .into_iter()
                    .map(|v| Variation {
                        metadata: v.metadata,
                        display_name: v.display_name,
                        name: v.name,
                    })
                    .collect(),
            };
            by_name.insert(def.name.clone(), def.id);
            // Item and block ids share the range 0..=197. Some item names match
            // a block name directly (stone, planks, wool, ...). Special cases
            // with a different item name are added below.
            if let Some(b) = blocks.by_name(&def.name) {
                block_for_item.insert(def.id, b.id);
            }
            by_id.insert(def.id, def);
        }
        // 1.8 item ids for blocks whose item name differs from the block name.
        for (item_name, block_name) in [
            ("red_flower", "red_flower"),
            ("yellow_flower", "yellow_flower"),
            ("tallgrass", "tallgrass"),
            ("sapling", "sapling"),
            ("log", "log"),
            ("log2", "log2"),
            ("leaves", "leaves"),
            ("leaves2", "leaves2"),
            ("planks", "planks"),
            ("stone", "stone"),
        ] {
            if let (Some(item), Some(block)) = (by_name.get(item_name), blocks.id_of(block_name)) {
                block_for_item.insert(*item, block);
            }
        }
        Self {
            by_id,
            by_name,
            block_for_item,
        }
    }

    pub fn by_id(&self, id: u16) -> Option<&ItemDef> {
        self.by_id.get(&id)
    }

    pub fn by_name(&self, name: &str) -> Option<&ItemDef> {
        self.by_name.get(name).and_then(|id| self.by_id(*id))
    }

    pub fn id_of(&self, name: &str) -> Option<u16> {
        self.by_name.get(name).copied()
    }

    pub fn block_for_item(&self, item_id: u16) -> Option<u16> {
        self.block_for_item.get(&item_id).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = &ItemDef> {
        self.by_id.values()
    }

    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }
}

#[derive(Clone, Debug, Deserialize)]
struct RawBiome {
    id: u8,
    name: String,
    category: String,
    temperature: f32,
    #[serde(default)]
    precipitation: String,
    depth: f32,
    #[serde(default)]
    dimension: String,
    #[serde(rename = "displayName")]
    display_name: String,
    color: u32,
    rainfall: f32,
}

#[derive(Clone, Debug)]
pub struct BiomeDef {
    pub id: u8,
    pub name: String,
    pub category: String,
    pub temperature: f32,
    pub precipitation: String,
    pub depth: f32,
    pub dimension: String,
    pub display_name: String,
    pub color: u32,
    pub rainfall: f32,
}

impl BiomeDef {
    pub fn rains(&self) -> bool {
        self.precipitation != "none" && self.temperature >= 0.15
    }

    pub fn snows(&self) -> bool {
        self.precipitation != "none" && self.temperature < 0.15
    }
}

#[derive(Clone, Debug)]
pub struct BiomeRegistry {
    by_id: Vec<Option<BiomeDef>>,
    by_name: HashMap<String, u8>,
}

impl BiomeRegistry {
    fn load() -> Self {
        let raw: Vec<RawBiome> =
            serde_json::from_str(BIOMES_JSON).expect("embedded biomes.json is valid");
        let max_id = raw.iter().map(|b| b.id).max().unwrap_or(0) as usize;
        let mut by_id = vec![None; max_id + 1];
        let mut by_name = HashMap::with_capacity(raw.len());
        for b in raw {
            by_name.insert(b.name.clone(), b.id);
            let def = BiomeDef {
                id: b.id,
                name: b.name,
                category: b.category,
                temperature: b.temperature,
                precipitation: b.precipitation,
                depth: b.depth,
                dimension: b.dimension,
                display_name: b.display_name,
                color: b.color,
                rainfall: b.rainfall,
            };
            if let Some(slot) = by_id.get_mut(def.id as usize) {
                *slot = Some(def);
            }
        }
        Self { by_id, by_name }
    }

    pub fn by_id(&self, id: u8) -> Option<&BiomeDef> {
        self.by_id.get(id as usize).and_then(|b| b.as_ref())
    }

    pub fn by_name(&self, name: &str) -> Option<&BiomeDef> {
        self.by_name.get(name).and_then(|id| self.by_id(*id))
    }

    pub fn iter(&self) -> impl Iterator<Item = &BiomeDef> {
        self.by_id.iter().filter_map(|b| b.as_ref())
    }

    pub fn len(&self) -> usize {
        self.by_id.iter().filter(|b| b.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Combined registry handle.
#[derive(Clone, Debug)]
pub struct Registry {
    blocks: BlockRegistry,
    items: ItemRegistry,
    biomes: BiomeRegistry,
}

impl Registry {
    fn load() -> Self {
        let blocks = BlockRegistry::load();
        let items = ItemRegistry::load(&blocks);
        let biomes = BiomeRegistry::load();
        Self {
            blocks,
            items,
            biomes,
        }
    }

    pub fn blocks(&self) -> &BlockRegistry {
        &self.blocks
    }

    pub fn items(&self) -> &ItemRegistry {
        &self.items
    }

    pub fn biomes(&self) -> &BiomeRegistry {
        &self.biomes
    }
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

pub fn registry() -> &'static Registry {
    REGISTRY.get_or_init(Registry::load)
}

pub fn block_registry() -> &'static BlockRegistry {
    registry().blocks()
}

pub fn item_registry() -> &'static ItemRegistry {
    registry().items()
}

pub fn biome_registry() -> &'static BiomeRegistry {
    registry().biomes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_counts_are_present() {
        assert_eq!(block_registry().len(), 198);
        assert_eq!(item_registry().len(), 336);
        assert!(biome_registry().len() >= 61);
        let stone = block_registry().by_name("stone").unwrap();
        assert_eq!(stone.id, 1);
        assert!(stone.solid && stone.full_cube && !stone.transparent);
        assert!(!block_registry().by_name("air").unwrap().solid);
    }

    #[test]
    fn metadata_variants_resolve() {
        let planks = block_registry().by_name("planks").unwrap();
        assert_eq!(planks.display_name_for_meta(0), "Oak Wood Planks");
        assert_eq!(planks.display_name_for_meta(5), "Dark Oak Wood Planks");
        let diamond = item_registry().by_name("diamond_sword").unwrap();
        assert_eq!(diamond.id, 276);
        assert_eq!(diamond.stack_size, 1);
    }

    #[test]
    fn air_helpers() {
        let air = block_registry().by_id(0).unwrap();
        assert!(air.is_air());
        assert!(air.is_replaceable());
        assert!(!air.solid);
    }
}
