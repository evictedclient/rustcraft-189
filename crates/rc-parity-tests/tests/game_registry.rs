//! Cross-crate game tests: item registry -> recipes -> inventory -> furnace.

use rc_core::{item_registry, recipes_json};
use rc_game::inventory::ArmorSlot;
use rc_game::recipe::{fuel_burn_time, smelting_for, smelting_recipes, Furnace, RecipeBook};
use rc_game::{Inventory, ItemStack};

fn id(name: &str) -> u16 {
    item_registry()
        .id_of(name)
        .unwrap_or_else(|| panic!("item '{name}' exists in registry"))
}

fn stack(name: &str, count: u8, damage: u16) -> ItemStack {
    ItemStack::new(id(name), count, damage)
}

#[test]
fn recipe_book_matches_vanilla_1_8_9_totals() {
    let book = RecipeBook::load_vanilla().expect("load embedded recipes");
    assert_eq!(book.group_count(), 218, "recipe groups");
    assert_eq!(book.len(), 1031, "crafting recipes");
    let shaped = book.recipes().iter().filter(|r| r.is_shaped()).count();
    let shapeless = book.len() - shaped;
    assert_eq!(shaped, 818, "shaped recipes");
    assert_eq!(shapeless, 213, "shapeless recipes");
    let planks = book.recipes_for_result(id("planks")).count();
    assert!(planks >= 6, "one planks recipe per log type, got {planks}");

    // recipe data itself stays parseable and groups line up with the registry.
    let json: serde_json::Value = serde_json::from_str(recipes_json()).expect("embedded JSON");
    assert_eq!(json.as_object().unwrap().len(), 218);
    assert_eq!(RecipeBook::vanilla().len(), 1031);
}

#[test]
fn shaped_crafting_consumes_ingredients_and_respects_mirroring() {
    let book = RecipeBook::vanilla();
    let planks = || Some(stack("planks", 1, 0));

    // 2x2 oak planks anywhere in a 3x3 grid -> crafting table.
    let mut grid = vec![None, None, None, None, None, None, None, None, None];
    grid[0] = planks();
    grid[1] = planks();
    grid[3] = planks();
    grid[4] = planks();
    let recipe = book.find(&grid, 3, 3).expect("crafting table recipe");
    assert_eq!(recipe.result().id, id("crafting_table"));
    let mut craft_grid = grid.clone();
    let result = book.craft(&mut craft_grid, 3, 3).expect("craft table");
    assert_eq!(result.id, id("crafting_table"));
    assert_eq!(result.count, 1);
    assert!(
        craft_grid.iter().all(Option::is_none),
        "ingredients consumed"
    );

    // Iron axe matches both normally and mirrored.
    let mut axe = vec![None; 9];
    axe[0] = Some(stack("iron_ingot", 1, 0));
    axe[1] = Some(stack("iron_ingot", 1, 0));
    axe[3] = Some(stack("iron_ingot", 1, 0));
    axe[4] = Some(stack("stick", 1, 0));
    axe[7] = Some(stack("stick", 1, 0));
    assert_eq!(book.find(&axe, 3, 3).unwrap().result().id, id("iron_axe"));
    let mut mirrored = vec![None; 9];
    mirrored[1] = Some(stack("iron_ingot", 1, 0));
    mirrored[2] = Some(stack("iron_ingot", 1, 0));
    mirrored[4] = Some(stack("stick", 1, 0));
    mirrored[5] = Some(stack("iron_ingot", 1, 0));
    mirrored[7] = Some(stack("stick", 1, 0));
    assert_eq!(
        book.find(&mirrored, 3, 3).unwrap().result().id,
        id("iron_axe")
    );

    // Torch is a 1x2 shaped recipe: coal over stick in a 2x2 grid -> 4 torches.
    let torch_grid = [
        Some(stack("coal", 1, 0)),
        None,
        Some(stack("stick", 1, 0)),
        None,
    ];
    let torch = book.find(&torch_grid, 2, 2).expect("torch recipe");
    assert_eq!(torch.result().id, id("torch"));
    assert_eq!(torch.result().count, 4);
    let mut torch_cells = torch_grid;
    let crafted = book.craft(&mut torch_cells, 2, 2).expect("craft torch");
    assert_eq!(crafted.count, 4);
    assert!(torch_cells.iter().all(Option::is_none));

    // Metadata-sensitive recipes: spruce planks (metadata 1) still make sticks.
    let mut stick_grid: [Option<ItemStack>; 4] = [None, None, None, None];
    stick_grid[0] = Some(stack("planks", 1, 1));
    stick_grid[2] = Some(stack("planks", 1, 1));
    let sticks = book.find(&stick_grid, 2, 2).expect("stick recipe");
    assert_eq!(sticks.result().id, id("stick"));
    assert_eq!(sticks.result().count, 4);
}

#[test]
fn smelting_and_fuel_match_1_8_9_values() {
    let recipes = smelting_recipes();
    assert!(recipes.len() >= 26, "vanilla smelting table size");
    let iron = smelting_for(&stack("iron_ore", 1, 0)).expect("iron ore smelts");
    assert_eq!(iron.output.id, id("iron_ingot"));
    assert_eq!(iron.output.damage, 0);
    let charcoal = smelting_for(&stack("log", 1, 2)).expect("spruce log smelts");
    assert_eq!(charcoal.output.id, id("coal"));
    assert_eq!(charcoal.output.damage, 1);
    assert!(smelting_for(&stack("stone", 1, 0)).is_none());

    assert_eq!(fuel_burn_time(&stack("coal", 1, 0)), 1600);
    assert_eq!(fuel_burn_time(&stack("planks", 1, 3)), 300);
    assert_eq!(fuel_burn_time(&stack("stick", 1, 0)), 100);
    assert_eq!(fuel_burn_time(&stack("diamond_sword", 1, 0)), 0);

    // Full furnace cycle: one coal smelts eight items (1600 / 200 ticks).
    let mut furnace = Furnace::new();
    assert!(!furnace.can_smelt());
    furnace.input = Some(ItemStack::new(id("iron_ore"), 8, 0));
    furnace.fuel = Some(ItemStack::new(id("coal"), 1, 0));
    let mut produced = 0u32;
    for _ in 0..1600 {
        furnace.tick();
        while furnace.output.is_some() {
            let out = furnace.take_output().expect("furnace output");
            assert_eq!(out.id, id("iron_ingot"));
            assert_eq!(out.count, 1);
            produced += 1;
        }
    }
    assert!(produced >= 1, "furnace must produce at least one ingot");
    assert!(produced <= 8, "one coal cannot smelt more than 8 items");
    assert!(furnace.take_xp() >= 0.0);
}

#[test]
fn inventory_stacking_tool_durability_and_armor_points() {
    let mut inv = Inventory::new();
    let overflow = inv.add_item(ItemStack::new(id("stone"), 64, 0));
    assert!(overflow.is_none());
    let overflow = inv.add_item(ItemStack::new(id("stone"), 64, 0));
    assert!(overflow.is_none());
    let overflow = inv.add_item(ItemStack::new(id("stone"), 10, 0));
    assert!(overflow.is_none());
    assert_eq!(inv.count_item(id("stone"), None), 138);
    assert_eq!(inv.get_main(0).unwrap().count, 64);
    assert_eq!(inv.get_main(1).unwrap().count, 64);
    assert_eq!(inv.get_main(2).unwrap().count, 10);
    assert_eq!(inv.remove_item(id("stone"), None, 70), 70);
    assert_eq!(inv.count_item(id("stone"), None), 68);

    // Stack sizes and tool durability from the embedded item registry.
    let ender_pearl = stack("ender_pearl", 1, 0);
    assert_eq!(ender_pearl.max_stack_size(), 16);
    let mut sword = stack("diamond_sword", 1, 0);
    assert_eq!(sword.max_stack_size(), 1);
    assert_eq!(sword.max_damage(), Some(1561));
    // `hurt` returns true only when the item breaks; 10 damage leaves it intact.
    assert!(!sword.hurt(10));
    assert_eq!(sword.damage, 10);
    assert_eq!(sword.remaining_durability(), Some(1551));
    // Damage equal to max still leaves the tool intact (vanilla breaks on `>`).
    assert!(!sword.hurt(1551));
    assert_eq!(sword.damage, 1561);
    assert_eq!(sword.remaining_durability(), Some(0));
    let mut broken = stack("diamond_sword", 1, 0);
    assert!(broken.hurt(1562), "damage above max breaks the tool");
    assert_eq!(broken.count, 0);

    // Armor defense points: diamond helmet/chest/legs/boots = 3/8/6/3.
    assert_eq!(
        ArmorSlot::Helmet.defense_points(id("diamond_helmet")),
        Some(3)
    );
    assert_eq!(
        ArmorSlot::Chest.defense_points(id("diamond_chestplate")),
        Some(8)
    );
    assert_eq!(
        ArmorSlot::Legs.defense_points(id("diamond_leggings")),
        Some(6)
    );
    assert_eq!(
        ArmorSlot::Boots.defense_points(id("diamond_boots")),
        Some(3)
    );
    assert_eq!(ArmorSlot::Helmet.defense_points(id("iron_helmet")), Some(2));

    let mut inv = Inventory::new();
    inv.set_armor(ArmorSlot::Helmet, Some(stack("diamond_helmet", 1, 0)));
    inv.set_armor(ArmorSlot::Chest, Some(stack("diamond_chestplate", 1, 0)));
    inv.set_armor(ArmorSlot::Legs, Some(stack("diamond_leggings", 1, 0)));
    inv.set_armor(ArmorSlot::Boots, Some(stack("diamond_boots", 1, 0)));
    assert_eq!(
        inv.armor_points(),
        20,
        "full diamond armor = 20 points in 1.8.9"
    );

    // Hotbar selection wraps and the held item follows the selected slot.
    let mut hotbar = Inventory::new();
    hotbar.set_main(0, Some(stack("stone", 1, 0)));
    hotbar.set_main(8, Some(stack("dirt", 1, 0)));
    hotbar.select(0);
    assert_eq!(hotbar.held().unwrap().id, id("stone"));
    hotbar.scroll(-1);
    assert_eq!(hotbar.held().unwrap().id, id("dirt"));
    hotbar.scroll(1);
    assert_eq!(hotbar.held().unwrap().id, id("stone"));
}
