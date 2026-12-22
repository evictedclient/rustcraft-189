//! 1.8.9 enchantments: registry, table rolls, weighted selection and anvils.

use crate::inventory::ArmorSlot;
use crate::item::{enchantment_list, ItemStack};
use rand::Rng;
use rc_core::{block_registry, item_registry};
use rc_nbt::{Compound, Tag};

// Protocol-47 enchantment ids.
pub const PROTECTION: u16 = 0;
pub const FIRE_PROTECTION: u16 = 1;
pub const FEATHER_FALLING: u16 = 2;
pub const BLAST_PROTECTION: u16 = 3;
pub const PROJECTILE_PROTECTION: u16 = 4;
pub const RESPIRATION: u16 = 5;
pub const AQUA_AFFINITY: u16 = 6;
pub const THORNS: u16 = 7;
pub const DEPTH_STRIDER: u16 = 8;
pub const SHARPNESS: u16 = 16;
pub const SMITE: u16 = 17;
pub const BANE_OF_ARTHROPODS: u16 = 18;
pub const KNOCKBACK: u16 = 19;
pub const FIRE_ASPECT: u16 = 20;
pub const LOOTING: u16 = 21;
pub const EFFICIENCY: u16 = 32;
pub const SILK_TOUCH: u16 = 33;
pub const UNBREAKING: u16 = 34;
pub const FORTUNE: u16 = 35;
pub const POWER: u16 = 48;
pub const PUNCH: u16 = 49;
pub const FLAME: u16 = 50;
pub const INFINITY: u16 = 51;
pub const LUCK_OF_THE_SEA: u16 = 61;
pub const LURE: u16 = 62;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnchantCategory {
    Armor,
    ArmorHead,
    ArmorChest,
    ArmorFeet,
    Weapon,
    Digger,
    Bow,
    FishingRod,
    Breakable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnchantmentDef {
    pub id: u16,
    pub name: &'static str,
    pub display_name: &'static str,
    pub weight: u8,
    pub max_level: u8,
    pub category: EnchantCategory,
}

macro_rules! ench {
    ($id:expr, $name:expr, $display:expr, $weight:expr, $max:expr, $cat:ident) => {
        EnchantmentDef {
            id: $id,
            name: $name,
            display_name: $display,
            weight: $weight,
            max_level: $max,
            category: EnchantCategory::$cat,
        }
    };
}

/// All 25 enchantments present in 1.8.9, in id order.
pub const ENCHANTMENTS: &[EnchantmentDef] = &[
    ench!(0, "protection", "Protection", 10, 4, Armor),
    ench!(1, "fire_protection", "Fire Protection", 5, 4, Armor),
    ench!(2, "feather_falling", "Feather Falling", 5, 4, ArmorFeet),
    ench!(3, "blast_protection", "Blast Protection", 2, 4, Armor),
    ench!(
        4,
        "projectile_protection",
        "Projectile Protection",
        5,
        4,
        Armor
    ),
    ench!(5, "respiration", "Respiration", 2, 3, ArmorHead),
    ench!(6, "aqua_affinity", "Aqua Affinity", 2, 1, ArmorHead),
    ench!(7, "thorns", "Thorns", 1, 3, ArmorChest),
    ench!(8, "depth_strider", "Depth Strider", 2, 3, ArmorFeet),
    ench!(16, "sharpness", "Sharpness", 10, 5, Weapon),
    ench!(17, "smite", "Smite", 5, 5, Weapon),
    ench!(18, "bane_of_arthropods", "Bane of Arthropods", 5, 5, Weapon),
    ench!(19, "knockback", "Knockback", 5, 2, Weapon),
    ench!(20, "fire_aspect", "Fire Aspect", 2, 2, Weapon),
    ench!(21, "looting", "Looting", 2, 3, Weapon),
    ench!(32, "efficiency", "Efficiency", 10, 5, Digger),
    ench!(33, "silk_touch", "Silk Touch", 1, 1, Digger),
    ench!(34, "unbreaking", "Unbreaking", 5, 3, Breakable),
    ench!(35, "fortune", "Fortune", 2, 3, Digger),
    ench!(48, "power", "Power", 10, 5, Bow),
    ench!(49, "punch", "Punch", 2, 2, Bow),
    ench!(50, "flame", "Flame", 2, 1, Bow),
    ench!(51, "infinity", "Infinity", 1, 1, Bow),
    ench!(61, "luck_of_the_sea", "Luck of the Sea", 2, 3, FishingRod),
    ench!(62, "lure", "Lure", 2, 3, FishingRod),
];

pub fn enchantment_def(id: u16) -> Option<&'static EnchantmentDef> {
    ENCHANTMENTS.iter().find(|e| e.id == id)
}

pub fn enchantment_by_name(name: &str) -> Option<&'static EnchantmentDef> {
    ENCHANTMENTS.iter().find(|e| e.name == name)
}

/// Minimum modified enchantment level that can roll `level` of `id`.
pub fn min_enchantability(id: u16, level: u8) -> i32 {
    let l = level.max(1) as i32;
    match id {
        PROTECTION => 1 + (l - 1) * 11,
        FIRE_PROTECTION => 10 + (l - 1) * 8,
        FEATHER_FALLING => 5 + (l - 1) * 6,
        BLAST_PROTECTION => 5 + (l - 1) * 8,
        PROJECTILE_PROTECTION => 3 + (l - 1) * 6,
        RESPIRATION => 10 * l,
        AQUA_AFFINITY => 1,
        THORNS => 10 + (l - 1) * 20,
        DEPTH_STRIDER => 10 * l,
        SHARPNESS => 1 + (l - 1) * 11,
        SMITE | BANE_OF_ARTHROPODS => 5 + (l - 1) * 8,
        KNOCKBACK => 5 + (l - 1) * 20,
        FIRE_ASPECT => 10 + (l - 1) * 20,
        LOOTING => 15 + (l - 1) * 9,
        EFFICIENCY => 1 + (l - 1) * 10,
        SILK_TOUCH => 15,
        UNBREAKING => 5 + (l - 1) * 8,
        FORTUNE => 15 + (l - 1) * 9,
        POWER => 1 + (l - 1) * 10,
        PUNCH => 12 + (l - 1) * 20,
        FLAME | INFINITY => 20,
        LUCK_OF_THE_SEA | LURE => 15 + (l - 1) * 9,
        _ => 1 + (l - 1) * 10,
    }
}

/// Maximum modified enchantment level that can roll `level` of `id`.
pub fn max_enchantability(id: u16, level: u8) -> i32 {
    let l = level.max(1) as i32;
    let super_max = 1 + l * 10 + 50;
    match id {
        PROTECTION => min_enchantability(id, level) + 20,
        FIRE_PROTECTION => min_enchantability(id, level) + 12,
        FEATHER_FALLING => min_enchantability(id, level) + 10,
        BLAST_PROTECTION => min_enchantability(id, level) + 12,
        PROJECTILE_PROTECTION => min_enchantability(id, level) + 15,
        RESPIRATION => min_enchantability(id, level) + 30,
        AQUA_AFFINITY => 41,
        THORNS => super_max,
        DEPTH_STRIDER => min_enchantability(id, level) + 15,
        SHARPNESS | SMITE | BANE_OF_ARTHROPODS => min_enchantability(id, level) + 20,
        KNOCKBACK => super_max,
        FIRE_ASPECT => super_max,
        LOOTING => super_max,
        EFFICIENCY => super_max,
        SILK_TOUCH => 65,
        UNBREAKING => super_max,
        FORTUNE => super_max,
        POWER => min_enchantability(id, level) + 15,
        PUNCH => min_enchantability(id, level) + 25,
        FLAME | INFINITY => 50,
        LUCK_OF_THE_SEA | LURE => super_max,
        _ => min_enchantability(id, level) + 5,
    }
}

fn item_name(item_id: u16) -> Option<&'static str> {
    item_registry()
        .by_id(item_id)
        .map(|i| i.name.as_str())
        .or_else(|| block_registry().by_id(item_id).map(|b| b.name.as_str()))
}

fn is_sword(item_id: u16) -> bool {
    item_name(item_id).is_some_and(|n| n.ends_with("_sword"))
}

fn is_axe(item_id: u16) -> bool {
    item_name(item_id).is_some_and(|n| n.ends_with("_axe"))
}

fn is_digger_tool(item_id: u16) -> bool {
    item_name(item_id)
        .is_some_and(|n| n.ends_with("_pickaxe") || n.ends_with("_axe") || n.ends_with("_shovel"))
}

fn is_shears(item_id: u16) -> bool {
    item_name(item_id) == Some("shears")
}

fn is_bow(item_id: u16) -> bool {
    item_name(item_id) == Some("bow")
}

fn is_fishing_rod(item_id: u16) -> bool {
    item_name(item_id) == Some("fishing_rod")
}

fn is_book(item_id: u16) -> bool {
    item_name(item_id) == Some("book")
}

fn is_enchanted_book(item_id: u16) -> bool {
    item_name(item_id) == Some("enchanted_book")
}

/// Enchantability of an item in 1.8.9. Returns 0 for unenchantable items.
pub fn item_enchantability(item_id: u16) -> i32 {
    let Some(name) = item_name(item_id) else {
        return 0;
    };
    if let Some(slot) = ArmorSlot::from_item_id(item_id) {
        let material = name.split('_').next().unwrap_or("");
        let _ = slot;
        return match material {
            "leather" => 15,
            "chainmail" => 12,
            "iron" => 9,
            "golden" => 25,
            "diamond" => 10,
            _ => 0,
        };
    }
    if is_sword(item_id) || is_digger_tool(item_id) || name.ends_with("_hoe") {
        let material = name.split('_').next().unwrap_or("");
        return match material {
            "wooden" => 15,
            "stone" => 5,
            "iron" => 14,
            "diamond" => 10,
            "golden" => 22,
            _ => 0,
        };
    }
    if is_bow(item_id) || is_fishing_rod(item_id) || is_book(item_id) {
        return 1;
    }
    0
}

/// Whether the enchantment category can apply to this item. Enchanting a
/// plain book is handled separately by the table functions.
pub fn category_allows(id: u16, item_id: u16) -> bool {
    let Some(def) = enchantment_def(id) else {
        return false;
    };
    let armor_slot = ArmorSlot::from_item_id(item_id);
    match def.category {
        EnchantCategory::Armor => armor_slot.is_some(),
        EnchantCategory::ArmorHead => armor_slot == Some(ArmorSlot::Helmet),
        EnchantCategory::ArmorChest => armor_slot == Some(ArmorSlot::Chest),
        EnchantCategory::ArmorFeet => armor_slot == Some(ArmorSlot::Boots),
        EnchantCategory::Weapon => {
            if matches!(id, SHARPNESS | SMITE | BANE_OF_ARTHROPODS) {
                is_sword(item_id) || is_axe(item_id)
            } else {
                is_sword(item_id)
            }
        }
        EnchantCategory::Digger => {
            is_digger_tool(item_id) || (id == EFFICIENCY && is_shears(item_id))
        }
        EnchantCategory::Bow => is_bow(item_id),
        EnchantCategory::FishingRod => is_fishing_rod(item_id),
        EnchantCategory::Breakable => is_damageable_item(item_id),
    }
}

fn is_damageable_item(item_id: u16) -> bool {
    item_registry()
        .by_id(item_id)
        .is_some_and(|i| i.max_durability.is_some())
}

/// Whether `id` can be put on `stack` (enchanted books count as books only
/// when applied through anvil logic, which checks compatibility itself).
pub fn can_apply(id: u16, stack: &ItemStack) -> bool {
    if stack.is_empty() || enchantment_def(id).is_none() {
        return false;
    }
    if is_enchanted_book(stack.id) {
        // An enchanted book's stored enchantments are not the item it applies to.
        return false;
    }
    category_allows(id, stack.id)
}

/// Two enchantments on the same item are mutually exclusive when this is false.
pub fn can_apply_together(a: u16, b: u16) -> bool {
    if a == b {
        return false;
    }
    let protection_group = |id: u16| {
        matches!(
            id,
            PROTECTION
                | FIRE_PROTECTION
                | FEATHER_FALLING
                | BLAST_PROTECTION
                | PROJECTILE_PROTECTION
        )
    };
    if protection_group(a) && protection_group(b) {
        // Feather Falling is compatible with the other protection types; the
        // four damage-type protections are mutually exclusive.
        return a == FEATHER_FALLING || b == FEATHER_FALLING;
    }
    if matches!(a, SHARPNESS | SMITE | BANE_OF_ARTHROPODS)
        && matches!(b, SHARPNESS | SMITE | BANE_OF_ARTHROPODS)
    {
        return false;
    }
    if (a == SILK_TOUCH && b == FORTUNE) || (a == FORTUNE && b == SILK_TOUCH) {
        return false;
    }
    true
}

// ---------------------------------------------------------------------------
// Enchantment NBT
// ---------------------------------------------------------------------------

fn enchant_key(stack: &ItemStack) -> &'static str {
    if is_enchanted_book(stack.id) {
        "StoredEnchantments"
    } else {
        "ench"
    }
}

/// Read enchantment levels stored on an item. Unknown ids are skipped.
pub fn get_enchantments(stack: &ItemStack) -> Vec<(u16, u8)> {
    let Some(tag) = stack.nbt.as_ref() else {
        return Vec::new();
    };
    let Some(list) = tag.get(enchant_key(stack)).and_then(Tag::as_list) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in list {
        let Some(c) = entry.as_compound() else {
            continue;
        };
        let id = match c.get("id") {
            Some(Tag::Short(v)) => *v as u16,
            Some(Tag::Int(v)) => *v as u16,
            Some(Tag::Byte(v)) => *v as u16,
            _ => continue,
        };
        let lvl = match c.get("lvl") {
            Some(Tag::Short(v)) => *v as u8,
            Some(Tag::Int(v)) => *v as u8,
            Some(Tag::Byte(v)) => *v as u8,
            _ => continue,
        };
        if enchantment_def(id).is_some() && lvl > 0 {
            // Keep the first entry for duplicate ids, like vanilla's getLevel.
            if !out.iter().any(|(existing, _)| *existing == id) {
                out.push((id, lvl));
            }
        }
    }
    out
}

pub fn get_enchantment_level(stack: &ItemStack, id: u16) -> u8 {
    get_enchantments(stack)
        .into_iter()
        .find(|(eid, _)| *eid == id)
        .map(|(_, lvl)| lvl)
        .unwrap_or(0)
}

/// Replace all enchantments on a stack.
pub fn set_enchantments(stack: &mut ItemStack, enchants: &[(u16, u8)]) {
    let key = enchant_key(stack);
    let valid: Vec<(u16, u8)> = enchants
        .iter()
        .copied()
        .filter(|(id, lvl)| enchantment_def(*id).is_some() && *lvl > 0)
        .collect();
    let mut compound = match stack.nbt.take() {
        Some(Tag::Compound(c)) => c,
        Some(other) => {
            let mut c = Compound::new();
            // Preserve a malformed/non-compound tag under a private key rather
            // than silently dropping data.
            c.insert("_rc_old_tag".into(), other);
            c
        }
        None => Compound::new(),
    };
    if valid.is_empty() {
        compound.remove(key);
    } else {
        let pairs: Vec<(u16, u16)> = valid.iter().map(|&(id, lvl)| (id, lvl as u16)).collect();
        compound.insert(key.into(), enchantment_list(&pairs));
    }
    stack.nbt = if compound.is_empty() {
        None
    } else {
        Some(Tag::Compound(compound))
    };
}

pub fn add_enchantment(stack: &mut ItemStack, id: u16, level: u8) {
    if enchantment_def(id).is_none() || level == 0 {
        return;
    }
    let mut enchants = get_enchantments(stack);
    if let Some(existing) = enchants.iter_mut().find(|(eid, _)| *eid == id) {
        existing.1 = existing.1.max(level);
    } else {
        enchants.push((id, level));
    }
    set_enchantments(stack, &enchants);
}

pub fn remove_enchantment(stack: &mut ItemStack, id: u16) {
    let enchants: Vec<(u16, u8)> = get_enchantments(stack)
        .into_iter()
        .filter(|(eid, _)| *eid != id)
        .collect();
    set_enchantments(stack, &enchants);
}

// ---------------------------------------------------------------------------
// Enchanting table
// ---------------------------------------------------------------------------

/// Roll the three visible slot levels for a table with `bookshelves` (capped
/// at 15). Matches `EnchantmentHelper.calcItemStackEnchantability` rolls.
pub fn roll_slot_levels(bookshelves: u8, rng: &mut impl Rng) -> [i32; 3] {
    let power = bookshelves.min(15) as i32;
    let mut out = [0i32; 3];
    for (slot, out_slot) in out.iter_mut().enumerate() {
        let base = rng.gen_range(0..8) + 1 + (power >> 1) + rng.gen_range(0..=power);
        *out_slot = match slot {
            0 => (base / 3).max(1),
            1 => base * 2 / 3 + 1,
            _ => base.max(power * 2),
        };
    }
    out
}

/// Roll one slot after the player clicks it: the item's enchantability is
/// added, then a triangular +/-15% modifier is applied.
pub fn modified_enchantment_level(base_level: i32, enchantability: i32, rng: &mut impl Rng) -> i32 {
    if enchantability <= 0 {
        return 0;
    }
    let half = enchantability / 2;
    let bonus =
        1 + rng.gen_range(0..=((half >> 1).max(0))) + rng.gen_range(0..=((half >> 1).max(0)));
    let j = bonus + base_level;
    let f = (rng.gen::<f32>() + rng.gen::<f32>() - 1.0) * 0.15;
    ((j as f32) * (1.0 + f) + 0.5).floor().max(1.0) as i32
}

/// Enchantments that can appear at `modified_level` on `stack`, one entry per
/// enchantment id with the highest eligible level.
pub fn possible_enchantments(modified_level: i32, stack: &ItemStack) -> Vec<(u16, u8)> {
    if modified_level <= 0 || stack.is_empty() {
        return Vec::new();
    }
    let book = is_book(stack.id) || is_enchanted_book(stack.id);
    let mut out: Vec<(u16, u8)> = Vec::new();
    for def in ENCHANTMENTS {
        if !book && !category_allows(def.id, stack.id) {
            continue;
        }
        let mut chosen: Option<u8> = None;
        for lvl in 1..=def.max_level {
            if modified_level >= min_enchantability(def.id, lvl)
                && modified_level <= max_enchantability(def.id, lvl)
            {
                chosen = Some(lvl);
            }
        }
        if let Some(lvl) = chosen {
            out.push((def.id, lvl));
        }
    }
    out
}

fn weighted_pick(candidates: &[(u16, u8)], rng: &mut impl Rng) -> Option<(u16, u8)> {
    let total: u32 = candidates
        .iter()
        .filter_map(|(id, _)| enchantment_def(*id))
        .map(|d| d.weight as u32)
        .sum();
    if total == 0 {
        return None;
    }
    let mut roll = rng.gen_range(0..total);
    for (id, lvl) in candidates {
        let w = enchantment_def(*id).map_or(0, |d| d.weight as u32);
        if roll < w {
            return Some((*id, *lvl));
        }
        roll -= w;
    }
    candidates.last().copied()
}

/// Select the enchantments for one table option, following vanilla's
/// weighted pick plus the `nextInt(50) <= level` extra-enchantment loop.
pub fn select_enchantments(
    modified_level: i32,
    stack: &ItemStack,
    rng: &mut impl Rng,
) -> Vec<(u16, u8)> {
    let mut map = possible_enchantments(modified_level, stack);
    if map.is_empty() {
        return Vec::new();
    }
    let Some(first) = weighted_pick(&map, rng) else {
        return Vec::new();
    };
    let mut chosen = vec![first];
    let mut level = modified_level;
    loop {
        if rng.gen_range(0..50) > level {
            break;
        }
        map.retain(|(cand, _)| {
            chosen
                .iter()
                .all(|(have, _)| can_apply_together(*have, *cand))
        });
        if map.is_empty() {
            break;
        }
        let Some(next) = weighted_pick(&map, rng) else {
            break;
        };
        chosen.push(next);
        level >>= 1;
    }
    chosen
}

/// One-click enchant operation on an item (consumes lapis/levels elsewhere).
#[derive(Clone, Debug, PartialEq)]
pub struct TableEnchantResult {
    /// Visible slot level (1..=30ish) rolled when the table opened.
    pub base_level: i32,
    /// Level after enchantability and randomness.
    pub modified_level: i32,
    pub enchantments: Vec<(u16, u8)>,
}

/// Run the full table selection for one slot. `bookshelves` is the count of
/// valid bookshelves (capped at 15 inside).
pub fn enchant_from_table(
    stack: &mut ItemStack,
    bookshelves: u8,
    slot: usize,
    rng: &mut impl Rng,
) -> Option<TableEnchantResult> {
    if slot > 2 || stack.is_empty() {
        return None;
    }
    if !is_book(stack.id) && item_enchantability(stack.id) <= 0 {
        return None;
    }
    // Plain books become enchanted books and can receive any enchantment.
    let levels = roll_slot_levels(bookshelves, rng);
    let base_level = levels[slot];
    let enchantability = if is_book(stack.id) {
        1
    } else {
        item_enchantability(stack.id)
    };
    let modified_level = modified_enchantment_level(base_level, enchantability, rng);
    let enchants = select_enchantments(modified_level, stack, rng);
    if enchants.is_empty() {
        return None;
    }
    if is_book(stack.id) {
        if let Some(enchanted) = item_registry().id_of("enchanted_book") {
            stack.id = enchanted;
        }
        // The raw book is now an enchanted book, so set_enchantments stores
        // the list in StoredEnchantments.
        set_enchantments(stack, &enchants);
    } else {
        set_enchantments(stack, &enchants);
    }
    Some(TableEnchantResult {
        base_level,
        modified_level,
        enchantments: enchants,
    })
}

// ---------------------------------------------------------------------------
// Anvil helpers
// ---------------------------------------------------------------------------

/// Multiplier from enchantment weight: common 1, uncommon 2, rare 4, very rare 8.
pub fn anvil_cost_multiplier(id: u16) -> u32 {
    match enchantment_def(id).map(|d| d.weight).unwrap_or(10) {
        10..=255 => 1,
        5..=9 => 2,
        3..=4 => 4,
        _ => 8,
    }
}

/// Prior work penalty level stored in `RepairCost`.
pub fn prior_work_level(stack: &ItemStack) -> u32 {
    stack
        .nbt
        .as_ref()
        .and_then(|t| t.get("RepairCost"))
        .and_then(Tag::as_int)
        .unwrap_or(0)
        .max(0) as u32
}

/// Prior work penalty in levels: `2^level - 1`.
pub fn prior_work_penalty(stack: &ItemStack) -> u32 {
    let level = prior_work_level(stack).min(30);
    (1u32 << level).saturating_sub(1)
}

fn set_prior_work_level(stack: &mut ItemStack, level: u32) {
    let mut compound = match stack.nbt.take() {
        Some(Tag::Compound(c)) => c,
        Some(other) => {
            let mut c = Compound::new();
            c.insert("_rc_old_tag".into(), other);
            c
        }
        None => Compound::new(),
    };
    if level == 0 {
        compound.remove("RepairCost");
    } else {
        compound.insert(
            "RepairCost".into(),
            Tag::Int(level.min(i32::MAX as u32) as i32),
        );
    }
    stack.nbt = if compound.is_empty() {
        None
    } else {
        Some(Tag::Compound(compound))
    };
}

/// Custom display name stored in `display.Name`, if present.
pub fn custom_name(stack: &ItemStack) -> Option<String> {
    stack
        .nbt
        .as_ref()?
        .get("display")?
        .get("Name")?
        .as_str()
        .map(|s| s.to_string())
}

fn set_custom_name(stack: &mut ItemStack, name: Option<&str>) {
    let mut compound = match stack.nbt.take() {
        Some(Tag::Compound(c)) => c,
        Some(other) => {
            let mut c = Compound::new();
            c.insert("_rc_old_tag".into(), other);
            c
        }
        None => Compound::new(),
    };
    let mut display = match compound.remove("display") {
        Some(Tag::Compound(c)) => c,
        _ => Compound::new(),
    };
    match name {
        Some(n) if !n.is_empty() => {
            // 1.8 stores the raw JSON chat component string.
            let json = if n.starts_with('{') || n.starts_with('"') || n.starts_with('[') {
                n.to_string()
            } else {
                format!(
                    "{{\"text\":\"{}\"}}",
                    n.replace('\\', "\\\\").replace('"', "\\\"")
                )
            };
            display.insert("Name".into(), Tag::String(json));
        }
        _ => {
            display.remove("Name");
        }
    }
    if !display.is_empty() {
        compound.insert("display".into(), Tag::Compound(display));
    }
    stack.nbt = if compound.is_empty() {
        None
    } else {
        Some(Tag::Compound(compound))
    };
}

/// Items that repair a tool/armor piece on an anvil.
pub fn repair_material_for(item_id: u16) -> Option<u16> {
    let name = item_name(item_id)?;
    let material = name.split('_').next().unwrap_or("");
    let target = match material {
        "wooden" => "planks",
        "stone" => "cobblestone",
        "iron" => "iron_ingot",
        "golden" => "gold_ingot",
        "diamond" => "diamond",
        "leather" => "leather",
        "chainmail" => "iron_ingot",
        _ => return None,
    };
    item_registry()
        .id_of(target)
        .or_else(|| block_registry().id_of(target))
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnvilResult {
    pub output: ItemStack,
    /// Experience level cost (1..=39 in survival; above 39 is "Too Expensive!").
    pub cost: u32,
    pub affordable: bool,
    /// True when the combination was rejected (no effect, or too expensive).
    pub rejected: bool,
}

/// Combine `right` into `left` on an anvil, with an optional rename. Matches
/// vanilla 1.8.9 rules for enchantment merging, repair, rename and the level
/// cap of 39. Creative mode ignores `affordable`.
pub fn anvil_combine(left: &ItemStack, right: &ItemStack, rename: Option<&str>) -> AnvilResult {
    let reject = |left: &ItemStack| AnvilResult {
        output: left.clone(),
        cost: 0,
        affordable: false,
        rejected: true,
    };
    if left.is_empty() || right.is_empty() {
        return reject(left);
    }
    let right_is_book = is_enchanted_book(right.id);
    // A plain book is not a valid anvil target or addition; only enchanted
    // books can be combined.
    if is_book(left.id) || is_book(right.id) {
        return reject(left);
    }
    if left.id != right.id && !right_is_book {
        return reject(left);
    }
    if right.count != 1 {
        return reject(left);
    }

    let mut output = left.clone();
    let mut cost = prior_work_penalty(left) + prior_work_penalty(right);
    let mut applied_any = false;

    // 1. Enchantments from the right item.
    let right_enchants = get_enchantments(right);
    let right_accepts_all = right_is_book;
    let output_is_enchanted_book = is_enchanted_book(output.id);
    let mut output_enchants = get_enchantments(&output);
    for (id, rlevel) in &right_enchants {
        let def = match enchantment_def(*id) {
            Some(d) => d,
            None => continue,
        };
        let allowed = if output_is_enchanted_book {
            // Enchanted books may combine enchantments from either book.
            true
        } else if right_accepts_all {
            // A book can apply to any item that can normally take the enchantment.
            category_allows(*id, output.id)
        } else {
            category_allows(*id, output.id)
        };
        if !allowed {
            continue;
        }
        // Compatibility with enchantments already on the output.
        if output_enchants
            .iter()
            .any(|(have, _)| *have != *id && !can_apply_together(*have, *id))
        {
            continue;
        }
        let existing = output_enchants.iter_mut().find(|(have, _)| have == id);
        let multiplier = anvil_cost_multiplier(*id);
        match existing {
            Some((_, lvl)) => {
                let cur = *lvl;
                let target = if cur == *rlevel {
                    if cur >= def.max_level {
                        // Already at max level: still costs, no level gain.
                        cost += multiplier * (*rlevel as u32);
                        applied_any = true;
                        continue;
                    }
                    cur + 1
                } else if *rlevel > cur {
                    *rlevel
                } else {
                    // Left is already stronger; vanilla still charges for the
                    // right enchantment and applies the higher level.
                    cur
                };
                cost += if cur == *rlevel {
                    multiplier * (*rlevel as u32 + 1) * 2
                } else {
                    multiplier * target.min(def.max_level) as u32
                };
                *lvl = target.min(def.max_level);
                applied_any = true;
            }
            None => {
                if *rlevel <= def.max_level {
                    output_enchants.push((*id, *rlevel));
                    cost += multiplier * (*rlevel as u32);
                    applied_any = true;
                }
            }
        }
    }
    if !output_enchants.is_empty() || !is_enchanted_book(output.id) {
        set_enchantments(&mut output, &output_enchants);
    }

    // 2. Repair with a second copy of the same item.
    if left.id == right.id && !right_is_book && output.is_damageable() {
        let max = output.max_damage().unwrap_or(0) as u32;
        if max > 0 {
            let left_remaining = max.saturating_sub(left.damage as u32);
            let right_remaining = max.saturating_sub(right.damage as u32);
            let bonus = (max / 20) * 2; // 10% bonus in 1.8 (floor(max * 0.12))
            let combined = (left_remaining + right_remaining + bonus).min(max);
            if combined > left_remaining {
                output.damage = (max - combined) as u16;
                cost += 2;
                applied_any = true;
            }
        }
    }

    // 3. Repair with a material (e.g. iron ingot for an iron pickaxe).
    if left.id != right.id || right_is_book {
        if let Some(material) = repair_material_for(output.id) {
            if right.id == material && output.is_damageable() {
                let max = output.max_damage().unwrap_or(0) as u32;
                if max > 0 && output.damage > 0 {
                    let per_item = (max / 4).max(1);
                    let repair_units = right.count as u32;
                    let repaired = (per_item * repair_units).min(output.damage as u32);
                    output.damage -= repaired as u16;
                    // Vanilla material repair costs 1 level per unit.
                    cost += repair_units;
                    applied_any = true;
                }
            }
        }
    }

    // 4. Rename.
    let mut renamed = false;
    if let Some(new_name) = rename {
        let old_custom = custom_name(&output);
        let normalized_new = if new_name.is_empty() {
            None
        } else {
            Some(new_name)
        };
        let changes = match (&old_custom, normalized_new) {
            (None, Some(_)) => true,
            (Some(_), None) => true,
            (Some(a), Some(b)) => a != b,
            (None, None) => false,
        };
        if changes {
            set_custom_name(&mut output, normalized_new);
            cost += 1;
            renamed = true;
        }
    }

    if !applied_any && !renamed {
        return reject(left);
    }

    // 5. Prior-work penalty for the next anvil use.
    let next_level = prior_work_level(left)
        .max(prior_work_level(right))
        .saturating_add(1);
    set_prior_work_level(&mut output, next_level);
    output.count = 1;

    let affordable = cost <= 39;
    if !affordable {
        // Vanilla rejects the operation in survival; output is still returned
        // so callers can show the result for creative mode.
    }
    AnvilResult {
        output,
        cost,
        affordable,
        rejected: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::StdRng;
    use rand::SeedableRng;
    use rc_core::item_registry;

    fn id(name: &str) -> u16 {
        item_registry().id_of(name).unwrap()
    }

    fn stack(name: &str) -> ItemStack {
        ItemStack::new(id(name), 1, 0)
    }

    #[test]
    fn registry_has_all_1_8_9_enchantments() {
        assert_eq!(ENCHANTMENTS.len(), 25);
        assert_eq!(enchantment_by_name("sharpness").unwrap().id, SHARPNESS);
        assert_eq!(enchantment_def(UNBREAKING).unwrap().max_level, 3);
        assert_eq!(enchantment_def(SILK_TOUCH).unwrap().max_level, 1);
        assert_eq!(enchantment_def(POWER).unwrap().weight, 10);
        assert_eq!(enchantment_def(THORNS).unwrap().weight, 1);
        // Some exact cost windows from the 1.8 source.
        assert_eq!(min_enchantability(PROTECTION, 1), 1);
        assert_eq!(max_enchantability(PROTECTION, 1), 21);
        assert_eq!(min_enchantability(PROTECTION, 4), 34);
        assert_eq!(min_enchantability(SHARPNESS, 5), 45);
        assert_eq!(max_enchantability(SHARPNESS, 5), 65);
        assert_eq!(min_enchantability(SILK_TOUCH, 1), 15);
        assert_eq!(max_enchantability(SILK_TOUCH, 1), 65);
        assert_eq!(min_enchantability(FLAME, 1), 20);
        assert_eq!(max_enchantability(FLAME, 1), 50);
    }

    #[test]
    fn enchantability_table_matches_materials() {
        assert_eq!(item_enchantability(id("wooden_sword")), 15);
        assert_eq!(item_enchantability(id("stone_pickaxe")), 5);
        assert_eq!(item_enchantability(id("iron_chestplate")), 9);
        assert_eq!(item_enchantability(id("golden_sword")), 22);
        assert_eq!(item_enchantability(id("diamond_helmet")), 10);
        assert_eq!(item_enchantability(id("chainmail_boots")), 12);
        assert_eq!(item_enchantability(id("leather_helmet")), 15);
        assert_eq!(item_enchantability(id("bow")), 1);
        assert_eq!(item_enchantability(id("diamond")), 0);
    }

    #[test]
    fn category_and_compatibility_rules() {
        let sword = stack("diamond_sword");
        let axe = stack("diamond_axe");
        let pick = stack("diamond_pickaxe");
        let helmet = stack("iron_helmet");
        let chest = stack("iron_chestplate");
        let boots = stack("iron_boots");
        let bow = stack("bow");
        assert!(can_apply(SHARPNESS, &sword));
        assert!(can_apply(SHARPNESS, &axe));
        assert!(!can_apply(SHARPNESS, &pick));
        assert!(can_apply(EFFICIENCY, &pick));
        assert!(!can_apply(EFFICIENCY, &sword));
        assert!(can_apply(PROTECTION, &helmet));
        assert!(can_apply(RESPIRATION, &helmet));
        assert!(!can_apply(RESPIRATION, &chest));
        assert!(can_apply(THORNS, &chest));
        assert!(!can_apply(THORNS, &helmet));
        assert!(can_apply(DEPTH_STRIDER, &boots));
        assert!(can_apply(POWER, &bow));
        assert!(!can_apply(POWER, &sword));
        assert!(!can_apply(POWER, &stack("diamond")));

        assert!(can_apply_together(PROTECTION, FEATHER_FALLING));
        assert!(!can_apply_together(PROTECTION, FIRE_PROTECTION));
        assert!(!can_apply_together(FIRE_PROTECTION, BLAST_PROTECTION));
        assert!(!can_apply_together(SHARPNESS, SMITE));
        assert!(!can_apply_together(SILK_TOUCH, FORTUNE));
        assert!(can_apply_together(EFFICIENCY, UNBREAKING));
        assert!(!can_apply_together(SHARPNESS, SHARPNESS));
    }

    #[test]
    fn table_slot_levels_have_vanilla_ranges() {
        let mut rng = StdRng::seed_from_u64(1234);
        for _ in 0..2000 {
            let lv = roll_slot_levels(0, &mut rng);
            assert!((1..=2).contains(&lv[0]), "{lv:?}");
            assert!((1..=6).contains(&lv[1]), "{lv:?}");
            assert!((1..=8).contains(&lv[2]), "{lv:?}");
            let lv = roll_slot_levels(15, &mut rng);
            assert!((2..=10).contains(&lv[0]), "{lv:?}");
            assert!((6..=21).contains(&lv[1]), "{lv:?}");
            assert_eq!(
                lv[2], 30,
                "15 bookshelves always show level 30 on the bottom slot"
            );
        }
        // Counts above 15 behave like 15.
        let mut a = StdRng::seed_from_u64(9);
        let mut b = StdRng::seed_from_u64(9);
        assert_eq!(roll_slot_levels(15, &mut a), roll_slot_levels(40, &mut b));
    }

    #[test]
    fn possible_enchantments_use_level_windows() {
        let sword = stack("diamond_sword");
        // Modified 30 on a sword: Sharpness I..IV? Min Sharpness IV = 34, so III (min 23, max 43).
        let poss = possible_enchantments(30, &sword);
        let sharp = poss.iter().find(|(id, _)| *id == SHARPNESS).copied();
        assert_eq!(sharp, Some((SHARPNESS, 3)));
        let knock = poss.iter().find(|(id, _)| *id == KNOCKBACK).copied();
        // Knockback II: min 25, max 71; so level 2 is eligible.
        assert_eq!(knock, Some((KNOCKBACK, 2)));
        // Unbreaking I window 5..61, II 13..71, III 21..81 -> III at 30.
        assert_eq!(
            poss.iter().find(|(id, _)| *id == UNBREAKING).copied(),
            Some((UNBREAKING, 3))
        );
        assert!(!poss.iter().any(|(id, _)| *id == EFFICIENCY));
        assert!(!poss.iter().any(|(id, _)| *id == POWER));

        // Protection only on armor.
        assert!(possible_enchantments(30, &sword)
            .iter()
            .all(|(id, _)| *id != PROTECTION));
        let chest = stack("diamond_chestplate");
        let poss = possible_enchantments(30, &chest);
        assert_eq!(
            poss.iter().find(|(id, _)| *id == PROTECTION).copied(),
            Some((PROTECTION, 3))
        );
    }

    #[test]
    fn selection_is_valid_and_respects_conflicts() {
        let mut rng = StdRng::seed_from_u64(42);
        let sword = stack("diamond_sword");
        for _ in 0..300 {
            let chosen = select_enchantments(50, &sword, &mut rng);
            assert!(!chosen.is_empty());
            for i in 0..chosen.len() {
                let def = enchantment_def(chosen[i].0).unwrap();
                assert!(chosen[i].1 >= 1 && chosen[i].1 <= def.max_level);
                for j in i + 1..chosen.len() {
                    assert!(can_apply_together(chosen[i].0, chosen[j].0), "{chosen:?}");
                }
            }
        }
        // Books can receive any category.
        let book = stack("book");
        let poss = possible_enchantments(50, &book);
        assert!(poss.iter().any(|(id, _)| *id == EFFICIENCY));
        assert!(poss.iter().any(|(id, _)| *id == POWER));
        assert!(poss.iter().any(|(id, _)| *id == PROTECTION));
    }

    #[test]
    fn table_enchant_plain_book_becomes_enchanted_book() {
        let mut rng = StdRng::seed_from_u64(5);
        let mut book = stack("book");
        let result = enchant_from_table(&mut book, 15, 2, &mut rng).unwrap();
        assert_eq!(book.id, id("enchanted_book"));
        assert!(!result.enchantments.is_empty());
        assert_eq!(get_enchantments(&book), result.enchantments);
        assert!(book
            .nbt
            .as_ref()
            .unwrap()
            .get("StoredEnchantments")
            .is_some());
        assert!(book.nbt.as_ref().unwrap().get("ench").is_none());
    }

    #[test]
    fn enchantment_nbt_round_trip() {
        let mut sword = stack("diamond_sword");
        set_enchantments(
            &mut sword,
            &[(SHARPNESS, 5), (UNBREAKING, 3), (FIRE_ASPECT, 2)],
        );
        assert_eq!(get_enchantment_level(&sword, SHARPNESS), 5);
        assert_eq!(get_enchantment_level(&sword, KNOCKBACK), 0);
        add_enchantment(&mut sword, KNOCKBACK, 2);
        assert_eq!(get_enchantment_level(&sword, KNOCKBACK), 2);
        remove_enchantment(&mut sword, SHARPNESS);
        assert_eq!(get_enchantment_level(&sword, SHARPNESS), 0);
        assert_eq!(get_enchantments(&sword).len(), 3);
        let ench = sword
            .nbt
            .as_ref()
            .unwrap()
            .get("ench")
            .unwrap()
            .as_list()
            .unwrap();
        assert_eq!(ench.len(), 3);
    }

    #[test]
    fn anvil_combines_equal_enchantments_and_charges_levels() {
        let mut a = stack("diamond_sword");
        set_enchantments(&mut a, &[(SHARPNESS, 2)]);
        let mut b = stack("diamond_sword");
        set_enchantments(&mut b, &[(SHARPNESS, 2), (UNBREAKING, 1)]);
        let res = anvil_combine(&a, &b, None);
        assert!(!res.rejected && res.affordable);
        assert_eq!(get_enchantment_level(&res.output, SHARPNESS), 3);
        assert_eq!(get_enchantment_level(&res.output, UNBREAKING), 1);
        assert!(res.cost >= 6, "cost = {}", res.cost);
        assert_eq!(res.output.damage, 0);

        // Second combination raises the prior-work penalty.
        let res2 = anvil_combine(&res.output, &b, None);
        let res2_cheap = anvil_combine(&res.output, &stack("diamond_sword"), Some("Excalibur"));
        assert!(!res2_cheap.rejected);
        assert!(res2_cheap.cost > 1);
        assert!(prior_work_penalty(&res.output) >= 1);
        assert!(res2.rejected || res2.cost > res.cost);
    }

    #[test]
    fn anvil_book_application_and_conflicts() {
        let sword = stack("diamond_sword");
        let mut book = stack("enchanted_book");
        set_enchantments(&mut book, &[(SHARPNESS, 4), (KNOCKBACK, 2)]);
        let res = anvil_combine(&sword, &book, None);
        assert!(!res.rejected);
        assert_eq!(get_enchantment_level(&res.output, SHARPNESS), 4);
        assert_eq!(get_enchantment_level(&res.output, KNOCKBACK), 2);
        // Cost: sharpness 1*4 + knockback 2*2 = 8.
        assert_eq!(res.cost, 8);

        // An incompatible enchantment on the target blocks the incoming one.
        let mut smite_sword = stack("diamond_sword");
        set_enchantments(&mut smite_sword, &[(SMITE, 3)]);
        let mut sharp_book = stack("enchanted_book");
        set_enchantments(&mut sharp_book, &[(SHARPNESS, 5)]);
        let res = anvil_combine(&smite_sword, &sharp_book, None);
        assert!(
            res.rejected,
            "incompatible enchantments must not be applied"
        );

        // Enchanted books can be combined with other enchanted books.
        let mut target_book = stack("enchanted_book");
        set_enchantments(&mut target_book, &[(POWER, 1)]);
        let res = anvil_combine(&target_book, &book, None);
        assert!(!res.rejected);
        assert_eq!(get_enchantment_level(&res.output, POWER), 1);
        assert_eq!(get_enchantment_level(&res.output, SHARPNESS), 4);
        assert_eq!(get_enchantment_level(&res.output, KNOCKBACK), 2);
        assert!(res
            .output
            .nbt
            .as_ref()
            .unwrap()
            .get("StoredEnchantments")
            .is_some());

        // A plain book is not a valid anvil ingredient.
        assert!(anvil_combine(&sword, &stack("book"), Some("x")).rejected);
    }

    #[test]
    fn anvil_repair_rename_and_too_expensive() {
        let mut left = ItemStack::new(id("iron_pickaxe"), 1, 200);
        left.hurt(0);
        let mut right = ItemStack::new(id("iron_pickaxe"), 1, 100);
        right.hurt(0);
        let res = anvil_combine(&left, &right, Some("Miner"));
        assert!(!res.rejected);
        assert_eq!(res.output.id, id("iron_pickaxe"));
        assert!(res.output.damage < left.damage);
        assert_eq!(
            custom_name(&res.output).as_deref(),
            Some("{\"text\":\"Miner\"}")
        );
        assert_eq!(res.cost, 3); // 2 repair + 1 rename

        // Rename only.
        let plain = stack("diamond_sword");
        let res = anvil_combine(&plain, &plain.clone(), Some("Blade"));
        // Combining two pristine identical items with no enchantments and no
        // repair/rename... rename makes it valid.
        assert!(!res.rejected);
        assert_eq!(res.cost, 1);
        assert_eq!(
            custom_name(&res.output).as_deref(),
            Some("{\"text\":\"Blade\"}")
        );

        // Heavily enchanted book -> cost above 39.
        let mut big_book = stack("enchanted_book");
        set_enchantments(
            &mut big_book,
            &[
                (PROTECTION, 4),
                (FIRE_PROTECTION, 4),
                (BLAST_PROTECTION, 4),
                (PROJECTILE_PROTECTION, 4),
            ],
        );
        let mut armor = stack("diamond_chestplate");
        // Each protection type is incompatible with the next; only the first applies.
        let res = anvil_combine(&armor, &big_book, None);
        assert!(!res.rejected);
        assert_eq!(get_enchantment_level(&res.output, PROTECTION), 4);
        assert_eq!(get_enchantment_level(&res.output, FIRE_PROTECTION), 0);

        // Direct high-prior-work item: RepairCost 6 -> 63 penalty > 39.
        let mut expensive = stack("diamond_sword");
        set_prior_work_level(&mut expensive, 6);
        set_enchantments(&mut expensive, &[(SHARPNESS, 5)]);
        let res = anvil_combine(&expensive, &expensive.clone(), Some("Names"));
        assert!(!res.rejected);
        assert!(!res.affordable);
        assert!(res.cost > 39);
        armor = res.output; // silence unused warning in some configurations
        assert!(!armor.is_empty());
    }
}
