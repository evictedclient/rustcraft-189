//! Item stacks, 1.8.9 stack rules, durability, and item NBT helpers.

use rc_core::{block_registry, item_registry};
use rc_nbt::{Compound, Tag};

/// A stack of an item. An empty stack is represented by `None` in most APIs;
/// a stack with `count == 0` is also treated as empty.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemStack {
    pub id: u16,
    pub count: u8,
    pub damage: u16,
    pub nbt: Option<Tag>,
}

impl ItemStack {
    pub fn new(id: u16, count: u8, damage: u16) -> Self {
        Self {
            id,
            count,
            damage,
            nbt: None,
        }
    }

    pub fn with_nbt(mut self, nbt: Option<Tag>) -> Self {
        self.nbt = nbt;
        self
    }

    pub fn empty() -> Self {
        Self::new(0, 0, 0)
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0 || self.id == 0
    }

    /// Normalize an empty stack to `None`.
    pub fn non_empty(self) -> Option<Self> {
        if self.is_empty() {
            None
        } else {
            Some(self)
        }
    }

    pub fn name(&self) -> String {
        item_registry()
            .by_id(self.id)
            .map(|i| i.name.clone())
            .or_else(|| block_registry().by_id(self.id).map(|b| b.name.clone()))
            .unwrap_or_else(|| format!("item_{}", self.id))
    }

    /// Registry display name, honouring metadata variations.
    pub fn display_name(&self) -> String {
        item_registry()
            .by_id(self.id)
            .map(|i| i.display_name_for_meta(self.damage as u8))
            .or_else(|| {
                block_registry()
                    .by_id(self.id)
                    .map(|b| b.display_name_for_meta(self.damage as u8))
            })
            .unwrap_or_else(|| format!("item_{}", self.id))
    }

    /// Maximum stack size for this item. Damageable items use 1.
    pub fn max_stack_size(&self) -> u8 {
        if let Some(i) = item_registry().by_id(self.id) {
            if i.max_durability.is_some() {
                return 1;
            }
            return i.stack_size.max(1);
        }
        block_registry()
            .by_id(self.id)
            .map(|b| b.stack_size.max(1))
            .unwrap_or(1)
    }

    pub fn max_damage(&self) -> Option<u16> {
        item_registry()
            .by_id(self.id)
            .and_then(|i| i.max_durability)
    }

    pub fn is_damageable(&self) -> bool {
        self.max_damage().is_some()
    }

    pub fn is_damaged(&self) -> bool {
        self.is_damageable() && self.damage > 0
    }

    pub fn remaining_durability(&self) -> Option<u16> {
        self.max_damage().map(|m| m.saturating_sub(self.damage))
    }

    /// Apply durability damage. Returns `true` when the item breaks.
    ///
    /// Vanilla breaks an item when `itemDamage > maxDamage` (e.g. a 59-use
    /// wooden tool reaches damage 59 and breaks on its 60th use because
    /// `damageItem` increments then checks `> maxDamage`). Callers that want
    /// exactly `max_durability` uses should treat `damage >= max_damage` as
    /// broken; this helper uses the 1.8 `>` rule and sets count to zero.
    pub fn hurt(&mut self, amount: u16) -> bool {
        let Some(max) = self.max_damage() else {
            return false;
        };
        self.damage = self.damage.saturating_add(amount);
        if self.damage > max {
            self.count = 0;
            true
        } else {
            false
        }
    }

    /// Check whether this stack can merge with another stack.
    pub fn can_stack_with(&self, other: &ItemStack) -> bool {
        self.id == other.id
            && self.damage == other.damage
            && self.nbt == other.nbt
            && self.max_stack_size() > 1
    }

    /// Same item and metadata, ignoring count and NBT (vanilla `isItemEqual`).
    pub fn is_item_equal(&self, other: &ItemStack) -> bool {
        self.id == other.id && self.damage == other.damage
    }

    /// Exact stack equality including count and NBT (vanilla `isItemStackEqual`).
    pub fn is_stack_equal(&self, other: &ItemStack) -> bool {
        self.count == other.count
            && self.id == other.id
            && self.damage == other.damage
            && self.nbt == other.nbt
    }

    pub fn matches_id_meta(&self, id: u16, metadata: Option<u8>) -> bool {
        if self.is_empty() || self.id != id {
            return false;
        }
        match metadata {
            Some(m) => self.damage == m as u16,
            None => true,
        }
    }

    /// Split `amount` from the top of this stack into a new stack.
    pub fn split(&mut self, amount: u8) -> Option<ItemStack> {
        if amount == 0 || self.count == 0 {
            return None;
        }
        let taken = amount.min(self.count);
        self.count -= taken;
        Some(ItemStack {
            id: self.id,
            count: taken,
            damage: self.damage,
            nbt: self.nbt.clone(),
        })
    }

    /// Write this stack in the 1.8.9 `ItemStack.writeToNBT` layout.
    ///
    /// `id` is a resource location (`minecraft:stone`), `Count` is a byte,
    /// `Damage` is a short, and `tag` is the optional compound tag.
    pub fn to_nbt(&self) -> Tag {
        let mut c = Compound::new();
        c.insert(
            "id".into(),
            Tag::String(format!("minecraft:{}", self.name())),
        );
        c.insert("Count".into(), Tag::Byte(self.count as i8));
        c.insert("Damage".into(), Tag::Short(self.damage as i16));
        if let Some(tag) = &self.nbt {
            c.insert("tag".into(), tag.clone());
        }
        Tag::Compound(c)
    }

    /// Read an item stack from 1.8.9 item NBT. Numeric legacy ids are also
    /// accepted when reading old data.
    pub fn from_nbt(tag: &Tag) -> Option<ItemStack> {
        let c = tag.as_compound()?;
        let id = match c.get("id")? {
            Tag::String(s) => {
                let name = s.strip_prefix("minecraft:").unwrap_or(s);
                item_registry()
                    .id_of(name)
                    .or_else(|| block_registry().id_of(name))?
            }
            Tag::Int(v) => u16::try_from(*v).ok()?,
            Tag::Short(v) => u16::try_from(*v).ok()?,
            Tag::Long(v) => u16::try_from(*v).ok()?,
            _ => return None,
        };
        let count = match c.get("Count") {
            Some(Tag::Byte(v)) => *v as u8,
            Some(Tag::Int(v)) => *v as u8,
            Some(Tag::Short(v)) => *v as u8,
            _ => 1,
        };
        let damage = match c.get("Damage") {
            Some(Tag::Short(v)) => *v as u16,
            Some(Tag::Int(v)) => *v as u16,
            Some(Tag::Byte(v)) => *v as u16,
            _ => 0,
        };
        let nbt = c.get("tag").cloned();
        let stack = ItemStack {
            id,
            count,
            damage,
            nbt,
        };
        stack.non_empty()
    }

    /// Build a stack from protocol-47 slot fields (numeric item id).
    pub fn from_slot(item_id: i16, count: i8, damage: i16, nbt: Option<Tag>) -> Option<ItemStack> {
        if item_id < 0 || count <= 0 {
            return None;
        }
        Some(ItemStack {
            id: item_id as u16,
            count: count as u8,
            damage: damage.max(0) as u16,
            nbt,
        })
    }
}

/// Helper to make a list tag of compound enchantment entries:
/// `[{id: Short, lvl: Short}, ...]`.
pub fn enchantment_list(enchants: &[(u16, u16)]) -> Tag {
    let mut list = Vec::with_capacity(enchants.len());
    for (id, lvl) in enchants {
        let mut c = Compound::new();
        c.insert("id".into(), Tag::Short(*id as i16));
        c.insert("lvl".into(), Tag::Short(*lvl as i16));
        list.push(Tag::Compound(c));
    }
    Tag::List(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str) -> u16 {
        item_registry().id_of(name).unwrap()
    }

    #[test]
    fn registry_backed_stack_rules() {
        let sword = ItemStack::new(item("diamond_sword"), 1, 0);
        assert_eq!(sword.max_stack_size(), 1);
        assert_eq!(sword.max_damage(), Some(1561));
        assert!(sword.is_damageable());

        let stone = ItemStack::new(item("stone"), 32, 0);
        assert_eq!(stone.max_stack_size(), 64);
        assert!(!stone.is_damageable());
        assert!(stone.can_stack_with(&ItemStack::new(item("stone"), 2, 0)));
        assert!(!stone.can_stack_with(&ItemStack::new(item("stone"), 2, 1)));
        assert!(!stone.can_stack_with(&ItemStack::new(item("dirt"), 2, 0)));
    }

    #[test]
    fn durability_breaks_after_max_damage() {
        let mut pick = ItemStack::new(item("wooden_pickaxe"), 1, 0);
        // 59 uses: damage reaches 59 (maxDamage), still alive.
        assert!(!pick.hurt(59));
        assert_eq!(pick.count, 1);
        assert_eq!(pick.remaining_durability(), Some(0));
        // 60th use breaks (itemDamage > maxDamage).
        assert!(pick.hurt(1));
        assert_eq!(pick.count, 0);
        assert!(pick.is_empty());
    }

    #[test]
    fn stack_nbt_round_trip() {
        let mut stack = ItemStack::new(item("diamond_sword"), 1, 12);
        let mut inner = Compound::new();
        inner.insert("Unbreakable".into(), Tag::Byte(1));
        stack.nbt = Some(Tag::Compound(inner));
        let tag = stack.to_nbt();
        assert_eq!(
            tag.get("id").and_then(Tag::as_str),
            Some("minecraft:diamond_sword")
        );
        assert_eq!(tag.get("Count").and_then(Tag::as_byte), Some(1));
        assert_eq!(tag.get("Damage").and_then(Tag::as_short), Some(12));
        assert_eq!(ItemStack::from_nbt(&tag), Some(stack));

        let plain = ItemStack::new(item("dirt"), 12, 0);
        assert_eq!(ItemStack::from_nbt(&plain.to_nbt()), Some(plain));
        assert_eq!(ItemStack::from_nbt(&Tag::Compound(Compound::new())), None);
    }

    #[test]
    fn split_and_merge_helpers() {
        let mut stack = ItemStack::new(item("cobblestone"), 10, 0);
        let half = stack.split(4).unwrap();
        assert_eq!(stack.count, 6);
        assert_eq!(half.count, 4);
        let rest = stack.split(50).unwrap();
        assert_eq!(rest.count, 6);
        assert!(stack.is_empty());
    }
}
