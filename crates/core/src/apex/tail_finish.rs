//! Exact Bellman-optimal Stochastic MDP completion in the last five to seven working cells,
//! with bounded 2-spawn-first fallback for the full 7-cell region when cell 5 <= 16.
use super::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

const WORK5: [usize; 5] = [7, 3, 2, 1, 0];
const N5: usize = 7 * 7 * 7 * 7 * 7;

const WORK6: [usize; 6] = [6, 7, 3, 2, 1, 0];
const N6: usize = 8 * 8 * 8 * 8 * 8 * 8;

const SEVEN: [usize; 7] = [0, 1, 2, 3, 5, 6, 7];

const INF_COST: f32 = 1e18;
/// Physical action cost of one Undo cycle (1 Undo + 1 re-swipe = 2 actions vs 1 normal move).
const UNDO_PENALTY: f32 = 2.0;

static CACHE: OnceLock<Mutex<FxHashMap<Board, Option<main_delivery::Plan>>>> = OnceLock::new();

#[inline(always)]
fn slide_line4(line: [u8; 4]) -> ([u8; 4], bool) {
    let mut packed = [0u8; 4];
    let mut n = 0usize;
    for &v in &line {
        if v != 0 {
            packed[n] = v;
            n += 1;
        }
    }
    let mut out = [0u8; 4];
    let (mut src, mut dst) = (0usize, 0usize);
    while src < n {
        let v = packed[src];
        if src + 1 < n && packed[src + 1] == v && v < 31 {
            out[dst] = v + 1;
            src += 2;
        } else {
            out[dst] = v;
            src += 1;
        }
        dst += 1;
    }
    (out, out != line)
}

#[inline(always)]
fn encode5(c: [u8; 5]) -> usize {
    ((((c[0] as usize * 7 + c[1] as usize) * 7 + c[2] as usize) * 7 + c[3] as usize) * 7)
        + c[4] as usize
}

#[inline(always)]
fn decode5(mut idx: usize) -> [u8; 5] {
    let mut c = [0u8; 5];
    for i in (0..5).rev() {
        c[i] = (idx % 7) as u8;
        idx /= 7;
    }
    c
}

#[inline(always)]
fn encode6(c: [u8; 6]) -> usize {
    (c[0] as usize)
        | ((c[1] as usize) << 3)
        | ((c[2] as usize) << 6)
        | ((c[3] as usize) << 9)
        | ((c[4] as usize) << 12)
        | ((c[5] as usize) << 15)
}

#[inline(always)]
fn decode6(idx: usize) -> [u8; 6] {
    [
        (idx & 7) as u8,
        ((idx >> 3) & 7) as u8,
        ((idx >> 6) & 7) as u8,
        ((idx >> 9) & 7) as u8,
        ((idx >> 12) & 7) as u8,
        ((idx >> 15) & 7) as u8,
    ]
}

#[inline(always)]
fn mass_slice(c: &[u8]) -> u32 {
    let mut s = 0u32;
    for &e in c {
        if e != 0 {
            s += 1u32 << e;
        }
    }
    s
}

/// Exact Bellman optimality with single-move Undo rejection sampling.
/// Minimizes expected physical actions `E[moves + UNDO_PENALTY * undos]`.
#[inline]
fn bellman_undo(outcomes: &mut [(f32, f32)]) -> (f32, f32) {
    outcomes.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
    let mut best_q = INF_COST;
    let mut p_acc = 0.0f32;
    let mut pv_acc = 0.0f32;
    for &(p, v) in outcomes.iter() {
        if v >= INF_COST * 0.5 {
            break;
        }
        p_acc += p;
        pv_acc += p * v;
        let q = (1.0 + UNDO_PENALTY * (1.0 - p_acc) + pv_acc) / p_acc;
        if q < best_q {
            best_q = q;
        }
    }
    if best_q >= INF_COST * 0.5 {
        (INF_COST, -1.0)
    } else {
        (best_q, best_q + UNDO_PENALTY + 1e-4)
    }
}

#[inline]
fn slide5(c: [u8; 5], dir: Direction) -> Option<[u8; 5]> {
    match dir {
        Direction::Left => {
            let (r0, ch0) = slide_line4([c[4], c[3], c[2], c[1]]);
            ch0.then_some([c[0], r0[3], r0[2], r0[1], r0[0]])
        }
        Direction::Right => {
            if c[0] == 0 {
                return None;
            }
            let (r0, ch0) = slide_line4([c[1], c[2], c[3], c[4]]);
            ch0.then_some([c[0], r0[0], r0[1], r0[2], r0[3]])
        }
        Direction::Down => {
            let (n7, n3, ch3) = if c[0] == 0 && c[1] == 0 {
                (0, 0, false)
            } else if c[0] == 0 {
                (c[1], 0, true)
            } else if c[1] == 0 {
                (c[0], 0, false)
            } else if c[0] == c[1] {
                (c[0] + 1, 0, true)
            } else {
                (c[0], c[1], false)
            };
            ch3.then_some([n7, n3, c[2], c[3], c[4]])
        }
        Direction::Up => None,
    }
}

#[inline]
fn slide6(c: [u8; 6], dir: Direction, cell5_val: Option<u8>) -> Option<([u8; 6], bool)> {
    match dir {
        Direction::Left => {
            let (r0, ch0) = slide_line4([c[5], c[4], c[3], c[2]]);
            let mut merged5 = false;
            let (n6, n7, ch1) = if let Some(v5) = cell5_val {
                if c[0] == 0 && c[1] == 0 {
                    (0, 0, false)
                } else if c[0] == 0 {
                    if c[1] == v5 {
                        merged5 = true;
                        (0, 0, true)
                    } else {
                        (c[1], 0, true)
                    }
                } else if c[0] == v5 {
                    merged5 = true;
                    (c[1], 0, true)
                } else if c[1] == 0 {
                    (c[0], 0, false)
                } else if c[0] == c[1] {
                    (c[0] + 1, 0, true)
                } else {
                    (c[0], c[1], false)
                }
            } else if c[0] == 0 && c[1] == 0 {
                (0, 0, false)
            } else if c[0] == 0 {
                (c[1], 0, true)
            } else if c[1] == 0 {
                (c[0], 0, false)
            } else if c[0] == c[1] {
                (c[0] + 1, 0, true)
            } else {
                (c[0], c[1], false)
            };
            if !ch0 && !ch1 {
                return None;
            }
            Some(([n6, n7, r0[3], r0[2], r0[1], r0[0]], merged5))
        }
        Direction::Right => {
            if c[0] == 0 || c[1] == 0 || c[0] == c[1] {
                return None;
            }
            if let Some(v5) = cell5_val
                && c[0] == v5
            {
                return None;
            }
            let (r0, ch0) = slide_line4([c[2], c[3], c[4], c[5]]);
            ch0.then_some(([c[0], c[1], r0[0], r0[1], r0[2], r0[3]], false))
        }
        Direction::Down => {
            let mut merged5 = false;
            let mut n1 = c[4];
            if let Some(v5) = cell5_val
                && c[4] == v5
                && v5 > 0
            {
                merged5 = true;
                n1 = 0;
            }
            let (n6, n2, ch2) = if c[0] == 0 && c[3] == 0 {
                (0, 0, false)
            } else if c[0] == 0 {
                (c[3], 0, true)
            } else if c[3] == 0 {
                (c[0], 0, false)
            } else if c[0] == c[3] {
                (c[0] + 1, 0, true)
            } else {
                (c[0], c[3], false)
            };
            let (n7, n3, ch3) = if c[1] == 0 && c[2] == 0 {
                (0, 0, false)
            } else if c[1] == 0 {
                (c[2], 0, true)
            } else if c[2] == 0 {
                (c[1], 0, false)
            } else if c[1] == c[2] {
                (c[1] + 1, 0, true)
            } else {
                (c[1], c[2], false)
            };
            if !ch2 && !ch3 && !merged5 {
                return None;
            }
            Some(([n6, n7, n3, n2, n1, c[5]], merged5))
        }
        Direction::Up => None,
    }
}

struct TailMdp {
    finish5: Vec<f32>,
    finish6: Vec<f32>,
    finish6_build256: Vec<f32>,
    finish6_build128: Vec<f32>,
    finish6_build64: Vec<f32>,
    finish6_build32: Vec<f32>,
    finish6_build16: Vec<f32>,
    promote_exit256: Vec<f32>,
    promote256_128: Vec<f32>,
    promote256_64: Vec<f32>,
    promote256_32: Vec<f32>,
    promote256_16: Vec<f32>,
    promote256_8: Vec<f32>,
    promote_exit128: Vec<f32>,
    promote128_64: Vec<f32>,
    promote128_32: Vec<f32>,
    promote128_16: Vec<f32>,
    promote_exit64: Vec<f32>,
    promote64_32: Vec<f32>,
}

static TAIL_MDP: OnceLock<TailMdp> = OnceLock::new();

#[inline(always)]
fn tail_mdp() -> &'static TailMdp {
    TAIL_MDP.get_or_init(TailMdp::build)
}

impl TailMdp {
    fn build() -> Self {
        let mut finish5 = vec![INF_COST; N5];
        let goal5 = encode5([6, 5, 4, 3, 2]);
        finish5[goal5] = 0.0;

        let mut by_mass5: Vec<Vec<usize>> = vec![Vec::new(); 63];
        for idx in 0..N5 {
            let c = decode5(idx);
            let m = mass_slice(&c);
            if m <= 124 && idx != goal5 {
                by_mass5[(m / 2) as usize].push(idx);
            }
        }
        let mut buf = [(0.0f32, 0.0f32); 12];
        for m2 in (0..=62).rev() {
            for &idx in &by_mass5[m2] {
                let c = decode5(idx);
                let mut best = INF_COST;
                for dir in [Direction::Down, Direction::Left, Direction::Right] {
                    let Some(slid) = slide5(c, dir) else {
                        continue;
                    };
                    if slid.iter().any(|&v| v > 6) {
                        continue;
                    }
                    let empties = slid.iter().filter(|&&v| v == 0).count();
                    if empties == 0 {
                        continue;
                    }
                    let mut k = 0;
                    let inv = 1.0 / empties as f32;
                    for slot in 0..5 {
                        if slid[slot] != 0 {
                            continue;
                        }
                        for (e, prob) in [(1u8, 0.9 * inv), (2u8, 0.1 * inv)] {
                            let mut after = slid;
                            after[slot] = e;
                            let v = if mass_slice(&after) <= 124 {
                                finish5[encode5(after)]
                            } else {
                                INF_COST
                            };
                            buf[k] = (prob, v);
                            k += 1;
                        }
                    }
                    let (q, _) = bellman_undo(&mut buf[..k]);
                    if q < best {
                        best = q;
                    }
                }
                finish5[idx] = best;
            }
        }

        let mut finish6 = vec![INF_COST; N6];
        let mut by_mass6: Vec<Vec<usize>> = vec![Vec::new(); 127];
        for (idx, slot) in finish6.iter_mut().enumerate() {
            let c = decode6(idx);
            let m = mass_slice(&c);
            if m > 252 {
                continue;
            }
            if c[0] == 7 {
                if c[1..].iter().all(|&v| v <= 6) {
                    *slot = finish5[encode5([c[1], c[2], c[3], c[4], c[5]])];
                }
            } else {
                by_mass6[(m / 2) as usize].push(idx);
            }
        }
        let mut buf6 = [(0.0f32, 0.0f32); 14];
        for m2 in (0..=126).rev() {
            for &idx in &by_mass6[m2] {
                let c = decode6(idx);
                let mut best = INF_COST;
                for dir in [Direction::Down, Direction::Left, Direction::Right] {
                    let Some((slid, _)) = slide6(c, dir, None) else {
                        continue;
                    };
                    if slid.iter().any(|&v| v > 7) {
                        continue;
                    }
                    let empties = slid.iter().filter(|&&v| v == 0).count();
                    if empties == 0 {
                        continue;
                    }
                    let mut k = 0;
                    let inv = 1.0 / empties as f32;
                    for slot in 0..6 {
                        if slid[slot] != 0 {
                            continue;
                        }
                        for (e, prob) in [(1u8, 0.9 * inv), (2u8, 0.1 * inv)] {
                            let mut after = slid;
                            after[slot] = e;
                            let v = if mass_slice(&after) <= 252 {
                                finish6[encode6(after)]
                            } else {
                                INF_COST
                            };
                            buf6[k] = (prob, v);
                            k += 1;
                        }
                    }
                    let (q, _) = bellman_undo(&mut buf6[..k]);
                    if q < best {
                        best = q;
                    }
                }
                finish6[idx] = best;
            }
        }

        let finish6_build256 = Self::solve_build6(7, 380, 252, &finish6);
        let finish6_build128 = Self::solve_build6(6, 444, 380, &finish6_build256);
        let finish6_build64 = Self::solve_build6(5, 476, 444, &finish6_build128);
        let finish6_build32 = Self::solve_build6(4, 96, 476, &finish6_build64);
        let finish6_build16 = Self::solve_build6(3, 48, 96, &finish6_build32);

        let promote_exit256 = Self::promote_exit(8);
        let promote256_128 = Self::solve_build6(7, 328, 200, &promote_exit256);
        let promote256_64 = Self::solve_build6(6, 384, 328, &promote256_128);
        let promote256_32 = Self::solve_build6(5, 192, 384, &promote256_64);
        let promote256_16 = Self::solve_build6(4, 96, 192, &promote256_32);
        let promote256_8 = Self::solve_build6(3, 48, 96, &promote256_16);

        let promote_exit128 = Self::promote_exit(7);
        let promote128_64 = Self::solve_build6(6, 168, 104, &promote_exit128);
        let promote128_32 = Self::solve_build6(5, 192, 168, &promote128_64);
        let promote128_16 = Self::solve_build6(4, 96, 192, &promote128_32);

        let promote_exit64 = Self::promote_exit(6);
        let promote64_32 = Self::solve_build6(5, 84, 52, &promote_exit64);

        Self {
            finish5,
            finish6,
            finish6_build256,
            finish6_build128,
            finish6_build64,
            finish6_build32,
            finish6_build16,
            promote_exit256,
            promote256_128,
            promote256_64,
            promote256_32,
            promote256_16,
            promote256_8,
            promote_exit128,
            promote128_64,
            promote128_32,
            promote128_16,
            promote_exit64,
            promote64_32,
        }
    }

    /// Clean exit states after merging `v5 + v5 -> v4` at cell 5 so the very next
    /// `Left` merges `v4 + v4 -> v4 + 1` at cell 4 with clean working space.
    fn promote_exit(v4: u8) -> Vec<f32> {
        let max_tile = v4 - 2;
        let max_mass = match v4 {
            8 => 200,
            7 => 104,
            _ => 52,
        };
        let mut vals = vec![INF_COST; N6];
        for (idx, slot) in vals.iter_mut().enumerate() {
            let c = decode6(idx);
            if c.iter().all(|&v| v <= max_tile) && c.contains(&0) && mass_slice(&c) <= max_mass {
                *slot = 0.0;
            }
        }
        vals
    }

    /// Exact Bellman-optimal table for cell 5 == `v5`, building a matching `v5` in WORK6
    /// and merging into cell 5 -> `v5 + 1`, chaining directly into `next_stage`!
    fn solve_build6(v5: u8, max_m: u32, next_max_m: u32, next_stage: &[f32]) -> Vec<f32> {
        let mut vals = vec![INF_COST; N6];
        let mut by_mass: Vec<Vec<usize>> = vec![Vec::new(); (max_m / 2) as usize + 1];
        for idx in 0..N6 {
            let c = decode6(idx);
            if c.iter().any(|&v| v > v5) {
                continue;
            }
            let m = mass_slice(&c);
            if m <= max_m {
                by_mass[(m / 2) as usize].push(idx);
            }
        }
        let mut buf6 = [(0.0f32, 0.0f32); 14];
        for m2 in (0..=(max_m / 2) as usize).rev() {
            for &idx in &by_mass[m2] {
                let c = decode6(idx);
                let mut best = INF_COST;
                for dir in [Direction::Down, Direction::Left, Direction::Right] {
                    let Some((slid, merged5)) = slide6(c, dir, Some(v5)) else {
                        continue;
                    };
                    if slid.iter().any(|&v| v > v5) {
                        continue;
                    }
                    let empties = slid.iter().filter(|&&v| v == 0).count();
                    if empties == 0 {
                        continue;
                    }
                    let mut k = 0;
                    let inv = 1.0 / empties as f32;
                    for slot in 0..6 {
                        if slid[slot] != 0 {
                            continue;
                        }
                        for (e, prob) in [(1u8, 0.9 * inv), (2u8, 0.1 * inv)] {
                            let mut after = slid;
                            after[slot] = e;
                            let m = mass_slice(&after);
                            let v = if merged5 {
                                if m <= next_max_m {
                                    next_stage[encode6(after)]
                                } else {
                                    INF_COST
                                }
                            } else if m <= max_m {
                                vals[encode6(after)]
                            } else {
                                INF_COST
                            };
                            buf6[k] = (prob, v);
                            k += 1;
                        }
                    }
                    let (q, _) = bellman_undo(&mut buf6[..k]);
                    if q < best {
                        best = q;
                    }
                }
                vals[idx] = best;
            }
        }
        vals
    }
}

#[derive(Clone, Copy, Debug)]
enum TailStage {
    Finish5,
    Finish6,
    Build256,
    Build128,
    Build64,
    Build32,
    Build16,
    Promote256_128,
    Promote256_64,
    Promote256_32,
    Promote256_16,
    Promote256_8,
    Promote128_64,
    Promote128_32,
    Promote128_16,
    Promote64_32,
}

pub(super) fn is_final9(board: Board) -> bool {
    board.0[12] == 17
        && SNAKE[..9]
            .iter()
            .enumerate()
            .all(|(n, &i)| board.0[i] == 17 - n as u8)
        && SEVEN.iter().all(|&i| board.0[i] <= 8)
        && !board.is_over()
}

fn is_locked_lower8(board: Board) -> bool {
    board.0[12] >= 12
        && !board.is_over()
        && mobility::prefix_mask(board) & 0xff00 == 0xff00
        && board.0[8] > board.0[4]
}

fn detect_stage(board: Board) -> Option<TailStage> {
    let m = tail_mdp();
    if is_final9(board) {
        if board.0[5] == 8 && board.0[6] == 7 {
            let c5 = [board.0[7], board.0[3], board.0[2], board.0[1], board.0[0]];
            if c5.iter().all(|&v| v <= 6)
                && mass_slice(&c5) <= 124
                && m.finish5[encode5(c5)] < INF_COST * 0.5
            {
                return Some(TailStage::Finish5);
            }
            return None;
        }
        let c6 = [
            board.0[6], board.0[7], board.0[3], board.0[2], board.0[1], board.0[0],
        ];
        let cm = mass_slice(&c6);
        return match board.0[5] {
            8 => {
                (c6.iter().all(|&v| v <= 7) && cm <= 252 && m.finish6[encode6(c6)] < INF_COST * 0.5)
                    .then_some(TailStage::Finish6)
            }
            7 => (c6.iter().all(|&v| v <= 7)
                && cm <= 380
                && m.finish6_build256[encode6(c6)] < INF_COST * 0.5)
                .then_some(TailStage::Build256),
            6 => (c6.iter().all(|&v| v <= 6)
                && cm <= 444
                && m.finish6_build128[encode6(c6)] < INF_COST * 0.5)
                .then_some(TailStage::Build128),
            5 => (c6.iter().all(|&v| v <= 5)
                && cm <= 476
                && m.finish6_build64[encode6(c6)] < INF_COST * 0.5)
                .then_some(TailStage::Build64),
            4 => (c6.iter().all(|&v| v <= 4)
                && cm <= 96
                && m.finish6_build32[encode6(c6)] < INF_COST * 0.5)
                .then_some(TailStage::Build32),
            3 => (c6.iter().all(|&v| v <= 3)
                && cm <= 48
                && m.finish6_build16[encode6(c6)] < INF_COST * 0.5)
                .then_some(TailStage::Build16),
            _ => None,
        };
    }
    if !is_locked_lower8(board) {
        return None;
    }
    let c6 = [
        board.0[6], board.0[7], board.0[3], board.0[2], board.0[1], board.0[0],
    ];
    let cm = mass_slice(&c6);
    match (board.0[4], board.0[5]) {
        (8, 7) => (c6.iter().all(|&v| v <= 7)
            && cm <= 328
            && m.promote256_128[encode6(c6)] < INF_COST * 0.5)
            .then_some(TailStage::Promote256_128),
        (8, 6) => (c6.iter().all(|&v| v <= 6)
            && cm <= 384
            && m.promote256_64[encode6(c6)] < INF_COST * 0.5)
            .then_some(TailStage::Promote256_64),
        (8, 5) => (c6.iter().all(|&v| v <= 5)
            && cm <= 192
            && m.promote256_32[encode6(c6)] < INF_COST * 0.5)
            .then_some(TailStage::Promote256_32),
        (8, 4) => (c6.iter().all(|&v| v <= 4)
            && cm <= 96
            && m.promote256_16[encode6(c6)] < INF_COST * 0.5)
            .then_some(TailStage::Promote256_16),
        (8, 3) => {
            (c6.iter().all(|&v| v <= 3) && cm <= 48 && m.promote256_8[encode6(c6)] < INF_COST * 0.5)
                .then_some(TailStage::Promote256_8)
        }
        (7, 6) => (c6.iter().all(|&v| v <= 6)
            && cm <= 168
            && m.promote128_64[encode6(c6)] < INF_COST * 0.5)
            .then_some(TailStage::Promote128_64),
        (7, 5) => (c6.iter().all(|&v| v <= 5)
            && cm <= 192
            && m.promote128_32[encode6(c6)] < INF_COST * 0.5)
            .then_some(TailStage::Promote128_32),
        (7, 4) => (c6.iter().all(|&v| v <= 4)
            && cm <= 96
            && m.promote128_16[encode6(c6)] < INF_COST * 0.5)
            .then_some(TailStage::Promote128_16),
        (6, 5) => {
            (c6.iter().all(|&v| v <= 5) && cm <= 84 && m.promote64_32[encode6(c6)] < INF_COST * 0.5)
                .then_some(TailStage::Promote64_32)
        }
        _ => None,
    }
}

/// Exact Bellman-optimal decision for the final 5-6 cell tail (0.001ms per move!).
/// Returns `(direction, [mask_for_2, mask_for_4], primary_choice)`.
pub(super) fn mdp_decide(board: Board) -> Option<(Direction, [u16; 2], Choice)> {
    let stage = detect_stage(board)?;
    let m = tail_mdp();
    let mut best_dir = None;
    let mut best_q = INF_COST;
    let mut best_thresh = -1.0f32;
    let mut best_outcomes: Vec<(usize, u8, f32)> = Vec::new();

    for dir in [Direction::Down, Direction::Left, Direction::Right] {
        let mut outcomes: Vec<(usize, u8, f32, f32)> = Vec::new();
        match stage {
            TailStage::Finish5 => {
                let c = [board.0[7], board.0[3], board.0[2], board.0[1], board.0[0]];
                let Some(slid) = slide5(c, dir) else {
                    continue;
                };
                if slid.iter().any(|&v| v > 6) {
                    continue;
                }
                let empties = slid.iter().filter(|&&v| v == 0).count();
                if empties == 0 {
                    continue;
                }
                let inv = 1.0 / empties as f32;
                for (slot, &cell) in WORK5.iter().enumerate() {
                    if slid[slot] != 0 {
                        continue;
                    }
                    for (e, prob) in [(1u8, 0.9 * inv), (2u8, 0.1 * inv)] {
                        let mut after_c = slid;
                        after_c[slot] = e;
                        let v = if mass_slice(&after_c) <= 124 {
                            m.finish5[encode5(after_c)]
                        } else {
                            INF_COST
                        };
                        outcomes.push((cell, e, prob, v));
                    }
                }
            }
            TailStage::Finish6
            | TailStage::Build256
            | TailStage::Build128
            | TailStage::Build64
            | TailStage::Build32
            | TailStage::Build16
            | TailStage::Promote256_128
            | TailStage::Promote256_64
            | TailStage::Promote256_32
            | TailStage::Promote256_16
            | TailStage::Promote256_8
            | TailStage::Promote128_64
            | TailStage::Promote128_32
            | TailStage::Promote128_16
            | TailStage::Promote64_32 => {
                let (v5, cur_max, cur_tbl, next_max, next_tbl): (
                    Option<u8>,
                    u32,
                    &[f32],
                    u32,
                    &[f32],
                ) = match stage {
                    TailStage::Finish6 => (None, 252, &m.finish6, 252, &m.finish6),
                    TailStage::Build256 => (Some(7), 380, &m.finish6_build256, 252, &m.finish6),
                    TailStage::Build128 => {
                        (Some(6), 444, &m.finish6_build128, 380, &m.finish6_build256)
                    }
                    TailStage::Build64 => {
                        (Some(5), 476, &m.finish6_build64, 444, &m.finish6_build128)
                    }
                    TailStage::Build32 => {
                        (Some(4), 96, &m.finish6_build32, 476, &m.finish6_build64)
                    }
                    TailStage::Build16 => (Some(3), 48, &m.finish6_build16, 96, &m.finish6_build32),
                    TailStage::Promote256_128 => {
                        (Some(7), 328, &m.promote256_128, 200, &m.promote_exit256)
                    }
                    TailStage::Promote256_64 => {
                        (Some(6), 384, &m.promote256_64, 328, &m.promote256_128)
                    }
                    TailStage::Promote256_32 => {
                        (Some(5), 192, &m.promote256_32, 384, &m.promote256_64)
                    }
                    TailStage::Promote256_16 => {
                        (Some(4), 96, &m.promote256_16, 192, &m.promote256_32)
                    }
                    TailStage::Promote256_8 => (Some(3), 48, &m.promote256_8, 96, &m.promote256_16),
                    TailStage::Promote128_64 => {
                        (Some(6), 168, &m.promote128_64, 104, &m.promote_exit128)
                    }
                    TailStage::Promote128_32 => {
                        (Some(5), 192, &m.promote128_32, 168, &m.promote128_64)
                    }
                    TailStage::Promote128_16 => {
                        (Some(4), 96, &m.promote128_16, 192, &m.promote128_32)
                    }
                    TailStage::Promote64_32 => {
                        (Some(5), 84, &m.promote64_32, 52, &m.promote_exit64)
                    }
                    TailStage::Finish5 => unreachable!(),
                };
                let c = [
                    board.0[6], board.0[7], board.0[3], board.0[2], board.0[1], board.0[0],
                ];
                let Some((slid, merged5)) = slide6(c, dir, v5) else {
                    continue;
                };
                let max_tile = v5.unwrap_or(7);
                if slid.iter().any(|&v| v > max_tile) {
                    continue;
                }
                let empties = slid.iter().filter(|&&v| v == 0).count();
                if empties == 0 {
                    continue;
                }
                let inv = 1.0 / empties as f32;
                for (slot, &cell) in WORK6.iter().enumerate() {
                    if slid[slot] != 0 {
                        continue;
                    }
                    for (e, prob) in [(1u8, 0.9 * inv), (2u8, 0.1 * inv)] {
                        let mut after_c = slid;
                        after_c[slot] = e;
                        let cm = mass_slice(&after_c);
                        let v = if merged5 {
                            if cm <= next_max {
                                next_tbl[encode6(after_c)]
                            } else {
                                INF_COST
                            }
                        } else if cm <= cur_max {
                            cur_tbl[encode6(after_c)]
                        } else {
                            INF_COST
                        };
                        outcomes.push((cell, e, prob, v));
                    }
                }
            }
        }
        if outcomes.is_empty() {
            continue;
        }
        let mut pv: Vec<(f32, f32)> = outcomes.iter().map(|&(_, _, p, v)| (p, v)).collect();
        let (q, thresh) = bellman_undo(&mut pv);
        if q < best_q {
            best_q = q;
            best_thresh = thresh;
            best_dir = Some(dir);
            best_outcomes = outcomes.into_iter().map(|(c, e, _, v)| (c, e, v)).collect();
        }
    }

    let direction = best_dir?;
    if best_q >= INF_COST * 0.5 {
        return None;
    }
    let mut masks = [0u16; 2];
    let mut primary: Option<(u8, f32, usize)> = None;
    for (cell, e, v) in best_outcomes {
        if v <= best_thresh {
            masks[(e - 1) as usize] |= 1u16 << cell;
            // Prefer a 2-spawn as the displayed primary choice; break ties by lowest expected cost.
            if primary.is_none_or(|(pe, pv, pc)| {
                (e < pe) || (e == pe && (v < pv - 1e-4 || ((v - pv).abs() <= 1e-4 && cell < pc)))
            }) {
                primary = Some((e, v, cell));
            }
        }
    }
    let (exponent, _, cell) = primary?;
    Some((
        direction,
        masks,
        Choice {
            direction,
            cell,
            exponent,
        },
    ))
}

/// Roll out a complete ideal-snake certificate directly from the exact MDP policy (0.05ms!).
fn mdp_plan(initial: Board) -> Option<main_delivery::Plan> {
    if !is_final9(initial) {
        return None;
    }
    detect_stage(initial)?;
    let fixed = !SEVEN.iter().fold(0u16, |m, &i| m | (1 << i));
    let mut board = initial;
    let mut steps = VecDeque::new();
    for _ in 0..260 {
        if finish::ideal(board) {
            return Some(main_delivery::Plan {
                finish: true,
                options: Vec::new(),
                recipient: if initial.0[5] == 8 && initial.0[6] == 7 {
                    7
                } else {
                    5
                },
                target: if initial.0[5] == 8 && initial.0[6] == 7 {
                    6
                } else {
                    8
                },
                fixed,
                steps,
            });
        }
        let (dir, _, choice) = mdp_decide(board)?;
        let mut after = board.slide(dir)?.0;
        after.0[choice.cell] = choice.exponent;
        steps.push_back(main_delivery::Step {
            before: board,
            after,
            choice,
        });
        board = after;
    }
    None
}

pub(super) fn choose(board: Board) -> Option<main_delivery::Plan> {
    if !is_final9(board) {
        return None;
    }
    let cache = CACHE.get_or_init(|| Mutex::new(FxHashMap::default()));
    if let Some(result) = cache.lock().unwrap().get(&board) {
        return result.clone();
    }
    let result = mdp_plan(board).or_else(|| {
        if board.0[5] == 8 && board.0[6] == 7 {
            None
        } else {
            search_seven(board)
        }
    });
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 256 {
        cache.clear();
    }
    cache.insert(board, result.clone());
    result
}

fn search_seven(initial: Board) -> Option<main_delivery::Plan> {
    search_seven_inner(initial, true, 1_500_000)
        .or_else(|| search_seven_inner(initial, false, 4_000_000))
}

fn search_seven_inner(
    initial: Board,
    twos_only: bool,
    mut budget: usize,
) -> Option<main_delivery::Plan> {
    let mass = |b: Board| -> u32 {
        SEVEN
            .iter()
            .filter(|&&i| b.0[i] > 0)
            .map(|&i| 1u32 << b.0[i])
            .sum()
    };
    if mass(initial) > 508 {
        return None;
    }
    let fixed = !SEVEN.iter().fold(0u16, |m, &i| m | (1 << i));
    let mut arena = vec![(initial, 0usize, None::<Choice>, 0u16)];
    let mut layer = vec![0usize];
    let mut seen = FxHashSet::from_iter([initial]);
    let exponents: &[u8] = if twos_only { &[1] } else { &[1, 2] };
    for _ in 0..(508 - mass(initial)) / 2 {
        let mut next = FxHashMap::<Board, (usize, Choice, u16, i64)>::default();
        for index in layer {
            let (before, _, _, cur_fours) = arena[index];
            for direction in [Direction::Down, Direction::Left, Direction::Right] {
                let Some((slid, _)) = before.slide(direction) else {
                    continue;
                };
                if (0..16).any(|i| fixed & (1 << i) != 0 && slid.0[i] != initial.0[i])
                    || SEVEN.iter().any(|&i| slid.0[i] > 8)
                {
                    continue;
                }
                for cell in SEVEN {
                    if slid.0[cell] != 0 {
                        continue;
                    }
                    for &exponent in exponents {
                        if budget == 0 {
                            return None;
                        }
                        budget -= 1;
                        let mut after = slid;
                        after.0[cell] = exponent;
                        if mass(after) > 508 || seen.contains(&after) {
                            continue;
                        }
                        let choice = Choice {
                            direction,
                            cell,
                            exponent,
                        };
                        let fours = cur_fours.saturating_add(u16::from(exponent == 2));
                        if finish::ideal(after) || detect_stage(after).is_some() {
                            let mut steps = VecDeque::from([main_delivery::Step {
                                before,
                                after,
                                choice,
                            }]);
                            let mut cursor = index;
                            while cursor != 0 {
                                let (end, parent, choice, _) = arena[cursor];
                                steps.push_front(main_delivery::Step {
                                    before: arena[parent].0,
                                    after: end,
                                    choice: choice.unwrap(),
                                });
                                cursor = parent;
                            }
                            if !finish::ideal(after)
                                && let Some(tail) = mdp_plan(after)
                            {
                                steps.extend(tail.steps);
                            }
                            return Some(main_delivery::Plan {
                                finish: true,
                                options: Vec::new(),
                                recipient: 5,
                                target: 8,
                                fixed,
                                steps,
                            });
                        }
                        if !after.is_over() {
                            next.entry(after).or_insert((
                                index,
                                choice,
                                fours,
                                evaluate(after) as i64 - i64::from(fours) * 50_000,
                            ));
                        }
                    }
                }
            }
        }
        let mut ranked: Vec<_> = next.into_iter().collect();
        retain_best_by(&mut ranked, 1024, |a, b| {
            b.1.3.cmp(&a.1.3).then_with(|| a.0.0.cmp(&b.0.0))
        });
        layer = Vec::new();
        for (board, (parent, choice, fours, _)) in ranked {
            seen.insert(board);
            layer.push(arena.len());
            arena.push((board, parent, Some(choice), fours));
        }
        if layer.is_empty() {
            break;
        }
    }
    None
}

#[cfg(feature = "spawn-audit")]
pub(in crate::apex) fn audit_memos() -> Vec<crate::apex::audit::Restore> {
    vec![crate::apex::audit::snapshot(&CACHE)]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_last_seven_cells_get_a_full_ideal_certificate() {
        let initial = Board([2, 3, 2, 2, 9, 6, 4, 2, 10, 11, 12, 13, 17, 16, 15, 14]);
        let plan = choose(initial).expect("complete seven-cell finish");
        assert!(plan.finish);
        assert_eq!(plan.fixed.count_ones(), 9);
        let mut board = initial;
        for step in plan.steps {
            assert_eq!(step.before, board);
            let mut after = board.slide(step.choice.direction).unwrap().0;
            assert!((0..16).all(|i| plan.fixed & (1 << i) == 0 || after.0[i] == initial.0[i]));
            assert_eq!(after.0[step.choice.cell], 0);
            assert!(matches!(step.choice.exponent, 1 | 2));
            after.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(after, step.after);
            board = after;
        }
        assert!(finish::ideal(board));
    }
    fn checkpoint() -> Board {
        Board::from_values([
            4, 8, 2, 2, 512, 256, 128, 16, 1024, 2048, 4096, 8192, 131072, 65536, 32768, 16384,
        ])
        .unwrap()
    }
    #[test]
    fn late_local_merge_that_loses_the_sixty_four_is_not_a_completion_route() {
        let before = checkpoint();
        let plan = choose(before).expect("a full ideal snake is still reachable");
        let mut bad = before.slide(Direction::Right).unwrap().0;
        bad.0[0] = 2; // historical 4,4,8,4 loses the final delivery.
        assert!(choose(bad).is_none());
        let mut board = before;
        for step in plan.steps {
            assert_eq!(step.before, board);
            assert_ne!(step.choice.direction, Direction::Up);
            board = board.slide(step.choice.direction).unwrap().0;
            assert_eq!(board.0[step.choice.cell], 0);
            board.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(board, step.after);
            assert!((0..16).all(|i| plan.fixed & (1 << i) == 0 || board.0[i] == before.0[i]));
        }
        assert!(finish::ideal(board));
        assert_eq!((board.values()[7], board.values()[3]), (64, 32));
    }
    #[test]
    fn actual_random_spawns_and_single_undo_finish_all_sixteen_tiles() {
        for seed in [7, 731, 1945] {
            let mut game = crate::Game::new(seed);
            game.board = checkpoint();
            let mut bot = Controller::until_game_over();
            let mut stopped = false;
            for _ in 0..50_000 {
                let action = bot.decide_with_undo(game.board, game.undo_board(), true);
                match action {
                    Action::Move(d) => assert!(game.play(d)),
                    Action::Undo => assert!(game.undo()),
                    Action::Stop => {
                        stopped = true;
                        break;
                    }
                }
            }
            assert!(stopped);
            assert_eq!(bot.status, Status::Complete);
            assert!(finish::ideal(game.board));
            assert_eq!(game.board.values()[0], 4);
            eprintln!(
                "TAIL_FINISH seed={seed} moves={} undos={} score={}",
                game.moves, game.undos, game.score
            );
        }
    }
    #[test]
    fn a_lost_tail_and_an_unfinished_large_prefix_are_not_claimed_repaired() {
        let mut terminal = checkpoint();
        terminal.0[..4].copy_from_slice(&[2, 3, 4, 5]);
        assert!(terminal.is_over());
        assert!(choose(terminal).is_none());
        let mut smaller = checkpoint();
        smaller.0[12] = 16;
        assert!(choose(smaller).is_none());
        let mut unfinished = checkpoint();
        unfinished.0[4] = 8;
        assert!(choose(unfinished).is_none());
    }
}
