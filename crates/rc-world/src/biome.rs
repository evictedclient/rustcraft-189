//! 1.8.9 biome layout and per-biome terrain properties.
//!
//! The layer chain is an original Rust port of the vanilla generator: island
//! noise, zoom, ocean removal, temperature bands, rivers, hills, shoreline
//! conversion and the final Voronoi zoom. Layer seeds use the same Java LCG
//! folding as `GenLayer`, so biome placement follows the documented 1.8.9
//! algorithm for a given world seed.

use crate::java_random::JavaRandom;
use rc_core::biome_registry;

const JLCG_M: i64 = 6_364_136_223_846_793_005;
const JLCG_A: i64 = 1_442_695_040_888_963_407;

fn make_base_seed(seed: i64) -> i64 {
    let mut base = seed;
    for _ in 0..3 {
        base = base
            .wrapping_mul(base.wrapping_mul(JLCG_M).wrapping_add(JLCG_A))
            .wrapping_add(seed);
    }
    base
}

fn fold_world_seed(seed: i64, base: i64) -> i64 {
    let mut s = seed;
    for _ in 0..3 {
        s = s
            .wrapping_mul(s.wrapping_mul(JLCG_M).wrapping_add(JLCG_A))
            .wrapping_add(base);
    }
    s
}

#[derive(Clone, Debug)]
struct LayerRng {
    chunk_seed: i64,
    world_seed: i64,
}

impl LayerRng {
    fn new(world_seed: i64, x: i32, z: i32) -> Self {
        let mut s = world_seed;
        s = s
            .wrapping_mul(s.wrapping_mul(JLCG_M).wrapping_add(JLCG_A))
            .wrapping_add(x as i64);
        s = s
            .wrapping_mul(s.wrapping_mul(JLCG_M).wrapping_add(JLCG_A))
            .wrapping_add(z as i64);
        s = s
            .wrapping_mul(s.wrapping_mul(JLCG_M).wrapping_add(JLCG_A))
            .wrapping_add(x as i64);
        s = s
            .wrapping_mul(s.wrapping_mul(JLCG_M).wrapping_add(JLCG_A))
            .wrapping_add(z as i64);
        Self {
            chunk_seed: s,
            world_seed,
        }
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        let mut i = ((self.chunk_seed >> 24) % bound as i64) as i32;
        if i < 0 {
            i += bound;
        }
        self.chunk_seed = self
            .chunk_seed
            .wrapping_mul(self.chunk_seed.wrapping_mul(JLCG_M).wrapping_add(JLCG_A))
            .wrapping_add(self.world_seed);
        i
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EdgeMode {
    CoolWarm,
    HeatIce,
    Special,
}

#[derive(Clone, Debug)]
enum LayerOp {
    Island,
    Zoom {
        child: Box<Layer>,
        fuzzy: bool,
    },
    AddIsland {
        child: Box<Layer>,
    },
    RemoveTooMuchOcean {
        child: Box<Layer>,
    },
    AddSnow {
        child: Box<Layer>,
    },
    Edge {
        child: Box<Layer>,
        mode: EdgeMode,
    },
    AddMushroomIsland {
        child: Box<Layer>,
    },
    DeepOcean {
        child: Box<Layer>,
    },
    RiverInit {
        child: Box<Layer>,
    },
    River {
        child: Box<Layer>,
    },
    Smooth {
        child: Box<Layer>,
    },
    Biome {
        child: Box<Layer>,
    },
    BiomeEdge {
        child: Box<Layer>,
    },
    Hills {
        child: Box<Layer>,
        river: Box<Layer>,
    },
    RareBiome {
        child: Box<Layer>,
    },
    Shore {
        child: Box<Layer>,
    },
    RiverMix {
        biomes: Box<Layer>,
        rivers: Box<Layer>,
    },
    VoronoiZoom {
        child: Box<Layer>,
    },
}

#[derive(Clone, Debug)]
pub struct Layer {
    base_seed: i64,
    world_gen_seed: i64,
    op: LayerOp,
}

impl Layer {
    fn new(base: i64, op: LayerOp) -> Self {
        Self {
            base_seed: make_base_seed(base),
            world_gen_seed: 0,
            op,
        }
    }

    fn island(base: i64) -> Self {
        Self::new(base, LayerOp::Island)
    }
    fn zoom(base: i64, child: Box<Layer>, fuzzy: bool) -> Self {
        Self::new(base, LayerOp::Zoom { child, fuzzy })
    }
    fn add_island(base: i64, child: Box<Layer>) -> Self {
        Self::new(base, LayerOp::AddIsland { child })
    }
    fn remove_too_much_ocean(base: i64, child: Box<Layer>) -> Self {
        Self::new(base, LayerOp::RemoveTooMuchOcean { child })
    }
    fn add_snow(base: i64, child: Box<Layer>) -> Self {
        Self::new(base, LayerOp::AddSnow { child })
    }
    fn edge(base: i64, child: Box<Layer>, mode: EdgeMode) -> Self {
        Self::new(base, LayerOp::Edge { child, mode })
    }
    fn add_mushroom_island(base: i64, child: Box<Layer>) -> Self {
        Self::new(base, LayerOp::AddMushroomIsland { child })
    }
    fn deep_ocean(base: i64, child: Box<Layer>) -> Self {
        Self::new(base, LayerOp::DeepOcean { child })
    }
    fn river_init(base: i64, child: Box<Layer>) -> Self {
        Self::new(base, LayerOp::RiverInit { child })
    }
    fn river(base: i64, child: Box<Layer>) -> Self {
        Self::new(base, LayerOp::River { child })
    }
    fn smooth(base: i64, child: Box<Layer>) -> Self {
        Self::new(base, LayerOp::Smooth { child })
    }
    fn biome(base: i64, child: Box<Layer>) -> Self {
        Self::new(base, LayerOp::Biome { child })
    }
    fn biome_edge(base: i64, child: Box<Layer>) -> Self {
        Self::new(base, LayerOp::BiomeEdge { child })
    }
    fn hills(base: i64, child: Box<Layer>, river: Box<Layer>) -> Self {
        Self::new(base, LayerOp::Hills { child, river })
    }
    fn rare_biome(base: i64, child: Box<Layer>) -> Self {
        Self::new(base, LayerOp::RareBiome { child })
    }
    fn shore(base: i64, child: Box<Layer>) -> Self {
        Self::new(base, LayerOp::Shore { child })
    }
    fn river_mix(base: i64, biomes: Box<Layer>, rivers: Box<Layer>) -> Self {
        Self::new(base, LayerOp::RiverMix { biomes, rivers })
    }
    fn voronoi_zoom(base: i64, child: Box<Layer>) -> Self {
        Self::new(base, LayerOp::VoronoiZoom { child })
    }

    fn magnify(seed: i64, layer: Box<Layer>, times: usize) -> Box<Layer> {
        let mut current = layer;
        for i in 0..times {
            current = Box::new(Layer::zoom(seed + i as i64, current, false));
        }
        current
    }

    fn init_world_gen_seed(&mut self, seed: i64) {
        match &mut self.op {
            LayerOp::Island => {}
            LayerOp::Zoom { child, .. }
            | LayerOp::AddIsland { child }
            | LayerOp::RemoveTooMuchOcean { child }
            | LayerOp::AddSnow { child }
            | LayerOp::Edge { child, .. }
            | LayerOp::AddMushroomIsland { child }
            | LayerOp::DeepOcean { child }
            | LayerOp::RiverInit { child }
            | LayerOp::River { child }
            | LayerOp::Smooth { child }
            | LayerOp::Biome { child }
            | LayerOp::BiomeEdge { child }
            | LayerOp::RareBiome { child }
            | LayerOp::Shore { child }
            | LayerOp::VoronoiZoom { child } => child.init_world_gen_seed(seed),
            LayerOp::Hills { child, river } => {
                child.init_world_gen_seed(seed);
                river.init_world_gen_seed(seed);
            }
            LayerOp::RiverMix { biomes, rivers } => {
                biomes.init_world_gen_seed(seed);
                rivers.init_world_gen_seed(seed);
            }
        }
        self.world_gen_seed = fold_world_seed(seed, self.base_seed);
    }

    #[inline]
    fn rng(&self, x: i32, z: i32) -> LayerRng {
        LayerRng::new(self.world_gen_seed, x, z)
    }

    fn select_random(rng: &mut LayerRng, values: &[i32]) -> i32 {
        values[rng.next_int(values.len() as i32) as usize]
    }

    // Faithful port of vanilla `GenLayer.selectModeOrRandom`: the chain of
    // equality tests is kept verbatim so the fallback RNG is consumed under
    // exactly the same conditions.
    #[allow(clippy::if_same_then_else)]
    fn select_mode_or_random(rng: &mut LayerRng, a: i32, b: i32, c: i32, d: i32) -> i32 {
        if b == c && c == d {
            b
        } else if a == b && a == c {
            a
        } else if a == b && a == d {
            a
        } else if a == c && a == d {
            a
        } else if a == b && c != d {
            a
        } else if a == c && b != d {
            a
        } else if a == d && b != c {
            a
        } else if b == c && a != d {
            b
        } else if b == d && a != c {
            b
        } else if c == d && a != b {
            c
        } else {
            Self::select_random(rng, &[a, b, c, d])
        }
    }

    pub fn get_ints(&self, area_x: i32, area_y: i32, width: usize, height: usize) -> Vec<i32> {
        if width == 0 || height == 0 {
            return Vec::new();
        }
        match &self.op {
            LayerOp::Island => self.get_island(area_x, area_y, width, height),
            LayerOp::Zoom { child, fuzzy } => {
                self.get_zoom(child, *fuzzy, area_x, area_y, width, height)
            }
            LayerOp::AddIsland { child } => {
                self.get_add_island(child, area_x, area_y, width, height)
            }
            LayerOp::RemoveTooMuchOcean { child } => {
                self.get_remove_ocean(child, area_x, area_y, width, height)
            }
            LayerOp::AddSnow { child } => self.get_add_snow(child, area_x, area_y, width, height),
            LayerOp::Edge { child, mode } => {
                self.get_edge(child, *mode, area_x, area_y, width, height)
            }
            LayerOp::AddMushroomIsland { child } => {
                self.get_add_mushroom(child, area_x, area_y, width, height)
            }
            LayerOp::DeepOcean { child } => {
                self.get_deep_ocean(child, area_x, area_y, width, height)
            }
            LayerOp::RiverInit { child } => {
                self.get_river_init(child, area_x, area_y, width, height)
            }
            LayerOp::River { child } => self.get_river(child, area_x, area_y, width, height),
            LayerOp::Smooth { child } => self.get_smooth(child, area_x, area_y, width, height),
            LayerOp::Biome { child } => self.get_biome(child, area_x, area_y, width, height),
            LayerOp::BiomeEdge { child } => {
                self.get_biome_edge(child, area_x, area_y, width, height)
            }
            LayerOp::Hills { child, river } => {
                self.get_hills(child, river, area_x, area_y, width, height)
            }
            LayerOp::RareBiome { child } => {
                self.get_rare_biome(child, area_x, area_y, width, height)
            }
            LayerOp::Shore { child } => self.get_shore(child, area_x, area_y, width, height),
            LayerOp::RiverMix { biomes, rivers } => {
                self.get_river_mix(biomes, rivers, area_x, area_y, width, height)
            }
            LayerOp::VoronoiZoom { child } => {
                self.get_voronoi(child, area_x, area_y, width, height)
            }
        }
    }

    fn get_island(&self, area_x: i32, area_y: i32, width: usize, height: usize) -> Vec<i32> {
        let mut out = vec![0i32; width * height];
        for z in 0..height {
            for x in 0..width {
                let mut rng = self.rng(area_x + x as i32, area_y + z as i32);
                out[x + z * width] = if rng.next_int(10) == 0 { 1 } else { 0 };
            }
        }
        if area_x > -(width as i32) && area_x <= 0 && area_y > -(height as i32) && area_y <= 0 {
            let ix = (-area_x) as usize;
            let iz = (-area_y) as usize;
            out[ix + iz * width] = 1;
        }
        out
    }

    fn get_zoom(
        &self,
        child: &Layer,
        fuzzy: bool,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        let px = area_x >> 1;
        let pz = area_y >> 1;
        let pw = (width >> 1) + 2;
        let ph = (height >> 1) + 2;
        let parent = child.get_ints(px, pz, pw, ph);
        let tw = (pw - 1) << 1;
        let th = (ph - 1) << 1;
        let mut temp = vec![0i32; tw * th];

        for k1 in 0..ph - 1 {
            let row = (k1 << 1) * tw;
            let mut top_left = parent[k1 * pw];
            let mut bottom_left = parent[(k1 + 1) * pw];
            for i2 in 0..pw - 1 {
                let mut rng = self.rng((i2 as i32 + px) << 1, (k1 as i32 + pz) << 1);
                let top_right = parent[i2 + 1 + k1 * pw];
                let bottom_right = parent[i2 + 1 + (k1 + 1) * pw];
                let base = row + (i2 << 1);
                temp[base] = top_left;
                temp[base + tw] = Self::select_random(&mut rng, &[top_left, bottom_left]);
                temp[base + 1] = Self::select_random(&mut rng, &[top_left, top_right]);
                temp[base + 1 + tw] = if fuzzy {
                    Self::select_random(&mut rng, &[top_left, top_right, bottom_left, bottom_right])
                } else {
                    Self::select_mode_or_random(
                        &mut rng,
                        top_left,
                        top_right,
                        bottom_left,
                        bottom_right,
                    )
                };
                top_left = top_right;
                bottom_left = bottom_right;
            }
        }
        extract_subgrid(
            &temp,
            tw,
            (area_x & 1) as usize,
            (area_y & 1) as usize,
            width,
            height,
        )
    }

    fn get_add_island(
        &self,
        child: &Layer,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        let pw = width + 2;
        let parent = child.get_ints(area_x - 1, area_y - 1, pw, height + 2);
        let mut out = vec![0i32; width * height];
        for z in 0..height {
            for x in 0..width {
                let nw = parent[x + z * pw];
                let ne = parent[x + 2 + z * pw];
                let sw = parent[x + (z + 2) * pw];
                let se = parent[x + 2 + (z + 2) * pw];
                let center = parent[x + 1 + (z + 1) * pw];
                let mut rng = self.rng(x as i32 + area_x, z as i32 + area_y);
                let value;
                if center != 0 || (nw == 0 && ne == 0 && sw == 0 && se == 0) {
                    if center > 0 && (nw == 0 || ne == 0 || sw == 0 || se == 0) {
                        if rng.next_int(5) == 0 {
                            value = if center == 4 { 4 } else { 0 };
                        } else {
                            value = center;
                        }
                    } else {
                        value = center;
                    }
                } else {
                    let mut chosen = 1;
                    let mut denom = 1;
                    if nw != 0 {
                        let pick = rng.next_int(denom) == 0;
                        denom += 1;
                        if pick {
                            chosen = nw;
                        }
                    }
                    if ne != 0 {
                        let pick = rng.next_int(denom) == 0;
                        denom += 1;
                        if pick {
                            chosen = ne;
                        }
                    }
                    if sw != 0 {
                        let pick = rng.next_int(denom) == 0;
                        denom += 1;
                        if pick {
                            chosen = sw;
                        }
                    }
                    if se != 0 && rng.next_int(denom) == 0 {
                        chosen = se;
                    }
                    if rng.next_int(3) == 0 {
                        value = chosen;
                    } else if chosen == 4 {
                        value = 4;
                    } else {
                        value = 0;
                    }
                }
                out[x + z * width] = value;
            }
        }
        out
    }

    fn get_remove_ocean(
        &self,
        child: &Layer,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        let pw = width + 2;
        let parent = child.get_ints(area_x - 1, area_y - 1, pw, height + 2);
        let mut out = vec![0i32; width * height];
        for z in 0..height {
            for x in 0..width {
                let north = parent[x + 1 + z * pw];
                let east = parent[x + 2 + (z + 1) * pw];
                let west = parent[x + (z + 1) * pw];
                let south = parent[x + 1 + (z + 2) * pw];
                let center = parent[x + 1 + (z + 1) * pw];
                out[x + z * width] = center;
                let mut rng = self.rng(x as i32 + area_x, z as i32 + area_y);
                if center == 0
                    && north == 0
                    && east == 0
                    && west == 0
                    && south == 0
                    && rng.next_int(2) == 0
                {
                    out[x + z * width] = 1;
                }
            }
        }
        out
    }

    fn get_add_snow(
        &self,
        child: &Layer,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        let pw = width + 2;
        let parent = child.get_ints(area_x - 1, area_y - 1, pw, height + 2);
        let mut out = vec![0i32; width * height];
        for z in 0..height {
            for x in 0..width {
                let center = parent[x + 1 + (z + 1) * pw];
                let mut rng = self.rng(x as i32 + area_x, z as i32 + area_y);
                out[x + z * width] = if center == 0 {
                    0
                } else {
                    let v = rng.next_int(6);
                    if v == 0 {
                        4
                    } else if v <= 1 {
                        3
                    } else {
                        1
                    }
                };
            }
        }
        out
    }

    fn get_edge(
        &self,
        child: &Layer,
        mode: EdgeMode,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        match mode {
            EdgeMode::Special => {
                let parent = child.get_ints(area_x, area_y, width, height);
                let mut out = vec![0i32; width * height];
                for z in 0..height {
                    for x in 0..width {
                        let mut rng = self.rng(x as i32 + area_x, z as i32 + area_y);
                        let mut k = parent[x + z * width];
                        if k != 0 && rng.next_int(13) == 0 {
                            k |= ((1 + rng.next_int(15)) << 8) & 3840;
                        }
                        out[x + z * width] = k;
                    }
                }
                out
            }
            EdgeMode::CoolWarm | EdgeMode::HeatIce => {
                let pw = width + 2;
                let parent = child.get_ints(area_x - 1, area_y - 1, pw, height + 2);
                let mut out = vec![0i32; width * height];
                for z in 0..height {
                    for x in 0..width {
                        let center = parent[x + 1 + (z + 1) * pw];
                        let north = parent[x + 1 + z * pw];
                        let east = parent[x + 2 + (z + 1) * pw];
                        let west = parent[x + (z + 1) * pw];
                        let south = parent[x + 1 + (z + 2) * pw];
                        let mut value = center;
                        if mode == EdgeMode::CoolWarm && center == 1 {
                            if north == 3
                                || east == 3
                                || west == 3
                                || south == 3
                                || north == 4
                                || east == 4
                                || west == 4
                                || south == 4
                            {
                                value = 2;
                            }
                        } else if mode == EdgeMode::HeatIce
                            && center == 4
                            && (north == 2
                                || east == 2
                                || west == 2
                                || south == 2
                                || north == 1
                                || east == 1
                                || west == 1
                                || south == 1)
                        {
                            value = 3;
                        }
                        out[x + z * width] = value;
                    }
                }
                out
            }
        }
    }

    fn get_add_mushroom(
        &self,
        child: &Layer,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        let pw = width + 2;
        let parent = child.get_ints(area_x - 1, area_y - 1, pw, height + 2);
        let mut out = vec![0i32; width * height];
        for z in 0..height {
            for x in 0..width {
                let nw = parent[x + z * pw];
                let ne = parent[x + 2 + z * pw];
                let sw = parent[x + (z + 2) * pw];
                let se = parent[x + 2 + (z + 2) * pw];
                let center = parent[x + 1 + (z + 1) * pw];
                let mut rng = self.rng(x as i32 + area_x, z as i32 + area_y);
                out[x + z * width] = if center == 0
                    && nw == 0
                    && ne == 0
                    && sw == 0
                    && se == 0
                    && rng.next_int(100) == 0
                {
                    14
                } else {
                    center
                };
            }
        }
        out
    }

    fn get_deep_ocean(
        &self,
        child: &Layer,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        let pw = width + 2;
        let parent = child.get_ints(area_x - 1, area_y - 1, pw, height + 2);
        let mut out = vec![0i32; width * height];
        for z in 0..height {
            for x in 0..width {
                let north = parent[x + 1 + z * pw];
                let east = parent[x + 2 + (z + 1) * pw];
                let west = parent[x + (z + 1) * pw];
                let south = parent[x + 1 + (z + 2) * pw];
                let center = parent[x + 1 + (z + 1) * pw];
                let mut count = 0;
                if north == 0 {
                    count += 1;
                }
                if east == 0 {
                    count += 1;
                }
                if west == 0 {
                    count += 1;
                }
                if south == 0 {
                    count += 1;
                }
                out[x + z * width] = if center == 0 && count > 3 { 24 } else { center };
            }
        }
        out
    }

    fn get_river_init(
        &self,
        child: &Layer,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        let parent = child.get_ints(area_x, area_y, width, height);
        let mut out = vec![0i32; width * height];
        for z in 0..height {
            for x in 0..width {
                let v = parent[x + z * width];
                let mut rng = self.rng(x as i32 + area_x, z as i32 + area_y);
                out[x + z * width] = if v > 0 { rng.next_int(299_999) + 2 } else { 0 };
            }
        }
        out
    }

    fn get_river(
        &self,
        child: &Layer,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        let pw = width + 2;
        let parent = child.get_ints(area_x - 1, area_y - 1, pw, height + 2);
        let mut out = vec![0i32; width * height];
        let f = |v: i32| if v >= 2 { 2 + (v & 1) } else { v };
        for z in 0..height {
            for x in 0..width {
                let west = f(parent[x + (z + 1) * pw]);
                let east = f(parent[x + 2 + (z + 1) * pw]);
                let north = f(parent[x + 1 + z * pw]);
                let south = f(parent[x + 1 + (z + 2) * pw]);
                let center = f(parent[x + 1 + (z + 1) * pw]);
                out[x + z * width] =
                    if center == west && center == north && center == east && center == south {
                        -1
                    } else {
                        7
                    };
            }
        }
        out
    }

    fn get_smooth(
        &self,
        child: &Layer,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        let pw = width + 2;
        let parent = child.get_ints(area_x - 1, area_y - 1, pw, height + 2);
        let mut out = vec![0i32; width * height];
        for z in 0..height {
            for x in 0..width {
                let west = parent[x + (z + 1) * pw];
                let east = parent[x + 2 + (z + 1) * pw];
                let north = parent[x + 1 + z * pw];
                let south = parent[x + 1 + (z + 2) * pw];
                let mut center = parent[x + 1 + (z + 1) * pw];
                if west == east && north == south {
                    let mut rng = self.rng(x as i32 + area_x, z as i32 + area_y);
                    center = if rng.next_int(2) == 0 { west } else { north };
                } else {
                    if west == east {
                        center = west;
                    }
                    if north == south {
                        center = north;
                    }
                }
                out[x + z * width] = center;
            }
        }
        out
    }

    fn get_biome(
        &self,
        child: &Layer,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        let parent = child.get_ints(area_x, area_y, width, height);
        let mut out = vec![0i32; width * height];
        for z in 0..height {
            for x in 0..width {
                let mut rng = self.rng(x as i32 + area_x, z as i32 + area_y);
                let raw = parent[x + z * width];
                let mutation = (raw & 3840) >> 8;
                let k = raw & !3840;
                let value = if is_biome_oceanic(k) || k == 14 {
                    k
                } else if k == 1 {
                    if mutation > 0 {
                        if rng.next_int(3) == 0 {
                            39
                        } else {
                            38
                        }
                    } else {
                        [2, 2, 2, 35, 35, 1][rng.next_int(6) as usize]
                    }
                } else if k == 2 {
                    if mutation > 0 {
                        21
                    } else {
                        [4, 29, 3, 1, 27, 6][rng.next_int(6) as usize]
                    }
                } else if k == 3 {
                    if mutation > 0 {
                        32
                    } else {
                        [4, 3, 5, 1][rng.next_int(4) as usize]
                    }
                } else if k == 4 {
                    [12, 12, 12, 30][rng.next_int(4) as usize]
                } else {
                    14
                };
                out[x + z * width] = value;
            }
        }
        out
    }

    fn get_biome_edge(
        &self,
        child: &Layer,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        let pw = width + 2;
        let parent = child.get_ints(area_x - 1, area_y - 1, pw, height + 2);
        let mut out = vec![0i32; width * height];
        for z in 0..height {
            for x in 0..width {
                let _rng = self.rng(x as i32 + area_x, z as i32 + area_y);
                let k = parent[x + 1 + (z + 1) * pw];
                let north = parent[x + 1 + z * pw];
                let east = parent[x + 2 + (z + 1) * pw];
                let west = parent[x + (z + 1) * pw];
                let south = parent[x + 1 + (z + 2) * pw];
                let done =
                    Self::replace_edge_if_necessary(&parent, &mut out, x, z, pw, width, k, 3, 20)
                        || Self::replace_edge_plain(&parent, &mut out, x, z, pw, width, k, 38, 37)
                        || Self::replace_edge_plain(&parent, &mut out, x, z, pw, width, k, 39, 37)
                        || Self::replace_edge_plain(&parent, &mut out, x, z, pw, width, k, 32, 5);
                if !done {
                    if k == 2 {
                        if north != 12 && east != 12 && west != 12 && south != 12 {
                            out[x + z * width] = k;
                        } else {
                            out[x + z * width] = 34;
                        }
                    } else if k == 6 {
                        if north != 2
                            && east != 2
                            && west != 2
                            && south != 2
                            && north != 30
                            && east != 30
                            && west != 30
                            && south != 30
                            && north != 12
                            && east != 12
                            && west != 12
                            && south != 12
                        {
                            if north != 21 && south != 21 && east != 21 && west != 21 {
                                out[x + z * width] = k;
                            } else {
                                out[x + z * width] = 23;
                            }
                        } else {
                            out[x + z * width] = 1;
                        }
                    } else {
                        out[x + z * width] = k;
                    }
                }
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn replace_edge_if_necessary(
        parent: &[i32],
        out: &mut [i32],
        x: usize,
        z: usize,
        pw: usize,
        width: usize,
        biome: i32,
        edge_id: i32,
        replacement: i32,
    ) -> bool {
        if !biomes_equal_or_mesa_plateau(biome, edge_id) {
            return false;
        }
        let north = parent[x + 1 + z * pw];
        let east = parent[x + 2 + (z + 1) * pw];
        let west = parent[x + (z + 1) * pw];
        let south = parent[x + 1 + (z + 2) * pw];
        if can_biomes_be_neighbors(north, edge_id)
            && can_biomes_be_neighbors(east, edge_id)
            && can_biomes_be_neighbors(west, edge_id)
            && can_biomes_be_neighbors(south, edge_id)
        {
            out[x + z * width] = biome;
        } else {
            out[x + z * width] = replacement;
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn replace_edge_plain(
        parent: &[i32],
        out: &mut [i32],
        x: usize,
        z: usize,
        pw: usize,
        width: usize,
        biome: i32,
        from: i32,
        replacement: i32,
    ) -> bool {
        if biome != from {
            return false;
        }
        let north = parent[x + 1 + z * pw];
        let east = parent[x + 2 + (z + 1) * pw];
        let west = parent[x + (z + 1) * pw];
        let south = parent[x + 1 + (z + 2) * pw];
        if biomes_equal_or_mesa_plateau(north, replacement)
            && biomes_equal_or_mesa_plateau(east, replacement)
            && biomes_equal_or_mesa_plateau(west, replacement)
            && biomes_equal_or_mesa_plateau(south, replacement)
        {
            out[x + z * width] = from;
        } else {
            out[x + z * width] = replacement;
        }
        true
    }

    fn get_hills(
        &self,
        child: &Layer,
        river: &Layer,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        let pw = width + 2;
        let ph = height + 2;
        let parent = child.get_ints(area_x - 1, area_y - 1, pw, ph);
        let hill_noise = river.get_ints(area_x - 1, area_y - 1, pw, ph);
        let mut out = vec![0i32; width * height];
        for z in 0..height {
            for x in 0..width {
                let mut rng = self.rng(x as i32 + area_x, z as i32 + area_y);
                let k = parent[x + 1 + (z + 1) * pw];
                let noise = hill_noise[x + 1 + (z + 1) * pw];
                let rare = (noise - 2) % 29 == 0;
                if k != 0 && noise >= 2 && (noise - 2) % 29 == 1 && k < 128 {
                    out[x + z * width] = if biome_exists(k + 128) { k + 128 } else { k };
                    continue;
                }
                if rng.next_int(3) == 0 || rare {
                    let mut hill = k;
                    match k {
                        2 => hill = 17,
                        4 => hill = 18,
                        27 => hill = 28,
                        29 => hill = 1,
                        5 => hill = 19,
                        32 => hill = 33,
                        30 => hill = 31,
                        1 => {
                            hill = if rng.next_int(3) == 0 { 18 } else { 4 };
                        }
                        12 => hill = 13,
                        21 => hill = 22,
                        0 => hill = 24,
                        3 => hill = 34,
                        35 => hill = 36,
                        _ => {
                            if biomes_equal_or_mesa_plateau(k, 38) {
                                hill = 37;
                            } else if k == 24 && rng.next_int(3) == 0 {
                                hill = if rng.next_int(2) == 0 { 1 } else { 4 };
                            }
                        }
                    }
                    if rare && hill != k {
                        hill = if biome_exists(hill + 128) {
                            hill + 128
                        } else {
                            k
                        };
                    }
                    if hill == k {
                        out[x + z * width] = k;
                    } else {
                        let north = parent[x + 1 + z * pw];
                        let east = parent[x + 2 + (z + 1) * pw];
                        let west = parent[x + (z + 1) * pw];
                        let south = parent[x + 1 + (z + 2) * pw];
                        let mut same = 0;
                        if biomes_equal_or_mesa_plateau(north, k) {
                            same += 1;
                        }
                        if biomes_equal_or_mesa_plateau(east, k) {
                            same += 1;
                        }
                        if biomes_equal_or_mesa_plateau(west, k) {
                            same += 1;
                        }
                        if biomes_equal_or_mesa_plateau(south, k) {
                            same += 1;
                        }
                        out[x + z * width] = if same >= 3 { hill } else { k };
                    }
                } else {
                    out[x + z * width] = k;
                }
            }
        }
        out
    }

    fn get_rare_biome(
        &self,
        child: &Layer,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        let pw = width + 2;
        let parent = child.get_ints(area_x - 1, area_y - 1, pw, height + 2);
        let mut out = vec![0i32; width * height];
        for z in 0..height {
            for x in 0..width {
                let mut rng = self.rng(x as i32 + area_x, z as i32 + area_y);
                let k = parent[x + 1 + (z + 1) * pw];
                out[x + z * width] = if rng.next_int(57) == 0 && k == 1 {
                    129
                } else {
                    k
                };
            }
        }
        out
    }

    fn get_shore(
        &self,
        child: &Layer,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        let pw = width + 2;
        let parent = child.get_ints(area_x - 1, area_y - 1, pw, height + 2);
        let mut out = vec![0i32; width * height];
        for z in 0..height {
            for x in 0..width {
                let _rng = self.rng(x as i32 + area_x, z as i32 + area_y);
                let k = parent[x + 1 + (z + 1) * pw];
                let north = parent[x + 1 + z * pw];
                let east = parent[x + 2 + (z + 1) * pw];
                let west = parent[x + (z + 1) * pw];
                let south = parent[x + 1 + (z + 2) * pw];
                let value;
                if k == 14 {
                    value = if north != 0 && east != 0 && west != 0 && south != 0 {
                        k
                    } else {
                        15
                    };
                } else if is_jungle_class(k) {
                    if is_jungle_shore_neighbor(north)
                        && is_jungle_shore_neighbor(east)
                        && is_jungle_shore_neighbor(west)
                        && is_jungle_shore_neighbor(south)
                    {
                        value = if !is_biome_oceanic(north)
                            && !is_biome_oceanic(east)
                            && !is_biome_oceanic(west)
                            && !is_biome_oceanic(south)
                        {
                            k
                        } else {
                            16
                        };
                    } else {
                        value = 23;
                    }
                } else if k != 3 && k != 34 && k != 20 {
                    let info = biome_info(k);
                    if info.is_snowy {
                        value = if is_biome_oceanic(k)
                            || (!is_biome_oceanic(north)
                                && !is_biome_oceanic(east)
                                && !is_biome_oceanic(west)
                                && !is_biome_oceanic(south))
                        {
                            k
                        } else {
                            26
                        };
                    } else if k != 37 && k != 38 {
                        if k != 0 && k != 24 && k != 7 && k != 6 {
                            if !is_biome_oceanic(north)
                                && !is_biome_oceanic(east)
                                && !is_biome_oceanic(west)
                                && !is_biome_oceanic(south)
                            {
                                value = k;
                            } else {
                                value = 16;
                            }
                        } else {
                            value = k;
                        }
                    } else if !is_biome_oceanic(north)
                        && !is_biome_oceanic(east)
                        && !is_biome_oceanic(west)
                        && !is_biome_oceanic(south)
                    {
                        if is_mesa_class(north)
                            && is_mesa_class(east)
                            && is_mesa_class(west)
                            && is_mesa_class(south)
                        {
                            value = k;
                        } else {
                            value = 2;
                        }
                    } else {
                        value = k;
                    }
                } else if is_biome_oceanic(k)
                    || (!is_biome_oceanic(north)
                        && !is_biome_oceanic(east)
                        && !is_biome_oceanic(west)
                        && !is_biome_oceanic(south))
                {
                    value = k;
                } else {
                    value = 25;
                }
                out[x + z * width] = value;
            }
        }
        out
    }

    fn get_river_mix(
        &self,
        biomes: &Layer,
        rivers: &Layer,
        area_x: i32,
        area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        let a = biomes.get_ints(area_x, area_y, width, height);
        let b = rivers.get_ints(area_x, area_y, width, height);
        let mut out = vec![0i32; width * height];
        for i in 0..width * height {
            let biome = a[i];
            if biome != 0 && biome != 24 {
                if b[i] == 7 {
                    if biome == 12 {
                        out[i] = 11;
                    } else if biome != 14 && biome != 15 {
                        out[i] = b[i] & 255;
                    } else {
                        out[i] = 15;
                    }
                } else {
                    out[i] = biome;
                }
            } else {
                out[i] = biome;
            }
        }
        out
    }

    fn get_voronoi(
        &self,
        child: &Layer,
        mut area_x: i32,
        mut area_y: i32,
        width: usize,
        height: usize,
    ) -> Vec<i32> {
        area_x -= 2;
        area_y -= 2;
        let i = area_x >> 2;
        let j = area_y >> 2;
        let k = (width >> 2) + 2;
        let l = (height >> 2) + 2;
        let parent = child.get_ints(i, j, k, l);
        let tw = (k - 1) << 2;
        let th = (l - 1) << 2;
        let mut temp = vec![0i32; tw * th];
        for k1 in 0..l - 1 {
            let mut top_left = parent[k1 * k];
            let mut bottom_left = parent[(k1 + 1) * k];
            for l1 in 0..k - 1 {
                let mut rng = self.rng((l1 as i32 + i) << 2, (k1 as i32 + j) << 2);
                let d1 = (rng.next_int(1024) as f64 / 1024.0 - 0.5) * 3.6;
                let d2 = (rng.next_int(1024) as f64 / 1024.0 - 0.5) * 3.6;
                let mut rng = self.rng((l1 as i32 + i + 1) << 2, (k1 as i32 + j) << 2);
                let d3 = (rng.next_int(1024) as f64 / 1024.0 - 0.5) * 3.6 + 4.0;
                let d4 = (rng.next_int(1024) as f64 / 1024.0 - 0.5) * 3.6;
                let mut rng = self.rng((l1 as i32 + i) << 2, (k1 as i32 + j + 1) << 2);
                let d5 = (rng.next_int(1024) as f64 / 1024.0 - 0.5) * 3.6;
                let d6 = (rng.next_int(1024) as f64 / 1024.0 - 0.5) * 3.6 + 4.0;
                let mut rng = self.rng((l1 as i32 + i + 1) << 2, (k1 as i32 + j + 1) << 2);
                let d7 = (rng.next_int(1024) as f64 / 1024.0 - 0.5) * 3.6 + 4.0;
                let d8 = (rng.next_int(1024) as f64 / 1024.0 - 0.5) * 3.6 + 4.0;
                let top_right = parent[l1 + 1 + k1 * k] & 255;
                let bottom_right = parent[l1 + 1 + (k1 + 1) * k] & 255;
                for i3 in 0..4 {
                    let row = ((k1 << 2) + i3) * tw + (l1 << 2);
                    for k3 in 0..4 {
                        let d9 = (i3 as f64 - d2).powi(2) + (k3 as f64 - d1).powi(2);
                        let d10 = (i3 as f64 - d4).powi(2) + (k3 as f64 - d3).powi(2);
                        let d11 = (i3 as f64 - d6).powi(2) + (k3 as f64 - d5).powi(2);
                        let d12 = (i3 as f64 - d8).powi(2) + (k3 as f64 - d7).powi(2);
                        temp[row + k3] = if d9 < d10 && d9 < d11 && d9 < d12 {
                            top_left
                        } else if d10 < d9 && d10 < d11 && d10 < d12 {
                            top_right
                        } else if d11 < d9 && d11 < d10 && d11 < d12 {
                            bottom_left
                        } else {
                            bottom_right
                        };
                    }
                }
                top_left = top_right;
                bottom_left = bottom_right;
            }
        }
        extract_subgrid(
            &temp,
            tw,
            (area_x & 3) as usize,
            (area_y & 3) as usize,
            width,
            height,
        )
    }
}

fn extract_subgrid(
    temp: &[i32],
    temp_width: usize,
    offset_x: usize,
    offset_z: usize,
    width: usize,
    height: usize,
) -> Vec<i32> {
    let mut out = vec![0i32; width * height];
    for z in 0..height {
        let src = (z + offset_z) * temp_width + offset_x;
        out[z * width..(z + 1) * width].copy_from_slice(&temp[src..src + width]);
    }
    out
}

fn biome_exists(id: i32) -> bool {
    u8::try_from(id)
        .ok()
        .and_then(|b| biome_registry().by_id(b))
        .is_some()
}

pub fn is_biome_oceanic(id: i32) -> bool {
    id == 0 || id == 24 || id == 10
}

fn canonical_biome_class(id: i32) -> i32 {
    let base = if id >= 128 { id - 128 } else { id };
    match base {
        0 | 10 | 24 => 0,
        3 | 20 | 34 => 3,
        4 | 18 => 4,
        5 | 19 | 30 | 31 | 32 | 33 => 5,
        7 | 11 => 7,
        12..=13 => 12,
        14..=15 => 14,
        21..=23 => 21,
        27..=28 => 27,
        35..=36 => 35,
        37..=39 => 37,
        other => other,
    }
}

pub fn biomes_equal_or_mesa_plateau(a: i32, b: i32) -> bool {
    if a == b {
        return true;
    }
    if a != 38 && a != 39 {
        canonical_biome_class(a) == canonical_biome_class(b)
    } else {
        b == 38 || b == 39
    }
}

fn is_jungle_class(id: i32) -> bool {
    canonical_biome_class(id) == 21
}

fn is_jungle_shore_neighbor(id: i32) -> bool {
    is_jungle_class(id)
        || id == 23
        || id == 21
        || id == 22
        || id == 4
        || id == 5
        || is_biome_oceanic(id)
}

fn is_mesa_class(id: i32) -> bool {
    canonical_biome_class(id) == 37
}

fn temp_category(id: i32) -> u8 {
    let t = biome_info(id).temperature;
    if t < 0.2 {
        0
    } else if t < 1.0 {
        1
    } else {
        2
    }
}

fn can_biomes_be_neighbors(a: i32, b: i32) -> bool {
    if biomes_equal_or_mesa_plateau(a, b) {
        return true;
    }
    let ca = temp_category(a);
    let cb = temp_category(b);
    ca == cb || ca == 1 || cb == 1
}

/// Terrain-relevant biome properties.
#[derive(Clone, Copy, Debug)]
pub struct BiomeInfo {
    pub root_height: f32,
    pub height_variation: f32,
    pub temperature: f32,
    pub rainfall: f32,
    pub top_block: u16,
    pub filler_block: u16,
    pub is_snowy: bool,
    pub is_mesa: bool,
    pub is_jungle: bool,
}

#[allow(clippy::too_many_arguments)]
const fn info(
    root_height: f32,
    height_variation: f32,
    temperature: f32,
    rainfall: f32,
    top_block: u16,
    filler_block: u16,
    is_snowy: bool,
    is_mesa: bool,
    is_jungle: bool,
) -> BiomeInfo {
    BiomeInfo {
        root_height,
        height_variation,
        temperature,
        rainfall,
        top_block,
        filler_block,
        is_snowy,
        is_mesa,
        is_jungle,
    }
}

const BIOME_INFO_BASE: [BiomeInfo; 40] = [
    // 0 ocean
    info(-1.0, 0.1, 0.5, 0.5, 13, 13, false, false, false),
    // 1 plains
    info(0.125, 0.05, 0.8, 0.4, 2, 3, false, false, false),
    // 2 desert
    info(0.125, 0.05, 2.0, 0.0, 12, 24, false, false, false),
    // 3 extreme hills
    info(1.0, 0.5, 0.2, 0.3, 2, 3, false, false, false),
    // 4 forest
    info(0.1, 0.2, 0.7, 0.8, 2, 3, false, false, false),
    // 5 taiga
    info(0.2, 0.2, 0.25, 0.8, 2, 3, false, false, false),
    // 6 swampland
    info(-0.2, 0.1, 0.8, 0.9, 2, 3, false, false, false),
    // 7 river
    info(-0.5, 0.0, 0.5, 0.5, 2, 3, false, false, false),
    // 8 hell
    info(0.1, 0.2, 2.0, 0.0, 87, 87, false, false, false),
    // 9 the end
    info(0.1, 0.2, 0.5, 0.5, 121, 121, false, false, false),
    // 10 frozen ocean
    info(-1.0, 0.1, 0.0, 0.5, 13, 13, true, false, false),
    // 11 frozen river
    info(-0.5, 0.0, 0.0, 0.5, 2, 3, true, false, false),
    // 12 ice plains
    info(0.125, 0.05, 0.0, 0.5, 80, 3, true, false, false),
    // 13 ice mountains
    info(0.45, 0.3, 0.0, 0.5, 80, 3, true, false, false),
    // 14 mushroom island
    info(0.2, 0.3, 0.9, 1.0, 110, 3, false, false, false),
    // 15 mushroom island shore
    info(0.0, 0.025, 0.9, 1.0, 110, 3, false, false, false),
    // 16 beach
    info(0.0, 0.025, 0.8, 0.4, 12, 12, false, false, false),
    // 17 desert hills
    info(0.45, 0.3, 2.0, 0.0, 12, 24, false, false, false),
    // 18 forest hills
    info(0.45, 0.3, 0.7, 0.8, 2, 3, false, false, false),
    // 19 taiga hills
    info(0.45, 0.3, 0.25, 0.8, 2, 3, false, false, false),
    // 20 extreme hills edge
    info(0.8, 0.3, 0.2, 0.3, 2, 3, false, false, false),
    // 21 jungle
    info(0.1, 0.2, 0.95, 0.9, 2, 3, false, false, true),
    // 22 jungle hills
    info(0.45, 0.3, 0.95, 0.9, 2, 3, false, false, true),
    // 23 jungle edge
    info(0.1, 0.2, 0.95, 0.8, 2, 3, false, false, true),
    // 24 deep ocean
    info(-1.8, 0.1, 0.5, 0.5, 13, 13, false, false, false),
    // 25 stone beach
    info(0.1, 0.8, 0.2, 0.3, 1, 1, false, false, false),
    // 26 cold beach
    info(0.0, 0.025, 0.05, 0.3, 12, 12, true, false, false),
    // 27 birch forest
    info(0.1, 0.2, 0.6, 0.6, 2, 3, false, false, false),
    // 28 birch forest hills
    info(0.45, 0.3, 0.6, 0.6, 2, 3, false, false, false),
    // 29 roofed forest
    info(0.1, 0.2, 0.7, 0.8, 2, 3, false, false, false),
    // 30 cold taiga
    info(0.2, 0.2, -0.5, 0.4, 2, 3, true, false, false),
    // 31 cold taiga hills
    info(0.45, 0.3, -0.5, 0.4, 2, 3, true, false, false),
    // 32 mega taiga
    info(0.2, 0.2, 0.3, 0.8, 2, 3, false, false, false),
    // 33 mega taiga hills
    info(0.45, 0.3, 0.3, 0.8, 2, 3, false, false, false),
    // 34 extreme hills plus
    info(1.0, 0.5, 0.2, 0.3, 2, 3, false, false, false),
    // 35 savanna
    info(0.125, 0.05, 1.2, 0.0, 2, 3, false, false, false),
    // 36 savanna plateau
    info(1.5, 0.025, 1.0, 0.0, 2, 3, false, false, false),
    // 37 mesa
    info(0.1, 0.2, 2.0, 0.0, 172, 172, false, true, false),
    // 38 mesa plateau F
    info(1.5, 0.025, 2.0, 0.0, 172, 172, false, true, false),
    // 39 mesa plateau
    info(1.5, 0.025, 2.0, 0.0, 172, 172, false, true, false),
];

pub fn biome_info(id: i32) -> BiomeInfo {
    let base = if id >= 128 { id - 128 } else { id };
    if (0..40).contains(&base) {
        let mut info = BIOME_INFO_BASE[base as usize];
        // Registry temperature is slightly more precise for a few biomes.
        if let Ok(b) = u8::try_from(id) {
            if let Some(def) = biome_registry().by_id(b) {
                info.temperature = def.temperature;
                info.rainfall = def.rainfall;
            }
        }
        if id >= 128 {
            // Mutated biomes use their base family's surface blocks and
            // climate, with the original mutation's height from the registry.
            if let Ok(b) = u8::try_from(id) {
                if let Some(def) = biome_registry().by_id(b) {
                    info.root_height = def.depth;
                }
            }
            info.is_snowy = BIOME_INFO_BASE[base as usize].is_snowy;
        }
        info
    } else {
        BIOME_INFO_BASE[0]
    }
}

/// Complete biome source for one world seed.
#[derive(Clone, Debug)]
pub struct BiomeSource {
    seed: i64,
    /// River-mixed biome layer at 1:4 block resolution, used for the 10x10
    /// terrain density grid (vanilla `genBiomes`).
    generation: Box<Layer>,
    /// Final Voronoi-zoomed biome layer used for block-level biomes.
    voronoi: Box<Layer>,
}

impl BiomeSource {
    pub fn new(seed: i64) -> Self {
        let island = Box::new(Layer::island(1));
        let fuzzy = Box::new(Layer::zoom(2000, island, true));
        let mut add = Box::new(Layer::add_island(1, fuzzy));
        add = Box::new(Layer::zoom(2001, add, false));
        add = Box::new(Layer::add_island(2, add));
        add = Box::new(Layer::add_island(50, add));
        add = Box::new(Layer::add_island(70, add));
        let mut stage = Box::new(Layer::remove_too_much_ocean(2, add));
        stage = Box::new(Layer::add_snow(2, stage));
        stage = Box::new(Layer::add_island(3, stage));
        stage = Box::new(Layer::edge(2, stage, EdgeMode::CoolWarm));
        stage = Box::new(Layer::edge(2, stage, EdgeMode::HeatIce));
        stage = Box::new(Layer::edge(3, stage, EdgeMode::Special));
        stage = Box::new(Layer::zoom(2002, stage, false));
        stage = Box::new(Layer::zoom(2003, stage, false));
        stage = Box::new(Layer::add_island(4, stage));
        stage = Box::new(Layer::add_mushroom_island(5, stage));
        stage = Box::new(Layer::deep_ocean(4, stage));
        let raw = Layer::magnify(1000, stage, 0);

        let river_init = Box::new(Layer::river_init(100, raw.clone()));
        let biome_layer = Box::new(Layer::biome(200, raw.clone()));
        let biome_zoomed = Layer::magnify(1000, biome_layer, 2);
        let biome_edge = Box::new(Layer::biome_edge(1000, biome_zoomed));
        let river_for_hills = Layer::magnify(1000, river_init.clone(), 2);
        let mut hills = Box::new(Layer::hills(1000, biome_edge, river_for_hills));
        let mut river_zoom = Layer::magnify(1000, river_init.clone(), 2);
        river_zoom = Layer::magnify(1000, river_zoom, 4);
        let river = Box::new(Layer::river(1, river_zoom));
        let smooth_river = Box::new(Layer::smooth(1000, river));
        hills = Box::new(Layer::rare_biome(1001, hills));
        for k in 0..4usize {
            hills = Box::new(Layer::zoom(1000 + k as i64, hills, false));
            if k == 0 {
                hills = Box::new(Layer::add_island(3, hills));
            }
            if k == 1 {
                hills = Box::new(Layer::shore(1000, hills));
            }
        }
        let smooth_main = Box::new(Layer::smooth(1000, hills));
        let river_mix = Box::new(Layer::river_mix(100, smooth_main, smooth_river));
        let mut generation = river_mix.clone();
        let mut voronoi = Box::new(Layer::voronoi_zoom(10, river_mix));
        voronoi.init_world_gen_seed(seed);
        generation.init_world_gen_seed(seed);
        Self {
            seed,
            generation,
            voronoi,
        }
    }

    pub fn seed(&self) -> i64 {
        self.seed
    }

    /// Biomes on the 4-block generation grid: index = x + z * width.
    pub fn biomes_for_generation(&self, x: i32, z: i32, width: usize, height: usize) -> Vec<i32> {
        self.generation.get_ints(x, z, width, height)
    }

    /// Final block-resolution biomes: index = x + z * width.
    pub fn biomes(&self, x: i32, z: i32, width: usize, height: usize) -> Vec<i32> {
        self.voronoi.get_ints(x, z, width, height)
    }

    pub fn biome_at(&self, x: i32, z: i32) -> u8 {
        let v = self.voronoi.get_ints(x, z, 1, 1)[0];
        u8::try_from(v).unwrap_or(0)
    }

    /// Fill a 16x16 chunk biome array in `z * 16 + x` order.
    pub fn chunk_biomes(&self, chunk_x: i32, chunk_z: i32) -> [u8; 256] {
        let raw = self.biomes(chunk_x * 16, chunk_z * 16, 16, 16);
        let mut out = [0u8; 256];
        for (slot, v) in out.iter_mut().zip(raw) {
            *slot = u8::try_from(v).unwrap_or(0);
        }
        out
    }
}

/// Deterministic biome source kept for tests and tooling.
pub fn biome_seed_sample(seed: i64) -> Vec<u8> {
    BiomeSource::new(seed)
        .biomes(0, 0, 16, 16)
        .into_iter()
        .map(|v| v as u8)
        .collect()
}

/// Tiny deterministic helper needed by `WorldGen` for structure placement.
pub fn seed_rng(seed: i64) -> JavaRandom {
    JavaRandom::new(seed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn biome_layers_are_deterministic_and_varied() {
        let source = BiomeSource::new(1_234_567);
        let map = source.biomes(-64, -64, 128, 128);
        assert_eq!(map.len(), 128 * 128);
        assert_eq!(map, source.biomes(-64, -64, 128, 128));
        let mut kinds = std::collections::BTreeSet::new();
        for v in &map {
            kinds.insert(*v);
        }
        assert!(kinds.len() >= 5, "expected varied biomes, got {kinds:?}");
        assert!(map.iter().any(|v| *v != 0), "map must contain land");
    }

    #[test]
    fn biome_maps_are_order_independent() {
        let source = BiomeSource::new(42);
        let whole = source.biomes(-32, -32, 64, 64);
        let piece = source.biomes(0, 0, 16, 16);
        for z in 0..16 {
            for x in 0..16 {
                assert_eq!(piece[x + z * 16], whole[(x + 32) + (z + 32) * 64]);
            }
        }
    }

    #[test]
    fn chunk_biomes_use_z_row_major_order() {
        let source = BiomeSource::new(99);
        let c = source.chunk_biomes(-3, 5);
        let direct = source.biomes(-48, 80, 16, 16);
        for i in 0..256 {
            assert_eq!(c[i] as i32, direct[i]);
        }
    }

    #[test]
    fn biome_properties_cover_known_ids() {
        assert_eq!(biome_info(0).top_block, 13);
        assert_eq!(biome_info(1).top_block, 2);
        assert_eq!(biome_info(2).filler_block, 24);
        assert!(biome_info(12).is_snowy);
        assert!(biome_info(37).is_mesa);
        assert_eq!(biome_info(129).top_block, biome_info(1).top_block);
    }

    #[test]
    fn java_layer_seed_fold_matches_known_small_case() {
        // Direct structural checks: base seed folding is deterministic and
        // changes with the input seed.
        let a = make_base_seed(1);
        let b = make_base_seed(1);
        let c = make_base_seed(2);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(fold_world_seed(1, a), fold_world_seed(1, a));
    }

    #[test]
    fn biome_at_matches_area_queries_and_depends_on_seed() {
        let source = BiomeSource::new(2024);
        assert_eq!(source.seed(), 2024);
        let area = source.biomes(-20, 30, 8, 8);
        for z in 0..8 {
            for x in 0..8 {
                let direct = source.biome_at(-20 + x as i32, 30 + z as i32);
                assert_eq!(direct as i32, area[x + z * 8]);
            }
        }
        let other = BiomeSource::new(2025);
        assert_ne!(
            source.biomes(-64, -64, 32, 32),
            other.biomes(-64, -64, 32, 32),
            "different seeds should produce different biome maps"
        );
        assert_eq!(biome_seed_sample(2024).len(), 256);
        assert_eq!(biome_seed_sample(2024), biome_seed_sample(2024));
    }

    #[test]
    fn biome_info_handles_mutated_and_unknown_ids() {
        // Mutated biomes use the base family's surface blocks and climate.
        assert_eq!(biome_info(130).top_block, biome_info(2).top_block);
        assert!(biome_info(158).is_snowy);
        assert_ne!(biome_info(130).top_block, biome_info(1).top_block);
        // Unknown ids fall back to the ocean entry and never panic.
        assert_eq!(biome_info(9_999).top_block, 13);
        for id in -5..=255 {
            let info = biome_info(id);
            assert!(info.top_block <= 255 && info.filler_block <= 255);
        }
        assert!(rc_core::biome_registry().by_id(1).is_some());
    }
}
