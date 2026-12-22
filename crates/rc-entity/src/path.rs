//! Grid pathfinding for mobs.
//!
//! A bounded A* search over block positions with one-block step-up and short
//! drops, matching the movement abilities of 1.8.9 land mobs well enough for
//! chasing and wandering.

use rc_core::{BlockAccess, BlockPos};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

/// Limits for one path query.
#[derive(Clone, Copy, Debug)]
pub struct PathConfig {
    /// Maximum number of expanded nodes before giving up.
    pub max_nodes: usize,
    /// Maximum horizontal search distance in blocks.
    pub max_distance: i32,
    /// Body height in blocks (2 for most mobs, 1 for small mobs).
    pub height: i32,
    /// Maximum drop in blocks allowed at one step.
    pub max_drop: i32,
}

impl Default for PathConfig {
    fn default() -> Self {
        Self {
            max_nodes: 4096,
            max_distance: 32,
            height: 2,
            max_drop: 3,
        }
    }
}

/// True when a block state does not block a mob's body.
#[inline]
fn passable(world: &dyn BlockAccess, pos: BlockPos) -> bool {
    if !(0..256).contains(&pos.y) {
        return false;
    }
    !world.block_state(pos).is_solid()
}

/// True when a mob of `height` blocks can stand with its feet at `pos`:
/// the block below is solid and the body column is free.
pub fn can_stand(world: &dyn BlockAccess, pos: BlockPos, height: i32) -> bool {
    if pos.y <= 0 || pos.y + height > 256 {
        return false;
    }
    if !world
        .block_state(BlockPos::new(pos.x, pos.y - 1, pos.z))
        .is_solid()
    {
        return false;
    }
    (0..height).all(|dy| passable(world, BlockPos::new(pos.x, pos.y + dy, pos.z)))
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Node {
    f: f64,
    g: f64,
    pos: BlockPos,
}

impl Eq for Node {}

impl Ord for Node {
    fn cmp(&self, other: &Self) -> Ordering {
        // Min-heap: reverse ordering. Smaller f first; ties on g then position.
        other
            .f
            .total_cmp(&self.f)
            .then_with(|| other.g.total_cmp(&self.g))
            .then_with(|| self.pos.x.cmp(&other.pos.x))
            .then_with(|| self.pos.y.cmp(&other.pos.y))
            .then_with(|| self.pos.z.cmp(&other.pos.z))
    }
}

impl PartialOrd for Node {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn heuristic(a: BlockPos, b: BlockPos) -> f64 {
    let dx = (a.x - b.x).abs() as f64;
    let dz = (a.z - b.z).abs() as f64;
    let dy = (a.y - b.y).abs() as f64;
    dx + dz + dy * 0.6
}

/// Candidate moves from `pos`: step up, same level, or drop down.
fn neighbors(world: &dyn BlockAccess, pos: BlockPos, cfg: &PathConfig) -> Vec<(BlockPos, f64)> {
    let mut out = Vec::with_capacity(8);
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let nx = pos.x + dx;
        let nz = pos.z + dz;
        // Step up one block (needs room for the body at the higher level).
        let up = BlockPos::new(nx, pos.y + 1, nz);
        if can_stand(world, up, cfg.height) {
            out.push((up, 1.5));
            continue;
        }
        let same = BlockPos::new(nx, pos.y, nz);
        if can_stand(world, same, cfg.height) {
            out.push((same, 1.0));
            continue;
        }
        // Drop down up to `max_drop`, requiring a clear fall column.
        for drop in 1..=cfg.max_drop {
            let down = BlockPos::new(nx, pos.y - drop, nz);
            if down.y <= 0 {
                break;
            }
            let mut clear = true;
            for y in (down.y + cfg.height)..(pos.y + cfg.height) {
                if !passable(world, BlockPos::new(nx, y, nz)) {
                    clear = false;
                    break;
                }
            }
            if clear && can_stand(world, down, cfg.height) {
                out.push((down, 1.0 + drop as f64));
                break;
            }
        }
    }
    out
}

/// Find a walking path from `start` to `goal`.
///
/// The returned path excludes `start` and includes `goal`; `Some(vec![])` means
/// the start is already at the goal. Returns `None` when the goal is outside
/// the search range, not standable, or unreachable within the node budget.
pub fn find_path(
    world: &dyn BlockAccess,
    start: BlockPos,
    goal: BlockPos,
    cfg: &PathConfig,
) -> Option<Vec<BlockPos>> {
    let max = cfg.max_distance;
    if (goal.x - start.x).abs() > max || (goal.z - start.z).abs() > max {
        return None;
    }
    if !can_stand(world, goal, cfg.height) {
        return None;
    }
    if start == goal {
        return Some(Vec::new());
    }
    let mut open = BinaryHeap::new();
    let mut g_score: HashMap<BlockPos, f64> = HashMap::new();
    let mut came_from: HashMap<BlockPos, BlockPos> = HashMap::new();
    g_score.insert(start, 0.0);
    open.push(Node {
        f: heuristic(start, goal),
        g: 0.0,
        pos: start,
    });
    let mut expanded = 0usize;

    while let Some(node) = open.pop() {
        if node.pos == goal {
            return Some(reconstruct(&came_from, start, goal));
        }
        let best_g = g_score.get(&node.pos).copied().unwrap_or(f64::INFINITY);
        if node.g > best_g + 1.0e-9 {
            continue;
        }
        expanded += 1;
        if expanded > cfg.max_nodes {
            return None;
        }
        for (next, step_cost) in neighbors(world, node.pos, cfg) {
            if (next.x - start.x).abs() > max || (next.z - start.z).abs() > max {
                continue;
            }
            let tentative = node.g + step_cost;
            if tentative + 1.0e-9 < g_score.get(&next).copied().unwrap_or(f64::INFINITY) {
                g_score.insert(next, tentative);
                came_from.insert(next, node.pos);
                open.push(Node {
                    f: tentative + heuristic(next, goal),
                    g: tentative,
                    pos: next,
                });
            }
        }
    }
    None
}

fn reconstruct(
    came_from: &HashMap<BlockPos, BlockPos>,
    start: BlockPos,
    goal: BlockPos,
) -> Vec<BlockPos> {
    let mut path = Vec::new();
    let mut current = goal;
    while current != start {
        path.push(current);
        match came_from.get(&current) {
            Some(prev) => current = *prev,
            None => break,
        }
    }
    path.reverse();
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::BlockState;

    /// Test world: solid ground at y <= 63 plus explicit solid blocks.
    struct Grid {
        blocks: Vec<(i32, i32, i32)>,
    }

    impl Grid {
        fn new() -> Self {
            Self { blocks: Vec::new() }
        }

        fn wall_x(&mut self, x: i32, y0: i32, y1: i32, z0: i32, z1: i32) {
            for y in y0..=y1 {
                for z in z0..=z1 {
                    self.blocks.push((x, y, z));
                }
            }
        }
    }

    impl BlockAccess for Grid {
        fn block_state(&self, pos: BlockPos) -> BlockState {
            if pos.y <= 63 {
                return BlockState::new(1, 0);
            }
            if self.blocks.contains(&(pos.x, pos.y, pos.z)) {
                BlockState::new(1, 0)
            } else {
                BlockState::AIR
            }
        }
    }

    fn cfg() -> PathConfig {
        PathConfig {
            max_nodes: 4096,
            max_distance: 20,
            height: 2,
            max_drop: 3,
        }
    }

    #[test]
    fn straight_and_same_position_paths() {
        let world = Grid::new();
        let start = BlockPos::new(0, 64, 0);
        assert_eq!(find_path(&world, start, start, &cfg()), Some(vec![]));
        let path = find_path(&world, start, BlockPos::new(4, 64, 0), &cfg()).unwrap();
        assert_eq!(path.len(), 4);
        assert_eq!(path.last(), Some(&BlockPos::new(4, 64, 0)));
        assert!(path.iter().all(|p| p.y == 64));
    }

    #[test]
    fn path_goes_around_a_wall() {
        let mut world = Grid::new();
        // Wall across z from -2..=2 at x = 3, three blocks high -> no jump.
        world.wall_x(3, 64, 66, -2, 2);
        let start = BlockPos::new(0, 64, 0);
        let goal = BlockPos::new(6, 64, 0);
        let path = find_path(&world, start, goal, &cfg()).unwrap();
        assert_eq!(path.last(), Some(&goal));
        assert!(path.len() > 6, "detour expected, got {path:?}");
        assert!(!path.contains(&BlockPos::new(3, 65, 0)));
        // Consecutive path steps are adjacent (no teleports).
        let mut prev = start;
        for step in &path {
            let dist = (step.x - prev.x).abs() + (step.z - prev.z).abs();
            assert!(dist == 1, "bad step {prev:?} -> {step:?}");
            assert!((step.y - prev.y).abs() <= 3);
            prev = *step;
        }
    }

    #[test]
    fn path_steps_up_a_single_block_and_drops_down() {
        let mut world = Grid::new();
        // Single-block-high ledge at x >= 2, z = -3..=3? Build a plateau at x=2 and x=3.
        for x in 2..=4 {
            for z in 0..=0 {
                world.wall_x(x, 64, 64, z, z);
            }
        }
        let start = BlockPos::new(0, 64, 0);
        let goal = BlockPos::new(4, 65, 0);
        let path = find_path(&world, start, goal, &cfg()).unwrap();
        assert_eq!(path.last(), Some(&goal));
        assert!(path.iter().any(|p| p.y == 65), "should climb: {path:?}");
        // Walking off the ledge back down.
        let back = find_path(&world, goal, start, &cfg()).unwrap();
        assert_eq!(back.last(), Some(&start));
        assert!(back.iter().any(|p| p.y == 64));
    }

    #[test]
    fn unreachable_or_invalid_goals_return_none() {
        let world = Grid::new();
        let start = BlockPos::new(0, 64, 0);
        // Goal in the air: not standable.
        assert_eq!(
            find_path(&world, start, BlockPos::new(1, 70, 0), &cfg()),
            None
        );
        // Goal too far away.
        assert_eq!(
            find_path(&world, start, BlockPos::new(30, 64, 0), &cfg()),
            None
        );
        // Goal buried inside ground.
        assert_eq!(
            find_path(&world, start, BlockPos::new(1, 60, 0), &cfg()),
            None
        );

        // A closed 3-high box is unreachable.
        let mut boxed = Grid::new();
        for y in 64..=66 {
            for d in -1..=1 {
                boxed.wall_x(1, y, y, d, d);
                boxed.blocks.push((-1, y, d));
                boxed.blocks.push((d, y, 1));
                boxed.blocks.push((d, y, -1));
            }
        }
        let goal = BlockPos::new(6, 64, 0);
        assert_eq!(
            find_path(&boxed, BlockPos::new(0, 64, 0), goal, &cfg()),
            None
        );
    }

    #[test]
    fn short_mobs_fit_under_two_block_ceiling_and_tall_ones_do_not() {
        struct Tunnel;
        impl BlockAccess for Tunnel {
            fn block_state(&self, pos: BlockPos) -> BlockState {
                if pos.y <= 63 {
                    return BlockState::new(1, 0);
                }
                // Ceiling at y = 65 from x = 1..=3, leaving a 1-block tunnel at y=64.
                if pos.y == 65 && (1..=3).contains(&pos.x) {
                    return BlockState::new(1, 0);
                }
                BlockState::AIR
            }
        }
        let start = BlockPos::new(0, 64, 0);
        let goal = BlockPos::new(4, 64, 0);
        let mut tall = cfg();
        tall.height = 2;
        assert_eq!(find_path(&Tunnel, start, goal, &tall), None);
        let mut small = cfg();
        small.height = 1;
        let path = find_path(&Tunnel, start, goal, &small).unwrap();
        assert_eq!(path.last(), Some(&goal));
    }
}
