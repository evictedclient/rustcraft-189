//! Scheduled block ticks with deterministic ordering.

use rc_core::BlockPos;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};

/// A tick waiting for its trigger time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScheduledTick {
    pub pos: BlockPos,
    pub block_id: u16,
    pub trigger_tick: u64,
    /// Lower values run first when the trigger tick is equal.
    pub priority: i8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TickEntry {
    tick: ScheduledTick,
    seq: u64,
}

impl Ord for TickEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        // BinaryHeap is a max-heap; reverse so the earliest tick/priority/seq
        // is popped first.
        other
            .tick
            .trigger_tick
            .cmp(&self.tick.trigger_tick)
            .then_with(|| other.tick.priority.cmp(&self.tick.priority))
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

impl PartialOrd for TickEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Tick queue used by the world simulation.
#[derive(Clone, Debug, Default)]
pub struct TickScheduler {
    current_tick: u64,
    heap: BinaryHeap<TickEntry>,
    next_seq: u64,
}

impl TickScheduler {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn current_tick(&self) -> u64 {
        self.current_tick
    }

    pub fn set_current_tick(&mut self, tick: u64) {
        self.current_tick = tick;
    }

    pub fn len(&self) -> usize {
        self.heap.len()
    }

    pub fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }

    pub fn clear(&mut self) {
        self.heap.clear();
    }

    /// Schedule a block tick `delay` ticks from now. `delay == 0` runs on the
    /// next `due()` call (the current tick has already been processed).
    pub fn schedule(&mut self, pos: BlockPos, block_id: u16, delay: i64, priority: i8) -> u64 {
        let trigger_tick = self.current_tick.saturating_add(delay.max(0) as u64);
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        self.heap.push(TickEntry {
            tick: ScheduledTick {
                pos,
                block_id,
                trigger_tick,
                priority,
            },
            seq,
        });
        trigger_tick
    }

    /// Cancel all pending ticks for a position and block id.
    pub fn cancel(&mut self, pos: BlockPos, block_id: u16) -> usize {
        let before = self.heap.len();
        self.heap
            .retain(|e| !(e.tick.pos == pos && e.tick.block_id == block_id));
        before - self.heap.len()
    }

    /// True when a tick for this position and block id is pending.
    pub fn is_scheduled(&self, pos: BlockPos, block_id: u16) -> bool {
        self.heap
            .iter()
            .any(|e| e.tick.pos == pos && e.tick.block_id == block_id)
    }

    /// Next trigger tick, if any.
    pub fn next_trigger_tick(&self) -> Option<u64> {
        self.heap.peek().map(|e| e.tick.trigger_tick)
    }

    /// Pop all ticks due at or before the current tick.
    pub fn take_due(&mut self) -> Vec<ScheduledTick> {
        let mut due = Vec::new();
        while self
            .heap
            .peek()
            .is_some_and(|e| e.tick.trigger_tick <= self.current_tick)
        {
            if let Some(entry) = self.heap.pop() {
                due.push(entry.tick);
            }
        }
        due
    }

    /// Advance one tick and return all ticks now due.
    pub fn advance(&mut self) -> Vec<ScheduledTick> {
        self.current_tick = self.current_tick.wrapping_add(1);
        self.take_due()
    }
}

/// Queue of neighbour block updates produced by world edits.
#[derive(Clone, Debug, Default)]
pub struct UpdateQueue {
    updates: VecDeque<NeighborUpdate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeighborUpdate {
    pub pos: BlockPos,
    pub source: BlockPos,
    pub old_state: rc_core::BlockState,
    pub new_state: rc_core::BlockState,
}

impl UpdateQueue {
    pub fn push(&mut self, update: NeighborUpdate) {
        const MAX_PENDING: usize = 65_536;
        if self.updates.len() >= MAX_PENDING {
            self.updates.pop_front();
        }
        self.updates.push_back(update);
    }

    pub fn pop(&mut self) -> Option<NeighborUpdate> {
        self.updates.pop_front()
    }

    pub fn drain(&mut self, limit: usize) -> Vec<NeighborUpdate> {
        let n = limit.min(self.updates.len());
        self.updates.drain(..n).collect()
    }

    pub fn len(&self) -> usize {
        self.updates.len()
    }

    pub fn is_empty(&self) -> bool {
        self.updates.is_empty()
    }

    pub fn clear(&mut self) {
        self.updates.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_fire_in_tick_priority_insertion_order() {
        let mut scheduler = TickScheduler::new();
        let p = BlockPos::new(1, 2, 3);
        scheduler.schedule(p, 8, 5, 1);
        scheduler.schedule(p, 9, 3, 2);
        scheduler.schedule(p, 9, 3, 0);
        scheduler.schedule(p, 9, 3, 0);
        assert_eq!(scheduler.len(), 4);
        // Ticks 1 and 2 produce nothing.
        assert!(scheduler.advance().is_empty());
        assert!(scheduler.advance().is_empty());
        let due = scheduler.advance(); // tick 3
        assert_eq!(due.len(), 3);
        assert_eq!(due[0].priority, 0);
        assert_eq!(due[1].priority, 0);
        assert_eq!(due[2].priority, 2);
        assert_eq!(due[2].block_id, 9);
        assert!(scheduler.advance().is_empty()); // tick 4
        let due = scheduler.advance(); // tick 5
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].block_id, 8);
        assert!(scheduler.is_empty());
    }

    #[test]
    fn cancel_and_reschedule() {
        let mut scheduler = TickScheduler::new();
        let p = BlockPos::new(0, 64, 0);
        scheduler.schedule(p, 8, 1, 0);
        scheduler.schedule(p, 8, 2, 0);
        scheduler.schedule(p, 9, 1, 0);
        assert!(scheduler.is_scheduled(p, 8));
        assert_eq!(scheduler.cancel(p, 8), 2);
        assert!(!scheduler.is_scheduled(p, 8));
        let due = scheduler.advance();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].block_id, 9);
    }

    #[test]
    fn zero_delay_runs_at_current_tick() {
        let mut scheduler = TickScheduler::new();
        scheduler.schedule(BlockPos::new(0, 0, 0), 8, 0, 0);
        assert_eq!(scheduler.take_due().len(), 1);
        assert_eq!(scheduler.next_trigger_tick(), None);
    }

    #[test]
    fn update_queue_preserves_order_and_caps_size() {
        let mut q = UpdateQueue::default();
        let src = BlockPos::new(0, 0, 0);
        for i in 0..70_000i32 {
            let pos = BlockPos::new(i, 0, 0);
            q.push(NeighborUpdate {
                pos,
                source: src,
                old_state: rc_core::BlockState::AIR,
                new_state: rc_core::BlockState::new(1, 0),
            });
        }
        assert_eq!(q.len(), 65_536);
        let first = q.pop().unwrap();
        assert_eq!(first.pos.x, 70_000 - 65_536);
        let batch = q.drain(10);
        assert_eq!(batch.len(), 10);
        assert_eq!(batch[0].pos.x, first.pos.x + 1);
    }

    #[test]
    fn negative_delays_clamp_and_current_tick_can_be_set() {
        let mut scheduler = TickScheduler::new();
        let p = BlockPos::new(4, 5, 6);
        assert_eq!(scheduler.schedule(p, 1, -10, 0), 0);
        assert_eq!(scheduler.take_due().len(), 1);
        scheduler.set_current_tick(41);
        assert_eq!(scheduler.current_tick(), 41);
        scheduler.schedule(p, 1, 1, 0);
        scheduler.schedule(p, 2, 0, 0);
        let due = scheduler.advance();
        assert_eq!(due.len(), 2);
        // Due at tick 41 runs before the tick-42 entry.
        assert_eq!(due[0].block_id, 2);
        assert_eq!(due[1].block_id, 1);
        assert!(scheduler.is_empty());
        scheduler.schedule(p, 3, 5, 0);
        assert_eq!(scheduler.next_trigger_tick(), Some(47));
        scheduler.clear();
        assert!(scheduler.is_empty());
        assert_eq!(scheduler.next_trigger_tick(), None);
    }
}
