//! A secondary snake is an end-to-end delivery objective, not an empty-slot
//! objective. The established main prefix and oversized reserved stock survive.
use super::*;
use rustc_hash::{FxHashMap, FxHashSet};

#[derive(Clone, Copy)]
struct State {
    board: Board,
    parent: Option<usize>,
    choice: Option<Choice>,
    rank: i64,
}
fn rank_for(target: u8, b: Board) -> i64 {
    let mut need = target;
    let mut score = 0;
    for i in INNER_SNAKE {
        let e = b.0[i];
        if e == 0 || e >= need {
            break;
        }
        score += (1i64 << e) * 100;
        need = e;
    }
    score += b.0[..12]
        .iter()
        .filter(|&&e| e > 0 && e <= target)
        .map(|&e| (1i64 << e) * 10)
        .sum::<i64>();
    score + b.0[..12].iter().filter(|&&e| e == 0).count() as i64 * 250
}
fn rank(goal: Goal, b: Board) -> i64 {
    rank_for(goal.target, b)
}
pub(super) fn solve(
    goal: Goal,
    b: Board,
    width: usize,
    max_steps: usize,
    budget: usize,
) -> Option<PairProof> {
    if !goal.valid(b) {
        return None;
    }
    let mut arena = vec![State {
        board: b,
        parent: None,
        choice: None,
        rank: rank(goal, b),
    }];
    let mut layer = vec![0];
    let mut seen = FxHashSet::from_iter([b]);
    let mut expanded = 0;
    for _ in 0..max_steps {
        let mut next = FxHashMap::default();
        for index in layer {
            let before = arena[index].board;
            for direction in [Direction::Down, Direction::Left, Direction::Right] {
                let Some((slid, _)) = before.slide(direction) else {
                    continue;
                };
                if !goal.secondary_valid(slid, slid.0[14] == goal.target + 1) {
                    continue;
                }
                for cell in 0..12 {
                    if slid.0[cell] != 0 {
                        continue;
                    }
                    for exponent in [1, 2] {
                        if expanded >= budget {
                            return None;
                        }
                        expanded += 1;
                        let mut after = slid;
                        after.0[cell] = exponent;
                        if !goal.secondary_valid(after, after.0[14] == goal.target + 1)
                            || seen.contains(&after)
                        {
                            continue;
                        }
                        let choice = Choice {
                            direction,
                            cell,
                            exponent,
                        };
                        if goal.completed(after) {
                            let mut steps = vec![PairStep {
                                before,
                                choice,
                                after,
                            }];
                            let mut cursor = index;
                            while let Some(parent) = arena[cursor].parent {
                                steps.push(PairStep {
                                    before: arena[parent].board,
                                    choice: arena[cursor].choice.unwrap(),
                                    after: arena[cursor].board,
                                });
                                cursor = parent;
                            }
                            steps.reverse();
                            return Some(PairProof {
                                recipient: 14,
                                tile: 1 << goal.target,
                                expanded,
                                steps,
                            });
                        }
                        if goal.valid(after) {
                            next.entry(after).or_insert(State {
                                board: after,
                                parent: Some(index),
                                choice: Some(choice),
                                rank: rank(goal, after),
                            });
                        }
                    }
                }
            }
        }
        let mut next: Vec<_> = next.into_values().collect();
        next.sort_by(|a, b| b.rank.cmp(&a.rank).then_with(|| a.board.0.cmp(&b.board.0)));
        let mut buckets = [0usize; 12];
        let mut chosen = Vec::new();
        let mut rest = Vec::new();
        for state in next {
            let pos = state.board.0[..12]
                .iter()
                .position(|&e| e == *state.board.0[..12].iter().max().unwrap())
                .unwrap();
            if buckets[pos] < width / 12 + 1 {
                buckets[pos] += 1;
                chosen.push(state);
            } else {
                rest.push(state);
            }
        }
        chosen.extend(rest);
        chosen.truncate(width);
        layer = Vec::new();
        for state in chosen {
            seen.insert(state.board);
            layer.push(arena.len());
            arena.push(state);
        }
        if layer.is_empty() {
            break;
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Prepare and physically merge the next pair in the working area.
    Pair(u8),
    /// Carry the prepared tile into the established bottom parent.
    Deliver,
}
impl Stage {
    fn next(goal: Goal, b: Board) -> Self {
        let largest = b.0[..12]
            .iter()
            .copied()
            .filter(|&e| e <= goal.target)
            .max()
            .unwrap_or(0);
        if largest >= goal.target {
            Self::Deliver
        } else {
            Self::Pair(largest.max(1))
        }
    }
    fn reached(self, goal: Goal, b: Board) -> bool {
        match self {
            Self::Pair(tile) => b.0[..12].contains(&(tile + 1)),
            Self::Deliver => goal.completed(b),
        }
    }
    fn permits(self, goal: Goal, b: Board) -> bool {
        goal.secondary_valid(b, b.0[14] == goal.target + 1)
            && match self {
                Self::Pair(tile) => {
                    (0..12).all(|i| goal.baseline.0[i] > goal.target || b.0[i] <= tile + 1)
                }
                Self::Deliver => true,
            }
    }
    fn rank(self, goal: Goal, b: Board) -> i64 {
        match self {
            Self::Pair(tile) => rank_for(tile + 1, b),
            Self::Deliver => rank_for(goal.target + 1, b),
        }
    }
}

fn path(arena: &[State], mut cursor: usize) -> Vec<PairStep> {
    let mut steps = Vec::new();
    while let Some(parent) = arena[cursor].parent {
        steps.push(PairStep {
            before: arena[parent].board,
            choice: arena[cursor].choice.unwrap(),
            after: arena[cursor].board,
        });
        cursor = parent;
    }
    steps.reverse();
    steps
}

/// Every accepted intermediate pair must have a proven route through all
/// remaining stages. A locally attractive pair is never an executable plan.
fn stages(goal: Goal, b: Board, budget: &mut usize) -> Option<Vec<PairStep>> {
    if goal.completed(b) {
        return Some(Vec::new());
    }
    let stage = Stage::next(goal, b);
    let width = 512;
    let mut arena = vec![State {
        board: b,
        parent: None,
        choice: None,
        rank: stage.rank(goal, b),
    }];
    let mut layer = vec![0];
    let mut seen = FxHashSet::from_iter([b]);
    let mut tried = FxHashSet::default();
    // Alternative placements of an intermediate pair can have different
    // delivery geometry. Keep trying them when a continuation is unproven.
    for _ in 0..1024 {
        let mut next = FxHashMap::default();
        for index in layer {
            let before = arena[index].board;
            for direction in [Direction::Down, Direction::Left, Direction::Right] {
                let Some((slid, _)) = before.slide(direction) else {
                    continue;
                };
                if !stage.permits(goal, slid) {
                    continue;
                }
                for cell in 0..12 {
                    if slid.0[cell] != 0 {
                        continue;
                    }
                    for exponent in [1, 2] {
                        if *budget == 0 {
                            return None;
                        }
                        *budget -= 1;
                        let mut after = slid;
                        after.0[cell] = exponent;
                        if !stage.permits(goal, after) || seen.contains(&after) {
                            continue;
                        }
                        next.entry(after).or_insert(State {
                            board: after,
                            parent: Some(index),
                            choice: Some(Choice {
                                direction,
                                cell,
                                exponent,
                            }),
                            rank: stage.rank(goal, after),
                        });
                    }
                }
            }
        }
        let mut next: Vec<_> = next.into_values().collect();
        next.sort_by(|a, b| b.rank.cmp(&a.rank).then_with(|| a.board.0.cmp(&b.board.0)));
        // Reconstruct only selected states, retaining diversity of the
        // largest working tile's position as well as the snake ranking.
        let mut buckets = [0; 12];
        let mut chosen = Vec::new();
        let mut rest = Vec::new();
        for state in next {
            let pos = (0..12)
                .filter(|&i| state.board.0[i] <= goal.target)
                .max_by_key(|&i| state.board.0[i])
                .unwrap_or(0);
            if buckets[pos] < width / 12 + 1 {
                buckets[pos] += 1;
                chosen.push(state);
            } else {
                rest.push(state);
            }
        }
        chosen.extend(rest);
        chosen.truncate(width);
        layer = Vec::new();
        for state in chosen {
            seen.insert(state.board);
            let index = arena.len();
            arena.push(state);
            if stage.reached(goal, state.board) {
                let signature = (0..12).fold(0u64, |signature, i| {
                    signature
                        | if state.board.0[i]
                            >= match stage {
                                Stage::Pair(e) => e,
                                Stage::Deliver => goal.target,
                            }
                        {
                            (state.board.0[i] as u64) << (i * 5)
                        } else {
                            0
                        }
                });
                if tried.insert(signature) {
                    let mut child_budget = (*budget).min(6_000_000);
                    let allowance = child_budget;
                    let tail = stages(goal, state.board, &mut child_budget);
                    *budget -= allowance - child_budget;
                    if let Some(tail) = tail {
                        let mut route = path(&arena, index);
                        route.extend(tail);
                        return Some(route);
                    }
                }
            } else {
                layer.push(index);
            }
        }
        if layer.is_empty() || *budget == 0 {
            break;
        }
    }
    None
}

pub(super) fn plan(goal: Goal, b: Board) -> Option<PairProof> {
    let mass: u64 = b.0[..12]
        .iter()
        .filter(|&&e| e > 0 && e <= goal.target)
        .map(|&e| 1u64 << e)
        .sum();
    // Preserve the established complete solver for stock-rich positions.
    if mass >= (1u64 << goal.target) / 2 {
        return solve(goal, b, 2048, 1024, 25_000_000);
    }
    let mut budget = 18_000_000;
    let steps = stages(goal, b, &mut budget)?;
    Some(PairProof {
        recipient: 14,
        tile: 1 << goal.target,
        expanded: 18_000_000 - budget,
        steps,
    })
}

/// A standalone certificate for a complete secondary-snake delivery.
pub fn prepare_secondary(b: Board) -> Option<PairProof> {
    let goal = Goal::secondary(b)?;
    plan(goal, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn early_blocker() -> Board {
        Board::from_values([
            2, 4, 0, 2, 8, 64, 2, 0, 128, 1024, 256, 0, 16384, 8192, 4096, 512,
        ])
        .unwrap()
    }
    #[test]
    fn a_missing_half_is_built_in_stages_then_delivered_to_the_main_snake() {
        let initial = early_blocker();
        assert_eq!(
            initial.0[..12]
                .iter()
                .filter(|&&e| e > 0)
                .map(|&e| 1u64 << e)
                .sum::<u64>(),
            1490
        );
        let goal = Goal::secondary(initial).unwrap();
        assert_eq!(Stage::next(goal, initial), Stage::Pair(10));
        let proof = prepare_secondary(initial).unwrap();
        let mut current = initial;
        let mut doubled = Vec::new();
        let mut stage = Stage::next(goal, current);
        for step in proof.steps {
            assert_eq!(step.before, current);
            assert_ne!(step.choice.direction, Direction::Up);
            current = current.slide(step.choice.direction).unwrap().0;
            assert_eq!(current.0[step.choice.cell], 0);
            current.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(current, step.after);
            assert_eq!(current.0[12..14], initial.0[12..14]);
            assert_eq!(current.0[15], initial.0[15]);
            if stage.reached(goal, current) {
                doubled.push(stage);
                if !goal.completed(current) {
                    stage = Stage::next(goal, current);
                }
            }
        }
        assert_eq!(
            doubled,
            vec![Stage::Pair(10), Stage::Pair(11), Stage::Deliver]
        );
        assert_eq!(current.values()[14], 8192);
        assert!(goal.completed(current));
    }
    #[test]
    fn an_incomplete_stage_is_not_a_certificate() {
        let b = early_blocker();
        let goal = Goal::secondary(b).unwrap();
        let mut budget = 1;
        assert!(stages(goal, b, &mut budget).is_none());
        assert!(!goal.completed(b));
    }
    #[test]
    fn an_explicit_secondary_plan_commits_before_half_the_mass_is_available() {
        let b = early_blocker();
        let mut bot = Controller::until_game_over();
        // The fresh controller may now find a stronger two-orientation main
        // delivery. Keep this test focused on the secondary plan's contract.
        bot.window_goal = Goal::secondary(b);
        assert!(matches!(bot.decide(b, false, true), Action::Move(_)));
        assert!(
            bot.pending
                .unwrap()
                .window_goal
                .is_some_and(|goal| goal.is_secondary())
        );
    }
    fn blocked() -> Board {
        Board::from_values([
            2, 4, 8, 0, 256, 128, 32, 8, 32, 512, 1024, 256, 65536, 8192, 4096, 512,
        ])
        .unwrap()
    }
    #[test]
    fn main_prefix_cannot_be_spent_on_a_secondary_snake() {
        let b = blocked();
        let goal = Goal::secondary(b).unwrap();
        for cell in [12, 13, 14, 15] {
            let mut changed = b;
            changed.0[cell] -= 1;
            assert!(!goal.valid(changed));
        }
        let mut just_space = b;
        just_space.0[0] = 0;
        just_space.0[1] = 0;
        assert!(!goal.completed(just_space));
    }
    #[test]
    fn larger_reserved_stock_is_preserved_while_a_smaller_parent_grows() {
        let b = Board::from_values([
            2, 4, 0, 0, 16, 32, 64, 2, 4, 16, 128, 1024, 65536, 16384, 512, 8,
        ])
        .unwrap();
        let goal = Goal::secondary(b).unwrap();
        assert!(goal.valid(b));
        let mut changed = b;
        changed.0[11] = 9;
        assert!(!goal.valid(changed));
    }
    #[test]
    fn a_ready_first_half_and_main_join_are_not_replaced_by_a_new_goal() {
        let half = Board::from_values([
            2, 4, 8, 0, 16, 32, 64, 8, 32, 512, 1024, 2048, 65536, 8192, 4096, 512,
        ])
        .unwrap();
        assert!(Goal::secondary(half).is_none());
        let mut join = blocked();
        join.0[13] = join.0[14];
        assert!(Goal::secondary(join).is_none());
    }
    #[test]
    fn the_historical_secondary_snake_reaches_the_main_parent() {
        let initial = blocked();
        let proof = prepare_secondary(initial).unwrap();
        let goal = Goal::secondary(initial).unwrap();
        let mut b = initial;
        for step in proof.steps {
            assert_eq!(step.before, b);
            assert_ne!(step.choice.direction, Direction::Up);
            b = b.slide(step.choice.direction).unwrap().0;
            assert_eq!(b.0[step.choice.cell], 0);
            b.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(b, step.after);
            assert_eq!(b.0[12..14], initial.0[12..14]);
            assert_eq!(b.0[15], initial.0[15]);
        }
        assert_eq!(b.values()[14], 8192);
        assert!(goal.completed(b));
    }
    #[test]
    fn a_main_join_has_priority_over_a_small_tail_pair() {
        let b = Board::from_values([2, 4, 8, 0, 16, 32, 64, 8, 16, 32, 64, 2, 8192, 8192, 128, 2])
            .unwrap();
        assert!(small_tail_merge_policy(b).is_some());
        let mut bot = Controller::until_game_over();
        assert_eq!(bot.decide(b, false, true), Action::Move(Direction::Left));
        assert_eq!(b.slide(Direction::Left).unwrap().0.values()[12], 16384);
    }
    #[test]
    fn empty_cells_do_not_replace_the_persistent_delivery_goal() {
        let initial = blocked();
        let goal = Goal::secondary(initial).unwrap();
        goal.policy(initial, true).unwrap();
        let proof = prepare_secondary(initial).unwrap();
        let b = proof
            .steps
            .iter()
            .map(|s| s.after)
            .find(|&b| {
                goal.valid(b)
                    && b.0[..8].iter().filter(|&&e| e == 0).count() >= 2
                    && horizontal_carry_policy(b).is_none()
                    && bottom_join_policy(b, 32, 3).is_none()
            })
            .unwrap();
        let mut bot = Controller::until_game_over();
        bot.window_goal = Some(goal);
        assert!(matches!(bot.decide(b, false, true), Action::Move(_)));
        assert_eq!(bot.pending.unwrap().window_goal, Some(goal));
        assert_eq!(bot.window_goal.unwrap().baseline, initial);
        assert!(!goal.completed(b));
    }
}
