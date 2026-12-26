//! A strategy preference for a live non-UP continuation, never a rules oracle.
use super::*;
use std::sync::{Mutex, OnceLock};

type WorkspaceCache = rustc_hash::FxHashMap<(Board, u16), bool>;
static WORKSPACE: OnceLock<Mutex<WorkspaceCache>> = OnceLock::new();
// A staged MAIN search probes hundreds of thousands of pure workspace keys.
// Keep a bounded working set instead of repeatedly discarding the same proofs.
const WORKSPACE_CACHE_LIMIT: usize = 262_144;

/// A changing slide leaves its trailing cell empty in every changed lane.
/// If the entire trailing edge is fixed and occupied, no legal slide in
/// that direction can preserve the prefix. Fixed zeros do not qualify.
pub(super) fn locked_edge(b: Board, fixed: u16, direction: Direction) -> bool {
    let (mask, edge) = match direction {
        Direction::Left => (0x8888, [3, 7, 11, 15]),
        Direction::Right => (0x1111, [0, 4, 8, 12]),
        Direction::Up => (0xf000, [12, 13, 14, 15]),
        Direction::Down => (0x000f, [0, 1, 2, 3]),
    };
    fixed & mask == mask && edge.into_iter().all(|i| b.0[i] != 0)
}

/// Preserve the ordered primary prefix; the earliest hole or out-of-order
/// tile and everything after it are the NEXT plan's work area.
pub(super) fn prefix_mask(b: Board) -> u16 {
    let mut fixed = 0;
    for (position, &cell) in SNAKE.iter().enumerate() {
        if b.0[cell] == 0 || SNAKE[position + 1..].iter().any(|&i| b.0[i] >= b.0[cell]) {
            break;
        }
        fixed |= 1 << cell;
    }
    fixed
}

/// Bounded cooperative certificate, not an impossibility oracle: within six
/// D/L/R moves, merge another working pair AND leave two working cells free
/// (one for a final 3-4-cell tail), with two further live D/L/R moves.
/// All numbered-route x stay exact. A 1-2-cell tail needs a main handoff.
pub(super) fn workspace(b: Board, fixed: u16) -> bool {
    profile_scope!("workspace");
    if !protect(b) || b.is_over() || (!fixed).count_ones() < 3 {
        return false;
    }
    let cache = WORKSPACE.get_or_init(|| Mutex::new(WorkspaceCache::default()));
    if let Some(&known) = cache.lock().unwrap().get(&(b, fixed)) {
        return known;
    }
    profile_scope!("workspace.miss");
    let mut budget = 1024;
    let ready = workspace_search(
        b,
        b,
        fixed,
        6,
        false,
        &mut budget,
        &mut rustc_hash::FxHashSet::default(),
    );
    let mut cache = cache.lock().unwrap();
    if cache.len() >= WORKSPACE_CACHE_LIMIT {
        cache.clear();
    }
    cache.insert((b, fixed), ready);
    ready
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WorkspaceChild {
    board: Board,
    merged: bool,
    empty: u8,
}
const EMPTY_CHILD: WorkspaceChild = WorkspaceChild {
    board: Board([0; 16]),
    merged: false,
    empty: 0,
};
// Three directions, at most sixteen cells and two spawn values. The fixed
// buffer avoids allocating a successor list at every recursive workspace node.
fn workspace_children(
    b: Board,
    baseline: Board,
    fixed: u16,
    storage: &mut [WorkspaceChild; 96],
) -> &mut [WorkspaceChild] {
    let mut len = 0;
    for d in [Direction::Down, Direction::Left, Direction::Right] {
        let Some((slid, _, merges)) = b.slide_with_merges(d) else {
            continue;
        };
        if !protect(slid)
            || slid.0[12] < baseline.0[12]
            || (0..16).any(|i| fixed & (1 << i) != 0 && slid.0[i] != baseline.0[i])
        {
            continue;
        }
        // All spawns from this slide have exactly one fewer empty cell.
        let Some(empty) = slid.empty_count().checked_sub(1) else {
            continue;
        };
        for cell in 0..16 {
            if slid.0[cell] != 0 || fixed & (1 << cell) != 0 {
                continue;
            }
            for e in [1, 2] {
                let mut after = slid;
                after.0[cell] = e;
                if empty > 0 || !after.is_over() {
                    storage[len] = WorkspaceChild {
                        board: after,
                        merged: merges & !fixed != 0,
                        empty: empty as u8,
                    };
                    len += 1;
                }
            }
        }
    }
    let out = &mut storage[..len];
    // Equal keys contain identical semantic children, including merge flags.
    out.sort_unstable_by_key(|child| {
        (std::cmp::Reverse(child.empty), !child.merged, child.board.0)
    });
    out
}
fn workspace_live(b: Board, baseline: Board, fixed: u16, depth: u8, budget: &mut usize) -> bool {
    if depth == 0 {
        return true;
    }
    if *budget == 0 {
        return false;
    }
    *budget -= 1;
    if depth == 1 {
        // The original depth-zero call immediately returned true, without
        // charging budget. Only existence matters at this final live layer.
        return workspace_has_child(b, baseline, fixed);
    }
    let mut storage = [EMPTY_CHILD; 96];
    workspace_children(b, baseline, fixed, &mut storage)
        .iter()
        .any(|child| workspace_live(child.board, baseline, fixed, depth - 1, budget))
}
fn workspace_has_child(b: Board, baseline: Board, fixed: u16) -> bool {
    for d in [Direction::Down, Direction::Left, Direction::Right] {
        let Some((slid, _)) = b.slide(d) else {
            continue;
        };
        if !protect(slid)
            || slid.0[12] < baseline.0[12]
            || (0..16).any(|i| fixed & (1 << i) != 0 && slid.0[i] != baseline.0[i])
        {
            continue;
        }
        let empty = slid.empty_count();
        for cell in 0..16 {
            if slid.0[cell] != 0 || fixed & (1 << cell) != 0 {
                continue;
            }
            if empty >= 2 {
                return true;
            }
            for exponent in [1, 2] {
                let mut after = slid;
                after.0[cell] = exponent;
                if !after.is_over() {
                    return true;
                }
            }
        }
    }
    false
}
fn workspace_search(
    b: Board,
    baseline: Board,
    fixed: u16,
    depth: u8,
    merged: bool,
    budget: &mut usize,
    seen: &mut rustc_hash::FxHashSet<(Board, u8, bool)>,
) -> bool {
    if *budget == 0 || !seen.insert((b, depth, merged)) {
        return false;
    }
    *budget -= 1;
    if merged
        && (0..16)
            .filter(|&i| fixed & (1 << i) == 0 && b.0[i] == 0)
            .count()
            >= if (!fixed).count_ones() <= 4 { 1 } else { 2 }
        && workspace_live(b, baseline, fixed, 2, budget)
    {
        return true;
    }
    if depth == 0 {
        return false;
    }
    let mut storage = [EMPTY_CHILD; 96];
    workspace_children(b, baseline, fixed, &mut storage)
        .iter()
        .any(|child| {
            workspace_search(
                child.board,
                baseline,
                fixed,
                depth - 1,
                merged || child.merged,
                budget,
                seen,
            )
        })
}

pub(super) fn choice_workspace(b: Board, choice: Choice) -> bool {
    let Some((mut after, _)) = b.slide(choice.direction) else {
        return false;
    };
    if choice.cell >= 16 || after.0[choice.cell] != 0 {
        return false;
    }
    after.0[choice.cell] = choice.exponent;
    workspace_or_handoff(after)
}

/// A completed auxiliary plan may hand over to already prepared MAIN pairs.
/// Each delivery starts a new stage and protects its own earlier prefix;
/// this never changes x inside the auxiliary certificate itself.
pub(super) fn workspace_or_handoff(b: Board) -> bool {
    profile_scope!("workspace.handoff");
    handoff_workspace(b, 4, &mut 64)
}
fn handoff_workspace(b: Board, depth: u8, budget: &mut usize) -> bool {
    if *budget == 0 {
        return false;
    }
    *budget -= 1;
    if workspace(b, prefix_mask(b)) {
        return true;
    }
    if depth == 0 || !protect(b) {
        return false;
    }
    let fixed = prefix_mask(b);
    let Some(&parent) = SNAKE.iter().find(|&&i| fixed & (1 << i) == 0) else {
        return false;
    };
    if b.0[parent] == 0 {
        return false;
    }
    for d in [Direction::Down, Direction::Left, Direction::Right] {
        let Some((slid, _, merges)) = b.slide_with_merges(d) else {
            continue;
        };
        if merges & (1 << parent) == 0
            || slid.0[parent] != b.0[parent] + 1
            || (0..16).any(|i| fixed & (1 << i) != 0 && slid.0[i] != b.0[i])
        {
            continue;
        }
        for cell in 0..16 {
            if slid.0[cell] != 0 || fixed & (1 << cell) != 0 {
                continue;
            }
            for e in [1, 2] {
                let mut after = slid;
                after.0[cell] = e;
                if handoff_workspace(after, depth - 1, budget) {
                    return true;
                }
            }
        }
    }
    false
}

/// Only invoked to replace an unsafe ordinary pair choice. A failed bounded
/// search never manufactures NoEscape or disables a necessary emergency UP.
pub(super) fn workspace_policy(b: Board, direction: Option<Direction>) -> Option<Policy> {
    let mut best: Option<Policy> = None;
    for d in [Direction::Down, Direction::Left, Direction::Right] {
        if direction.is_some_and(|wanted| wanted != d) {
            continue;
        }
        let Some((slid, _)) = b.slide(d) else {
            continue;
        };
        for cell in 0..16 {
            if slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let choice = Choice {
                    direction: d,
                    cell,
                    exponent,
                };
                if !choice_workspace(b, choice) {
                    continue;
                }
                let mut after = slid;
                after.0[cell] = exponent;
                let value = evaluate(after);
                if best.is_none_or(|old| value > old.value) {
                    best = Some(Policy {
                        choice,
                        continuation: None,
                        value,
                    });
                }
            }
        }
    }
    best
}

pub(super) fn protect(b: Board) -> bool {
    b.0[12] >= 4 && b.0.iter().all(|&e| e <= b.0[12])
}

pub(super) fn live_spawn(slid: Board) -> bool {
    if slid.empty_count() >= 2 {
        return true;
    }
    for cell in 0..16 {
        if slid.0[cell] != 0 {
            continue;
        }
        for exponent in [1, 2] {
            let mut after = slid;
            after.0[cell] = exponent;
            if !after.is_over() {
                return true;
            }
        }
    }
    false
}

pub(super) fn has_followup(b: Board) -> bool {
    protect(b)
        && Direction::ALL[..3].iter().copied().any(|direction| {
            b.slide(direction)
                .is_some_and(|(slid, _)| slid.0[12] >= b.0[12] && protect(slid) && live_spawn(slid))
        })
}

pub(super) fn choice_has_followup(b: Board, choice: Choice) -> bool {
    let Some((mut slid, _)) = b.slide(choice.direction) else {
        return false;
    };
    if slid.0[12] < b.0[12] || !protect(slid) {
        return false;
    }
    if slid.0[choice.cell] != 0 {
        return false;
    }
    slid.0[choice.cell] = choice.exponent;
    has_followup(slid)
}

#[cfg(feature = "spawn-audit")]
pub(in crate::apex) fn audit_memos() -> Vec<crate::apex::audit::Restore> {
    vec![crate::apex::audit::snapshot(&WORKSPACE)]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locked_occupied_edge_rejects_only_prefix_changing_slides() {
        let cases = [
            (Direction::Left, 0x8888u16),
            (Direction::Right, 0x1111),
            (Direction::Up, 0xf000),
            (Direction::Down, 0x000f),
        ];
        let mut seed = 731u64;
        for _ in 0..4096 {
            let mut b = Board([0; 16]);
            for e in &mut b.0 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                *e = ((seed >> 32) % 8) as u8;
            }
            for (direction, mask) in cases {
                let mut occupied = b;
                for i in 0..16 {
                    if mask & (1 << i) != 0 {
                        occupied.0[i] = occupied.0[i].max(1);
                    }
                }
                assert!(locked_edge(occupied, mask, direction));
                if let Some((after, _)) = occupied.slide(direction) {
                    assert!((0..16).any(|i| mask & (1 << i) != 0 && after.0[i] != occupied.0[i]));
                }
            }
        }
        for (direction, mask, cell) in [
            (Direction::Left, 0x8888, 2),
            (Direction::Right, 0x1111, 1),
            (Direction::Up, 0xf000, 8),
            (Direction::Down, 0x000f, 4),
        ] {
            let mut b = Board([0; 16]);
            b.0[cell] = 1;
            assert!(!locked_edge(b, mask, direction));
            let (after, _) = b.slide(direction).unwrap();
            assert!((0..16).all(|i| mask & (1 << i) == 0 || after.0[i] == b.0[i]));
        }
    }

    #[test]
    fn the_recorded_pair_success_with_only_one_more_down_has_no_workspace() {
        for b in [
            [
                2, 8, 2, 4, 2, 32, 8, 2, 16, 64, 128, 256, 16384, 8192, 2048, 512,
            ],
            [
                2, 8, 16, 2, 2, 16, 8, 4, 16, 64, 128, 1024, 16384, 8192, 4096, 2048,
            ],
        ] {
            let b = Board::from_values(b).unwrap();
            assert!(has_followup(b));
            assert!(!workspace(b, prefix_mask(b)));
            assert!(analyze_escape(b).surviving_outcomes > 0);
        }
    }
    #[test]
    fn a_tiny_pair_in_a_three_cell_tail_cannot_claim_preparation_space() {
        let mut b = [0; 16];
        for (position, &i) in SNAKE.iter().take(13).enumerate() {
            b[i] = 1 << (22 - position);
        }
        b[2] = 8;
        b[0] = 2;
        let b = Board::from_values(b).unwrap();
        assert!(has_followup(b));
        assert!(!workspace(b, 0xfff8));
    }
    #[test]
    fn the_same_swipe_accepts_a_four_but_rejects_the_sealed_two() {
        let before = Board::from_values([
            2, 8, 2, 4, 4, 4, 32, 8, 8, 64, 128, 256, 16384, 8192, 2048, 512,
        ])
        .unwrap();
        let choice = Choice {
            direction: Direction::Left,
            cell: 7,
            exponent: 1,
        };
        assert!(!choice_workspace(before, choice));
        assert!(choice_workspace(
            before,
            Choice {
                exponent: 2,
                ..choice
            }
        ));
        assert!(choice_workspace(
            before,
            Choice {
                direction: Direction::Right,
                cell: 4,
                exponent: 1
            }
        ));
        let mut c = Controller::until_game_over();
        assert!(matches!(c.decide(before, false, true), Action::Move(_)));
        if let Some(plan) = &c.main_delivery {
            // A complete MAIN delivery may cross a cramped intermediate
            // board which the old one-swipe workspace heuristic rejects.
            let mut board = before;
            for step in &plan.steps {
                assert_eq!(step.before, board);
                let slid = board.slide(step.choice.direction).unwrap().0;
                assert!((0..16).all(|i| plan.fixed & (1 << i) == 0
                    || (slid.0[i] == before.0[i] && step.after.0[i] == before.0[i])));
                assert!(step.after.is_spawn_of(slid));
                assert!(!step.after.is_over());
                board = step.after;
            }
            assert_eq!(board.0[plan.recipient], plan.target);
            return;
        }
        assert!(choice_workspace(before, c.wanted().unwrap()));
        let p = c.pending.unwrap();
        for branch in c.branches {
            assert!(workspace(branch.board, prefix_mask(branch.board)));
        }
        if p.choice.direction == Direction::Left {
            let mut bad = p.slid;
            bad.0[7] = 1;
            c.branches = prepare_branches(p, 128, 3);
            assert_eq!(c.decide(bad, true, true), Action::Undo);
        }
    }
    #[test]
    fn a_full_ordered_snake_must_not_seal_the_work_in_one_column() {
        let before = Board::from_values([
            2, 8, 16, 2, 2, 16, 8, 4, 32, 32, 128, 1024, 16384, 8192, 4096, 2048,
        ])
        .unwrap();
        for exponent in [1, 2] {
            assert!(!choice_workspace(
                before,
                Choice {
                    direction: Direction::Right,
                    cell: 8,
                    exponent
                }
            ));
        }
        assert!(choice_workspace(
            before,
            Choice {
                direction: Direction::Left,
                cell: 11,
                exponent: 2
            }
        ));
    }
    fn trap_before() -> Board {
        Board::from_values([0, 2, 0, 0, 2, 2, 8, 8, 32, 128, 64, 8, 8192, 1024, 256, 128]).unwrap()
    }
    #[test]
    fn four_empty_top_cells_can_still_leave_only_up() {
        let slid = trap_before().slide(Direction::Down).unwrap().0;
        let mut bad = slid;
        bad.0[7] = 2;
        let mut good = slid;
        good.0[0] = 1;
        assert_eq!(bad.empty_count(), 4);
        assert!(!has_followup(bad));
        assert!(has_followup(good));
        assert!(analyze_escape(bad).surviving_outcomes > 0); // UP remains legal.
    }
    #[test]
    fn a_legal_down_with_only_terminal_spawns_is_not_a_safe_followup() {
        let b = Board::from_values([4, 8, 16, 4, 4, 16, 32, 8, 16, 64, 8, 16, 4096, 128, 32, 8])
            .unwrap();
        assert!(b.slide(Direction::Down).is_some());
        assert!(!has_followup(b));
        assert!(analyze_escape(b).surviving_outcomes > 0);
    }
    #[test]
    fn the_controller_undoes_a_trap_but_accepts_an_alternative_two() {
        let before = trap_before();
        let slid = before.slide(Direction::Down).unwrap().0;
        let mut wanted = slid;
        wanted.0[7] = 2;
        let p = Pending {
            peak_origin: None,
            before,
            slid,
            wanted,
            choice: Choice {
                direction: Direction::Down,
                cell: 7,
                exponent: 2,
            },
            rerolls: 0,
            restoring: false,
            continuation: None,
            repair: None,
            rescue: false,
            retry_prefix: None,
            row_goal: None,
            window_goal: None,
        };
        let mut c = Controller::with_search(16, 3);
        c.stop_at = None;
        c.pending = Some(p);
        c.branches = prepare_branches(p, 16, 3);
        assert!(!c.branches.iter().any(|branch| branch.board == wanted));
        let mut good = slid;
        good.0[0] = 1;
        assert!(c.branches.iter().any(|branch| branch.board == good));
        assert_eq!(c.decide(wanted, true, true), Action::Undo);
        assert_eq!(c.decide(before, false, true), Action::Move(Direction::Down));
        assert!(matches!(c.decide(good, true, true), Action::Move(_)));
        assert_eq!(c.completed.unwrap().after, good);
    }
    #[test]
    fn emergency_up_is_retained_when_no_safe_corner_continuation_exists() {
        let b = Board::from_values([
            0, 0, 0, 0, 2, 4, 8, 4, 32, 128, 64, 16, 8192, 1024, 256, 128,
        ])
        .unwrap();
        let mut children_out = Vec::new();
        children(b, None, None, &mut children_out);
        assert!(!children_out.is_empty());
        assert!(
            children_out
                .iter()
                .all(|node| node.first.direction == Direction::Up)
        );
        assert_eq!(analyze_escape(b).legal_directions, 1);
    }
}

#[cfg(test)]
mod child_order_tests {
    use super::*;
    fn original_children(b: Board, baseline: Board, fixed: u16) -> Vec<(Board, bool)> {
        let mut out = Vec::new();
        for d in [Direction::Down, Direction::Left, Direction::Right] {
            let Some((slid, _, merges)) = b.slide_with_merges(d) else {
                continue;
            };
            if !protect(slid)
                || slid.0[12] < baseline.0[12]
                || (0..16).any(|i| fixed & (1 << i) != 0 && slid.0[i] != baseline.0[i])
            {
                continue;
            }
            for cell in 0..16 {
                if slid.0[cell] != 0 || fixed & (1 << cell) != 0 {
                    continue;
                }
                for e in [1, 2] {
                    let mut after = slid;
                    after.0[cell] = e;
                    if !after.is_over() {
                        out.push((after, merges & !fixed != 0));
                    }
                }
            }
        }
        out.sort_by_key(|(after, merged)| {
            (std::cmp::Reverse(after.empty_count()), !merged, after.0)
        });
        out
    }
    #[test]
    fn stored_empty_counts_preserve_every_child_and_its_order() {
        let mut rng = 731u64;
        let mut count = 0;
        for _ in 0..1024 {
            let b = Board(std::array::from_fn(|i| {
                rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
                if i == 12 { 10 } else { ((rng >> 60) % 8) as u8 }
            }));
            for fixed in [0, 1 << 12, 0xf000, prefix_mask(b)] {
                let expected = original_children(b, b, fixed);
                assert_eq!(workspace_has_child(b, b, fixed), !expected.is_empty());
                let mut storage = [EMPTY_CHILD; 96];
                let actual = workspace_children(b, b, fixed, &mut storage);
                for child in actual.iter() {
                    assert_eq!(usize::from(child.empty), child.board.empty_count());
                }
                let actual: Vec<_> = actual.iter().map(|c| (c.board, c.merged)).collect();
                count += actual.len();
                assert_eq!(expected, actual);
            }
        }
        assert!(count > 10_000);
    }

    fn original_live(b: Board, baseline: Board, fixed: u16, depth: u8, budget: &mut usize) -> bool {
        if depth == 0 {
            return true;
        }
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        original_children(b, baseline, fixed)
            .into_iter()
            .any(|(child, _)| original_live(child, baseline, fixed, depth - 1, budget))
    }
    fn original_search(
        b: Board,
        baseline: Board,
        fixed: u16,
        depth: u8,
        merged: bool,
        budget: &mut usize,
        seen: &mut std::collections::HashSet<(Board, u8, bool)>,
    ) -> bool {
        if *budget == 0 || !seen.insert((b, depth, merged)) {
            return false;
        }
        *budget -= 1;
        if merged
            && (0..16)
                .filter(|&i| fixed & (1 << i) == 0 && b.0[i] == 0)
                .count()
                >= if (!fixed).count_ones() <= 4 { 1 } else { 2 }
            && original_live(b, baseline, fixed, 2, budget)
        {
            return true;
        }
        if depth == 0 {
            return false;
        }
        original_children(b, baseline, fixed)
            .into_iter()
            .any(|(child, did_merge)| {
                original_search(
                    child,
                    baseline,
                    fixed,
                    depth - 1,
                    merged || did_merge,
                    budget,
                    seen,
                )
            })
    }
    #[test]
    fn workspace_search_preserves_results_budget_and_every_visited_state() {
        let mut rng = 1945u64;
        for _ in 0..512 {
            let b = Board(std::array::from_fn(|i| {
                rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
                if i == 12 {
                    16
                } else {
                    ((rng >> 59) % 10) as u8
                }
            }));
            for fixed in [0, 1 << 12, 0xf000, prefix_mask(b), rng as u16] {
                for budget in [0, 1, 2, 4, 16, 64, 1024] {
                    let (mut before_budget, mut after_budget) = (budget, budget);
                    let mut before_seen = std::collections::HashSet::new();
                    let mut after_seen = rustc_hash::FxHashSet::default();
                    let before = original_search(
                        b,
                        b,
                        fixed,
                        6,
                        false,
                        &mut before_budget,
                        &mut before_seen,
                    );
                    let after =
                        workspace_search(b, b, fixed, 6, false, &mut after_budget, &mut after_seen);
                    assert_eq!(
                        (before, before_budget),
                        (after, after_budget),
                        "board={b:?}, fixed={fixed}, budget={budget}"
                    );
                    assert_eq!(before_seen, after_seen.into_iter().collect());
                }
            }
        }
    }
}
