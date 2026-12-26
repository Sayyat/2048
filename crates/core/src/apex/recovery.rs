//! Bounded physical workspace routes. Failure is not a rules impossibility.
use super::*;
use std::collections::HashSet;

pub(super) fn cramped(b: Board) -> bool {
    b.0[12] >= 11 && mobility::protect(b) && b.0[..8].iter().filter(|&&e| e == 0).count() <= 1
}
fn preserves(root: Board, b: Board) -> bool {
    if !mobility::protect(b) || b.0[12] < root.0[12] {
        return false;
    }
    for i in 12..15 {
        match b.0[i].cmp(&root.0[i]) {
            std::cmp::Ordering::Greater => return true,
            std::cmp::Ordering::Less => return false,
            std::cmp::Ordering::Equal => {}
        }
    }
    true
}
fn route(
    root: Board,
    b: Board,
    depth: u8,
    budget: &mut usize,
    seen: &mut HashSet<(Board, u8)>,
) -> Option<Vec<Choice>> {
    if !preserves(root, b) || b.is_over() {
        return None;
    }
    if b.0[..8].iter().filter(|&&e| e == 0).count() >= 2 && mobility::has_followup(b) {
        return Some(Vec::new());
    }
    if depth == 0 || *budget == 0 || !seen.insert((b, depth)) {
        return None;
    }
    *budget -= 1;
    let mut children = Vec::new();
    for direction in [Direction::Down, Direction::Left, Direction::Right] {
        let Some((slid, _)) = b.slide(direction) else {
            continue;
        };
        for cell in 0..16 {
            if slid.0[cell] == 0 {
                for exponent in [1, 2] {
                    let mut after = slid;
                    after.0[cell] = exponent;
                    if preserves(root, after) && !after.is_over() {
                        children.push((
                            after,
                            Choice {
                                direction,
                                cell,
                                exponent,
                            },
                        ));
                    }
                }
            }
        }
    }
    children.sort_by_key(|(b, c)| {
        (
            std::cmp::Reverse(b.0[..8].iter().filter(|&&e| e == 0).count()),
            c.exponent,
            b.0,
        )
    });
    for (after, choice) in children {
        if let Some(mut tail) = route(root, after, depth - 1, budget, seen) {
            tail.insert(0, choice);
            return Some(tail);
        }
    }
    None
}
pub(super) fn continuation(root: Board, b: Board) -> Option<Policy> {
    let mut budget = 20_000;
    let path = route(root, b, 32, &mut budget, &mut HashSet::new())?;
    let choice = path
        .first()
        .copied()
        .or_else(|| search_policy(b, 32, 3).map(|p| p.choice))?;
    Some(Policy {
        choice,
        continuation: path.get(1).copied(),
        value: evaluate(b),
    })
}
pub(super) fn accepts(root: Board, choice: Choice) -> bool {
    let Some((mut after, _)) = root.slide(choice.direction) else {
        return false;
    };
    if after.0[choice.cell] != 0 {
        return false;
    }
    after.0[choice.cell] = choice.exponent;
    continuation(root, after).is_some()
}
pub(super) fn choose(b: Board, direction: Option<Direction>) -> Option<Policy> {
    let directions = direction.map_or_else(
        || vec![Direction::Down, Direction::Left, Direction::Right],
        |d| vec![d],
    );
    for direction in directions {
        let Some((slid, _)) = b.slide(direction) else {
            continue;
        };
        for exponent in [1, 2] {
            for cell in 0..16 {
                if slid.0[cell] == 0 {
                    let choice = Choice {
                        direction,
                        cell,
                        exponent,
                    };
                    if accepts(b, choice) {
                        return Some(Policy {
                            choice,
                            continuation: None,
                            value: evaluate(b),
                        });
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn board(seed: usize) -> Board {
        Board::from_values(match seed {
            1 => [
                0, 2, 8, 4, 2, 16, 8, 4, 4, 64, 4, 64, 16384, 4096, 2048, 256,
            ],
            2 => [
                2, 8, 4, 4, 64, 128, 64, 4, 128, 256, 512, 128, 16384, 1024, 128, 2,
            ],
            _ => [
                16, 4, 4, 2, 2, 32, 4, 2, 16, 2, 32, 64, 16384, 8192, 1024, 128,
            ],
        })
        .unwrap()
    }
    #[test]
    fn consuming_the_last_mobile_pair_does_not_create_a_spawn_rescue() {
        let before = Board::from_values([
            4, 8, 2, 4, 4, 2, 8, 2, 16, 32, 64, 128, 65536, 32768, 16384, 8192,
        ])
        .unwrap();
        let slid = before.slide(Direction::Down).unwrap().0;
        for exponent in [1, 2] {
            let choice = Choice {
                direction: Direction::Down,
                cell: 0,
                exponent,
            };
            assert!(after(before, choice).is_over());
            assert!(!accepts(before, choice));
        }
        assert_eq!(slid.empty_count(), 1);
        assert!(choose(before, None).is_none());
        // The state is already too late for a corner-preserving correction;
        // the full unfiltered rules oracle remains authoritative.
        assert!(analyze_escape(before).surviving_outcomes > 0); // UP still possible.
    }
    fn after(b: Board, c: Choice) -> Board {
        let mut b = b.slide(c.direction).unwrap().0;
        assert_eq!(b.0[c.cell], 0);
        b.0[c.cell] = c.exponent;
        b
    }
    #[test]
    fn three_historical_traps_are_rejected_and_useful_two_is_kept() {
        for (seed, choice) in [
            (
                1,
                Choice {
                    direction: Direction::Left,
                    cell: 3,
                    exponent: 1,
                },
            ),
            (
                2,
                Choice {
                    direction: Direction::Right,
                    cell: 0,
                    exponent: 1,
                },
            ),
            (
                3,
                Choice {
                    direction: Direction::Down,
                    cell: 2,
                    exponent: 1,
                },
            ),
        ] {
            assert!(!accepts(board(seed), choice));
            let mut bot = Controller::until_game_over();
            assert!(matches!(
                bot.decide(board(seed), false, true),
                Action::Move(_)
            ));
            assert!(accepts(board(seed), bot.wanted().unwrap()));
        }
        assert!(accepts(
            board(3),
            Choice {
                direction: Direction::Down,
                cell: 3,
                exponent: 1
            }
        ));
    }
    #[test]
    fn terminal_random_spawn_retries_the_proven_original_direction() {
        for (seed, expected) in [(2, Direction::Down), (3, Direction::Left)] {
            let b = board(seed);
            let mut bot = Controller::until_game_over();
            // Test a committed recovery route, independently of fresh
            // auxiliary-snake selection (which may now find another proof).
            let plan = choose(b, Some(expected)).unwrap();
            assert_eq!(plan.choice.direction, expected);
            let p = Pending {
                peak_origin: None,
                before: b,
                slid: b.slide(expected).unwrap().0,
                wanted: after(b, plan.choice),
                choice: plan.choice,
                rerolls: 0,
                restoring: false,
                continuation: None,
                repair: None,
                rescue: true,
                row_goal: None,
                window_goal: None,
                retry_prefix: None,
            };
            bot.pending = Some(p);
            bot.branches = prepare_branches(p, 128, 3);
            let wanted = bot.wanted().unwrap();
            let terminal = after(
                b,
                Choice {
                    exponent: if wanted.exponent == 1 { 2 } else { 1 },
                    ..wanted
                },
            );
            assert!(terminal.is_over());
            assert_eq!(bot.decide(terminal, true, true), Action::Undo);
            assert_eq!(bot.decide(b, false, true), Action::Move(expected));
            let good = after(b, wanted);
            assert!(matches!(bot.decide(good, true, true), Action::Move(_)));
            assert_eq!(bot.completed.unwrap().after, good);
        }
    }
    #[test]
    fn same_direction_bad_two_is_undone_but_a_useful_two_is_accepted() {
        let b = board(3);
        let plan = choose(b, Some(Direction::Down)).unwrap();
        let slid = b.slide(Direction::Down).unwrap().0;
        let p = Pending {
            peak_origin: None,
            before: b,
            slid,
            wanted: after(b, plan.choice),
            choice: plan.choice,
            rerolls: 0,
            restoring: false,
            continuation: None,
            repair: None,
            rescue: true,
            row_goal: None,
            window_goal: None,
            retry_prefix: None,
        };
        let branches = prepare_branches(p, 128, 3);
        assert!(!branches.iter().any(|s| s.board
            == after(
                b,
                Choice {
                    direction: Direction::Down,
                    cell: 2,
                    exponent: 1
                }
            )));
        assert!(branches.iter().any(|s| s.board
            == after(
                b,
                Choice {
                    direction: Direction::Down,
                    cell: 3,
                    exponent: 1
                }
            )));
    }
}
