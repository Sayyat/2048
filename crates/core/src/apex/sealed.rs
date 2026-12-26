//! A bounded negative certificate for a small, sealed board.
//! A depth or budget miss is unknown, never evidence of a forced loss.
//! Every direction and every legal 2/4 spawn participates in a death proof.
use super::*;
use rustc_hash::FxHashMap;
use std::sync::{Mutex, OnceLock};

static RESULTS: OnceLock<Mutex<FxHashMap<(Board, u16), bool>>> = OnceLock::new();

pub(super) fn proved_dead(board: Board) -> bool {
    probe(board, false)
}
fn strands_prefix(board: Board) -> bool {
    probe(board, true)
}
fn preserves_or_advances(before: Board, after: Board, fixed: u16) -> bool {
    SNAKE
        .iter()
        .find_map(|&i| {
            (fixed & (1 << i) != 0 && before.0[i] != after.0[i]).then_some(after.0[i] > before.0[i])
        })
        .unwrap_or(true)
}
pub(super) fn redirect(
    board: Board,
    proposed: Policy,
    width: usize,
    depth: usize,
) -> Option<Policy> {
    if !mobility::protect(board)
        || board.max_tile() < 4096
        || board.empty_count() > 2
        || mobility::prefix_mask(board).count_ones() < 7
    {
        return None;
    }
    let wanted = prevention::wanted(board, proposed.choice)?;
    if !strands_prefix(wanted) {
        return None;
    }
    let mut best: Option<(f64, Choice)> = None;
    for direction in Direction::ALL {
        let Some((slid, _)) = board.slide(direction) else {
            continue;
        };
        if !preserves_or_advances(board, slid, mobility::prefix_mask(board)) {
            continue;
        }
        for cell in 0..16 {
            if slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let mut after = slid;
                after.0[cell] = exponent;
                if after.is_over() || strands_prefix(after) {
                    continue;
                }
                let value = evaluate(after);
                let choice = Choice {
                    direction,
                    cell,
                    exponent,
                };
                if best.is_none_or(|(old, _)| value > old) {
                    best = Some((value, choice));
                }
            }
        }
    }
    let (value, choice) = best?;
    policy_for_choice(board, choice, width, depth).or(Some(Policy {
        choice,
        continuation: None,
        value,
    }))
}
fn probe(board: Board, anchored: bool) -> bool {
    if finish::ideal(board) || board.empty_count() >= 2 {
        return false;
    }
    let fixed = if anchored {
        mobility::prefix_mask(board)
    } else {
        0
    };
    let cache = RESULTS.get_or_init(|| Mutex::new(FxHashMap::default()));
    if let Some(&dead) = cache.lock().unwrap().get(&(board, fixed)) {
        return dead;
    }
    let mut memo = FxHashMap::default();
    let dead = explore(
        board,
        32,
        &mut 2048,
        &mut memo,
        anchored.then_some((board, fixed)),
    );
    let mut cache = cache.lock().unwrap();
    if cache.len() + memo.len() >= 65_536 {
        cache.clear();
    }
    // Only proven negatives are independent of the remaining depth/budget.
    for ((state, _), &known_dead) in &memo {
        if known_dead {
            cache.insert((*state, fixed), true);
        }
    }
    cache.insert((board, fixed), dead);
    dead
}

fn explore(
    board: Board,
    depth: u8,
    budget: &mut usize,
    memo: &mut FxHashMap<(Board, u8), bool>,
    anchor: Option<(Board, u16)>,
) -> bool {
    if finish::ideal(board)
        || anchor.is_some_and(|(before, fixed)| {
            SNAKE
                .iter()
                .any(|&i| fixed & (1 << i) != 0 && board.0[i] != before.0[i])
                && preserves_or_advances(before, board, fixed)
        })
    {
        return false;
    }
    if board.is_over() {
        return true;
    }
    if board.empty_count() >= 2 || depth == 0 || *budget == 0 {
        return false;
    }
    if let Some(&dead) = memo.get(&(board, depth)) {
        return dead;
    }
    *budget -= 1;
    for direction in Direction::ALL {
        let Some((slid, _)) = board.slide(direction) else {
            continue;
        };
        if anchor.is_some_and(|(before, fixed)| !preserves_or_advances(before, slid, fixed)) {
            continue;
        }
        for cell in 0..16 {
            if slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let mut after = slid;
                after.0[cell] = exponent;
                if !explore(after, depth - 1, budget, memo, anchor) {
                    memo.insert((board, depth), false);
                    return false;
                }
            }
        }
    }
    memo.insert((board, depth), true);
    true
}

pub(super) fn filter(p: Pending, branches: &mut Vec<Branch>) {
    if !mobility::protect(p.before)
        || p.slid.empty_count() > 3
        || branches.len() < 2
        || mobility::prefix_mask(p.before).count_ones() < 7
    {
        return;
    }
    let mut keep: Vec<_> = branches.iter().map(|b| !proved_dead(b.board)).collect();
    if p.window_goal.is_none() {
        let anchored: Vec<_> = branches
            .iter()
            .zip(&keep)
            .map(|(b, &keep)| {
                keep && preserves_or_advances(p.before, b.board, mobility::prefix_mask(p.before))
                    && (b.delivery.is_some() || !strands_prefix(b.board))
            })
            .collect();
        // This is a strategy preference, not a rules-level death proof.
        // Use it only when another eligible outcome can retain the prefix.
        if anchored.iter().any(|&v| v) {
            keep = anchored;
        }
    }
    // If every candidate is a proved loss, leave recovery to the controller;
    // do not invent a rules-level NoEscape or an endless spawn retry.
    if keep.iter().any(|&v| v) {
        let mut index = 0;
        branches.retain(|_| {
            let keep = keep[index];
            index += 1;
            keep
        });
    }
}

#[cfg(feature = "spawn-audit")]
pub(in crate::apex) fn audit_memos() -> Vec<crate::apex::audit::Restore> {
    vec![crate::apex::audit::snapshot(&RESULTS)]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeping_only_the_largest_corner_is_not_a_prefix_escape() {
        let before = Board([2, 5, 4, 3, 7, 6, 7, 3, 6, 9, 10, 13, 17, 16, 15, 14]);
        let up = before.slide(Direction::Up).unwrap().0;
        assert_eq!(up.0[12], before.0[12]);
        assert!(up.0[15] < before.0[15]);
        assert!(strands_prefix(before));
        assert!(!preserves_or_advances(
            before,
            up,
            mobility::prefix_mask(before)
        ));
    }
    #[test]
    fn the_late_bottom_waiter_gets_a_complete_doubling() {
        let b = Board([1, 0, 3, 3, 4, 5, 6, 13, 6, 11, 14, 6, 17, 16, 15, 8]);
        let p = main_delivery::construct(b).expect("late bottom parent construction");
        assert_eq!((p.recipient, p.target), (15, 9));
        assert!(prevention::settled(b, p.steps.back().unwrap().after));
    }
    #[test]
    fn a_complete_parent_does_not_seal_the_other_half() {
        let initial = Board([2, 3, 0, 1, 3, 6, 3, 1, 7, 9, 10, 11, 17, 16, 13, 12]);
        let plan = main_delivery::construct(initial).expect("complete parent construction");
        assert_eq!((plan.recipient, plan.target), (8, 8));
        let mut board = initial;
        for step in &plan.steps {
            assert_eq!(step.before, board);
            let mut after = board.slide(step.choice.direction).unwrap().0;
            assert_eq!(after.0[step.choice.cell], 0);
            assert!(matches!(step.choice.exponent, 1 | 2));
            after.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(after, step.after);
            assert!((0..16).all(|i| plan.fixed & (1 << i) == 0 || after.0[i] == initial.0[i]));
            board = after;
        }
        assert_eq!(board.0[8], 8);
        assert!(prevention::settled(initial, board));
        let blocked = Board([1, 2, 0, 0, 2, 8, 7, 2, 8, 9, 10, 11, 17, 16, 13, 12]);
        assert!(mobility::workspace_or_handoff(blocked));
        assert!(!prevention::settled(initial, blocked));
    }
    #[test]
    fn recorded_nine_turn_trap_is_rejected_without_a_prefix_assumption() {
        let board = Board([1, 0, 2, 5, 6, 7, 6, 3, 7, 8, 9, 10, 16, 14, 13, 12]);
        assert!(proved_dead(board));
        assert!(!explore(
            board,
            8,
            &mut 2048,
            &mut FxHashMap::default(),
            None
        ));
        assert!(explore(
            board,
            32,
            &mut 2048,
            &mut FxHashMap::default(),
            None
        ));
        assert!(!explore(board, 32, &mut 0, &mut FxHashMap::default(), None));
        let mut other = board;
        other.0[0] = 2;
        assert!(!proved_dead(other));
        assert!(strands_prefix(other));
    }
    #[test]
    fn an_ideal_terminal_is_a_win_not_a_proved_loss() {
        let board = Board([2, 3, 4, 5, 9, 8, 7, 6, 10, 11, 12, 13, 17, 16, 15, 14]);
        assert!(board.is_over());
        assert!(!proved_dead(board));
    }
    #[test]
    fn a_missing_ready_half_gets_a_complete_parent_construction() {
        let initial = Board([1, 3, 0, 0, 1, 2, 1, 1, 5, 6, 9, 10, 16, 14, 13, 12]);
        assert_eq!(initial.0.iter().filter(|&&e| e == 4).count(), 0);
        let plan = main_delivery::construct(initial).expect("full 32+32 carry with future spawns");
        assert_eq!((plan.recipient, plan.target), (8, 6));
        let mut board = initial;
        for step in &plan.steps {
            assert_eq!(step.before, board);
            let slid = board.slide(step.choice.direction).unwrap().0;
            assert_eq!(slid.0[step.choice.cell], 0);
            assert!(step.after.is_spawn_of(slid));
            for i in 0..16 {
                if plan.fixed & (1 << i) != 0 {
                    assert_eq!(slid.0[i], initial.0[i]);
                    assert_eq!(step.after.0[i], initial.0[i]);
                }
            }
            board = step.after;
        }
        assert_eq!(board.0[8], 6);
        assert!(!proved_dead(board));
    }
}
