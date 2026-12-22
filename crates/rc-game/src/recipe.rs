//! Crafting recipes (shaped and shapeless) and furnace smelting.
//!
//! All 1.8.9 crafting recipe groups come from `rc_core::recipes_json()`.
//! Matching is performed against a row-major crafting grid; shaped recipes are
//! trimmed and may be mirrored, as in vanilla.

use crate::item::ItemStack;
use rc_core::{block_registry, item_registry, recipes_json};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Debug, thiserror::Error)]
pub enum RecipeError {
    #[error("recipe JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid recipe field: {0}")]
    Invalid(String),
}

/// One crafting ingredient. `metadata == None` matches any metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ingredient {
    pub item: u16,
    pub metadata: Option<u8>,
}

impl Ingredient {
    pub const fn new(item: u16, metadata: Option<u8>) -> Self {
        Self { item, metadata }
    }

    pub fn matches(&self, stack: &ItemStack) -> bool {
        stack.matches_id_meta(self.item, self.metadata)
    }

    fn from_json(v: &Value) -> Result<Self, RecipeError> {
        match v {
            Value::Number(n) => {
                let id = n.as_u64().ok_or_else(|| {
                    RecipeError::Invalid("ingredient id is not an integer".into())
                })?;
                Ok(Self {
                    item: u16::try_from(id)
                        .map_err(|_| RecipeError::Invalid("ingredient id out of range".into()))?,
                    metadata: None,
                })
            }
            Value::Object(map) => {
                let id = map
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| RecipeError::Invalid("ingredient object has no id".into()))?;
                let metadata = map.get("metadata").and_then(Value::as_u64).map(|m| m as u8);
                Ok(Self {
                    item: u16::try_from(id)
                        .map_err(|_| RecipeError::Invalid("ingredient id out of range".into()))?,
                    metadata,
                })
            }
            _ => Err(RecipeError::Invalid(
                "unsupported ingredient encoding".into(),
            )),
        }
    }
}

fn result_from_json(v: &Value) -> Result<ItemStack, RecipeError> {
    let map = v
        .as_object()
        .ok_or_else(|| RecipeError::Invalid("recipe result is not an object".into()))?;
    let id = map
        .get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| RecipeError::Invalid("recipe result has no id".into()))?;
    let metadata = map.get("metadata").and_then(Value::as_u64).unwrap_or(0) as u16;
    let count = map.get("count").and_then(Value::as_u64).unwrap_or(1) as u8;
    Ok(ItemStack::new(id as u16, count, metadata))
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShapedRecipe {
    /// Trimmed pattern, rows top to bottom, columns left to right.
    pub pattern: Vec<Vec<Option<Ingredient>>>,
    pub result: ItemStack,
    /// Item id of the result group key in recipes.json (usually the result id).
    pub group: u16,
}

impl ShapedRecipe {
    pub fn width(&self) -> usize {
        self.pattern.first().map_or(0, Vec::len)
    }

    pub fn height(&self) -> usize {
        self.pattern.len()
    }

    pub fn ingredient_count(&self) -> usize {
        self.pattern
            .iter()
            .flatten()
            .filter(|c| c.is_some())
            .count()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShapelessRecipe {
    pub ingredients: Vec<Ingredient>,
    pub result: ItemStack,
    pub group: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Recipe {
    Shaped(ShapedRecipe),
    Shapeless(ShapelessRecipe),
}

impl Recipe {
    pub fn result(&self) -> &ItemStack {
        match self {
            Recipe::Shaped(r) => &r.result,
            Recipe::Shapeless(r) => &r.result,
        }
    }

    pub fn group(&self) -> u16 {
        match self {
            Recipe::Shaped(r) => r.group,
            Recipe::Shapeless(r) => r.group,
        }
    }

    pub fn is_shaped(&self) -> bool {
        matches!(self, Recipe::Shaped(_))
    }

    /// Check a row-major crafting grid of `width` columns.
    pub fn matches(&self, grid: &[Option<ItemStack>], width: usize, height: usize) -> bool {
        match self {
            Recipe::Shaped(r) => shaped_matches(r, grid, width, height),
            Recipe::Shapeless(r) => shapeless_matches(r, grid, width, height),
        }
    }

    pub fn matches_2x2(&self, grid: &[Option<ItemStack>; 4]) -> bool {
        self.matches(grid, 2, 2)
    }

    pub fn matches_3x3(&self, grid: &[Option<ItemStack>; 9]) -> bool {
        self.matches(grid, 3, 3)
    }

    /// Consume one item from every non-empty grid cell after a successful match.
    pub fn consume(&self, grid: &mut [Option<ItemStack>], width: usize, height: usize) -> bool {
        if !self.matches(grid, width, height) {
            return false;
        }
        for slot in grid.iter_mut().take(width * height) {
            if let Some(stack) = slot.as_mut() {
                if stack.count > 0 {
                    stack.count -= 1;
                    if stack.count == 0 {
                        *slot = None;
                    }
                }
            }
        }
        true
    }

    /// Match and consume, returning the crafted output stack.
    pub fn craft(
        &self,
        grid: &mut [Option<ItemStack>],
        width: usize,
        height: usize,
    ) -> Option<ItemStack> {
        if self.consume(grid, width, height) {
            Some(self.result().clone())
        } else {
            None
        }
    }
}

/// Trim empty outer rows and columns, returning (trimmed rows, width, height).
fn trim_grid(
    grid: &[Option<ItemStack>],
    width: usize,
    height: usize,
) -> Option<Vec<Vec<Option<&ItemStack>>>> {
    let filled = |x: usize, y: usize| -> bool {
        y * width + x < grid.len() && grid[y * width + x].as_ref().is_some_and(|s| !s.is_empty())
    };
    let mut min_x = width;
    let mut max_x = 0usize;
    let mut min_y = height;
    let mut max_y = 0usize;
    for y in 0..height {
        for x in 0..width {
            if filled(x, y) {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    if min_x > max_x || min_y > max_y {
        return None;
    }
    let mut rows = Vec::with_capacity(max_y - min_y + 1);
    for y in min_y..=max_y {
        let mut row = Vec::with_capacity(max_x - min_x + 1);
        for x in min_x..=max_x {
            row.push(if filled(x, y) {
                grid[y * width + x].as_ref()
            } else {
                None
            });
        }
        rows.push(row);
    }
    Some(rows)
}

pub fn shaped_matches(
    recipe: &ShapedRecipe,
    grid: &[Option<ItemStack>],
    width: usize,
    height: usize,
) -> bool {
    if width == 0 || height == 0 || grid.len() < width * height {
        return false;
    }
    let Some(trimmed) = trim_grid(grid, width, height) else {
        return false;
    };
    let rh = trimmed.len();
    let rw = trimmed[0].len();
    if rh != recipe.height() || rw != recipe.width() {
        return false;
    }
    let normal = recipe.pattern.iter().enumerate().all(|(y, row)| {
        row.iter().enumerate().all(|(x, cell)| match cell {
            Some(ing) => trimmed[y][x].is_some_and(|s| ing.matches(s)),
            None => trimmed[y][x].is_none(),
        })
    });
    if normal {
        return true;
    }
    // Mirror horizontally. Shaped 1.8.9 recipes can be crafted mirrored.
    recipe.pattern.iter().enumerate().all(|(y, row)| {
        row.iter().rev().enumerate().all(|(x, cell)| match cell {
            Some(ing) => trimmed[y][x].is_some_and(|s| ing.matches(s)),
            None => trimmed[y][x].is_none(),
        })
    })
}

pub fn shapeless_matches(
    recipe: &ShapelessRecipe,
    grid: &[Option<ItemStack>],
    width: usize,
    height: usize,
) -> bool {
    if grid.len() < width * height {
        return false;
    }
    let stacks: Vec<&ItemStack> = grid
        .iter()
        .take(width * height)
        .filter_map(|s| s.as_ref())
        .filter(|s| !s.is_empty())
        .collect();
    if stacks.len() != recipe.ingredients.len() {
        return false;
    }
    // Backtracking assignment because duplicate ingredients are common.
    fn assign(ings: &[Ingredient], stacks: &[&ItemStack], used: &mut [bool]) -> bool {
        let Some((&ing, rest)) = ings.split_first() else {
            return true;
        };
        for (i, stack) in stacks.iter().enumerate() {
            if !used[i] && ing.matches(stack) {
                used[i] = true;
                if assign(rest, stacks, used) {
                    return true;
                }
                used[i] = false;
            }
        }
        false
    }
    let mut used = vec![false; stacks.len()];
    assign(&recipe.ingredients, &stacks, &mut used)
}

/// Indexed collection of every 1.8.9 crafting recipe.
#[derive(Clone, Debug)]
pub struct RecipeBook {
    recipes: Vec<Recipe>,
    by_result: HashMap<u16, Vec<usize>>,
    group_count: usize,
}

impl RecipeBook {
    /// Load all recipes from `rc_core::recipes_json()`.
    pub fn load_vanilla() -> Result<Self, RecipeError> {
        Self::from_json(recipes_json())
    }

    /// Shared process-wide vanilla recipe book.
    pub fn vanilla() -> &'static Self {
        static BOOK: OnceLock<RecipeBook> = OnceLock::new();
        BOOK.get_or_init(|| Self::load_vanilla().expect("embedded vanilla recipes are valid"))
    }

    pub fn from_json(json: &str) -> Result<Self, RecipeError> {
        let root: Value = serde_json::from_str(json)?;
        let groups = root
            .as_object()
            .ok_or_else(|| RecipeError::Invalid("recipe root is not an object".into()))?;
        let mut recipes = Vec::new();
        for (key, entries) in groups {
            let group = key.parse::<u16>().map_err(|_| {
                RecipeError::Invalid(format!("recipe group key '{key}' is not numeric"))
            })?;
            let entries = entries.as_array().ok_or_else(|| {
                RecipeError::Invalid(format!("recipe group '{key}' is not an array"))
            })?;
            for entry in entries {
                let map = entry
                    .as_object()
                    .ok_or_else(|| RecipeError::Invalid("recipe entry is not an object".into()))?;
                let result = result_from_json(
                    map.get("result")
                        .ok_or_else(|| RecipeError::Invalid("recipe has no result".into()))?,
                )?;
                if let Some(shape) = map.get("inShape").and_then(Value::as_array) {
                    let mut raw: Vec<Vec<Option<Ingredient>>> = Vec::with_capacity(shape.len());
                    for row in shape {
                        let row = row.as_array().ok_or_else(|| {
                            RecipeError::Invalid("inShape row is not an array".into())
                        })?;
                        let mut parsed = Vec::with_capacity(row.len());
                        for cell in row {
                            if cell.is_null() {
                                parsed.push(None);
                            } else {
                                parsed.push(Some(Ingredient::from_json(cell)?));
                            }
                        }
                        raw.push(parsed);
                    }
                    // Trim empty outer rows/columns of the recipe pattern.
                    let height = raw.len();
                    let width = raw.iter().map(Vec::len).max().unwrap_or(0);
                    let filled = |x: usize, y: usize| {
                        raw.get(y)
                            .and_then(|r| r.get(x))
                            .is_some_and(Option::is_some)
                    };
                    let (mut min_x, mut max_x, mut min_y, mut max_y) =
                        (width, 0usize, height, 0usize);
                    for y in 0..height {
                        for x in 0..width {
                            if filled(x, y) {
                                min_x = min_x.min(x);
                                max_x = max_x.max(x);
                                min_y = min_y.min(y);
                                max_y = max_y.max(y);
                            }
                        }
                    }
                    if min_x > max_x {
                        continue;
                    }
                    let mut pattern = Vec::new();
                    for y in min_y..=max_y {
                        let mut row = Vec::new();
                        for x in min_x..=max_x {
                            row.push(raw.get(y).and_then(|r| r.get(x)).copied().flatten());
                        }
                        pattern.push(row);
                    }
                    if pattern.len() > 3 || pattern.first().map_or(0, Vec::len) > 3 {
                        return Err(RecipeError::Invalid("shaped recipe larger than 3x3".into()));
                    }
                    recipes.push(Recipe::Shaped(ShapedRecipe {
                        pattern,
                        result,
                        group,
                    }));
                } else if let Some(ings) = map.get("ingredients").and_then(Value::as_array) {
                    let mut ingredients = Vec::with_capacity(ings.len());
                    for ing in ings {
                        ingredients.push(Ingredient::from_json(ing)?);
                    }
                    if ingredients.is_empty() || ingredients.len() > 9 {
                        return Err(RecipeError::Invalid(
                            "shapeless recipe has invalid ingredient count".into(),
                        ));
                    }
                    recipes.push(Recipe::Shapeless(ShapelessRecipe {
                        ingredients,
                        result,
                        group,
                    }));
                } else {
                    return Err(RecipeError::Invalid(
                        "recipe has neither inShape nor ingredients".into(),
                    ));
                }
            }
        }
        let mut by_result: HashMap<u16, Vec<usize>> = HashMap::new();
        let mut groups = HashSet::new();
        for (i, recipe) in recipes.iter().enumerate() {
            by_result.entry(recipe.result().id).or_default().push(i);
            groups.insert(recipe.group());
        }
        Ok(Self {
            recipes,
            by_result,
            group_count: groups.len(),
        })
    }

    pub fn recipes(&self) -> &[Recipe] {
        &self.recipes
    }

    pub fn len(&self) -> usize {
        self.recipes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.recipes.is_empty()
    }

    /// Number of distinct recipe group keys in the source data (218 for 1.8).
    pub fn group_count(&self) -> usize {
        self.group_count
    }

    /// Find the recipe matching a crafting grid. Shaped recipes are checked
    /// before shapeless recipes, matching vanilla's crafting order.
    pub fn find(&self, grid: &[Option<ItemStack>], width: usize, height: usize) -> Option<&Recipe> {
        self.recipes
            .iter()
            .find(|r| r.is_shaped() && r.matches(grid, width, height))
            .or_else(|| {
                self.recipes
                    .iter()
                    .find(|r| !r.is_shaped() && r.matches(grid, width, height))
            })
    }

    /// Find, consume and produce the result for a crafting grid.
    pub fn craft(
        &self,
        grid: &mut [Option<ItemStack>],
        width: usize,
        height: usize,
    ) -> Option<ItemStack> {
        // Find first, then consume, to avoid borrowing conflicts.
        let index = self
            .recipes
            .iter()
            .position(|r| r.matches(grid, width, height))?;
        let recipe = &self.recipes[index];
        recipe
            .consume(grid, width, height)
            .then(|| recipe.result().clone())
    }

    pub fn recipes_for_result(&self, item_id: u16) -> impl Iterator<Item = &Recipe> {
        self.by_result
            .get(&item_id)
            .into_iter()
            .flatten()
            .map(move |&i| &self.recipes[i])
    }

    pub fn recipes_using(&self, ingredient: Ingredient) -> Vec<&Recipe> {
        self.recipes
            .iter()
            .filter(|r| match r {
                Recipe::Shaped(s) => s.pattern.iter().flatten().flatten().any(|ing| {
                    ing.item == ingredient.item
                        && (ingredient.metadata.is_none() || ing.metadata == ingredient.metadata)
                }),
                Recipe::Shapeless(s) => s.ingredients.iter().any(|ing| {
                    ing.item == ingredient.item
                        && (ingredient.metadata.is_none() || ing.metadata == ingredient.metadata)
                }),
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Smelting and fuels
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct SmeltingRecipe {
    pub input: Ingredient,
    pub output: ItemStack,
    pub xp: f32,
}

impl SmeltingRecipe {
    fn new(
        input_item: u16,
        input_meta: Option<u8>,
        output_item: u16,
        output_meta: u16,
        count: u8,
        xp: f32,
    ) -> Self {
        Self {
            input: Ingredient::new(input_item, input_meta),
            output: ItemStack::new(output_item, count, output_meta),
            xp,
        }
    }
}

/// 1.8.9 furnace recipes. Ids match protocol 47.
pub fn smelting_recipes() -> &'static [SmeltingRecipe] {
    use std::sync::OnceLock;
    static RECIPES: OnceLock<Vec<SmeltingRecipe>> = OnceLock::new();
    RECIPES.get_or_init(|| {
        // Resolve ids by name so a data change cannot silently point at a
        // different item. These names all exist in the embedded 1.8 registry.
        let n = |name: &str| {
            item_registry()
                .id_of(name)
                .or_else(|| block_registry().id_of(name))
                .unwrap_or_else(|| panic!("smelting item '{name}' exists in registry"))
        };
        vec![
            // Ores and dusts.
            SmeltingRecipe::new(n("iron_ore"), None, n("iron_ingot"), 0, 1, 0.7),
            SmeltingRecipe::new(n("gold_ore"), None, n("gold_ingot"), 0, 1, 1.0),
            SmeltingRecipe::new(n("diamond_ore"), None, n("diamond"), 0, 1, 1.0),
            SmeltingRecipe::new(n("coal_ore"), None, n("coal"), 0, 1, 0.1),
            SmeltingRecipe::new(n("emerald_ore"), None, n("emerald"), 0, 1, 1.0),
            SmeltingRecipe::new(n("redstone_ore"), None, n("redstone"), 0, 1, 0.7),
            SmeltingRecipe::new(74, None, n("redstone"), 0, 1, 0.7), // lit redstone ore (block-only id)
            SmeltingRecipe::new(n("lapis_ore"), None, n("dye"), 4, 1, 0.2),
            SmeltingRecipe::new(n("quartz_ore"), None, n("quartz"), 0, 1, 0.2),
            SmeltingRecipe::new(n("clay_ball"), None, n("brick"), 0, 1, 0.3),
            // Blocks.
            SmeltingRecipe::new(n("cobblestone"), None, n("stone"), 0, 1, 0.1),
            SmeltingRecipe::new(n("clay"), None, n("hardened_clay"), 0, 1, 0.35),
            SmeltingRecipe::new(n("sand"), None, n("glass"), 0, 1, 0.1),
            SmeltingRecipe::new(179, None, n("glass"), 0, 1, 0.1), // red sand (block-only id)
            SmeltingRecipe::new(n("netherrack"), None, n("netherbrick"), 0, 1, 0.1),
            SmeltingRecipe::new(n("cactus"), None, n("dye"), 2, 1, 1.0),
            SmeltingRecipe::new(n("log"), None, n("coal"), 1, 1, 0.15),
            SmeltingRecipe::new(n("log2"), None, n("coal"), 1, 1, 0.15),
            // Foods.
            SmeltingRecipe::new(n("porkchop"), None, n("cooked_porkchop"), 0, 1, 0.35),
            SmeltingRecipe::new(n("fish"), Some(0), n("cooked_fish"), 0, 1, 0.35),
            SmeltingRecipe::new(n("fish"), Some(1), n("cooked_fish"), 1, 1, 0.35),
            SmeltingRecipe::new(n("beef"), None, n("cooked_beef"), 0, 1, 0.35),
            SmeltingRecipe::new(n("chicken"), None, n("cooked_chicken"), 0, 1, 0.35),
            SmeltingRecipe::new(n("potato"), None, n("baked_potato"), 0, 1, 0.35),
            SmeltingRecipe::new(n("mutton"), None, n("cooked_mutton"), 0, 1, 0.35),
            SmeltingRecipe::new(n("rabbit"), None, n("cooked_rabbit"), 0, 1, 0.35),
        ]
    })
}

pub fn smelting_for(stack: &ItemStack) -> Option<&'static SmeltingRecipe> {
    if stack.is_empty() || stack.id == 0 {
        return None;
    }
    smelting_recipes().iter().find(|r| r.input.matches(stack))
}

/// Burn duration in ticks for a furnace fuel stack.
pub fn fuel_burn_time(stack: &ItemStack) -> u32 {
    if stack.is_empty() || stack.id == 0 {
        return 0;
    }
    let name_owned = item_registry()
        .by_id(stack.id)
        .map(|d| d.name.clone())
        .or_else(|| block_registry().by_id(stack.id).map(|d| d.name.clone()));
    let Some(name_owned) = name_owned else {
        return 0;
    };
    let name = name_owned.as_str();
    let id = stack.id;
    match id {
        263 => 1600,  // coal and charcoal (metadata 1)
        173 => 16000, // block of coal
        327 => 20000, // lava bucket
        377 => 2400,  // blaze rod
        325 => 0,     // empty bucket
        333 => 1200,  // boat
        _ => {
            if name.starts_with("wooden_") {
                200
            } else if name == "planks" || name == "log" || name == "log2" {
                300
            } else if matches!(name, "sapling" | "stick" | "bowl" | "deadbush" | "wool") {
                100
            } else if name == "carpet" {
                67
            } else if name == "wooden_slab" || name == "double_wooden_slab" {
                150
            } else if matches!(
                name,
                "ladder"
                    | "fence"
                    | "fence_gate"
                    | "crafting_table"
                    | "chest"
                    | "bookshelf"
                    | "noteblock"
                    | "jukebox"
                    | "daylight_detector"
            ) || id == 146
                || name.ends_with("_stairs")
            {
                300
            } else if name == "wooden_door" {
                200
            } else {
                0
            }
        }
    }
}

/// Container item left behind after burning one fuel item (lava bucket -> bucket).
pub fn fuel_remainder(stack: &ItemStack) -> Option<ItemStack> {
    if stack.id == 327 {
        item_registry()
            .id_of("bucket")
            .map(|id| ItemStack::new(id, 1, 0))
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FurnaceTick {
    Idle,
    Burning,
    Smelted,
}

/// Furnace state machine. Tick it 20 times per second.
#[derive(Clone, Debug, Default)]
pub struct Furnace {
    pub input: Option<ItemStack>,
    pub fuel: Option<ItemStack>,
    pub output: Option<ItemStack>,
    /// Remaining burn ticks from the current fuel.
    pub burn_time: u32,
    /// Total burn ticks of the current fuel (for the flame gauge).
    pub burn_total: u32,
    /// Current smelt progress in ticks (0..=200).
    pub cook_time: u32,
    /// Ticks required per smelt (200 in vanilla).
    pub cook_total: u32,
    /// Experience stored inside the furnace, claimed when output is taken.
    pub xp_store: f32,
}

impl Furnace {
    pub const COOK_TICKS: u32 = 200;

    pub fn new() -> Self {
        Self {
            cook_total: Self::COOK_TICKS,
            ..Self::default()
        }
    }

    pub fn is_lit(&self) -> bool {
        self.burn_time > 0
    }

    /// True when the input can smelt and the output has room for the result.
    pub fn can_smelt(&self) -> bool {
        let Some(input) = self.input.as_ref().filter(|s| !s.is_empty()) else {
            return false;
        };
        let Some(recipe) = smelting_for(input) else {
            return false;
        };
        match self.output.as_ref() {
            None => true,
            Some(out) => {
                out.can_stack_with(&recipe.output)
                    && out.count as u16 + recipe.output.count as u16 <= out.max_stack_size() as u16
            }
        }
    }

    fn consume_fuel(&mut self) -> bool {
        let Some(fuel) = self.fuel.as_mut().filter(|s| !s.is_empty()) else {
            return false;
        };
        let burn = fuel_burn_time(fuel);
        if burn == 0 {
            return false;
        }
        fuel.count -= 1;
        if fuel.count == 0 {
            self.fuel = fuel_remainder(fuel);
        }
        self.burn_total = burn;
        self.burn_time = burn;
        true
    }

    /// Advance one game tick.
    pub fn tick(&mut self) -> FurnaceTick {
        if self.cook_total == 0 {
            self.cook_total = Self::COOK_TICKS;
        }
        let was_burning = self.burn_time > 0;
        if self.burn_time > 0 {
            self.burn_time -= 1;
        }

        if !self.can_smelt() {
            // Vanilla resets cook progress whenever the furnace cannot smelt.
            if self.cook_time > 0 {
                self.cook_time = 0;
            }
            return if self.burn_time > 0 || was_burning {
                FurnaceTick::Burning
            } else {
                FurnaceTick::Idle
            };
        }

        if self.burn_time == 0 && !self.consume_fuel() {
            return FurnaceTick::Idle;
        }

        if self.burn_time > 0 {
            self.cook_time += 1;
            if self.cook_time >= self.cook_total {
                self.cook_time = 0;
                self.smelt_once();
                return FurnaceTick::Smelted;
            }
            FurnaceTick::Burning
        } else {
            FurnaceTick::Idle
        }
    }

    fn smelt_once(&mut self) {
        let Some(input) = self.input.as_ref() else {
            return;
        };
        let Some(recipe) = smelting_for(input) else {
            return;
        };
        let output = recipe.output.clone();
        let xp = recipe.xp;
        // Consume one input.
        if let Some(input) = self.input.as_mut() {
            input.count -= 1;
            if input.count == 0 {
                self.input = None;
            }
        }
        // Merge output.
        match self.output.as_mut() {
            Some(out) => out.count += output.count,
            None => self.output = Some(output),
        }
        self.xp_store += xp;
    }

    /// Take the output stack, leaving stored experience until claimed with
    /// [`Furnace::take_xp`]. (Vanilla grants XP and clears the store all at once;
    /// this split makes both easy for the server to send.)
    pub fn take_output(&mut self) -> Option<ItemStack> {
        self.output.take()
    }

    /// Take all stored experience.
    pub fn take_xp(&mut self) -> f32 {
        std::mem::take(&mut self.xp_store)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(name: &str) -> u16 {
        item_registry().id_of(name).unwrap()
    }

    fn stack(name: &str, count: u8, damage: u16) -> ItemStack {
        ItemStack::new(id(name), count, damage)
    }

    fn grid_3x3(cells: [Option<ItemStack>; 9]) -> [Option<ItemStack>; 9] {
        cells
    }

    #[test]
    fn loads_every_vanilla_recipe_group() {
        let book = RecipeBook::load_vanilla().unwrap();
        assert_eq!(book.group_count(), 218);
        assert_eq!(book.len(), 1031);
        assert_eq!(book.recipes().iter().filter(|r| r.is_shaped()).count(), 818);
        assert_eq!(
            book.recipes().iter().filter(|r| !r.is_shaped()).count(),
            213
        );
        let planks = book.recipes_for_result(id("planks")).count();
        assert!(planks >= 6, "one plank recipe per log type, got {planks}");
    }

    #[test]
    fn shaped_recipe_matches_anywhere_and_mirrored() {
        let book = RecipeBook::vanilla();
        // 2x2 oak planks anywhere in a 3x3 grid -> crafting table.
        let grid = grid_3x3([
            None,
            Some(stack("planks", 1, 0)),
            Some(stack("planks", 1, 0)),
            None,
            Some(stack("planks", 1, 0)),
            Some(stack("planks", 1, 0)),
            None,
            None,
            None,
        ]);
        let recipe = book.find(&grid, 3, 3).unwrap();
        assert_eq!(recipe.result().id, id("crafting_table"));

        // Iron axe layout [[iron,iron],[iron,stick],[null,stick]] matches
        // normally and mirrored (columns swapped).
        let grid = grid_3x3([
            Some(stack("iron_ingot", 1, 0)),
            Some(stack("iron_ingot", 1, 0)),
            None,
            Some(stack("iron_ingot", 1, 0)),
            Some(stack("stick", 1, 0)),
            None,
            None,
            Some(stack("stick", 1, 0)),
            None,
        ]);
        assert_eq!(book.find(&grid, 3, 3).unwrap().result().id, id("iron_axe"));
        let mirrored = grid_3x3([
            None,
            Some(stack("iron_ingot", 1, 0)),
            Some(stack("iron_ingot", 1, 0)),
            None,
            Some(stack("stick", 1, 0)),
            Some(stack("iron_ingot", 1, 0)),
            None,
            Some(stack("stick", 1, 0)),
            None,
        ]);
        assert_eq!(
            book.find(&mirrored, 3, 3).unwrap().result().id,
            id("iron_axe")
        );

        // Torch recipe is shaped 1x2: coal over stick in a 2x2 grid.
        let grid2 = [
            Some(stack("coal", 1, 0)),
            None,
            Some(stack("stick", 1, 0)),
            None,
        ];
        let recipe = book.find(&grid2, 2, 2).unwrap();
        assert_eq!(recipe.result().id, id("torch"));
        assert_eq!(recipe.result().count, 4);
    }

    #[test]
    fn shaped_recipe_respects_metadata_and_holes() {
        let book = RecipeBook::vanilla();
        // Spruce planks (meta 1) make spruce crafting table? Actually the
        // crafting table recipe accepts any planks metadata.
        let grid = grid_3x3([
            Some(stack("planks", 1, 1)),
            Some(stack("planks", 1, 1)),
            None,
            Some(stack("planks", 1, 1)),
            Some(stack("planks", 1, 1)),
            None,
            None,
            None,
            None,
        ]);
        // Trimmed to 2x2, so it matches the crafting table recipe.
        assert_eq!(
            book.find(&grid, 3, 3).unwrap().result().id,
            id("crafting_table")
        );

        // An L-shape of planks must NOT match the 2x2 crafting table recipe
        // (it is the stick recipe: two planks vertically).
        let grid = grid_3x3([
            Some(stack("planks", 1, 0)),
            None,
            None,
            Some(stack("planks", 1, 0)),
            None,
            None,
            None,
            None,
            None,
        ]);
        let r = book.find(&grid, 3, 3).unwrap();
        assert_eq!(r.result().id, id("stick"));
        assert_eq!(r.result().count, 4);
    }

    #[test]
    fn shapeless_recipe_matches_any_arrangement() {
        let book = RecipeBook::vanilla();
        // Mushroom stew: bowl + red mushroom + brown mushroom, shapeless.
        let grid = grid_3x3([
            Some(stack("red_mushroom", 1, 0)),
            None,
            None,
            Some(stack("bowl", 1, 0)),
            None,
            Some(stack("brown_mushroom", 1, 0)),
            None,
            None,
            None,
        ]);
        let r = book.find(&grid, 3, 3).unwrap();
        assert_eq!(r.result().id, id("mushroom_stew"));
        assert!(!r.is_shaped());

        // Wrong extra item prevents the match.
        let mut bad = grid.clone();
        bad[8] = Some(stack("dirt", 1, 0));
        assert!(book.find(&bad, 3, 3).is_none());
    }

    #[test]
    fn craft_consumes_one_from_each_used_cell() {
        let book = RecipeBook::vanilla();
        let mut grid = grid_3x3([
            Some(stack("log", 3, 0)),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ]);
        let out = book.craft(&mut grid, 3, 3).unwrap();
        assert_eq!(out.id, id("planks"));
        assert_eq!(out.count, 4);
        assert_eq!(grid[0].as_ref().unwrap().count, 2);

        // Oak planks from an oak log: metadata must match (log meta 0).
        let mut grid = grid_3x3([
            Some(ItemStack::new(id("log"), 1, 1)),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ]);
        let out = book.craft(&mut grid, 3, 3).unwrap();
        assert_eq!(out.id, id("planks"));
        assert_eq!(out.damage, 1);
    }

    #[test]
    fn furnace_smelts_after_200_ticks_and_uses_fuel() {
        let mut furnace = Furnace::new();
        furnace.input = Some(stack("cobblestone", 3, 0));
        furnace.fuel = Some(stack("coal", 1, 0));
        for i in 0..199 {
            let t = furnace.tick();
            assert_eq!(t, FurnaceTick::Burning, "tick {i}");
            assert!(furnace.output.is_none());
        }
        assert_eq!(furnace.cook_time, 199);
        // The 200th tick completes the first smelt.
        assert_eq!(furnace.tick(), FurnaceTick::Smelted);
        assert_eq!(furnace.output.as_ref().unwrap().id, id("stone"));
        assert_eq!(furnace.input.as_ref().unwrap().count, 2);
        assert_eq!(furnace.fuel, None, "one coal was consumed");
        assert_eq!(furnace.take_xp(), 0.1);
    }

    #[test]
    fn furnace_handles_fuel_remainders_and_full_output() {
        let mut furnace = Furnace::new();
        furnace.input = Some(stack("sand", 1, 0));
        furnace.fuel = Some(ItemStack::new(id("lava_bucket"), 1, 0));
        for _ in 0..200 {
            furnace.tick();
        }
        assert_eq!(furnace.output.as_ref().unwrap().id, id("glass"));
        assert_eq!(furnace.fuel.as_ref().unwrap().id, id("bucket"));
        // Vanilla decrements burn time before refuelling, so the first tick
        // does not consume one of the 20000 lava-bucket burn ticks.
        assert_eq!(furnace.burn_time, 19801);

        // Output full of a different item: cannot smelt, fuel is not burnt.
        let mut furnace = Furnace::new();
        furnace.input = Some(stack("sand", 1, 0));
        furnace.fuel = Some(stack("coal", 1, 0));
        furnace.output = Some(stack("dirt", 64, 0));
        for _ in 0..50 {
            assert_ne!(furnace.tick(), FurnaceTick::Smelted);
        }
        assert_eq!(furnace.fuel.as_ref().unwrap().count, 1);
        assert_eq!(furnace.cook_time, 0);
    }

    #[test]
    fn furnace_smelting_table_and_fuels() {
        assert_eq!(
            smelting_for(&stack("iron_ore", 1, 0)).unwrap().output.id,
            id("iron_ingot")
        );
        assert_eq!(
            smelting_for(&stack("log", 1, 2)).unwrap().output.damage,
            1,
            "charcoal"
        );
        assert_eq!(
            smelting_for(&stack("fish", 1, 1)).unwrap().output.damage,
            1,
            "cooked salmon"
        );
        assert!(
            smelting_for(&stack("fish", 1, 2)).is_none(),
            "clownfish does not smelt"
        );
        assert_eq!(smelting_for(&stack("stone", 1, 0)), None);

        assert_eq!(fuel_burn_time(&stack("coal", 1, 0)), 1600);
        assert_eq!(fuel_burn_time(&stack("coal", 1, 1)), 1600);
        assert_eq!(fuel_burn_time(&stack("planks", 1, 3)), 300);
        assert_eq!(fuel_burn_time(&stack("stick", 1, 0)), 100);
        assert_eq!(fuel_burn_time(&stack("diamond_sword", 1, 0)), 0);
        assert_eq!(
            fuel_remainder(&stack("lava_bucket", 1, 0)).unwrap().id,
            id("bucket")
        );
    }
}
