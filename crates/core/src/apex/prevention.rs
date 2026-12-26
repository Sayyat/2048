//! Prevent a large working tile becoming an unresolved interior barrier.
//! Full plans settle their temporary barriers before completion. Unplanned
//! moves need a safe result or a witnessed, immediate MAIN delivery.
use super::*;
use rustc_hash::FxHashMap;
use std::sync::{Mutex, OnceLock};

type Profile = [u8; 32];
static PROFILES: OnceLock<Mutex<FxHashMap<Board, Profile>>> = OnceLock::new();
static FUTURES: OnceLock<Mutex<FxHashMap<Board, bool>>> = OnceLock::new();

// Optimistic binary-carry capacity above the barrier, including existing
// reserves, ideal 2/4 spawns and free rearrangement of that working region.
fn upper_capacity(b: Board, cells: usize) -> u8 {
    if cells == 0 {
        return 0;
    }
    let mut counts = [0usize; 33];
    for &e in &b.0[..cells] {
        if e > 0 {
            counts[e as usize] += 1;
        }
    }
    for _ in 0..64 {
        for e in 1..32 {
            let pairs = counts[e] / 2;
            counts[e] %= 2;
            counts[e + 1] += pairs;
        }
        let occupied: usize = counts.iter().sum();
        let free = cells.saturating_sub(occupied);
        let Some(small) = (1..=32).find(|&e| counts[e] > 0) else {
            counts[2] = 1;
            continue;
        };
        if small >= 32 || free < small.saturating_sub(1).max(1) {
            break;
        }
        counts[small] += 1;
    }
    (1..=32).rfind(|&e| counts[e] > 0).unwrap_or(0) as u8
}

fn frontier(b: Board) -> Option<(usize, u16)> {
    let mut fixed = mobility::prefix_mask(b);
    let position = SNAKE.iter().position(|&i| fixed & (1 << i) == 0)?;
    let target = if b.0[SNAKE[position]] == 0 {
        position.checked_sub(1)?
    } else {
        position
    };
    fixed &= !(1 << SNAKE[target]);
    Some((target, fixed))
}

fn profile(b: Board) -> Profile {
    let cache = PROFILES.get_or_init(|| Mutex::new(FxHashMap::default()));
    if let Some(&p) = cache.lock().unwrap().get(&b) {
        return p;
    }
    let p = compute_profile(b);
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 65536 {
        cache.clear();
    }
    cache.insert(b, p);
    p
}
fn compute_profile(b: Board) -> Profile {
    let mut counts = [0; 32];
    for row in 0..4 {
        let mut cells = [0usize; 4];
        let mut len = 0;
        for i in row * 4..row * 4 + 4 {
            if b.0[i] != 0 {
                cells[len] = i;
                len += 1;
            }
        }
        let mut k = 0;
        while k < len {
            let start = k;
            let e = b.0[cells[k]];
            while k < len && b.0[cells[k]] == e {
                k += 1;
            }
            // Two equal interior tiles are already a future larger barrier.
            // Moving 4/4/8/2 into 2/8/8/2 must not count as a safe exit.
            let potential = (e + u8::from(k - start >= 2)).min(31);
            let capacity = upper_capacity(b, row * 4);
            if start > 0
                && k < len
                && potential.saturating_sub(1) > capacity
                && e > b.0[cells[start - 1]]
                && e > b.0[cells[k]]
            {
                counts[potential as usize] += 1;
            }
        }
    }
    counts
}

pub(super) fn settled(before: Board, after: Board) -> bool {
    if mobility::protect(before) && (!mobility::protect(after) || after.0[12] < before.0[12]) {
        return false;
    }
    if !preserves(before, after, mobility::prefix_mask(before)) && !advances(before, after) {
        return false;
    }
    if !future(after) {
        return false;
    }
    no_new_barriers(before, after)
}

pub(super) fn no_new_barriers(before: Board, after: Board) -> bool {
    profile(after)
        .iter()
        .rev()
        .cmp(profile(before).iter().rev())
        != std::cmp::Ordering::Greater
}

fn future(b: Board) -> bool {
    if !mobility::protect(b) {
        return true;
    }
    let cache = FUTURES.get_or_init(|| Mutex::new(FxHashMap::default()));
    if let Some(&v) = cache.lock().unwrap().get(&b) {
        return v;
    }
    let fixed = frontier(b).map_or(u16::MAX, |(_, fixed)| fixed);
    let found = [Direction::Down, Direction::Left, Direction::Right]
        .into_iter()
        .any(|d| {
            let Some((slid, _)) = b.slide(d) else {
                return false;
            };
            if !preserves(b, slid, fixed) && !advances(b, slid) {
                return false;
            }
            if !mobility::protect(slid) || slid.0[12] < b.0[12] {
                return false;
            }
            if slid.empty_count() >= 2 {
                return true;
            }
            (0..16).filter(|&i| slid.0[i] == 0).any(|i| {
                [1, 2].into_iter().any(|e| {
                    let mut after = slid;
                    after.0[i] = e;
                    !after.is_over()
                })
            })
        });
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 65536 {
        cache.clear();
    }
    cache.insert(b, found);
    found
}

fn advances(before: Board, after: Board) -> bool {
    let fixed = mobility::prefix_mask(before);
    let Some(position) = SNAKE.iter().position(|&i| fixed & (1 << i) == 0) else {
        return false;
    };
    SNAKE
        .iter()
        .enumerate()
        .find_map(|(k, &i)| {
            (before.0[i] != after.0[i]).then_some(k <= position && after.0[i] > before.0[i])
        })
        .unwrap_or(false)
}

fn preserves(baseline: Board, slid: Board, fixed: u16) -> bool {
    (0..16).all(|i| fixed & (1 << i) == 0 || baseline.0[i] == slid.0[i])
}

/// One physical swipe + spawn, already checked before the preceding merge.
/// The original risk ceiling survives until this delivery is accepted.
pub(super) fn finish(board: Board, origin: Board) -> Option<Policy> {
    finish_search(board, origin, false)
}
fn finish_search(board: Board, origin: Board, first_witness: bool) -> Option<Policy> {
    let (_, fixed) = frontier(board)?;
    let mut best: Option<Policy> = None;
    for d in [Direction::Down, Direction::Left, Direction::Right] {
        let Some((slid, _)) = board.slide(d) else {
            continue;
        };
        if !preserves(board, slid, fixed) {
            continue;
        }
        for cell in 0..16 {
            if slid.0[cell] != 0 || fixed & (1 << cell) != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let mut after = slid;
                after.0[cell] = exponent;
                if after.is_over()
                    || !settled(origin, after)
                    || (!advances(origin, after)
                        && profile(after).iter().rev().cmp(profile(board).iter().rev())
                            != std::cmp::Ordering::Less)
                {
                    continue;
                }
                let value = evaluate(after);
                if first_witness {
                    return Some(Policy {
                        choice: Choice {
                            direction: d,
                            cell,
                            exponent,
                        },
                        continuation: None,
                        value,
                    });
                }
                if best.is_none_or(|old| value > old.value) {
                    best = Some(Policy {
                        choice: Choice {
                            direction: d,
                            cell,
                            exponent,
                        },
                        continuation: None,
                        value,
                    });
                }
            }
        }
    }
    best
}

pub(super) fn allows(origin: Board, after: Board) -> bool {
    profile_scope!("prevention.allows");
    settled(origin, after) || finish_search(after, origin, true).is_some()
}

pub(super) fn wanted(before: Board, choice: Choice) -> Option<Board> {
    let (mut after, _) = before.slide(choice.direction)?;
    if choice.cell >= 16 || after.0[choice.cell] != 0 {
        return None;
    }
    after.0[choice.cell] = choice.exponent;
    Some(after)
}

/// Only one bounded layer of alternatives; no nested proof search per node.
/// If none is certified, keep the legal emergency policy instead of inventing
/// a rules-level NoEscape.
pub(super) fn alternative(
    board: Board,
    origin: Board,
    direction: Option<Direction>,
) -> Option<Policy> {
    let (_, fixed) = frontier(board)?;
    let mut best: Option<(bool, Policy)> = None;
    for d in [Direction::Down, Direction::Left, Direction::Right] {
        if direction.is_some_and(|wanted| d != wanted) {
            continue;
        }
        let Some((slid, _)) = board.slide(d) else {
            continue;
        };
        if !preserves(board, slid, fixed) {
            continue;
        }
        for cell in 0..16 {
            if slid.0[cell] != 0 || fixed & (1 << cell) != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let mut after = slid;
                after.0[cell] = exponent;
                if after.is_over() {
                    continue;
                }
                let next = finish(after, origin);
                if !settled(origin, after) && next.is_none() {
                    continue;
                }
                let advance = advances(origin, after) || next.is_some();
                let plan = Policy {
                    choice: Choice {
                        direction: d,
                        cell,
                        exponent,
                    },
                    continuation: next.map(|p| p.choice),
                    value: next.map_or_else(|| evaluate(after), |p| p.value),
                };
                if best.is_none_or(|(a, p)| (advance, plan.value) > (a, p.value)) {
                    best = Some((advance, plan));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

pub(super) fn accepts(p: Pending, board: Board) -> bool {
    p.rescue || p.peak_origin.is_none_or(|origin| allows(origin, board))
}

/// A ready earlier MAIN pair should not be postponed while an unrelated
/// later reserve is rebuilt. Existing bottom carries keep their priority.
pub(super) fn ready_main(b: Board) -> Option<Policy> {
    let fixed = mobility::prefix_mask(b);
    let limit = SNAKE.iter().position(|&i| fixed & (1 << i) == 0)?;
    let mut best: Option<(usize, Policy)> = None;
    for d in [Direction::Down, Direction::Left, Direction::Right] {
        let Some((slid, _, merged)) = b.slide_with_merges(d) else {
            continue;
        };
        let Some(at) = SNAKE.iter().position(|&i| b.0[i] != slid.0[i]) else {
            continue;
        };
        let i = SNAKE[at];
        if at > limit || slid.0[i] <= b.0[i] || merged & (1 << i) == 0 {
            continue;
        }
        for cell in 0..16 {
            if slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let mut after = slid;
                after.0[cell] = exponent;
                if after.is_over() || !allows(b, after) {
                    continue;
                }
                let p = Policy {
                    choice: Choice {
                        direction: d,
                        cell,
                        exponent,
                    },
                    continuation: None,
                    value: evaluate(after),
                };
                if best.is_none_or(|(old, q)| at < old || (at == old && p.value > q.value)) {
                    best = Some((at, p));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

#[cfg(feature = "spawn-audit")]
pub(in crate::apex) fn audit_memos() -> Vec<crate::apex::audit::Restore> {
    vec![
        crate::apex::audit::snapshot(&PROFILES),
        crate::apex::audit::snapshot(&FUTURES),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capacity_uses_existing_reserves_and_detects_a_sealed_main_stage() {
        let b = Board::from_values([0; 16]).unwrap();
        assert_eq!(upper_capacity(b, 4), 5);
        assert_eq!(upper_capacity(b, 8), 9);
        let b = Board::from_values([128, 128, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
        assert_eq!(upper_capacity(b, 4), 8);
        let dead = Board::from_values([
            0, 0, 4, 8, 0, 2, 8, 4, 0, 4, 2, 2048, 131072, 32768, 8192, 4096,
        ])
        .unwrap();
        assert!(!future(dead));
    }
    #[test]
    fn equal_interior_halves_do_not_count_as_a_resolved_barrier() {
        let before = Board::from_values([
            2, 2, 4, 8, 16, 131072, 262144, 524288, 65536, 32768, 16384, 8192, 8388608, 4194304,
            2097152, 1048576,
        ])
        .unwrap();
        let bad = Board::from_values([
            2, 8, 8, 2, 16, 131072, 262144, 524288, 65536, 32768, 16384, 8192, 8388608, 4194304,
            2097152, 1048576,
        ])
        .unwrap();
        assert!(!settled(before, bad));
    }
    #[test]
    fn recorded_trap_entries_are_not_selected_again() {
        let cases = [
            (
                [
                    0, 0, 4, 8, 0, 2, 8, 4, 0, 2, 1024, 1024, 131072, 32768, 8192, 4096,
                ],
                Direction::Right,
                9,
                2,
            ),
            (
                [
                    2, 4, 4, 2, 16, 64, 64, 0, 64, 128, 1024, 2048, 65536, 32768, 8192, 4096,
                ],
                Direction::Down,
                3,
                1,
            ),
            (
                [
                    0, 2, 8, 4, 2, 32, 8, 4, 0, 32, 256, 2048, 131072, 65536, 16384, 8192,
                ],
                Direction::Left,
                11,
                1,
            ),
        ];
        for (index, (values, direction, cell, exponent)) in cases.into_iter().enumerate() {
            let before = Board::from_values(values).unwrap();
            let old = wanted(
                before,
                Choice {
                    direction,
                    cell,
                    exponent,
                },
            )
            .unwrap();
            assert!(!allows(before, old), "old trap {}", index + 1);
            let mut bot = Controller::until_game_over();
            assert!(matches!(bot.decide(before, false, true), Action::Move(_)));
            let pending = bot.pending.unwrap();
            eprintln!(
                "trap {}: {:?} -> {:?}",
                index + 1,
                pending.choice,
                pending.wanted.values()
            );
            assert_ne!(
                pending.wanted,
                old,
                "must prepare a route before the recorded trap {}",
                index + 1
            );
        }
    }
    #[test]
    fn recorded_preventions_finish_with_real_spawns_and_single_undo() {
        let cases = [
            [
                0, 0, 4, 8, 0, 2, 8, 4, 0, 2, 1024, 1024, 131072, 32768, 8192, 4096,
            ],
            [
                2, 4, 4, 2, 16, 64, 64, 0, 64, 128, 1024, 2048, 65536, 32768, 8192, 4096,
            ],
            [
                0, 2, 8, 4, 2, 32, 8, 4, 0, 32, 256, 2048, 131072, 65536, 16384, 8192,
            ],
        ];
        for (index, values) in cases.into_iter().enumerate() {
            let before = Board::from_values(values).unwrap();
            for seed in [7, 731, 1945] {
                let mut game = crate::Game::new(seed);
                game.board = before;
                let mut bot = Controller::until_game_over();
                let mut done = false;
                for _ in 0..5000 {
                    let action = bot.decide(game.board, game.can_undo(), true);
                    if bot.completed.is_some()
                        && bot.peak_origin.is_none()
                        && settled(before, game.board)
                        && (index != 1 || game.board.values()[9] >= 256)
                    {
                        done = true;
                        break;
                    }
                    assert_eq!(game.board.0[12], before.0[12]);
                    match action {
                        Action::Move(d) => {
                            assert_ne!(d, Direction::Up);
                            assert!(game.play(d));
                        }
                        Action::Undo => assert!(game.undo()),
                        Action::Stop => panic!("case {} seed {seed}: {:?}", index + 1, bot.status),
                    }
                }
                assert!(done, "case {} seed {seed}: unresolved barrier", index + 1);
                eprintln!(
                    "PREVENTION case={} seed={seed} moves={} undos={} after={:?}",
                    index + 1,
                    game.moves,
                    game.undos,
                    game.board.values()
                );
                if index == 1 {
                    assert_eq!(game.board.values()[9], 256);
                }
            }
        }
    }
    #[test]
    fn a_main_delivery_can_resolve_a_temporary_peak() {
        let before = Board::from_values([
            2, 0, 0, 0, 0, 0, 0, 0, 256, 512, 1024, 1024, 32768, 8192, 2048, 2,
        ])
        .unwrap();
        let choice = Choice {
            direction: Direction::Left,
            cell: 11,
            exponent: 1,
        };
        let after = wanted(before, choice).unwrap();
        assert!(!settled(before, after));
        let exit = finish(after, before).expect("2048 must join the MAIN 2048");
        let end = wanted(after, exit.choice).unwrap();
        assert_eq!(end.values()[14], 4096);
        assert!(settled(before, end));
    }
    #[test]
    fn a_future_middle_barrier_is_rejected_before_its_final_merge() {
        let before = Board::from_values([
            2, 2, 0, 0, 16, 64, 32, 32, 16, 256, 2048, 4096, 65536, 32768, 16384, 8192,
        ])
        .unwrap();
        let bad = wanted(
            before,
            Choice {
                direction: Direction::Left,
                cell: 7,
                exponent: 1,
            },
        )
        .unwrap();
        assert!(!settled(before, bad));
        assert!(!allows(before, bad));
    }
}
