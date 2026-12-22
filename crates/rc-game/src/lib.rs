//! Survival gameplay: inventories, crafting, smelting, enchantments and status effects.

pub mod effects;
pub mod enchant;
pub mod inventory;
pub mod item;
pub mod recipe;

pub use effects::{ActiveEffect, EffectEvent, EffectManager, EffectTarget, FoodStats, PotionInfo};
pub use enchant::{
    enchantment_def, get_enchantment_level, get_enchantments, item_enchantability, AnvilResult,
    EnchantmentDef, TableEnchantResult,
};
pub use inventory::{ArmorSlot, ContainerKind, ContainerLayout, Inventory, PlayerWindowSlot};
pub use item::ItemStack;
pub use recipe::{
    Furnace, FurnaceTick, Ingredient, Recipe, RecipeBook, ShapedRecipe, ShapelessRecipe,
};
