//! Shared 2048 rules and the single Apex solver.
pub mod apex;
pub mod mobile;
mod movement;
pub mod protocol;

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Row-major powers of two: 0 = empty, 1 = 2, 2 = 4, ... 31 = 2147483648.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Board(pub [u8; 16]);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Move(Direction),
    Undo,
    Stop,
}

impl Direction {
    pub const ALL: [Self; 4] = [Self::Down, Self::Left, Self::Right, Self::Up];
    pub fn name(self) -> &'static str {
        match self {
            Self::Up => "UP",
            Self::Down => "DOWN",
            Self::Left => "LEFT",
            Self::Right => "RIGHT",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UndoMode {
    RepeatSpawn,
    FreshSpawn,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Snapshot {
    board: Board,
    score: u64,
    moves: u32,
    rng: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Game {
    pub board: Board,
    pub score: u64,
    pub moves: u32,
    pub undos: u32,
    pub undo_mode: UndoMode,
    rng: u64,
    history: VecDeque<Snapshot>,
}

impl Board {
    pub fn from_values(values: [u32; 16]) -> Result<Self, &'static str> {
        let mut out = [0; 16];
        for (i, v) in values.into_iter().enumerate() {
            if v != 0 && (v < 2 || !v.is_power_of_two()) {
                return Err("tiles must be 0 or powers of two >= 2");
            }
            out[i] = if v == 0 { 0 } else { v.ilog2() as u8 };
        }
        Ok(Self(out))
    }
    pub fn values(self) -> [u32; 16] {
        self.0.map(|e| if e == 0 { 0 } else { 1u32 << e })
    }
    pub fn max_tile(self) -> u32 {
        self.values().into_iter().max().unwrap_or(0)
    }
    pub fn empty_count(self) -> usize {
        self.0.iter().filter(|&&v| v == 0).count()
    }
    pub fn sum(self) -> u64 {
        self.values().iter().map(|&v| u64::from(v)).sum()
    }
    pub fn is_over(self) -> bool {
        if self.0.iter().all(|&e| e == 0) {
            return true;
        }
        if self.0.contains(&0) {
            return false;
        }
        for i in 0..16 {
            if self.0[i] < 31
                && ((i % 4 < 3 && self.0[i] == self.0[i + 1])
                    || (i < 12 && self.0[i] == self.0[i + 4]))
            {
                return false;
            }
        }
        true
    }
    /// No random spawn here. Every original tile merges at most once.
    pub fn slide(self, direction: Direction) -> Option<(Self, u64)> {
        self.slide_with_merges(direction)
            .map(|(board, score, _)| (board, score))
    }
    /// The mask marks only newly merged destination cells, not moved tiles.
    pub(crate) fn slide_with_merges(self, direction: Direction) -> Option<(Self, u64, u16)> {
        self.slide_metadata(direction, 0)
            .map(|(b, s, m, _)| (b, s, m))
    }
    /// Follow selected source tiles through compression and merging.
    pub(crate) fn slide_tracking(
        self,
        direction: Direction,
        tracked: u16,
    ) -> Option<(Self, u64, u16)> {
        self.slide_metadata(direction, tracked)
            .map(|(b, s, _, t)| (b, s, t))
    }
    pub(crate) fn slide_metadata(
        self,
        direction: Direction,
        tracked: u16,
    ) -> Option<(Self, u64, u16, u16)> {
        self.slide_scalar(direction, tracked)
    }
    pub(crate) fn slide_tracking_pair(
        self,
        direction: Direction,
        first: u16,
        second: u16,
    ) -> Option<(Self, u64, u16, [u16; 2])> {
        movement::scalar(self, direction, first, second)
    }
    #[cfg(test)]
    fn slide_metadata_reference(
        self,
        direction: Direction,
        tracked: u16,
    ) -> Option<(Self, u64, u16, u16)> {
        let mut next = self;
        let mut score = 0;
        let mut merged = 0u16;
        let mut tracked_next = 0u16;
        for line in 0..4 {
            let indices: [usize; 4] = std::array::from_fn(|k| match direction {
                Direction::Left => line * 4 + k,
                Direction::Right => line * 4 + 3 - k,
                Direction::Up => k * 4 + line,
                Direction::Down => (3 - k) * 4 + line,
            });
            let mut packed = [0; 4];
            let mut packed_tracking = [false; 4];
            let mut n = 0;
            for i in indices {
                if self.0[i] != 0 {
                    packed[n] = self.0[i];
                    packed_tracking[n] = tracked & (1 << i) != 0;
                    n += 1;
                }
            }
            let mut output = [0; 4];
            let (mut src, mut dst) = (0, 0);
            while src < n {
                let value = packed[src];
                if src + 1 < n && packed[src + 1] == value && value < 31 {
                    output[dst] = value + 1;
                    score += 1u64 << (value + 1);
                    merged |= 1 << indices[dst];
                    if packed_tracking[src] || packed_tracking[src + 1] {
                        tracked_next |= 1 << indices[dst];
                    }
                    src += 2;
                } else {
                    output[dst] = value;
                    if packed_tracking[src] {
                        tracked_next |= 1 << indices[dst];
                    }
                    src += 1;
                }
                dst += 1;
            }
            for (k, i) in indices.into_iter().enumerate() {
                next.0[i] = output[k];
            }
        }
        (next != self).then_some((next, score, merged, tracked_next))
    }
    fn slide_scalar(self, direction: Direction, tracked: u16) -> Option<(Self, u64, u16, u16)> {
        let mut next = self;
        let mut score = 0;
        let mut merged = 0u16;
        let mut tracked_next = 0u16;
        for line in 0..4 {
            let indices: [usize; 4] = std::array::from_fn(|k| match direction {
                Direction::Left => line * 4 + k,
                Direction::Right => line * 4 + 3 - k,
                Direction::Up => k * 4 + line,
                Direction::Down => (3 - k) * 4 + line,
            });
            let mut packed = [0; 4];
            let mut packed_tracking = [false; 4];
            let mut n = 0;
            for i in indices {
                if self.0[i] != 0 {
                    packed[n] = self.0[i];
                    packed_tracking[n] = tracked & (1 << i) != 0;
                    n += 1;
                }
            }
            let mut output = [0; 4];
            let (mut src, mut dst) = (0, 0);
            while src < n {
                let value = packed[src];
                if src + 1 < n && packed[src + 1] == value && value < 31 {
                    output[dst] = value + 1;
                    score += 1u64 << (value + 1);
                    merged |= 1 << indices[dst];
                    if packed_tracking[src] || packed_tracking[src + 1] {
                        tracked_next |= 1 << indices[dst];
                    }
                    src += 2;
                } else {
                    output[dst] = value;
                    if packed_tracking[src] {
                        tracked_next |= 1 << indices[dst];
                    }
                    src += 1;
                }
                dst += 1;
            }
            for (k, i) in indices.into_iter().enumerate() {
                next.0[i] = output[k];
            }
        }
        (next != self).then_some((next, score, merged, tracked_next))
    }
    /// Accept exactly one legal spawn following a slide (for OCR verification).
    pub fn is_spawn_of(self, after_slide: Self) -> bool {
        let mut additions = 0;
        for i in 0..16 {
            if self.0[i] != after_slide.0[i] {
                if after_slide.0[i] != 0 || !matches!(self.0[i], 1 | 2) {
                    return false;
                }
                additions += 1;
            }
        }
        additions == 1
    }
}

impl Game {
    pub fn new(seed: u64) -> Self {
        let mut game = Self {
            board: Board::default(),
            score: 0,
            moves: 0,
            undos: 0,
            undo_mode: UndoMode::FreshSpawn,
            rng: seed.max(1),
            history: VecDeque::new(),
        };
        game.spawn();
        game.spawn();
        game
    }
    fn random(&mut self) -> u64 {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        self.rng.wrapping_mul(2685821657736338717)
    }
    fn spawn(&mut self) {
        let empty: Vec<_> = (0..16).filter(|&i| self.board.0[i] == 0).collect();
        if empty.is_empty() {
            return;
        }
        let index = empty[(self.random() % empty.len() as u64) as usize];
        self.board.0[index] = if self.random().is_multiple_of(10) {
            2
        } else {
            1
        };
    }
    pub fn play(&mut self, direction: Direction) -> bool {
        let Some((board, score)) = self.board.slide(direction) else {
            return false;
        };
        if self.history.len() == 256 {
            self.history.pop_front();
        }
        self.history.push_back(Snapshot {
            board: self.board,
            score: self.score,
            moves: self.moves,
            rng: self.rng,
        });
        self.board = board;
        self.score = self.score.saturating_add(score);
        self.moves = self.moves.saturating_add(1);
        self.spawn();
        true
    }
    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }
    /// Only the immediately preceding board; does not expose RNG or older history.
    pub fn undo_board(&self) -> Option<Board> {
        self.history.back().map(|snapshot| snapshot.board)
    }
    pub fn undo(&mut self) -> bool {
        let Some(old) = self.history.pop_back() else {
            return false;
        };
        self.board = old.board;
        self.score = old.score;
        self.moves = old.moves;
        self.undos = self.undos.saturating_add(1);
        if self.undo_mode == UndoMode::RepeatSpawn {
            self.rng = old.rng;
        }
        true
    }
    /// Save games are untrusted input. Validate before any shifting/indexing.
    pub fn validate(&self) -> bool {
        self.rng != 0
            && self.board.0.iter().all(|&v| v <= 31)
            && self.history.len() <= 256
            && self
                .history
                .iter()
                .all(|s| s.rng != 0 && s.board.0.iter().all(|&v| v <= 31))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merge_masks_mark_destinations_in_all_directions() {
        let horizontal = row([2, 2, 2, 2]);
        assert_eq!(
            horizontal.slide_with_merges(Direction::Left).unwrap().2,
            0b11
        );
        assert_eq!(
            horizontal.slide_with_merges(Direction::Right).unwrap().2,
            0b1100
        );
        let vertical =
            Board::from_values([2, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0]).unwrap();
        assert_eq!(
            vertical.slide_with_merges(Direction::Up).unwrap().2,
            (1 << 0) | (1 << 4)
        );
        assert_eq!(
            vertical.slide_with_merges(Direction::Down).unwrap().2,
            (1 << 8) | (1 << 12)
        );
    }
    fn row(values: [u32; 4]) -> Board {
        let mut b = [0; 16];
        b[..4].copy_from_slice(&values);
        Board::from_values(b).unwrap()
    }
    #[test]
    fn merges_once() {
        let (b, s) = row([2, 2, 2, 2]).slide(Direction::Left).unwrap();
        assert_eq!(&b.values()[..4], &[4, 4, 0, 0]);
        assert_eq!(s, 8);
        let (b, s) = row([2, 2, 4, 0]).slide(Direction::Left).unwrap();
        assert_eq!(&b.values()[..4], &[4, 4, 0, 0]);
        assert_eq!(s, 4);
    }
    #[test]
    fn reverse_and_vertical() {
        let (b, s) = row([2, 0, 2, 4]).slide(Direction::Right).unwrap();
        assert_eq!(&b.values()[..4], &[0, 0, 4, 4]);
        assert_eq!(s, 4);
        let b = Board([1, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0]);
        let (b, s) = b.slide(Direction::Down).unwrap();
        assert_eq!([b.0[0], b.0[4], b.0[8], b.0[12]], [0, 0, 2, 3]);
        assert_eq!(s, 12);
    }
    #[test]
    fn no_op_does_not_spawn_or_save() {
        let mut g = Game::new(5);
        g.board = row([2, 4, 8, 16]);
        let before = g.clone();
        assert!(!g.play(Direction::Left));
        assert_eq!(g.board, before.board);
        assert!(!g.can_undo());
    }
    #[test]
    fn undo_restores_score_and_rng() {
        let mut g = Game::new(42);
        g.undo_mode = UndoMode::RepeatSpawn;
        let before = g.clone();
        let d = Direction::ALL
            .into_iter()
            .find(|&d| g.board.slide(d).is_some())
            .unwrap();
        g.play(d);
        let after = g.board;
        assert!(g.undo());
        assert_eq!(g.board, before.board);
        assert_eq!(g.score, before.score);
        g.play(d);
        assert_eq!(g.board, after);
    }
    #[test]
    fn fresh_spawn_can_change() {
        let mut g = Game::new(42);
        let d = Direction::ALL
            .into_iter()
            .find(|&d| g.board.slide(d).is_some())
            .unwrap();
        g.play(d);
        let first = g.board;
        let mut changed = false;
        for _ in 0..20 {
            g.undo();
            g.play(d);
            changed |= g.board != first;
        }
        assert!(changed);
    }
    #[test]
    fn terminal_and_high_tiles() {
        let b = Board([1, 2, 1, 2, 2, 1, 2, 1, 1, 2, 1, 2, 2, 1, 2, 1]);
        assert!(b.is_over());
        assert_eq!(Board([31; 16]).max_tile(), 2147483648);
        assert!(Board([31; 16]).is_over());
        assert!(Board::from_values([3; 16]).is_err());
    }
    #[test]
    fn all_rows_conserve_mass_and_merge_score() {
        for encoded in 0u32..65536 {
            let b = Board(std::array::from_fn(|i| {
                if i < 4 {
                    ((encoded >> (i * 4)) & 15) as u8
                } else {
                    0
                }
            }));
            for d in Direction::ALL {
                if let Some((after, _)) = b.slide(d) {
                    assert_eq!(after.sum(), b.sum());
                    assert!(after.empty_count() >= b.empty_count());
                }
            }
        }
    }
    #[test]
    fn spawn_validation() {
        let a = row([2, 0, 0, 0]);
        assert!(row([2, 4, 0, 0]).is_spawn_of(a));
        assert!(!row([4, 2, 0, 0]).is_spawn_of(a));
        assert!(!a.is_spawn_of(a));
    }
}
