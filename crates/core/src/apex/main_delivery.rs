//! A complete physical carry to the next larger MAIN tile survives local exits.
use super::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, Debug)]
pub(super) struct Step {
    pub before: Board,
    pub after: Board,
    pub choice: Choice,
}
#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub finish: bool,
    pub options: Vec<PlanOption>,
    pub recipient: usize,
    pub target: u8,
    pub fixed: u16,
    pub steps: VecDeque<Step>,
}
static CACHE: OnceLock<Mutex<FxHashMap<Board, Option<Plan>>>> = OnceLock::new();
static VERTICAL: OnceLock<Mutex<FxHashMap<Board, Option<Plan>>>> = OnceLock::new();
static CONSTRUCTION: OnceLock<Mutex<FxHashMap<Board, Option<Plan>>>> = OnceLock::new();
type ReplanKey = (Board, usize, u16, u8, bool, bool, Option<Board>);
static REPLANS: OnceLock<Mutex<FxHashMap<ReplanKey, Option<Plan>>>> = OnceLock::new();

#[cfg(feature = "spawn-audit")]
pub(super) fn audit_replan(plan: &Plan, board: Board) -> Option<Plan> {
    replan(plan, board)
}

fn replan(plan: &Plan, board: Board) -> Option<Plan> {
    profile_scope!("main.replan");
    let original = plan.steps.front()?.before;
    if (0..16).any(|i| plan.fixed & (1 << i) != 0 && board.0[i] != original.0[i]) {
        return None;
    }
    let key = (
        board,
        plan.recipient,
        plan.fixed,
        plan.target,
        plan.finish,
        uses_up(plan),
        Some(plan.steps.back()?.after),
    );
    let cache = REPLANS.get_or_init(|| Mutex::new(FxHashMap::default()));
    if let Some(result) = cache.lock().unwrap().get(&key) {
        return result.clone();
    }
    let endpoint = plan.steps.back()?.after;
    let result = replan_inner(plan, board).filter(|route| {
        plan.fixed.count_ones() < 3
            || prevention::no_new_barriers(endpoint, route.steps.back().map_or(board, |s| s.after))
    });
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 4096 {
        cache.clear();
    }
    cache.insert(key, result.clone());
    result
}
fn uses_up(plan: &Plan) -> bool {
    plan.steps
        .iter()
        .any(|s| s.choice.direction == Direction::Up)
}

fn replan_inner(plan: &Plan, board: Board) -> Option<Plan> {
    if plan.finish && finish::ideal(board) {
        return Some(Plan {
            steps: VecDeque::new(),
            options: Vec::new(),
            ..plan.clone()
        });
    }
    if plan.finish {
        return follow_directions(plan, board).or_else(|| tail_finish::choose(board));
    }
    if board.0[plan.recipient] == plan.target && mobility::workspace_or_handoff(board) {
        return Some(Plan {
            steps: VecDeque::new(),
            options: Vec::new(),
            ..plan.clone()
        });
    }
    if let Some(index) = plan.steps.iter().position(|s| s.before == board) {
        return Some(Plan {
            steps: plan.steps.iter().skip(index).copied().collect(),
            options: Vec::new(),
            ..plan.clone()
        });
    }
    follow_directions(plan, board)
        .or_else(|| {
            search_with_vertical(
                board,
                plan.recipient,
                plan.fixed,
                plan.target,
                100_000,
                40,
                uses_up(plan),
            )
        })
        .or_else(|| {
            beam_with_vertical(
                board,
                plan.recipient,
                plan.fixed,
                plan.target,
                uses_up(plan),
            )
        })
}

// Use the complete route as landmarks for a bounded search of new D/L/R
// swipes and physical spawns, allowing sixteen extra preparation moves.
// Incidental small tiles need not reappear at their original coordinates.
// Try 2-spawn-only first (90% spawn probability, ~9x fewer Undos!) before allowing 4-spawns.
fn follow_directions(plan: &Plan, initial: Board) -> Option<Plan> {
    profile_scope!("main.guided");
    follow_directions_inner(plan, initial, true, 80_000)
        .or_else(|| follow_directions_inner(plan, initial, false, 550_000))
}
fn follow_directions_inner(
    plan: &Plan,
    initial: Board,
    twos_only: bool,
    mut budget: usize,
) -> Option<Plan> {
    let mut arena = vec![(initial, 0usize, None::<Choice>, 0u16)];
    let mut layer = vec![0];
    let mut seen = FxHashSet::default();
    seen.insert(initial);
    let references: Vec<_> = plan.steps.iter().skip(1).collect();
    if references.is_empty() {
        return None;
    }
    // Index remaining plan steps so any board landing back on the proven route
    // splices immediately instead of re-expanding all remaining stages.
    let mut suffix_has_four = vec![false; plan.steps.len() + 1];
    for i in (0..plan.steps.len()).rev() {
        suffix_has_four[i] = suffix_has_four[i + 1] || plan.steps[i].choice.exponent == 2;
    }
    let mut step_index = FxHashMap::default();
    for (idx, step) in plan.steps.iter().enumerate().skip(1) {
        if !twos_only || !suffix_has_four[idx] {
            step_index.entry(step.before).or_insert(idx);
        }
    }
    let free_cells: Vec<usize> = (0..16).filter(|&i| plan.fixed & (1 << i) == 0).collect();
    let exponents: &[u8] = if twos_only { &[1] } else { &[1, 2] };
    let allow_up = uses_up(plan);
    for stage in 0..references.len() + 16 {
        let mut next = FxHashMap::<Board, (usize, Choice, u16, i64)>::default();
        for index in layer {
            let (before, _, _, cur_fours) = arena[index];
            for &direction in &Direction::ALL[..if allow_up { 4 } else { 3 }] {
                let Some((slid, _)) = before.slide(direction) else {
                    continue;
                };
                if (0..16).any(|i| plan.fixed & (1 << i) != 0 && slid.0[i] != initial.0[i]) {
                    continue;
                }
                for &cell in &free_cells {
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
                        if after.is_over() && !(plan.finish && finish::ideal(after)) {
                            continue;
                        }
                        let choice = Choice {
                            direction,
                            cell,
                            exponent,
                        };
                        let fours = cur_fours.saturating_add(u16::from(exponent == 2));
                        if if plan.finish {
                            finish::ideal(after)
                        } else {
                            after.0[plan.recipient] == plan.target
                                && mobility::workspace_or_handoff(after)
                        } {
                            let mut steps = VecDeque::from([Step {
                                before,
                                after,
                                choice,
                            }]);
                            let mut cursor = index;
                            while cursor != 0 {
                                let (end, parent, choice, _) = arena[cursor];
                                steps.push_front(Step {
                                    before: arena[parent].0,
                                    after: end,
                                    choice: choice.unwrap(),
                                });
                                cursor = parent;
                            }
                            return Some(Plan {
                                steps,
                                options: Vec::new(),
                                ..plan.clone()
                            });
                        }
                        if let Some(&rejoin_idx) = step_index.get(&after) {
                            let mut steps = VecDeque::from([Step {
                                before,
                                after,
                                choice,
                            }]);
                            let mut cursor = index;
                            while cursor != 0 {
                                let (end, parent, choice, _) = arena[cursor];
                                steps.push_front(Step {
                                    before: arena[parent].0,
                                    after: end,
                                    choice: choice.unwrap(),
                                });
                                cursor = parent;
                            }
                            steps.extend(plan.steps.iter().skip(rejoin_idx).copied());
                            return Some(Plan {
                                steps,
                                options: Vec::new(),
                                ..plan.clone()
                            });
                        }
                        if seen.contains(&after) {
                            continue;
                        }
                        next.entry(after).or_insert_with(|| {
                            let distance = references
                                .iter()
                                .enumerate()
                                .skip(stage.saturating_sub(6).min(references.len() - 1))
                                .take(10)
                                .map(|(n, r)| {
                                    let distance: i64 = free_cells
                                        .iter()
                                        .map(|&i| {
                                            i64::from(after.0[i].abs_diff(r.after.0[i]))
                                                * (1i64 << r.after.0[i].min(20))
                                        })
                                        .sum();
                                    distance * 1024 + (references.len() - n) as i64 * 16
                                })
                                .min()
                                .unwrap();
                            (index, choice, fours, -distance)
                        });
                    }
                }
            }
        }
        let mut candidates: Vec<_> = next.into_iter().collect();
        retain_best_by(
            &mut candidates,
            if plan.steps.len() > 64 { 64 } else { 256 },
            |a, b| (std::cmp::Reverse(a.1.3), a.0.0).cmp(&(std::cmp::Reverse(b.1.3), b.0.0)),
        );
        layer = candidates
            .into_iter()
            .map(|(board, (parent, choice, fours, _))| {
                seen.insert(board);
                let index = arena.len();
                arena.push((board, parent, Some(choice), fours));
                index
            })
            .collect();
        if layer.is_empty() {
            return None;
        }
    }
    None
}

pub(super) fn guided_endpoint(
    initial: Board,
    recipient: usize,
    fixed: u16,
    target: u8,
    mut steps: VecDeque<Step>,
) -> Option<Plan> {
    let choice = steps.front()?.choice;
    steps.push_front(Step {
        before: initial,
        after: initial,
        choice,
    });
    let plan = Plan {
        finish: false,
        options: Vec::new(),
        recipient,
        fixed,
        target,
        steps,
    };
    follow_directions_inner(&plan, initial, false, 550_000)
}

pub(super) fn expanded_endpoint(
    baseline: Board,
    board: Board,
    recipient: usize,
    target: u8,
) -> Option<Plan> {
    let position = SNAKE.iter().position(|&i| i == recipient)?;
    let fixed =
        mobility::prefix_mask(baseline) & SNAKE[..position].iter().fold(0u16, |m, &i| m | (1 << i));
    if board.empty_count() < 3
        || (0..16).any(|i| fixed & (1 << i) != 0 && board.0[i] != baseline.0[i])
    {
        return None;
    }
    let key = (board, recipient, fixed, target, false, false, None);
    let cache = REPLANS.get_or_init(|| Mutex::new(FxHashMap::default()));
    let known = cache.lock().unwrap().get(&key).cloned();
    let route = if let Some(route) = known {
        route
    } else {
        let found = if board.0[recipient] == target && mobility::workspace_or_handoff(board) {
            Some(Plan {
                finish: false,
                options: Vec::new(),
                recipient,
                target,
                fixed,
                steps: VecDeque::new(),
            })
        } else {
            search_inner(board, recipient, fixed, target, 100_000, 40, false, false).or_else(|| {
                beam_inner(
                    board,
                    recipient,
                    fixed,
                    target,
                    false,
                    (250_000, 64, false),
                    false,
                )
            })
        };
        let mut cache = cache.lock().unwrap();
        if cache.len() >= 4096 {
            cache.clear();
        }
        cache.insert(key, found.clone());
        found
    }?;
    prevention::allows(baseline, route.steps.back().map_or(board, |s| s.after)).then_some(route)
}

pub(super) fn choose(b: Board) -> Option<Plan> {
    choose_inner(b, false)
}
pub(super) fn choose_with_construction(b: Board) -> Option<Plan> {
    let ready = choose(b);
    if ready.as_ref().is_some_and(|p| {
        p.finish
            || mobility::prefix_mask(b).count_ones() < 7
            || prevention::no_new_barriers(b, p.steps.back().map_or(b, |s| s.after))
    }) {
        return ready;
    }
    construct(b).or(ready)
}
pub(super) fn construct(b: Board) -> Option<Plan> {
    let prefix = mobility::prefix_mask(b);
    if !mobility::protect(b) || prefix.count_ones() < 3 || b.empty_count() > 2 {
        return None;
    }
    if prefix.count_ones() < 7 && deferred_corner(b) {
        return None;
    }
    let position = SNAKE.iter().position(|&i| prefix & (1 << i) == 0)?;
    let position = if b.0[SNAKE[position]] >= 4 {
        position
    } else {
        position.checked_sub(1)?
    };
    let recipient = SNAKE[position];
    let tile = b.0[recipient];
    if recipient < 4 || !(3..16).contains(&tile) {
        return None;
    }
    let cache = CONSTRUCTION.get_or_init(|| Mutex::new(FxHashMap::default()));
    if let Some(found) = cache.lock().unwrap().get(&b) {
        return found.clone();
    }
    let fixed = SNAKE[..position].iter().fold(0u16, |m, &i| m | (1 << i));
    let mass: u64 = (0..16)
        .filter(|&i| fixed & (1 << i) == 0 && b.0[i] > 0 && b.0[i] <= tile)
        .map(|i| 1u64 << b.0[i])
        .sum();
    if mass + 128 * 4 < 1u64 << (tile + 1) {
        return None;
    }
    // Missing material may come from legal 2/4 spawns. Unlike a local Repair,
    // commit only after witnessing the entire next MAIN doubling.
    let found = beam_with_limits(b, recipient, fixed, tile + 1, false, (500_000, 128, true))
        .filter(|p| !sealed::proved_dead(p.steps.back().map_or(b, |s| s.after)));
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 8192 {
        cache.clear();
    }
    cache.insert(b, found.clone());
    found
}
pub(super) fn choose_vertical(b: Board) -> Option<Plan> {
    if mobility::prefix_mask(b) & 0xf000 == 0xf000
        || (b.0[15] > 0
            && b.0[12] > b.0[13]
            && b.0[13] > b.0[14]
            && b.0[14] > b.0[15]
            && b.0[..12].iter().all(|&e| e <= b.0[15]))
    {
        return None;
    }
    choose_inner(b, true).filter(uses_up)
}
fn choose_inner(b: Board, vertical: bool) -> Option<Plan> {
    profile_scope!("main.choose");
    if let Some(plan) = tail_finish::choose(b) {
        return Some(plan);
    }
    if !mobility::protect(b) || b.max_tile() < 4096 || b.empty_count() > 4 {
        return None;
    }
    let cache =
        if vertical { &VERTICAL } else { &CACHE }.get_or_init(|| Mutex::new(FxHashMap::default()));
    if let Some(p) = cache.lock().unwrap().get(&b) {
        return p.clone();
    }
    let prefix = mobility::prefix_mask(b);
    let mut found = None;
    // Earlier MAIN targets outrank later ones, but a bounded miss allows the
    // next target to prepare the smaller pair needed by that earlier merge.
    for (position, &recipient) in SNAKE.iter().enumerate().take(12) {
        let tile = b.0[recipient];
        if tile < 3 || recipient < 4 {
            continue;
        }
        let fixed = SNAKE[..position].iter().fold(0u16, |m, &i| m | (1 << i));
        if fixed & prefix != fixed {
            continue;
        }
        let supply: Vec<_> = (0..16)
            .filter(|&i| i != recipient && fixed & (1 << i) == 0)
            .map(|i| b.0[i])
            .collect();
        let ready = supply.iter().filter(|&&e| e == tile).count();
        let halves = supply.iter().filter(|&&e| e + 1 == tile).count();
        if ready == 0 && halves < 2 {
            continue;
        }
        // Preparation of two halves gets a short exact search. A present
        // mate may need a longer detour around the small interior blocker.
        // A small interior waiter must reach its next larger existing stock.
        // Stopping at the first doubling can seal the remaining carry path.
        let carry_target = position
            .checked_sub(1)
            .map(|p| b.0[SNAKE[p]])
            .unwrap_or(tile + 1)
            .max(tile + 1);
        // Do not demand a remote large anchor while its material is still
        // missing. Grow the next pair normally until a full carry is funded.
        // Once funded, partial doublings may not replace the complete route.
        let carry_mass: u64 = (0..16)
            .filter(|&i| fixed & (1 << i) == 0 && b.0[i] > 0 && b.0[i] < carry_target)
            .map(|i| 1u64 << b.0[i])
            .sum();
        let target = if carry_mass >= 1u64 << carry_target {
            carry_target
        } else {
            tile + 1
        };
        let long = ready > 0 || target > tile + 1;
        let budget = if long { 100_000 } else { 4096 };
        let depth = if long { 40 } else { 6 };
        // Optimistic mass bound: larger tiles cannot be split and each
        // accepted spawn adds at most four. A miss leaves other goals live.
        let mass: u64 = (0..16)
            .filter(|&i| fixed & (1 << i) == 0 && b.0[i] > 0 && b.0[i] < target)
            .map(|i| 1u64 << b.0[i])
            .sum();
        if mass + u64::from(depth) * 4 < 1u64 << target {
            continue;
        }
        if let Some(plan) =
            search_with_vertical(b, recipient, fixed, target, budget, depth, vertical)
                .or_else(|| {
                    // Two existing halves can need more than six swipes to
                    // reach the waiter. Certify that full preparation before
                    // falling back to unrelated small-tile repairs.
                    (halves >= 2 && fixed.count_ones() >= 7)
                        .then(|| beam_with_vertical(b, recipient, fixed, target, vertical))
                        .flatten()
                })
                .filter(|p| !sealed::proved_dead(p.steps.back().map_or(b, |s| s.after)))
        {
            found = Some(plan);
            break;
        }
    }
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 8192 {
        cache.clear();
    }
    cache.insert(b, found.clone());
    found
}

#[cfg(test)]
fn search(
    initial: Board,
    recipient: usize,
    fixed: u16,
    target: u8,
    budget: usize,
    depth: u8,
) -> Option<Plan> {
    search_with_vertical(initial, recipient, fixed, target, budget, depth, false)
}
fn search_with_vertical(
    initial: Board,
    recipient: usize,
    fixed: u16,
    target: u8,
    budget: usize,
    depth: u8,
    vertical: bool,
) -> Option<Plan> {
    // Pass 1: 2-spawn-only BFS (half branching factor, zero 4-spawn Undo spikes!).
    // Pass 2: Full [1, 2] BFS fallback preserves 100% completeness.
    if initial.empty_count() >= 2 {
        let pass1 = (budget / 3).max(1024).min(budget);
        if let Some(plan) = search_inner(
            initial, recipient, fixed, target, pass1, depth, vertical, true,
        ) {
            return Some(plan);
        }
    }
    search_inner(
        initial, recipient, fixed, target, budget, depth, vertical, false,
    )
}
#[allow(clippy::too_many_arguments)]
fn search_inner(
    initial: Board,
    recipient: usize,
    fixed: u16,
    target: u8,
    budget: usize,
    depth: u8,
    vertical: bool,
    twos_only: bool,
) -> Option<Plan> {
    let mut nodes = vec![(initial, 0usize, None::<Choice>, 0u8)];
    let mut seen = FxHashSet::default();
    seen.insert(initial);
    let exponents: &[u8] = if twos_only { &[1] } else { &[1, 2] };
    let mut at = 0;
    while at < nodes.len() {
        let (b, _, _, level) = nodes[at];
        if level >= depth {
            at += 1;
            continue;
        }
        for &direction in &Direction::ALL[..if vertical { 4 } else { 3 }] {
            let Some((slid, _, merges)) = b.slide_with_merges(direction) else {
                continue;
            };
            if (0..16).any(|i| fixed & (1 << i) != 0 && slid.0[i] != initial.0[i]) {
                continue;
            }
            for cell in 0..16 {
                if slid.0[cell] != 0 || fixed & (1 << cell) != 0 {
                    continue;
                }
                for &exponent in exponents {
                    let mut after = slid;
                    after.0[cell] = exponent;
                    if after.is_over() || !seen.insert(after) {
                        continue;
                    }
                    let choice = Choice {
                        direction,
                        cell,
                        exponent,
                    };
                    let id = nodes.len();
                    nodes.push((after, at, Some(choice), level + 1));
                    if after.0[recipient] == target
                        && merges & (1 << recipient) != 0
                        && mobility::workspace_or_handoff(after)
                    {
                        let mut steps = VecDeque::new();
                        let mut n = id;
                        while n != 0 {
                            let (end, parent, choice, _) = nodes[n];
                            steps.push_front(Step {
                                before: nodes[parent].0,
                                after: end,
                                choice: choice.unwrap(),
                            });
                            n = parent;
                        }
                        return Some(Plan {
                            finish: false,
                            options: Vec::new(),
                            recipient,
                            target,
                            fixed,
                            steps,
                        });
                    }
                    if nodes.len() >= budget {
                        return None;
                    }
                }
            }
        }
        at += 1;
    }
    None
}

fn beam_with_vertical(
    initial: Board,
    recipient: usize,
    fixed: u16,
    target: u8,
    vertical: bool,
) -> Option<Plan> {
    beam_with_limits(
        initial,
        recipient,
        fixed,
        target,
        vertical,
        (250_000, 64, false),
    )
}
fn beam_with_limits(
    initial: Board,
    recipient: usize,
    fixed: u16,
    target: u8,
    vertical: bool,
    limits: (usize, usize, bool),
) -> Option<Plan> {
    profile_scope!("main.beam");
    let (budget, depth, settled) = limits;
    if settled {
        let base = beam_inner(initial, recipient, fixed, target, vertical, limits, false)?;
        if initial.empty_count() >= 2 && base.steps.iter().any(|s| s.choice.exponent == 2) {
            let pass1 = (budget / 3).max(16_384).min(budget);
            if let Some(twos) = beam_inner(
                initial,
                recipient,
                fixed,
                target,
                vertical,
                (pass1, depth, settled),
                true,
            ) {
                return Some(twos);
            }
        }
        return Some(base);
    }
    if !vertical && initial.empty_count() >= 2 {
        let pass1 = (budget / 3).max(16_384).min(budget);
        if let Some(plan) = beam_inner(
            initial,
            recipient,
            fixed,
            target,
            vertical,
            (pass1, depth, settled),
            true,
        ) {
            return Some(plan);
        }
    }
    beam_inner(initial, recipient, fixed, target, vertical, limits, false)
}
fn beam_inner(
    initial: Board,
    recipient: usize,
    fixed: u16,
    target: u8,
    vertical: bool,
    limits: (usize, usize, bool),
    twos_only: bool,
) -> Option<Plan> {
    let (mut budget, depth, settled) = limits;
    let ceiling = (0..16)
        .filter(|&i| fixed & (1 << i) == 0)
        .map(|i| initial.0[i])
        .max()
        .unwrap_or(0)
        .max(target);
    let mut arena = vec![(initial, 0usize, None::<Choice>, 0u16)];
    let mut layer = vec![0];
    let mut seen = FxHashSet::default();
    seen.insert(initial);
    let exponents: &[u8] = if twos_only { &[1] } else { &[1, 2] };
    for _ in 0..depth {
        let mut next = FxHashMap::<Board, (usize, Choice, u16, i64)>::default();
        for index in layer {
            let (before, _, _, cur_fours) = arena[index];
            for &direction in &Direction::ALL[..if vertical { 4 } else { 3 }] {
                let Some((slid, _, merges)) = before.slide_with_merges(direction) else {
                    continue;
                };
                if (0..16).any(|i| {
                    fixed & (1 << i) != 0 && slid.0[i] != initial.0[i]
                        || fixed & (1 << i) == 0 && slid.0[i] > ceiling
                }) {
                    continue;
                }
                for cell in 0..16 {
                    if slid.0[cell] != 0 || fixed & (1 << cell) != 0 {
                        continue;
                    }
                    for &exponent in exponents {
                        if budget == 0 {
                            return None;
                        }
                        budget -= 1;
                        let mut after = slid;
                        after.0[cell] = exponent;
                        if after.is_over() || seen.contains(&after) {
                            continue;
                        }
                        let choice = Choice {
                            direction,
                            cell,
                            exponent,
                        };
                        let fours = cur_fours.saturating_add(u16::from(exponent == 2));
                        if after.0[recipient] == target
                            && merges & (1 << recipient) != 0
                            && mobility::workspace_or_handoff(after)
                            && (!settled || prevention::settled(initial, after))
                        {
                            let mut steps = VecDeque::from([Step {
                                before,
                                after,
                                choice,
                            }]);
                            let mut cursor = index;
                            while cursor != 0 {
                                let (end, parent, choice, _) = arena[cursor];
                                steps.push_front(Step {
                                    before: arena[parent].0,
                                    after: end,
                                    choice: choice.unwrap(),
                                });
                                cursor = parent;
                            }
                            return Some(Plan {
                                finish: false,
                                options: Vec::new(),
                                recipient,
                                target,
                                fixed,
                                steps,
                            });
                        }
                        next.entry(after).or_insert_with(|| {
                            let waiter = after.0[recipient];
                            let mate = (0..16)
                                .filter(|&i| {
                                    i != recipient && fixed & (1 << i) == 0 && after.0[i] == waiter
                                })
                                .map(|i| {
                                    (i / 4).abs_diff(recipient / 4)
                                        + (i % 4).abs_diff(recipient % 4)
                                })
                                .min()
                                .unwrap_or(16);
                            let rank = if waiter <= target {
                                i64::from(waiter) * 10_000_000
                            } else {
                                -100_000_000
                            } - mate as i64 * 50_000
                                + after.empty_count() as i64 * 5000
                                + evaluate(after) as i64;
                            (index, choice, fours, rank)
                        });
                    }
                }
            }
        }
        let mut next: Vec<_> = next.into_iter().collect();
        retain_best_by(&mut next, 256, |a, b| {
            b.1.3.cmp(&a.1.3).then_with(|| a.0.0.cmp(&b.0.0))
        });
        layer = Vec::new();
        for (board, (parent, choice, fours, _)) in next {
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

/// Keep the full MAIN endpoint. In working space, a different observed spawn
/// may replace the route only with another complete physical certificate.
pub(super) fn drive(
    c: &mut Controller,
    board: Board,
    can_undo: bool,
    allow_undo: bool,
) -> Option<Action> {
    profile_scope!("main.drive");
    let plan = c.main_delivery.as_mut()?;
    if let Some(mut p) = c.pending.take() {
        if p.restoring {
            if board != p.before {
                c.status = Status::InvalidRestoration;
                return Some(Action::Stop);
            }
            p.restoring = false;
            c.pending = Some(p);
            c.status = Status::Moving;
            return Some(Action::Move(p.choice.direction));
        }
        if !board.is_spawn_of(p.slid) {
            c.status = Status::InvalidSpawn;
            return Some(Action::Stop);
        }
        // In the final nine working cells, a tight alternative needs an actual
        // remaining delivery certificate.
        // Merely having completed an intermediate pair proves no onward route;
        // retain the certified final spawn in that case. Full ideal finishes
        // and the existing roomy-space handoff remain eligible.
        let alternative = (board != p.wanted)
            .then(|| replan(plan, board))
            .flatten()
            .filter(|route| {
                plan.fixed.count_ones() < 7
                    || board.empty_count() >= 3
                    || route.finish
                    || !route.steps.is_empty()
            });
        if board != p.wanted && alternative.is_none() {
            if !can_undo || !allow_undo {
                c.pending = Some(p);
                c.status = Status::UndoDisabled;
                return Some(Action::Stop);
            }
            if p.rerolls >= c.retry_limit {
                c.pending = Some(p);
                c.status = Status::RetryLimit;
                return Some(Action::Stop);
            }
            p.rerolls += 1;
            p.restoring = true;
            c.pending = Some(p);
            c.status = Status::Restoring;
            return Some(Action::Undo);
        }
        let cell = (0..16).find(|&i| board.0[i] != p.slid.0[i]).unwrap();
        c.completed = Some(CompletedTurn {
            before: p.before,
            after: board,
            choice: Choice {
                direction: p.choice.direction,
                cell,
                exponent: board.0[cell],
            },
            rerolls: p.rerolls,
            retry_prefix: p.retry_prefix,
        });
        #[cfg(feature = "spawn-audit")]
        if audit::observation_only() {
            return Some(Action::Stop);
        }
        if let Some(replacement) = alternative {
            *plan = replacement;
        } else {
            plan.steps.pop_front();
        }
        plan.options.clear();
    }
    let Some(step) = plan.steps.front().copied() else {
        debug_assert_eq!(board.0[plan.recipient], plan.target);
        let finishing = plan.finish;
        c.main_delivery = None;
        c.peak_origin = c
            .peak_origin
            .filter(|&origin| !prevention::settled(origin, board));
        if finishing {
            debug_assert!(finish::ideal(board) && board.is_over());
            c.status = Status::Complete;
            return Some(Action::Stop);
        }
        return None;
    };
    if step.before != board {
        c.main_delivery = None;
        return None;
    }
    // Hand off immediately to the exact Bellman-optimal 5/6-cell MDP whenever
    // an ongoing multi-step plan enters a covered endgame/cascade stage.
    if c.completed.is_some() && tail_finish::mdp_decide(board).is_some() {
        c.main_delivery = None;
        return None;
    }
    let slid = board.slide(step.choice.direction).unwrap().0;
    debug_assert!((0..16).all(|i| plan.fixed & (1 << i) == 0 || slid.0[i] == board.0[i]));
    c.pending = Some(Pending {
        before: board,
        slid,
        wanted: step.after,
        choice: step.choice,
        rerolls: 0,
        restoring: false,
        continuation: None,
        repair: None,
        rescue: false,
        retry_prefix: None,
        peak_origin: None,
        window_goal: None,
        row_goal: None,
    });
    // Defer speculative multi-spawn option enumeration to Controller::plans()!
    // When the 1 real spawn lands, drive() evaluates replan(plan, board) directly.
    plan.options.clear();
    c.status = Status::Moving;
    Some(Action::Move(step.choice.direction))
}

pub(super) fn options(plan: &Plan, pending: Option<Pending>) -> Vec<PlanOption> {
    let Some(step) = plan.steps.front() else {
        return Vec::new();
    };
    if !plan.options.is_empty() {
        return plan.options.clone();
    }
    let mut out = vec![PlanOption {
        cell: step.choice.cell,
        tile: 1u32 << step.choice.exponent,
        next_action: plan
            .steps
            .get(1)
            .map_or(step.choice.direction, |s| s.choice.direction),
        merge_target: Some(1u32 << plan.target),
    }];
    let Some(p) = pending else {
        return out;
    };
    if p.slid.empty_count() >= 4 {
        for cell in 0..16 {
            if p.slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                if cell == step.choice.cell && exponent == step.choice.exponent {
                    continue;
                }
                let mut after = p.slid;
                after.0[cell] = exponent;
                if let Some(route) = replan(plan, after) {
                    out.push(PlanOption {
                        cell,
                        tile: 1u32 << exponent,
                        next_action: route
                            .steps
                            .front()
                            .map_or(step.choice.direction, |s| s.choice.direction),
                        merge_target: Some(1u32 << plan.target),
                    });
                }
            }
        }
    }
    out
}

#[cfg(feature = "spawn-audit")]
pub(in crate::apex) fn audit_memos() -> Vec<crate::apex::audit::Restore> {
    vec![
        crate::apex::audit::snapshot(&CACHE),
        crate::apex::audit::snapshot(&VERTICAL),
        crate::apex::audit::snapshot(&CONSTRUCTION),
        crate::apex::audit::snapshot(&REPLANS),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_completed_alternative_must_keep_the_endpoint_barrier_contract() {
        let initial = Board([2, 3, 0, 1, 3, 6, 3, 1, 7, 9, 10, 11, 17, 16, 13, 12]);
        let plan = construct(initial).unwrap();
        let endpoint = plan.steps.back().unwrap().after;
        assert!(replan(&plan, endpoint).is_some_and(|p| p.steps.is_empty()));
        let blocked = Board([1, 2, 0, 0, 2, 8, 7, 2, 8, 9, 10, 11, 17, 16, 13, 12]);
        assert!(replan_inner(&plan, blocked).is_some_and(|p| p.steps.is_empty()));
        assert!(replan(&plan, blocked).is_none());
        // A cache hit must obey the same contract as the initial search.
        assert!(replan(&plan, blocked).is_none());
    }
    #[test]
    fn vertical_fallback_completes_the_recorded_main_pair_without_poisoning_normal_routes() {
        let before = Board::from_values([
            0, 2, 16, 16, 4, 16, 128, 2048, 2048, 1024, 512, 8, 131072, 8192, 4096, 512,
        ])
        .unwrap();
        assert!(
            choose(before).is_none(),
            "the D/L/R-only search has no certificate"
        );
        let plan = choose_vertical(before).expect("complete MAIN certificate with a safe UP");
        assert!(uses_up(&plan));
        assert_eq!((plan.recipient, plan.target, plan.fixed), (14, 13, 0x3000));
        let mut current = before;
        let mut tracked = 1u16 << plan.recipient;
        for step in &plan.steps {
            assert_eq!(step.before, current);
            let (mut after, _, tag) = current
                .slide_tracking(step.choice.direction, tracked)
                .unwrap();
            assert!((0..16).all(|i| plan.fixed & (1 << i) == 0 || after.0[i] == before.0[i]));
            assert_eq!(after.0[step.choice.cell], 0);
            after.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(after, step.after);
            tracked = tag;
            current = after;
        }
        assert_eq!(
            tracked,
            1 << plan.recipient,
            "the original waiting tile must be delivered"
        );
        assert_eq!(current.values()[plan.recipient], 8192);
        assert!(mobility::workspace_or_handoff(current));
        assert!(prevention::settled(before, current));
        assert!(
            choose(before).is_none(),
            "vertical and ordinary caches are independent"
        );
    }
    #[test]
    fn a_long_carry_reuses_directions_without_pinning_incidental_spawns() {
        let initial =
            Board::from_values([0, 2, 0, 0, 4, 0, 4, 4, 8, 32, 32, 16, 1024, 128, 64, 32]).unwrap();
        use Direction::{Down as D, Left as L, Right as R};
        let choices = [
            (D, 1, 1),
            (D, 1, 2),
            (D, 2, 2),
            (D, 3, 2),
            (D, 0, 2),
            (D, 3, 1),
            (D, 2, 1),
            (L, 6, 2),
            (D, 7, 2),
            (R, 4, 2),
            (R, 4, 2),
            (R, 4, 2),
            (R, 4, 2),
            (R, 4, 1),
            (R, 4, 2),
            (L, 3, 1),
            (D, 0, 1),
        ];
        let mut board = initial;
        let mut steps = VecDeque::new();
        for (direction, cell, exponent) in choices {
            let mut after = board.slide(direction).unwrap().0;
            assert_eq!(after.0[cell], 0);
            after.0[cell] = exponent;
            steps.push_back(Step {
                before: board,
                after,
                choice: Choice {
                    direction,
                    cell,
                    exponent,
                },
            });
            board = after;
        }
        assert_eq!(board.0[15], 6);
        let plan = Plan {
            finish: false,
            options: Vec::new(),
            recipient: 15,
            target: 6,
            fixed: 0x7000,
            steps,
        };
        let slid = initial.slide(D).unwrap().0;
        let mut accepted = 0;
        for cell in 0..16 {
            if slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let mut actual = slid;
                actual.0[cell] = exponent;
                if let Some(proof) = replan(&plan, actual) {
                    for step in proof.steps {
                        assert_eq!(actual, step.before);
                        actual = actual.slide(step.choice.direction).unwrap().0;
                        assert_eq!(actual.0[step.choice.cell], 0);
                        actual.0[step.choice.cell] = step.choice.exponent;
                        assert_eq!(actual, step.after);
                        assert_eq!(actual.0[12..15], initial.0[12..15]);
                    }
                    assert_eq!(actual.0[15], 6);
                    assert!(mobility::workspace_or_handoff(actual));
                    accepted += 1;
                }
            }
        }
        assert!(
            accepted >= 4,
            "the complete carry must accept several spawn positions"
        );
    }
    #[test]
    fn roomy_main_delivery_lists_and_accepts_all_same_goal_certificates() {
        let before = Board::from_values([
            2, 16, 0, 0, 2, 2, 16, 4, 64, 64, 256, 1024, 32768, 16384, 4096, 2048,
        ])
        .unwrap();
        let mut controller = Controller::until_game_over();
        controller.depth = 6;
        assert_eq!(
            controller.decide(before, false, true),
            Action::Move(Direction::Right)
        );
        let pending = controller.pending.unwrap();
        let owned = controller.main_delivery.clone().unwrap();
        assert_eq!(pending.slid.empty_count(), 4);
        assert_eq!(controller.plans().len(), 8);
        for cell in 0..16 {
            if pending.slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let mut after = pending.slid;
                after.0[cell] = exponent;
                let proof = replan(&owned, after).expect("entire owned endpoint remains reachable");
                let mut board = after;
                for step in proof.steps {
                    assert_eq!(board, step.before);
                    board = board.slide(step.choice.direction).unwrap().0;
                    assert_eq!(board.0[step.choice.cell], 0);
                    board.0[step.choice.cell] = step.choice.exponent;
                    assert_eq!(board, step.after);
                    assert!(
                        (0..16).all(|i| owned.fixed & (1 << i) == 0 || board.0[i] == before.0[i])
                    );
                }
                assert_eq!(board.0[owned.recipient], owned.target);
                let mut observed = controller.clone();
                assert!(matches!(
                    observed.decide(after, true, true),
                    Action::Move(_)
                ));
                let turn = observed.completed.unwrap();
                assert_eq!(turn.choice.cell, cell);
                assert_eq!(turn.choice.exponent, exponent);
                assert_eq!(turn.rerolls, 0);
            }
        }
    }
    #[test]
    fn an_interior_carry_reaches_existing_stock_before_releasing_the_plan() {
        let values = [
            2, 16, 8, 2, 8, 32, 2, 2, 8, 64, 256, 1024, 32768, 16384, 4096, 2048,
        ];
        // The rule follows relative values, not the historical 8/64 tiles.
        for factor in [1, 2] {
            let initial = Board::from_values(values.map(|v| v * factor)).unwrap();
            let plan = choose(initial).expect("complete interior carry");
            assert_eq!(plan.recipient, 8);
            assert_eq!(1u32 << plan.target, 64 * factor);
            assert_eq!(plan.fixed, 0xfe00);
            let mut board = initial;
            for step in &plan.steps {
                assert_eq!(step.before, board);
                assert_ne!(step.choice.direction, Direction::Up);
                let mut after = board.slide(step.choice.direction).unwrap().0;
                assert!((0..16).all(|i| plan.fixed & (1 << i) == 0 || after.0[i] == initial.0[i]));
                assert_eq!(after.0[step.choice.cell], 0);
                after.0[step.choice.cell] = step.choice.exponent;
                assert_eq!(after, step.after);
                board = after;
            }
            assert_eq!(board.values()[8], 64 * factor);
            assert!(mobility::workspace_or_handoff(board));
            for seed in [7, 731, 1945] {
                let mut game = crate::Game::new(seed);
                game.board = initial;
                let mut c = Controller::until_game_over();
                let mut accepted = 0;
                for _ in 0..20_000 {
                    let action = c.decide(game.board, game.can_undo(), true);
                    if c.completed.is_some() {
                        accepted += 1;
                        assert!(
                            (0..16)
                                .all(|i| plan.fixed & (1 << i) == 0
                                    || game.board.0[i] == initial.0[i])
                        );
                        if game.board.0[plan.recipient] == plan.target {
                            break;
                        }
                    }
                    assert!(
                        c.main_delivery.is_some(),
                        "carry released before its final target"
                    );
                    match action {
                        Action::Move(d) => assert!(game.play(d)),
                        Action::Undo => assert!(game.undo()),
                        Action::Stop => panic!("factor {factor} seed {seed}: {:?}", c.status),
                    }
                }
                assert!(accepted > 0);
                assert_eq!(game.board.0[plan.recipient], plan.target);
                assert!(mobility::workspace_or_handoff(game.board));
                eprintln!(
                    "CARRY factor={factor} seed={seed} moves={} undos={} target={}",
                    game.moves,
                    game.undos,
                    game.board.values()[8]
                );
            }
        }
    }
    #[test]
    fn a_bounded_miss_cannot_return_only_the_first_doubling() {
        let b = Board::from_values([
            2, 16, 8, 2, 8, 32, 2, 2, 8, 64, 256, 1024, 32768, 16384, 4096, 2048,
        ])
        .unwrap();
        // 8->16 fits this depth, but the required 8->64 carry does not.
        assert!(search(b, 8, 0xfe00, 6, 100_000, 2).is_none());
        let closed = Board::from_values([
            2, 16, 8, 2, 2, 32, 2, 4, 32, 64, 256, 1024, 32768, 16384, 4096, 2048,
        ])
        .unwrap();
        assert!(search(closed, 8, 0xfe00, 6, 100_000, 40).is_none());
    }
    #[test]
    fn a_remote_unfunded_anchor_does_not_suppress_the_ready_main_pair() {
        let b = Board::from_values([2, 2, 0, 0, 8, 8, 0, 0, 2, 16, 4, 2, 4096, 8, 8, 4]).unwrap();
        let plan = choose(b).expect("8+8 remains a valid MAIN preparation");
        assert_eq!((plan.recipient, plan.target, plan.steps.len()), (13, 4, 1));
        assert_eq!(
            plan.steps[0].choice,
            Choice {
                direction: Direction::Left,
                cell: 1,
                exponent: 1,
            }
        );
    }
    #[test]
    fn recorded_main_deliveries_are_selected_and_completed_with_real_undo() {
        let cases = [
            [
                0, 16, 2, 4, 4, 64, 32, 8, 64, 128, 256, 512, 16384, 8192, 4096, 1024,
            ],
            [
                2, 32, 2, 4, 0, 16, 32, 16, 2, 64, 128, 256, 32768, 8192, 2048, 512,
            ],
            [
                4, 32, 2, 4, 4, 16, 32, 16, 0, 64, 128, 256, 65536, 32768, 8192, 4096,
            ],
        ];
        for (case, values) in cases.into_iter().enumerate() {
            let before = Board::from_values(values).unwrap();
            let expected = choose(before).expect("recorded MAIN delivery");
            for seed in [7, 731, 1945] {
                let mut g = crate::Game::new(seed);
                g.board = before;
                let mut c = Controller::until_game_over();
                let mut action = c.decide(g.board, false, true);
                assert!(c.main_delivery.is_some());
                let mut completed = false;
                for _ in 0..20_000 {
                    match action {
                        Action::Move(d) => {
                            assert_ne!(d, Direction::Up);
                            assert!(g.play(d));
                        }
                        Action::Undo => assert!(g.undo()),
                        Action::Stop => panic!("case {case} seed {seed}: {:?}", c.status),
                    }
                    action = c.decide(g.board, g.can_undo(), true);
                    if g.board.0[expected.recipient] == expected.target && c.completed.is_some() {
                        completed = true;
                        break;
                    }
                    // On every accepted intermediate board, the original
                    // route remains owned by the controller, including Undo.
                    assert!(c.main_delivery.is_some());
                }
                assert!(completed);
                eprintln!(
                    "MAIN_DELIVERY case={} seed={seed} recipient={} target={} moves={} undos={} after={:?}",
                    case + 1,
                    expected.recipient,
                    1u32 << expected.target,
                    g.moves,
                    g.undos,
                    g.board.values()
                );
                assert!(
                    (0..16).all(|i| expected.fixed & (1 << i) == 0 || g.board.0[i] == before.0[i])
                );
            }
        }
    }
    #[test]
    fn reset_cancels_a_delivery_and_wrong_restore_is_rejected() {
        let b = Board::from_values([
            2, 32, 2, 4, 0, 16, 32, 16, 2, 64, 128, 256, 32768, 8192, 2048, 512,
        ])
        .unwrap();
        let mut c = Controller::until_game_over();
        assert!(matches!(c.decide(b, false, true), Action::Move(_)));
        let pending = c.pending.unwrap();
        let mut wrong = pending.slid;
        let cell = (0..16)
            .find(|&i| wrong.0[i] == 0 && i != pending.choice.cell)
            .unwrap_or(pending.choice.cell);
        wrong.0[cell] = if cell == pending.choice.cell {
            3 - pending.choice.exponent
        } else {
            1
        };
        // A legal alternative may now have a full endpoint proof. Exercise the
        // restoration check after an Undo has already been issued.
        c.pending.as_mut().unwrap().restoring = true;
        assert_ne!(wrong, pending.before);
        assert_eq!(c.decide(wrong, true, true), Action::Stop);
        assert_eq!(c.status, Status::InvalidRestoration);
        c.reset();
        assert!(c.main_delivery.is_none() && c.pending.is_none());
    }
}

#[cfg(test)]
mod tight_spawn_tests {
    use super::*;
    #[test]
    fn a_completed_intermediate_pair_is_not_a_tight_alternative_delivery_certificate() {
        let before = Board([1, 2, 2, 2, 9, 4, 4, 1, 10, 11, 12, 13, 17, 16, 15, 14]);
        let mut wanted = before.slide(Direction::Left).unwrap().0;
        let mut observed = wanted;
        wanted.0[3] = 1;
        observed.0[7] = 1;
        let plan = Plan {
            finish: false,
            options: Vec::new(),
            recipient: 5,
            target: 5,
            fixed: 0xff10,
            steps: VecDeque::from([Step {
                before,
                after: wanted,
                choice: Choice {
                    direction: Direction::Left,
                    cell: 3,
                    exponent: 1,
                },
            }]),
        };
        assert_eq!(observed.empty_count(), 1);
        assert!(replan(&plan, observed).unwrap().steps.is_empty());
        let mut controller = Controller::until_game_over();
        controller.main_delivery = Some(plan);
        assert_eq!(
            controller.decide(before, false, true),
            Action::Move(Direction::Left)
        );
        assert_eq!(controller.decide(observed, true, true), Action::Undo);
        assert!(controller.completed.is_none());
        assert_eq!(
            controller.decide(before, true, true),
            Action::Move(Direction::Left)
        );
        assert!(matches!(
            controller.decide(wanted, true, true),
            Action::Move(_)
        ));
        let turn = controller.completed.unwrap();
        assert_eq!((turn.after, turn.rerolls), (wanted, 1));
    }

    #[test]
    fn all_six_tight_spawns_keep_the_same_full_main_endpoint() {
        let value: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/tight-main-route.json"))
                .unwrap();
        let board = |v: &serde_json::Value| {
            Board::from_values(serde_json::from_value(v.clone()).unwrap()).unwrap()
        };
        let before = board(&value["before"]);
        let reference = &value["reference"];
        let recipient = reference["recipient"].as_u64().unwrap() as usize;
        let target = reference["target"].as_u64().unwrap() as u32;
        let fixed = reference["protected"].as_u64().unwrap() as u16;
        let steps = reference["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| Step {
                before: board(&s["before"]),
                after: board(&s["after"]),
                choice: serde_json::from_value(s["choice"].clone()).unwrap(),
            })
            .collect();
        let mut controller = Controller::until_game_over();
        controller.main_delivery = Some(Plan {
            finish: false,
            options: Vec::new(),
            recipient,
            target: target.trailing_zeros() as u8,
            fixed,
            steps,
        });
        let action = controller.decide(before, false, true);
        assert_eq!(action, Action::Move(Direction::Right));
        assert_eq!(controller.plans().len(), 1, "tight preview remains cheap");
        let slid = before.slide(Direction::Right).unwrap().0;
        let mut accepted = 0;
        for cell in 0..16 {
            if slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let mut observed = slid;
                observed.0[cell] = exponent;
                assert_eq!(observed.empty_count(), 2);
                let mut fork = controller.clone();
                let result = fork.decide(observed, true, true);
                assert!(
                    matches!(result, Action::Move(_)),
                    "cell={cell} exponent={exponent}: {result:?}"
                );
                assert_eq!(fork.completed.unwrap().after, observed);
                let route = fork.main_delivery.as_ref().unwrap();
                assert_eq!(
                    (route.recipient, route.target, route.fixed),
                    (recipient, target.trailing_zeros() as u8, fixed)
                );
                assert_eq!(route.steps.front().unwrap().before, observed);
                let mut current = observed;
                for step in &route.steps {
                    assert_eq!(step.before, current);
                    let mut after = current.slide(step.choice.direction).unwrap().0;
                    assert_eq!(after.0[step.choice.cell], 0);
                    after.0[step.choice.cell] = step.choice.exponent;
                    assert_eq!(after, step.after);
                    assert!((0..16).all(|i| fixed & (1 << i) == 0 || after.0[i] == before.0[i]));
                    current = after;
                }
                assert_eq!(current.values()[recipient], target);
                accepted += 1;
            }
        }
        assert_eq!(accepted, 6);
        let mut invalid = slid;
        invalid.0[0] = 1;
        invalid.0[12] -= 1;
        assert_eq!(controller.decide(invalid, true, true), Action::Stop);
        assert_eq!(controller.status, Status::InvalidSpawn);
    }
}
