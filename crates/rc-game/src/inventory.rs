//! Player inventory, cursor operations, armor and vanilla window slot layouts.

use crate::item::ItemStack;
use rand::Rng;
use rc_core::item_registry;
use rc_nbt::{Compound, Tag};

pub const MAIN_SIZE: usize = 36;
pub const HOTBAR_SIZE: usize = 9;
pub const ARMOR_SIZE: usize = 4;
/// Vanilla 1.8.9 player inventory container has slots 0..=44.
pub const PLAYER_WINDOW_SLOTS: usize = 45;

/// Armor slots ordered helmet, chestplate, leggings, boots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum ArmorSlot {
    Helmet = 0,
    Chest = 1,
    Legs = 2,
    Boots = 3,
}

impl ArmorSlot {
    pub fn from_item_id(id: u16) -> Option<Self> {
        let name = item_registry().by_id(id)?.name.as_str();
        match name {
            "leather_helmet" | "chainmail_helmet" | "iron_helmet" | "diamond_helmet"
            | "golden_helmet" => Some(Self::Helmet),
            "leather_chestplate"
            | "chainmail_chestplate"
            | "iron_chestplate"
            | "diamond_chestplate"
            | "golden_chestplate" => Some(Self::Chest),
            "leather_leggings" | "chainmail_leggings" | "iron_leggings" | "diamond_leggings"
            | "golden_leggings" => Some(Self::Legs),
            "leather_boots" | "chainmail_boots" | "iron_boots" | "diamond_boots"
            | "golden_boots" => Some(Self::Boots),
            _ => None,
        }
    }

    /// Armor points in 1.8.9. There is no toughness in this version.
    pub fn defense_points(self, item_id: u16) -> Option<i32> {
        let name = item_registry().by_id(item_id)?.name.as_str();
        let material = name.split('_').next()?;
        let points = match material {
            "leather" => [1, 3, 2, 1],
            "chainmail" => [2, 5, 4, 1],
            "iron" => [2, 6, 5, 2],
            "golden" => [2, 5, 3, 1],
            "diamond" => [3, 8, 6, 3],
            _ => return None,
        };
        Some(points[self as usize])
    }

    /// NBT slot index used in player data (boots 100, legs 101, chest 102, helmet 103).
    pub fn nbt_slot(self) -> u8 {
        match self {
            Self::Boots => 100,
            Self::Legs => 101,
            Self::Chest => 102,
            Self::Helmet => 103,
        }
    }
}

/// Slot identity inside the vanilla player inventory container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerWindowSlot {
    /// Slot 0: crafting result.
    CraftResult,
    /// Slots 1..=4: 2x2 crafting grid.
    Craft(usize),
    /// Slots 5..=8: armor (helmet, chest, legs, boots).
    Armor(ArmorSlot),
    /// Slots 9..=44: main inventory (window slot 36..=44 maps to hotbar 0..=8).
    Main(usize),
}

/// Decode a slot index from the vanilla player inventory window (0..=44).
pub fn player_window_slot(slot: usize) -> Option<PlayerWindowSlot> {
    match slot {
        0 => Some(PlayerWindowSlot::CraftResult),
        1..=4 => Some(PlayerWindowSlot::Craft(slot - 1)),
        5 => Some(PlayerWindowSlot::Armor(ArmorSlot::Helmet)),
        6 => Some(PlayerWindowSlot::Armor(ArmorSlot::Chest)),
        7 => Some(PlayerWindowSlot::Armor(ArmorSlot::Legs)),
        8 => Some(PlayerWindowSlot::Armor(ArmorSlot::Boots)),
        9..=35 => Some(PlayerWindowSlot::Main(slot)),
        36..=44 => Some(PlayerWindowSlot::Main(slot - 36)),
        _ => None,
    }
}

/// Encode a player window slot identity into its 0..=44 container index.
pub fn player_window_index(loc: PlayerWindowSlot) -> usize {
    match loc {
        PlayerWindowSlot::CraftResult => 0,
        PlayerWindowSlot::Craft(i) => 1 + (i % 4),
        PlayerWindowSlot::Armor(a) => 5 + a as usize,
        // Main inventory indices 9..=35 keep their index; hotbar 0..=8 lives at 36..=44.
        PlayerWindowSlot::Main(i) if i < 9 => 36 + i,
        PlayerWindowSlot::Main(i) => i,
    }
}

/// Vanilla container kinds whose player-slot numbering is needed by the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerKind {
    /// Player inventory: 45 slots (0 result, 1..4 craft, 5..8 armor, 9..44 main/hotbar).
    Player,
    /// Crafting table: 0 result, 1..9 craft, 10..36 main, 37..45 hotbar (46 slots).
    CraftingTable,
    /// Furnace: 0 input, 1 fuel, 2 output, 3..29 main, 30..38 hotbar (39 slots).
    Furnace,
    /// Single chest: 0..27 chest, 27..54 main, 54..63 hotbar (63 slots).
    Chest,
    /// Double chest: 0..54 chest, 54..81 main, 81..90 hotbar (90 slots).
    LargeChest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContainerLayout {
    pub kind: ContainerKind,
    /// First slot of the 27-slot main inventory (player slots 9..35).
    pub player_main_start: usize,
    /// First slot of the 9-slot hotbar.
    pub hotbar_start: usize,
    /// Total slots in the container window.
    pub total_slots: usize,
}

impl ContainerLayout {
    pub const fn for_kind(kind: ContainerKind) -> Self {
        match kind {
            ContainerKind::Player => Self {
                kind,
                player_main_start: 9,
                hotbar_start: 36,
                total_slots: PLAYER_WINDOW_SLOTS,
            },
            ContainerKind::CraftingTable => Self {
                kind,
                player_main_start: 10,
                hotbar_start: 37,
                total_slots: 46,
            },
            ContainerKind::Furnace => Self {
                kind,
                player_main_start: 3,
                hotbar_start: 30,
                total_slots: 39,
            },
            ContainerKind::Chest => Self {
                kind,
                player_main_start: 27,
                hotbar_start: 54,
                total_slots: 63,
            },
            ContainerKind::LargeChest => Self {
                kind,
                player_main_start: 54,
                hotbar_start: 81,
                total_slots: 90,
            },
        }
    }

    /// Window slot for a main-inventory index (0..=8 hotbar, 9..=35 main).
    pub fn window_slot_for_main(&self, main_index: usize) -> Option<usize> {
        if main_index < HOTBAR_SIZE {
            Some(self.hotbar_start + main_index)
        } else if main_index < MAIN_SIZE {
            Some(self.player_main_start + (main_index - HOTBAR_SIZE))
        } else {
            None
        }
    }

    /// Decode a non-container window slot into a main-inventory index.
    pub fn main_index_for_window_slot(&self, window_slot: usize) -> Option<usize> {
        if window_slot >= self.player_main_start && window_slot < self.hotbar_start {
            Some(HOTBAR_SIZE + (window_slot - self.player_main_start))
        } else if window_slot >= self.hotbar_start && window_slot < self.hotbar_start + HOTBAR_SIZE
        {
            Some(window_slot - self.hotbar_start)
        } else {
            None
        }
    }
}

fn normalize(stack: Option<ItemStack>) -> Option<ItemStack> {
    stack.and_then(ItemStack::non_empty)
}

/// Player inventory. `main[0..9]` is the hotbar; `main[9..36]` is the main grid.
#[derive(Clone, Debug, PartialEq)]
pub struct Inventory {
    pub main: Vec<Option<ItemStack>>,
    /// Helmet, chestplate, leggings, boots.
    pub armor: [Option<ItemStack>; ARMOR_SIZE],
    pub selected: usize,
}

impl Default for Inventory {
    fn default() -> Self {
        Self::new()
    }
}

impl Inventory {
    pub fn new() -> Self {
        Self {
            main: vec![None; MAIN_SIZE],
            armor: [None, None, None, None],
            selected: 0,
        }
    }

    pub fn get_main(&self, index: usize) -> Option<&ItemStack> {
        self.main.get(index).and_then(|s| s.as_ref())
    }

    pub fn get_main_mut(&mut self, index: usize) -> Option<&mut Option<ItemStack>> {
        self.main.get_mut(index)
    }

    pub fn set_main(&mut self, index: usize, stack: Option<ItemStack>) {
        if let Some(slot) = self.main.get_mut(index) {
            *slot = normalize(stack);
        }
    }

    pub fn get_armor(&self, slot: ArmorSlot) -> Option<&ItemStack> {
        self.armor[slot as usize].as_ref()
    }

    pub fn set_armor(&mut self, slot: ArmorSlot, stack: Option<ItemStack>) {
        self.armor[slot as usize] = normalize(stack);
    }

    pub fn armor_items(&self) -> impl Iterator<Item = &ItemStack> {
        self.armor.iter().filter_map(|s| s.as_ref())
    }

    pub fn held(&self) -> Option<&ItemStack> {
        self.get_main(self.selected)
    }

    pub fn held_mut(&mut self) -> Option<&mut ItemStack> {
        self.main.get_mut(self.selected).and_then(|s| s.as_mut())
    }

    pub fn select(&mut self, slot: usize) {
        self.selected = slot % HOTBAR_SIZE;
    }

    pub fn scroll(&mut self, delta: i32) {
        let next = (self.selected as i32 + delta).rem_euclid(HOTBAR_SIZE as i32) as usize;
        self.selected = next;
    }

    /// Merge `stack` into existing matching stacks and then empty slots.
    /// Returns the remainder that did not fit.
    pub fn add_item(&mut self, mut stack: ItemStack) -> Option<ItemStack> {
        if stack.is_empty() || stack.id == 0 {
            return None;
        }
        let max = stack.max_stack_size().max(1);
        if max > 1 {
            for slot in self.main.iter_mut() {
                if stack.count == 0 {
                    break;
                }
                if let Some(existing) = slot.as_mut() {
                    if existing.can_stack_with(&stack) && existing.count < max {
                        let room = max - existing.count;
                        let moved = room.min(stack.count);
                        existing.count += moved;
                        stack.count -= moved;
                    }
                }
            }
        }
        if stack.count > 0 {
            for slot in self.main.iter_mut() {
                if slot.is_none() {
                    let moved = stack.count.min(max);
                    *slot = Some(ItemStack {
                        id: stack.id,
                        count: moved,
                        damage: stack.damage,
                        nbt: stack.nbt.clone(),
                    });
                    stack.count -= moved;
                    if stack.count == 0 {
                        break;
                    }
                }
            }
        }
        stack.non_empty()
    }

    /// Remove up to `amount` items matching id and metadata (exact metadata
    /// unless `metadata` is `None`). Returns the number removed.
    pub fn remove_item(&mut self, id: u16, metadata: Option<u8>, mut amount: u32) -> u32 {
        let mut removed = 0;
        for slot in self.main.iter_mut() {
            if amount == 0 {
                break;
            }
            let take = match slot.as_ref() {
                Some(s) if s.matches_id_meta(id, metadata) => (s.count as u32).min(amount),
                _ => 0,
            };
            if take > 0 {
                let s = slot.as_mut().unwrap();
                s.count -= take as u8;
                amount -= take;
                removed += take;
                if s.count == 0 {
                    *slot = None;
                }
            }
        }
        removed
    }

    pub fn count_item(&self, id: u16, metadata: Option<u8>) -> u32 {
        self.main
            .iter()
            .flatten()
            .filter(|s| s.matches_id_meta(id, metadata))
            .map(|s| s.count as u32)
            .sum()
    }

    /// Total armor points from equipped armor (0..=20 in practice).
    pub fn armor_points(&self) -> i32 {
        self.armor
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let s = s.as_ref()?;
                let slot = match i {
                    0 => ArmorSlot::Helmet,
                    1 => ArmorSlot::Chest,
                    2 => ArmorSlot::Legs,
                    _ => ArmorSlot::Boots,
                };
                slot.defense_points(s.id)
            })
            .sum()
    }

    /// Damage equipped armor as vanilla 1.8.9 does after a damaging hit:
    /// every piece takes `max(1, floor(damage / 4))` durability damage.
    pub fn damage_armor(&mut self, damage: f32, rng: &mut impl Rng) -> usize {
        let amount = ((damage / 4.0).floor() as i32).max(1) as u16;
        let mut broken = 0;
        for slot in self.armor.iter_mut() {
            if let Some(stack) = slot.as_mut() {
                let unbreaking =
                    crate::enchant::get_enchantment_level(stack, crate::enchant::UNBREAKING);
                let mut dmg = amount;
                if unbreaking > 0 && rng.gen_range(0..=(unbreaking as u32)) > 0 {
                    dmg = 0;
                }
                if dmg > 0 && stack.hurt(dmg) {
                    *slot = None;
                    broken += 1;
                }
            }
        }
        broken
    }

    fn slot_mut_for_window(&mut self, slot: PlayerWindowSlot) -> Option<&mut Option<ItemStack>> {
        match slot {
            PlayerWindowSlot::Armor(a) => Some(&mut self.armor[a as usize]),
            PlayerWindowSlot::Main(i) => self.main.get_mut(i),
            PlayerWindowSlot::CraftResult | PlayerWindowSlot::Craft(_) => None,
        }
    }

    /// Left click a slot in the player inventory window (0..=44).
    /// `cursor` is the stack held by the mouse. Returns true if anything changed.
    pub fn left_click_window(
        &mut self,
        window_slot: usize,
        cursor: &mut Option<ItemStack>,
        shift: bool,
    ) -> bool {
        let Some(loc) = player_window_slot(window_slot) else {
            return false;
        };
        if shift {
            return self.shift_click_window(window_slot);
        }
        let Some(slot) = self.slot_mut_for_window(loc) else {
            return false;
        };
        click_left(slot, cursor)
    }

    /// Right click a slot in the player inventory window (0..=44).
    pub fn right_click_window(
        &mut self,
        window_slot: usize,
        cursor: &mut Option<ItemStack>,
    ) -> bool {
        let Some(loc) = player_window_slot(window_slot) else {
            return false;
        };
        let Some(slot) = self.slot_mut_for_window(loc) else {
            return false;
        };
        click_right(slot, cursor)
    }

    /// Number-key swap for a player window slot. Hotbar index is 0..=8.
    pub fn number_key_window(&mut self, window_slot: usize, hotbar_index: usize) -> bool {
        if hotbar_index >= HOTBAR_SIZE {
            return false;
        }
        let Some(loc) = player_window_slot(window_slot) else {
            return false;
        };
        match loc {
            PlayerWindowSlot::Main(index) => {
                if index == hotbar_index {
                    return false;
                }
                self.main.swap(index, hotbar_index);
                true
            }
            PlayerWindowSlot::Armor(a) => {
                // Only an item of the matching armor type can be swapped into
                // an armor slot; empty or matching items are accepted.
                if let Some(hot) = self.main[hotbar_index].as_ref() {
                    if !hot.is_empty() && ArmorSlot::from_item_id(hot.id) != Some(a) {
                        return false;
                    }
                }
                let armor = &mut self.armor[a as usize];
                let hot = &mut self.main[hotbar_index];
                std::mem::swap(armor, hot);
                *armor = normalize(armor.take());
                *hot = normalize(hot.take());
                true
            }
            PlayerWindowSlot::CraftResult | PlayerWindowSlot::Craft(_) => false,
        }
    }

    /// Vanilla shift-click within the player inventory window.
    pub fn shift_click_window(&mut self, window_slot: usize) -> bool {
        let Some(loc) = player_window_slot(window_slot) else {
            return false;
        };
        match loc {
            PlayerWindowSlot::CraftResult | PlayerWindowSlot::Craft(_) => false,
            PlayerWindowSlot::Armor(a) => {
                let Some(stack) = self.armor[a as usize].take() else {
                    return false;
                };
                let rest = self.add_item(stack);
                if let Some(rest) = rest {
                    // Return whatever did not fit to the first free main slot
                    // nearest to the end of the main inventory, like vanilla.
                    if let Some(slot) = self.main.iter_mut().rev().find(|s| s.is_none()) {
                        *slot = Some(rest);
                    } else {
                        self.armor[a as usize] = Some(rest);
                    }
                }
                true
            }
            PlayerWindowSlot::Main(index) => {
                // Auto-equip armor to an empty matching armor slot.
                if let Some(stack) = self.main[index].as_ref() {
                    if let Some(armor_slot) = ArmorSlot::from_item_id(stack.id) {
                        if self.armor[armor_slot as usize].is_none() {
                            self.armor[armor_slot as usize] = self.main[index].take();
                            return true;
                        }
                    }
                }
                let Some(stack) = self.main[index].take() else {
                    return false;
                };
                // Hotbar -> main grid, main grid -> hotbar.
                let (start, end) = if index < HOTBAR_SIZE {
                    (HOTBAR_SIZE, MAIN_SIZE)
                } else {
                    (0, HOTBAR_SIZE)
                };
                let rest = self.merge_into_range(stack, start, end);
                if let Some(rest) = rest {
                    self.main[index] = Some(rest);
                    false
                } else {
                    true
                }
            }
        }
    }

    /// Put items into empty / partial stacks within main index range.
    /// Returns leftover.
    fn merge_into_range(
        &mut self,
        mut stack: ItemStack,
        start: usize,
        end: usize,
    ) -> Option<ItemStack> {
        let max = stack.max_stack_size().max(1);
        if max > 1 {
            for i in start..end.min(self.main.len()) {
                if stack.count == 0 {
                    break;
                }
                if let Some(existing) = self.main[i].as_mut() {
                    if existing.can_stack_with(&stack) && existing.count < max {
                        let moved = (max - existing.count).min(stack.count);
                        existing.count += moved;
                        stack.count -= moved;
                    }
                }
            }
        }
        if stack.count > 0 {
            for i in start..end.min(self.main.len()) {
                if self.main[i].is_none() {
                    let moved = stack.count.min(max);
                    self.main[i] = Some(ItemStack {
                        id: stack.id,
                        count: moved,
                        damage: stack.damage,
                        nbt: stack.nbt.clone(),
                    });
                    stack.count -= moved;
                    if stack.count == 0 {
                        break;
                    }
                }
            }
        }
        stack.non_empty()
    }

    /// Creative-mode slot set from a packet. Only main and armor slots exist in
    /// the player inventory window; crafting slots are handled by the server.
    pub fn set_creative_window(&mut self, window_slot: usize, stack: Option<ItemStack>) -> bool {
        let Some(loc) = player_window_slot(window_slot) else {
            return false;
        };
        let Some(slot) = self.slot_mut_for_window(loc) else {
            return false;
        };
        *slot = normalize(stack);
        true
    }

    /// Player data inventory list. Slot numbers follow vanilla player NBT:
    /// 0..=35 main, 100 boots, 101 leggings, 102 chestplate, 103 helmet.
    pub fn to_nbt(&self) -> Tag {
        let mut list = Vec::new();
        for (index, stack) in self.main.iter().enumerate() {
            if let Some(stack) = stack {
                if stack.is_empty() {
                    continue;
                }
                list.push(inventory_entry_nbt(index as u8, stack));
            }
        }
        for (i, stack) in self.armor.iter().enumerate() {
            if let Some(stack) = stack {
                if stack.is_empty() {
                    continue;
                }
                let slot = match i {
                    0 => ArmorSlot::Helmet,
                    1 => ArmorSlot::Chest,
                    2 => ArmorSlot::Legs,
                    _ => ArmorSlot::Boots,
                };
                list.push(inventory_entry_nbt(slot.nbt_slot(), stack));
            }
        }
        Tag::List(list)
    }

    pub fn from_nbt(tag: &Tag) -> Self {
        let mut inv = Self::new();
        let Some(list) = tag.as_list() else {
            return inv;
        };
        for entry in list {
            let Some(c) = entry.as_compound() else {
                continue;
            };
            let Some(slot) = c.get("Slot").and_then(|t| t.as_byte()).map(|b| b as u8) else {
                continue;
            };
            let Some(mut stack) = ItemStack::from_nbt(entry) else {
                continue;
            };
            // Slot and Count are stored as bytes; from_nbt already handles them.
            stack.count = match c.get("Count") {
                Some(Tag::Byte(v)) => *v as u8,
                _ => stack.count,
            };
            match slot {
                0..=35 => inv.main[slot as usize] = Some(stack),
                100 => inv.armor[ArmorSlot::Boots as usize] = Some(stack),
                101 => inv.armor[ArmorSlot::Legs as usize] = Some(stack),
                102 => inv.armor[ArmorSlot::Chest as usize] = Some(stack),
                103 => inv.armor[ArmorSlot::Helmet as usize] = Some(stack),
                _ => {}
            }
        }
        inv
    }
}

fn inventory_entry_nbt(slot: u8, stack: &ItemStack) -> Tag {
    let mut c = match stack.to_nbt() {
        Tag::Compound(c) => c,
        _ => Compound::new(),
    };
    c.insert("Slot".into(), Tag::Byte(slot as i8));
    Tag::Compound(c)
}

/// Left-click transfer between one slot and the cursor.
pub fn click_left(slot: &mut Option<ItemStack>, cursor: &mut Option<ItemStack>) -> bool {
    *slot = normalize(slot.take());
    *cursor = normalize(cursor.take());
    match (slot.as_mut(), cursor.as_mut()) {
        (None, None) => false,
        (Some(_), None) => {
            *cursor = slot.take();
            true
        }
        (None, Some(_)) => {
            *slot = cursor.take();
            true
        }
        (Some(s), Some(c)) => {
            if s.can_stack_with(c) {
                let room = s.max_stack_size() - s.count;
                if room > 0 {
                    let moved = room.min(c.count);
                    s.count += moved;
                    c.count -= moved;
                    if c.count == 0 {
                        *cursor = None;
                    }
                    return true;
                }
            }
            std::mem::swap(s, c);
            true
        }
    }
}

/// Right-click transfer between one slot and the cursor. Takes/pushes one item
/// or half a stack, matching vanilla 1.8.9.
pub fn click_right(slot: &mut Option<ItemStack>, cursor: &mut Option<ItemStack>) -> bool {
    *slot = normalize(slot.take());
    *cursor = normalize(cursor.take());
    if cursor.is_none() {
        if let Some(s) = slot.as_mut() {
            let take = s.count.div_ceil(2);
            let mut picked = s.clone();
            picked.count = take;
            s.count -= take;
            if s.count == 0 {
                *slot = None;
            }
            *cursor = Some(picked);
            return true;
        }
        return false;
    }
    if slot.is_none() {
        let mut c = cursor.take().unwrap();
        let mut placed = c.clone();
        placed.count = 1;
        c.count -= 1;
        *slot = Some(placed);
        if c.count > 0 {
            *cursor = Some(c);
        }
        return true;
    }
    let s = slot.as_mut().unwrap();
    let c = cursor.as_mut().unwrap();
    if s.can_stack_with(c) && s.count < s.max_stack_size() {
        s.count += 1;
        c.count -= 1;
        if c.count == 0 {
            *cursor = None;
        }
        return true;
    }
    std::mem::swap(s, c);
    true
}

/// Distribute the cursor stack across the given slots (drag-split).
///
/// Left-button drag spreads evenly, giving the remainder to the first slots.
/// Right-button drag places one item in each slot. Returns true if any item
/// moved. Slots that already contain an incompatible stack are skipped.
pub fn drag_distribute(
    slots: &mut [&mut Option<ItemStack>],
    cursor: &mut Option<ItemStack>,
    right_button: bool,
) -> bool {
    let Some(cur) = cursor.clone() else {
        return false;
    };
    let n = slots.len() as u8;
    if n == 0 || cur.count == 0 {
        return false;
    }
    let max = cur.max_stack_size().max(1);
    let compatible = slots
        .iter()
        .filter(|s| match s.as_ref() {
            None => true,
            Some(existing) => existing.can_stack_with(&cur) && existing.count < max,
        })
        .count() as u8;
    if compatible == 0 {
        return false;
    }
    let (base, extra) = if right_button {
        (1u8, 0u8)
    } else {
        (cur.count / compatible, cur.count % compatible)
    };
    let mut remaining = cur.count;
    let mut changed = false;
    let mut k = 0u8;
    for slot in slots.iter_mut() {
        if remaining == 0 || k >= compatible {
            break;
        }
        let capacity = match slot.as_ref() {
            None => max,
            Some(existing) if existing.can_stack_with(&cur) => max.saturating_sub(existing.count),
            _ => continue,
        };
        let mut want = base + if k < extra { 1 } else { 0 };
        want = want.min(capacity).min(remaining);
        if want == 0 {
            continue;
        }
        match slot.as_mut() {
            Some(existing) => existing.count += want,
            None => {
                let mut placed = cur.clone();
                placed.count = want;
                **slot = Some(placed);
            }
        }
        remaining -= want;
        changed = true;
        k += 1;
    }
    if remaining == 0 {
        *cursor = None;
    } else if let Some(c) = cursor.as_mut() {
        c.count = remaining;
    }
    changed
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

    fn stack(name: &str, count: u8) -> ItemStack {
        ItemStack::new(id(name), count, 0)
    }

    #[test]
    fn vanilla_player_window_numbering() {
        assert_eq!(player_window_slot(0), Some(PlayerWindowSlot::CraftResult));
        assert_eq!(player_window_slot(1), Some(PlayerWindowSlot::Craft(0)));
        assert_eq!(player_window_slot(4), Some(PlayerWindowSlot::Craft(3)));
        assert_eq!(
            player_window_slot(5),
            Some(PlayerWindowSlot::Armor(ArmorSlot::Helmet))
        );
        assert_eq!(
            player_window_slot(8),
            Some(PlayerWindowSlot::Armor(ArmorSlot::Boots))
        );
        assert_eq!(player_window_slot(9), Some(PlayerWindowSlot::Main(9)));
        assert_eq!(player_window_slot(35), Some(PlayerWindowSlot::Main(35)));
        assert_eq!(player_window_slot(36), Some(PlayerWindowSlot::Main(0)));
        assert_eq!(player_window_slot(44), Some(PlayerWindowSlot::Main(8)));
        assert_eq!(player_window_slot(45), None);
        for slot in 0..PLAYER_WINDOW_SLOTS {
            let loc = player_window_slot(slot).unwrap();
            assert_eq!(player_window_index(loc), slot);
        }
    }

    #[test]
    fn container_layouts_match_vanilla() {
        let chest = ContainerLayout::for_kind(ContainerKind::Chest);
        assert_eq!(
            (
                chest.player_main_start,
                chest.hotbar_start,
                chest.total_slots
            ),
            (27, 54, 63)
        );
        assert_eq!(chest.window_slot_for_main(0), Some(54));
        assert_eq!(chest.window_slot_for_main(9), Some(27));
        assert_eq!(chest.window_slot_for_main(35), Some(53));
        assert_eq!(chest.main_index_for_window_slot(26), None);
        assert_eq!(chest.main_index_for_window_slot(27), Some(9));
        assert_eq!(chest.main_index_for_window_slot(54), Some(0));

        let furnace = ContainerLayout::for_kind(ContainerKind::Furnace);
        assert_eq!(
            (
                furnace.player_main_start,
                furnace.hotbar_start,
                furnace.total_slots
            ),
            (3, 30, 39)
        );
        let table = ContainerLayout::for_kind(ContainerKind::CraftingTable);
        assert_eq!(
            (
                table.player_main_start,
                table.hotbar_start,
                table.total_slots
            ),
            (10, 37, 46)
        );
        let large = ContainerLayout::for_kind(ContainerKind::LargeChest);
        assert_eq!(
            (
                large.player_main_start,
                large.hotbar_start,
                large.total_slots
            ),
            (54, 81, 90)
        );
    }

    #[test]
    fn add_item_merges_then_fills_empty_slots() {
        let mut inv = Inventory::new();
        inv.set_main(4, Some(stack("cobblestone", 60)));
        let rest = inv.add_item(stack("cobblestone", 20));
        assert_eq!(rest, None);
        assert_eq!(inv.get_main(4).unwrap().count, 64);
        assert_eq!(inv.get_main(0).unwrap().count, 16);

        // Fill every remaining slot so a large addition cannot fit: it merges
        // what it can and returns the remainder.
        let mut full = Inventory::new();
        for i in 0..MAIN_SIZE {
            full.set_main(i, Some(stack("cobblestone", 64)));
        }
        full.set_main(1, Some(stack("stone", 50)));
        let rest = full.add_item(stack("stone", 100));
        assert_eq!(rest.unwrap().count, 100 - 14);
        assert_eq!(full.get_main(1).unwrap().count, 64);

        // Unstackable items never merge; two fit into two empty slots.
        let mut inv = Inventory::new();
        let rest = inv.add_item(ItemStack::new(id("diamond_sword"), 2, 0));
        assert_eq!(rest, None);
        assert_eq!(inv.get_main(0).unwrap().count, 1);
        assert_eq!(inv.get_main(1).unwrap().count, 1);
        // A full inventory returns unstackable items untouched.
        let rest = full.add_item(ItemStack::new(id("diamond_sword"), 1, 0));
        assert_eq!(rest.unwrap().count, 1);
    }

    #[test]
    fn left_and_right_click_cursor_rules() {
        let mut slot = Some(stack("dirt", 10));
        let mut cursor = None;
        assert!(click_left(&mut slot, &mut cursor));
        assert!(slot.is_none());
        assert_eq!(cursor.as_ref().unwrap().count, 10);

        // Right-click empty slot places one.
        assert!(click_right(&mut slot, &mut cursor));
        assert_eq!(slot.as_ref().unwrap().count, 1);
        assert_eq!(cursor.as_ref().unwrap().count, 9);

        // Right-click same item places one more.
        assert!(click_right(&mut slot, &mut cursor));
        assert_eq!(slot.as_ref().unwrap().count, 2);
        assert_eq!(cursor.as_ref().unwrap().count, 8);

        // Left click merges cursor into slot.
        assert!(click_left(&mut slot, &mut cursor));
        assert_eq!(slot.as_ref().unwrap().count, 10);
        assert!(cursor.is_none());

        // Left click on slot picks half on right click.
        assert!(click_right(&mut slot, &mut cursor));
        assert_eq!(slot.as_ref().unwrap().count, 5);
        assert_eq!(cursor.as_ref().unwrap().count, 5);
    }

    #[test]
    fn shift_click_moves_between_hotbar_and_main_and_auto_equips() {
        let mut inv = Inventory::new();
        inv.set_main(0, Some(stack("dirt", 12)));
        // Window slot 36 = hotbar 0 -> main grid.
        assert!(inv.shift_click_window(36));
        assert!(inv.get_main(0).is_none());
        assert_eq!(inv.get_main(9).unwrap().count, 12);

        // Window slot 9 = main 9 -> hotbar.
        assert!(inv.shift_click_window(9));
        assert!(inv.get_main(9).is_none());
        assert_eq!(inv.get_main(0).unwrap().count, 12);

        // Shift-click iron helmet from main inventory auto-equips it.
        inv.set_main(10, Some(ItemStack::new(id("iron_helmet"), 1, 0)));
        assert!(inv.shift_click_window(10));
        assert!(inv.get_main(10).is_none());
        assert_eq!(
            inv.get_armor(ArmorSlot::Helmet).unwrap().id,
            id("iron_helmet")
        );
        // Shift-click armor back to main inventory.
        assert!(inv.shift_click_window(5));
        assert!(inv.get_armor(ArmorSlot::Helmet).is_none());
        assert_eq!(inv.count_item(id("iron_helmet"), None), 1);
    }

    #[test]
    fn number_key_and_drag_split() {
        let mut inv = Inventory::new();
        inv.set_main(12, Some(stack("apple", 10)));
        inv.set_main(3, Some(stack("stick", 2)));
        assert!(inv.number_key_window(12, 3)); // window slot 12 is main index 12
        assert_eq!(inv.get_main(3).unwrap().id, id("apple"));
        assert_eq!(inv.get_main(12).unwrap().id, id("stick"));

        let mut cursor = Some(stack("dirt", 10));
        let mut s0 = None;
        let mut s1 = Some(stack("dirt", 2));
        let mut s2 = None;
        let mut refs = [&mut s0, &mut s1, &mut s2];
        assert!(drag_distribute(&mut refs, &mut cursor, false));
        // 10 items over 3 slots: 4, 3, 3.
        assert_eq!(s0.as_ref().unwrap().count, 4);
        assert_eq!(s1.as_ref().unwrap().count, 5); // had 2, gained 3
        assert_eq!(s2.as_ref().unwrap().count, 3);
        assert!(cursor.is_none());
    }

    #[test]
    fn armor_points_and_damage() {
        let mut inv = Inventory::new();
        inv.set_armor(
            ArmorSlot::Helmet,
            Some(ItemStack::new(id("iron_helmet"), 1, 0)),
        );
        inv.set_armor(
            ArmorSlot::Chest,
            Some(ItemStack::new(id("iron_chestplate"), 1, 0)),
        );
        inv.set_armor(
            ArmorSlot::Legs,
            Some(ItemStack::new(id("diamond_leggings"), 1, 0)),
        );
        inv.set_armor(
            ArmorSlot::Boots,
            Some(ItemStack::new(id("leather_boots"), 1, 0)),
        );
        assert_eq!(inv.armor_points(), 2 + 6 + 6 + 1);

        let mut rng = StdRng::seed_from_u64(7);
        inv.damage_armor(7.0, &mut rng);
        // floor(7 / 4) = 1.
        assert_eq!(inv.get_armor(ArmorSlot::Helmet).unwrap().damage, 1);
        assert_eq!(inv.get_armor(ArmorSlot::Chest).unwrap().damage, 1);
    }

    #[test]
    fn inventory_nbt_round_trip() {
        let mut inv = Inventory::new();
        inv.set_main(0, Some(stack("torch", 17)));
        inv.set_main(35, Some(ItemStack::new(id("diamond_sword"), 1, 42)));
        inv.set_armor(
            ArmorSlot::Boots,
            Some(ItemStack::new(id("diamond_boots"), 1, 3)),
        );
        inv.set_armor(
            ArmorSlot::Helmet,
            Some(ItemStack::new(id("golden_helmet"), 1, 0)),
        );
        let tag = inv.to_nbt();
        let list = tag.as_list().unwrap();
        assert_eq!(list.len(), 4);
        let decoded = Inventory::from_nbt(&tag);
        assert_eq!(decoded.main[0], inv.main[0]);
        assert_eq!(decoded.main[35], inv.main[35]);
        assert_eq!(
            decoded.armor[ArmorSlot::Boots as usize],
            inv.armor[ArmorSlot::Boots as usize]
        );
        assert_eq!(
            decoded.armor[ArmorSlot::Helmet as usize],
            inv.armor[ArmorSlot::Helmet as usize]
        );
    }
}
