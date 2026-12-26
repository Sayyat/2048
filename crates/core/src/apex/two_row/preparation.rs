//! Before the preparation rows fill, pin a physical route to the next MAIN
//! pair. Free cells or an unrelated helper merge alone are not a certificate.
use super::*;
use rustc_hash::{FxHashMap, FxHashSet};

#[derive(Clone, Debug, Serialize)]
pub struct PreparationProof {
    pub initial: Board,
    pub recipient: usize,
    pub tile: u32,
    pub protected: u16,
    pub source: Option<usize>,
    pub source_tile: Option<u32>,
    pub auxiliary: Option<AuxiliaryDirection>,
    pub alternatives: Vec<AuxiliaryTrial>,
    pub expanded: usize,
    pub steps: Vec<PairStep>,
}
impl PreparationProof {
    fn goal(&self) -> Goal {
        let mut g = goal(self.initial).expect("certificate has a main recipient");
        if let Some(source) = self.source {
            g = Goal::delivery_for(self.initial, self.recipient, source, g.route.unwrap());
            g.ceiling = goal(self.initial).unwrap().ceiling;
            g.preparation = true;
        }
        g.auxiliary = self.auxiliary;
        g
    }
    pub fn tracker(&self) -> DeliveryTracker {
        DeliveryTracker {
            waiter: 1 << self.recipient,
            blocker: 1 << self.source.unwrap_or(self.recipient),
        }
    }
    /// Replay this certificate with the production controller and real Undo.
    pub fn controller(&self) -> Controller {
        let mut g = self.goal();
        g.strict = true;
        if self.source.is_some() {
            delivery::cache_supply(g, &self.steps);
        } else {
            snake::cache_preparation(g, &self.steps);
        }
        let mut c = Controller::until_game_over();
        c.window_goal = Some(g);
        c
    }
    pub fn completed(&self, b: Board, tracker: DeliveryTracker) -> bool {
        let mut g = self.goal();
        g.tracked = tracker.waiter;
        if self.source.is_some() {
            g.stock_tracked = tracker.blocker;
        }
        g.route_completed(b)
    }
}
type Cached = FxHashMap<Board, Option<(Goal, PreparationProof)>>;
static CERTIFICATES: OnceLock<Mutex<Cached>> = OnceLock::new();

pub(in crate::apex) fn pressure(b: Board) -> bool {
    mobility::protect(b)
        && b.0[..4].iter().filter(|&&e| e != 0).count() >= 2
        && b.empty_count() <= 5
        && mobility::prefix_mask(b).count_ones() >= 3
}
fn goal(b: Board) -> Option<Goal> {
    if !mobility::protect(b) || b.is_over() {
        return None;
    }
    let prefix = mobility::prefix_mask(b);
    let position = SNAKE.iter().position(|&i| prefix & (1 << i) == 0)?;
    // A hole belongs to the preceding waiting tile; an inversion belongs to
    // the first tile that is out of order, never the largest upper stock.
    let position = if b.0[SNAKE[position]] == 0 {
        position.checked_sub(1)?
    } else {
        position
    };
    let recipient = SNAKE[position];
    let mut g = Goal::base(b, recipient);
    let route = SnakeRoute::main_suffix(recipient);
    if route.len < 2 {
        return None;
    }
    g.route = Some(route);
    g.prefix = !route.work;
    g.tracked = 1 << recipient;
    g.held_half = None;
    // A small waiter may need a harmless larger helper merge (e.g. 4+4)
    // to uncover its column. The full tagged delivery, not an arbitrary
    // helper merge, remains the mandatory endpoint.
    g.ceiling = if position == 0 {
        g.target + 1
    } else {
        b.0[SNAKE[position - 1]]
    };
    g.preparation = true;
    Some(g)
}
#[derive(Clone)]
struct Node {
    b: Board,
    g: Goal,
    parent: Option<usize>,
    choice: Option<Choice>,
    rank: i64,
}
fn rank(g: Goal, b: Board) -> i64 {
    let tag = g.tracked.trailing_zeros() as usize;
    let mate = (0..16)
        .filter(|&i| i != tag && g.prefix & (1 << i) == 0 && b.0[i] == g.target)
        .map(|i| (i / 4).abs_diff(tag / 4) + (i % 4).abs_diff(tag % 4))
        .min()
        .unwrap_or(12);
    let useful: i64 = (0..16)
        .filter(|&i| g.prefix & (1 << i) == 0 && b.0[i] <= g.target)
        .map(|i| if b.0[i] == 0 { 0 } else { 1i64 << b.0[i] })
        .sum();
    (b.0[tag] as i64 - g.target as i64) * 10_000_000 + useful * 50 + b.empty_count() as i64 * 4000
        - mate as i64 * 8000
        + if tag == g.recipient { 2000 } else { 0 }
        + auxiliary::rank(g, b)
}
fn solve(b: Board, g: Goal, budget: &mut usize) -> Option<PreparationProof> {
    if *budget == 0 {
        return None;
    }
    let mut used1 = 0;
    if b.empty_count() >= 2 {
        let pass1_cap = (*budget / 4).min(12_000);
        if pass1_cap >= 256 {
            let mut pass1 = pass1_cap;
            let res = solve_inner(b, g, &mut pass1, true);
            used1 = pass1_cap.saturating_sub(pass1);
            *budget = budget.saturating_sub(used1);
            if res.is_some() || *budget == 0 {
                return res;
            }
        }
    }
    solve_inner(b, g, budget, false).map(|mut p| {
        p.expanded += used1;
        p
    })
}
fn solve_inner(b: Board, g: Goal, budget: &mut usize, twos_only: bool) -> Option<PreparationProof> {
    let mut arena = vec![Node {
        b,
        g,
        parent: None,
        choice: None,
        rank: rank(g, b),
    }];
    let mut layer = vec![0];
    let mut seen = FxHashSet::default();
    seen.insert((b, g.tracked));
    let mut expanded = 0;
    let exponents: &[u8] = if twos_only { &[1] } else { &[1, 2] };
    for _ in 0..32 {
        let mut next = FxHashMap::<(Board, u16), Node>::default();
        for index in layer {
            let node = &arena[index];
            for direction in [Direction::Down, Direction::Left, Direction::Right] {
                let Some((after_goal, slid)) = node.g.route_move(node.b, direction) else {
                    continue;
                };
                for cell in 0..16 {
                    if slid.0[cell] != 0 || g.prefix & (1 << cell) != 0 {
                        continue;
                    }
                    for &exponent in exponents {
                        if *budget == 0 {
                            return None;
                        }
                        *budget -= 1;
                        expanded += 1;
                        let mut after = slid;
                        after.0[cell] = exponent;
                        if !after_goal.route_preserves(after)
                            || seen.contains(&(after, after_goal.tracked))
                        {
                            continue;
                        }
                        let choice = Choice {
                            direction,
                            cell,
                            exponent,
                        };
                        if after_goal.route_completed(after) {
                            let mut steps = vec![PairStep {
                                before: node.b,
                                choice,
                                after,
                            }];
                            let mut cursor = index;
                            while let Some(parent) = arena[cursor].parent {
                                steps.push(PairStep {
                                    before: arena[parent].b,
                                    choice: arena[cursor].choice.unwrap(),
                                    after: arena[cursor].b,
                                });
                                cursor = parent;
                            }
                            steps.reverse();
                            return Some(PreparationProof {
                                initial: b,
                                recipient: g.recipient,
                                tile: 1 << g.target,
                                protected: g.prefix,
                                source: None,
                                source_tile: None,
                                auxiliary: g.auxiliary,
                                alternatives: Vec::new(),
                                expanded,
                                steps,
                            });
                        }
                        next.entry((after, after_goal.tracked)).or_insert(Node {
                            b: after,
                            g: after_goal,
                            parent: Some(index),
                            choice: Some(choice),
                            rank: rank(after_goal, after),
                        });
                    }
                }
            }
        }
        let mut next: Vec<_> = next.into_values().collect();
        retain_best_by(&mut next, 128, |a, b| {
            b.rank
                .cmp(&a.rank)
                .then_with(|| a.b.0.cmp(&b.b.0))
                .then_with(|| a.g.tracked.cmp(&b.g.tracked))
        });
        layer = Vec::new();
        for node in next {
            seen.insert((node.b, node.g.tracked));
            layer.push(arena.len());
            arena.push(node);
        }
        if layer.is_empty() {
            break;
        }
    }
    None
}
fn compare(b: Board, initial: Goal, source: Option<usize>) -> Option<(Goal, PreparationProof)> {
    let mut best: Option<(i64, Goal, PreparationProof)> = None;
    let mut trials = Vec::new();
    let candidates = auxiliary::both(|direction| {
        let mut g = initial;
        g.auxiliary = Some(direction);
        // Split the old per-source budget equally: neither orientation gets
        // extra lookahead merely because it is tried first.
        let mut budget = 40_000;
        let candidate = if let Some(source) = source {
            delivery::supply_plan(g, b, &mut budget).map(|steps| PreparationProof {
                initial: b,
                recipient: g.recipient,
                tile: 1 << g.target,
                protected: g.prefix,
                source: Some(source),
                source_tile: Some(1 << b.0[source]),
                auxiliary: g.auxiliary,
                alternatives: Vec::new(),
                expanded: 40_000 - budget,
                steps,
            })
        } else {
            solve(b, g, &mut budget)
        };
        (g, candidate, 40_000 - budget)
    });
    for (g, candidate, expanded) in candidates {
        trials.push(AuxiliaryTrial::new(
            g,
            candidate.as_ref().map(|p| p.steps.as_slice()),
            expanded,
        ));
        if let Some(p) = candidate {
            let score = auxiliary::quality(g, &p.steps);
            if best.as_ref().is_none_or(|(old, _, _)| score > *old) {
                best = Some((score, g, p));
            }
        }
    }
    best.map(|(_, g, mut p)| {
        p.expanded = trials.iter().map(|t| t.expanded).sum();
        p.alternatives = trials;
        (g, p)
    })
}
fn certificate(b: Board) -> Option<(Goal, PreparationProof)> {
    let cache = CERTIFICATES.get_or_init(|| Mutex::new(FxHashMap::default()));
    if let Some(known) = cache.lock().unwrap().get(&b).cloned() {
        return known;
    }
    let result = goal(b).and_then(|g| {
        // MAIN suffix order, rather than the upper work area's largest tile.
        // Prefer a ready half (or the next largest smaller reserve), then its
        // nearest later position. Try alternative sources when one is blocked.
        let position = SNAKE.iter().position(|&i| i == g.recipient).unwrap();
        let mut sources: Vec<_> = SNAKE[position + 1..]
            .iter()
            .copied()
            .filter(|&i| b.0[i] > 0 && b.0[i] < g.target)
            .collect();
        sources.sort_by_key(|&i| {
            (
                std::cmp::Reverse(b.0[i]),
                SNAKE.iter().position(|&j| j == i).unwrap(),
            )
        });
        sources.truncate(3);
        for source in sources {
            let mut supply = Goal::delivery_for(b, g.recipient, source, g.route.unwrap());
            supply.ceiling = g.ceiling;
            supply.preparation = true;
            if let Some(candidate) = compare(b, supply, Some(source)) {
                return Some(candidate);
            }
        }
        compare(b, g, None)
    });
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 4096 {
        cache.clear();
    }
    cache.insert(b, result.clone());
    result
}
impl Goal {
    #[cfg(test)]
    pub(in crate::apex) fn preparation_recipient(self) -> Option<usize> {
        self.preparation.then_some(self.recipient)
    }
    pub(in crate::apex) fn choose_preparation(b: Board) -> Option<(Self, Policy)> {
        profile_scope!("preparation.choose");
        if !pressure(b) {
            return None;
        }
        let (g, p) = certificate(b)?;
        if p.source.is_some() {
            delivery::cache_supply(g, &p.steps);
        } else {
            snake::cache_preparation(g, &p.steps);
        }
        Some((
            g,
            Policy {
                choice: p.steps.first()?.choice,
                continuation: None,
                value: evaluate(b),
            },
        ))
    }
}
pub fn prepare_next_pair(b: Board) -> Option<PreparationProof> {
    certificate(b).map(|(_, p)| p)
}

#[cfg(feature = "spawn-audit")]
pub(in crate::apex) fn audit_memos() -> Vec<crate::apex::audit::Restore> {
    vec![crate::apex::audit::snapshot(&CERTIFICATES)]
}

#[cfg(test)]
mod tests {
    use super::*;
    fn consume_source(p: &PreparationProof) -> Board {
        let mut b = p.initial;
        let mut tracker = p.tracker();
        for step in &p.steps {
            assert_eq!(step.before, b);
            assert_ne!(step.choice.direction, Direction::Up);
            tracker = tracker.slide(b, step.choice.direction).unwrap();
            let mut slid = b.slide(step.choice.direction).unwrap().0;
            for i in 0..16 {
                if p.protected & (1 << i) != 0 {
                    assert_eq!(slid.0[i], p.initial.0[i]);
                }
            }
            assert_eq!(slid.0[step.choice.cell], 0);
            assert_eq!(p.protected & (1 << step.choice.cell), 0);
            slid.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(slid, step.after);
            b = slid;
        }
        assert!(p.completed(b, tracker));
        assert_eq!(tracker.waiter, tracker.blocker);
        assert_eq!(tracker.waiter, 1 << p.recipient);
        b
    }
    #[test]
    fn later_four_builds_the_eight_mate_instead_of_waiting_for_a_fresh_eight() {
        let values = [
            2, 2, 0, 0, 4, 0, 16, 32, 4, 8, 512, 1024, 32768, 16384, 8192, 2048,
        ];
        for factor in [1, 2, 4] {
            let b = Board::from_values(values.map(|v| v * factor)).unwrap();
            let p = prepare_next_pair(b).expect("consume the later smaller stock");
            assert_eq!(
                (p.recipient, p.source, p.source_tile),
                (9, Some(8), Some(4 * factor))
            );
            let end = consume_source(&p);
            assert_eq!(end.values()[9], 16 * factor);
            assert_eq!(end.values()[10..], b.values()[10..]);
        }
    }
    #[test]
    fn a_larger_useful_source_can_be_farther_along_the_main_snake() {
        let b = Board::from_values([
            2, 0, 0, 0, 4, 4, 16, 32, 2, 8, 512, 1024, 32768, 16384, 8192, 2048,
        ])
        .unwrap();
        let p = prepare_next_pair(b).unwrap();
        // The immediate later tile is 2, but an existing 4 is a nearer binary
        // carry to the requested 8. It must be physically used, not just scored.
        assert_eq!(
            (p.recipient, p.source, p.source_tile),
            (9, Some(4), Some(4))
        );
        assert_eq!(consume_source(&p).values()[9], 16);
    }
    #[test]
    fn an_unconsumed_source_cannot_claim_a_completed_preparation() {
        let b = Board::from_values([
            2, 2, 0, 0, 4, 0, 16, 32, 4, 8, 512, 1024, 32768, 16384, 8192, 2048,
        ])
        .unwrap();
        let p = prepare_next_pair(b).unwrap();
        let mut fake = b;
        fake.0[9] += 1;
        assert!(!p.completed(fake, p.tracker()));
        assert!(p.goal().delivery.is_some());
        assert_eq!(p.goal().stock_tracked, 1 << 8);
    }
    #[test]
    fn a_larger_helper_pair_can_uncover_the_later_small_source() {
        let b = Board::from_values([
            0, 0, 0, 2, 8, 8, 4, 16, 4, 8, 512, 1024, 32768, 16384, 8192, 2048,
        ])
        .unwrap();
        let p = prepare_next_pair(b).expect("open the row before feeding the later 4");
        assert_eq!((p.recipient, p.source), (9, Some(8)));
        let (_, slid) = p
            .goal()
            .route_move(b, Direction::Right)
            .expect("allow the necessary helper 8+8");
        assert_eq!(slid.values()[5], 16);
        assert_eq!(slid.values()[8..], b.values()[8..]);
        assert_eq!(consume_source(&p).values()[9], 16);
    }
    #[test]
    fn both_orientations_are_compared_and_the_best_full_witness_is_pinned() {
        let b = Board::from_values([
            2, 2, 0, 0, 4, 0, 16, 32, 4, 8, 512, 1024, 32768, 16384, 8192, 2048,
        ])
        .unwrap();
        let p = prepare_next_pair(b).unwrap();
        assert_eq!(p.alternatives.len(), 2);
        assert_eq!(p.alternatives[0].direction, AuxiliaryDirection::Left);
        assert_eq!(p.alternatives[1].direction, AuxiliaryDirection::Right);
        assert!(p.alternatives.iter().all(|t| t.expanded <= 40_000));
        let selected = p
            .alternatives
            .iter()
            .find(|t| Some(t.direction) == p.auxiliary)
            .unwrap();
        assert!(selected.score.is_some());
        assert!(
            p.alternatives
                .iter()
                .all(|t| t.score.is_none_or(|s| s <= selected.score.unwrap()))
        );
        assert_eq!(
            p.expanded,
            p.alternatives.iter().map(|t| t.expanded).sum::<usize>()
        );
        assert_eq!(consume_source(&p).values()[9], 16);
        assert_eq!(p.controller().window_goal.unwrap().auxiliary, p.auxiliary);
    }
    #[test]
    fn target_column_and_shape_do_not_override_safe_pair_delivery() {
        for (values, recipient, wanted) in [
            (
                [
                    16, 8, 4, 4, 32, 64, 128, 4, 32, 64, 128, 8, 32768, 16384, 8192, 2048,
                ],
                11,
                AuxiliaryDirection::Right,
            ),
            (
                [
                    4, 4, 8, 16, 4, 128, 64, 32, 8, 512, 1024, 2048, 32768, 16384, 8192, 4096,
                ],
                8,
                // The next-entrance guard changes the available endpoints:
                // a left-facing initial shape need not favor a left witness.
                AuxiliaryDirection::Right,
            ),
        ] {
            let p = prepare_next_pair(Board::from_values(values).unwrap()).unwrap();
            assert_eq!(p.recipient, recipient);
            assert_eq!(p.auxiliary, Some(wanted));
            assert_eq!(consume_source(&p).values()[recipient], 16);
        }
    }
    #[test]
    fn a_live_top_row_is_not_a_certificate_for_the_required_pair() {
        let b = Board::from_values([
            4, 8, 16, 8, 32, 64, 256, 8, 256, 512, 1024, 2048, 32768, 16384, 8192, 4096,
        ])
        .unwrap();
        assert!(pressure(b));
        assert_eq!(goal(b).unwrap().recipient, 8);
        assert!(!b.is_over());
        assert!(prepare_next_pair(b).is_none());
        // Missing bounded proof must not be reported as NoEscape.
        assert!(analyze_escape(b).surviving_outcomes > 0);
    }
    #[test]
    fn the_exact_next_pair_is_delivered_with_the_prefix_fixed() {
        let b = Board::from_values([
            4, 8, 8, 0, 32, 64, 256, 8, 512, 1024, 2048, 4096, 65536, 32768, 16384, 8192,
        ])
        .unwrap();
        assert!(pressure(b));
        let p = prepare_next_pair(b).expect("prepare a 32 before the top row closes");
        assert_eq!((p.recipient, p.tile), (4, 32));
        let mut current = b;
        let mut tag = 1 << p.recipient;
        for step in p.steps {
            assert_eq!(step.before, current);
            assert_ne!(step.choice.direction, Direction::Up);
            let (mut slid, _, t) = current.slide_tracking(step.choice.direction, tag).unwrap();
            tag = t;
            for i in 0..16 {
                if p.protected & (1 << i) != 0 {
                    assert_eq!(slid.0[i], b.0[i]);
                }
            }
            assert_eq!(slid.0[step.choice.cell], 0);
            assert_eq!(p.protected & (1 << step.choice.cell), 0);
            slid.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(slid, step.after);
            current = slid;
        }
        assert_eq!(tag, 1 << p.recipient);
        assert_eq!(current.values()[p.recipient], 64);
    }
    #[test]
    fn the_pinned_preparation_survives_real_spawns_and_single_undo() {
        let b = Board::from_values([
            4, 8, 8, 0, 32, 64, 256, 8, 512, 1024, 2048, 4096, 65536, 32768, 16384, 8192,
        ])
        .unwrap();
        let p = prepare_next_pair(b).unwrap();
        for seed in [7, 731, 1945] {
            let mut game = crate::Game::new(seed);
            game.board = b;
            let mut bot = p.controller();
            let mut tag = p.tracker();
            let mut undo = tag;
            let mut done = false;
            for _ in 0..20_000 {
                let action = bot.decide(game.board, game.can_undo(), true);
                if bot.completed.is_some() && p.completed(game.board, tag) {
                    done = true;
                    break;
                }
                match action {
                    Action::Move(d) => {
                        let g = bot
                            .pending
                            .unwrap()
                            .window_goal
                            .expect("pin next pair, not an unrelated merge");
                        assert!(g.preparation);
                        assert_eq!(g.auxiliary, p.auxiliary);
                        assert_eq!(g.tracked, tag.waiter);
                        if p.source.is_some() {
                            assert_eq!(g.stock_tracked, tag.blocker);
                        }
                        assert_ne!(d, Direction::Up);
                        undo = tag;
                        tag = tag.slide(game.board, d).unwrap();
                        assert!(game.play(d));
                    }
                    Action::Undo => {
                        assert!(game.undo());
                        tag = undo;
                    }
                    Action::Stop => panic!("seed {seed}: {:?}", bot.status),
                }
            }
            assert!(done, "seed {seed}");
        }
    }
}
