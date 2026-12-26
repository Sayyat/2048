//! A local pair must not strand an already prepared next mate behind a
//! falling small tile. Certify its physical delivery, not just empty cells.
use super::*;
#[cfg(test)]
use std::collections::HashSet;

type Cache = rustc_hash::FxHashMap<(Board, u8, u16), bool>;
static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
const CACHE_LIMIT: usize = 262_144;

pub(super) fn preserves_next_pair(g: Goal, b: Board) -> bool {
    profile_scope!("entrance.check");
    let mates = (0..16).fold(0, |mask, i| {
        if i != g.recipient && g.prefix & (1 << i) == 0 && b.0[i] == b.0[g.recipient] {
            mask | (1 << i)
        } else {
            mask
        }
    });
    // This guard addresses a SMALL tile obstructing the next ready mate's
    // horizontal entrance lane. Other large-blocker repairs retain their
    // existing delivery certificates and search budgets.
    let small_barrier = (0..16).any(|i| {
        if mates & (1 << i) == 0 || i / 4 >= g.recipient / 4 {
            return false;
        }
        let row = i / 4 * 4;
        let from = (i % 4).min(g.recipient % 4);
        let to = (i % 4).max(g.recipient % 4);
        let lane = from..=to;
        // A different larger obstruction belongs to the existing long
        // delivery planner, rather than this short small-barrier tactic.
        lane.clone().all(|c| b.0[row + c] <= b.0[i])
            && lane.into_iter().any(|c| {
                let at = row + c;
                at != i && b.0[at] > 0 && b.0[at] < b.0[i]
            })
    });
    if !small_barrier || g.workspace_handoff(b) {
        return true;
    }
    // Fast exact 1-move check: if another mate can immediately merge into recipient
    // on a single D/L/R move with prefix preserved and a live spawn, skip 4096-node search.
    let waiter = 1u16 << g.recipient;
    for d in [Direction::Down, Direction::Left, Direction::Right] {
        if mobility::locked_edge(b, g.prefix, d) {
            continue;
        }
        let Some((slid, _, _, [w, s])) = b.slide_tracking_pair(d, waiter, mates) else {
            continue;
        };
        if w == waiter
            && w & s != 0
            && slid.0[g.recipient] == b.0[g.recipient] + 1
            && (0..16).all(|i| g.prefix & (1 << i) == 0 || slid.0[i] == b.0[i])
            && (0..16).any(|cell| {
                slid.0[cell] == 0
                    && g.prefix & (1 << cell) == 0
                    && (slid.empty_count() >= 2
                        || [1u8, 2u8].into_iter().any(|e| {
                            let mut after = slid;
                            after.0[cell] = e;
                            !after.is_over()
                        }))
            })
        {
            return true;
        }
    }
    // With every other cell of the recipient row fixed, a boundary waiter
    // cannot move. A smaller tile in front of EVERY ready mate on the row
    // immediately above cannot leave that row without first consuming the
    // waiter. That would preclude the exact tagged 2x join being certified.
    // Reject this sealed ordering directly instead of expanding 4096 states.
    if sealed_boundary(b, g.recipient, g.prefix, mates) {
        return false;
    }
    let key = (b, g.recipient as u8, g.prefix);
    let cache = CACHE.get_or_init(|| Mutex::new(Cache::default()));
    if let Some(&found) = cache.lock().unwrap().get(&key) {
        return found;
    }
    let found = search(b, g.recipient, g.prefix, mates);
    let mut cache = cache.lock().unwrap();
    if cache.len() >= CACHE_LIMIT {
        cache.clear();
    }
    cache.insert(key, found);
    found
}

fn sealed_boundary(b: Board, recipient: usize, fixed: u16, mates: u16) -> bool {
    let column = recipient % 4;
    mates != 0
        && recipient >= 4
        && (column == 0 || column == 3)
        && (recipient / 4 * 4..recipient / 4 * 4 + 4)
            .all(|i| i == recipient || fixed & (1 << i) != 0)
        && (0..16).filter(|&i| mates & (1 << i) != 0).all(|i| {
            i / 4 + 1 == recipient / 4
                && ((i % 4).min(column)..=(i % 4).max(column)).any(|c| {
                    let at = i / 4 * 4 + c;
                    at != i && b.0[at] > 0 && b.0[at] < b.0[i]
                })
        })
}

// Cooperative, bounded D/L/R witness. A miss rejects this endpoint as a
// preferred certificate; it never claims that the game has no legal move.
fn search(initial: Board, recipient: usize, fixed: u16, mates: u16) -> bool {
    profile_scope!("entrance.search");
    let mut dirs = [Direction::Down; 3];
    let mut n_dirs = 0usize;
    for d in [Direction::Down, Direction::Left, Direction::Right] {
        if !mobility::locked_edge(initial, fixed, d) {
            dirs[n_dirs] = d;
            n_dirs += 1;
        }
    }
    if n_dirs == 0 {
        return false;
    }
    let mut layer = vec![(initial, 1u16 << recipient, mates)];
    // Membership only: traversal order comes from the fully ordered rank
    // below, never from the hash table.
    let mut seen = rustc_hash::FxHashSet::with_capacity_and_hasher(512, Default::default());
    seen.insert((initial, 1u16 << recipient, mates));
    let mut budget = 4096usize;
    for _ in 0..6 {
        let mut next = Vec::with_capacity(layer.len() * 12);
        for (b, waiter, stock) in layer {
            for &d in &dirs[..n_dirs] {
                let Some((slid, _, _, [w, s])) = b.slide_tracking_pair(d, waiter, stock) else {
                    continue;
                };
                let mut m = fixed;
                let mut broke = false;
                while m != 0 {
                    let i = m.trailing_zeros() as usize;
                    m &= m - 1;
                    if slid.0[i] != initial.0[i] {
                        broke = true;
                        break;
                    }
                }
                if broke {
                    continue;
                }
                let spawn_always_live = slid.empty_count() >= 2;
                for cell in 0..16 {
                    if slid.0[cell] != 0 || fixed & (1 << cell) != 0 {
                        continue;
                    }
                    for exponent in [1, 2] {
                        if budget == 0 {
                            return false;
                        }
                        budget -= 1;
                        let mut after = slid;
                        after.0[cell] = exponent;
                        if !spawn_always_live && after.is_over() {
                            continue;
                        }
                        if w == 1 << recipient
                            && w & s != 0
                            && after.0[recipient] == initial.0[recipient] + 1
                        {
                            return true;
                        }
                        if w & s != 0 || !seen.insert((after, w, s)) {
                            continue;
                        }
                        next.push((after, w, s));
                    }
                }
            }
        }
        let mut ranked: Vec<_> = next
            .into_iter()
            .map(|(b, w, s)| {
                let waiter = w.trailing_zeros() as usize;
                let mut stock = s;
                let mut distance = 16;
                while stock != 0 {
                    let i = stock.trailing_zeros() as usize;
                    stock &= stock - 1;
                    distance =
                        distance.min((i / 4).abs_diff(waiter / 4) + (i % 4).abs_diff(waiter % 4));
                }
                (
                    distance as u8,
                    waiter != recipient,
                    std::cmp::Reverse(b.empty_count() as u8),
                    b.0,
                    w,
                    s,
                )
            })
            .collect();
        // Board and both source masks break every tie between distinct
        // states. Selecting the prefix therefore preserves the exact beam.
        retain_best_by(&mut ranked, 24, Ord::cmp);
        layer = ranked
            .into_iter()
            .map(|(_, _, _, cells, w, s)| (Board(cells), w, s))
            .collect();
        if layer.is_empty() {
            break;
        }
    }
    false
}

#[cfg(feature = "spawn-audit")]
pub(in crate::apex) fn audit_memos() -> Vec<crate::apex::audit::Restore> {
    vec![crate::apex::audit::snapshot(&CACHE)]
}

#[cfg(test)]
mod tests {
    use super::*;
    fn goal(b: Board) -> Goal {
        let mut g = Goal::base(b, 8);
        g.prefix = 0xfe00;
        g.tracked = 1 << 8;
        g
    }
    #[test]
    fn falling_small_tile_cannot_claim_a_ready_next_pair() {
        let bad = [
            0, 16, 0, 2, 4, 128, 64, 2, 128, 256, 2048, 4096, 65536, 32768, 16384, 8192,
        ];
        let clear = [
            2, 2, 4, 16, 0, 128, 64, 2, 128, 256, 2048, 4096, 65536, 32768, 16384, 8192,
        ];
        for factor in [1, 2, 4] {
            let b = Board::from_values(bad.map(|n| n * factor)).unwrap();
            assert!(!preserves_next_pair(goal(b), b));
            let b = Board::from_values(clear.map(|n| n * factor)).unwrap();
            assert!(preserves_next_pair(goal(b), b));
        }
    }
    #[test]
    fn a_matching_tile_behind_immutable_cells_is_not_a_delivery() {
        let b = Board::from_values([
            2, 2, 4, 16, 0, 128, 64, 2, 128, 256, 2048, 4096, 65536, 32768, 16384, 8192,
        ])
        .unwrap();
        assert!(!search(b, 8, 0xfff0, 1 << 5));
    }
    #[test]
    fn a_higher_ready_mate_can_bypass_the_sealed_row_order() {
        let b = Board::from_values([
            128, 2, 4, 8, 4, 128, 0, 0, 128, 256, 2048, 4096, 65536, 32768, 16384, 8192,
        ])
        .unwrap();
        let mates = (1 << 0) | (1 << 5);
        assert!(!sealed_boundary(b, 8, 0xfe00, mates));
        assert!(search(b, 8, 0xfe00, mates));
        assert!(preserves_next_pair(goal(b), b));
    }
    #[test]
    fn a_later_target_uses_its_own_column_and_protected_prefix() {
        let b = Board::from_values([
            2, 2, 4, 16, 0, 2, 128, 2, 64, 128, 2048, 4096, 65536, 32768, 16384, 8192,
        ])
        .unwrap();
        let mut g = Goal::base(b, 9);
        g.prefix = 0xfc00;
        assert!(preserves_next_pair(g, b));
    }

    #[test]
    fn the_same_small_barrier_guard_works_at_the_right_entrance() {
        for factor in [1, 2, 4] {
            let bad = Board::from_values(
                [
                    2, 0, 16, 0, 2, 64, 128, 4, 512, 1024, 2048, 128, 65536, 32768, 16384, 8192,
                ]
                .map(|v| v * factor),
            )
            .unwrap();
            let mut g = Goal::base(bad, 11);
            g.prefix = 0xf700;
            assert!(!preserves_next_pair(g, bad));
            let clear = Board::from_values(
                [
                    16, 4, 2, 2, 2, 64, 128, 0, 512, 1024, 2048, 128, 65536, 32768, 16384, 8192,
                ]
                .map(|v| v * factor),
            )
            .unwrap();
            assert!(preserves_next_pair(g, clear));
        }
    }

    #[test]
    fn recorded_game_builds_two_pairs_without_stranding_the_middle_reserve() {
        let initial = Board::from_values([
            2, 2, 8, 8, 0, 64, 128, 64, 64, 256, 2048, 4096, 65536, 32768, 16384, 8192,
        ])
        .unwrap();
        for seed in [7, 731, 1945] {
            let mut game = crate::Game::new(seed);
            game.board = initial;
            let mut bot = Controller::until_game_over();
            let mut done = false;
            for _ in 0..50_000 {
                let action = bot.decide(game.board, game.can_undo(), true);
                if bot.completed.is_some() && game.board.0[8] == 8 {
                    done = true;
                    break;
                }
                for i in 9..16 {
                    assert_eq!(game.board.0[i], initial.0[i]);
                }
                match action {
                    Action::Move(d) => {
                        assert_ne!(d, Direction::Up);
                        assert!(game.play(d));
                    }
                    Action::Undo => assert!(game.undo()),
                    Action::Stop => panic!("seed {seed}: {:?}", bot.status),
                }
            }
            assert!(
                done,
                "seed {seed}: the prepared 128 must reach the waiting 128"
            );
        }
    }
}

#[cfg(test)]
mod search_parity_tests {
    use super::*;
    fn original_search(initial: Board, recipient: usize, fixed: u16, mates: u16) -> bool {
        let mut layer = vec![(initial, 1u16 << recipient, mates)];
        let mut seen = HashSet::from([(initial, 1u16 << recipient, mates)]);
        let mut budget = 4096usize;
        for _ in 0..6 {
            let mut next = Vec::new();
            for (b, waiter, stock) in layer {
                for d in [Direction::Down, Direction::Left, Direction::Right] {
                    let Some((slid, _, w)) = b.slide_tracking(d, waiter) else {
                        continue;
                    };
                    if (0..16).any(|i| fixed & (1 << i) != 0 && slid.0[i] != initial.0[i]) {
                        continue;
                    }
                    let s = b.slide_tracking(d, stock).unwrap().2;
                    for cell in 0..16 {
                        if slid.0[cell] != 0 || fixed & (1 << cell) != 0 {
                            continue;
                        }
                        for exponent in [1, 2] {
                            if budget == 0 {
                                return false;
                            }
                            budget -= 1;
                            let mut after = slid;
                            after.0[cell] = exponent;
                            if after.is_over() {
                                continue;
                            }
                            if w == 1 << recipient
                                && w & s != 0
                                && after.0[recipient] == initial.0[recipient] + 1
                            {
                                return true;
                            }
                            if w & s != 0 || !seen.insert((after, w, s)) {
                                continue;
                            }
                            next.push((after, w, s));
                        }
                    }
                }
            }
            next.sort_by_key(|&(b, w, s)| {
                let waiter = w.trailing_zeros() as usize;
                let distance = (0usize..16)
                    .filter(|&i| s & (1 << i) != 0)
                    .map(|i| (i / 4).abs_diff(waiter / 4) + (i % 4).abs_diff(waiter % 4))
                    .min()
                    .unwrap_or(16);
                (
                    distance,
                    waiter != recipient,
                    std::cmp::Reverse(b.empty_count()),
                    b.0,
                    w,
                    s,
                )
            });
            next.truncate(24);
            layer = next;
            if layer.is_empty() {
                break;
            }
        }
        false
    }
    #[test]
    fn paired_tracking_and_cached_sort_preserve_bounded_search_results() {
        let mut rng = 1945u64;
        let mut seen_true = false;
        let mut seen_false = false;
        for _ in 0..512 {
            let mut b = Board(std::array::from_fn(|i| {
                rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
                if i == 12 { 10 } else { ((rng >> 60) % 6) as u8 }
            }));
            for recipient in [8, 9, 11, 13, 15] {
                b.0[recipient] = b.0[recipient].max(1);
                let pos = SNAKE.iter().position(|&i| i == recipient).unwrap();
                let fixed = SNAKE[..pos].iter().fold(0, |m, &i| m | (1 << i));
                let mates = (0..16)
                    .filter(|&i| {
                        i != recipient && fixed & (1 << i) == 0 && b.0[i] == b.0[recipient]
                    })
                    .fold(0, |m, i| m | (1 << i));
                if mates == 0 {
                    continue;
                }
                let a = original_search(b, recipient, fixed, mates);
                let z = search(b, recipient, fixed, mates);
                assert_eq!(a, z, "recipient={recipient} board={b:?}");
                seen_true |= a;
                seen_false |= !a;
            }
        }
        assert!(seen_true && seen_false);
    }
}
