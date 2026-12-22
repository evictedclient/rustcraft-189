//! Block and item texture mapping for the 1.8.9 resource layout.
//!
//! The mappings are original work derived from the public 1.8.9 resource
//! naming scheme. They refer to textures that are loaded at runtime from the
//! user's own legitimate Minecraft installation.

use rc_core::BlockState;

/// How the renderer should build geometry for a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockRenderKind {
    /// Full cube (the default).
    Cube,
    /// Two crossed, double-sided quads (plants, flowers, saplings, torches...).
    Cross,
    /// A cube with a lowered top surface and translucent/opaque liquid rendering.
    Liquid,
    /// Bottom half of a slab.
    SlabBottom,
    /// Top half of a slab.
    SlabTop,
    /// A thin horizontal layer (snow, carpets, pressure plates, redstone...).
    Thin,
}

/// Textures and geometry hints for one block state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockTextureSet {
    pub top: &'static str,
    pub bottom: &'static str,
    pub side: &'static str,
    pub kind: BlockRenderKind,
    /// If set, multiplies the texture colour (biome-style tint, encoded in sRGB).
    pub tint: Option<[f32; 3]>,
    /// If false, the tint is only applied to the top face (grass-like blocks).
    pub tint_sides: bool,
    /// Height for `Thin` blocks, in blocks.
    pub thin_height: f32,
}

impl BlockTextureSet {
    const fn cube(top: &'static str, bottom: &'static str, side: &'static str) -> Self {
        Self {
            top,
            bottom,
            side,
            kind: BlockRenderKind::Cube,
            tint: None,
            tint_sides: true,
            thin_height: 1.0,
        }
    }

    const fn all(name: &'static str) -> Self {
        Self::cube(name, name, name)
    }

    const fn tinted(mut self, tint: [f32; 3]) -> Self {
        self.tint = Some(tint);
        self
    }

    const fn top_tint(mut self, tint: [f32; 3]) -> Self {
        self.tint = Some(tint);
        self.tint_sides = false;
        self
    }

    const fn kind(mut self, kind: BlockRenderKind) -> Self {
        self.kind = kind;
        self
    }

    const fn thin(mut self, height: f32) -> Self {
        self.kind = BlockRenderKind::Thin;
        self.thin_height = height;
        self
    }
}

pub const TINT_GRASS: [f32; 3] = [0.475, 0.753, 0.353];
pub const TINT_FOLIAGE: [f32; 3] = [0.282, 0.710, 0.094];
pub const TINT_WATER: [f32; 3] = [0.247, 0.463, 0.894];
pub const TINT_LILY: [f32; 3] = [0.125, 0.502, 0.125];

const PLANKS: [&str; 6] = [
    "planks_oak",
    "planks_spruce",
    "planks_birch",
    "planks_jungle",
    "planks_acacia",
    "planks_big_oak",
];

const LOGS: [&str; 6] = ["oak", "spruce", "birch", "jungle", "acacia", "big_oak"];

fn wood_name(meta: u8) -> &'static str {
    PLANKS[(meta as usize).min(5)]
}

/// All block textures referenced by [`block_texture_set`], in stable order.
pub const BLOCK_TEXTURE_NAMES: &[&str] = &[
    "stone",
    "stone_granite",
    "stone_granite_smooth",
    "stone_diorite",
    "stone_diorite_smooth",
    "stone_andesite",
    "stone_andesite_smooth",
    "grass_top",
    "grass_side",
    "dirt",
    "dirt_podzol_top",
    "dirt_podzol_side",
    "cobblestone",
    "planks_oak",
    "planks_spruce",
    "planks_birch",
    "planks_jungle",
    "planks_acacia",
    "planks_big_oak",
    "sapling_oak",
    "sapling_spruce",
    "sapling_birch",
    "sapling_jungle",
    "sapling_acacia",
    "sapling_roofed_oak",
    "bedrock",
    "water_still",
    "lava_still",
    "sand",
    "red_sand",
    "gravel",
    "gold_ore",
    "iron_ore",
    "coal_ore",
    "log_oak",
    "log_oak_top",
    "log_spruce",
    "log_spruce_top",
    "log_birch",
    "log_birch_top",
    "log_jungle",
    "log_jungle_top",
    "log_acacia",
    "log_acacia_top",
    "log_big_oak",
    "log_big_oak_top",
    "leaves_oak",
    "leaves_spruce",
    "leaves_birch",
    "leaves_jungle",
    "leaves_acacia",
    "leaves_big_oak",
    "sponge",
    "glass",
    "glass_white",
    "glass_orange",
    "glass_magenta",
    "glass_light_blue",
    "glass_yellow",
    "glass_lime",
    "glass_pink",
    "glass_gray",
    "glass_silver",
    "glass_cyan",
    "glass_purple",
    "glass_blue",
    "glass_brown",
    "glass_green",
    "glass_red",
    "glass_black",
    "lapis_ore",
    "lapis_block",
    "furnace_top",
    "furnace_side",
    "furnace_front_off",
    "furnace_front_on",
    "dispenser_front_horizontal",
    "dispenser_front_vertical",
    "dropper_front_horizontal",
    "sandstone_top",
    "sandstone_bottom",
    "sandstone_normal",
    "sandstone_carved",
    "sandstone_smooth",
    "noteblock",
    "bed_feet_top",
    "bed_feet_side",
    "rail_golden",
    "rail_golden_powered",
    "rail_detector",
    "rail_detector_powered",
    "rail_normal",
    "rail_normal_turned",
    "rail_activator",
    "rail_activator_powered",
    "piston_top_sticky",
    "piston_top_normal",
    "piston_bottom",
    "piston_side",
    "piston_inner",
    "web",
    "tallgrass",
    "deadbush",
    "wool_colored_white",
    "wool_colored_orange",
    "wool_colored_magenta",
    "wool_colored_light_blue",
    "wool_colored_yellow",
    "wool_colored_lime",
    "wool_colored_pink",
    "wool_colored_gray",
    "wool_colored_silver",
    "wool_colored_cyan",
    "wool_colored_purple",
    "wool_colored_blue",
    "wool_colored_brown",
    "wool_colored_green",
    "wool_colored_red",
    "wool_colored_black",
    "flower_dandelion",
    "flower_rose",
    "flower_blue_orchid",
    "flower_allium",
    "flower_houstonia",
    "flower_tulip_red",
    "flower_tulip_orange",
    "flower_tulip_white",
    "flower_tulip_pink",
    "flower_oxeye_daisy",
    "mushroom_brown",
    "mushroom_red",
    "gold_block",
    "iron_block",
    "stone_slab_top",
    "stone_slab_side",
    "brick",
    "tnt_top",
    "tnt_side",
    "tnt_bottom",
    "bookshelf",
    "cobblestone_mossy",
    "obsidian",
    "torch_on",
    "fire_layer_0",
    "mob_spawner",
    "redstone_dust_line",
    "redstone_dust_cross",
    "diamond_ore",
    "diamond_block",
    "crafting_table_top",
    "crafting_table_side",
    "wheat_stage_7",
    "farmland_dry",
    "farmland_wet",
    "door_wood_lower",
    "door_iron_lower",
    "ladder",
    "lever",
    "redstone_ore",
    "redstone_torch_off",
    "redstone_torch_on",
    "snow",
    "ice",
    "cactus_top",
    "cactus_side",
    "cactus_bottom",
    "clay",
    "reeds",
    "jukebox_side",
    "jukebox_top",
    "pumpkin_top",
    "pumpkin_side",
    "pumpkin_face_off",
    "pumpkin_face_on",
    "netherrack",
    "soul_sand",
    "glowstone",
    "portal",
    "cake_top",
    "cake_side",
    "cake_bottom",
    "repeater_off",
    "repeater_on",
    "trapdoor",
    "stonebrick",
    "stonebrick_mossy",
    "stonebrick_cracked",
    "stonebrick_carved",
    "mushroom_block_skin_brown",
    "mushroom_block_skin_red",
    "mushroom_block_inside",
    "iron_bars",
    "melon_top",
    "melon_side",
    "pumpkin_stem_connected",
    "melon_stem_connected",
    "vine",
    "mycelium_top",
    "mycelium_side",
    "waterlily",
    "nether_brick",
    "nether_wart_stage_2",
    "enchanting_table_top",
    "enchanting_table_side",
    "enchanting_table_bottom",
    "brewing_stand_base",
    "cauldron_top",
    "cauldron_side",
    "cauldron_bottom",
    "endframe_top",
    "endframe_side",
    "endframe_eye",
    "end_stone",
    "dragon_egg",
    "redstone_lamp_off",
    "redstone_lamp_on",
    "cocoa_stage_2",
    "trip_wire_source",
    "trip_wire",
    "emerald_ore",
    "emerald_block",
    "command_block",
    "beacon",
    "flower_pot",
    "carrots_stage_3",
    "potatoes_stage_3",
    "anvil_base",
    "anvil_top_damaged_0",
    "comparator_off",
    "comparator_on",
    "daylight_detector_top",
    "daylight_detector_inverted_top",
    "daylight_detector_side",
    "redstone_block",
    "quartz_ore",
    "hopper_top",
    "hopper_outside",
    "quartz_block_top",
    "quartz_block_side",
    "quartz_block_bottom",
    "quartz_block_chiseled",
    "quartz_block_chiseled_top",
    "quartz_block_lines",
    "quartz_block_lines_top",
    "hardened_clay",
    "hardened_clay_stained_white",
    "hardened_clay_stained_orange",
    "hardened_clay_stained_magenta",
    "hardened_clay_stained_light_blue",
    "hardened_clay_stained_yellow",
    "hardened_clay_stained_lime",
    "hardened_clay_stained_pink",
    "hardened_clay_stained_gray",
    "hardened_clay_stained_silver",
    "hardened_clay_stained_cyan",
    "hardened_clay_stained_purple",
    "hardened_clay_stained_blue",
    "hardened_clay_stained_brown",
    "hardened_clay_stained_green",
    "hardened_clay_stained_red",
    "hardened_clay_stained_black",
    "slime",
    "iron_trapdoor",
    "prismarine_rough",
    "prismarine_bricks",
    "prismarine_dark",
    "sea_lantern",
    "hay_block_side",
    "hay_block_top",
    "coal_block",
    "ice_packed",
    "double_plant_sunflower_front",
    "double_plant_syringa_top",
    "double_plant_grass_top",
    "double_plant_fern_top",
    "double_plant_rose_top",
    "double_plant_paeonia_top",
    "red_sandstone_top",
    "red_sandstone_bottom",
    "red_sandstone_normal",
    "red_sandstone_carved",
    "red_sandstone_smooth",
    "door_spruce_lower",
    "door_birch_lower",
    "door_jungle_lower",
    "door_acacia_lower",
    "door_dark_oak_lower",
];

/// Texture and geometry hint for a 1.8.9 block state.
pub fn block_texture_set(state: BlockState) -> BlockTextureSet {
    use BlockRenderKind::*;
    let id = state.id();
    let meta = state.meta();
    let t = |top, bottom, side| BlockTextureSet::cube(top, bottom, side);
    let a = BlockTextureSet::all;
    match id {
        0 => a("stone"),
        1 => match meta {
            1 => a("stone_granite"),
            2 => a("stone_granite_smooth"),
            3 => a("stone_diorite"),
            4 => a("stone_diorite_smooth"),
            5 => a("stone_andesite"),
            6 => a("stone_andesite_smooth"),
            _ => a("stone"),
        },
        2 => t("grass_top", "dirt", "grass_side").top_tint(TINT_GRASS),
        3 => {
            if meta == 2 {
                t("dirt_podzol_top", "dirt", "dirt_podzol_side")
            } else if meta == 1 {
                // Coarse dirt shares the dirt texture in 1.8.
                a("dirt")
            } else {
                a("dirt")
            }
        }
        4 => a("cobblestone"),
        5 => a(PLANKS[(meta as usize).min(5)]),
        6 => a(match meta {
            1 => "sapling_spruce",
            2 => "sapling_birch",
            3 => "sapling_jungle",
            4 => "sapling_acacia",
            5 => "sapling_roofed_oak",
            _ => "sapling_oak",
        })
        .kind(Cross),
        7 => a("bedrock"),
        8 | 9 => a("water_still").kind(Liquid).tinted(TINT_WATER),
        10 | 11 => a("lava_still").kind(Liquid),
        12 => a(if meta == 1 { "red_sand" } else { "sand" }),
        13 => a("gravel"),
        14 => a("gold_ore"),
        15 => a("iron_ore"),
        16 => a("coal_ore"),
        17 => {
            let log = LOGS[(meta as usize).min(3)];
            let side = match log {
                "oak" => "log_oak",
                "spruce" => "log_spruce",
                "birch" => "log_birch",
                _ => "log_jungle",
            };
            let top = match meta & 3 {
                0 => "log_oak_top",
                1 => "log_spruce_top",
                2 => "log_birch_top",
                _ => "log_jungle_top",
            };
            t(top, top, side)
        }
        18 => t("leaves_oak", "leaves_oak", "leaves_oak").tinted(TINT_FOLIAGE),
        19 => a("sponge"),
        20 => a("glass"),
        21 => a("lapis_ore"),
        22 => a("lapis_block"),
        23 => t("furnace_top", "furnace_top", "dispenser_front_horizontal"),
        24 => match meta {
            1 => a("sandstone_carved"),
            2 => a("sandstone_smooth"),
            _ => t("sandstone_top", "sandstone_bottom", "sandstone_normal"),
        },
        25 => a("noteblock"),
        26 => t("bed_feet_top", "planks_oak", "bed_feet_side"),
        27 => a(if meta & 8 != 0 {
            "rail_golden_powered"
        } else {
            "rail_golden"
        })
        .thin(0.125),
        28 => a(if meta & 8 != 0 {
            "rail_detector_powered"
        } else {
            "rail_detector"
        })
        .thin(0.125),
        29 => t("piston_top_sticky", "piston_bottom", "piston_side"),
        30 => a("web").kind(Cross),
        31 => a("tallgrass").kind(Cross).tinted(TINT_GRASS),
        32 => a("deadbush").kind(Cross),
        33 => t("piston_top_normal", "piston_bottom", "piston_side"),
        34 => a("piston_top_normal"),
        35 => a(match meta {
            0 => "wool_colored_white",
            1 => "wool_colored_orange",
            2 => "wool_colored_magenta",
            3 => "wool_colored_light_blue",
            4 => "wool_colored_yellow",
            5 => "wool_colored_lime",
            6 => "wool_colored_pink",
            7 => "wool_colored_gray",
            8 => "wool_colored_silver",
            9 => "wool_colored_cyan",
            10 => "wool_colored_purple",
            11 => "wool_colored_blue",
            12 => "wool_colored_brown",
            13 => "wool_colored_green",
            14 => "wool_colored_red",
            _ => "wool_colored_black",
        }),
        36 => a("piston_inner"),
        37 => a("flower_dandelion").kind(Cross),
        38 => a(match meta {
            1 => "flower_blue_orchid",
            2 => "flower_allium",
            3 => "flower_houstonia",
            4 => "flower_tulip_red",
            5 => "flower_tulip_orange",
            6 => "flower_tulip_white",
            7 => "flower_tulip_pink",
            8 => "flower_oxeye_daisy",
            _ => "flower_rose",
        })
        .kind(Cross),
        39 => a("mushroom_brown").kind(Cross),
        40 => a("mushroom_red").kind(Cross),
        41 => a("gold_block"),
        42 => a("iron_block"),
        43 => match meta {
            1 => t("sandstone_top", "sandstone_bottom", "sandstone_normal"),
            2 => a("planks_oak"),
            3 => a("cobblestone"),
            4 => a("brick"),
            5 => a("stonebrick"),
            6 => a("nether_brick"),
            7 => t(
                "quartz_block_top",
                "quartz_block_bottom",
                "quartz_block_side",
            ),
            _ => t("stone_slab_top", "stone_slab_top", "stone_slab_side"),
        },
        44 => {
            let mut set = match meta & 7 {
                1 => t("sandstone_top", "sandstone_bottom", "sandstone_normal"),
                2 => a("planks_oak"),
                3 => a("cobblestone"),
                4 => a("brick"),
                5 => a("stonebrick"),
                6 => a("nether_brick"),
                7 => t(
                    "quartz_block_top",
                    "quartz_block_bottom",
                    "quartz_block_side",
                ),
                _ => t("stone_slab_top", "stone_slab_top", "stone_slab_side"),
            };
            set.kind = if meta & 8 != 0 { SlabTop } else { SlabBottom };
            set
        }
        45 => a("brick"),
        46 => t("tnt_top", "tnt_bottom", "tnt_side"),
        47 => a("bookshelf"),
        48 => a("cobblestone_mossy"),
        49 => a("obsidian"),
        50 => a("torch_on").kind(Cross),
        51 => a("fire_layer_0").kind(Cross),
        52 => a("mob_spawner"),
        53 => a("planks_oak"),
        54 => t("planks_oak", "planks_oak", "planks_oak"),
        55 => a("redstone_dust_line").thin(0.0625),
        56 => a("diamond_ore"),
        57 => a("diamond_block"),
        58 => t("crafting_table_top", "planks_oak", "crafting_table_side"),
        59 => a("wheat_stage_7").kind(Cross),
        60 => t(
            if meta > 0 {
                "farmland_wet"
            } else {
                "farmland_dry"
            },
            "dirt",
            "dirt",
        ),
        61 => t("furnace_top", "furnace_top", "furnace_side"),
        62 => t("furnace_top", "furnace_top", "furnace_front_on"),
        63 => a("planks_oak"),
        64 => a("door_wood_lower").kind(Cross),
        65 => a("ladder").kind(Cross),
        66 => a(if matches!(meta & 7, 6..=9) {
            "rail_normal_turned"
        } else {
            "rail_normal"
        })
        .thin(0.125),
        67 => a("cobblestone"),
        68 => a("planks_oak"),
        69 => a("lever").kind(Cross),
        70 => a("stone").thin(0.125),
        71 => a("door_iron_lower").kind(Cross),
        72 => a("planks_oak").thin(0.125),
        73 => a("redstone_ore"),
        74 => a("redstone_ore"),
        75 => a("redstone_torch_off").kind(Cross),
        76 => a("redstone_torch_on").kind(Cross),
        77 => a("stone").thin(0.125),
        78 => a("snow").thin(0.125),
        79 => a("ice"),
        80 => a("snow"),
        81 => t("cactus_top", "cactus_bottom", "cactus_side"),
        82 => a("clay"),
        83 => a("reeds").kind(Cross),
        84 => t("jukebox_top", "noteblock", "jukebox_side"),
        85 => a("planks_oak"),
        86 => t("pumpkin_top", "pumpkin_top", "pumpkin_side"),
        87 => a("netherrack"),
        88 => a("soul_sand"),
        89 => a("glowstone"),
        90 => a("portal"),
        91 => t("pumpkin_top", "pumpkin_top", "pumpkin_face_on"),
        92 => t("cake_top", "cake_bottom", "cake_side"),
        93 => a("repeater_off").thin(0.125),
        94 => a("repeater_on").thin(0.125),
        95 => match meta & 15 {
            0 => a("glass_white"),
            1 => a("glass_orange"),
            2 => a("glass_magenta"),
            3 => a("glass_light_blue"),
            4 => a("glass_yellow"),
            5 => a("glass_lime"),
            6 => a("glass_pink"),
            7 => a("glass_gray"),
            8 => a("glass_silver"),
            9 => a("glass_cyan"),
            10 => a("glass_purple"),
            11 => a("glass_blue"),
            12 => a("glass_brown"),
            13 => a("glass_green"),
            14 => a("glass_red"),
            _ => a("glass_black"),
        },
        96 => a("trapdoor"),
        97 => a("stone"),
        98 => a(match meta {
            1 => "stonebrick_mossy",
            2 => "stonebrick_cracked",
            3 => "stonebrick_carved",
            _ => "stonebrick",
        }),
        99 => t(
            "mushroom_block_skin_brown",
            "mushroom_block_inside",
            "mushroom_block_skin_brown",
        ),
        100 => t(
            "mushroom_block_skin_red",
            "mushroom_block_inside",
            "mushroom_block_skin_red",
        ),
        101 => a("iron_bars"),
        102 => a("glass"),
        103 => t("melon_top", "melon_top", "melon_side"),
        104 => a("pumpkin_stem_connected").kind(Cross),
        105 => a("melon_stem_connected").kind(Cross),
        106 => a("vine").kind(Cross).tinted(TINT_FOLIAGE),
        107 => a("planks_oak"),
        108 => a("brick"),
        109 => a("stonebrick"),
        110 => t("mycelium_top", "dirt", "mycelium_side"),
        111 => a("waterlily").thin(0.0625).tinted(TINT_LILY),
        112 => a("nether_brick"),
        113 => a("nether_brick"),
        114 => a("nether_brick"),
        115 => a("nether_wart_stage_2").kind(Cross),
        116 => t(
            "enchanting_table_top",
            "enchanting_table_bottom",
            "enchanting_table_side",
        ),
        117 => a("brewing_stand_base").kind(Cross),
        118 => t("cauldron_top", "cauldron_bottom", "cauldron_side"),
        119 => a("portal"),
        120 => {
            let side = if meta & 4 != 0 {
                "endframe_eye"
            } else {
                "endframe_side"
            };
            t("endframe_top", "end_stone", side)
        }
        121 => a("end_stone"),
        122 => a("dragon_egg"),
        123 => a("redstone_lamp_off"),
        124 => a("redstone_lamp_on"),
        125 => a(wood_name(meta)),
        126 => {
            let mut set = a(wood_name(meta & 7));
            set.kind = if meta & 8 != 0 { SlabTop } else { SlabBottom };
            set
        }
        127 => a("cocoa_stage_2").kind(Cross),
        128 => t("sandstone_top", "sandstone_bottom", "sandstone_normal"),
        129 => a("emerald_ore"),
        130 => t("obsidian", "obsidian", "obsidian"),
        131 => a("trip_wire_source").kind(Cross),
        132 => a("trip_wire").thin(0.0625),
        133 => a("emerald_block"),
        134 => a("planks_spruce"),
        135 => a("planks_birch"),
        136 => a("planks_jungle"),
        137 => a("command_block"),
        138 => a("beacon"),
        139 => a("cobblestone"),
        140 => a("flower_pot").kind(Cross),
        141 => a("carrots_stage_3").kind(Cross),
        142 => a("potatoes_stage_3").kind(Cross),
        143 => a("planks_oak").thin(0.125),
        144 => a("stone"),
        145 => t("anvil_top_damaged_0", "anvil_base", "anvil_base"),
        146 => t("planks_oak", "planks_oak", "planks_oak"),
        147 => a("gold_block").thin(0.0625),
        148 => a("iron_block").thin(0.0625),
        149 => a("comparator_off").thin(0.125),
        150 => a("comparator_on").thin(0.125),
        151 => t("daylight_detector_top", "stone", "daylight_detector_side"),
        152 => a("redstone_block"),
        153 => a("quartz_ore"),
        154 => t("hopper_top", "hopper_outside", "hopper_outside"),
        155 => match meta {
            1 => t(
                "quartz_block_chiseled_top",
                "quartz_block_chiseled_top",
                "quartz_block_chiseled",
            ),
            2 => t(
                "quartz_block_lines_top",
                "quartz_block_lines_top",
                "quartz_block_lines",
            ),
            _ => t(
                "quartz_block_top",
                "quartz_block_bottom",
                "quartz_block_side",
            ),
        },
        156 => t(
            "quartz_block_top",
            "quartz_block_bottom",
            "quartz_block_side",
        ),
        157 => a(if meta & 8 != 0 {
            "rail_activator_powered"
        } else {
            "rail_activator"
        })
        .thin(0.125),
        158 => a("dropper_front_horizontal"),
        159 => a(match meta & 15 {
            0 => "hardened_clay_stained_white",
            1 => "hardened_clay_stained_orange",
            2 => "hardened_clay_stained_magenta",
            3 => "hardened_clay_stained_light_blue",
            4 => "hardened_clay_stained_yellow",
            5 => "hardened_clay_stained_lime",
            6 => "hardened_clay_stained_pink",
            7 => "hardened_clay_stained_gray",
            8 => "hardened_clay_stained_silver",
            9 => "hardened_clay_stained_cyan",
            10 => "hardened_clay_stained_purple",
            11 => "hardened_clay_stained_blue",
            12 => "hardened_clay_stained_brown",
            13 => "hardened_clay_stained_green",
            14 => "hardened_clay_stained_red",
            _ => "hardened_clay_stained_black",
        }),
        160 => a("glass"),
        161 => a(match meta & 1 {
            0 => "leaves_acacia",
            _ => "leaves_big_oak",
        })
        .tinted(TINT_FOLIAGE),
        162 => {
            if meta & 1 == 0 {
                t("log_acacia_top", "log_acacia_top", "log_acacia")
            } else {
                t("log_big_oak_top", "log_big_oak_top", "log_big_oak")
            }
        }
        163 => a("planks_acacia"),
        164 => a("planks_big_oak"),
        165 => a("slime"),
        166 => a("glass"),
        167 => a("iron_trapdoor"),
        168 => a(match meta {
            1 => "prismarine_bricks",
            2 => "prismarine_dark",
            _ => "prismarine_rough",
        }),
        169 => a("sea_lantern"),
        170 => t("hay_block_top", "hay_block_top", "hay_block_side"),
        171 => a(wool_name(meta)).thin(0.0625),
        172 => a("hardened_clay"),
        173 => a("coal_block"),
        174 => a("ice_packed"),
        175 => a(match meta {
            1 => "double_plant_syringa_top",
            2 => "double_plant_grass_top",
            3 => "double_plant_fern_top",
            4 => "double_plant_rose_top",
            5 => "double_plant_paeonia_top",
            _ => "double_plant_sunflower_front",
        })
        .kind(Cross),
        176 | 177 => a("planks_oak"),
        178 => t(
            "daylight_detector_inverted_top",
            "stone",
            "daylight_detector_side",
        ),
        179 => match meta {
            1 => a("red_sandstone_carved"),
            2 => a("red_sandstone_smooth"),
            _ => t(
                "red_sandstone_top",
                "red_sandstone_bottom",
                "red_sandstone_normal",
            ),
        },
        180 => t(
            "red_sandstone_top",
            "red_sandstone_bottom",
            "red_sandstone_normal",
        ),
        181 => t(
            "red_sandstone_top",
            "red_sandstone_bottom",
            "red_sandstone_normal",
        ),
        182 => {
            let mut set = t(
                "red_sandstone_top",
                "red_sandstone_bottom",
                "red_sandstone_normal",
            );
            set.kind = if meta & 8 != 0 { SlabTop } else { SlabBottom };
            set
        }
        183 => a("planks_spruce"),
        184 => a("planks_birch"),
        185 => a("planks_jungle"),
        186 => a("planks_big_oak"),
        187 => a("planks_acacia"),
        188 => a("planks_spruce"),
        189 => a("planks_birch"),
        190 => a("planks_jungle"),
        191 => a("planks_big_oak"),
        192 => a("planks_acacia"),
        193 => a("door_spruce_lower").kind(Cross),
        194 => a("door_birch_lower").kind(Cross),
        195 => a("door_jungle_lower").kind(Cross),
        196 => a("door_acacia_lower").kind(Cross),
        197 => a("door_dark_oak_lower").kind(Cross),
        _ => a("stone"),
    }
}

fn wool_name(meta: u8) -> &'static str {
    match meta & 15 {
        0 => "wool_colored_white",
        1 => "wool_colored_orange",
        2 => "wool_colored_magenta",
        3 => "wool_colored_light_blue",
        4 => "wool_colored_yellow",
        5 => "wool_colored_lime",
        6 => "wool_colored_pink",
        7 => "wool_colored_gray",
        8 => "wool_colored_silver",
        9 => "wool_colored_cyan",
        10 => "wool_colored_purple",
        11 => "wool_colored_blue",
        12 => "wool_colored_brown",
        13 => "wool_colored_green",
        14 => "wool_colored_red",
        _ => "wool_colored_black",
    }
}

/// Preferred inventory icon texture name for an item id + damage value.
///
/// Block items reuse the side texture of their block; tools and materials use
/// the matching `textures/items/<name>.png` file.
pub fn item_texture_name(item_id: u16, meta: u8) -> Option<String> {
    let items = rc_core::item_registry();
    let item = items.by_id(item_id)?;
    if let Some(block_id) = items.block_for_item(item_id) {
        let set = block_texture_set(BlockState::new(block_id, meta));
        return Some(set.side.to_string());
    }
    // Special-case names whose 1.8 icon file differs from the registry name.
    let name = match item.name.as_str() {
        "red_flower" => Some("flower_rose".to_string()),
        "yellow_flower" => Some("flower_dandelion".to_string()),
        "tallgrass" => Some("tallgrass".to_string()),
        "reeds" => Some("reeds".to_string()),
        "netherbrick" => Some("nether_brick".to_string()),
        "potion" | "potion_splash" => None,
        other => Some(other.to_string()),
    }?;
    Some(name)
}

/// True if a texture name is a block texture (not an item sprite).
pub fn is_block_texture(name: &str) -> bool {
    BLOCK_TEXTURE_NAMES.contains(&name)
}
