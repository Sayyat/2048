//! Cooperative proof search in the top two rows. A failed bounded search is
//! not an impossibility certificate. Only complete physical routes are returned.
use super::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::{Mutex, OnceLock};
type Plans = FxHashMap<Goal, FxHashMap<Board, Choice>>;
static PLANS: OnceLock<Mutex<Plans>> = OnceLock::new();
static SECONDARY_PLANS: OnceLock<Mutex<Plans>> = OnceLock::new();
static GAP_PLANS: OnceLock<Mutex<Plans>> = OnceLock::new();
mod gap;
pub use gap::prepare_gap;
mod tail;
pub use tail::prepare_tail;
mod secondary;
pub use secondary::prepare_secondary;
mod snake;
pub use snake::{SnakeProof, SnakeRoute, prepare_snake};
mod delivery;
pub use delivery::{DeliveryProof, DeliveryTracker, prepare_delivery};
mod preparation;
pub use preparation::{PreparationProof, prepare_next_pair};
mod auxiliary;
pub use auxiliary::{AuxiliaryDirection, AuxiliaryTrial};
mod entrance;

#[derive(Clone, Debug, Serialize)]
pub struct PairStep {
    pub before: Board,
    pub choice: Choice,
    pub after: Board,
}
#[derive(Clone, Debug, Serialize)]
pub struct PairProof {
    pub recipient: usize,
    pub tile: u32,
    pub expanded: usize,
    pub steps: Vec<PairStep>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Goal {
    strict: bool,
    baseline: Board,
    prefix: u16,
    held_half: Option<u8>,
    recipient: usize,
    target: u8,
    chain: bool,
    blocker: bool,
    loose: bool,
    ceiling: u8,
    secondary: bool,
    gap: bool,
    tail: bool,
    route: Option<SnakeRoute>,
    tracked: u16,
    delivery: Option<delivery::Spec>,
    stock_tracked: u16,
    preparation: bool,
    auxiliary: Option<AuxiliaryDirection>,
}
impl Goal {
    pub(super) fn strategy_goal(self) -> Option<(usize, u8)> {
        // Delivery endpoints can be several doublings above the original
        // waiter. Follow its tracked identity instead of the now-empty slot.
        let cell = if self.is_route() && self.tracked.count_ones() == 1 {
            self.tracked.trailing_zeros() as usize
        } else {
            self.recipient
        };
        if let Some(spec) = self.delivery {
            return Some((
                cell,
                if spec.bypass {
                    self.target + 2
                } else {
                    spec.needed + 1
                },
            ));
        }
        if self.tail {
            return Some((
                if self.ceiling == self.baseline.0[14] {
                    14
                } else {
                    15
                },
                self.ceiling + 1,
            ));
        }
        // Gap repair admits alternative endpoints; there is no single pair
        // to advertise until a concrete delivery is selected.
        if self.gap {
            return None;
        }
        if self.chain {
            return Some((14, self.baseline.0[14] + 1));
        }
        Some((cell, self.target + 1))
    }

    pub(super) fn is_gap(self) -> bool {
        self.gap
    }
    pub(super) fn is_tail(self) -> bool {
        self.tail
    }
    pub(super) fn choose_gap(b: Board) -> Option<(Self, Policy)> {
        if row_carry::policy(b).is_some() {
            return None;
        }
        let goal = Self::gap(b)?;
        goal.policy(b, true).map(|plan| (goal, plan))
    }
    pub(super) fn choose_secondary(b: Board) -> Option<(Self, Policy)> {
        if let Some(goal) = Self::secondary(b).filter(|_| row_carry::policy(b).is_none())
            && let Some(plan) = goal.policy(b, true)
        {
            return Some((goal, plan));
        }
        None
    }
    pub(super) fn is_secondary(self) -> bool {
        self.secondary
    }
    pub(super) fn choose(b: Board) -> Option<(Self, Policy)> {
        if let Some(goal) = Self::blocker(b)
            && let Some(plan) = goal.policy(b, true)
        {
            return Some((goal, plan));
        }
        if b.0[..8].iter().filter(|&&e| e == 0).count() > 3 {
            return None;
        }
        let largest = *b.0[..8].iter().max().unwrap();
        let mut candidates: Vec<_> = (8..11)
            .filter(|&i| {
                b.0[i] >= 6
                    && b.0[i - 4] > 0
                    && b.0[i - 4] <= 3
                    && b.0[i] >= b.0[i - 4] + 3
                    && largest + 2 >= b.0[i]
            })
            .collect();
        candidates.sort_by_key(|&i| (b.0[i], std::cmp::Reverse(i)));
        for chain in [true, false] {
            for &recipient in &candidates {
                if let Some(mut goal) = Self::new(b, recipient) {
                    goal.chain = chain;
                    if let Some(plan) = goal.policy(b, true) {
                        return Some((goal, plan));
                    }
                }
            }
        }
        None
    }
    pub(super) fn policy(self, b: Board, search: bool) -> Option<Policy> {
        profile_scope!("window.policy");
        if self.is_route() {
            return self.route_policy(b, search);
        }
        if self.completed(b) {
            return self.connected(b);
        }
        if !self.valid(b) {
            return None;
        }
        let cache = if self.gap {
            &GAP_PLANS
        } else if self.secondary {
            &SECONDARY_PLANS
        } else {
            &PLANS
        }
        .get_or_init(|| Mutex::new(FxHashMap::default()));
        let known = cache
            .lock()
            .unwrap()
            .get(&self)
            .and_then(|plans| plans.get(&b))
            .copied();
        let choice = if let Some(choice) = known {
            choice
        } else {
            if !search {
                return None;
            }
            let proof = if self.chain {
                let known = cache
                    .lock()
                    .unwrap()
                    .get(&self)
                    .cloned()
                    .unwrap_or_default();
                if known.is_empty() {
                    if self.gap {
                        gap::solve(self, b)?
                    } else if self.secondary {
                        secondary::plan(self, b)?
                    } else if self.blocker {
                        solve_blocker(self, b)?
                    } else {
                        solve_chain(self, b)?
                    }
                } else {
                    join_cached(self, b, &known)
                        .or_else(|| {
                            (b.empty_count() >= 2)
                                .then(|| join_workspace(self, b, &known))
                                .flatten()
                        })
                        .or_else(|| {
                            (self.blocker && b.empty_count() >= 2)
                                .then(|| {
                                    solve_blocker_budgeted(
                                        self,
                                        b,
                                        if b.empty_count() >= 3 {
                                            1_000_000
                                        } else {
                                            250_000
                                        },
                                    )
                                })
                                .flatten()
                        })?
                }
            } else {
                solve(self, b, 512, 96)?
            };
            let mut cache = cache.lock().unwrap();
            let context_limit = if self.secondary || self.gap { 128 } else { 32 };
            if cache.len() >= context_limit && !cache.contains_key(&self) {
                cache.clear();
            }
            let plans = cache.entry(self).or_default();
            for step in &proof.steps {
                plans.insert(step.before, step.choice);
            }
            proof.steps[0].choice
        };
        Some(Policy {
            choice,
            continuation: None,
            value: evaluate(b),
        })
    }
    pub(super) fn branch(self, p: Pending, b: Board, search: bool) -> Option<Branch> {
        profile_scope!("window.branch");
        if self.is_route() {
            if self.strict {
                return self.route_branch(p, b, search);
            }
            return self
                .route_branch(p, b, search)
                .or_else(|| {
                    if !search || b.empty_count() < 3 {
                        return None;
                    }
                    // Incidental empty cells outside a narrow helper corridor are
                    // not the MAIN prefix. Prove a NEW complete certificate in
                    // the full suffix, retaining both original tracked pieces.
                    let (mut goal, slid) = self.route_move(p.before, p.choice.direction)?;
                    if slid != p.slid {
                        return None;
                    }
                    let route = SnakeRoute::main_suffix(self.recipient);
                    let position = SNAKE.iter().position(|&i| i == self.recipient)?;
                    let ceiling = position.checked_sub(1).map_or(self.ceiling, |n| {
                        self.baseline.0[SNAKE[n]].max(self.ceiling)
                    });
                    let changed = self.route != Some(route) || ceiling > self.ceiling;
                    goal.route = Some(route);
                    goal.prefix = !route.work;
                    goal.auxiliary = None;
                    goal.ceiling = ceiling;
                    // A blocked tagged half may need another full doubling before
                    // the two originals meet. Raise the endpoint, never discard an
                    // original piece or overshoot the next larger MAIN anchor.
                    let mut candidate = if changed {
                        Some(goal)
                    } else {
                        goal.stronger_delivery()
                    };
                    let (goal, next) = loop {
                        let current = candidate?;
                        if let Some(next) = current.policy(b, true) {
                            break (current, next);
                        }
                        candidate = current.stronger_delivery();
                    };
                    let cell = (0..16).find(|&i| b.0[i] != slid.0[i])?;
                    Some(Branch {
                        board: b,
                        spawn: Choice {
                            direction: p.choice.direction,
                            cell,
                            exponent: b.0[cell],
                        },
                        next,
                        repair: None,
                        refine: false,
                        window_goal: Some(goal),
                        delivery: None,
                    })
                })
                .or_else(|| {
                    if !search || b.empty_count() < 3 {
                        return None;
                    }
                    let (goal, slid) = self.route_move(p.before, p.choice.direction)?;
                    if slid != p.slid {
                        return None;
                    }
                    let route = goal.preparation_endpoint(b, p.wanted)?;
                    let next = route
                        .steps
                        .front()
                        .map(|s| Policy {
                            choice: s.choice,
                            continuation: None,
                            value: evaluate(s.after),
                        })
                        .or_else(|| policy(b, 128, 3))?;
                    let cell = (0..16).find(|&i| b.0[i] != p.slid.0[i])?;
                    Some(Branch {
                        board: b,
                        spawn: Choice {
                            direction: p.choice.direction,
                            cell,
                            exponent: b.0[cell],
                        },
                        next,
                        repair: None,
                        refine: false,
                        window_goal: None,
                        delivery: Some(route),
                    })
                });
        }
        if !self.completed(b) && !self.progress(p.before, b) {
            return None;
        }
        let next = self.policy(b, search).or_else(|| {
            (search && b.empty_count() >= 2)
                .then(|| self.guided_policy(p.wanted, b))
                .flatten()
        })?;
        let cell = (0..16).find(|&i| b.0[i] != p.slid.0[i])?;
        Some(Branch {
            board: b,
            spawn: Choice {
                direction: p.choice.direction,
                cell,
                exponent: b.0[cell],
            },
            next,
            repair: None,
            refine: false,
            window_goal: Some(self),
            delivery: None,
        })
    }
    // A long gap/chain certificate may have no short bridge back to its exact
    // incidental spawns. Enumerate alternatives along its complete swipe
    // sequence while retaining the ORIGINAL goal and every stage invariant.
    fn guided_policy(self, expected: Board, initial: Board) -> Option<Policy> {
        profile_scope!("window.guided");
        if self.is_route() || self.strict {
            return None;
        }
        let cache = if self.gap {
            &GAP_PLANS
        } else if self.secondary {
            &SECONDARY_PLANS
        } else {
            &PLANS
        }
        .get_or_init(|| Mutex::new(FxHashMap::default()));
        let known = cache.lock().unwrap().get(&self).cloned()?;
        #[cfg(feature = "spawn-audit")]
        let debug = std::env::var_os("SPAWN_GUIDE_DEBUG").is_some();
        #[cfg(feature = "spawn-audit")]
        if debug {
            eprintln!(
                "GUIDE start gap={} known={} expected_known={} expected={:?} actual={:?}",
                self.gap,
                known.len(),
                known.contains_key(&expected),
                expected.values(),
                initial.values()
            );
        }
        let mut before = expected;
        let mut references = Vec::new();
        let mut ref_boards = FxHashSet::default();
        let mut seen = FxHashSet::default();
        for _ in 0..512 {
            if !seen.insert(before) {
                #[cfg(feature = "spawn-audit")]
                if debug {
                    eprintln!("GUIDE reference cycle length={}", references.len());
                }
                return None;
            }
            ref_boards.insert(before);
            let choice = *known.get(&before)?;
            let mut after = before.slide(choice.direction)?.0;
            if after.0[choice.cell] != 0 {
                return None;
            }
            after.0[choice.cell] = choice.exponent;
            references.push((choice.direction, after));
            if self.completed(after) {
                break;
            }
            before = after;
        }
        if !self.completed(references.last()?.1) {
            #[cfg(feature = "spawn-audit")]
            if debug {
                eprintln!("GUIDE incomplete reference length={}", references.len());
            }
            return None;
        }
        #[cfg(feature = "spawn-audit")]
        if debug {
            eprintln!("GUIDE references={}", references.len());
        }
        let passes: &[(bool, usize)] = if initial.empty_count() >= 2 {
            &[(true, 80_000), (false, 500_000)]
        } else {
            &[(false, 500_000)]
        };
        for &(twos_only, pass_budget) in passes {
            let exponents: &[u8] = if twos_only { &[1] } else { &[1, 2] };
            let mut arena = vec![(initial, 0usize, None::<Choice>)];
            let mut layer = vec![0];
            let mut visited = FxHashSet::default();
            visited.insert(initial);
            let mut budget = pass_budget;
            'stages: for stage in 0..references.len() + 16 {
                let mut next = FxHashMap::<Board, (usize, Choice, u64)>::default();
                for index in layer {
                    let before = arena[index].0;
                    for direction in [Direction::Down, Direction::Left, Direction::Right] {
                        if self.gap && !self.gap_slide_allowed(before, direction) {
                            continue;
                        }
                        let Some((slid, _)) = before.slide(direction) else {
                            continue;
                        };
                        for cell in 0..16 {
                            if slid.0[cell] != 0 {
                                continue;
                            }
                            for &exponent in exponents {
                                if budget == 0 {
                                    #[cfg(feature = "spawn-audit")]
                                    if debug {
                                        eprintln!("GUIDE exhausted");
                                    }
                                    break 'stages;
                                }
                                budget -= 1;
                                let mut after = slid;
                                after.0[cell] = exponent;
                                if after.is_over() || !self.progress(before, after) {
                                    continue;
                                }
                                let choice = Choice {
                                    direction,
                                    cell,
                                    exponent,
                                };
                                let endpoint = if self.gap {
                                    self.gap_completed(after)
                                } else if self.chain {
                                    after.0[14] > self.baseline.0[14]
                                } else {
                                    after.0[self.recipient] == self.target + 1
                                };
                                let rejoined = !twos_only && ref_boards.contains(&after);
                                if (endpoint && self.completed(after)) || rejoined {
                                    let first = if index == 0 {
                                        choice
                                    } else {
                                        let mut cursor = index;
                                        let mut steps = vec![(before, choice)];
                                        while cursor != 0 {
                                            let (_, parent, choice) = arena[cursor];
                                            steps.push((arena[parent].0, choice.unwrap()));
                                            cursor = parent;
                                        }
                                        let first = steps.last().unwrap().1;
                                        let mut all = cache.lock().unwrap();
                                        let plans = all.entry(self).or_default();
                                        for (b, c) in steps {
                                            plans.insert(b, c);
                                        }
                                        first
                                    };
                                    cache
                                        .lock()
                                        .unwrap()
                                        .entry(self)
                                        .or_default()
                                        .insert(initial, first);
                                    return Some(Policy {
                                        choice: first,
                                        continuation: None,
                                        value: evaluate(after),
                                    });
                                }
                                if !self.valid(after) || visited.contains(&after) {
                                    continue;
                                }
                                next.entry(after).or_insert_with(|| {
                                    (
                                        index,
                                        choice,
                                        references
                                            .iter()
                                            .enumerate()
                                            .skip(stage.saturating_sub(6).min(references.len() - 1))
                                            .take(10)
                                            .map(|(n, (_, reference))| {
                                                delivery::guide_distance(after, *reference) * 1024
                                                    + (references.len() - n) as u64 * 16
                                            })
                                            .min()
                                            .unwrap(),
                                    )
                                });
                            }
                        }
                    }
                }
                let mut candidates: Vec<_> = next.into_iter().collect();
                retain_best_by(&mut candidates, 128, |a, b| {
                    (a.1.2, a.0.0).cmp(&(b.1.2, b.0.0))
                });
                layer = candidates
                    .into_iter()
                    .map(|(b, (parent, choice, _))| {
                        visited.insert(b);
                        let index = arena.len();
                        arena.push((b, parent, Some(choice)));
                        index
                    })
                    .collect();
                if layer.is_empty() {
                    #[cfg(feature = "spawn-audit")]
                    if debug {
                        eprintln!("GUIDE no frontier");
                    }
                    break;
                }
            }
        }
        None
    }
    fn new(b: Board, recipient: usize) -> Option<Self> {
        if !(8..11).contains(&recipient)
            || !(2..11).contains(&b.0[recipient])
            || !mobility::protect(b)
            || b.0[..8].iter().any(|&e| e > b.0[recipient])
            || b.0[recipient] >= b.0[14]
            || (b.0[recipient + 1] != b.0[recipient] + 1
                && b.0[recipient + 4] != b.0[recipient] + 1)
        {
            return None;
        }
        Some(Self::base(b, recipient))
    }
    fn base(b: Board, recipient: usize) -> Self {
        Self {
            strict: false,
            baseline: b,
            held_half: held_work_half(b).filter(|_| deferred_corner(b)),
            prefix: Assembly::new(b)
                .filter(|goal| goal.valid(b))
                .map_or(0, |goal| {
                    goal.root_area(b)
                        .ready_prefix(b)
                        .into_iter()
                        .filter(|&i| i < 8)
                        .fold(0, |mask, i| mask | (1 << i))
                }),
            recipient,
            target: b.0[recipient],
            chain: false,
            blocker: false,
            loose: false,
            ceiling: b.0[recipient],
            secondary: false,
            gap: false,
            tail: false,
            route: None,
            tracked: 0,
            delivery: None,
            stock_tracked: 0,
            preparation: false,
            auxiliary: None,
        }
    }
    fn secondary(b: Board) -> Option<Self> {
        if !deferred_corner(b)
            || b.0[12] < 11
            || !(7..=12).contains(&b.0[14])
            || b.0[13] <= b.0[14]
            || b.0[12] <= b.0[13]
            || held_work_half(b).is_some()
            || b.0[..8].iter().filter(|&&e| e == 0).count() > 4
        {
            return None;
        }
        let mut need = b.0[14];
        let mut blocker = b.0[11] >= b.0[14] && b.0[10] != b.0[14];
        for i in INNER_SNAKE {
            let e = b.0[i];
            if e == 0 {
                continue;
            }
            if e > need && e >= 4 {
                blocker = true;
                break;
            }
            need = e;
        }
        // A pair can be built from fresh small tiles. Existing mass is not
        // a prerequisite; staged search must prove its physical delivery.
        if !blocker {
            return None;
        }
        let mut goal = Self::base(b, 14);
        goal.chain = true;
        goal.secondary = true;
        goal.prefix = 0;
        goal.held_half = None;
        Some(goal)
    }
    fn secondary_valid(self, b: Board, completed: bool) -> bool {
        b.0[12..14] == self.baseline.0[12..14]
            && b.0[15] == self.baseline.0[15]
            && b.0[14] == self.target + u8::from(completed)
            && !b.is_over()
            && (0..12).all(|i| {
                if self.baseline.0[i] > self.target {
                    b.0[i] == self.baseline.0[i]
                } else {
                    b.0[i] <= self.target
                }
            })
    }
    fn stage(b: Board, recipient: usize, ceiling: u8) -> Option<Self> {
        if !(8..11).contains(&recipient)
            || !(1..31).contains(&b.0[recipient])
            || b.0[recipient] >= b.0[14]
            || !mobility::protect(b)
            || b.0[..8].iter().any(|&e| e > ceiling)
        {
            return None;
        }
        let mut goal = Self::base(b, recipient);
        goal.loose = true;
        goal.ceiling = ceiling;
        Some(goal)
    }
    fn blocker(b: Board) -> Option<Self> {
        let empty = b.0[..8].iter().filter(|&&e| e == 0).count();
        if !(2..=5).contains(&empty) || b.0[14] < 5 {
            return None;
        }
        for recipient in [10, 9, 8] {
            let tile = b.0[recipient];
            if !(1..=3).contains(&tile)
                || b.0[recipient + 1] < tile + 3
                || !b.0[..recipient].iter().any(|&e| e >= tile + 2)
            {
                continue;
            }
            let mut goal = Self::stage(b, recipient, b.0[14] - 1)?;
            goal.chain = true;
            goal.blocker = true;
            return Some(goal);
        }
        None
    }
    fn progress(self, before: Board, after: Board) -> bool {
        for cell in SNAKE.into_iter().filter(|&i| self.prefix & (1 << i) != 0) {
            match after.0[cell].cmp(&before.0[cell]) {
                std::cmp::Ordering::Greater => return true,
                std::cmp::Ordering::Less => return false,
                std::cmp::Ordering::Equal => {}
            }
        }
        true
    }
    fn outside(self, b: Board, completed: bool) -> bool {
        b.0[12..] == self.baseline.0[12..]
            && self.held_half.is_none_or(|half| b.0[11] == half)
            && (8..12).all(|i| {
                let younger = SNAKE.iter().position(|&cell| cell == i)
                    > SNAKE.iter().position(|&cell| cell == self.recipient);
                i == self.recipient
                    || if self.baseline.0[i] >= self.target
                        && !(completed && younger && self.baseline.0[i] == self.target)
                    {
                        b.0[i] == self.baseline.0[i]
                    } else if completed && younger {
                        b.0[i] <= self.target
                    } else {
                        b.0[i] >= self.baseline.0[i] && b.0[i] <= self.target
                    }
            })
    }
    pub(super) fn valid(self, b: Board) -> bool {
        if self.is_route() {
            return self.route_preserves(b) && !self.route_completed(b);
        }
        if self.gap {
            return self.gap_valid(b) && !self.gap_completed(b);
        }
        if self.secondary {
            return self.secondary_valid(b, false);
        }
        if self.chain {
            return self.chain_preserves(b)
                && b.0[14] == self.baseline.0[14]
                && b.0[15] == self.baseline.0[15]
                && (self.held_half.is_none_or(|half| b.0[11] == half) || self.delivery_ready(b));
        }
        self.outside(b, false)
            && self.progress(self.baseline, b)
            && b.0[self.recipient] == self.target
            && b.0[..8].iter().all(|&e| e <= self.ceiling)
            && !b.is_over()
    }
    pub(super) fn completed(self, b: Board) -> bool {
        profile_scope!("window.completed");
        if self.is_route() {
            return self.route_completed(b);
        }
        // These are necessary endpoint conditions already checked below.
        // Reject intermediate nodes before invoking the expensive risk proof.
        let endpoint = if self.gap {
            self.gap_completed(b)
        } else if self.secondary {
            self.secondary_valid(b, true)
        } else if self.chain {
            b.0[14] > self.baseline.0[14]
        } else {
            b.0[self.recipient] == self.target + 1
        };
        if !endpoint {
            return false;
        }
        if !prevention::allows(self.baseline, b) {
            return false;
        }
        if self.gap {
            return self.gap_completed(b) && mobility::workspace(b, mobility::prefix_mask(b));
        }
        if self.secondary {
            return self.secondary_valid(b, true)
                && mobility::workspace(b, mobility::prefix_mask(b));
        }
        if self.chain {
            return self.chain_preserves(b)
                && b.0[14] > self.baseline.0[14]
                && (!self.blocker || b.0[..8].iter().filter(|&&e| e == 0).count() >= 2)
                && mobility::workspace(b, mobility::prefix_mask(b));
        }
        self.outside(b, true)
            && b.0[self.recipient] == self.target + 1
            && b.0[..8].iter().filter(|&&e| e == 0).count() >= 2
            && mobility::workspace(b, mobility::prefix_mask(b))
            && (self.loose || self.connected(b).is_some())
    }
    #[cfg(test)]
    fn completed_reference(self, b: Board) -> bool {
        if self.is_route() {
            return self.route_completed(b);
        }
        if !prevention::allows(self.baseline, b) {
            return false;
        }
        if self.gap {
            return self.gap_completed(b) && mobility::workspace(b, mobility::prefix_mask(b));
        }
        if self.secondary {
            return self.secondary_valid(b, true)
                && mobility::workspace(b, mobility::prefix_mask(b));
        }
        if self.chain {
            return self.chain_preserves(b)
                && b.0[14] > self.baseline.0[14]
                && (!self.blocker || b.0[..8].iter().filter(|&&e| e == 0).count() >= 2)
                && mobility::workspace(b, mobility::prefix_mask(b));
        }
        self.outside(b, true)
            && b.0[self.recipient] == self.target + 1
            && b.0[..8].iter().filter(|&&e| e == 0).count() >= 2
            && mobility::workspace(b, mobility::prefix_mask(b))
            && (self.loose || self.connected(b).is_some())
    }
    pub(super) fn completion_peak_origin(self, b: Board) -> Option<Board> {
        (!prevention::settled(self.baseline, b)).then_some(self.baseline)
    }
    fn connected(self, b: Board) -> Option<Policy> {
        if self.chain {
            return super::policy(b, 128, 3);
        }
        // A complete outer delivery has priority over its intermediate merge.
        if let Some(plan) = (b.0[14] > self.target)
            .then(|| horizontal_carry_policy(b))
            .flatten()
            .or_else(|| {
                (b.0[15] > self.target)
                    .then(|| tail_carry_policy(b))
                    .flatten()
            })
        {
            return Some(plan);
        }
        let mut best: Option<Policy> = None;
        for direction in [Direction::Down, Direction::Right, Direction::Left] {
            let Some((slid, _, merges)) = b.slide_with_merges(direction) else {
                continue;
            };
            let tracked = b.slide_tracking(direction, 1 << self.recipient).unwrap().2;
            if merges & tracked == 0 || !mobility::protect(slid) || slid.0[12] < b.0[12] {
                continue;
            }
            if self
                .held_half
                .is_some_and(|half| slid.0[11] != half && slid.0[14] == b.0[14])
            {
                continue;
            }
            for cell in 0..16 {
                if slid.0[cell] == 0 {
                    for exponent in [1, 2] {
                        let mut after = slid;
                        after.0[cell] = exponent;
                        if !mobility::has_followup(after) {
                            continue;
                        }
                        let value = evaluate(after) - if exponent == 2 { 600.0 } else { 0.0 };
                        if best.is_none_or(|old| value > old.value) {
                            best = Some(Policy {
                                choice: Choice {
                                    direction,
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
            if best.is_some() {
                return best;
            }
        }
        None
    }
    fn rank(self, b: Board, cost: u32) -> f64 {
        let source = b.0[self.recipient - 4];
        let largest = *b.0[..8].iter().max().unwrap();
        let empty = b.0[..8].iter().filter(|&&e| e == 0).count();
        let mut score = source as f64 * 1800.0 + largest as f64 * 650.0 + empty as f64 * 420.0
            - cost as f64 * 5.0;
        for row in 0..2 {
            for col in 0..3 {
                let i = row * 4 + col;
                if b.0[i] > 0 && b.0[i] == b.0[i + 1] {
                    score += 140.0;
                }
            }
        }
        if source == self.target {
            score += 1e7;
        }
        if self.loose && source > self.target {
            score -= 50_000.0;
        }
        score
    }
    fn chain_preserves(self, b: Board) -> bool {
        b.0[12..14] == self.baseline.0[12..14]
            && (!self.blocker || b.0[..8].iter().all(|&e| e <= self.ceiling))
            && self.progress(self.baseline, b)
            && (b.0[14] > self.baseline.0[14] || self.chain_prefix(b) || self.delivery_ready(b))
            && mobility::protect(b)
            && !b.is_over()
    }
    fn chain_prefix(self, b: Board) -> bool {
        for cell in [11, 10, 9, 8] {
            if self.baseline.0[cell] < self.target {
                continue;
            }
            match b.0[cell].cmp(&self.baseline.0[cell]) {
                std::cmp::Ordering::Greater => return true,
                std::cmp::Ordering::Less => return false,
                std::cmp::Ordering::Equal => {}
            }
        }
        true
    }
    fn delivery_ready(self, b: Board) -> bool {
        b.0[10] == self.baseline.0[14]
            && b.0[14] == self.baseline.0[14]
            && b.slide(Direction::Down).is_some_and(|(after, _)| {
                after.0[14] > self.baseline.0[14] && after.0[12..14] == self.baseline.0[12..14]
            })
    }
}

/// Prove several pair preparations AND their actual connecting moves, ending
/// only when the bottom recipient grows. Every cached suffix has this endpoint.
/// This is bounded cooperative search, never an impossibility certificate.
fn solve_chain(root: Goal, b: Board) -> Option<PairProof> {
    fn extend(root: Goal, b: Board, depth: usize, budget: &mut usize) -> Option<PairProof> {
        if root.completed(b) {
            return Some(PairProof {
                recipient: root.recipient,
                tile: 1 << root.target,
                expanded: 0,
                steps: Vec::new(),
            });
        }
        if depth == 0 || !root.valid(b) {
            return None;
        }
        let mut candidates: Vec<_> = (8..11).filter_map(|i| Goal::new(b, i)).collect();
        // Deliver the most mature available pair first; no unrelated large stock.
        candidates.sort_by_key(|g| std::cmp::Reverse(g.target));
        for goal in candidates {
            if *budget == 0 {
                return None;
            }
            *budget -= 1;
            let Some(mut proof) = solve(goal, b, 512, 320) else {
                continue;
            };
            if proof
                .steps
                .iter()
                .any(|step| !root.valid(step.after) || !root.progress(step.before, step.after))
            {
                continue;
            }
            let ready = proof.steps.last()?.after;
            let Some(plan) = goal.connected(ready) else {
                continue;
            };
            let mut after = ready.slide(plan.choice.direction)?.0;
            after.0[plan.choice.cell] = plan.choice.exponent;
            if !root.chain_preserves(after) {
                continue;
            }
            let Some(suffix) = extend(root, after, depth - 1, budget) else {
                continue;
            };
            proof.steps.push(PairStep {
                before: ready,
                choice: plan.choice,
                after,
            });
            proof.expanded += suffix.expanded;
            proof.steps.extend(suffix.steps);
            return Some(proof);
        }
        None
    }
    let mut budget = 6;
    extend(root, b, 3, &mut budget)
}

/// A complete multi-pair route, including delivery into the bottom recipient.
pub fn prepare_chain(b: Board, recipient: usize) -> Option<PairProof> {
    let mut goal = Goal::new(b, recipient)?;
    goal.chain = true;
    solve_chain(goal, b)
}

/// Grow a small snake blocker through as many doublings as necessary, then
/// physically deliver the resulting carry into the bottom recipient.
pub fn prepare_blocker(b: Board) -> Option<PairProof> {
    solve_blocker(Goal::blocker(b)?, b)
}
fn solve_blocker(root: Goal, b: Board) -> Option<PairProof> {
    solve_blocker_budgeted(root, b, 3_000_000)
}
fn solve_blocker_budgeted(root: Goal, b: Board, allowance: usize) -> Option<PairProof> {
    fn extend(root: Goal, b: Board, budget: &mut usize) -> Option<Vec<PairStep>> {
        if root.completed(b) {
            return Some(Vec::new());
        }
        if *budget == 0 || !root.valid(b) {
            return None;
        }
        *budget -= 1;
        let mut joins = Vec::new();
        for direction in [Direction::Down, Direction::Left, Direction::Right] {
            let Some((slid, _, merges)) = b.slide_with_merges(direction) else {
                continue;
            };
            if merges & 0x4f00 == 0 {
                continue;
            }
            for cell in 0..16 {
                if slid.0[cell] != 0 {
                    continue;
                }
                for exponent in [1, 2] {
                    let mut after = slid;
                    after.0[cell] = exponent;
                    if !(root.valid(after) || root.completed(after)) || !root.progress(b, after) {
                        continue;
                    }
                    let rank = if root.completed(after) {
                        1e12
                    } else if root.delivery_ready(after) {
                        1e10
                    } else {
                        after.0[11] as f64 * 1e7
                            + after.0[10] as f64 * 1e5
                            + after.0[9] as f64 * 1e3
                    } + evaluate(after)
                        - if exponent == 2 { 600.0 } else { 0.0 };
                    joins.push((
                        rank,
                        PairStep {
                            before: b,
                            choice: Choice {
                                direction,
                                cell,
                                exponent,
                            },
                            after,
                        },
                    ));
                }
            }
        }
        joins.sort_by(|a, c| {
            c.0.total_cmp(&a.0)
                .then_with(|| a.1.after.0.cmp(&c.1.after.0))
        });
        for (_, step) in joins {
            if let Some(mut suffix) = extend(root, step.after, budget) {
                suffix.insert(0, step);
                return Some(suffix);
            }
        }
        let mut candidates: Vec<_> = (8..11)
            .filter(|&i| b.0[i] > 0 && b.0[i] < b.0[i + 1])
            .collect();
        candidates.sort_by_key(|&i| (i != root.recipient, b.0[i]));
        for recipient in candidates {
            let Some(goal) = Goal::stage(b, recipient, root.ceiling) else {
                continue;
            };
            let Some(mut proof) = solve_budgeted(goal, b, 256, 320, budget) else {
                continue;
            };
            if proof
                .steps
                .iter()
                .any(|step| !root.valid(step.after) || !root.progress(step.before, step.after))
            {
                continue;
            }
            let ready = proof.steps.last()?.after;
            if let Some(suffix) = extend(root, ready, budget) {
                proof.steps.extend(suffix);
                return Some(proof.steps);
            }
        }
        None
    }
    let mut budget = allowance;
    let steps = extend(root, b, &mut budget)?;
    Some(PairProof {
        recipient: root.recipient,
        tile: 1 << root.target,
        expanded: allowance - budget,
        steps,
    })
}

// Alternative observed spawns can join an already proven suffix. The join
// itself must consist of actual legal swipes and 2/4 spawns.
fn join_cached(root: Goal, b: Board, known: &FxHashMap<Board, Choice>) -> Option<PairProof> {
    let mut layer = vec![(b, Vec::<PairStep>::new())];
    for _ in 0..2 {
        let mut next = Vec::new();
        for exponent in [1, 2] {
            for &(before, ref steps) in &layer {
                for direction in [Direction::Down, Direction::Left, Direction::Right] {
                    if root.gap && !root.gap_slide_allowed(before, direction) {
                        continue;
                    }
                    let Some((slid, _)) = before.slide(direction) else {
                        continue;
                    };
                    for cell in 0..16 {
                        if slid.0[cell] != 0 {
                            continue;
                        }
                        let mut after = slid;
                        after.0[cell] = exponent;
                        let complete = (root.secondary || root.gap) && root.completed(after);
                        if (!complete && !root.valid(after)) || !root.progress(before, after) {
                            continue;
                        }
                        let mut path = steps.clone();
                        path.push(PairStep {
                            before,
                            choice: Choice {
                                direction,
                                cell,
                                exponent,
                            },
                            after,
                        });
                        if complete || known.contains_key(&after) {
                            return Some(PairProof {
                                recipient: root.recipient,
                                tile: 1 << root.target,
                                expanded: 0,
                                steps: path,
                            });
                        }
                        next.push((after, path));
                    }
                }
            }
        }
        layer = next;
    }
    None
}

// A two-swipe cache miss is not evidence that an observed spawn ruins the
// owned goal. Search a longer, bounded bridge while retaining its invariants.
// Only a complete goal or an existing certified suffix permits acceptance.
fn join_workspace(root: Goal, b: Board, known: &FxHashMap<Board, Choice>) -> Option<PairProof> {
    let mut layer = vec![(b, Vec::<PairStep>::new())];
    let mut seen = FxHashSet::from_iter([b]);
    let mut budget = 32_768usize;
    for _ in 0..6 {
        let mut next = Vec::new();
        for (before, steps) in layer {
            for direction in [Direction::Down, Direction::Left, Direction::Right] {
                if root.gap && !root.gap_slide_allowed(before, direction) {
                    continue;
                }
                let Some((slid, _)) = before.slide(direction) else {
                    continue;
                };
                for cell in 0..16 {
                    if slid.0[cell] != 0 {
                        continue;
                    }
                    for exponent in [1, 2] {
                        if budget == 0 {
                            return None;
                        }
                        budget -= 1;
                        let mut after = slid;
                        after.0[cell] = exponent;
                        let complete = root.completed(after);
                        if (!complete && !root.valid(after)) || !root.progress(before, after) {
                            continue;
                        }
                        let mut path = steps.clone();
                        path.push(PairStep {
                            before,
                            choice: Choice {
                                direction,
                                cell,
                                exponent,
                            },
                            after,
                        });
                        if complete || known.contains_key(&after) {
                            return Some(PairProof {
                                recipient: root.recipient,
                                tile: 1 << root.target,
                                expanded: 32_768 - budget,
                                steps: path,
                            });
                        }
                        if seen.insert(after) {
                            next.push((after, path));
                        }
                    }
                }
            }
        }
        // Stable tie-breaking makes the witness independent of hash iteration.
        next.sort_by(|(a, pa), (b, pb)| {
            root.rank(*b, pb.len() as u32)
                .total_cmp(&root.rank(*a, pa.len() as u32))
                .then_with(|| a.0.cmp(&b.0))
        });
        next.truncate(128);
        layer = next;
    }
    None
}

#[derive(Clone, Copy)]
struct Entry {
    board: Board,
    parent: Option<usize>,
    choice: Option<Choice>,
    cost: u32,
    rank: f64,
}

/// Find a complete top-two-row route that doubles `recipient` (zero-based).
/// The other large third-row tiles and the entire bottom row stay fixed.
pub fn prepare_pair(
    b: Board,
    recipient: usize,
    width: usize,
    max_steps: usize,
) -> Option<PairProof> {
    solve(
        Goal::new(b, recipient)?,
        b,
        width.clamp(1, 2048),
        max_steps.min(160),
    )
}
fn solve(goal: Goal, b: Board, width: usize, max_steps: usize) -> Option<PairProof> {
    let mut budget = usize::MAX;
    solve_budgeted(goal, b, width, max_steps, &mut budget)
}
fn solve_budgeted(
    goal: Goal,
    b: Board,
    width: usize,
    max_steps: usize,
    budget: &mut usize,
) -> Option<PairProof> {
    profile_scope!("pair.solve");
    if !goal.valid(b) {
        return None;
    }
    let mass: u64 = b.0[..8]
        .iter()
        .filter(|&&e| e > 0)
        .map(|&e| 1u64 << e)
        .sum();
    if mass + 4 * (max_steps as u64) < (1u64 << goal.target) {
        return None;
    }
    let mut arena = vec![Entry {
        board: b,
        parent: None,
        choice: None,
        cost: 0,
        rank: 0.0,
    }];
    let mut layer = vec![0usize];
    let mut seen = FxHashMap::from_iter([(b, 0u32)]);
    let mut expanded = 0usize;
    for _ in 0..max_steps {
        let mut next = FxHashMap::<Board, Entry>::default();
        let mut win: Option<Entry> = None;
        for index in layer {
            let node = arena[index];
            for direction in Direction::ALL[..3].iter().copied() {
                let Some((slid, _)) = node.board.slide(direction) else {
                    continue;
                };
                if !goal.outside(slid, slid.0[goal.recipient] == goal.target + 1)
                    || !matches!(slid.0[goal.recipient],e if e==goal.target || e==goal.target+1)
                {
                    continue;
                }
                for cell in 0..8 {
                    if slid.0[cell] != 0 {
                        continue;
                    }
                    for exponent in [1, 2] {
                        let mut after = slid;
                        after.0[cell] = exponent;
                        if *budget == 0 {
                            return None;
                        }
                        *budget -= 1;
                        expanded += 1;
                        let cost = node.cost + 1 + if exponent == 2 { 3 } else { 0 };
                        let entry = Entry {
                            board: after,
                            parent: Some(index),
                            choice: Some(Choice {
                                direction,
                                cell,
                                exponent,
                            }),
                            cost,
                            rank: goal.rank(after, cost),
                        };
                        if goal.completed(after) {
                            if win.is_none_or(|old| {
                                cost < old.cost || (cost == old.cost && entry.rank > old.rank)
                            }) {
                                win = Some(entry);
                            }
                            continue;
                        }
                        if !goal.valid(after)
                            || !goal.progress(node.board, after)
                            || !mobility::has_followup(after)
                            || seen.get(&after).is_some_and(|&old| old <= cost)
                        {
                            continue;
                        }
                        next.entry(after)
                            .and_modify(|old| {
                                if cost < old.cost {
                                    *old = entry;
                                }
                            })
                            .or_insert(entry);
                    }
                }
            }
        }
        if let Some(entry) = win {
            let mut steps = Vec::new();
            let mut cursor = entry;
            while let Some(parent) = cursor.parent {
                let before = arena[parent].board;
                steps.push(PairStep {
                    before,
                    choice: cursor.choice.unwrap(),
                    after: cursor.board,
                });
                cursor = arena[parent];
            }
            steps.reverse();
            return Some(PairProof {
                recipient: goal.recipient,
                tile: 1u32 << goal.target,
                expanded,
                steps,
            });
        }
        let mut ranked: Vec<_> = next.into_values().collect();
        ranked.sort_by(|a, c| {
            c.rank
                .total_cmp(&a.rank)
                .then_with(|| a.board.0.cmp(&c.board.0))
        });
        // Keep different source sizes and largest-tile positions alive.
        let mut buckets = FxHashMap::default();
        let mut selected = Vec::new();
        let mut rest = Vec::new();
        for entry in ranked {
            let key = (
                entry.board.0[goal.recipient - 4],
                entry.board.0[..8]
                    .iter()
                    .position(|&e| e == *entry.board.0[..8].iter().max().unwrap())
                    .unwrap(),
            );
            let count = buckets.entry(key).or_insert(0usize);
            if *count < width / 16 + 1 {
                *count += 1;
                selected.push(entry);
            } else {
                rest.push(entry);
            }
        }
        selected.extend(rest);
        selected.truncate(width);
        layer = Vec::new();
        for entry in selected {
            seen.insert(entry.board, entry.cost);
            layer.push(arena.len());
            arena.push(entry);
        }
        if layer.is_empty() {
            break;
        }
    }
    None
}

#[cfg(feature = "spawn-audit")]
pub(super) fn audit_memos() -> Vec<crate::apex::audit::Restore> {
    let mut all = vec![
        crate::apex::audit::snapshot(&PLANS),
        crate::apex::audit::snapshot(&SECONDARY_PLANS),
        crate::apex::audit::snapshot(&GAP_PLANS),
    ];
    all.extend(snake::audit_memos());
    all.extend(delivery::audit_memos());
    all.extend(preparation::audit_memos());
    all.extend(entrance::audit_memos());
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    fn replay_owned(mut goal: Goal, mut board: Board) -> Board {
        let fixed = goal.prefix;
        let baseline = board;
        for _ in 0..512 {
            if goal.completed(board) {
                assert_eq!(
                    goal.tracked, goal.stock_tracked,
                    "the original pieces must actually meet"
                );
                return board;
            }
            let choice = goal
                .policy(board, false)
                .expect("complete cached certificate")
                .choice;
            let (next, mut slid) = goal.route_move(board, choice.direction).unwrap();
            assert_eq!(slid.0[choice.cell], 0);
            slid.0[choice.cell] = choice.exponent;
            assert!((0..16).all(|i| fixed & (1 << i) == 0 || slid.0[i] == baseline.0[i]));
            board = slid;
            goal = next;
        }
        panic!("certificate did not finish");
    }
    fn owned_pending(before: Board, goal: Goal, cell: usize) -> Pending {
        let choice = Choice {
            direction: Direction::Down,
            cell,
            exponent: 1,
        };
        let slid = before.slide(choice.direction).unwrap().0;
        let mut wanted = slid;
        wanted.0[cell] = 1;
        Pending {
            before,
            slid,
            wanted,
            choice,
            peak_origin: None,
            window_goal: Some(goal),
            row_goal: None,
            rerolls: 0,
            restoring: false,
            continuation: None,
            repair: None,
            rescue: false,
            retry_prefix: None,
        }
    }
    #[test]
    fn incidental_empty_corridor_cells_do_not_force_one_spawn() {
        let baseline = Board([0, 1, 0, 0, 2, 1, 0, 0, 4, 2, 1, 0, 7, 5, 3, 0]);
        let before =
            Board::from_values([2, 0, 2, 0, 4, 2, 0, 0, 16, 4, 4, 0, 128, 32, 8, 0]).unwrap();
        let route = SnakeRoute {
            cells: [14, 10, 6, 5, 4, 0, 1, 2, 3, 7, 0, 0, 0, 0, 0, 0],
            len: 10,
            work: 17663,
        };
        let mut goal = Goal::delivery_for(baseline, 14, 10, route);
        goal.auxiliary = Some(AuxiliaryDirection::Right);
        let pending = owned_pending(before, goal, 2);
        let mut board = pending.slid;
        board.0[11] = 1;
        assert!(
            goal.prefix & (1 << 11) != 0,
            "an originally empty cell was frozen"
        );
        let branch = goal
            .branch(pending, board, true)
            .expect("new full-suffix certificate");
        let expanded = branch.window_goal.unwrap();
        assert_eq!(expanded.prefix & 0x3000, 0x3000);
        let end = replay_owned(expanded, board);
        assert_eq!(end.values()[14], 16);
    }
    #[test]
    fn a_helper_pair_may_open_the_lane_without_overshooting_either_owned_piece() {
        let baseline = Board([0, 0, 0, 2, 0, 0, 0, 0, 2, 1, 3, 1, 8, 7, 4, 3]);
        let before =
            Board::from_values([2, 0, 0, 2, 2, 4, 2, 0, 8, 4, 8, 4, 256, 128, 16, 8]).unwrap();
        let mut goal = Goal::delivery_for(baseline, 15, 11, SnakeRoute::main_suffix(15));
        goal.auxiliary = Some(AuxiliaryDirection::Left);
        let pending = owned_pending(before, goal, 3);
        let mut board = pending.slid;
        board.0[5] = 1;
        let branch = goal
            .branch(pending, board, true)
            .expect("helper detour retains the original waiter and stock");
        let expanded = branch.window_goal.unwrap();
        assert_eq!(expanded.prefix, 0x7000);
        let end = replay_owned(expanded, board);
        assert_eq!(end.values()[15], 16);
    }
    #[test]
    fn a_pinched_original_half_can_finish_a_stronger_delivery_instead_of_waiting_for_one_four() {
        let baseline = Board([1, 1, 0, 0, 1, 2, 0, 0, 1, 4, 3, 2, 9, 8, 6, 5]);
        let before =
            Board::from_values([4, 0, 0, 2, 2, 4, 0, 0, 2, 16, 8, 4, 512, 256, 64, 32]).unwrap();
        let mut goal = Goal::delivery_for(baseline, 11, 1, SnakeRoute::main_suffix(11));
        goal.stock_tracked = 1;
        goal.preparation = true;
        goal.ceiling = 5;
        goal.auxiliary = Some(AuxiliaryDirection::Left);
        let mut pending = owned_pending(before, goal, 6);
        pending.choice.exponent = 2;
        pending.wanted.0[6] = 2;
        let mut board = pending.slid;
        board.0[0] = 1;
        let branch = goal
            .branch(pending, board, true)
            .expect("stronger tagged endpoint has a complete physical route");
        let expanded = branch.window_goal.unwrap();
        assert_ne!(expanded.delivery, goal.delivery);
        let end = replay_owned(expanded, board);
        assert!(end.values()[11] >= 8);
        assert_eq!(end.0[12..], before.0[12..]);
    }
    #[test]
    fn preparation_may_use_another_mate_when_the_entire_main_endpoint_is_certified() {
        let baseline = Board([0, 1, 0, 1, 0, 2, 4, 3, 0, 0, 2, 5, 8, 7, 6, 5]);
        let before =
            Board::from_values([0, 0, 0, 0, 4, 16, 2, 0, 8, 32, 8, 4, 256, 128, 64, 32]).unwrap();
        let mut goal = Goal::delivery_for(baseline, 15, 6, SnakeRoute::main_suffix(15));
        goal.stock_tracked = 1 << 5;
        goal.preparation = true;
        goal.ceiling = 6;
        goal.auxiliary = Some(AuxiliaryDirection::Right);
        let choice = Choice {
            direction: Direction::Right,
            cell: 3,
            exponent: 1,
        };
        let slid = before.slide(choice.direction).unwrap().0;
        let mut wanted = slid;
        wanted.0[3] = 1;
        let pending = Pending {
            before,
            slid,
            wanted,
            choice,
            peak_origin: None,
            window_goal: Some(goal),
            row_goal: None,
            rerolls: 0,
            restoring: false,
            continuation: None,
            repair: None,
            rescue: false,
            retry_prefix: None,
        };
        let mut board = slid;
        board.0[1] = 2;
        let branch = goal
            .branch(pending, board, true)
            .expect("a full 32 to 64 delivery exists using the other mate");
        let full = branch
            .delivery
            .expect("explicit complete MAIN route, not an unrelated local merge");
        let mut end = board;
        for step in full.steps {
            assert_eq!(step.before, end);
            end = end.slide(step.choice.direction).unwrap().0;
            assert_eq!(end.0[step.choice.cell], 0);
            end.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(end, step.after);
            assert_eq!(end.0[12..15], before.0[12..15]);
        }
        assert_eq!(end.values()[15], 64);
        let mut controller = Controller::until_game_over();
        controller.window_goal = Some(goal);
        controller.pending = Some(pending);
        controller.depth = 6;
        assert!(matches!(
            controller.decide(board, true, true),
            Action::Move(_)
        ));
        assert_eq!(controller.completed.unwrap().after, board);
    }
    #[test]
    fn an_automatic_main_goal_can_use_an_equivalent_mate_without_pinning_a_random_two() {
        let baseline = Board([2, 0, 0, 0, 0, 0, 0, 0, 1, 6, 4, 2, 9, 7, 5, 1]);
        let before =
            Board::from_values([2, 0, 0, 2, 0, 4, 2, 4, 2, 64, 16, 8, 512, 128, 32, 2]).unwrap();
        let mut goal = Goal::delivery_for(baseline, 14, 15, SnakeRoute::main_suffix(14));
        goal.ceiling = 7;
        goal = goal.stronger_delivery().unwrap();
        let choice = Choice {
            direction: Direction::Right,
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
            window_goal: Some(goal),
            row_goal: None,
            rerolls: 0,
            restoring: false,
            continuation: None,
            repair: None,
            rescue: false,
            retry_prefix: None,
        };
        let mut board = slid;
        board.0[0] = 1;
        let branch = goal
            .branch(pending, board, true)
            .expect("complete numerical MAIN endpoint remains reachable");
        let route = branch
            .delivery
            .expect("equivalent full endpoint, never merely a local helper merge");
        let mut end = board;
        for step in route.steps {
            assert_eq!(step.before, end);
            end = end.slide(step.choice.direction).unwrap().0;
            assert_eq!(end.0[step.choice.cell], 0);
            end.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(end, step.after);
            assert_eq!(end.0[12..14], before.0[12..14]);
        }
        assert_eq!(end.values()[14], 128);
        let mut controller = Controller::until_game_over();
        controller.window_goal = Some(goal);
        controller.pending = Some(pending);
        controller.depth = 6;
        assert!(matches!(
            controller.decide(board, true, true),
            Action::Move(_)
        ));
        assert_eq!(controller.completed.unwrap().after, board);
    }
    fn historical() -> Board {
        Board::from_values([
            8, 16, 32, 0, 16, 2, 4, 4, 4, 128, 256, 4, 4096, 2048, 1024, 128,
        ])
        .unwrap()
    }
    fn small_blocker(tile: u32) -> Board {
        Board::from_values([
            2, 0, 4, 0, 0, 32, 0, 0, 16, tile, 128, 256, 4096, 1024, 512, 8,
        ])
        .unwrap()
    }
    #[test]
    fn small_twos_fours_and_eights_have_complete_delivery_routes() {
        for tile in [2, 4, 8] {
            let initial = small_blocker(tile);
            let proof = prepare_blocker(initial).unwrap_or_else(|| panic!("tile={tile}"));
            let mut b = initial;
            let mut grown = std::collections::HashSet::new();
            for step in &proof.steps {
                assert_eq!(step.before, b);
                assert_ne!(step.choice.direction, Direction::Up);
                b = b.slide(step.choice.direction).unwrap().0;
                assert_eq!(b.0[step.choice.cell], 0);
                b.0[step.choice.cell] = step.choice.exponent;
                assert_eq!(b, step.after);
                assert_eq!(b.0[12..14], initial.0[12..14]);
                grown.insert(b.values()[9]);
            }
            assert_eq!(b.values()[14], 1024);
            assert!(b.0[..8].iter().filter(|&&e| e == 0).count() >= 2);
            assert!(mobility::has_followup(b));
            if tile == 2 {
                assert!([4, 8, 16, 32, 64, 128].iter().all(|v| grown.contains(v)));
            }
            eprintln!(
                "blocker={tile} steps={} expanded={}",
                proof.steps.len(),
                proof.expanded
            );
        }
    }
    #[test]
    fn the_small_blocker_is_selected_early_and_executes_with_actual_spawns() {
        for tile in [2, 4, 8] {
            let initial = small_blocker(tile);
            assert!(Goal::choose(initial).unwrap().0.blocker);
            for seed in [7, 731, 1945] {
                let mut game = crate::Game::new(seed);
                game.board = initial;
                let mut bot = Controller::until_game_over();
                for _ in 0..10_000 {
                    let action = bot.decide(game.board, game.can_undo(), true);
                    if game.board.values()[14] == 1024 && action != Action::Undo {
                        break;
                    }
                    match action {
                        Action::Move(d) => {
                            assert_ne!(d, Direction::Up);
                            assert!(game.play(d));
                        }
                        Action::Undo => assert!(game.undo()),
                        Action::Stop => panic!("tile={tile} seed={seed} {:?}", bot.status),
                    }
                    assert_eq!(game.board.0[12..14], initial.0[12..14]);
                }
                assert_eq!(game.board.values()[14], 1024, "tile={tile} seed={seed}");
            }
        }
    }
    #[test]
    fn growing_the_bottom_tile_without_workspace_does_not_finish_a_blocker_plan() {
        let b = small_blocker(2);
        let goal = Goal::blocker(b).unwrap();
        let mut full = b;
        full.0[..8].fill(1);
        full.0[14] += 1;
        assert!(mobility::has_followup(full));
        assert!(!goal.completed(full));
    }
    #[test]
    fn the_complete_chain_delivers_into_the_bottom_parent() {
        let b = historical();
        let proof = prepare_chain(b, 9).unwrap();
        let mut current = b;
        for step in &proof.steps {
            assert_eq!(step.before, current);
            assert_ne!(step.choice.direction, Direction::Up);
            current = current.slide(step.choice.direction).unwrap().0;
            assert_eq!(current.0[step.choice.cell], 0);
            current.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(current, step.after);
            assert_eq!(current.0[12..14], b.0[12..14]);
        }
        assert!(current.values()[14] > b.values()[14]);
        assert!(mobility::has_followup(current));
    }
    #[test]
    fn the_historical_two_under_128_has_a_complete_physical_route() {
        let initial = historical();
        let proof = prepare_pair(initial, 9, 512, 96).unwrap();
        let mut b = initial;
        for step in &proof.steps {
            assert_eq!(b, step.before);
            assert_ne!(step.choice.direction, Direction::Up);
            let mut after = b.slide(step.choice.direction).unwrap().0;
            assert_eq!(after.0[step.choice.cell], 0);
            after.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(after, step.after);
            assert_eq!(after.0[12..], initial.0[12..]);
            assert_eq!(after.values()[10], 256);
            b = after;
        }
        assert_eq!(b.values()[9], 256);
        assert!(b.0[..8].iter().filter(|&&e| e == 0).count() >= 2);
        assert!(proof.steps.len() > 3);
    }
    #[test]
    fn the_controller_finishes_the_goal_with_real_spawns_and_one_move_undo() {
        for seed in [7, 731, 1945] {
            let mut game = crate::Game::new(seed);
            game.board = historical();
            let mut c = Controller::with_search(32, 3);
            c.stop_at = None;
            // Keep the local-pair contract separate from the longer chain's
            // stricter admission of the final spawn.
            c.window_goal = Goal::new(game.board, 9);
            for _ in 0..5000 {
                if game.board.values()[9] == 256 {
                    break;
                }
                match c.decide(game.board, game.can_undo(), true) {
                    Action::Move(direction) => {
                        assert_ne!(direction, Direction::Up);
                        assert!(game.play(direction));
                    }
                    Action::Undo => assert!(game.undo()),
                    Action::Stop => panic!(
                        "seed={seed}, status={:?}, board={:?}",
                        c.status,
                        game.board.values()
                    ),
                }
                assert_eq!(game.board.0[12..], historical().0[12..]);
                assert_eq!(game.board.values()[10], 256);
            }
            assert_eq!(game.board.values()[9], 256, "seed={seed}");
            assert_eq!(
                c.decide(game.board, game.can_undo(), true),
                Action::Move(Direction::Right)
            );
            assert!(game.play(Direction::Right));
            assert_eq!(game.board.values()[10], 512);
            assert_eq!(game.board.0[12..], historical().0[12..]);
        }
    }
    #[test]
    fn a_roomy_gap_accepts_all_eight_spawns_and_keeps_the_complete_gap_goal() {
        let before =
            Board::from_values([4, 2, 0, 0, 2, 4, 64, 0, 8, 64, 4, 0, 2048, 512, 16, 2]).unwrap();
        let goal = Goal::gap(before).unwrap();
        let chosen = goal.policy(before, true).unwrap();
        assert_eq!(chosen.choice.direction, Direction::Right);
        let slid = before.slide(chosen.choice.direction).unwrap().0;
        assert_eq!(slid.empty_count(), 4);
        let mut wanted = slid;
        wanted.0[chosen.choice.cell] = chosen.choice.exponent;
        let pending = Pending {
            before,
            slid,
            wanted,
            choice: chosen.choice,
            peak_origin: None,
            window_goal: Some(goal),
            row_goal: None,
            rerolls: 0,
            restoring: false,
            continuation: None,
            repair: None,
            rescue: false,
            retry_prefix: None,
        };
        let mut accepted = 0;
        for cell in 0..16 {
            if slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let mut board = slid;
                board.0[cell] = exponent;
                let branch = goal
                    .branch(pending, board, true)
                    .expect("a full gap certificate for each 2/4 outcome");
                assert_eq!(branch.window_goal, Some(goal));
                assert!(
                    branch.delivery.is_none(),
                    "the entire gap goal remains owned"
                );
                for _ in 0..256 {
                    if goal.completed(board) {
                        break;
                    }
                    assert!(goal.valid(board));
                    let next = goal.policy(board, true).expect("cached full suffix");
                    let previous = board;
                    board = board.slide(next.choice.direction).unwrap().0;
                    assert_eq!(board.0[next.choice.cell], 0);
                    board.0[next.choice.cell] = next.choice.exponent;
                    assert!(goal.progress(previous, board));
                    assert_eq!(board.0[12], before.0[12]);
                }
                assert!(goal.completed(board), "the full bottom handoff must finish");
                accepted += 1;
            }
        }
        assert_eq!(accepted, 8);
    }
    #[test]
    fn endpoint_gate_matches_the_original_completion_contract() {
        let baseline = historical();
        let pair = Goal::new(baseline, 9).unwrap();
        let mut chain = pair;
        chain.chain = true;
        let gap = Goal::gap(
            Board::from_values([4, 2, 0, 0, 2, 4, 64, 0, 8, 64, 4, 0, 2048, 512, 16, 2]).unwrap(),
        )
        .unwrap();
        let mut secondary = Goal::base(baseline, 14);
        secondary.secondary = true;
        secondary.target = baseline.0[14];
        for goal in [pair, chain, gap, secondary] {
            let mut board = goal.baseline;
            let mut random = 731u64;
            for _ in 0..300 {
                assert_eq!(
                    goal.completed(board),
                    goal.completed_reference(board),
                    "goal={goal:?} board={board:?}"
                );
                random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
                let direction = Direction::ALL[(random >> 32) as usize % 4];
                if let Some((after, _)) = board.slide(direction) {
                    board = after;
                    let empty: Vec<_> = (0..16).filter(|&i| board.0[i] == 0).collect();
                    if !empty.is_empty() {
                        board.0[empty[random as usize % empty.len()]] = 1 + (random as u8 & 1);
                    }
                } else {
                    board = goal.baseline;
                }
            }
        }
        let proof = solve(pair, baseline, 512, 96).unwrap();
        for step in proof.steps {
            assert_eq!(
                pair.completed(step.after),
                pair.completed_reference(step.after)
            );
        }
    }
    #[test]
    fn the_controller_executes_the_whole_chain_with_real_single_undo() {
        for seed in [7, 731, 1945] {
            let initial = historical();
            let mut game = crate::Game::new(seed);
            game.board = initial;
            let mut c = Controller::with_search(32, 3);
            c.stop_at = None;
            for _ in 0..20_000 {
                if game.board.0[14] > initial.0[14] && !game.board.is_over() {
                    // Admit this observation before claiming completion.
                    if c.decide(game.board, game.can_undo(), true) != Action::Undo {
                        break;
                    }
                    assert!(game.undo());
                    continue;
                }
                match c.decide(game.board, game.can_undo(), true) {
                    Action::Move(direction) => {
                        assert_ne!(direction, Direction::Up);
                        assert!(game.play(direction));
                    }
                    Action::Undo => assert!(game.undo()),
                    Action::Stop => panic!("chain stopped: seed={seed} {:?}", c.status),
                }
                assert_eq!(game.board.0[12..14], initial.0[12..14]);
            }
            assert_eq!(game.board.values()[14], 2048, "seed={seed}");
        }
    }
    #[test]
    fn the_first_half_and_large_lower_prefix_cannot_be_spent_on_setup() {
        let b = Board::from_values([
            2, 4, 8, 0, 16, 2, 32, 8, 8, 128, 256, 512, 8192, 2048, 1024, 2,
        ])
        .unwrap();
        let goal = Goal::new(b, 9).unwrap();
        let mut bad = b;
        bad.0[11] = 10;
        assert!(!goal.valid(bad));
        bad = b;
        bad.0[10] = 7;
        assert!(!goal.valid(bad));
    }
    #[test]
    fn a_terminal_full_board_is_not_given_an_invented_route() {
        let b = Board::from_values([
            2, 8, 16, 2, 16, 2, 32, 8, 8, 128, 256, 16, 4096, 2048, 1024, 128,
        ])
        .unwrap();
        assert!(prepare_pair(b, 9, 256, 96).is_none());
        assert!(prepare_chain(b, 9).is_none());
    }
    #[test]
    fn a_chain_cannot_spend_the_older_parent_before_delivering_its_pair() {
        let b = historical();
        let mut goal = Goal::new(b, 9).unwrap();
        goal.chain = true;
        let mut displaced = b;
        displaced.0[10] = 6;
        assert!(!goal.valid(displaced));
        displaced.0[10] = 9;
        displaced.0[9] = 2;
        assert!(goal.valid(displaced));
    }
    #[test]
    fn a_goal_without_a_ready_next_pair_is_not_selected() {
        let b = Board::from_values([4, 8, 2, 0, 64, 32, 4, 2, 2, 64, 4, 128, 4096, 2048, 512, 2])
            .unwrap();
        assert!(Goal::new(b, 9).is_none());
    }
    #[test]
    fn a_body_pair_is_not_grown_larger_than_the_bottom_prefix() {
        let b = Board::from_values([
            2, 4, 16, 0, 16, 2, 32, 8, 8, 128, 256, 16, 4096, 2048, 128, 2,
        ])
        .unwrap();
        assert!(Goal::new(b, 9).is_none());
    }
}

#[cfg(test)]
mod strategy_tests {
    use super::*;
    #[test]
    fn strategy_tracks_the_waiter_and_the_full_endpoint_not_its_first_doubling() {
        let mut b = Board::default();
        b.0[12..16].copy_from_slice(&[17, 16, 15, 4]);
        b.0[11] = 7;
        let mut g = Goal::delivery_for(b, 15, 11, SnakeRoute::main_suffix(15));
        assert_eq!(g.strategy_goal(), Some((15, 8))); // 16 -> 256, not 16 -> 32.
        g.tracked = 1 << 7;
        assert_eq!(g.strategy_goal(), Some((7, 8)));
        let mut chain = Goal::base(b, 11);
        chain.chain = true;
        assert_eq!(chain.strategy_goal(), Some((14, 16)));
        chain.gap = true;
        assert_eq!(chain.strategy_goal(), None);
        chain.tail = true;
        chain.ceiling = 6;
        assert_eq!(chain.strategy_goal(), Some((15, 7)));
    }
}
