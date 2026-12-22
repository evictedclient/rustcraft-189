use crate::{registry::block_registry, BlockPos};
use serde::{Deserialize, Serialize};

pub const BLOCK_AIR: u16 = 0;

/// A 1.8.9 block state: 12-bit block id and 4-bit metadata in one `u16`.
///
/// 1.8.9 has no global palette. The numeric id and metadata are the wire and
/// save format, so keeping them in one register-sized value is both compact and
/// exact.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct BlockState(pub u16);

impl BlockState {
    pub const AIR: Self = Self(0);

    #[inline]
    pub const fn new(id: u16, meta: u8) -> Self {
        Self((id << 4) | (meta as u16 & 0x0f))
    }

    #[inline]
    pub const fn id(self) -> u16 {
        self.0 >> 4
    }

    #[inline]
    pub const fn meta(self) -> u8 {
        (self.0 & 0x0f) as u8
    }

    #[inline]
    pub const fn with_meta(self, meta: u8) -> Self {
        Self::new(self.id(), meta)
    }

    #[inline]
    pub const fn with_id(self, id: u16) -> Self {
        Self::new(id, self.meta())
    }

    #[inline]
    pub fn is_air(self) -> bool {
        self.id() == BLOCK_AIR
    }

    /// True for blocks with a full-cube, solid collision box.
    #[inline]
    pub fn is_solid(self) -> bool {
        block_registry()
            .by_id(self.id())
            .map(|b| b.solid)
            .unwrap_or(false)
    }

    /// Convenience: the registry definition for this state's block id.
    #[inline]
    pub fn def(self) -> Option<&'static crate::BlockDef> {
        block_registry().by_id(self.id())
    }
}

/// Read-only access to blocks by world position.
///
/// Out-of-range positions must return air or a solid world-boundary state,
/// depending on whether the caller asks for collision or rendering. The world
/// crate supplies an implementation; physics and gameplay only use this trait.
pub trait BlockAccess {
    fn block_state(&self, pos: BlockPos) -> BlockState;

    #[inline]
    fn block_id(&self, pos: BlockPos) -> u16 {
        self.block_state(pos).id()
    }

    #[inline]
    fn block_meta(&self, pos: BlockPos) -> u8 {
        self.block_state(pos).meta()
    }

    #[inline]
    fn is_air(&self, pos: BlockPos) -> bool {
        self.block_state(pos).is_air()
    }

    #[inline]
    fn is_solid(&self, pos: BlockPos) -> bool {
        self.block_state(pos).is_solid()
    }
}

/// Vanilla game modes in protocol 47 order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum GameMode {
    #[default]
    Survival = 0,
    Creative = 1,
    Adventure = 2,
    Spectator = 3,
}

impl GameMode {
    pub fn from_id(id: u8) -> Option<Self> {
        match id & 0x07 {
            0 => Some(Self::Survival),
            1 => Some(Self::Creative),
            2 => Some(Self::Adventure),
            3 => Some(Self::Spectator),
            _ => None,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn is_spectator(self) -> bool {
        self == Self::Spectator
    }
}

/// Vanilla difficulty levels in 1.8.9 order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Difficulty {
    Peaceful = 0,
    Easy = 1,
    #[default]
    Normal = 2,
    Hard = 3,
}

impl Difficulty {
    pub fn from_id(id: u8) -> Option<Self> {
        match id {
            0 => Some(Self::Peaceful),
            1 => Some(Self::Easy),
            2 => Some(Self::Normal),
            3 => Some(Self::Hard),
            _ => None,
        }
    }
}

/// The six axis directions, ordered so `Direction::ALL[i].index() == i`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Direction {
    Down = 0,
    Up = 1,
    North = 2,
    South = 3,
    West = 4,
    East = 5,
}

impl Direction {
    pub const ALL: [Direction; 6] = [
        Direction::Down,
        Direction::Up,
        Direction::North,
        Direction::South,
        Direction::West,
        Direction::East,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    #[inline]
    pub const fn from_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(Self::Down),
            1 => Some(Self::Up),
            2 => Some(Self::North),
            3 => Some(Self::South),
            4 => Some(Self::West),
            5 => Some(Self::East),
            _ => None,
        }
    }

    #[inline]
    pub const fn offset(self) -> (i32, i32, i32) {
        match self {
            Self::Down => (0, -1, 0),
            Self::Up => (0, 1, 0),
            Self::North => (0, 0, -1),
            Self::South => (0, 0, 1),
            Self::West => (-1, 0, 0),
            Self::East => (1, 0, 0),
        }
    }

    #[inline]
    pub const fn opposite(self) -> Self {
        match self {
            Self::Down => Self::Up,
            Self::Up => Self::Down,
            Self::North => Self::South,
            Self::South => Self::North,
            Self::West => Self::East,
            Self::East => Self::West,
        }
    }

    /// Face normal as an array.
    #[inline]
    pub const fn normal(self) -> [f32; 3] {
        let (x, y, z) = self.offset();
        [x as f32, y as f32, z as f32]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_packs_id_and_metadata() {
        let state = BlockState::new(2, 3);
        assert_eq!(state.id(), 2);
        assert_eq!(state.meta(), 3);
        assert_eq!(BlockState::new(5, 0x1f).meta(), 0x0f);
        assert!(BlockState::AIR.is_air());
        assert!(BlockState::new(1, 0).is_solid());
    }
}
