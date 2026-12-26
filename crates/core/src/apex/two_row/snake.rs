//! One-pair repairs in a numbered auxiliary snake. Unnumbered cells are
//! immutable after EVERY swipe and spawn, including originally empty cells.
use super::*;
#[cfg(test)]
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct SnakeRoute {
    /// Zero-based board cells, starting at the recipient; unused entries are 0.
    pub cells: [u8; 16],
    pub len: u8,
    pub work: u16,
}
impl SnakeRoute {
    pub(super) fn main_suffix(recipient: usize) -> Self {
        let position = SNAKE.iter().position(|&i| i == recipient).unwrap();
        let mut cells = [0; 16];
        let mut work = 0;
        for (slot, &i) in cells.iter_mut().zip(&SNAKE[position..]) {
            *slot = i as u8;
            work |= 1 << i;
        }
        Self {
            cells,
            len: (16 - position) as u8,
            work,
        }
    }
    pub(super) fn path(self) -> impl Iterator<Item = usize> {
        self.cells
            .into_iter()
            .take(self.len as usize)
            .map(usize::from)
    }
    pub(super) fn for_recipient(recipient: usize) -> Self {
        let position = SNAKE.iter().position(|&i| i == recipient).unwrap();
        let suffix = SNAKE[position..].iter().fold(0u16, |m, &i| m | (1 << i));
        let row = recipient / 4;
        let column = recipient % 4;
        // A narrow delivery corridor below the top preparation rows. For
        // [4,4] this is exactly the user's 10-cell diagram, not all 12 upper cells.
        let top_rows = row.min(2);
        let preferred = if row == 0 {
            suffix
        } else {
            suffix
                & ((if top_rows == 0 {
                    0
                } else {
                    (1u16 << (top_rows * 4)) - 1
                }) | (top_rows..=row).fold(0, |m, r| m | (1 << (r * 4 + column))))
        };
        fn walk(cell: usize, mask: u16, used: u16, path: &mut Vec<usize>) -> bool {
            path.push(cell);
            let used = used | (1 << cell);
            if used == mask {
                return true;
            }
            let neighbors = [
                (!cell.is_multiple_of(4)).then(|| cell - 1),
                (cell % 4 < 3).then_some(cell + 1),
                (cell >= 4).then(|| cell - 4),
                (cell < 12).then_some(cell + 4),
            ];
            for next in neighbors.into_iter().flatten() {
                if mask & (1 << next) != 0
                    && used & (1 << next) == 0
                    && walk(next, mask, used, path)
                {
                    return true;
                }
            }
            path.pop();
            false
        }
        let mut path = Vec::new();
        let work = if walk(recipient, preferred, 0, &mut path) {
            preferred
        } else {
            // If no narrow snake exists, declare the MAIN suffix as the
            // numbered route before planning. Never widen a chosen route later.
            path = SNAKE[position..].to_vec();
            suffix
        };
        let mut cells = [0; 16];
        for (slot, &i) in cells.iter_mut().zip(&path) {
            *slot = i as u8;
        }
        Self {
            cells,
            len: path.len() as u8,
            work,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SnakeProof {
    pub route: SnakeRoute,
    pub protected: u16,
    pub recipient: usize,
    pub initial_tile: u32,
    pub expanded: usize,
    pub steps: Vec<PairStep>,
}

type RoutePlans = FxHashMap<Goal, FxHashMap<(Board, u16), Choice>>;
static ROUTES: OnceLock<Mutex<RoutePlans>> = OnceLock::new();

pub(super) fn cache_preparation(goal: Goal, steps: &[PairStep]) {
    let mut cache = ROUTES
        .get_or_init(|| Mutex::new(FxHashMap::default()))
        .lock()
        .unwrap();
    if cache.len() >= 128 && !cache.contains_key(&goal.route_key()) {
        cache.clear();
    }
    let plans = cache.entry(goal.route_key()).or_default();
    let mut tag = goal.tracked;
    for step in steps {
        plans.insert((step.before, tag), step.choice);
        tag = step
            .before
            .slide_tracking(step.choice.direction, tag)
            .unwrap()
            .2;
    }
}

impl Goal {
    pub(super) fn route_guide(
        self,
        board: Board,
    ) -> Option<std::collections::VecDeque<main_delivery::Step>> {
        if self.delivery.is_some() {
            return None;
        }
        let known = ROUTES
            .get_or_init(|| Mutex::new(FxHashMap::default()))
            .lock()
            .unwrap()
            .get(&self.route_key())
            .cloned()?;
        let reference = known
            .keys()
            .filter(|(_, tag)| *tag == self.tracked)
            .map(|&(b, _)| b)
            .min_by_key(|b| (super::delivery::guide_distance(*b, board), b.0))?;
        let mut goal = self;
        let mut before = reference;
        let mut steps = std::collections::VecDeque::new();
        let mut seen = FxHashSet::default();
        for _ in 0..512 {
            if !seen.insert((before, goal.tracked)) {
                return None;
            }
            let choice = *known.get(&(before, goal.tracked))?;
            let (next, mut after) = goal.route_move(before, choice.direction)?;
            if after.0[choice.cell] != 0 {
                return None;
            }
            after.0[choice.cell] = choice.exponent;
            if !next.route_preserves(after) {
                return None;
            }
            steps.push_back(main_delivery::Step {
                before,
                after,
                choice,
            });
            if next.route_completed(after) {
                return Some(steps);
            }
            goal = next;
            before = after;
        }
        None
    }
    pub(in crate::apex) fn is_route(self) -> bool {
        self.route.is_some()
    }
    fn route_key(mut self) -> Self {
        self.tracked = 0;
        self
    }
    fn route_goal(b: Board) -> Option<Self> {
        if b.is_over() || !mobility::protect(b) {
            return None;
        }
        // Largest-first MAIN priority, rather than choosing the largest work
        // tile. One blocked small cell is doubled, then priorities are rescanned.
        for (position, &recipient) in SNAKE.iter().enumerate() {
            if b.0[recipient] == 0 {
                return None;
            } // fill the earlier hole first
            if !SNAKE[position + 1..]
                .iter()
                .any(|&i| b.0[i] >= b.0[recipient])
            {
                continue;
            }
            let mut goal = Self::base(b, recipient);
            let route = SnakeRoute::for_recipient(recipient);
            // A prepared adjacent MAIN pair is used directly. Its second
            // tile belongs to the numbered route, not to the protected x.
            goal.route = Some(
                if SNAKE.get(position + 1).is_some_and(|&next| {
                    b.0[next] == b.0[recipient] && route.work & (1 << next) == 0
                }) {
                    SnakeRoute::main_suffix(recipient)
                } else {
                    route
                },
            );
            goal.tracked = 1 << recipient;
            goal.held_half = None;
            goal.prefix = !goal.route.unwrap().work;
            goal.ceiling = if position == 0 {
                goal.target + 1
            } else {
                b.0[SNAKE[position - 1]]
            };
            return Some(goal);
        }
        None
    }
    pub(in crate::apex) fn choose_route(b: Board) -> Option<(Self, Policy)> {
        Self::choose_delivery(b)
    }
    #[cfg(test)]
    pub(in crate::apex) fn legacy_route_for_test(b: Board) -> Option<Self> {
        Self::route_goal(b)
    }
    pub(super) fn route_preserves(self, b: Board) -> bool {
        if self.delivery.is_some() {
            return self.delivery_preserves(b);
        }
        (0..16).all(|i| self.prefix & (1 << i) == 0 || b.0[i] == self.baseline.0[i])
            && self.tracked != 0
            && self.tracked & self.prefix == 0
            && (self.recipient != 12 || self.tracked == 1 << 12)
            && !b.is_over()
    }
    pub(super) fn route_completed(self, b: Board) -> bool {
        if self.delivery.is_some() {
            return self.delivery_completed(b);
        }
        self.route_preserves(b)
            && self.tracked == 1 << self.recipient
            && b.0[self.recipient] > self.target
            && (mobility::workspace(b, self.prefix) || self.workspace_handoff(b))
            && prevention::allows(self.baseline, b)
            && entrance::preserves_next_pair(self, b)
    }
    // The auxiliary route ends BEFORE this separate, ready main delivery.
    // Its x are still exact at b; this is not permission to move x mid-route.
    pub(super) fn workspace_handoff(self, b: Board) -> bool {
        let position = SNAKE.iter().position(|&i| i == self.recipient).unwrap();
        if position == 0 {
            return false;
        }
        let parent = SNAKE[position - 1];
        if b.0[parent] != b.0[self.recipient] {
            return false;
        }
        for d in [Direction::Down, Direction::Left, Direction::Right] {
            let Some((slid, _, tag)) = b.slide_tracking(d, 1 << self.recipient) else {
                continue;
            };
            if tag != 1 << parent
                || slid.0[parent] != b.0[parent] + 1
                || SNAKE[..position - 1].iter().any(|&i| slid.0[i] != b.0[i])
            {
                continue;
            }
            for cell in 0..16 {
                if slid.0[cell] != 0 {
                    continue;
                }
                for e in [1, 2] {
                    let mut after = slid;
                    after.0[cell] = e;
                    if mobility::workspace_or_handoff(after) {
                        return true;
                    }
                }
            }
        }
        false
    }
    pub(super) fn route_move(self, b: Board, direction: Direction) -> Option<(Self, Board)> {
        if (self.preparation && direction == Direction::Up)
            || mobility::locked_edge(self.baseline, self.prefix, direction)
        {
            return None;
        }
        if self.delivery.is_some() {
            return self.delivery_move(b, direction);
        }
        let (after, _, merges, tracked) = b.slide_metadata(direction, self.tracked)?;
        let mut goal = self;
        goal.tracked = tracked;
        if !goal.route_preserves(after) {
            return None;
        }
        // Existing off-route-sized stock may wait; do not create still larger
        // unrelated stock while repairing an earlier small recipient.
        if (0..16).any(|i| {
            merges & (1 << i) != 0
                && (after.0[i] > self.ceiling
                    || (self.recipient == 12 && i != 12 && after.0[i] > self.target))
                && !(i == self.recipient && tracked == 1 << i)
        }) {
            return None;
        }
        Some((goal, after))
    }
    pub(super) fn route_policy(self, b: Board, search: bool) -> Option<Policy> {
        profile_scope!("snake.policy");
        if self.delivery.is_some() {
            return self.delivery_policy(b, search);
        }
        if self.route_completed(b) {
            return super::super::policy(b, 128, 3);
        }
        if !self.route_preserves(b) {
            return None;
        }
        let cache = ROUTES.get_or_init(|| Mutex::new(FxHashMap::default()));
        let cached = cache
            .lock()
            .unwrap()
            .get(&self.route_key())
            .and_then(|plans| plans.get(&(b, self.tracked)))
            .copied();
        if let Some(choice) = cached {
            return Some(Policy {
                choice,
                continuation: None,
                value: evaluate(b),
            });
        }
        if !search {
            return None;
        }
        let known = cache
            .lock()
            .unwrap()
            .get(&self.route_key())
            .cloned()
            .unwrap_or_default();
        let choice = if let Some(&choice) = known.get(&(b, self.tracked)) {
            choice
        } else {
            if !search {
                return None;
            }
            let proof = if known.is_empty() {
                solve(self, b, false)
                    .or_else(|| (!self.preparation).then(|| solve(self, b, true)).flatten())?
            } else {
                join(self, b, &known, 2)
                    .or_else(|| {
                        let empty = b.empty_count();
                        let budget = if empty >= 3 {
                            250_000
                        } else if empty == 2 {
                            80_000
                        } else if empty == 1 {
                            25_000
                        } else {
                            return None;
                        };
                        solve_limited(self, b, false, budget)
                    })
                    .or_else(|| {
                        (!self.preparation
                            && b.empty_count() >= 2
                            && closed_delivery_column(self, b))
                        .then(|| {
                            solve_limited(
                                self,
                                b,
                                true,
                                if b.empty_count() >= 3 {
                                    250_000
                                } else {
                                    80_000
                                },
                            )
                        })
                        .flatten()
                    })?
            };
            let mut cache = cache.lock().unwrap();
            if cache.len() >= 128 && !cache.contains_key(&self.route_key()) {
                cache.clear();
            }
            let plans = cache.entry(self.route_key()).or_default();
            let mut tag = self.tracked;
            for step in &proof.steps {
                plans.insert((step.before, tag), step.choice);
                tag = step.before.slide_tracking(step.choice.direction, tag)?.2;
            }
            proof.steps.first()?.choice
        };
        Some(Policy {
            choice,
            continuation: None,
            value: evaluate(b),
        })
    }
    pub(super) fn route_branch(self, p: Pending, b: Board, search: bool) -> Option<Branch> {
        let (goal, slid) = self.route_move(p.before, p.choice.direction)?;
        if slid != p.slid || !goal.route_preserves(b) {
            return None;
        }
        let next = goal.route_policy(b, search)?;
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
    }
}

fn join(
    goal: Goal,
    b: Board,
    known: &FxHashMap<(Board, u16), Choice>,
    depth: usize,
) -> Option<SnakeProof> {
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
        for &direction in dirs {
            let Some((next_goal, slid)) = goal.route_move(b, direction) else {
                continue;
            };
            for cell in 0..16 {
                if slid.0[cell] != 0 || goal.prefix & (1 << cell) != 0 {
                    continue;
                }
                let mut after = slid;
                after.0[cell] = exponent;
                if !next_goal.route_preserves(after) {
                    continue;
                }
                let step = PairStep {
                    before: b,
                    choice: Choice {
                        direction,
                        cell,
                        exponent,
                    },
                    after,
                };
                if next_goal.route_completed(after)
                    || known.contains_key(&(after, next_goal.tracked))
                {
                    return Some(proof(goal, 0, vec![step]));
                }
            }
        }
    }
    if depth <= 1 {
        return None;
    }
    for &(dirs, exponent) in &order {
        for &direction in dirs {
            let Some((next_goal, slid)) = goal.route_move(b, direction) else {
                continue;
            };
            for cell in 0..16 {
                if slid.0[cell] != 0 || goal.prefix & (1 << cell) != 0 {
                    continue;
                }
                let mut after = slid;
                after.0[cell] = exponent;
                if !next_goal.route_preserves(after) {
                    continue;
                }
                let step = PairStep {
                    before: b,
                    choice: Choice {
                        direction,
                        cell,
                        exponent,
                    },
                    after,
                };
                if let Some(mut suffix) = join(next_goal, after, known, depth - 1) {
                    suffix.steps.insert(0, step);
                    return Some(suffix);
                }
            }
        }
    }
    None
}
fn proof(goal: Goal, expanded: usize, steps: Vec<PairStep>) -> SnakeProof {
    SnakeProof {
        route: goal.route.unwrap(),
        protected: goal.prefix,
        recipient: goal.recipient,
        initial_tile: 1 << goal.target,
        expanded,
        steps,
    }
}
#[derive(Clone)]
struct State {
    board: Board,
    goal: Goal,
    parent: Option<usize>,
    choice: Option<Choice>,
    rank: i64,
}
fn rank(goal: Goal, b: Board) -> i64 {
    let path = goal.route.unwrap();
    let mut score = b.empty_count() as i64 * 1_000;
    for (n, i) in path.path().enumerate() {
        let e = b.0[i];
        if e > 0 && e <= goal.target {
            score += (1i64 << e) * (path.len as i64 - n as i64) * 100;
        }
        if e > goal.target && i != goal.recipient {
            score -= 20_000;
        }
    }
    let tag_cell = goal.tracked.trailing_zeros() as usize;
    score += (b.0[tag_cell] as i64 - goal.target as i64) * 10_000_000;
    if tag_cell == goal.recipient {
        score += 100_000;
    }
    let next = path.cells[1] as usize;
    if path.len > 1 && b.0[next] == goal.target {
        score += 1_000_000;
    }
    score
}
fn solve(goal: Goal, b: Board, allow_up: bool) -> Option<SnakeProof> {
    solve_limited(goal, b, allow_up, 2_000_000)
}
fn solve_limited(goal: Goal, b: Board, allow_up: bool, limit: usize) -> Option<SnakeProof> {
    if !allow_up && closed_delivery_column(goal, b) {
        return None;
    }
    if !allow_up && b.empty_count() >= 2 {
        let pass1 = (limit / 4).min(60_000);
        if pass1 >= 512
            && let Some(found) = solve_limited_inner(goal, b, allow_up, pass1, true)
        {
            return Some(found);
        }
    }
    solve_limited_inner(goal, b, allow_up, limit, false)
}
fn solve_limited_inner(
    goal: Goal,
    b: Board,
    allow_up: bool,
    limit: usize,
    twos_only: bool,
) -> Option<SnakeProof> {
    let mut arena = vec![State {
        board: b,
        goal,
        parent: None,
        choice: None,
        rank: rank(goal, b),
    }];
    let mut layer = vec![0];
    let mut seen = [(b, goal.tracked)]
        .into_iter()
        .collect::<rustc_hash::FxHashSet<_>>();
    let exponents: &[u8] = if twos_only { &[1] } else { &[1, 2] };
    let mut expanded = 0;
    for _ in 0..128 {
        let mut next = rustc_hash::FxHashMap::<(Board, u16), State>::default();
        for index in layer {
            let state = &arena[index];
            for direction in Direction::ALL {
                if !allow_up && direction == Direction::Up {
                    continue;
                }
                let Some((next_goal, slid)) = state.goal.route_move(state.board, direction) else {
                    continue;
                };
                for cell in 0..16 {
                    if slid.0[cell] != 0 || goal.prefix & (1 << cell) != 0 {
                        continue;
                    }
                    for &exponent in exponents {
                        expanded += 1;
                        if expanded > limit {
                            return None;
                        }
                        let mut after = slid;
                        after.0[cell] = exponent;
                        if !next_goal.route_preserves(after)
                            || seen.contains(&(after, next_goal.tracked))
                        {
                            continue;
                        }
                        let choice = Choice {
                            direction,
                            cell,
                            exponent,
                        };
                        if next_goal.route_completed(after) {
                            let mut steps = vec![PairStep {
                                before: state.board,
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
                            return Some(proof(goal, expanded, steps));
                        }
                        let rank = rank(next_goal, after);
                        next.entry((after, next_goal.tracked)).or_insert(State {
                            board: after,
                            goal: next_goal,
                            parent: Some(index),
                            choice: Some(choice),
                            rank,
                        });
                    }
                }
            }
        }
        let mut next: Vec<_> = next.into_values().collect();
        retain_best_by(&mut next, 512, |a, b| {
            b.rank
                .cmp(&a.rank)
                .then_with(|| a.board.0.cmp(&b.board.0))
                .then_with(|| a.goal.tracked.cmp(&b.goal.tracked))
        });

        layer = Vec::new();
        for state in next {
            seen.insert((state.board, state.goal.tracked));
            layer.push(arena.len());
            arena.push(state);
        }
        if layer.is_empty() {
            break;
        }
    }
    None // bounded search failure is NOT a proof of impossibility
}

// Exact local impossibility for D/L/R, not a heuristic budget shortcut.
// Three other cells of each lower row are fixed and occupied. A horizontal
// swipe conserves that row's mass, so its sole unfixed cell cannot change.
// DOWN leaves the smaller original tile at the bottom and can only increase
// the larger tile immediately above it. The original therefore cannot merge
// or leave its cell. UP is needed to rearrange this corridor.
fn closed_delivery_column(goal: Goal, b: Board) -> bool {
    let i = goal.recipient;
    if i < 12 || goal.tracked != 1 << i || b.0[i] != goal.target || b.0[i - 4] <= b.0[i] {
        return false;
    }
    let other_bottom = 0xf000 ^ (1 << i);
    let other_above = 0x0f00 ^ (1 << (i - 4));
    let fixed = other_bottom | other_above;
    goal.prefix & fixed == fixed && (0..16).all(|cell| fixed & (1 << cell) == 0 || b.0[cell] != 0)
}

pub fn prepare_snake(b: Board) -> Option<SnakeProof> {
    let goal = Goal::route_goal(b)?;
    solve(goal, b, false).or_else(|| solve(goal, b, true))
}

#[cfg(feature = "spawn-audit")]
pub(in crate::apex) fn audit_memos() -> Vec<crate::apex::audit::Restore> {
    vec![crate::apex::audit::snapshot(&ROUTES)]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bottom_right_route_is_exactly_the_users_numbered_diagram() {
        let route = SnakeRoute::for_recipient(15);
        assert_eq!(
            route.path().collect::<Vec<_>>(),
            [15, 11, 7, 6, 5, 4, 0, 1, 2, 3]
        );
        assert_eq!(route.work, 0x88ff);
        assert_eq!(!route.work, 0x7700);
    }
    #[test]
    fn a_closed_column_skips_only_the_impossible_dlr_search() {
        let b = Board::from_values([
            2, 0, 2, 0, 16, 4, 4, 2, 32, 256, 32, 512, 32768, 8192, 4096, 256,
        ])
        .unwrap();
        let goal = Goal::route_goal(b).unwrap();
        assert_eq!(goal.recipient, 15);
        assert!(closed_delivery_column(goal, b));
        // Verify the inductive invariant on actual legal successors.
        let mut layer = vec![b];
        for _ in 0..4 {
            let mut next = HashSet::new();
            for before in layer {
                for d in [Direction::Down, Direction::Left, Direction::Right] {
                    if let Some((g, slid)) = goal.route_move(before, d) {
                        assert_eq!(slid.0[15], b.0[15]);
                        assert!(slid.0[11] >= b.0[11]);
                        assert_eq!(g.tracked, goal.tracked);
                        for cell in 0..16 {
                            if slid.0[cell] != 0 || goal.prefix & (1 << cell) != 0 {
                                continue;
                            }
                            for e in [1, 2] {
                                let mut after = slid;
                                after.0[cell] = e;
                                next.insert(after);
                            }
                        }
                    }
                }
            }
            layer = next.into_iter().take(512).collect();
        }
        let mut open = goal;
        open.prefix &= !(1 << 10);
        assert!(!closed_delivery_column(open, b));
        let mut matched = b;
        matched.0[11] = b.0[15];
        assert!(!closed_delivery_column(goal, matched));
        let mut grown = b;
        grown.0[15] += 1;
        assert!(!closed_delivery_column(goal, grown));
    }
    #[test]
    fn a_prepared_main_pair_is_used_instead_of_rebuilding_it_from_spawns() {
        let b = Board::from_values([
            2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1024, 1024, 32768, 8192, 4096, 2048,
        ])
        .unwrap();
        let proof = prepare_snake(b).unwrap();
        assert_eq!(proof.recipient, 11);
        assert_eq!(proof.steps.len(), 1);
        assert_eq!(proof.steps[0].choice.direction, Direction::Right);
        assert_eq!(proof.steps[0].after.values()[11], 2048);
        assert_eq!(proof.steps[0].after.0[12..], b.0[12..]);
    }
    #[test]
    fn priority_is_primary_order_at_every_position_not_largest_helper() {
        for position in 1..14 {
            let mut values = [0; 16];
            for (p, &i) in SNAKE.iter().take(position).enumerate() {
                values[i] = 1 << (22 - p);
            }
            values[SNAKE[position]] = 4;
            values[SNAKE[position + 1]] = 256;
            let goal = Goal::route_goal(Board::from_values(values).unwrap()).unwrap();
            assert_eq!(goal.recipient, SNAKE[position]);
        }
    }
    #[test]
    fn physical_delivery_and_immutable_x_work_in_every_snake_position() {
        for (position, &recipient) in SNAKE.iter().take(15).enumerate() {
            let route = SnakeRoute::for_recipient(recipient);
            let mut values = [0; 16];
            for (p, &i) in SNAKE.iter().take(position).enumerate() {
                values[i] = 1 << (22 - p);
            }
            values[recipient] = match position {
                0 => 16,
                // A 2-3-cell tail needs a ready parent: an unrelated tiny
                // pair can consume all remaining preparation space.
                13 => 512,
                14 => 256,
                _ => 4,
            };
            values[route.cells[1] as usize] = values[recipient];
            let b = Board::from_values(values).unwrap();
            let proof = prepare_snake(b).unwrap_or_else(|| panic!("position {position}"));
            assert_eq!(proof.recipient, recipient);
            assert_eq!(proof.steps.len(), 1);
            let step = &proof.steps[0];
            let goal = Goal::route_goal(b).unwrap();
            let (next, slid) = goal.route_move(b, step.choice.direction).unwrap();
            assert!(next.route_preserves(slid));
            assert!(next.route_completed(step.after));
            assert_eq!(step.after.values()[recipient], values[recipient] * 2);
        }
    }
    #[test]
    fn x_including_empty_x_is_immutable_and_original_tile_must_contribute() {
        let b = Board::from_values([2, 0, 2, 4, 0, 64, 8, 2, 8, 4, 256, 16, 32768, 8192, 4096, 4])
            .unwrap();
        let goal = Goal::route_goal(b).unwrap();
        for i in [8, 9, 10, 12, 13, 14] {
            let mut moved = b;
            moved.0[i] = 0;
            assert!(!goal.route_preserves(moved));
        }
        let mut fake = b;
        fake.0[15] += 1;
        let mut displaced = goal;
        displaced.tracked = 1 << 11;
        assert!(!displaced.route_completed(fake));
        let mut empty = goal;
        empty.baseline.0[9] = 0;
        let mut changed = empty.baseline;
        changed.0[9] = 1;
        assert!(!empty.route_preserves(changed));
    }
    #[test]
    fn complete_physical_pair_preserves_all_x_on_every_swipe_and_spawn() {
        let b = Board::from_values([2, 0, 2, 4, 0, 64, 8, 2, 8, 4, 256, 4, 32768, 8192, 4096, 4])
            .unwrap();
        let route = prepare_snake(b).unwrap();
        assert_eq!(route.recipient, 15);
        let mut goal = Goal::route_goal(b).unwrap();
        let mut current = b;
        for step in route.steps {
            assert_eq!(step.before, current);
            let (next, mut slid) = goal.route_move(current, step.choice.direction).unwrap();
            assert_eq!(slid.0[step.choice.cell], 0);
            slid.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(slid, step.after);
            assert!(next.route_preserves(slid));
            goal = next;
            current = slid;
        }
        assert!(goal.route_completed(current));
        assert_eq!(current.values()[15], 8);
    }
    #[test]
    fn screenshot_repair_uses_real_rng_and_only_single_move_undo() {
        for small in [2, 4, 8] {
            let initial = Board::from_values([
                2, 0, 2, 4, 0, 64, 8, 2, 8, 4, 256, 16, 32768, 8192, 4096, small,
            ])
            .unwrap();
            let root = Goal::route_goal(initial).unwrap();
            for seed in [7, 731, 1945] {
                let mut game = crate::Game::new(seed);
                game.board = initial;
                let mut bot = Controller::until_game_over();
                bot.window_goal = Some(root); // Archived single-pair certificate.
                let mut tracked = root.tracked;
                let mut undo_tag = tracked;
                let mut done = false;
                for _ in 0..5_000 {
                    let action = bot.decide(game.board, game.can_undo(), true);
                    let mut observed = root;
                    observed.tracked = tracked;
                    if bot.completed.is_some() && observed.route_completed(game.board) {
                        assert_eq!(game.board.values()[15], small * 2);
                        done = true;
                        break;
                    }
                    match action {
                        Action::Move(d) => {
                            let pending = bot.pending.unwrap();
                            let goal = pending.window_goal.expect("strict route must persist");
                            assert_eq!(goal.route, root.route);
                            assert_eq!(goal.tracked, tracked);
                            undo_tag = tracked;
                            tracked = game.board.slide_tracking(d, tracked).unwrap().2;
                            assert!(game.play(d));
                        }
                        Action::Undo => {
                            assert!(game.undo());
                            tracked = undo_tag;
                        }
                        Action::Stop => panic!("seed {seed}: {:?}", bot.status),
                    }
                    for i in 0..16 {
                        if root.prefix & (1 << i) != 0 {
                            assert_eq!(game.board.0[i], initial.0[i]);
                        }
                    }
                }
                assert!(done, "seed {seed} did not finish original tile {small}");
            }
        }
    }
}
