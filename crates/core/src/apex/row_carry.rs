//! Certified LEFT/RIGHT preparation in one row, followed by a DOWN carry.
//! The short beam may miss a route; failure is never a NoEscape certificate.
use super::*;
use rustc_hash::FxHashMap;
use std::sync::{Mutex, OnceLock};

const PREPARATION: usize = 7;
const WIDTH: usize = 512;
#[derive(Clone, Copy)]
struct RowPlan {
    policy: Policy,
    parent: usize,
    start: usize,
    target: u8,
}
static CACHE: OnceLock<Mutex<FxHashMap<Board, Option<RowPlan>>>> = OnceLock::new();

pub(super) fn policy(b: Board) -> Option<Policy> {
    profile_scope!("row.policy");
    plan(b).map(|row| row.policy)
}
fn plan(b: Board) -> Option<RowPlan> {
    let cache = CACHE.get_or_init(|| Mutex::new(FxHashMap::default()));
    if let Some(answer) = cache.lock().unwrap().get(&b).copied() {
        return answer;
    }
    let answer = find(b);
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 512 {
        cache.clear();
    }
    cache.insert(b, answer);
    answer
}

fn find(b: Board) -> Option<RowPlan> {
    // A certified local route must serve the active inner construction;
    // otherwise it can spend that construction's stock on a different parent.
    let active_area = Assembly::new(b)
        .filter(|goal| goal.valid(b))
        .map(|goal| *goal.areas(b).last().unwrap());
    let focus = work_focus(b);
    let reserved = focus.and_then(|f| f.reserved_above);
    for parent in SNAKE {
        let target = b.0[parent];
        if parent < 4 || parent == 11 || !(1..31).contains(&target) {
            continue;
        }
        if parent != 15 && reserved.is_some_and(|limit| target > limit) {
            continue;
        }
        // A small intermediate carry must feed a ready double below it.
        if target < 3 && (parent + 4 >= 16 || b.0[parent + 4] != target + 1) {
            continue;
        }
        let start = (parent / 4 - 1) * 4;
        if active_area.is_some_and(|area| {
            let related_small = target < 3
                && area.work & (0xf << start) == (0xf << start)
                && area.work & (1 << parent) != 0
                && (parent + 4 == area.parent || area.work & (1 << (parent + 4)) != 0);
            area.parent != parent && !related_small
        }) {
            continue;
        }
        let row = &b.0[start..start + 4];
        if row.iter().any(|&e| e > target) && (parent + 4 >= 16 || b.0[parent + 4] != target + 1) {
            continue;
        }
        if row.iter().filter(|&&e| e != 0).count() < 3 && !row.contains(&target) {
            continue;
        }
        let mass: u64 = row
            .iter()
            .filter(|&&e| e != 0 && e <= target)
            .map(|&e| 1u64 << e)
            .sum();
        if mass + 4 * (PREPARATION as u64) < (1u64 << target) {
            continue;
        }
        if let Some((_, plan)) = route(b, parent, start, target) {
            return Some(RowPlan {
                policy: plan,
                parent,
                start,
                target,
            });
        }
    }
    None
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Goal {
    before: Board,
    parent: usize,
    start: usize,
    target: u8,
}
pub(super) fn goal(before: Board, chosen: Choice) -> Option<Goal> {
    let plan = plan(before).filter(|row| row.policy.choice == chosen)?;
    Some(Goal {
        before,
        parent: plan.parent,
        start: plan.start,
        target: plan.target,
    })
}
impl Goal {
    pub(super) fn strategy_goal(self) -> (usize, u8) {
        (self.parent, self.target + 1)
    }

    pub(super) fn expanded_plan(self, b: Board) -> Option<main_delivery::Plan> {
        main_delivery::expanded_endpoint(self.before, b, self.parent, self.target + 1)
    }
    pub(super) fn completed(self, b: Board) -> bool {
        b.0[self.parent] == self.target + 1
            && (0..16).all(|i| {
                i == self.parent
                    || (self.start..self.start + 4).contains(&i)
                    || b.0[i] == self.before.0[i]
            })
    }
    pub(super) fn continuation(self, b: Board) -> Option<Policy> {
        if b.0[self.parent] != self.target
            || !(0..16)
                .all(|i| (self.start..self.start + 4).contains(&i) || b.0[i] == self.before.0[i])
        {
            return None;
        }
        route(b, self.parent, self.start, self.target).map(|(_, plan)| plan)
    }
}

fn route(b: Board, parent: usize, start: usize, target: u8) -> Option<(usize, Policy)> {
    let reserved = reserve(b, start, target);
    let needs_chain = target < 3 || reserved.iter().any(|&n| n != 0);
    let fixed =
        |after: Board| (0..16).all(|i| (start..start + 4).contains(&i) || after.0[i] == b.0[i]);
    let mut layer = vec![CarryNode {
        board: b,
        first: None,
        second: None,
        waiting_cost: 0.0,
    }];
    for level in 0..=PREPARATION {
        let mut complete: Option<Policy> = None;
        let mut complete_cost = f64::INFINITY;
        for node in &layer {
            if node.board.0[parent - 4] != target {
                continue;
            }
            let Some((slid, _)) = node.board.slide(Direction::Down) else {
                continue;
            };
            if slid.0[parent] != target + 1
                || !(0..16)
                    .all(|i| i == parent || (start..start + 4).contains(&i) || slid.0[i] == b.0[i])
                || (parent != 12 && slid.0[12] != b.0[12])
                || slid.0.iter().any(|&e| e > slid.0[12])
            {
                continue;
            }
            for cell in start..start + 4 {
                if slid.0[cell] != 0 {
                    continue;
                }
                for exponent in [1, 2] {
                    let mut after = slid;
                    after.0[cell] = exponent;
                    if after.is_over()
                        || (needs_chain
                            && (!mobility::has_followup(after)
                                || !prepared_chain(after, parent, target)))
                    {
                        continue;
                    }
                    let choice = Choice {
                        direction: Direction::Down,
                        cell,
                        exponent,
                    };
                    let cost = node.waiting_cost + if exponent == 2 { 600.0 } else { 0.0 };
                    let value = evaluate(after) - cost;
                    if complete.is_none()
                        || if needs_chain {
                            cost < complete_cost
                                || (cost == complete_cost
                                    && complete.is_some_and(|old| value > old.value))
                        } else {
                            complete.is_some_and(|old| value > old.value)
                        }
                    {
                        complete_cost = cost;
                        complete = Some(Policy {
                            choice: node.first.unwrap_or(choice),
                            continuation: node.first.and(node.second.or(Some(choice))),
                            value,
                        });
                    }
                }
            }
        }
        if complete.is_some() {
            return complete.map(|plan| (level + 1, plan));
        }
        if level == PREPARATION {
            break;
        }
        let mut next = rustc_hash::FxHashMap::<Board, CarryNode>::default();
        for node in layer {
            for direction in [Direction::Left, Direction::Right] {
                let Some((slid, _)) = node.board.slide(direction) else {
                    continue;
                };
                if !fixed(slid) || reserve(slid, start, target) != reserved {
                    continue;
                }
                for cell in start..start + 4 {
                    if slid.0[cell] != 0 {
                        continue;
                    }
                    for exponent in [1, 2] {
                        let mut after = slid;
                        after.0[cell] = exponent;
                        if after.is_over() {
                            continue;
                        }
                        let choice = Choice {
                            direction,
                            cell,
                            exponent,
                        };
                        let candidate = CarryNode {
                            board: after,
                            first: Some(node.first.unwrap_or(choice)),
                            second: if node.first.is_none() {
                                None
                            } else {
                                node.second.or(Some(choice))
                            },
                            waiting_cost: node.waiting_cost
                                + if exponent == 2 { 600.0 } else { 0.0 },
                        };
                        next.entry(after)
                            .and_modify(|old| {
                                if candidate.waiting_cost < old.waiting_cost {
                                    *old = candidate;
                                }
                            })
                            .or_insert(candidate);
                    }
                }
            }
        }
        layer = next.into_values().collect();
        // Deterministic pruning: whole-board heuristic values must not reject
        // the temporary 2,2,4,8 -> 4,4,8,2 arrangement this macro needs.
        layer.sort_by(|a, c| {
            a.waiting_cost
                .total_cmp(&c.waiting_cost)
                .then_with(|| a.board.0.cmp(&c.board.0))
        });
        layer.truncate(WIDTH);
    }
    None
}

fn reserve(b: Board, start: usize, target: u8) -> [u8; 32] {
    let mut counts = [0; 32];
    for &e in &b.0[start..start + 4] {
        if e > target {
            counts[e as usize] += 1;
        }
    }
    counts
}
fn prepared_chain(b: Board, parent: usize, target: u8) -> bool {
    parent + 4 < 16
        && b.0[parent + 4] == target + 1
        && b.slide(Direction::Down).is_some_and(|(slid, _)| {
            slid.0[parent + 4] == target + 2
                && (parent + 4 != 11
                    || !deferred_corner(b)
                    || b.0[11] + 1 != b.0[14]
                    || slid.0[14] > b.0[14])
                && slid.0[12] >= b.0[12]
                && mobility::protect(slid)
                && mobility::live_spawn(slid)
        })
}

#[cfg(feature = "spawn-audit")]
pub(in crate::apex) fn audit_memos() -> Vec<crate::apex::audit::Restore> {
    vec![crate::apex::audit::snapshot(&CACHE)]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_row_certificates_survive_workspace_filtering() {
        for (values, cell) in [
            (
                [0, 0, 2, 0, 2, 16, 0, 0, 4, 8, 128, 64, 2048, 512, 16, 4],
                1,
            ),
            ([4, 0, 0, 0, 8, 16, 0, 2, 2, 16, 64, 2, 512, 2, 32, 4], 7),
        ] {
            let before = Board::from_values(values).unwrap();
            let row = plan(before).unwrap();
            assert_eq!(row.policy.choice.direction, Direction::Left);
            let goal = Goal {
                before,
                parent: row.parent,
                start: row.start,
                target: row.target,
            };
            let slid = before.slide(Direction::Left).unwrap().0;
            let mut wanted = slid;
            wanted.0[row.policy.choice.cell] = row.policy.choice.exponent;
            let pending = Pending {
                before,
                slid,
                wanted,
                choice: row.policy.choice,
                peak_origin: None,
                window_goal: None,
                row_goal: Some(goal),
                rerolls: 0,
                restoring: false,
                continuation: None,
                repair: None,
                rescue: false,
                retry_prefix: None,
            };
            for exponent in [1, 2] {
                let mut actual = slid;
                actual.0[cell] = exponent;
                let route = goal
                    .expanded_plan(actual)
                    .expect("complete row endpoint remains reachable");
                let mut end = actual;
                for step in route.steps {
                    assert_eq!(end, step.before);
                    end = end.slide(step.choice.direction).unwrap().0;
                    assert_eq!(end.0[step.choice.cell], 0);
                    end.0[step.choice.cell] = step.choice.exponent;
                    assert_eq!(end, step.after);
                    assert!(
                        (0..16).all(|i| route.fixed & (1 << i) == 0 || end.0[i] == before.0[i])
                    );
                }
                assert_eq!(end.0[goal.parent], goal.target + 1);
                let mut controller = Controller::until_game_over();
                controller.depth = 6;
                controller.pending = Some(pending);
                controller.branches = prepare_branches(pending, 128, 6);
                assert!(
                    controller
                        .plans()
                        .iter()
                        .any(|p| p.cell == cell && p.tile == 1u32 << exponent)
                );
                assert!(matches!(
                    controller.decide(actual, true, true),
                    Action::Move(_)
                ));
                assert_eq!(controller.completed.unwrap().after, actual);
            }
        }
    }
    #[test]
    fn a_completed_row_parent_accepts_new_working_material_without_undo() {
        let before =
            Board::from_values([8, 0, 0, 0, 4, 8, 2, 0, 8, 32, 2, 4, 256, 128, 4, 2]).unwrap();
        let goal = Goal {
            before,
            parent: 10,
            start: 4,
            target: 1,
        };
        let choice = Choice {
            direction: Direction::Down,
            cell: 1,
            exponent: 1,
        };
        let slid = before.slide(choice.direction).unwrap().0;
        let mut wanted = slid;
        wanted.0[1] = 1;
        let pending = Pending {
            before,
            slid,
            wanted,
            choice,
            peak_origin: None,
            window_goal: None,
            row_goal: Some(goal),
            rerolls: 0,
            restoring: false,
            continuation: None,
            repair: None,
            rescue: false,
            retry_prefix: None,
        };
        let mut controller = Controller::until_game_over();
        controller.pending = Some(pending);
        controller.depth = 6;
        controller.branches = prepare_branches(pending, 128, 6);
        for cell in [6, 7] {
            for exponent in [1, 2] {
                let mut board = slid;
                board.0[cell] = exponent;
                assert!(goal.completed(board));
                let mut observed = controller.clone();
                assert!(matches!(
                    observed.decide(board, true, true),
                    Action::Move(_)
                ));
                let turn = observed.completed.unwrap();
                assert_eq!(turn.after, board);
                assert_eq!(turn.rerolls, 0);
            }
        }
    }
    #[test]
    fn a_spawn_outside_the_preparation_row_can_keep_the_full_parent_endpoint() {
        let before =
            Board::from_values([4, 0, 0, 2, 16, 2, 4, 0, 8, 4, 8, 0, 256, 128, 2, 0]).unwrap();
        let goal = Goal {
            before,
            parent: 4,
            start: 0,
            target: 4,
        };
        let choice = Choice {
            direction: Direction::Left,
            cell: 2,
            exponent: 1,
        };
        let slid = before.slide(choice.direction).unwrap().0;
        let mut wanted = slid;
        wanted.0[2] = 1;
        let pending = Pending {
            before,
            slid,
            wanted,
            choice,
            peak_origin: None,
            window_goal: None,
            row_goal: Some(goal),
            rerolls: 0,
            restoring: false,
            continuation: None,
            repair: None,
            rescue: false,
            retry_prefix: None,
        };
        let mut board = slid;
        board.0[7] = 2;
        assert!(goal.continuation(board).is_none());
        let full = goal
            .expanded_plan(board)
            .expect("full parent delivery in the larger workspace");
        let mut end = board;
        for step in full.steps {
            assert_eq!(step.before, end);
            end = end.slide(step.choice.direction).unwrap().0;
            assert_eq!(end.0[step.choice.cell], 0);
            end.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(end, step.after);
            assert_eq!(end.0[12..14], before.0[12..14]);
        }
        assert_eq!(end.values()[4], 32);
        let mut controller = Controller::until_game_over();
        controller.pending = Some(pending);
        controller.depth = 6;
        controller.branches = prepare_branches(pending, 128, 6);
        assert!(
            controller
                .plans()
                .iter()
                .any(|p| p.cell == 7 && p.tile == 4)
        );
        assert!(matches!(
            controller.decide(board, true, true),
            Action::Move(_)
        ));
        assert_eq!(controller.completed.unwrap().after, board);
    }
    fn board(row: [u32; 4], parent: u32) -> Board {
        Board::from_values([
            row[0], row[1], row[2], row[3], parent, 131072, 262144, 524288, 65536, 32768, 16384,
            8192, 8388608, 4194304, 2097152, 1048576,
        ])
        .unwrap()
    }
    #[test]
    fn the_users_five_move_sequence_is_legal_and_plannable_at_every_step() {
        let mut b = board([2, 4, 8, 0], 16);
        for (direction, cell, row, parent) in [
            (Direction::Right, 0, [2, 2, 4, 8], 16),
            (Direction::Left, 3, [4, 4, 8, 2], 16),
            (Direction::Left, 3, [8, 8, 2, 2], 16),
            (Direction::Left, 2, [16, 4, 2, 0], 16),
            (Direction::Down, 0, [2, 4, 2, 0], 32),
        ] {
            assert!(policy(b).is_some(), "row {:?}", b.values());
            b = b.slide(direction).unwrap().0;
            assert_eq!(b.0[cell], 0);
            b.0[cell] = 1;
            assert_eq!(b.values()[..4], row);
            assert_eq!(b.values()[4], parent);
            assert_eq!(b.values()[5..], board([0; 4], 16).values()[5..]);
        }
    }
    #[test]
    fn controller_executes_the_long_row_carry_and_keeps_the_other_rows() {
        for (row, parent) in [([2, 4, 8, 0], 16), ([4, 8, 16, 0], 32)] {
            let mut b = board(row, parent);
            let original = b;
            let mut c = Controller::with_search(16, 3);
            c.stop_at = None;
            for turn in 0..8 {
                if b.values()[4] == parent * 2 {
                    break;
                }
                assert!(matches!(c.decide(b, turn != 0, true), Action::Move(_)));
                let pending = c.pending.unwrap();
                assert_ne!(pending.choice.direction, Direction::Up);
                if turn == 0 {
                    assert_eq!(pending.choice.direction, Direction::Right);
                    assert_eq!(pending.choice.exponent, if parent == 16 { 1 } else { 2 });
                }
                b = pending.wanted;
                assert_eq!(b.0[5..], original.0[5..]);
            }
            assert_eq!(b.values()[4], parent * 2, "{:?}", b.values());
        }
    }
    #[test]
    fn ready_halves_can_feed_other_large_parents_too() {
        for exponent in 3..=15 {
            let parent = 1 << exponent;
            let mut b = board([parent / 2, parent / 2, 2, 0], parent);
            for _ in 0..3 {
                if b.values()[4] == parent * 2 {
                    break;
                }
                let p =
                    policy(b).unwrap_or_else(|| panic!("parent={parent}, board={:?}", b.values()));
                b = b.slide(p.choice.direction).unwrap().0;
                b.0[p.choice.cell] = p.choice.exponent;
            }
            assert_eq!(b.values()[4], parent * 2, "parent={parent}");
        }
    }
    #[test]
    fn real_random_spawns_finish_the_carry_with_single_move_undo() {
        for seed in 1..=5 {
            let mut game = crate::Game::new(seed);
            game.board = board([2, 4, 8, 0], 16);
            let original = game.board;
            let mut c = Controller::with_search(16, 3);
            c.stop_at = None;
            for _ in 0..100 {
                if game.board.values()[4] == 32 {
                    break;
                }
                match c.decide(game.board, game.can_undo(), true) {
                    Action::Move(direction) => {
                        assert_ne!(direction, Direction::Up);
                        assert!(game.play(direction));
                    }
                    Action::Undo => assert!(game.undo()),
                    Action::Stop => panic!("seed={seed}, status={:?}", c.status),
                }
                assert_eq!(game.board.0[5..], original.0[5..]);
            }
            assert_eq!(game.board.values()[4], 32, "seed={seed}");
        }
    }
    #[test]
    fn a_full_unmergeable_row_is_not_given_an_imaginary_route() {
        assert!(policy(board([2, 4, 8, 16], 32)).is_none());
    }
    #[test]
    fn a_certified_small_row_macro_uses_its_pair_while_the_larger_eight_waits() {
        for bottom in [[8192, 2048, 64, 4], [8192, 4096, 2048, 2]] {
            let mut b = Board::from_values([
                2, 4, 8, 0, 4, 128, 64, 16, 8, 256, 512, 128, bottom[0], bottom[1], bottom[2],
                bottom[3],
            ])
            .unwrap();
            let original = b;
            for (direction, cell, tile) in [
                (Direction::Right, 0, 1),
                (Direction::Left, 3, 1),
                (Direction::Down, 0, 1),
            ] {
                // Test the row macro itself. Fresh MAIN priority may now
                // select the earlier small bottom tile instead of this parent.
                assert_eq!(policy(b).unwrap().choice.direction, direction);
                b = b.slide(direction).unwrap().0;
                assert_eq!(b.0[cell], 0);
                b.0[cell] = tile;
            }
            assert_eq!(b.values()[4], 8);
            assert_eq!(b.values()[8], 8);
            assert_eq!(b.values()[2], 8);
            // The prepared pair can now physically carry down. Choosing it
            // over an earlier MAIN repair is a separate controller decision.
            b = b.slide(Direction::Down).unwrap().0;
            b.0[0] = 2;
            assert_eq!(b.values()[8], 16);
            assert_eq!(b.0[12..], original.0[12..]);
        }
    }
    #[test]
    fn future_stock_is_not_merged_while_preparing_a_smaller_pair() {
        let b = Board::from_values([
            2, 2, 8, 8, 4, 128, 64, 16, 8, 256, 512, 128, 8192, 2048, 64, 4,
        ])
        .unwrap();
        assert!(route(b, 4, 0, 2).is_none());
    }
    #[test]
    fn an_intermediate_pair_must_not_double_the_anchored_first_half_in_place() {
        let b = Board::from_values([2, 4, 8, 0, 64, 32, 16, 4, 128, 256, 4, 8, 8192, 4096, 16, 2])
            .unwrap();
        assert_eq!(held_work_half(b), Some(3));
        assert!(route(b, 7, 0, 2).is_none());
        let ready =
            Board::from_values([4, 4, 8, 2, 64, 32, 16, 8, 128, 256, 4, 8, 8192, 4096, 16, 2])
                .unwrap();
        assert_eq!(ready.slide(Direction::Down).unwrap().0.values()[11], 16);
        assert!(!prepared_chain(ready, 7, 2));
    }
    #[test]
    fn an_invalid_outer_goal_does_not_block_a_proven_small_row_carry() {
        let b = Board::from_values([
            2, 4, 8, 0, 16, 64, 128, 256, 8, 128, 256, 16, 4096, 1024, 32, 8,
        ])
        .unwrap();
        let outer = Assembly::new(b).unwrap();
        assert!(!outer.valid(b)); // The upper 128/256 stock exceeds its 32 target.
        assert!(route(b, 4, 0, 4).is_some()); // The user's 16 carry itself is legal.
        assert!(
            policy(b).is_some(),
            "an unusable outer goal must not veto this carry"
        );
    }
    #[test]
    fn the_same_preparation_can_feed_another_column_or_row() {
        let mut reflected = board([0, 8, 4, 2], 16);
        reflected.0[4..8].reverse();
        let mut lower = board([0; 4], 16);
        lower.0[4..8].copy_from_slice(&[1, 2, 3, 0]);
        lower.0[8..12].copy_from_slice(&[4, 17, 18, 19]);
        for (mut b, parent) in [(reflected, 7), (lower, 8)] {
            let before = b;
            for _ in 0..8 {
                if b.values()[parent] == 32 {
                    break;
                }
                let p = policy(b).unwrap();
                b = b.slide(p.choice.direction).unwrap().0;
                b.0[p.choice.cell] = p.choice.exponent;
            }
            assert_eq!(b.values()[parent], 32);
            let start = (parent / 4 - 1) * 4;
            assert!(
                (0..16).all(|i| i == parent
                    || (start..start + 4).contains(&i)
                    || before.0[i] == b.0[i])
            );
        }
    }
    #[test]
    fn an_unhelpful_four_is_undone_even_when_up_could_move_the_board() {
        let mut b = board([0; 4], 16);
        b.0[4..8].copy_from_slice(&[1, 2, 3, 0]);
        b.0[8..12].copy_from_slice(&[4, 17, 18, 19]);
        let mut c = Controller::with_search(16, 3);
        c.stop_at = None;
        assert_eq!(c.decide(b, false, true), Action::Move(Direction::Right));
        let p = c.pending.unwrap();
        assert_eq!(p.choice.cell, 4);
        assert_eq!(p.choice.exponent, 1);
        let mut bad = p.slid;
        bad.0[4] = 2;
        assert!(!bad.is_over());
        assert!(bad.slide(Direction::Up).is_some());
        assert!(
            !c.plans()
                .iter()
                .any(|plan| plan.cell == 4 && plan.tile == 4)
        );
        assert_eq!(c.decide(bad, true, true), Action::Undo);
        assert_eq!(c.decide(b, false, true), Action::Move(Direction::Right));
    }
    #[test]
    fn prep_does_not_sacrifice_an_external_pair_for_a_local_plan() {
        let mut b = board([2, 4, 8, 0], 16);
        b.0[6] = b.0[5];
        assert!(route(b, 4, 0, 4).is_none());
    }
}
