//! Reject proved short dead ends only when another observed spawn is viable.
//! Exhausted budgets are unknown, not evidence against a spawn.
use super::*;
use rustc_hash::FxHashMap;

fn live(
    origin: Board,
    board: Board,
    fixed: u16,
    depth: u8,
    budget: &mut usize,
    memo: &mut FxHashMap<(Board, u8), bool>,
) -> bool {
    // A real advance ends this fixed-prefix stage. Temporary displacement
    // belongs to a separately certified route, not this ordinary-move check.
    if let Some(&cell) = SNAKE.iter().find(|&&i| board.0[i] != origin.0[i])
        && fixed & (1 << cell) != 0
    {
        return true;
    }
    if board.is_over() {
        return false;
    }
    if depth == 0 || *budget == 0 || board.empty_count() >= 2 {
        return true;
    }
    if let Some(&result) = memo.get(&(board, depth)) {
        return result;
    }
    *budget -= 1;
    for direction in Direction::ALL {
        if mobility::locked_edge(origin, fixed, direction) {
            continue;
        }
        let Some((slid, _)) = board.slide(direction) else {
            continue;
        };
        if let Some(&cell) = SNAKE.iter().find(|&&i| slid.0[i] != origin.0[i])
            && fixed & (1 << cell) != 0
        {
            if slid.0[cell] > origin.0[cell] {
                return true;
            }
            continue;
        }
        for cell in 0..16 {
            if slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let mut after = slid;
                after.0[cell] = exponent;
                if live(origin, after, fixed, depth - 1, budget, memo) {
                    memo.insert((board, depth), true);
                    return true;
                }
            }
        }
    }
    memo.insert((board, depth), false);
    false
}

pub(super) fn filter(p: Pending, branches: &mut Vec<Branch>) {
    if p.window_goal.is_some() || !mobility::protect(p.before) {
        return;
    }
    let fixed = mobility::prefix_mask(p.before);
    // This cheaply exhausts only a nearly sealed, small working region.
    if fixed.count_ones() < 10 || p.slid.empty_count() > 2 || branches.len() < 2 {
        return;
    }
    let mut memo = FxHashMap::default();
    let keep: Vec<_> = branches
        .iter()
        .map(|branch| {
            branch.delivery.is_some()
                || branch.window_goal.is_some()
                || live(p.before, branch.board, fixed, 4, &mut 4096, &mut memo)
        })
        .collect();
    // A missed route must not manufacture NoEscape or an endless reroll.
    if keep.iter().any(|&v| v) {
        let mut index = 0;
        branches.retain(|_| {
            let result = keep[index];
            index += 1;
            result
        });
    }
}

/// A short peak repair can be locally settled yet seal a nine-cell work area.
/// Replace only a proved dead ordinary choice, keeping the protected prefix and
/// the existing peak contract. Exhaustion remains unknown, as in `filter`.
pub(super) fn alternative(
    before: Board,
    origin: Board,
    proposed: Policy,
) -> Option<main_delivery::Plan> {
    let fixed = mobility::prefix_mask(before);
    if !mobility::protect(before) || fixed.count_ones() < 7 || before.empty_count() > 2 {
        return None;
    }
    let wanted = prevention::wanted(before, proposed.choice)?;
    if finish::ideal(wanted)
        || live(
            before,
            wanted,
            fixed,
            8,
            &mut 4096,
            &mut FxHashMap::default(),
        )
    {
        return None;
    }
    // Keep the chosen swipe when a different spawn has a complete next-pair
    // certificate. A negative bounded result alone never creates NoEscape.
    for direction in std::iter::once(proposed.choice.direction).chain(
        [Direction::Down, Direction::Left, Direction::Right]
            .into_iter()
            .filter(|&d| d != proposed.choice.direction),
    ) {
        let Some((slid, _)) = before.slide(direction) else {
            continue;
        };
        if (0..16).any(|i| fixed & (1 << i) != 0 && slid.0[i] != before.0[i]) {
            continue;
        }
        let mut best: Option<(f64, main_delivery::Plan)> = None;
        for cell in 0..16 {
            if slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let mut after = slid;
                after.0[cell] = exponent;
                if !live(
                    before,
                    after,
                    fixed,
                    8,
                    &mut 4096,
                    &mut FxHashMap::default(),
                ) {
                    continue;
                }
                let Some(proof) = two_row::prepare_next_pair(after) else {
                    continue;
                };
                let Some(endpoint) = proof.steps.last().map(|s| s.after) else {
                    continue;
                };
                if endpoint.0[proof.recipient] <= after.0[proof.recipient]
                    || !prevention::settled(origin, endpoint)
                    || proof.steps.iter().any(|s| {
                        (0..16).any(|i| {
                            fixed & (1 << i) != 0
                                && (s.before.0[i] != before.0[i] || s.after.0[i] != before.0[i])
                        })
                    })
                {
                    continue;
                }
                let value = evaluate(after);
                if best.as_ref().is_none_or(|(v, _)| value > *v) {
                    let first = main_delivery::Step {
                        before,
                        after,
                        choice: Choice {
                            direction,
                            cell,
                            exponent,
                        },
                    };
                    let steps = std::iter::once(first)
                        .chain(proof.steps.iter().map(|s| main_delivery::Step {
                            before: s.before,
                            after: s.after,
                            choice: s.choice,
                        }))
                        .collect();
                    best = Some((
                        value,
                        main_delivery::Plan {
                            finish: false,
                            options: Vec::new(),
                            recipient: proof.recipient,
                            target: endpoint.0[proof.recipient],
                            fixed,
                            steps,
                        },
                    ));
                }
            }
        }
        if let Some((_, plan)) = best {
            return Some(plan);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_nine_cell_peak_repair_is_replaced_by_a_complete_safe_preparation() {
        let before = Board([0, 3, 1, 2, 1, 6, 5, 4, 1, 8, 9, 10, 17, 15, 14, 13]);
        let mut c = Controller::until_game_over();
        assert_eq!(c.decide(before, false, true), Action::Move(Direction::Down));
        let mut observed = before.slide(Direction::Down).unwrap().0;
        observed.0[0] = 2;
        let action = c.decide(observed, true, true);
        assert!(matches!(action, Action::Move(_)));
        let plan = c
            .main_delivery
            .clone()
            .expect("a complete preparation must be pinned");
        let first = plan.steps.front().unwrap();
        assert_ne!(
            (first.choice.direction, first.choice.cell),
            (Direction::Down, 4)
        );
        let mut current = observed;
        for step in &plan.steps {
            assert_eq!(step.before, current);
            let mut after = current.slide(step.choice.direction).unwrap().0;
            assert!((0..16).all(|i| plan.fixed & (1 << i) == 0 || after.0[i] == observed.0[i]));
            assert_eq!(after.0[step.choice.cell], 0);
            after.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(after, step.after);
            current = after;
        }
        assert_eq!(current.0[plan.recipient], plan.target);
        assert!(prevention::settled(before, current));
        let mut bad = observed.slide(Direction::Down).unwrap().0;
        bad.0[4] = 2;
        assert!(live(
            observed,
            bad,
            mobility::prefix_mask(observed),
            4,
            &mut 4096,
            &mut FxHashMap::default()
        ));
        assert!(!live(
            observed,
            bad,
            mobility::prefix_mask(observed),
            8,
            &mut 4096,
            &mut FxHashMap::default()
        ));
        for step in &plan.steps {
            assert_eq!(c.pending.unwrap().choice, step.choice);
            let action = c.decide(step.after, true, true);
            assert!(matches!(action, Action::Move(_)));
            assert_eq!(c.completed.unwrap().after, step.after);
        }
        assert!(
            c.main_delivery
                .as_ref()
                .is_none_or(|p| p.recipient != plan.recipient || p.target != plan.target)
        );
    }

    #[test]
    fn recorded_late_game_rejects_the_two_that_seals_the_only_working_region() {
        let before = Board([2, 3, 0, 0, 7, 5, 4, 1, 8, 10, 12, 13, 17, 16, 15, 14]);
        let slid = before.slide(Direction::Right).unwrap().0;
        let fixed = mobility::prefix_mask(before);
        let mut bad = slid;
        bad.0[1] = 1;
        assert!(!live(
            before,
            bad,
            fixed,
            4,
            &mut 4096,
            &mut FxHashMap::default()
        ));
        let mut good_two = slid;
        good_two.0[0] = 1;
        assert!(live(
            before,
            good_two,
            fixed,
            4,
            &mut 4096,
            &mut FxHashMap::default()
        ));
        let mut good_four = slid;
        good_four.0[1] = 2;
        assert!(live(
            before,
            good_four,
            fixed,
            4,
            &mut 4096,
            &mut FxHashMap::default()
        ));
        // Exhaustion is never a negative certificate.
        assert!(live(
            before,
            bad,
            fixed,
            4,
            &mut 0,
            &mut FxHashMap::default()
        ));
    }

    #[test]
    fn actual_spawn_branches_keep_both_useful_values_and_remove_the_dead_two() {
        let before = Board([2, 3, 0, 0, 7, 5, 4, 1, 8, 10, 12, 13, 17, 16, 15, 14]);
        let choice = Choice {
            direction: Direction::Right,
            cell: 1,
            exponent: 1,
        };
        let slid = before.slide(choice.direction).unwrap().0;
        let mut wanted = slid;
        wanted.0[choice.cell] = choice.exponent;
        let p = Pending {
            before,
            slid,
            wanted,
            choice,
            rerolls: 0,
            restoring: false,
            continuation: None,
            repair: None,
            rescue: false,
            retry_prefix: None,
            row_goal: None,
            window_goal: None,
            peak_origin: None,
        };
        let branches = prepare_branches(p, 128, 3);
        assert!(
            !branches
                .iter()
                .any(|b| b.spawn.cell == 1 && b.spawn.exponent == 1)
        );
        assert!(
            branches
                .iter()
                .any(|b| b.spawn.cell == 0 && b.spawn.exponent == 1)
        );
        assert!(
            branches
                .iter()
                .any(|b| b.spawn.cell == 1 && b.spawn.exponent == 2)
        );
    }
    #[test]
    fn peak_guard_cannot_accept_the_recorded_dead_two_in_the_actual_controller() {
        let before = Board([2, 3, 0, 0, 7, 5, 4, 1, 8, 10, 12, 13, 17, 16, 15, 14]);
        let mut c = Controller::until_game_over();
        assert_eq!(
            c.decide(before, false, true),
            Action::Move(Direction::Right)
        );
        let mut bad = before.slide(Direction::Right).unwrap().0;
        bad.0[1] = 1;
        assert_eq!(c.decide(bad, true, true), Action::Undo);
        assert_eq!(
            c.decide(before, false, true),
            Action::Move(Direction::Right)
        );
        let mut good = before.slide(Direction::Right).unwrap().0;
        good.0[0] = 1;
        assert!(matches!(c.decide(good, true, true), Action::Move(_)));
        assert_eq!(c.completed.unwrap().after, good);
    }
    #[test]
    fn negative_results_agree_with_an_independent_exhaustive_four_turn_oracle() {
        fn oracle(origin: Board, b: Board, fixed: u16, depth: u8) -> bool {
            if b.is_over() {
                return false;
            }
            if depth == 0 {
                return true;
            }
            for d in Direction::ALL {
                let Some((slid, _)) = b.slide(d) else {
                    continue;
                };
                if let Some(&i) = SNAKE
                    .iter()
                    .find(|&&i| fixed & (1 << i) != 0 && slid.0[i] != origin.0[i])
                {
                    if slid.0[i] > origin.0[i] {
                        return true;
                    }
                    continue;
                }
                for cell in 0..16 {
                    if slid.0[cell] == 0 {
                        for e in [1, 2] {
                            let mut after = slid;
                            after.0[cell] = e;
                            if oracle(origin, after, fixed, depth - 1) {
                                return true;
                            }
                        }
                    }
                }
            }
            false
        }
        let mut negatives = 0;
        for code in 0..1024 {
            let mut b = Board([0, 0, 0, 0, 7, 5, 4, 0, 8, 10, 12, 13, 17, 16, 15, 14]);
            let mut n = code;
            for i in [0, 1, 2, 3, 7] {
                b.0[i] = (n % 4) as u8;
                n /= 4;
            }
            let fixed = 0xff70;
            if !live(b, b, fixed, 4, &mut 4096, &mut FxHashMap::default()) {
                negatives += 1;
                assert!(!oracle(b, b, fixed, 4), "{b:?}");
            }
        }
        assert!(negatives > 0);
    }
}
