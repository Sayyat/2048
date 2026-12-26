//! Persistent, end-to-end repair: the original waiter AND the original
//! obstructing tile must meet at the recipient. A partial doubling is not a
//! completed plan. Routes are selected before execution; x never widen.
use super::*;
use rustc_hash::{FxHashMap, FxHashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Spec {
    blocker: usize,
    blocker_tile: u8,
    pub(super) needed: u8,
    pub(super) bypass: bool,
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct DeliveryTracker {
    pub waiter: u16,
    pub blocker: u16,
}
impl DeliveryTracker {
    pub fn slide(self, b: Board, d: Direction) -> Option<Self> {
        Some(Self {
            waiter: b.slide_tracking(d, self.waiter)?.2,
            blocker: b.slide_tracking(d, self.blocker)?.2,
        })
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct DeliveryProof {
    pub initial: Board,
    pub route: SnakeRoute,
    pub protected: u16,
    pub recipient: usize,
    pub waiter_tile: u32,
    pub blocker: usize,
    pub blocker_tile: u32,
    pub required_mate: u32,
    pub goal_tile: u32,
    pub bypass: bool,
    pub minimum_goal_tile: u32,
    pub auxiliary: Option<AuxiliaryDirection>,
    pub alternatives: Vec<AuxiliaryTrial>,
    pub expanded: usize,
    pub steps: Vec<PairStep>,
}
impl DeliveryProof {
    pub fn tracker(&self) -> DeliveryTracker {
        DeliveryTracker {
            waiter: 1 << self.recipient,
            blocker: 1 << self.blocker,
        }
    }
    pub fn completed(&self, b: Board, tracker: DeliveryTracker) -> bool {
        let mut goal = Goal::delivery_for(self.initial, self.recipient, self.blocker, self.route);
        goal.delivery.as_mut().unwrap().bypass = self.bypass;
        goal.auxiliary = self.auxiliary;
        goal.tracked = tracker.waiter;
        goal.stock_tracked = tracker.blocker;
        goal.delivery_completed(b)
    }
}
type Position = (Board, u16, u16);
type Plans = FxHashMap<Goal, FxHashMap<Position, Choice>>;
static DELIVERIES: OnceLock<Mutex<Plans>> = OnceLock::new();
// Only pure, bounded searches belong here. Include the full budget and depth:
// a cached miss must spend exactly as many nodes as the original search.
type SearchKey = (Goal, Board, bool, usize, u16);
type SearchResult = (Option<Vec<PairStep>>, usize);
static SEARCHES: OnceLock<Mutex<FxHashMap<SearchKey, SearchResult>>> = OnceLock::new();
fn cached_plan(
    g: Goal,
    b: Board,
    up: bool,
    budget: &mut usize,
    depth: u16,
) -> Option<Vec<PairStep>> {
    // UP cannot produce a prefix-preserving child with a fixed full floor.
    // These two searches are identical, including consumed node budgets.
    let up = up && !g.preparation && !mobility::locked_edge(g.baseline, g.prefix, Direction::Up);
    let key = (g, b, up, *budget, depth);
    let cache = SEARCHES.get_or_init(|| Mutex::new(FxHashMap::default()));
    if let Some((steps, remaining)) = cache.lock().unwrap().get(&key).cloned() {
        *budget = remaining;
        return steps;
    }
    let steps = plan(g, b, up, budget, depth);
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 4096 {
        cache.clear();
    }
    cache.insert(key, (steps.clone(), *budget));
    steps
}

pub(super) fn guide_distance(a: Board, b: Board) -> u64 {
    (0..16)
        .map(|i| u64::from(a.0[i].abs_diff(b.0[i])) * (1u64 << a.0[i].max(b.0[i]).min(20)))
        .sum()
}

impl Goal {
    pub(super) fn preparation_endpoint(
        self,
        board: Board,
        expected: Board,
    ) -> Option<main_delivery::Plan> {
        if self.strict {
            return None;
        }
        let target = self.delivery.map_or(self.target + 1, |s| {
            if s.bypass {
                self.target + 2
            } else {
                s.needed + 1
            }
        });
        let position = SNAKE.iter().position(|&i| i == self.recipient)?;
        let fixed = mobility::prefix_mask(self.baseline)
            & SNAKE[..position].iter().fold(0u16, |m, &i| m | (1 << i));
        if (0..16).any(|i| fixed & (1 << i) != 0 && board.0[i] != self.baseline.0[i]) {
            return None;
        }
        self.delivery_guide(expected)
            .or_else(|| self.route_guide(expected))
            .and_then(|steps| {
                main_delivery::guided_endpoint(board, self.recipient, fixed, target, steps)
            })
            .filter(|p| {
                prevention::allows(self.baseline, p.steps.back().map_or(board, |s| s.after))
            })
            .or_else(|| {
                main_delivery::expanded_endpoint(self.baseline, board, self.recipient, target)
            })
    }
    fn delivery_guide(
        self,
        board: Board,
    ) -> Option<std::collections::VecDeque<main_delivery::Step>> {
        self.delivery?;
        let known = DELIVERIES
            .get_or_init(|| Mutex::new(FxHashMap::default()))
            .lock()
            .unwrap()
            .get(&self.delivery_key())
            .cloned()?;
        let reference = known
            .keys()
            .filter(|(_, first, second)| *first == self.tracked && *second == self.stock_tracked)
            .map(|&(b, _, _)| b)
            .min_by_key(|b| (guide_distance(*b, board), b.0))?;
        let mut goal = self;
        let mut before = reference;
        let mut steps = std::collections::VecDeque::new();
        let mut seen = FxHashSet::default();
        for _ in 0..512 {
            if !seen.insert(goal.delivery_position(before)) {
                return None;
            }
            let choice = *known.get(&goal.delivery_position(before))?;
            let (next, mut after) = goal.delivery_move(before, choice.direction)?;
            if after.0[choice.cell] != 0 {
                return None;
            }
            after.0[choice.cell] = choice.exponent;
            if !next.delivery_preserves(after) {
                return None;
            }
            steps.push_back(main_delivery::Step {
                before,
                after,
                choice,
            });
            if next.delivery_completed(after) {
                return Some(steps);
            }
            goal = next;
            before = after;
        }
        None
    }
    pub(super) fn stronger_delivery(mut self) -> Option<Self> {
        let spec = self.delivery.as_mut()?;
        if spec.needed >= self.ceiling.saturating_sub(1) {
            return None;
        }
        spec.needed += 1;
        Some(self)
    }
    fn delivery_key(mut self) -> Self {
        self.tracked = 0;
        self.stock_tracked = 0;
        self
    }
    fn delivery_position(self, b: Board) -> Position {
        (b, self.tracked, self.stock_tracked)
    }
    pub(super) fn delivery_for(
        b: Board,
        recipient: usize,
        blocker: usize,
        route: SnakeRoute,
    ) -> Self {
        let mut g = Self::base(b, recipient);
        g.route = Some(route);
        g.prefix = !route.work;
        g.tracked = 1 << recipient;
        g.stock_tracked = 1 << blocker;
        g.delivery = Some(Spec {
            blocker,
            blocker_tile: b.0[blocker],
            needed: b.0[recipient].max(b.0[blocker]),
            bypass: false,
        });
        g.held_half = None;
        // Oversized existing stock may move, but cannot be grown instead of
        // the requested mate. Only the tagged final merge may exceed needed.
        g.ceiling = g.delivery.unwrap().needed;
        g
    }
    fn delivery_candidates(b: Board) -> Vec<Self> {
        if b.is_over() || !mobility::protect(b) {
            return Vec::new();
        }
        for (n, &recipient) in SNAKE.iter().enumerate() {
            if b.0[recipient] == 0 {
                return Vec::new();
            }
            if !SNAKE[n + 1..].iter().any(|&i| b.0[i] >= b.0[recipient]) {
                continue;
            }
            // The FIRST occupied intervening tile is the obstruction, even
            // when a matching reserve exists farther along the main snake.
            let blocker = *SNAKE[n + 1..].iter().find(|&&i| b.0[i] > 0).unwrap();
            let narrow = SnakeRoute::for_recipient(recipient);
            let wide = SnakeRoute::main_suffix(recipient);
            let mut out = Vec::new();
            for route in [narrow, wide] {
                if route.work & (1 << blocker) == 0
                    || out.iter().any(|g: &Self| g.route == Some(route))
                {
                    continue;
                }
                let g = Self::delivery_for(b, recipient, blocker, route);
                let need = g.delivery.unwrap().needed;
                if b.0[recipient] != b.0[blocker] {
                    let cells: Vec<_> = route
                        .path()
                        .filter(|&i| i != recipient && i != blocker)
                        .map(|i| b.0[i])
                        .collect();
                    // Optimistic slot/value bound only. Failure skips this
                    // route, never claims that the game itself is impossible.
                    if !can_make_in_cells(&cells, need - 1) {
                        continue;
                    }
                }
                out.push(g);
            }
            return out;
        }
        Vec::new()
    }
    pub(in crate::apex) fn choose_delivery(b: Board) -> Option<(Self, Policy)> {
        let (goal, proof) = find_delivery(b)?;
        cache(goal, &proof);
        let p = policy_for(proof.steps.first()?.choice, b);
        Some((goal, p))
    }
    pub(super) fn delivery_preserves(self, b: Board) -> bool {
        self.tracked != 0
            && self.stock_tracked != 0
            && (self.tracked | self.stock_tracked) & self.prefix == 0
            && (0..16).all(|i| self.prefix & (1 << i) == 0 || b.0[i] == self.baseline.0[i])
            && (self.recipient != 12 || self.tracked == 1 << 12)
            && mobility::protect(b)
            && !b.is_over()
    }
    pub(super) fn delivery_completed(self, b: Board) -> bool {
        profile_scope!("delivery.complete");
        let spec = self.delivery.unwrap();
        let needed = spec.needed;
        let final_tile = if spec.bypass {
            self.target + 2
        } else {
            needed + 1
        };
        if self.tracked != 1 << self.recipient || b.0[self.recipient] < final_tile {
            return false;
        }
        let position = SNAKE.iter().position(|&i| i == self.recipient).unwrap();
        let entrance = SNAKE[position + 1];
        let clear = self.tracked == self.stock_tracked
            || (spec.bypass
                && self.stock_tracked != 1 << spec.blocker
                && self.stock_tracked & (1 << entrance) == 0
                && b.0[entrance] <= b.0[self.recipient]);
        self.tracked == 1 << self.recipient
            && clear
            && b.0[self.recipient] >= final_tile
            && self.delivery_preserves(b)
            && (mobility::workspace(b, self.prefix) || self.workspace_handoff(b))
            && prevention::allows(self.baseline, b)
            && entrance::preserves_next_pair(self, b)
    }
    pub(super) fn delivery_move(self, b: Board, d: Direction) -> Option<(Self, Board)> {
        self.delivery_move_with_merges(b, d)
            .map(|(goal, after, _)| (goal, after))
    }
    fn delivery_move_with_merges(self, b: Board, d: Direction) -> Option<(Self, Board, u16)> {
        profile_scope!("delivery.move");
        if (self.preparation && d == Direction::Up)
            || mobility::locked_edge(self.baseline, self.prefix, d)
        {
            return None;
        }
        let (after, _, merges, [first, second]) =
            b.slide_tracking_pair(d, self.tracked, self.stock_tracked)?;
        let mut next = self;
        next.tracked = first;
        next.stock_tracked = second;
        if !next.delivery_preserves(after) {
            return None;
        }
        let needed = self.delivery.unwrap().needed;
        let together = first == second;
        if (self.preparation || self.ceiling > needed)
            && !together
            && (after.0[first.trailing_zeros() as usize] > needed
                || after.0[second.trailing_zeros() as usize] > needed)
        {
            // Helpers may open the corridor, but neither original piece may
            // overshoot its requested mate before the two originals meet.
            return None;
        }
        if first != 1 << self.recipient
            && self.recipient >= 12
            && (together || after.0[first.trailing_zeros() as usize] >= needed)
        {
            let others = 0xf000 ^ (1 << self.recipient);
            if self.prefix & others == others && after.0[self.recipient] != 0 {
                // The combined tile cannot descend through an occupied,
                // smaller bottom cell while its three neighbors are fixed.
                return None;
            }
        }
        for i in 0..16 {
            if merges & (1 << i) != 0
                && after.0[i]
                    > if self.preparation {
                        self.ceiling
                    } else {
                        self.ceiling.max(needed)
                    }
                && !(together && first == 1 << i && after.0[i] == needed + 1)
            {
                return None;
            }
        }
        Some((next, after, merges))
    }
    pub(super) fn delivery_policy(self, b: Board, search: bool) -> Option<Policy> {
        profile_scope!("delivery.policy");
        if self.delivery_completed(b) {
            return super::super::policy(b, 128, 3);
        }
        if !self.delivery_preserves(b) {
            return None;
        }
        let cache = DELIVERIES.get_or_init(|| Mutex::new(FxHashMap::default()));
        let cached = cache
            .lock()
            .unwrap()
            .get(&self.delivery_key())
            .and_then(|plans| plans.get(&self.delivery_position(b)))
            .copied();
        if let Some(choice) = cached {
            return Some(policy_for(choice, b));
        }
        if !search {
            return None;
        }
        let known = cache
            .lock()
            .unwrap()
            .get(&self.delivery_key())
            .cloned()
            .unwrap_or_default();
        let steps = join(self, b, &known, 2).or_else(|| {
            let empty = b.empty_count();
            if empty == 0 {
                return None;
            }
            let mut plan_budget = if empty >= 3 {
                100_000
            } else if empty == 2 {
                50_000
            } else {
                20_000
            };
            cached_plan(self, b, false, &mut plan_budget, 1024).or_else(|| {
                (empty >= 2 && self.delivery.unwrap().needed > self.target)
                    .then(|| direct_completion(self, b, if empty >= 3 { 500_000 } else { 150_000 }))
                    .flatten()
            })
        })?;
        let first = steps.first()?.choice;
        cache_steps(self, &steps);
        Some(policy_for(first, b))
    }
}
fn policy_for(choice: Choice, b: Board) -> Policy {
    Policy {
        choice,
        continuation: None,
        value: evaluate(b),
    }
}
fn cache(g: Goal, p: &DeliveryProof) {
    cache_steps(g, &p.steps)
}
fn cache_steps(mut g: Goal, steps: &[PairStep]) {
    let mut all = DELIVERIES
        .get_or_init(|| Mutex::new(FxHashMap::default()))
        .lock()
        .unwrap();
    // A full proof remains pinned for its whole delivery, not just one pair.
    if all.len() >= 64 && !all.contains_key(&g.delivery_key()) {
        all.clear();
    }
    let plans = all.entry(g.delivery_key()).or_default();
    for step in steps {
        plans.insert(g.delivery_position(step.before), step.choice);
        g = g
            .delivery_move(step.before, step.choice.direction)
            .unwrap()
            .0;
    }
}

// Reuse the same two-identity execution machinery for a smaller existing
// source in the MAIN suffix. A witness must consume that original source.
pub(super) fn supply_plan(g: Goal, b: Board, budget: &mut usize) -> Option<Vec<PairStep>> {
    if b.empty_count() >= 2 {
        let pass1_cap = (*budget / 4).min(12_000);
        if pass1_cap >= 512 {
            let mut b1 = pass1_cap;
            let mut visited1 = FxHashMap::default();
            let p1 = plan_inner(g, b, false, &mut b1, 1024, true, &mut visited1);
            let used1 = pass1_cap.saturating_sub(b1);
            *budget = budget.saturating_sub(used1);
            if p1.is_some() || *budget == 0 {
                return p1;
            }
        }
    }
    cached_plan(g, b, false, budget, 1024)
}
pub(super) fn cache_supply(g: Goal, steps: &[PairStep]) {
    cache_steps(g, steps);
}
fn join(
    g: Goal,
    b: Board,
    known: &FxHashMap<Position, Choice>,
    depth: u8,
) -> Option<Vec<PairStep>> {
    // Prefer D/L/R (2-spawn before 4-spawn) strictly ahead of UP.
    let order = [
        (
            &[Direction::Down, Direction::Left, Direction::Right][..],
            1u8,
        ),
        (
            &[Direction::Down, Direction::Left, Direction::Right][..],
            2u8,
        ),
        (&[Direction::Up][..], 1u8),
        (&[Direction::Up][..], 2u8),
    ];
    for &(dirs, exponent) in &order {
        for &d in dirs {
            let Some((next, slid)) = g.delivery_move(b, d) else {
                continue;
            };
            for cell in 0..16 {
                if slid.0[cell] != 0 || g.prefix & (1 << cell) != 0 {
                    continue;
                }
                let mut after = slid;
                after.0[cell] = exponent;
                if after.is_over() {
                    continue;
                }
                let step = PairStep {
                    before: b,
                    choice: Choice {
                        direction: d,
                        cell,
                        exponent,
                    },
                    after,
                };
                if next.delivery_completed(after)
                    || known.contains_key(&next.delivery_position(after))
                {
                    return Some(vec![step]);
                }
            }
        }
    }
    if depth <= 1 {
        return None;
    }
    for &(dirs, exponent) in &order {
        for &d in dirs {
            let Some((next, slid)) = g.delivery_move(b, d) else {
                continue;
            };
            for cell in 0..16 {
                if slid.0[cell] != 0 || g.prefix & (1 << cell) != 0 {
                    continue;
                }
                let mut after = slid;
                after.0[cell] = exponent;
                if after.is_over() {
                    continue;
                }
                if let Some(mut tail) = join(next, after, known, depth - 1) {
                    tail.insert(
                        0,
                        PairStep {
                            before: b,
                            choice: Choice {
                                direction: d,
                                cell,
                                exponent,
                            },
                            after,
                        },
                    );
                    return Some(tail);
                }
            }
        }
    }
    None
}

#[derive(Clone)]
struct State {
    b: Board,
    g: Goal,
    parent: Option<usize>,
    choice: Option<Choice>,
    rank: i64,
}
struct Segment {
    g: Goal,
    b: Board,
    steps: Vec<PairStep>,
}
// Plan the missing binary carry from the smallest unresolved reserve. This
// prepares the EXACT mate value, rather than growing arbitrary large stock.
fn preparation(g: Goal, b: Board) -> Option<u8> {
    if g.tracked == g.stock_tracked {
        return None;
    }
    let (a, z) = pieces(g, b);
    let needed = a.min(z);
    let mut cells: Vec<u8> = g
        .route
        .unwrap()
        .path()
        .filter(|&i| {
            (g.tracked | g.stock_tracked) & (1 << i) == 0 && b.0[i] > 0 && b.0[i] <= needed
        })
        .map(|i| b.0[i])
        .collect();
    fn missing(cells: &mut Vec<u8>, needed: u8) -> Option<u8> {
        if cells.contains(&needed) {
            return None;
        }
        let Some((at, &largest)) = cells.iter().enumerate().max_by_key(|&(_, e)| e) else {
            return Some(1);
        };
        let largest = largest.min(needed - 1);
        cells.remove(at);
        let mass: u64 = cells
            .iter()
            .filter(|&&e| e <= largest)
            .map(|&e| 1u64 << e)
            .sum();
        if mass >= 1u64 << largest {
            Some(largest)
        } else {
            missing(cells, largest).or(Some(largest))
        }
    }
    let mass: u64 = cells.iter().map(|&e| 1u64 << e).sum();
    if mass >= 1u64 << needed {
        None
    } else {
        missing(&mut cells, needed)
    }
}
fn helper_count(g: Goal, b: Board, tile: u8) -> usize {
    g.route
        .unwrap()
        .path()
        .filter(|&i| (g.tracked | g.stock_tracked) & (1 << i) == 0 && b.0[i] == tile)
        .count()
}
fn corridor_preparation(g: Goal, b: Board) -> Option<(usize, u8)> {
    if g.tracked == g.stock_tracked {
        return None;
    }
    let (a, z) = pieces(g, b);
    let active = if a <= z { g.tracked } else { g.stock_tracked };
    let cell = active.trailing_zeros() as usize;
    if cell < 4 || b.0[cell - 4] <= a.min(z) {
        return None;
    }
    let row = (cell / 4 - 1) * 4;
    let mask = g.route.unwrap().work & !(g.tracked | g.stock_tracked);
    if (row..row + 4).any(|i| b.0[i] == 0) {
        return None;
    }
    let needed = g.delivery.unwrap().needed;
    let mut best = None;
    for i in row..row + 3 {
        if mask & (1 << i) == 0 || mask & (1 << (i + 1)) == 0 {
            continue;
        }
        let x = b.0[i];
        let y = b.0[i + 1];
        if x == y && (x < needed || (g.preparation && x < g.ceiling)) {
            return None;
        }
        if x == y || x.max(y) > if g.preparation { g.ceiling } else { needed } {
            continue;
        }
        let at = if x < y { i } else { i + 1 };
        let small = x.min(y);
        let cost = x.abs_diff(y) as usize * 16 + (at % 4).abs_diff(cell % 4);
        if best.is_none_or(|(_, _, old)| cost < old) {
            best = Some((at, small, cost));
        }
    }
    best.map(|(at, tile, _)| (at, tile))
}
fn stage_rank(g: Goal, b: Board, prep: Option<u8>, corridor: Option<(usize, u8)>) -> i64 {
    profile_scope!("delivery.stage_rank");
    let base = rank(g, b);
    if let Some((cell, tile)) = corridor {
        let mut score = base;
        for i in g.route.unwrap().path() {
            if i == cell || b.0[i] != tile || (g.tracked | g.stock_tracked) & (1 << i) != 0 {
                continue;
            }
            let d = (cell / 4).abs_diff(i / 4) + (cell % 4).abs_diff(i % 4);
            score += 4_000_000 / (d as i64 + 1);
        }
        if cell >= 4 && b.0[cell - 4] == tile {
            score += 8_000_000;
        }
        return score;
    }
    if let Some(tile) = prep {
        base + helper_count(g, b, tile + 1) as i64 * 10_000_000
            + g.route
                .unwrap()
                .path()
                .filter(|&i| (g.tracked | g.stock_tracked) & (1 << i) == 0 && b.0[i] <= tile)
                .map(|i| {
                    if b.0[i] > 0 {
                        (1i64 << b.0[i]) * 100
                    } else {
                        0
                    }
                })
                .sum::<i64>()
    } else {
        base
    }
}
fn pieces(g: Goal, b: Board) -> (u8, u8) {
    (
        b.0[g.tracked.trailing_zeros() as usize],
        b.0[g.stock_tracked.trailing_zeros() as usize],
    )
}
fn rank(g: Goal, b: Board) -> i64 {
    profile_scope!("delivery.rank");
    let (a, z) = pieces(g, b);
    let active = if a <= z { g.tracked } else { g.stock_tracked };
    let cell = active.trailing_zeros() as usize;
    let tile = a.min(z);
    let mut score =
        i64::from(tile) * 100_000_000 + b.empty_count() as i64 * 5000 + auxiliary::rank(g, b);
    if g.tracked == g.stock_tracked {
        let distance = (cell / 4).abs_diff(g.recipient / 4) + (cell % 4).abs_diff(g.recipient % 4);
        return score + 100_000_000 - distance as i64 * 1_000_000;
    }
    let work = g.route.unwrap().work;
    for i in 0..16 {
        if work & (1 << i) == 0 || (g.tracked | g.stock_tracked) & (1 << i) != 0 || b.0[i] == 0 {
            continue;
        }
        let e = b.0[i];
        let distance = (cell / 4).abs_diff(i / 4) + (cell % 4).abs_diff(i % 4);
        if e == tile {
            score += 2_000_000 / (distance as i64 + 1);
        } else if e < tile {
            score += (1i64 << e) * 40 / (distance as i64 + 1);
        }
    }
    if cell >= 4 {
        let above = b.0[cell - 4];
        if above == tile {
            score += 4_000_000;
        }
        if above == 0 {
            score += 200_000;
        }
        if above > tile {
            let row = (cell / 4 - 1) * 4;
            for i in row..row + 3 {
                if work & (1 << i) != 0
                    && work & (1 << (i + 1)) != 0
                    && b.0[i] != 0
                    && b.0[i] == b.0[i + 1]
                {
                    score += 200_000 + (1i64 << b.0[i]) * 100;
                }
            }
            score += (row..row + 4).filter(|&i| b.0[i] == 0).count() as i64 * 50_000;
        }
    }
    score
}
fn path(arena: &[State], index: usize, last: PairStep) -> Vec<PairStep> {
    let mut out = vec![last];
    let mut at = index;
    while let Some(parent) = arena[at].parent {
        out.push(PairStep {
            before: arena[parent].b,
            choice: arena[at].choice.unwrap(),
            after: arena[at].b,
        });
        at = parent;
    }
    out.reverse();
    out
}

// A stronger delivery may need interleaved growth of both tagged halves.
// Do not prune it merely because a staged helper milestone was not reached.
fn direct_completion(g: Goal, b: Board, budget: usize) -> Option<Vec<PairStep>> {
    let key = (g, b, false, budget, 0);
    let cache = SEARCHES.get_or_init(|| Mutex::new(FxHashMap::default()));
    if let Some((steps, _)) = cache.lock().unwrap().get(&key).cloned() {
        return steps;
    }
    let steps = direct_completion_search(g, b, budget);
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 4096 {
        cache.clear();
    }
    cache.insert(key, (steps.clone(), 0));
    steps
}
fn direct_completion_search(g: Goal, b: Board, budget: usize) -> Option<Vec<PairStep>> {
    profile_scope!("delivery.direct");
    let spec = g.delivery.unwrap();
    let final_tile = if spec.bypass {
        g.target + 2
    } else {
        spec.needed + 1
    };
    let mass: u64 = (0..16)
        .filter(|&i| g.prefix & (1 << i) == 0 && b.0[i] != 0)
        .map(|i| 1u64 << b.0[i])
        .sum();
    // This search has exactly 64 layers. No path can obtain more than
    // 64 new fours, and the fixed prefix cannot donate net mass.
    // This is a bounded miss, never a declaration that the game is lost.
    if mass + 64 * 4 < 1u64 << final_tile {
        return None;
    }
    direct_completion_expand(g, b, budget)
}
fn direct_completion_expand(g: Goal, b: Board, budget: usize) -> Option<Vec<PairStep>> {
    let pass1 = (budget / 4).min(30_000);
    if pass1 >= 256
        && let Some(steps) = direct_completion_inner(g, b, pass1, true)
    {
        return Some(steps);
    }
    direct_completion_inner(g, b, budget, false)
}
fn direct_completion_inner(
    g: Goal,
    b: Board,
    mut budget: usize,
    twos_only: bool,
) -> Option<Vec<PairStep>> {
    let mut arena = vec![State {
        b,
        g,
        parent: None,
        choice: None,
        rank: 0,
    }];
    let mut layer = vec![0];
    let mut seen = [g.delivery_position(b)]
        .into_iter()
        .collect::<FxHashSet<_>>();
    let exponents: &[u8] = if twos_only { &[1] } else { &[1, 2] };
    for _ in 0..64 {
        let mut next = FxHashMap::<Position, State>::default();
        for index in layer {
            let state = &arena[index];
            for direction in [Direction::Down, Direction::Left, Direction::Right] {
                let Some((goal, slid)) = state.g.delivery_move(state.b, direction) else {
                    continue;
                };
                for cell in 0..16 {
                    if slid.0[cell] != 0 || g.prefix & (1 << cell) != 0 {
                        continue;
                    }
                    for &exponent in exponents {
                        if budget == 0 {
                            return None;
                        }
                        budget -= 1;
                        let mut after = slid;
                        after.0[cell] = exponent;
                        // Static invariants were proved by delivery_move;
                        // this non-prefix 2/4 spawn can only become terminal.
                        if after.is_over() {
                            continue;
                        }
                        let choice = Choice {
                            direction,
                            cell,
                            exponent,
                        };
                        if goal.delivery_completed(after) {
                            return Some(path(
                                &arena,
                                index,
                                PairStep {
                                    before: state.b,
                                    choice,
                                    after,
                                },
                            ));
                        }
                        if seen.contains(&goal.delivery_position(after)) {
                            continue;
                        }
                        next.entry(goal.delivery_position(after))
                            .or_insert_with(|| {
                                let (a, z) = pieces(goal, after);
                                State {
                                    b: after,
                                    g: goal,
                                    parent: Some(index),
                                    choice: Some(choice),
                                    rank: rank(goal, after) + i64::from(a + z) * 5_000_000,
                                }
                            });
                    }
                }
            }
        }
        let mut next: Vec<_> = next.into_values().collect();
        retain_best_by(&mut next, 256, |a, b| {
            b.rank
                .cmp(&a.rank)
                .then_with(|| a.b.0.cmp(&b.b.0))
                .then_with(|| a.g.tracked.cmp(&b.g.tracked))
                .then_with(|| a.g.stock_tracked.cmp(&b.g.stock_tracked))
        });

        layer = Vec::new();
        for state in next {
            seen.insert(state.g.delivery_position(state.b));
            layer.push(arena.len());
            arena.push(state);
        }
        if layer.is_empty() {
            break;
        }
    }
    None
}
fn segments_inner(
    g: Goal,
    b: Board,
    up: bool,
    budget: &mut usize,
    twos_only: bool,
) -> Vec<Segment> {
    profile_scope!("delivery.segments");
    let original = pieces(g, b);
    let together = g.tracked == g.stock_tracked;
    let corridor = corridor_preparation(g, b);
    let prep = corridor.map(|(_, e)| e).or_else(|| preparation(g, b));
    let count = prep.map(|e| helper_count(g, b, e + 1));
    let mut arena = vec![State {
        b,
        g,
        parent: None,
        choice: None,
        rank: stage_rank(g, b, prep, corridor),
    }];
    let mut layer = vec![0];
    let mut seen = [g.delivery_position(b)]
        .into_iter()
        .collect::<FxHashSet<_>>();
    let cap = if prep.is_some() {
        if twos_only { 25_000 } else { 60_000 }
    } else if twos_only {
        120_000
    } else {
        350_000
    };
    let limit = (*budget).min(cap);
    let mut spent = 0;
    let exponents: &[u8] = if twos_only { &[1] } else { &[1, 2] };
    for _ in 0..if prep.is_some() { 96 } else { 192 } {
        let mut next = FxHashMap::<Position, State>::default();
        let mut exits = Vec::new();
        for index in layer {
            let s = &arena[index];
            for d in Direction::ALL {
                if !up && d == Direction::Up {
                    continue;
                }
                let Some((ng, slid, merges)) = s.g.delivery_move_with_merges(s.b, d) else {
                    continue;
                };
                if let Some(tile) = prep
                    && (0..16).any(|i| {
                        merges & (1 << i) != 0
                            && slid.0[i] > tile + 1
                            && (ng.tracked | ng.stock_tracked) & (1 << i) == 0
                    })
                {
                    continue;
                }
                for cell in 0..16 {
                    if slid.0[cell] != 0 || g.prefix & (1 << cell) != 0 {
                        continue;
                    }
                    for &exponent in exponents {
                        if spent >= limit {
                            *budget -= spent;
                            return exits;
                        }
                        spent += 1;
                        let mut after = slid;
                        after.0[cell] = exponent;
                        // The legal non-prefix spawn preserves the invariants
                        // already proved for slid by delivery_move.
                        if after.is_over() || seen.contains(&ng.delivery_position(after)) {
                            continue;
                        }
                        if next.contains_key(&ng.delivery_position(after)) {
                            continue;
                        }
                        let choice = Choice {
                            direction: d,
                            cell,
                            exponent,
                        };
                        let p = pieces(ng, after);
                        let progress = ng.delivery_completed(after)
                            || (!together
                                && ng.tracked != ng.stock_tracked
                                && p.0.min(p.1) > original.0.min(original.1)
                                && (original.0 >= original.1 || ng.tracked == 1 << g.recipient))
                            || if let Some((at, tile)) = corridor {
                                after.0[at] == tile + 1
                                    && (ng.tracked | ng.stock_tracked) & (1 << at) == 0
                            } else {
                                prep.is_some_and(|tile| {
                                    helper_count(ng, after, tile + 1) > count.unwrap()
                                })
                            };
                        if progress {
                            exits.push(Segment {
                                g: ng,
                                b: after,
                                steps: path(
                                    &arena,
                                    index,
                                    PairStep {
                                        before: s.b,
                                        choice,
                                        after,
                                    },
                                ),
                            });
                        } else {
                            next.entry(ng.delivery_position(after))
                                .or_insert_with(|| State {
                                    b: after,
                                    g: ng,
                                    parent: Some(index),
                                    choice: Some(choice),
                                    rank: stage_rank(ng, after, prep, corridor),
                                });
                        }
                    }
                }
            }
        }
        if !exits.is_empty() {
            exits.sort_by_cached_key(|s| (std::cmp::Reverse(rank(s.g, s.b)), s.b.0));
            let mut endpoints = FxHashSet::default();
            exits.retain(|s| endpoints.insert(s.g.delivery_position(s.b)));
            exits.truncate(6);
            *budget -= spent;
            return exits;
        }
        let mut next: Vec<_> = next.into_values().collect();
        retain_best_by(&mut next, 192, |a, z| {
            z.rank
                .cmp(&a.rank)
                .then_with(|| a.b.0.cmp(&z.b.0))
                .then_with(|| a.g.tracked.cmp(&z.g.tracked))
                .then_with(|| a.g.stock_tracked.cmp(&z.g.stock_tracked))
        });

        layer = Vec::new();
        for s in next {
            seen.insert(s.g.delivery_position(s.b));
            layer.push(arena.len());
            arena.push(s);
        }
        if layer.is_empty() {
            break;
        }
    }
    *budget -= spent;
    Vec::new()
}
fn plan(g: Goal, b: Board, up: bool, budget: &mut usize, depth: u16) -> Option<Vec<PairStep>> {
    // Pass 1: for full deliveries, try a complete end-to-end 2-spawn-only delivery first
    // (zero 4-spawn Undos!). Keep preparation goals on the exact [1, 2] budget contract.
    if !g.preparation && b.empty_count() >= 2 {
        let pass1_cap = (*budget / 4).min(60_000);
        if pass1_cap >= 512 {
            let mut b1 = pass1_cap;
            let mut visited1 = FxHashMap::default();
            let p1 = plan_inner(g, b, up, &mut b1, depth, true, &mut visited1);
            let used1 = pass1_cap.saturating_sub(b1);
            *budget = budget.saturating_sub(used1);
            if p1.is_some() || *budget == 0 {
                return p1;
            }
        }
    }
    let mut visited2 = FxHashMap::default();
    plan_inner(g, b, up, budget, depth, false, &mut visited2)
}
fn plan_inner(
    g: Goal,
    b: Board,
    up: bool,
    budget: &mut usize,
    depth: u16,
    twos_only: bool,
    visited: &mut FxHashMap<Position, u16>,
) -> Option<Vec<PairStep>> {
    if g.delivery_completed(b) {
        return Some(Vec::new());
    }
    if depth == 0 || *budget == 0 {
        return None;
    }
    let pos = g.delivery_position(b);
    if visited.get(&pos).is_some_and(|&d| d >= depth) {
        return None;
    }
    visited.insert(pos, depth);
    let candidates = segments_inner(g, b, up, budget, twos_only);
    for mut segment in candidates {
        if let Some(tail) = plan_inner(
            segment.g,
            segment.b,
            up,
            budget,
            depth - 1,
            twos_only,
            visited,
        ) {
            segment.steps.extend(tail);
            return Some(segment.steps);
        }
    }
    None
}
fn closed(g: Goal, b: Board) -> bool {
    let i = g.recipient;
    if i < 12 || g.tracked != 1 << i || b.0[i] != g.target || b.0[i - 4] <= b.0[i] {
        return false;
    }
    let mask = (0xf000 ^ (1 << i)) | (0x0f00 ^ (1 << (i - 4)));
    g.prefix & mask == mask && (0..16).all(|j| mask & (1 << j) == 0 || b.0[j] != 0)
}
fn find_delivery(b: Board) -> Option<(Goal, DeliveryProof)> {
    let goals = Goal::delivery_candidates(b);
    let mut expanded = 0;
    for bypass in [false, true] {
        for up in [false, true] {
            for &initial_goal in &goals {
                let mut g = initial_goal;
                if bypass {
                    if g.delivery.unwrap().blocker_tile <= g.target + 1 {
                        continue;
                    }
                    g.delivery.as_mut().unwrap().bypass = true;
                }
                if !up && closed(g, b) {
                    continue;
                }
                let allowance = if g.delivery.unwrap().needed >= 9 {
                    if bypass { 2_000_000 } else { 600_000 }
                } else {
                    1_500_000
                };
                let mut best: Option<(i64, Goal, Vec<PairStep>)> = None;
                let mut alternatives = Vec::new();
                let candidates = auxiliary::both(|direction| {
                    let mut oriented = g;
                    oriented.auxiliary = Some(direction);
                    let mut budget = allowance / 2;
                    let steps = cached_plan(oriented, b, up, &mut budget, 1024);
                    (oriented, steps, allowance / 2 - budget)
                });
                for (oriented, steps, used) in candidates {
                    expanded += used;
                    alternatives.push(AuxiliaryTrial::new(oriented, steps.as_deref(), used));
                    if let Some(steps) = steps {
                        let score = auxiliary::quality(oriented, &steps);
                        if best.as_ref().is_none_or(|(old, _, _)| score > *old) {
                            best = Some((score, oriented, steps));
                        }
                    }
                }
                if let Some((_, g, steps)) = best {
                    let spec = g.delivery.unwrap();
                    let final_value = steps.last()?.after.values()[g.recipient];
                    return Some((
                        g,
                        DeliveryProof {
                            initial: b,
                            route: g.route.unwrap(),
                            protected: g.prefix,
                            recipient: g.recipient,
                            waiter_tile: 1 << g.target,
                            blocker: spec.blocker,
                            blocker_tile: 1 << spec.blocker_tile,
                            required_mate: 1 << if bypass { g.target + 1 } else { spec.needed },
                            goal_tile: final_value,
                            bypass,
                            minimum_goal_tile: 1
                                << if bypass {
                                    g.target + 2
                                } else {
                                    spec.needed + 1
                                },
                            auxiliary: g.auxiliary,
                            alternatives,
                            expanded,
                            steps,
                        },
                    ));
                }
            }
        }
    }
    None
}
pub fn prepare_delivery(b: Board) -> Option<DeliveryProof> {
    find_delivery(b).map(|(_, p)| p)
}

#[cfg(feature = "spawn-audit")]
pub(in crate::apex) fn audit_memos() -> Vec<crate::apex::audit::Restore> {
    vec![
        crate::apex::audit::snapshot(&DELIVERIES),
        crate::apex::audit::snapshot(&SEARCHES),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_mass_bound_keeps_funded_proofs_and_excludes_fixed_anchor_mass() {
        let b = Board::from_values([2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 65536, 16, 16, 0]).unwrap();
        let g = Goal::delivery_for(b, 13, 14, SnakeRoute::main_suffix(13));
        let original =
            direct_completion_expand(g, b, 1024).expect("funded pair has a full certificate");
        let bounded = direct_completion_search(g, b, 1024).unwrap();
        assert_eq!(
            serde_json::to_value(original).unwrap(),
            serde_json::to_value(bounded).unwrap()
        );
        let mut unfunded = g;
        unfunded.delivery.as_mut().unwrap().needed = 12;
        unfunded.ceiling = 12;
        assert!(
            b.sum() > 8192,
            "the fixed anchor must not count as available work mass"
        );
        assert!(direct_completion_expand(unfunded, b, 128).is_none());
        assert!(direct_completion_search(unfunded, b, 128).is_none());
    }

    #[test]
    fn every_non_prefix_spawn_preserves_all_static_delivery_invariants() {
        let mut rng = 731u64;
        let mut checked = 0;
        for recipient in SNAKE.into_iter().take(15) {
            for _ in 0..500 {
                let b = Board(std::array::from_fn(|i| {
                    rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
                    if i == 12 { 15 } else { ((rng >> 60) % 9) as u8 }
                }));
                let position = SNAKE.iter().position(|&i| i == recipient).unwrap();
                let blocker = SNAKE[position + 1];
                for route in [
                    SnakeRoute::for_recipient(recipient),
                    SnakeRoute::main_suffix(recipient),
                ] {
                    let g = Goal::delivery_for(b, recipient, blocker, route);
                    for d in Direction::ALL {
                        let Some((next, slid)) = g.delivery_move(b, d) else {
                            continue;
                        };
                        for cell in 0..16 {
                            if slid.0[cell] != 0 || g.prefix & (1 << cell) != 0 {
                                continue;
                            }
                            for exponent in [1, 2] {
                                let mut after = slid;
                                after.0[cell] = exponent;
                                checked += 1;
                                assert_eq!(
                                    next.delivery_preserves(after),
                                    !after.is_over(),
                                    "recipient={recipient} cell={cell}"
                                );
                            }
                        }
                    }
                }
            }
        }
        assert!(checked > 10_000, "too few legal test spawns: {checked}");
    }
    #[test]
    fn cached_search_preserves_steps_and_remaining_budget() {
        let b = board();
        let g = Goal::delivery_candidates(b)[0];
        for up in [false, true] {
            for allowance in [0, 37, 2000] {
                let mut remaining = allowance;
                let original = plan(g, b, up, &mut remaining, 8);
                for _ in 0..2 {
                    let mut cached_remaining = allowance;
                    let cached = cached_plan(g, b, up, &mut cached_remaining, 8);
                    assert_eq!(cached_remaining, remaining);
                    assert_eq!(
                        serde_json::to_value(cached).unwrap(),
                        serde_json::to_value(&original).unwrap()
                    );
                }
            }
        }
        for allowance in [0, 37, 2000] {
            let original = direct_completion_search(g, b, allowance);
            for _ in 0..2 {
                assert_eq!(
                    serde_json::to_value(direct_completion(g, b, allowance)).unwrap(),
                    serde_json::to_value(&original).unwrap()
                );
            }
        }
    }
    fn board() -> Board {
        Board::from_values([2, 0, 2, 4, 0, 64, 8, 2, 8, 4, 256, 16, 32768, 8192, 4096, 4]).unwrap()
    }
    #[test]
    fn a_partial_doubling_cannot_complete_an_exact_delivery() {
        let b = board();
        let g = Goal::delivery_candidates(b)[0];
        assert_eq!(g.delivery.unwrap().needed, 4); // 16, not a random 2+2.
        let mut partial = b;
        partial.0[15] += 1;
        assert!(!g.delivery_completed(partial));
    }
    #[test]
    fn an_intervening_small_tile_is_the_required_mate_source() {
        let b = Board::from_values([
            2, 0, 2, 4, 0, 64, 8, 2, 2, 128, 4, 128, 8192, 4096, 2048, 512,
        ])
        .unwrap();
        let g = Goal::delivery_candidates(b)[0];
        let spec = g.delivery.unwrap();
        assert_eq!((g.recipient, spec.blocker, spec.needed), (11, 10, 7));
    }
    #[test]
    fn exact_delivery_works_at_every_primary_position() {
        for (position, &recipient) in SNAKE.iter().take(15).enumerate() {
            let route = SnakeRoute::for_recipient(recipient);
            let mut values = [0; 16];
            for (n, &i) in SNAKE.iter().take(position).enumerate() {
                values[i] = 1 << (22 - n);
            }
            let tile = match position {
                0 => 16,
                13 => 512,
                14 => 256,
                _ => 4,
            };
            values[recipient] = tile;
            let other = route.cells[1] as usize;
            values[other] = tile;
            let b = Board::from_values(values).unwrap();
            let p = prepare_delivery(b).unwrap_or_else(|| panic!("position {position}"));
            assert_eq!(p.recipient, recipient);
            assert_eq!(p.goal_tile, tile * 2);
            let mut t = p.tracker();
            let mut current = b;
            for step in &p.steps {
                t = t.slide(current, step.choice.direction).unwrap();
                let slid = current.slide(step.choice.direction).unwrap().0;
                for i in 0..16 {
                    if p.protected & (1 << i) != 0 {
                        assert_eq!(slid.0[i], b.0[i]);
                    }
                }
                current = step.after;
            }
            assert!(p.completed(current, t));
            assert_eq!(t.waiter, t.blocker);
        }
    }
    #[test]
    fn exact_physical_delivery_combines_both_original_tiles() {
        let initial = board();
        let p = prepare_delivery(initial).expect("complete exact route");
        let mut tracker = p.tracker();
        let mut b = initial;
        for step in &p.steps {
            assert_eq!(step.before, b);
            tracker = tracker.slide(b, step.choice.direction).unwrap();
            let mut after = b.slide(step.choice.direction).unwrap().0;
            for i in 0..16 {
                if p.protected & (1 << i) != 0 {
                    assert_eq!(after.0[i], initial.0[i]);
                }
            }
            assert_eq!(after.0[step.choice.cell], 0);
            after.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(after, step.after);
            b = after;
        }
        assert!(p.completed(b, tracker));
        assert_eq!(b.values()[15], 32);
        assert_eq!(tracker.waiter, tracker.blocker);
    }
    #[test]
    fn delivery_is_value_independent_and_consumes_an_inner_small_blocker() {
        let values = [
            2, 0, 2, 4, 0, 64, 8, 2, 2, 128, 4, 128, 8192, 4096, 2048, 512,
        ];
        for factor in [1, 2, 4] {
            let b = Board::from_values(values.map(|v| v * factor)).unwrap();
            let p = prepare_delivery(b).expect("inner obstruction must be consumed");
            assert_eq!(
                (p.recipient, p.blocker, p.goal_tile),
                (11, 10, 256 * factor)
            );
            let mut t = p.tracker();
            let mut current = b;
            for step in &p.steps {
                t = t.slide(current, step.choice.direction).unwrap();
                current = step.after;
            }
            assert!(p.completed(current, t));
            assert_eq!(t.waiter, t.blocker);
        }
    }
    #[test]
    fn a_whole_exact_plan_persists_through_real_spawns_and_single_undo() {
        let initial = board();
        let p = prepare_delivery(initial).unwrap();
        for seed in [7, 731, 1945] {
            let mut game = crate::Game::new(seed);
            game.board = initial;
            let mut bot = Controller::until_game_over();
            let mut t = p.tracker();
            let mut undo = t;
            let mut done = false;
            for _ in 0..20_000 {
                let action = bot.decide(game.board, game.can_undo(), true);
                if bot.completed.is_some() && p.completed(game.board, t) {
                    done = true;
                    break;
                }
                match action {
                    Action::Move(d) => {
                        let g = bot
                            .pending
                            .unwrap()
                            .window_goal
                            .expect("exact plan must remain active");
                        assert!(g.delivery.is_some());
                        assert_eq!(g.tracked, t.waiter);
                        assert_eq!(g.stock_tracked, t.blocker);
                        undo = t;
                        t = t.slide(game.board, d).unwrap();
                        assert!(game.play(d));
                    }
                    Action::Undo => {
                        assert!(game.undo());
                        t = undo;
                    }
                    Action::Stop => panic!("seed {seed}: {:?}", bot.status),
                }
            }
            assert!(done, "seed {seed}");
            assert_eq!(game.board.values()[15], 32);
            assert_eq!(t.waiter, t.blocker);
        }
    }
    #[test]
    fn a_large_obstruction_is_moved_before_two_exact_deliveries() {
        let b = Board::from_values([
            0, 0, 0, 0, 2048, 512, 256, 0, 2048, 2048, 1024, 4096, 65536, 32768, 16384, 256,
        ])
        .unwrap();
        let p = prepare_delivery(b).expect("complete two-mate 256/4096 route");
        assert_eq!(
            (p.recipient, p.blocker, p.required_mate, p.goal_tile),
            (15, 11, 512, 1024)
        );
        let mut t = p.tracker();
        let mut current = b;
        for step in &p.steps {
            t = t.slide(current, step.choice.direction).unwrap();
            let mut after = current.slide(step.choice.direction).unwrap().0;
            assert_eq!(after.0[step.choice.cell], 0);
            after.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(after, step.after);
            assert_eq!(after.0[12..15], b.0[12..15]);
            current = after;
        }
        assert!(p.completed(current, t));
        assert_eq!(current.values()[15], 1024);
        assert!(p.bypass);
        assert_eq!(t.waiter, 1 << 15);
        assert_ne!(t.blocker, 1 << 11);
        assert_eq!(current.0[t.blocker.trailing_zeros() as usize], 12);
    }
}

#[cfg(test)]
mod successor_dedup_tests {
    use super::*;
    fn eager_segments(
        g: Goal,
        b: Board,
        up: bool,
        budget: &mut usize,
        twos_only: bool,
    ) -> Vec<Segment> {
        profile_scope!("delivery.segments");
        let original = pieces(g, b);
        let together = g.tracked == g.stock_tracked;
        let corridor = corridor_preparation(g, b);
        let prep = corridor.map(|(_, e)| e).or_else(|| preparation(g, b));
        let count = prep.map(|e| helper_count(g, b, e + 1));
        let mut arena = vec![State {
            b,
            g,
            parent: None,
            choice: None,
            rank: stage_rank(g, b, prep, corridor),
        }];
        let mut layer = vec![0];
        let mut seen = [g.delivery_position(b)]
            .into_iter()
            .collect::<FxHashSet<_>>();
        let cap = if prep.is_some() {
            if twos_only { 25_000 } else { 60_000 }
        } else if twos_only {
            120_000
        } else {
            350_000
        };
        let limit = (*budget).min(cap);
        let mut spent = 0;
        let exponents: &[u8] = if twos_only { &[1] } else { &[1, 2] };
        for _ in 0..if prep.is_some() { 96 } else { 192 } {
            let mut next = FxHashMap::<Position, State>::default();
            let mut exits = Vec::new();
            for index in layer {
                let s = &arena[index];
                for d in Direction::ALL {
                    if !up && d == Direction::Up {
                        continue;
                    }
                    let Some((ng, slid, merges)) = s.g.delivery_move_with_merges(s.b, d) else {
                        continue;
                    };
                    if let Some(tile) = prep
                        && (0..16).any(|i| {
                            merges & (1 << i) != 0
                                && slid.0[i] > tile + 1
                                && (ng.tracked | ng.stock_tracked) & (1 << i) == 0
                        })
                    {
                        continue;
                    }
                    for cell in 0..16 {
                        if slid.0[cell] != 0 || g.prefix & (1 << cell) != 0 {
                            continue;
                        }
                        for &exponent in exponents {
                            if spent >= limit {
                                *budget -= spent;
                                return exits;
                            }
                            spent += 1;
                            let mut after = slid;
                            after.0[cell] = exponent;
                            // The legal non-prefix spawn preserves the invariants
                            // already proved for slid by delivery_move.
                            if after.is_over() || seen.contains(&ng.delivery_position(after)) {
                                continue;
                            }
                            let choice = Choice {
                                direction: d,
                                cell,
                                exponent,
                            };
                            let p = pieces(ng, after);
                            let progress = ng.delivery_completed(after)
                                || (!together
                                    && ng.tracked != ng.stock_tracked
                                    && p.0.min(p.1) > original.0.min(original.1)
                                    && (original.0 >= original.1
                                        || ng.tracked == 1 << g.recipient))
                                || if let Some((at, tile)) = corridor {
                                    after.0[at] == tile + 1
                                        && (ng.tracked | ng.stock_tracked) & (1 << at) == 0
                                } else {
                                    prep.is_some_and(|tile| {
                                        helper_count(ng, after, tile + 1) > count.unwrap()
                                    })
                                };
                            if progress {
                                exits.push(Segment {
                                    g: ng,
                                    b: after,
                                    steps: path(
                                        &arena,
                                        index,
                                        PairStep {
                                            before: s.b,
                                            choice,
                                            after,
                                        },
                                    ),
                                });
                            } else {
                                next.entry(ng.delivery_position(after))
                                    .or_insert_with(|| State {
                                        b: after,
                                        g: ng,
                                        parent: Some(index),
                                        choice: Some(choice),
                                        rank: stage_rank(ng, after, prep, corridor),
                                    });
                            }
                        }
                    }
                }
            }
            if !exits.is_empty() {
                exits.sort_by_cached_key(|s| (std::cmp::Reverse(rank(s.g, s.b)), s.b.0));
                let mut endpoints = FxHashSet::default();
                exits.retain(|s| endpoints.insert(s.g.delivery_position(s.b)));
                exits.truncate(6);
                *budget -= spent;
                return exits;
            }
            let mut next: Vec<_> = next.into_values().collect();
            retain_best_by(&mut next, 192, |a, z| {
                z.rank
                    .cmp(&a.rank)
                    .then_with(|| a.b.0.cmp(&z.b.0))
                    .then_with(|| a.g.tracked.cmp(&z.g.tracked))
                    .then_with(|| a.g.stock_tracked.cmp(&z.g.stock_tracked))
            });

            layer = Vec::new();
            for s in next {
                seen.insert(s.g.delivery_position(s.b));
                layer.push(arena.len());
                arena.push(s);
            }
            if layer.is_empty() {
                break;
            }
        }
        *budget -= spent;
        Vec::new()
    }
    fn summary(routes: Vec<Segment>) -> Vec<(String, Board, serde_json::Value)> {
        routes
            .into_iter()
            .map(|s| {
                (
                    format!("{:?}", s.g),
                    s.b,
                    serde_json::to_value(s.steps).unwrap(),
                )
            })
            .collect()
    }
    #[test]
    fn duplicate_successors_keep_order_certificates_and_remaining_budget() {
        let boards = [
            Board::from_values([2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 65536, 16, 16, 0]).unwrap(),
            Board::from_values([0, 0, 2, 0, 0, 4, 16, 2, 8, 32, 16, 2, 1024, 256, 128, 8]).unwrap(),
        ];
        let mut partial = false;
        let mut truncated = false;
        for b in boards {
            let g = Goal::delivery_for(b, 13, 14, SnakeRoute::main_suffix(13));
            for up in [false, true] {
                for twos_only in [false, true] {
                    for limit in [0, 1, 7, 37, 50, 64, 73, 256, 2000] {
                        let mut a = limit;
                        let mut z = limit;
                        let original = eager_segments(g, b, up, &mut a, twos_only);
                        let lazy = segments_inner(g, b, up, &mut z, twos_only);
                        partial |= original.len() > 6;
                        truncated |= original.len() == 6;
                        assert_eq!(a, z, "remaining budget: limit={limit} up={up}");
                        assert_eq!(
                            summary(original),
                            summary(lazy),
                            "routes: limit={limit} up={up}"
                        );
                    }
                }
            }
        }
        assert!(partial, "test must cover untruncated partial budget exits");
        assert!(truncated, "test must cover the six selected exits");
    }
}
