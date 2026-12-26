//! Cooperative spawn planning, executed using single-move Undo rejection sampling.
//! The planner sees the board only; it never sees or rewinds the RNG.
use crate::{Action, Board, Direction};
use serde::{Deserialize, Serialize};
#[cfg(feature = "solver-profile")]
pub mod profiling;
#[cfg(feature = "solver-profile")]
macro_rules! profile_scope {
    ($name:expr) => {
        let _solver_profile_scope = crate::apex::profiling::enter($name);
    };
}
#[cfg(not(feature = "solver-profile"))]
macro_rules! profile_scope {
    ($name:expr) => {};
}
#[cfg(feature = "spawn-audit")]
pub mod audit;
mod strategy;
pub use strategy::{StrategyActivity, StrategyInfo};
mod finish;
mod main_delivery;
mod mobility;
mod prevention;
mod recovery;
mod roomy;
mod row_carry;
mod sealed;
#[cfg(test)]
mod spawn_flex_tests;
mod survival;
mod tail_finish;
mod two_row;
pub use two_row::{AuxiliaryDirection, AuxiliaryTrial};
pub use two_row::{DeliveryProof, DeliveryTracker, prepare_delivery};
pub use two_row::{
    PairProof, PairStep, SnakeProof, SnakeRoute, prepare_blocker, prepare_chain, prepare_gap,
    prepare_pair, prepare_secondary, prepare_snake, prepare_tail,
};
pub use two_row::{PreparationProof, prepare_next_pair};
const SNAKE: [usize; 16] = [12, 13, 14, 15, 11, 10, 9, 8, 4, 5, 6, 7, 3, 2, 1, 0];
// Heuristic allowance for a temporary small-tile repair, in evaluate() units.
// This is a quality filter, not a proof of eventual survival or RNG odds.
const PLAN_VALUE_MARGIN: f64 = 4096.0;

/// Keep the same ordered prefix as a full sort. Callers supply a total order
/// including the unique state key, so equal heuristic scores stay deterministic.
fn retain_best_by<T>(
    items: &mut Vec<T>,
    limit: usize,
    mut compare: impl FnMut(&T, &T) -> std::cmp::Ordering,
) {
    if limit == 0 {
        items.clear();
        return;
    }
    if items.len() > limit {
        items.select_nth_unstable_by(limit, &mut compare);
        items.truncate(limit);
    }
    items.sort_unstable_by(compare);
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub direction: Direction,
    pub cell: usize,
    pub exponent: u8,
}

/// Exhaustive one-Undo escape certificate. Counts direction/cell/2-or-4 triples.
/// A surviving outcome has at least one subsequent legal swipe; it is not a
/// guarantee of winning or of a nonzero chance under a particular game's RNG.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct EscapeReport {
    pub before: Board,
    pub legal_directions: u8,
    pub outcomes: u16,
    pub surviving_outcomes: u16,
    pub best: Option<Choice>,
}
pub fn analyze_escape(before: Board) -> EscapeReport {
    let mut report = EscapeReport {
        before,
        legal_directions: 0,
        outcomes: 0,
        surviving_outcomes: 0,
        best: None,
    };
    let mut best_value = f64::NEG_INFINITY;
    for direction in Direction::ALL {
        let Some((slid, _)) = before.slide(direction) else {
            continue;
        };
        report.legal_directions += 1;
        for cell in 0..16 {
            if slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                report.outcomes += 1;
                let mut after = slid;
                after.0[cell] = exponent;
                // This is the complete rules check, with no strategy filters,
                // beam pruning, node budget, or sampled spawn positions.
                if after.is_over() {
                    continue;
                }
                report.surviving_outcomes += 1;
                let value = evaluate(after);
                if value > best_value {
                    best_value = value;
                    report.best = Some(Choice {
                        direction,
                        cell,
                        exponent,
                    });
                }
            }
        }
    }
    report
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct RetryPrefix {
    pub direction: Direction,
    pub count: u32,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct CompletedTurn {
    pub before: Board,
    pub choice: Choice,
    pub after: Board,
    pub rerolls: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_prefix: Option<RetryPrefix>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Planning,
    Moving,
    Restoring,
    Complete,
    UndoDisabled,
    RetryLimit,
    InvalidSpawn,
    InvalidRestoration,
    NoPlan,
    GameOver,
    NoEscape,
}

#[derive(Clone, Copy, Debug)]
struct Pending {
    peak_origin: Option<Board>,
    window_goal: Option<two_row::Goal>,
    row_goal: Option<row_carry::Goal>,
    before: Board,
    slid: Board,
    wanted: Board,
    choice: Choice,
    rerolls: u32,
    restoring: bool,
    continuation: Option<Choice>,
    repair: Option<Repair>,
    rescue: bool,
    retry_prefix: Option<RetryPrefix>,
}

/// Carries exactly one outstanding move. No access to Game, history, or RNG.
#[derive(Clone, Debug)]
pub struct Controller {
    main_delivery: Option<main_delivery::Plan>,
    mdp_tail: Option<[u16; 2]>,
    peak_origin: Option<Board>,
    window_goal: Option<two_row::Goal>,
    pub width: usize,
    pub depth: usize,
    pub retry_limit: u32,
    pub status: Status,
    pub completed: Option<CompletedTurn>,
    /// None continues until no legal moves remain.
    pub stop_at: Option<u32>,
    pub escape_report: Option<EscapeReport>,
    pending: Option<Pending>,
    branches: Vec<Branch>,
    branches_partial: bool,
    assembly: Option<Assembly>,
}
impl Default for Controller {
    fn default() -> Self {
        Self {
            main_delivery: None,
            mdp_tail: None,
            peak_origin: None,
            window_goal: None,
            width: 128,
            depth: 3,
            retry_limit: 4096,
            status: Status::Planning,
            completed: None,
            stop_at: Some(131072),
            escape_report: None,
            pending: None,
            branches: Vec::new(),
            branches_partial: false,
            assembly: None,
        }
    }
}
impl Controller {
    /// The host confirmed a Game Over overlay that hides the tiles. Analyze
    /// our known preceding board; never invent an unreadable spawn position.
    pub fn recover_terminal_overlay(&mut self, can_undo: bool, allow_undo: bool) -> Action {
        self.completed = None;
        let Some(p) = self.pending.take() else {
            self.status = Status::GameOver;
            self.escape_report = None;
            return Action::Stop;
        };
        if p.restoring {
            self.pending = Some(p);
            self.status = Status::InvalidRestoration;
            return Action::Stop;
        }
        self.recover_terminal(p.before, p.rerolls, can_undo, allow_undo, Some(p), false)
    }
    pub fn until_game_over() -> Self {
        Self {
            stop_at: None,
            ..Self::default()
        }
    }
    pub fn with_search(width: usize, depth: usize) -> Self {
        Self {
            width,
            depth,
            ..Self::default()
        }
    }
    pub fn reset(&mut self) {
        self.main_delivery = None;
        self.mdp_tail = None;
        self.peak_origin = None;
        self.window_goal = None;
        self.pending = None;
        self.branches.clear();
        self.branches_partial = false;
        self.completed = None;
        self.status = Status::Planning;
        self.escape_report = None;
        self.assembly = None;
    }
    pub fn retry_count(&self) -> u32 {
        self.pending.map_or(0, |p| p.rerolls)
    }
    pub fn wanted(&self) -> Option<Choice> {
        self.pending.map(|p| p.choice)
    }
    /// The only hidden cell a phone may read separately under Game Over.
    /// All other cells are determined by our own last validated swipe.
    pub fn terminal_finish_cell(&self) -> Option<usize> {
        let p = self.pending?;
        if p.restoring || p.slid.empty_count() != 1 {
            return None;
        }
        finish::choice(p.before, Some(p.choice.direction))?;
        if analyze_escape(p.before).best.is_some() {
            return None;
        }
        (0..16).find(|&cell| p.slid.0[cell] == 0)
    }
    pub fn repair_target(&self) -> Option<(usize, u32)> {
        self.pending
            .and_then(|p| p.repair)
            .map(|r| (r.cell, 1u32 << r.goal))
    }
    pub fn plans(&self) -> Vec<PlanOption> {
        if let Some(accepted) = self.mdp_tail
            && let Some(p) = self.pending
        {
            let mut out = Vec::new();
            for cell in 0..16 {
                for exponent in [1u8, 2u8] {
                    if accepted[(exponent - 1) as usize] & (1u16 << cell) != 0 {
                        out.push(PlanOption {
                            cell,
                            tile: 1u32 << exponent,
                            next_action: p.choice.direction,
                            merge_target: None,
                        });
                    }
                }
            }
            return out;
        }
        if let Some(plan) = &self.main_delivery {
            return main_delivery::options(plan, self.pending);
        }
        let owned;
        let branches = if !self.branches.is_empty() {
            &self.branches
        } else if let Some(p) = self.pending.filter(|p| !p.restoring) {
            let mut list = prepare_assembly_branches(p, self.width, self.depth, self.assembly);
            list.retain(|b| accepts_branch(p, b));
            sealed::filter(p, &mut list);
            owned = list;
            &owned
        } else {
            &self.branches
        };
        branches
            .iter()
            .map(|b| PlanOption {
                cell: b.spawn.cell,
                tile: 1u32 << b.spawn.exponent,
                next_action: b.next.choice.direction,
                merge_target: b
                    .delivery
                    .as_ref()
                    .map(|p| 1u32 << p.target)
                    .or_else(|| b.repair.map(|r| 1u32 << r.goal)),
            })
            .collect()
    }
    pub fn decide(&mut self, board: Board, can_undo: bool, allow_undo: bool) -> Action {
        self.decide_inner(board, can_undo, allow_undo, None)
    }
    /// A host with a saved game can supply its single known Undo position,
    /// including after reopening an already terminal game.
    pub fn decide_with_undo(
        &mut self,
        board: Board,
        undo_before: Option<Board>,
        allow_undo: bool,
    ) -> Action {
        self.decide_inner(board, undo_before.is_some(), allow_undo, undo_before)
    }
    fn recover_terminal(
        &mut self,
        before: Board,
        attempts: u32,
        can_undo: bool,
        allow_undo: bool,
        previous: Option<Pending>,
        allow_finish: bool,
    ) -> Action {
        self.branches.clear();
        self.branches_partial = false;
        self.mdp_tail = None;
        self.peak_origin = None;
        let report = self
            .escape_report
            .filter(|r| r.before == before)
            .unwrap_or_else(|| analyze_escape(before));
        self.escape_report = Some(report);
        let finishing = allow_finish && report.best.is_none();
        let Some(mut choice) = report.best.or_else(|| {
            allow_finish
                .then(|| finish::choice(before, previous.map(|p| p.choice.direction)))
                .flatten()
        }) else {
            self.status = Status::NoEscape;
            return Action::Stop;
        };
        if !can_undo || !allow_undo {
            if finishing {
                self.pending = previous;
            }
            self.status = Status::UndoDisabled;
            return Action::Stop;
        }
        if attempts >= self.retry_limit {
            if finishing {
                self.pending = previous;
            }
            self.status = Status::RetryLimit;
            return Action::Stop;
        }
        if !finishing
            && let Some(mut p) = previous
            && (self.main_delivery.is_some()
                || p.window_goal.is_some()
                || p.peak_origin.is_some()
                || (recovery::cramped(before) && recovery::accepts(before, p.choice)))
        {
            p.rerolls = attempts + 1;
            p.restoring = true;
            self.pending = Some(p);
            if self.main_delivery.is_none() {
                self.branches = prepare_branches(p, self.width, self.depth);
                self.branches_partial = false;
            }
            self.status = Status::Restoring;
            return Action::Undo;
        }
        if !finishing
            && recovery::cramped(before)
            && let Some(plan) = previous
                .and_then(|p| recovery::choose(before, Some(p.choice.direction)))
                .or_else(|| recovery::choose(before, None))
        {
            choice = plan.choice;
        }
        let slid = before.slide(choice.direction).unwrap().0;
        let mut wanted = slid;
        wanted.0[choice.cell] = choice.exponent;
        self.pending = Some(Pending {
            peak_origin: None,
            before,
            slid,
            wanted,
            choice,
            rerolls: attempts + 1,
            restoring: true,
            continuation: None,
            repair: None,
            rescue: true,
            row_goal: None,
            window_goal: None,
            retry_prefix: previous.and_then(|p| {
                p.retry_prefix.or_else(|| {
                    (p.choice.direction != choice.direction).then_some(RetryPrefix {
                        direction: p.choice.direction,
                        count: attempts + 1,
                    })
                })
            }),
        });
        if finishing {
            self.main_delivery = None;
            self.window_goal = None;
            self.assembly = None;
        } else {
            self.branches = prepare_branches(self.pending.unwrap(), self.width, self.depth);
            self.branches_partial = false;
        }
        self.status = Status::Restoring;
        Action::Undo
    }
    fn decide_inner(
        &mut self,
        board: Board,
        can_undo: bool,
        allow_undo: bool,
        undo_before: Option<Board>,
    ) -> Action {
        profile_scope!("decide");
        self.completed = None;
        if let Some(action) = main_delivery::drive(self, board, can_undo, allow_undo) {
            return action;
        }
        let mut forced = None;
        let mut roomy_followup = None;
        let mut repair = None;
        let mut short_followup = false;
        let mut completed_window = false;
        let mut completed_route = false;
        if let Some(mut p) = self.pending.take() {
            if p.restoring {
                if board != p.before {
                    self.status = Status::InvalidRestoration;
                    return Action::Stop;
                }
                p.restoring = false;
                self.pending = Some(p);
                self.status = Status::Moving;
                return Action::Move(p.choice.direction);
            }
            if !board.is_spawn_of(p.slid) {
                self.status = Status::InvalidSpawn;
                return Action::Stop;
            }
            if let Some(accepted) = self.mdp_tail {
                let cell = (0..16).find(|&i| board.0[i] != p.slid.0[i]).unwrap();
                let exp = board.0[cell];
                if accepted[(exp - 1) as usize] & (1u16 << cell) != 0 {
                    self.mdp_tail = None;
                    self.completed = Some(CompletedTurn {
                        before: p.before,
                        choice: Choice {
                            direction: p.choice.direction,
                            cell,
                            exponent: exp,
                        },
                        after: board,
                        rerolls: p.rerolls,
                        retry_prefix: p.retry_prefix,
                    });
                    #[cfg(feature = "spawn-audit")]
                    if audit::observation_only() {
                        return Action::Stop;
                    }
                    if finish::ideal(board) && board.is_over() {
                        self.status = Status::Complete;
                        return Action::Stop;
                    }
                } else {
                    if !can_undo || !allow_undo {
                        self.pending = Some(p);
                        self.status = Status::UndoDisabled;
                        return Action::Stop;
                    }
                    if p.rerolls >= self.retry_limit {
                        self.pending = Some(p);
                        self.status = Status::RetryLimit;
                        return Action::Stop;
                    }
                    p.rerolls += 1;
                    p.restoring = true;
                    self.pending = Some(p);
                    self.status = Status::Restoring;
                    return Action::Undo;
                }
            } else if board.is_over() {
                let action = if finish::completed(board, p.before) {
                    self.escape_report = Some(analyze_escape(p.before));
                    self.status = Status::Complete;
                    Action::Stop
                } else {
                    self.recover_terminal(p.before, p.rerolls, can_undo, allow_undo, Some(p), true)
                };
                if matches!(self.status, Status::NoEscape | Status::Complete) {
                    let cell = (0..16).find(|&i| board.0[i] != p.slid.0[i]).unwrap();
                    self.completed = Some(CompletedTurn {
                        before: p.before,
                        choice: Choice {
                            direction: p.choice.direction,
                            cell,
                            exponent: board.0[cell],
                        },
                        after: board,
                        rerolls: p.rerolls,
                        retry_prefix: p.retry_prefix,
                    });
                }
                return action;
            } else {
                // Fast lazy evaluation: when p.window_goal is active and p.slid has >= 3 empties
                // (so sealed::filter & survival::filter are no-ops), evaluate ONLY the 1 observed spawn!
                let matched = if let Some(goal) = p.window_goal
                    && p.slid.empty_count() >= 3
                    && self.branches.is_empty()
                {
                    goal.branch(p, board, true).filter(|b| accepts_branch(p, b))
                } else if p.window_goal.is_none()
                    && p.row_goal.is_none()
                    && p.slid.empty_count() > 3
                    && !recovery::cramped(p.before)
                    && self.branches.is_empty()
                    && prevention::accepts(p, board)
                    && let Some(next) = roomy::continuation(p, board)
                {
                    let cell = (0..16).find(|&i| board.0[i] != p.slid.0[i]).unwrap();
                    Some(Branch {
                        board,
                        spawn: Choice {
                            direction: p.choice.direction,
                            cell,
                            exponent: board.0[cell],
                        },
                        next,
                        repair: None,
                        refine: false,
                        window_goal: None,
                        delivery: None,
                    })
                } else {
                    if self.branches.is_empty()
                        || (self.branches_partial
                            && !self.branches.iter().any(|branch| branch.board == board))
                    {
                        self.branches =
                            prepare_assembly_branches(p, self.width, self.depth, self.assembly);
                        self.branches_partial = false;
                    }
                    if let Some(goal) = p.window_goal
                        && !self.branches.iter().any(|branch| branch.board == board)
                        && let Some(branch) = goal.branch(p, board, true)
                    {
                        self.branches.push(branch);
                    }
                    if !self.branches.iter().any(|branch| branch.board == board)
                        && let Some(branch) = row_delivery_branch(p, board, self.width, self.depth)
                    {
                        self.branches.push(branch);
                    }
                    self.branches.retain(|b| accepts_branch(p, b));
                    sealed::filter(p, &mut self.branches);
                    self.branches.iter().find(|b| b.board == board).cloned()
                };
                if let Some(branch) = matched {
                    if let Some(route) = branch.delivery {
                        let cell = (0..16).find(|&i| board.0[i] != p.slid.0[i]).unwrap();
                        let turn = CompletedTurn {
                            before: p.before,
                            after: board,
                            choice: Choice {
                                direction: p.choice.direction,
                                cell,
                                exponent: board.0[cell],
                            },
                            rerolls: p.rerolls,
                            retry_prefix: p.retry_prefix,
                        };
                        #[cfg(feature = "spawn-audit")]
                        if audit::observation_only() {
                            self.completed = Some(turn);
                            return Action::Stop;
                        }
                        self.window_goal = None;
                        self.peak_origin = p
                            .peak_origin
                            .filter(|&origin| !prevention::settled(origin, board));
                        self.assembly = None;
                        self.branches.clear();
                        self.main_delivery = Some(route);
                        let action = main_delivery::drive(self, board, can_undo, allow_undo)
                            .unwrap_or_else(|| self.decide_inner(board, false, allow_undo, None));
                        self.completed = Some(turn);
                        return action;
                    }
                    let observed_goal = branch.window_goal.or(p.window_goal);
                    completed_window = observed_goal.is_some_and(|goal| goal.completed(board));
                    self.peak_origin = p
                        .peak_origin
                        .filter(|&origin| !prevention::settled(origin, board))
                        .or_else(|| {
                            observed_goal
                                .filter(|_| completed_window)
                                .and_then(|goal| goal.completion_peak_origin(board))
                        });
                    completed_route =
                        completed_window && observed_goal.is_some_and(|goal| goal.is_route());
                    if observed_goal.is_some_and(|goal| goal.is_route()) {
                        self.window_goal = observed_goal.filter(|_| !completed_window);
                    }
                    short_followup = !branch.refine
                        && branch.next.choice.direction == p.choice.direction
                        && p.window_goal.is_none();
                    let cell = (0..16).find(|&i| board.0[i] != p.slid.0[i]).unwrap();
                    let actual = Choice {
                        direction: p.choice.direction,
                        cell,
                        exponent: board.0[cell],
                    };
                    self.completed = Some(CompletedTurn {
                        before: p.before,
                        choice: actual,
                        after: board,
                        rerolls: p.rerolls,
                        retry_prefix: p.retry_prefix,
                    });
                    #[cfg(feature = "spawn-audit")]
                    if audit::observation_only() {
                        return Action::Stop;
                    }
                    repair = branch.repair;
                    // Use the same horizon for actual observations. A local route
                    // keeps its first swipe AND spawn target while the remaining
                    // horizon is refined; changing that target breaks the route.
                    forced = if self.peak_origin.is_some() {
                        Some(branch.next)
                    } else if branch.refine {
                        policy(board, self.width, self.depth).or(Some(branch.next))
                    } else {
                        policy_for_choice(board, branch.next.choice, self.width, self.depth)
                            .or(Some(branch.next))
                    };
                    if let Some(next) = roomy::continuation(p, board) {
                        // This is an ordinary turn with a witnessed productive
                        // continuation, not an already owned delivery contract.
                        // Execute that witness instead of replacing it with a
                        // newly proposed route or an unrelated emergency UP.
                        self.window_goal = None;
                        self.peak_origin = None;
                        repair = None;
                        short_followup = true;
                        roomy_followup = Some(next);
                        forced = Some(next);
                    }
                    self.branches.clear();
                } else {
                    if !can_undo || !allow_undo {
                        self.status = Status::UndoDisabled;
                        return Action::Stop;
                    }
                    if p.rerolls >= self.retry_limit {
                        self.status = Status::RetryLimit;
                        return Action::Stop;
                    }
                    p.rerolls += 1;
                    p.restoring = true;
                    self.pending = Some(p);
                    self.status = Status::Restoring;
                    return Action::Undo;
                }
            }
        }
        if self
            .stop_at
            .is_some_and(|target| board.max_tile() >= target)
        {
            self.status = Status::Complete;
            return Action::Stop;
        }
        if board.is_over() {
            if let Some(before) = undo_before {
                if !Direction::ALL.into_iter().any(|d| {
                    before
                        .slide(d)
                        .is_some_and(|(slid, _)| board.is_spawn_of(slid))
                }) {
                    self.status = Status::InvalidSpawn;
                    self.escape_report = None;
                    return Action::Stop;
                }
                if finish::completed(board, before) {
                    self.escape_report = Some(analyze_escape(before));
                    self.status = Status::Complete;
                    return Action::Stop;
                }
                return self.recover_terminal(before, 0, can_undo, allow_undo, None, true);
            }
            self.status = Status::GameOver;
            self.escape_report = None;
            return Action::Stop;
        }
        if let Some((dir, accepted, choice)) = tail_finish::mdp_decide(board) {
            let slid = board.slide(dir).unwrap().0;
            let mut wanted = slid;
            wanted.0[choice.cell] = choice.exponent;
            self.main_delivery = None;
            self.window_goal = None;
            self.peak_origin = None;
            self.branches.clear();
            self.assembly = None;
            self.escape_report = None;
            self.mdp_tail = Some(accepted);
            self.pending = Some(Pending {
                peak_origin: None,
                before: board,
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
            });
            self.status = Status::Moving;
            return Action::Move(dir);
        }
        if let Some(plan) = tail_finish::choose(board) {
            self.main_delivery = Some(plan);
            self.window_goal = None;
            self.peak_origin = None;
            self.branches.clear();
            self.assembly = None;
            return main_delivery::drive(self, board, can_undo, allow_undo).unwrap();
        }
        if self
            .window_goal
            .is_none_or(|goal| !goal.valid(board) || goal.completed(board))
            && let Some(plan) = main_delivery::choose_with_construction(board)
        {
            self.main_delivery = Some(plan);
            self.window_goal = None;
            self.peak_origin = None;
            self.branches.clear();
            self.assembly = None;
            return main_delivery::drive(self, board, can_undo, allow_undo).unwrap();
        }
        self.assembly = self
            .assembly
            .filter(|goal| goal.valid(board))
            .or_else(|| Assembly::new(board));
        let assembly_policy = self
            .assembly
            .and_then(|goal| goal.policy(board, self.width, self.depth, None));
        let mut row_goal = None;
        let mut window_goal = None;
        let peak_finish = self
            .peak_origin
            .and_then(|origin| prevention::finish(board, origin));
        let finishing_peak = peak_finish.is_some();
        let policy = roomy_followup
            .or(peak_finish)
            .inspect(|_| {
                self.window_goal = None;
                repair = None;
            })
            .or_else(|| {
                self.window_goal
                    .filter(|goal| goal.is_route() && goal.valid(board))
                    .and_then(|goal| {
                        let plan = goal.policy(board, true)?;
                        window_goal = Some(goal);
                        repair = None;
                        Some(plan)
                    })
            })
            .or_else(|| corner_recovery_policy(board, self.width, self.depth))
            .or_else(|| {
                self.window_goal
                    .filter(|goal| goal.is_tail() && goal.valid(board))?;
                let plan = horizontal_carry_policy(board)?;
                let after = board.slide(plan.choice.direction)?.0;
                (after.0[14] > board.0[14]).then_some(plan)
            })
            .or_else(|| {
                let goal = self
                    .window_goal
                    .filter(|goal| goal.is_gap() && goal.valid(board))?;
                let plan = goal.policy(board, true)?;
                window_goal = Some(goal);
                repair = None;
                Some(plan)
            })
            .or_else(|| bottom_prefix_repair_policy(board))
            .or_else(|| {
                (!short_followup && (!completed_window || completed_route))
                    .then(|| bottom_join_policy(board, self.width, self.depth))
                    .flatten()
            })
            .or_else(|| {
                if repair.is_some()
                    || horizontal_carry_policy(board).is_some()
                    || small_tail_merge_policy(board).is_some()
                {
                    return None;
                }
                prevention::ready_main(board)
            })
            .or_else(|| {
                if short_followup || (completed_window && !completed_route) || repair.is_some() {
                    return None;
                }
                if self.window_goal.is_some_and(|goal| goal.valid(board)) {
                    return None;
                }
                // Complete short main deliveries keep their existing priority;
                // optimistic capacity alone does not suppress the earlier tile.
                if horizontal_carry_policy(board).is_some()
                    || small_tail_merge_policy(board).is_some()
                {
                    return None;
                }
                let (goal, plan) = two_row::Goal::choose_route(board)?;
                self.window_goal = Some(goal);
                window_goal = Some(goal);
                repair = None;
                Some(plan)
            })
            .or_else(|| {
                if short_followup
                    || completed_window
                    || repair.is_some()
                    || self.window_goal.is_some_and(|goal| goal.valid(board))
                    || horizontal_carry_policy(board).is_some()
                    || small_tail_merge_policy(board).is_some()
                {
                    return None;
                }
                let (goal, plan) = two_row::Goal::choose_preparation(board)?;
                self.window_goal = Some(goal);
                window_goal = Some(goal);
                repair = None;
                Some(plan)
            })
            .or_else(|| {
                if short_followup || completed_window || repair.is_some() {
                    return None;
                }
                let (goal, plan) = two_row::Goal::choose_gap(board)?;
                self.window_goal = Some(goal);
                window_goal = Some(goal);
                repair = None;
                Some(plan)
            })
            .or_else(|| horizontal_carry_policy(board))
            .or_else(|| {
                let active = self.window_goal.filter(|goal| goal.valid(board));
                let selected = active
                    .filter(|goal| goal.is_secondary())
                    .and_then(|goal| goal.policy(board, true).map(|plan| (goal, plan)))
                    .or_else(|| {
                        if active.is_some() || short_followup || completed_window {
                            return None;
                        }
                        let ready_inner = self
                            .assembly
                            .filter(|goal| goal.valid(board))
                            .is_some_and(|goal| {
                                goal.areas(board)
                                    .iter()
                                    .skip(1)
                                    .any(|area| area.delivery_policy(board).is_some())
                            });
                        if ready_inner {
                            None
                        } else {
                            two_row::Goal::choose_secondary(board)
                        }
                    });
                selected.map(|(goal, plan)| {
                    self.window_goal = Some(goal);
                    window_goal = Some(goal);
                    repair = None;
                    plan
                })
            })
            .or_else(|| small_tail_merge_policy(board))
            .or_else(|| completed_window.then_some(forced).flatten())
            .or_else(|| bottom_join_policy(board, self.width, self.depth))
            .or_else(|| tail_carry_policy(board))
            .or_else(|| bottom_gap_policy(board))
            .or_else(|| completed_window.then_some(forced).flatten())
            .or_else(|| {
                self.window_goal = self.window_goal.filter(|goal| goal.valid(board));
                let selected = self
                    .window_goal
                    .and_then(|goal| goal.policy(board, true).map(|plan| (goal, plan)))
                    .or_else(|| {
                        let ready_inner = self
                            .assembly
                            .filter(|goal| goal.valid(board))
                            .is_some_and(|goal| {
                                goal.areas(board)
                                    .iter()
                                    .skip(1)
                                    .any(|area| area.delivery_policy(board).is_some())
                            });
                        if short_followup || repair.is_some() || ready_inner {
                            None
                        } else {
                            two_row::Goal::choose(board)
                        }
                    });
                selected.map(|(goal, plan)| {
                    self.window_goal = Some(goal);
                    window_goal = Some(goal);
                    plan
                })
            })
            .or_else(|| {
                let plan = row_carry::policy(board)?;
                row_goal = row_carry::goal(board, plan.choice);
                Some(plan)
            })
            .or(assembly_policy)
            .or(forced)
            .or_else(|| policy(board, self.width, self.depth));
        let policy = policy.map(|proposed| {
            if finishing_peak {
                return proposed;
            }
            if window_goal.is_none()
                && mobility::protect(board)
                && board
                    .slide_with_merges(proposed.choice.direction)
                    .is_some_and(|(_, _, merges)| merges != 0)
                && !mobility::choice_workspace(board, proposed.choice)
                && let Some(alternative) =
                    mobility::workspace_policy(board, Some(proposed.choice.direction))
                        .or_else(|| mobility::workspace_policy(board, None))
            {
                row_goal = None;
                repair = None;
                self.window_goal = None;
                return alternative;
            }
            if window_goal.is_none()
                && !short_followup
                && recovery::cramped(board)
                && !recovery::accepts(board, proposed.choice)
                && let Some(alternative) = recovery::choose(board, None)
            {
                row_goal = None;
                return alternative;
            }
            if !window_goal.is_some_and(|goal| goal.is_route())
                && mobility::protect(board)
                && (proposed.choice.direction == Direction::Up
                    || !mobility::choice_has_followup(board, proposed.choice))
                && let Some(alternative) =
                    policy_for_direction(board, proposed.choice.direction, self.width, self.depth)
                        .filter(|plan| mobility::choice_has_followup(board, plan.choice))
                        .or_else(|| search_policy(board, self.width, self.depth))
                && alternative.choice.direction != Direction::Up
                && mobility::choice_has_followup(board, alternative.choice)
            {
                row_goal = None;
                window_goal = None;
                alternative
            } else {
                proposed
            }
        });
        let mut peak_origin = None;
        let policy = policy.map(|proposed| {
            if window_goal.is_some() || !mobility::protect(board) {
                return proposed;
            }
            let origin = self.peak_origin.unwrap_or(board);
            let certified = prevention::wanted(board, proposed.choice)
                .is_some_and(|after| prevention::allows(origin, after));
            let selected = if certified {
                proposed
            } else if let Some(alternative) =
                prevention::alternative(board, origin, Some(proposed.choice.direction))
                    .or_else(|| prevention::alternative(board, origin, None))
            {
                row_goal = None;
                repair = None;
                self.window_goal = None;
                alternative
            } else {
                self.peak_origin = None;
                return proposed;
            };
            peak_origin = Some(origin);
            selected
        });
        // Preserve owned route/row/repair contracts. Vertical MAIN repair is
        // only a fallback for an ordinary choice without a complete delivery.
        if window_goal.is_none()
            && row_goal.is_none()
            && repair.is_none()
            && self.window_goal.is_none_or(|g| !g.valid(board))
            && let Some(plan) = main_delivery::choose_vertical(board)
            && plan
                .steps
                .back()
                .is_some_and(|s| prevention::settled(peak_origin.unwrap_or(board), s.after))
        {
            self.window_goal = None;
            self.peak_origin = peak_origin;
            self.main_delivery = Some(plan);
            self.branches.clear();
            return main_delivery::drive(self, board, can_undo, allow_undo)
                .expect("a complete vertical repair starts at this board");
        }
        if window_goal.is_none()
            && let Some(plan) = policy.and_then(|proposed| {
                survival::alternative(board, peak_origin.unwrap_or(board), proposed)
            })
        {
            self.window_goal = None;
            self.peak_origin = peak_origin;
            self.main_delivery = Some(plan);
            self.branches.clear();
            return main_delivery::drive(self, board, can_undo, allow_undo)
                .expect("the certified preparation starts at the observed board");
        }
        let policy = policy.map(|proposed| {
            if window_goal.is_none()
                && row_goal.is_none()
                && let Some(alternative) = sealed::redirect(board, proposed, self.width, self.depth)
            {
                repair = None;
                peak_origin = None;
                self.window_goal = None;
                alternative
            } else {
                proposed
            }
        });
        let Some(Policy {
            choice,
            continuation,
            ..
        }) = policy
        else {
            self.status = Status::NoPlan;
            return Action::Stop;
        };
        let slid = board.slide(choice.direction).unwrap().0;
        let repair = repair
            .and_then(|r| r.advance(board, choice.direction))
            .filter(|r| slid.0[r.cell] < r.goal);
        let mut wanted = slid;
        wanted.0[choice.cell] = choice.exponent;
        self.escape_report = None;
        self.pending = Some(Pending {
            peak_origin,
            before: board,
            slid,
            wanted,
            choice,
            rerolls: 0,
            restoring: false,
            continuation,
            repair,
            rescue: false,
            retry_prefix: None,
            row_goal,
            window_goal,
        });
        // Defer expensive speculative branch enumeration lazily!
        // When window_goal is None and the board is roomy (slid empty > 3),
        // populate only instant roomy::continuation branches eagerly (0.01ms)
        // and fall back to full prepare_assembly_branches only if a non-roomy
        // spawn actually lands.
        let p = self.pending.unwrap();
        if window_goal.is_none() {
            if row_goal.is_none() && slid.empty_count() > 3 && !recovery::cramped(board) {
                let mut fast = Vec::new();
                for cell in 0..16 {
                    if slid.0[cell] != 0 {
                        continue;
                    }
                    for exponent in [1, 2] {
                        let mut after = slid;
                        after.0[cell] = exponent;
                        if !after.is_over()
                            && prevention::accepts(p, after)
                            && let Some(next) = roomy::continuation(p, after)
                        {
                            fast.push(Branch {
                                board: after,
                                spawn: Choice {
                                    direction: p.choice.direction,
                                    cell,
                                    exponent,
                                },
                                next,
                                repair: None,
                                refine: false,
                                window_goal: None,
                                delivery: None,
                            });
                        }
                    }
                }
                if fast.iter().any(|b| b.board == p.wanted) {
                    self.branches = fast;
                    self.branches_partial = true;
                } else {
                    self.branches.clear();
                    self.branches_partial = false;
                }
            } else {
                self.branches = prepare_assembly_branches(p, self.width, self.depth, self.assembly);
                self.branches_partial = false;
            }
        } else {
            self.branches.clear();
            self.branches_partial = false;
        }
        self.status = Status::Moving;
        Action::Move(choice.direction)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PlanOption {
    pub cell: usize,
    pub tile: u32,
    pub next_action: Direction,
    pub merge_target: Option<u32>,
}
#[derive(Clone, Debug)]
struct Branch {
    board: Board,
    spawn: Choice,
    next: Policy,
    repair: Option<Repair>,
    refine: bool,
    window_goal: Option<two_row::Goal>,
    delivery: Option<main_delivery::Plan>,
}
fn prepare_branches(p: Pending, width: usize, depth: usize) -> Vec<Branch> {
    profile_scope!("prepare.branches");
    prepare_assembly_branches(p, width, depth, Assembly::new(p.before))
}
fn prepare_assembly_branches(
    p: Pending,
    width: usize,
    depth: usize,
    assembly: Option<Assembly>,
) -> Vec<Branch> {
    if let Some(goal) = p.window_goal {
        let mut branches = Vec::new();
        for cell in 0..16 {
            if p.slid.0[cell] == 0 {
                for exponent in [1, 2] {
                    let mut b = p.slid;
                    b.0[cell] = exponent;
                    if !b.is_over()
                        && let Some(branch) =
                            goal.branch(p, b, goal.is_route() && b.empty_count() >= 3)
                    {
                        branches.push(branch);
                    }
                }
            }
        }
        // A cache-only preview must not look like a mandatory single spawn
        // when an observed alternative can already prove the same full goal.
        if branches.len() <= 1 && p.slid.empty_count() >= 4 && !goal.is_route() {
            for cell in 0..16 {
                if p.slid.0[cell] != 0 {
                    continue;
                }
                for exponent in [1, 2] {
                    let mut board = p.slid;
                    board.0[cell] = exponent;
                    if !branches.iter().any(|b| b.board == board)
                        && !board.is_over()
                        && let Some(branch) = goal.branch(p, board, true)
                    {
                        branches.push(branch);
                    }
                }
            }
        }
        return branches;
    }
    if recovery::cramped(p.before) {
        let mut proven = Vec::new();
        for cell in 0..16 {
            if p.slid.0[cell] == 0 {
                for exponent in [1, 2] {
                    let mut board = p.slid;
                    board.0[cell] = exponent;
                    if prevention::accepts(p, board)
                        && let Some(next) = recovery::continuation(p.before, board)
                    {
                        proven.push(Branch {
                            board,
                            spawn: Choice {
                                direction: p.choice.direction,
                                cell,
                                exponent,
                            },
                            next,
                            repair: None,
                            refine: false,
                            window_goal: None,
                            delivery: None,
                        });
                    }
                }
            }
        }
        if !proven.is_empty() && p.continuation.is_none() {
            return workspace_branches(p, proven);
        }
    }
    let mut branches = Vec::new();
    let goal = assembly.filter(|goal| goal.valid(p.wanted));
    let row_goal = p.row_goal;
    let improve_mobility = mobility::protect(p.before) && !mobility::has_followup(p.wanted);
    let reference = goal
        .and_then(|goal| goal.policy(p.wanted, width, depth, None))
        .or_else(|| {
            p.continuation
                .and_then(|choice| policy_for_choice(p.wanted, choice, width, depth))
                .or_else(|| search_policy(p.wanted, width, depth))
        });
    for cell in 0..16 {
        if p.slid.0[cell] != 0 {
            continue;
        }
        for exponent in [1, 2] {
            let mut board = p.slid;
            board.0[cell] = exponent;
            if board.is_over() {
                continue;
            }
            if !prevention::accepts(p, board) {
                continue;
            }
            if let Some(next) = roomy::continuation(p, board) {
                branches.push(Branch {
                    board,
                    spawn: Choice {
                        direction: p.choice.direction,
                        cell,
                        exponent,
                    },
                    next,
                    repair: None,
                    refine: false,
                    window_goal: None,
                    delivery: None,
                });
                continue;
            }
            if let Some(origin) = p.peak_origin
                && !prevention::settled(origin, board)
                && let Some(next) = prevention::finish(board, origin)
            {
                branches.push(Branch {
                    board,
                    spawn: Choice {
                        direction: p.choice.direction,
                        cell,
                        exponent,
                    },
                    next,
                    repair: None,
                    refine: false,
                    window_goal: None,
                    delivery: None,
                });
                continue;
            }
            let mobile_alternative = improve_mobility && mobility::has_followup(board);
            let row_follow = row_goal.and_then(|goal| goal.continuation(board));
            if !p.rescue && row_goal.is_some() && row_follow.is_none() {
                if let Some(route) = row_goal.and_then(|goal| goal.expanded_plan(board)) {
                    let next = route
                        .steps
                        .front()
                        .map(|s| Policy {
                            choice: s.choice,
                            continuation: None,
                            value: evaluate(s.after),
                        })
                        .or_else(|| policy(board, width, depth));
                    if let Some(next) = next {
                        branches.push(Branch {
                            board,
                            spawn: Choice {
                                direction: p.choice.direction,
                                cell,
                                exponent,
                            },
                            next,
                            repair: None,
                            refine: false,
                            window_goal: None,
                            delivery: Some(route),
                        });
                        continue;
                    }
                }
                if row_goal.is_some_and(|goal| !goal.completed(board)) {
                    continue;
                }
            }
            let carry_route = horizontal_carry_policy(board);
            let prefix_route = bottom_prefix_repair_policy(board);
            let join_route = bottom_join_policy(board, width, depth);
            let tail_route = small_tail_merge_policy(board);
            let tail_carry = tail_carry_policy(board);
            let row_route = row_follow.or_else(|| row_carry::policy(board));
            let gap_route = has_bottom_gap(p.before)
                .then(|| bottom_gap_finish(p.before, board))
                .flatten();
            let assembly_route = goal
                .filter(|goal| goal.valid(board))
                .and_then(|goal| goal.policy(board, width, depth, None));
            let bridge = alternative_bridge(p, board, cell, exponent, width, depth)
                .filter(|plan| reference.is_none_or(|r| plan.value >= r.value - PLAN_VALUE_MARGIN));
            let state = p
                .repair
                .or_else(|| (exponent == 1).then(|| Repair::new(p.slid, board, cell)));
            let merge_route = state.filter(|_| bridge.is_none()).and_then(|state| {
                repair_policy(board, state)
                    .map(|plan| (state, plan))
                    .or_else(|| {
                        let goal = board.0[state.cell] + 1;
                        (state.goal > goal)
                            .then(|| {
                                let fallback = Repair { goal, ..state };
                                repair_policy(board, fallback).map(|plan| (fallback, plan))
                            })
                            .flatten()
                    })
            });
            if !(p.rescue
                || mobile_alternative
                || board == p.wanted
                || bridge.is_some()
                || carry_route.is_some()
                || prefix_route.is_some()
                || join_route.is_some()
                || tail_route.is_some()
                || tail_carry.is_some()
                || row_route.is_some()
                || gap_route.is_some()
                || assembly_route.is_some()
                || fills_bottom_gap(p.slid, board)
                || useful_spawn(p.slid, board)
                || merge_route.is_some())
            {
                continue;
            }
            let carrying = carry_route.is_some()
                || prefix_route.is_some()
                || tail_route.is_some()
                || join_route.is_some()
                || tail_carry.is_some();
            let carrying = carrying
                || row_route.is_some()
                || (board.empty_count() >= 3 && merge_route.is_some());
            let (repair, cached, refine) = if let Some(plan) = prefix_route {
                (None, Some(plan), false)
            } else if let Some(plan) = carry_route {
                (None, Some(plan), false)
            } else if let Some(plan) = tail_route {
                (None, Some(plan), false)
            } else if let Some(plan) = join_route {
                (None, Some(plan), false)
            } else if let Some(plan) = tail_carry {
                (None, Some(plan), false)
            } else if let Some(plan) = gap_route {
                (None, Some(plan), false)
            } else if let Some(plan) = row_route {
                (None, Some(plan), false)
            } else if let Some(plan) = assembly_route {
                (None, Some(plan), false)
            } else if fills_bottom_gap(p.slid, board) {
                (None, None, true)
            } else if let Some(plan) = bridge {
                (state, Some(plan), false)
            } else if let Some((state, plan)) = merge_route {
                (Some(state), Some(plan), false)
            } else {
                (None, None, true)
            };
            let Some(next) = cached
                .and_then(|plan| {
                    if carrying || assembly_route.is_some() {
                        Some(plan)
                    } else {
                        policy_for_choice(board, plan.choice, width, depth)
                    }
                })
                .or_else(|| search_policy(board, width, depth))
            else {
                continue;
            };
            let roomy_clean_two = exponent == 1
                && board.empty_count() >= 4
                && disorder(board) == 0
                && next.choice.direction != Direction::Up
                && mobility::protect(board)
                && mobility::workspace(board, mobility::prefix_mask(board));
            if board != p.wanted
                && !p.rescue
                && !mobile_alternative
                && !carrying
                && !roomy_clean_two
                && !fills_bottom_gap(p.slid, board)
                && reference.is_some_and(|r| next.value < r.value - PLAN_VALUE_MARGIN)
            {
                continue;
            }
            branches.push(Branch {
                board,
                spawn: Choice {
                    direction: p.choice.direction,
                    cell,
                    exponent,
                },
                next,
                repair,
                refine,
                window_goal: None,
                delivery: None,
            });
        }
    }
    if mobility::protect(p.before)
        && branches
            .iter()
            .any(|branch| mobility::has_followup(branch.board))
    {
        branches.retain(|branch| mobility::has_followup(branch.board));
    }
    let mut branches = workspace_branches(p, branches);
    if p.row_goal.is_some() && p.slid.empty_count() >= 4 {
        for cell in 0..16 {
            if p.slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let mut board = p.slid;
                board.0[cell] = exponent;
                if !branches.iter().any(|b| b.board == board)
                    && let Some(branch) = row_delivery_branch(p, board, width, depth)
                {
                    branches.push(branch);
                }
            }
        }
    }
    branches
}

fn row_delivery_branch(p: Pending, board: Board, width: usize, depth: usize) -> Option<Branch> {
    let route = p.row_goal?.expanded_plan(board)?;
    let next = route
        .steps
        .front()
        .map(|s| Policy {
            choice: s.choice,
            continuation: None,
            value: evaluate(s.after),
        })
        .or_else(|| policy(board, width, depth))?;
    let cell = (0..16).find(|&i| board.0[i] != p.slid.0[i])?;
    let branch = Branch {
        board,
        spawn: Choice {
            direction: p.choice.direction,
            cell,
            exponent: board.0[cell],
        },
        next,
        repair: None,
        refine: false,
        window_goal: None,
        delivery: Some(route),
    };
    accepts_branch(p, &branch).then_some(branch)
}

fn accepts_branch(p: Pending, branch: &Branch) -> bool {
    let endpoint = branch
        .delivery
        .as_ref()
        .and_then(|r| r.steps.back())
        .map_or(branch.board, |s| s.after);
    prevention::accepts(p, endpoint)
}

fn workspace_branches(p: Pending, mut branches: Vec<Branch>) -> Vec<Branch> {
    branches.retain(|branch| accepts_branch(p, branch));
    sealed::filter(p, &mut branches);
    survival::filter(p, &mut branches);
    if p.peak_origin.is_some_and(|origin| {
        branches
            .iter()
            .any(|b| !prevention::settled(origin, b.board))
    }) {
        return branches;
    }
    // Before accepting a cramped spawn, prefer a complete physical route to
    // the NEXT required pair and pin it. An unrelated merge is insufficient.
    // If the bounded search finds none, retain the legal emergency fallback;
    // missing certificates do not manufacture a rules-level NoEscape.
    if p.window_goal.is_none() && mobility::protect(p.before) {
        let roomy_flags: Vec<bool> = branches
            .iter()
            .map(|branch| {
                branch.delivery.is_none() && roomy::continuation(p, branch.board).is_some()
            })
            .collect();
        let mut prepared: Vec<_> = branches
            .iter()
            .zip(&roomy_flags)
            .filter_map(|(branch, &is_roomy)| {
                if branch.delivery.is_some() {
                    return Some(branch.clone());
                }
                // Roomy branches always execute roomy::continuation on observation
                // (discarding window_goal), so skip expensive speculative choose_preparation.
                if is_roomy {
                    return None;
                }
                let (goal, next) = two_row::Goal::choose_preparation(branch.board)?;
                Some(Branch {
                    next,
                    window_goal: Some(goal),
                    refine: false,
                    repair: None,
                    ..branch.clone()
                })
            })
            .collect();
        if !prepared.is_empty() {
            // A full next-pair certificate must not erase independently
            // certified useful spawns while there is ample working space.
            for (branch, &is_roomy) in branches.iter().zip(&roomy_flags) {
                if !prepared.iter().any(|b| b.board == branch.board)
                    && (branch.delivery.is_some() || is_roomy)
                {
                    prepared.push(branch.clone());
                }
            }
            return prepared;
        }
    }
    if mobility::protect(p.before)
        && p.before
            .slide_with_merges(p.choice.direction)
            .is_some_and(|(_, _, merges)| merges != 0)
        && branches
            .iter()
            .any(|branch| mobility::workspace(branch.board, mobility::prefix_mask(branch.board)))
    {
        branches.retain(|branch| {
            mobility::workspace(branch.board, mobility::prefix_mask(branch.board))
        });
    }
    branches
}

// Equivalent outcomes may converge through a different safe swipe than the
// single continuation retained by the beam. Try repeating the current swipe
// first, then the selected continuation, then the other legal directions.
fn alternative_bridge(
    p: Pending,
    actual: Board,
    cell: usize,
    exponent: u8,
    width: usize,
    depth: usize,
) -> Option<Policy> {
    if actual == p.wanted {
        return None;
    }
    let smaller_two = exponent == 1 && p.choice.exponent == 2;
    if exponent != p.choice.exponent && !smaller_two {
        return None;
    }
    let mut normalized = actual;
    if smaller_two {
        normalized.0[cell] = 2;
    }
    if normalized.sum() != p.wanted.sum() {
        return None;
    }
    let mut tried = Vec::with_capacity(4);
    for direction in std::iter::once(p.choice.direction)
        .chain(p.continuation.map(|c| c.direction))
        .chain(Direction::ALL)
    {
        if tried.contains(&direction) {
            continue;
        }
        tried.push(direction);
        let Some((reference, score)) = p.wanted.slide(direction) else {
            continue;
        };
        if normalized.slide(direction) != Some((reference, score)) {
            continue;
        }
        let Some((next, _)) = actual.slide(direction) else {
            continue;
        };
        if smaller_two {
            // 2 is not equivalent to 4: it temporarily costs another slot.
            // Require space after this swipe, unchanged large tiles, and no
            // significant extra snake disorder compared with the 4 route.
            if next.empty_count() < 2
                || disorder(next) > disorder(reference) + 4
                || (0..16)
                    .any(|i| (next.0[i] >= 4 || reference.0[i] >= 4) && next.0[i] != reference.0[i])
            {
                continue;
            }
        }
        if let Some(plan) = policy_for_direction(actual, direction, width, depth) {
            return Some(plan);
        }
    }
    None
}
#[derive(Clone, Copy)]
struct Node {
    board: Board,
    first: Choice,
    second: Option<Choice>,
    value: f64,
}
const INNER_SNAKE: [usize; 12] = [11, 10, 9, 8, 4, 5, 6, 7, 3, 2, 1, 0];

/// A board-only, persistent large-pair objective. The bottom row is a fixed
/// boundary, not a reward that unrelated merges may outweigh. Each ordered
/// working tile becomes the parent of the smaller pair being prepared next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Assembly {
    bottom: [u8; 4],
    target: u8,
}
impl Assembly {
    fn new(b: Board) -> Option<Self> {
        deferred_corner(b).then(|| Self {
            bottom: b.0[12..16].try_into().unwrap(),
            target: b.0[14],
        })
    }
    fn valid(self, b: Board) -> bool {
        b.0[12..16] == self.bottom && b.0[..12].iter().all(|&e| e <= self.target) && !b.is_over()
    }
    #[cfg(test)]
    fn area(self, b: Board) -> AssemblyArea {
        *self.areas(b).last().unwrap()
    }
    fn areas(self, b: Board) -> Vec<AssemblyArea> {
        let mut area = self.root_area(b);
        let mut areas = vec![area];
        // First build and anchor the first half in the established outer
        // region. Nested bypasses prepare its partner; they must not compete
        // with that first-half construction by starting unrelated carries.
        if b.0[11] + 1 != self.target {
            return areas;
        }
        // A smaller waiting tile can occur at any remaining snake position,
        // including inside another bypass. Every descent removes at least
        // one cell and checks both slot capacity and the delivery column.
        while let Some(inner) = area.inner(b) {
            area = inner;
            areas.push(area);
        }
        areas
    }
    fn root_area(self, b: Board) -> AssemblyArea {
        AssemblyArea {
            root: self,
            baseline: b,
            work: 0x0fff,
            parent: 14,
            waiters: 1 << 15,
            target: self.target,
        }
    }
    fn value(self, b: Board) -> f64 {
        evaluate(b) + self.root_area(b).ordered_mass(b) as f64 * 64.0
    }
    fn policy(self, b: Board, width: usize, depth: usize, first: Option<Choice>) -> Option<Policy> {
        if !self.valid(b) {
            return None;
        }
        let areas = self.areas(b);
        if first.is_none() {
            for &area in areas.iter().skip(1).rev() {
                if let Some(route) = area.delivery_policy(b) {
                    return Some(route);
                }
            }
        }
        // A capacity estimate alone must not commit us to a tiny region.
        // Prefer nested construction once its first half is anchored and it
        // has room for preparation; otherwise retain the outer construction.
        for &area in areas.iter().skip(1).rev() {
            let path = area.path();
            if b.0[path[0]] + 1 == area.target
                && path.iter().filter(|&&i| b.0[i] == 0).count() >= 2
                && let Some(plan) = area.policy(b, width, depth, first)
            {
                return Some(plan);
            }
        }
        self.root_area(b).policy(b, width, depth, first)
    }
}

impl AssemblyArea {
    fn policy(self, b: Board, width: usize, depth: usize, first: Option<Choice>) -> Option<Policy> {
        let mut layer = Vec::new();
        self.children(b, None, None, &mut layer);
        layer.retain(|node| first.is_none_or(|choice| node.first == choice));
        search_layer_in_goal(layer, width, depth, Some(self))
    }
}

#[derive(Clone, Copy, Debug)]
struct AssemblyArea {
    root: Assembly,
    baseline: Board,
    work: u16,
    parent: usize,
    waiters: u16,
    target: u8,
}
impl AssemblyArea {
    fn path(self) -> Vec<usize> {
        INNER_SNAKE
            .into_iter()
            .filter(|&i| self.work & (1 << i) != 0)
            .collect()
    }
    fn inner(self, b: Board) -> Option<Self> {
        let path = self.path();
        let mut parent = self.parent;
        for (rank, &waiting) in path.iter().enumerate() {
            let tail = &path[rank + 1..];
            // DOWN cannot lift stock from the parent's row into its source
            // row. Count only cells that can actually supply that delivery.
            let above: Vec<_> = tail
                .iter()
                .copied()
                .filter(|&i| i / 4 < parent / 4)
                .collect();
            let small = b.0[waiting];
            let target = b.0[parent];
            if parent >= 4
                && parent != 11 // Keep the first half; build its partner at [3,3].
                && small > 0
                && small + 1 < target
                && above.contains(&(parent - 4))
                && tail.iter().any(|&i| b.0[i] > small)
                && above.iter().all(|&i| b.0[i] <= target)
                && can_make_in_cells(&above.iter().map(|&i| b.0[i]).collect::<Vec<_>>(), target)
            {
                return Some(Self {
                    baseline: b,
                    work: above.iter().fold(0u16, |mask, &i| mask | (1 << i)),
                    parent,
                    waiters: self.waiters | (1 << waiting),
                    target,
                    ..self
                });
            }
            if small > 0 && tail.iter().any(|&i| b.0[i] > small) {
                // A tile directly above its parent cannot be bypassed by
                // DOWN: it occupies that very delivery column. Grow this
                // waiting tile instead, reserving larger stock for later.
                let usable: Vec<_> = tail
                    .iter()
                    .copied()
                    .filter(|&i| i / 4 < waiting / 4 && b.0[i] <= small)
                    .collect();
                if waiting >= 4
                    && usable.contains(&(waiting - 4))
                    && can_make_in_cells(&usable.iter().map(|&i| b.0[i]).collect::<Vec<_>>(), small)
                {
                    return Some(Self {
                        baseline: b,
                        work: usable.iter().fold(0u16, |mask, &i| mask | (1 << i)),
                        parent: waiting,
                        target: small,
                        ..self
                    });
                }
                break;
            }
            // A disordered prefix cannot be assumed to be a fixed boundary.
            if small == 0 || small >= target {
                break;
            }
            parent = waiting;
        }
        None
    }
    fn valid(self, b: Board) -> bool {
        !b.is_over()
            && (0..16).all(|i| {
                if self.work & (1 << i) == 0 {
                    b.0[i] == self.baseline.0[i]
                } else {
                    b.0[i] <= self.target
                }
            })
    }
    fn delivered(self, b: Board) -> bool {
        self.target < 31
            && (self.parent == 14
                || self.baseline.0[11] + 1 != self.root.target
                || b.0[11] == self.baseline.0[11])
            && !b.is_over()
            && b.0[self.parent] == self.target + 1
            && (0..16).all(|i| {
                self.work & (1 << i) != 0
                    || i == self.parent
                    || self.waiters & (1 << i) != 0
                    || b.0[i] == self.baseline.0[i]
            })
    }
    fn ready_prefix(self, b: Board) -> Vec<usize> {
        let path = self.path();
        let mut need = self.target;
        let mut prefix = Vec::new();
        for (rank, &cell) in path.iter().enumerate() {
            let e = b.0[cell];
            // Equal tiles are a ready pair: let the earlier parent grow.
            // Even a 2 or 4 is a parent at the last snake level: growing a
            // larger tile behind it there can leave no delivery column.
            let minimum = if self.work == 0xfff { 4 } else { 1 };
            if e < minimum || e >= need || path[rank + 1..].iter().any(|&i| b.0[i] > e) {
                break;
            }
            prefix.push(cell);
            need = e;
        }
        prefix
    }
    fn preserves(self, before: Board, after: Board) -> bool {
        if !self.valid(after) {
            return false;
        }
        if before.0[11] + 1 == self.root.target && after.0[11] != before.0[11] {
            return false;
        }
        for cell in self.ready_prefix(before) {
            match after.0[cell].cmp(&before.0[cell]) {
                std::cmp::Ordering::Greater => return true,
                std::cmp::Ordering::Less => return false,
                std::cmp::Ordering::Equal => {}
            }
            // Keeping a parent in its cell is insufficient: a newly made
            // larger tile behind it would strand that smaller parent. Finish
            // its pair first, rather than starting a larger unrelated one.
            let path = self.path();
            let rank = path.iter().position(|&i| i == cell).unwrap();
            if path[rank + 1..].iter().any(|&i| after.0[i] > after.0[cell]) {
                return false;
            }
        }
        true
    }
    fn ordered_mass(self, b: Board) -> u64 {
        // Count a ready equal pair and a completed target too. Dropping their
        // reward here would make the search postpone the very carry we want.
        let mut ordered_mass = 0u64;
        let mut need = self.target;
        for cell in self.path() {
            let e = b.0[cell];
            if e == 0 || e > need {
                break;
            }
            ordered_mass += 1u64 << e;
            if e == need {
                break;
            }
            need = e;
        }
        ordered_mass
    }
    fn value(self, b: Board) -> f64 {
        if self.work == 0xfff {
            return self.root.value(b);
        }
        // Score the usable region only. A waiting tile is a fixed boundary,
        // not an inversion penalty against every larger tile being prepared.
        let path = self.path();
        let mut score = self.ordered_mass(b) as f64 * 64.0;
        let twos = path.iter().filter(|&&i| b.0[i] == 1).count();
        score -= (twos % 2) as f64 * 500.0;
        for (rank, &i) in path.iter().enumerate() {
            if b.0[i] == 0 {
                score += 120.0;
            } else {
                score += (1u64 << b.0[i]) as f64 * (path.len() - rank) as f64;
            }
            for &j in &path[rank + 1..] {
                if b.0[j] > b.0[i] {
                    let small = if b.0[i] == 0 { 0 } else { 1u64 << b.0[i] };
                    score -= ((1u64 << b.0[j]) - small) as f64 * 128.0;
                }
            }
        }
        score
    }
    fn children(
        self,
        b: Board,
        first: Option<Choice>,
        second: Option<Choice>,
        out: &mut Vec<Node>,
    ) {
        let start = out.len();
        generate_children(b, first, second, out);
        let generated = out.split_off(start);
        out.extend(
            generated
                .into_iter()
                .filter(|node| self.preserves(b, node.board))
                .map(|mut node| {
                    node.value = self.value(node.board);
                    node
                }),
        );
    }
    fn delivery_policy(self, b: Board) -> Option<Policy> {
        profile_scope!("area.delivery");
        if self.parent < 4 || self.target >= 31 {
            return None;
        }
        let source = self.parent - 4;
        let row = source / 4 * 4;
        if !(b.0[row..row + 4].contains(&self.target)
            || (self.target > 1
                && b.0[row..row + 4]
                    .iter()
                    .filter(|&&e| e == self.target - 1)
                    .count()
                    >= 2)
            || self.target <= 2)
        {
            return None;
        }
        let mut layer = vec![CarryNode {
            board: b,
            first: None,
            second: None,
            waiting_cost: 0.0,
        }];
        for level in 0..4 {
            let mut next = Vec::new();
            let mut complete: Option<Policy> = None;
            for node in layer {
                for direction in [Direction::Down, Direction::Left, Direction::Right] {
                    if direction == Direction::Down && node.board.0[source] != self.target {
                        continue;
                    }
                    let Some((slid, _)) = node.board.slide(direction) else {
                        continue;
                    };
                    for cell in 0..16 {
                        if slid.0[cell] != 0 {
                            continue;
                        }
                        for exponent in [1, 2] {
                            let mut after = slid;
                            after.0[cell] = exponent;
                            let choice = Choice {
                                direction,
                                cell,
                                exponent,
                            };
                            let first = node.first.unwrap_or(choice);
                            let second = if node.first.is_none() {
                                None
                            } else {
                                node.second.or(Some(choice))
                            };
                            let cost = node.waiting_cost + if exponent == 2 { 600.0 } else { 0.0 };
                            if direction == Direction::Down && self.delivered(after) {
                                let value = self.root.value(after) - cost;
                                if complete.is_none_or(|plan| value > plan.value) {
                                    complete = Some(Policy {
                                        choice: first,
                                        continuation: second,
                                        value,
                                    });
                                }
                            } else if direction != Direction::Down && level < 3 && self.valid(after)
                            {
                                next.push(CarryNode {
                                    board: after,
                                    first: Some(first),
                                    second,
                                    waiting_cost: cost,
                                });
                            }
                        }
                    }
                }
            }
            if complete.is_some() {
                return complete;
            }
            let setup = |node: &CarryNode| {
                self.value(node.board)
                    + if node.board.0[source] == self.target {
                        64000.0
                    } else {
                        0.0
                    }
                    - node.waiting_cost
            };
            let mut scored: Vec<_> = next.into_iter().map(|n| (setup(&n), n)).collect();
            scored.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut next: Vec<_> = scored.into_iter().map(|(_, n)| n).collect();
            let mut seen = std::collections::HashSet::new();
            next.retain(|node| seen.insert(node.board));
            next.truncate(128);
            layer = next;
        }
        None
    }
}
#[derive(Clone, Copy, Debug)]
struct Repair {
    cell: usize,
    goal: u8,
    baseline: Board,
}
impl Repair {
    fn new(baseline: Board, after: Board, cell: usize) -> Self {
        let exponent = after.0[cell];
        Self {
            cell,
            goal: if after.0.contains(&(exponent + 1)) {
                exponent + 2
            } else {
                exponent + 1
            },
            baseline,
        }
    }
    fn advance(self, b: Board, d: Direction) -> Option<Self> {
        let (_, _, mask) = b.slide_tracking(d, 1 << self.cell)?;
        (mask != 0).then(|| Self {
            cell: mask.trailing_zeros() as usize,
            ..self
        })
    }
    fn safe(self, b: Board) -> bool {
        if b.is_over() {
            return false;
        }
        // While making the other half, keep the first half at [3,4]. The
        // smaller work tiles may carry freely inside the inner snake.
        if held_work_half(self.baseline).is_some_and(|half| {
            if deferred_corner(self.baseline) {
                b.0[11] != half
            } else {
                b.0[11] < half
            }
        }) && b.0[14] <= self.baseline.0[14]
        {
            return false;
        }
        // Repair small tiles without displacing the established large prefix.
        let mut previous = 32;
        for i in SNAKE {
            let e = self.baseline.0[i];
            if e < 4 || e > previous {
                break;
            }
            if b.0[i] < e {
                return false;
            }
            previous = e;
        }
        true
    }
}
#[derive(Clone, Copy)]
struct RepairNode {
    board: Board,
    state: Repair,
    first: Option<Choice>,
    value: f64,
    waiting_cost: f64,
}
// A short conditional route: merge this specific 2 into 4, preferably then
// join an existing 4 into 8. Both future values are allowed, with a cost for
// depending on the rarer 4 instead of using the common 2.
// Every real observation is replanned; hypothetical spawn cells are not a
// commitment to reject other useful outcomes.
fn repair_policy(board: Board, state: Repair) -> Option<Policy> {
    profile_scope!("repair.policy");
    if !state.safe(board) {
        return None;
    }
    let mut layer = vec![RepairNode {
        board,
        state,
        first: None,
        value: 0.0,
        waiting_cost: 0.0,
    }];
    let baseline_disorder = disorder(state.baseline);
    let initial_twos = board.0.iter().filter(|&&e| e == 1).count();
    let roomy = board.empty_count() >= 3;
    for _ in 0..if roomy { 6 } else { 3 } {
        let mut next_layer = Vec::new();
        let mut best: Option<(f64, Choice)> = None;
        for node in layer {
            for d in Direction::ALL {
                if d == Direction::Up
                    && Direction::ALL[..3]
                        .iter()
                        .any(|&other| node.board.slide(other).is_some())
                {
                    continue;
                }
                let Some((slid, _)) = node.board.slide(d) else {
                    continue;
                };
                let Some(next_state) = node.state.advance(node.board, d) else {
                    continue;
                };
                if !next_state.safe(slid) {
                    continue;
                }
                let complete = slid.0[next_state.cell] >= next_state.goal
                    && disorder(slid) <= baseline_disorder;
                for cell in 0..16 {
                    if slid.0[cell] != 0 {
                        continue;
                    }
                    for exponent in [1, 2] {
                        let mut after = slid;
                        after.0[cell] = exponent;
                        if !next_state.safe(after) {
                            continue;
                        }
                        let first = node.first.unwrap_or(Choice {
                            direction: d,
                            cell,
                            exponent,
                        });
                        let waiting_cost =
                            node.waiting_cost + if exponent == 2 { 180.0 } else { 0.0 };
                        let value = evaluate(after) - disorder(after) as f64 * 32.0 - waiting_cost;
                        if complete && after.0.iter().filter(|&&e| e == 1).count() <= initial_twos {
                            if best.is_none_or(|(score, _)| value > score) {
                                best = Some((value, first));
                            }
                        } else {
                            next_layer.push(RepairNode {
                                board: after,
                                state: next_state,
                                first: Some(first),
                                value: value + (after.0[next_state.cell] as f64 * 80.0),
                                waiting_cost,
                            });
                        }
                    }
                }
            }
        }
        if let Some((_, choice)) = best {
            return Some(Policy {
                choice,
                continuation: None,
                value: best.unwrap().0,
            });
        }
        next_layer.sort_unstable_by(|a, b| b.value.total_cmp(&a.value));
        let mut seen = rustc_hash::FxHashSet::default();
        next_layer.retain(|n| seen.insert((n.board, n.state.cell)));
        next_layer.truncate(if roomy { 128 } else { 24 });
        layer = next_layer;
    }
    None
}
// Count inversions along the user's snake, ignoring gaps. A random small
// tile must not become a new blocker in front of an established larger tile.
// Optimistic value/slot feasibility, ignoring swipe geometry. Existing pairs
// are carried first; larger-than-target tiles occupy unavailable slots. A free
// slot can supply 2/4 through Undo sampling. Never used as a NoEscape proof.
fn can_make_in_cells(cells: &[u8], target: u8) -> bool {
    let mut counts = [0usize; 32];
    let mut slots = cells.len();
    for &e in cells {
        if e > target {
            slots -= 1;
        } else if e != 0 {
            counts[e as usize] += 1;
        }
    }
    let target = target as usize;
    if target == 0 || slots == 0 {
        return false;
    }
    for e in 1..target {
        counts[e + 1] += counts[e] / 2;
        counts[e] %= 2;
    }
    if counts[target] != 0 {
        return true;
    }
    if counts[1..target].iter().sum::<usize>() >= slots {
        return false;
    }
    if target > 1 && counts[1] != 0 {
        counts[1] = 0;
        counts[2] += 1; // Spawn a second 2 in the free slot and merge it.
        for e in 2..target {
            counts[e + 1] += counts[e] / 2;
            counts[e] %= 2;
        }
        if counts[target] != 0 {
            return true;
        }
    }
    // With n available cells, a fresh-4 binary carry can reach 2^(n+1).
    target <= slots + 1
}
#[derive(Clone, Copy)]
struct WorkFocus {
    deferred: bool,
    reserved_above: Option<u8>,
}
fn work_focus(b: Board) -> Option<WorkFocus> {
    let eligible = b.0[14] >= 4
        && b.0[12] >= b.0[13]
        && b.0[13] >= b.0[14]
        && b.0[15] != 0
        && b.0[15] < b.0[14]
        && b.0.iter().all(|&e| e <= b.0[12])
        && b.0[..12].iter().any(|&e| e > b.0[15]);
    if !eligible {
        return None;
    }
    if b.0[15] + 1 < b.0[14] && can_make_in_cells(&b.0[..12], b.0[14]) {
        Some(WorkFocus {
            deferred: true,
            reserved_above: None,
        })
    } else {
        // The upper area cannot supply the next large carry while this small
        // tile waits. Grow it first; larger upper stock is reserved for later.
        Some(WorkFocus {
            deferred: false,
            reserved_above: Some(b.0[15]),
        })
    }
}
fn deferred_corner(b: Board) -> bool {
    work_focus(b).is_some_and(|f| f.deferred)
}
fn inactive_work_tile(focus: Option<WorkFocus>, i: usize, e: u8) -> bool {
    focus.is_some_and(|f| {
        (f.deferred && i == 15) || (i < 12 && f.reserved_above.is_some_and(|limit| e > limit))
    })
}
fn held_work_half(b: Board) -> Option<u8> {
    if b.0[14] < 4
        || b.0[15] == 0
        || b.0[15] >= b.0[14]
        || b.0[12] < b.0[13]
        || b.0[13] < b.0[14]
        || b.0.iter().any(|&e| e > b.0[12])
    {
        return None;
    }
    let target = if deferred_corner(b) { b.0[14] } else { b.0[15] };
    let half = b.0[11];
    (half >= if deferred_corner(b) { 1 } else { 4 }
        && half + 1 == target
        && b.0[10] <= half
        && b.0[8..12].iter().filter(|&&e| e == half).count() == 1)
        .then_some(half)
}
fn disorder(b: Board) -> u64 {
    let focus = work_focus(b);
    let mut cost = 0;
    for (rank, &i) in SNAKE.iter().enumerate() {
        if b.0[i] == 0 || inactive_work_tile(focus, i, b.0[i]) {
            continue;
        }
        for &j in &SNAKE[rank + 1..] {
            if !inactive_work_tile(focus, j, b.0[j]) && b.0[j] > b.0[i] {
                cost += (1u64 << b.0[j]) - (1u64 << b.0[i]);
            }
        }
    }
    cost
}
fn useful_spawn(slid: Board, after: Board) -> bool {
    if after.is_over() {
        return false;
    }
    let added_disorder = disorder(after).saturating_sub(disorder(slid));
    // With working space, tolerate at most four points of small-tile
    // inversion cost (e.g. a 2 before one or two 4s, or a 4 before an 8).
    if after.empty_count() >= 4 {
        return added_disorder <= 4;
    }
    if added_disorder != 0 {
        return false;
    }
    // Near a full board, a new tile must have an immediate merge available.
    // Keep the anchor and do not worsen the snake to obtain that merge.
    let cell = (0..16).find(|&i| after.0[i] != slid.0[i]).unwrap();
    let exponent = after.0[cell];
    Direction::ALL.into_iter().any(|direction| {
        after
            .slide_with_merges(direction)
            .is_some_and(|(next, _, merged)| {
                (after.0[12] != *after.0.iter().max().unwrap() || next.0[12] >= after.0[12])
                    && disorder(next) <= disorder(after)
                    && (0..16).any(|i| merged & (1 << i) != 0 && next.0[i] == exponent + 1)
            })
    })
}
pub fn evaluate(b: Board) -> f64 {
    // A temporary 2 is useful only if we work it back into the main chain;
    // avoid accumulating several unmatched 2s while farming larger tiles.
    let focus = work_focus(b);
    let twos =
        b.0.iter()
            .enumerate()
            .filter(|&(i, &e)| e == 1 && !inactive_work_tile(focus, i, e))
            .count();
    let unmatched = if focus.is_some() { twos % 2 } else { twos };
    let mut score = b.empty_count() as f64 * 120.0 - unmatched as f64 * 500.0;
    let mut prev = 32;
    for (k, &i) in SNAKE.iter().enumerate() {
        if inactive_work_tile(focus, i, b.0[i]) {
            // Reserved stock keeps its mass value, not a position reward.
            if i < 12 {
                score += (1u64 << b.0[i]) as f64;
            }
            continue;
        }
        let e = b.0[i];
        let v = if e == 0 { 0.0 } else { (1u64 << e) as f64 };
        score += v * (16 - k) as f64;
        if e > prev {
            score -= v * 128.0;
        }
        if e != 0 {
            prev = e;
        }
    }
    let max = *b.0.iter().max().unwrap();
    if b.0[12] != max {
        score -= (1u64 << max) as f64 * 1024.0;
    }
    // Penalize every later larger tile, including those separated by gaps.
    // The old adjacent-only comparison ignored much of the trapped work.
    score -= disorder(b) as f64 * 128.0;
    // An empty snake slot before a large tile is an unfinished prefix,
    // not spare working space at the tail.
    let mut following = 0;
    for &i in SNAKE.iter().rev() {
        if inactive_work_tile(focus, i, b.0[i]) {
            continue;
        }
        if b.0[i] == 0 && following != 0 {
            score -= (1u64 << following) as f64 * 128.0;
        } else {
            following = following.max(b.0[i]);
        }
    }
    if b.is_over() {
        score -= 1e12;
    }
    score
}
fn children(b: Board, first: Option<Choice>, second: Option<Choice>, out: &mut Vec<Node>) {
    let start = out.len();
    generate_children(b, first, second, out);
    for node in &mut out[start..] {
        node.value = evaluate(node.board);
    }
}
fn generate_children(b: Board, first: Option<Choice>, second: Option<Choice>, out: &mut Vec<Node>) {
    let start = out.len();
    let anchor = b.0[12];
    let preserve_anchor = anchor >= 4 && b.0.iter().all(|&e| e <= anchor);
    let safe_horizontal_or_down = Direction::ALL[..3].iter().any(|&d| {
        b.slide(d)
            .is_some_and(|(next, _)| !preserve_anchor || next.0[12] >= anchor)
    });
    for d in Direction::ALL {
        let Some((slid, _)) = b.slide(d) else {
            continue;
        };
        if safe_horizontal_or_down
            && (d == Direction::Up || (preserve_anchor && slid.0[12] < anchor))
        {
            continue;
        }
        for i in 0..16 {
            if slid.0[i] != 0 {
                continue;
            }
            for e in [2, 1] {
                let mut next = slid;
                next.0[i] = e;
                let generated = Choice {
                    direction: d,
                    cell: i,
                    exponent: e,
                };
                out.push(Node {
                    board: next,
                    first: first.unwrap_or(generated),
                    second: if first.is_none() {
                        None
                    } else {
                        second.or(Some(generated))
                    },
                    value: 0.0,
                });
            }
        }
    }
    // Protect newly formed maxima as well as an existing corner tile. A
    // legal slide can preserve the old anchor but merge a larger tile above it.
    if preserve_anchor
        && out[start..]
            .iter()
            .any(|n| n.board.0[12] == *n.board.0.iter().max().unwrap() && !n.board.is_over())
    {
        let candidates = out.split_off(start);
        out.extend(
            candidates.into_iter().filter(|n| {
                n.board.0[12] == *n.board.0.iter().max().unwrap() && !n.board.is_over()
            }),
        );
    }
    if preserve_anchor
        && out[start..]
            .iter()
            .any(|node| mobility::has_followup(node.board))
    {
        let candidates = out.split_off(start);
        out.extend(
            candidates
                .into_iter()
                .filter(|node| mobility::has_followup(node.board)),
        );
    }
    if let Some(half) = held_work_half(b) {
        let exact = deferred_corner(b);
        let keeps_half = |n: &Node| {
            !n.board.is_over()
                && if exact {
                    n.board.0[11] == half || n.board.0[14] > b.0[14]
                } else {
                    n.board.0[11] >= half
                }
        };
        if out[start..].iter().any(keeps_half) {
            let candidates = out.split_off(start);
            out.extend(candidates.into_iter().filter(keeps_half));
        }
    }
}
pub fn plan(b: Board, width: usize, depth: usize) -> Option<Choice> {
    policy(b, width, depth).map(|p| p.choice)
}
#[derive(Clone, Copy, Debug)]
struct Policy {
    choice: Choice,
    continuation: Option<Choice>,
    value: f64,
}
#[derive(Clone, Copy)]
struct CarryNode {
    board: Board,
    first: Option<Choice>,
    second: Option<Choice>,
    waiting_cost: f64,
}
fn small_tail_merge_policy(b: Board) -> Option<Policy> {
    let tail = b.0[15];
    if !matches!(tail, 1 | 2)
        || b.0[11] != tail
        || b.0[14] < 4
        || b.0[12] < b.0[13]
        || b.0[13] < b.0[14]
        || b.0.iter().any(|&e| e > b.0[12])
    {
        return None;
    }
    let mut nodes = Vec::new();
    children(b, None, None, &mut nodes);
    nodes.retain(|n| {
        n.first.direction == Direction::Down
            && n.board.0[12..15] == b.0[12..15]
            && n.board.0[15] == tail + 1
            && !n.board.is_over()
    });
    search_layer(nodes, 16, 1)
}
// Build a vertical pair in column 3 using small horizontal spacers. The
// largest two bottom tiles stay fixed; a small bottom-right tile can wait.
// Three preparation swipes plus the final DOWN are a bounded local macro,
// separate from the general beam-search horizon.
fn horizontal_carry_policy(b: Board) -> Option<Policy> {
    carry_policy(b, 14)
}
fn bottom_prefix_repair_policy(b: Board) -> Option<Policy> {
    (b.0[13] > 0 && b.0[13] < b.0[14])
        .then(|| carry_policy(b, 13))
        .flatten()
}
fn tail_carry_policy(b: Board) -> Option<Policy> {
    // A prepared half may move horizontally while its partner is aligned.
    // Keep that actual main carry committed, rather than testing [3,4] only.
    if deferred_corner(b)
        && (held_work_half(b).is_some() || b.0[8..12].iter().any(|&e| e > 0 && e + 1 == b.0[14]))
    {
        return None;
    }
    carry_policy(b, 15)
}
fn carry_policy(b: Board, destination: usize) -> Option<Policy> {
    profile_scope!("carry.policy");
    let target = b.0[destination];
    let eligible = if destination == 13 {
        target > 0 && target < b.0[12] && target < b.0[14]
    } else if destination == 14 {
        target > 0 && b.0[15] != 0 && b.0[15] != target && b.0[13] > target
    } else {
        target != 0 && b.0[14] >= 4 && target < b.0[14] && b.0[13] >= b.0[14]
    };
    let source = b.0[8..12].contains(&target)
        || (target > 1 && b.0[8..12].iter().filter(|&&e| e == target - 1).count() >= 2)
        || target <= 2;
    if !eligible || !source || b.0[12] < b.0[13] || b.0.iter().any(|&e| e > b.0[12]) {
        return None;
    }
    let mut layer = vec![CarryNode {
        board: b,
        first: None,
        second: None,
        waiting_cost: 0.0,
    }];
    for level in 0..4 {
        let mut completed: Option<Policy> = None;
        let mut next = Vec::new();
        for node in layer {
            for direction in [Direction::Down, Direction::Left, Direction::Right] {
                if direction == Direction::Down && node.board.0[destination - 4] != target {
                    continue;
                }
                let Some((slid, _)) = node.board.slide(direction) else {
                    continue;
                };
                let delivered = direction == Direction::Down
                    && slid.0[12..destination] == b.0[12..destination]
                    && slid.0[destination] == target + 1
                    && (destination + 1..16).all(|i| {
                        slid.0[i] == b.0[i]
                            || (b.0[i] > 0 && slid.0[i] == b.0[i] + 1)
                            || (b.0[i] == 0 && slid.0[i] <= target + 1)
                    });
                if !delivered && (direction == Direction::Down || slid.0[12..16] != b.0[12..16]) {
                    continue;
                }
                for cell in 0..16 {
                    if slid.0[cell] != 0 {
                        continue;
                    }
                    for exponent in [1, 2] {
                        let mut after = slid;
                        after.0[cell] = exponent;
                        if after.is_over() || after.0.iter().any(|&e| e > b.0[12]) {
                            continue;
                        }
                        let choice = Choice {
                            direction,
                            cell,
                            exponent,
                        };
                        let first = node.first.unwrap_or(choice);
                        let second = if node.first.is_none() {
                            None
                        } else {
                            node.second.or(Some(choice))
                        };
                        let waiting_cost =
                            node.waiting_cost + if exponent == 2 { 600.0 } else { 0.0 };
                        if delivered {
                            let value = evaluate(after) - waiting_cost;
                            if completed.is_none_or(|p| value > p.value) {
                                completed = Some(Policy {
                                    choice: first,
                                    continuation: second,
                                    value,
                                });
                            }
                        } else if level < 3 {
                            next.push(CarryNode {
                                board: after,
                                first: Some(first),
                                second,
                                waiting_cost,
                            });
                        }
                    }
                }
            }
        }
        if completed.is_some() {
            return completed;
        }
        // Value alignment and usable spacers here, not the temporary snake
        // inversion they create. Every returned route still proves a DOWN.
        let setup_value = |n: &CarryNode| {
            let row = &n.board.0[8..12];
            let ready = row[destination - 12] == target;
            let right_spacer = row[3] != 0 && row[3] < target - 1;
            let left_spacers = row[0] != 0
                && row[1] != 0
                && row[0] != row[1]
                && row[0] < target - 1
                && row[1] < target - 1;
            let prepared = if destination == 14 {
                right_spacer || left_spacers
            } else {
                target > 1 && row.iter().filter(|&&e| e == target - 1).count() >= 2
            };
            f64::from(ready) * 64000.0
                + f64::from(prepared) * 32000.0
                + f64::from(row.contains(&target)) * 16000.0
                + n.board.empty_count() as f64 * 120.0
                - n.waiting_cost
        };
        let mut scored: Vec<_> = next.into_iter().map(|n| (setup_value(&n), n)).collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut next: Vec<_> = scored.into_iter().map(|(_, n)| n).collect();
        let mut seen = rustc_hash::FxHashSet::default();
        next.retain(|n| seen.insert(n.board));
        next.truncate(128);
        layer = next;
    }
    None
}
// Finish the bottom row before building the next snake row. The ordinary
// evaluator ignores gaps, so growing a tile above the gap can otherwise win.
fn has_bottom_gap(b: Board) -> bool {
    b.0[14] >= 4
        && b.0[12] >= b.0[13]
        && b.0[13] >= b.0[14]
        && b.0.iter().all(|&e| e <= b.0[12])
        && b.0[15] == 0
        && b.0[8..12].iter().any(|&e| e != 0)
}
fn fills_bottom_gap(slid: Board, after: Board) -> bool {
    has_bottom_gap(slid)
        && after.is_spawn_of(slid)
        && after.0[15] != 0
        && after.empty_count() >= 2
        // Do not put a tiny new blocker below an existing right-column tile.
        && [3, 7, 11].into_iter().all(|i| slid.0[i] == 0)
        && !after.is_over()
}
fn bottom_gap_policy(b: Board) -> Option<Policy> {
    if !has_bottom_gap(b) {
        return None;
    }
    let completed = |node: &Node| bottom_gap_completion(b, node);
    let mut layer = Vec::new();
    children(b, None, None, &mut layer);
    layer.retain(|n| n.first.direction != Direction::Up && !n.board.is_over());
    for level in 0..2 {
        let best = layer
            .iter()
            .filter_map(|n| completed(n).map(|value| (n, value)))
            .max_by(|a, b| a.1.0.cmp(&b.1.0).then_with(|| a.1.1.total_cmp(&b.1.1)));
        if let Some((node, _)) = best {
            return Some(Policy {
                choice: node.first,
                continuation: node.second,
                value: node.value,
            });
        }
        if level == 0 {
            let mut next = Vec::new();
            for node in layer {
                children(node.board, Some(node.first), None, &mut next);
            }
            next.retain(|n| n.second.is_some_and(|c| c.direction != Direction::Up));
            layer = next;
        }
    }
    None
}
fn bottom_gap_finish(origin: Board, actual: Board) -> Option<Policy> {
    let mut nodes = Vec::new();
    children(actual, None, None, &mut nodes);
    nodes
        .iter()
        .filter(|n| n.first.direction != Direction::Up)
        .filter_map(|n| bottom_gap_completion(origin, n).map(|value| (n, value)))
        .max_by(|a, b| a.1.0.cmp(&b.1.0).then_with(|| a.1.1.total_cmp(&b.1.1)))
        .map(|(node, _)| Policy {
            choice: node.first,
            continuation: None,
            value: node.value,
        })
}
fn bottom_gap_completion(b: Board, node: &Node) -> Option<(bool, f64)> {
    let choice = node.second.unwrap_or(node.first);
    // The board immediately before this spawn is needed to distinguish
    // delivery of an existing tile from filling the gap with a new 2/4.
    let mut slid = node.board;
    slid.0[choice.cell] = 0;
    let delivered = slid.0[15] != 0;
    (node.board.0[12..15] == b.0[12..15]
        && node.board.0[15] != 0
        && node.board.0[15] <= b.0[14]
        && !node.board.is_over()
        && ((delivered && disorder(slid) <= disorder(b)) || fills_bottom_gap(slid, node.board)))
    .then_some((
        delivered,
        evaluate(node.board)
            - disorder(node.board) as f64 * 32.0
            - if choice.exponent == 2 { 180.0 } else { 0.0 },
    ))
}
fn policy(b: Board, width: usize, depth: usize) -> Option<Policy> {
    if let Some(plan) = corner_recovery_policy(b, width, depth) {
        return Some(plan);
    }
    if let Some(plan) = bottom_prefix_repair_policy(b) {
        return Some(plan);
    }
    if b.0[13] > b.0[14] + 1
        && let Some(plan) = tail_carry_policy(b)
    {
        return Some(plan);
    }
    if let Some(plan) = horizontal_carry_policy(b) {
        return Some(plan);
    }
    if let Some(plan) = small_tail_merge_policy(b) {
        return Some(plan);
    }
    if let Some(plan) = bottom_join_policy(b, width, depth) {
        return Some(plan);
    }
    if let Some(plan) = tail_carry_policy(b) {
        return Some(plan);
    }
    if let Some(plan) = bottom_gap_policy(b) {
        return Some(plan);
    }
    search_policy(b, width, depth)
}
fn bottom_join_policy(b: Board, width: usize, depth: usize) -> Option<Policy> {
    if b.0[12] < 4 || b.0.iter().any(|&e| e > b.0[12]) {
        return None;
    }
    if b.0[12] == b.0[13]
        || (b.0[13] > 0 && b.0[13] == b.0[14])
        || (b.0[14] > 0 && b.0[14] == b.0[15])
    {
        let slid = b.slide(Direction::Left)?.0;
        if (12..15).all(|i| slid.0[i] <= b.0[i]) {
            return None;
        }
        return policy_for_direction(b, Direction::Left, width, depth);
    }
    None
}
fn corner_recovery_policy(b: Board, width: usize, depth: usize) -> Option<Policy> {
    let max = *b.0.iter().max().unwrap();
    if max < 4 || b.0[12] == max {
        return None;
    }
    let mut layer = Vec::new();
    children(b, None, None, &mut layer);
    layer.retain(|n| n.board.0[12] >= max && !n.board.is_over());
    let fills_gap = |n: &Node| {
        let mut slid = n.board;
        slid.0[n.first.cell] = 0;
        fills_bottom_gap(slid, n.board)
    };
    if layer.iter().any(fills_gap) {
        layer.retain(fills_gap);
    }
    search_layer(layer, width, depth)
}
fn search_policy(b: Board, width: usize, depth: usize) -> Option<Policy> {
    profile_scope!("raw.search");
    let mut layer = Vec::new();
    children(b, None, None, &mut layer);
    search_layer(layer, width, depth)
}
fn policy_for_direction(
    b: Board,
    direction: Direction,
    width: usize,
    depth: usize,
) -> Option<Policy> {
    let mut layer = Vec::new();
    children(b, None, None, &mut layer);
    layer.retain(|node| node.first.direction == direction && !node.board.is_over());
    search_layer(layer, width, depth)
}
fn policy_for_choice(b: Board, choice: Choice, width: usize, depth: usize) -> Option<Policy> {
    let mut layer = Vec::new();
    children(b, None, None, &mut layer);
    layer.retain(|node| node.first == choice && !node.board.is_over());
    search_layer(layer, width, depth)
}
fn search_layer(layer: Vec<Node>, width: usize, depth: usize) -> Option<Policy> {
    search_layer_in_goal(layer, width, depth, None)
}
fn search_layer_in_goal(
    mut layer: Vec<Node>,
    width: usize,
    depth: usize,
    goal: Option<AssemblyArea>,
) -> Option<Policy> {
    profile_scope!("raw.layer");
    let mut fallback = None;
    for level in 0..depth.max(1) {
        layer.sort_unstable_by(|a, b| b.value.total_cmp(&a.value));
        let mut seen = rustc_hash::FxHashSet::default();
        layer.retain(|n| seen.insert(n.board));
        layer.truncate(width.max(1));
        if layer.is_empty() {
            return fallback;
        }
        fallback = Some(Policy {
            choice: layer[0].first,
            continuation: layer[0].second,
            value: goal.map_or(layer[0].value, |area| area.root.value(layer[0].board)),
        });
        if level + 1 == depth.max(1) {
            return Some(Policy {
                choice: layer[0].first,
                continuation: layer[0].second,
                value: goal.map_or(layer[0].value, |area| area.root.value(layer[0].board)),
            });
        }
        let mut next = Vec::with_capacity(width * 128);
        for node in layer {
            if let Some(goal) = goal {
                goal.children(node.board, Some(node.first), node.second, &mut next);
            } else {
                children(node.board, Some(node.first), node.second, &mut next);
            }
        }
        layer = next;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_selection_matches_full_sort_including_equal_scores() {
        for length in [0, 1, 2, 127, 128, 129, 511, 4096] {
            let input: Vec<_> = (0..length).rev().map(|i| ((i * 731) % 17, i)).collect();
            for limit in [0, 1, 64, 128, 256, 512] {
                let mut full = input.clone();
                full.sort_unstable();
                full.truncate(limit);
                let mut partial = input.clone();
                retain_best_by(&mut partial, limit, Ord::cmp);
                assert_eq!(full, partial);
            }
        }
    }
    #[test]
    fn open_working_rows_accept_both_spawn_values_at_multiple_positions() {
        // A legal predecessor of the supplied screenshot, not a recovered
        // phone session: DOWN merges the two right-hand 2s into a 4.
        let before =
            Board::from_values([0, 0, 2, 2, 0, 4, 4, 2, 4, 8, 16, 16, 1024, 512, 256, 128])
                .unwrap();
        let (mut c, _, _, _) = fixture();
        c.stop_at = None;
        c.width = 128;
        c.depth = 6;
        let p = c.pending.as_mut().unwrap();
        p.before = before;
        p.choice = Choice {
            direction: Direction::Down,
            cell: 3,
            exponent: 2,
        };
        p.slid = before.slide(Direction::Down).unwrap().0;
        p.wanted = p.slid;
        p.wanted.0[3] = 2;
        let p = *p;
        c.branches = prepare_branches(p, c.width, c.depth);
        eprintln!("OPEN_SPAWNS accepted={:?}", c.plans());
        for cell in [0, 1, 3, 4] {
            for exponent in [1, 2] {
                let mut board = p.slid;
                board.0[cell] = exponent;
                let right = board.slide(Direction::Right).unwrap().0;
                assert_eq!(right.0[12..], before.0[12..]);
                assert_eq!(right.values()[11], 32);
                assert!(right.empty_count() >= 5);
                assert!(
                    c.branches.iter().any(|branch| branch.board == board),
                    "useful spawn rejected: cell={cell} value={}",
                    1u32 << exponent
                );
                let mut observed = c.clone();
                assert!(matches!(
                    observed.decide(board, true, true),
                    Action::Move(_)
                ));
                let turn = observed.completed.expect("alternative must be accepted");
                assert_eq!(turn.after, board);
                assert_eq!(turn.rerolls, 0);
                assert_eq!(turn.choice.cell, cell);
                assert_eq!(turn.choice.exponent, exponent);
            }
        }
    }
    #[test]
    fn extra_space_does_not_excuse_moving_the_protected_corner() {
        let before = Board::from_values([2, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 64, 0, 0, 0]).unwrap();
        let (mut c, _, _, _) = fixture();
        let p = c.pending.as_mut().unwrap();
        p.before = before;
        p.choice = Choice {
            direction: Direction::Right,
            cell: 0,
            exponent: 2,
        };
        p.slid = before.slide(Direction::Right).unwrap().0;
        let mut actual = p.slid;
        actual.0[0] = 2;
        assert!(actual.empty_count() > 3);
        assert_eq!(actual.values()[15], 64);
        assert_eq!(actual.values()[12], 0);
        assert!(roomy::continuation(*p, actual).is_none());
    }
    #[test]
    fn actual_controller_keeps_roomy_alternatives_and_executes_their_witness() {
        let before =
            Board::from_values([0, 0, 2, 2, 0, 4, 4, 2, 4, 8, 16, 16, 1024, 512, 256, 128])
                .unwrap();
        let mut c = Controller::until_game_over();
        c.depth = 6;
        assert_eq!(
            c.decide(before, false, true),
            Action::Move(Direction::Right)
        );
        let p = c.pending.unwrap();
        eprintln!("LIVE_OPEN_PLANS {:?}", c.plans());
        for cell in [0, 1, 2, 4, 5, 8] {
            for exponent in [1, 2] {
                let mut board = p.slid;
                board.0[cell] = exponent;
                assert!(
                    c.branches.iter().any(|b| b.board == board),
                    "missing actual-controller alternative {cell}/{}",
                    1u32 << exponent
                );
                let mut observed = c.clone();
                let Action::Move(d) = observed.decide(board, true, true) else {
                    panic!("useful observed spawn must not request Undo");
                };
                assert_ne!(d, Direction::Up);
                assert_eq!(observed.completed.unwrap().rerolls, 0);
                assert_eq!(board.slide(d).unwrap().0.0[12..], before.0[12..]);
            }
        }
    }
    #[test]
    fn post_carry_bottom_two_is_repaired_before_growing_large_upper_stock() {
        let mut b =
            Board::from_values([0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 8, 4, 8192, 2048, 2, 16]).unwrap();
        let mut c = Controller::with_search(32, 3);
        for turn in 0..5 {
            if b.values()[14] == 4 {
                break;
            }
            assert!(matches!(c.decide(b, turn != 0, true), Action::Move(_)));
            let p = c.pending.unwrap();
            assert_ne!(p.choice.direction, Direction::Up);
            assert_eq!(p.wanted.values()[12..14], [8192, 2048]);
            assert_eq!(p.wanted.values()[15], 16);
            b = p.wanted;
        }
        assert_eq!(b.values()[14], 4);
    }
    #[test]
    fn post_carry_second_bottom_slot_is_repaired_while_later_stock_waits() {
        let b = Board::from_values([0, 0, 0, 0, 0, 0, 0, 0, 8, 2, 32, 4, 8192, 2, 16, 8]).unwrap();
        let mut c = Controller::with_search(32, 3);
        assert_eq!(c.decide(b, false, true), Action::Move(Direction::Down));
        assert_eq!(c.pending.unwrap().wanted.values()[12..16], [8192, 4, 16, 8]);
    }
    #[test]
    fn small_bottom_pairs_join_before_building_more_stock_above_them() {
        let b = Board::from_values([0, 0, 0, 2, 0, 0, 0, 0, 0, 4, 8, 16, 8192, 4, 2, 2]).unwrap();
        let mut c = Controller::with_search(32, 3);
        assert_eq!(c.decide(b, false, true), Action::Move(Direction::Left));
        assert_eq!(c.pending.unwrap().slid.values()[12..16], [8192, 4, 4, 0]);
    }
    #[test]
    fn inner_waiting_sixteen_uses_the_upper_region_to_feed_128() {
        let mut b = Board::from_values([
            0, 0, 0, 2, 64, 64, 8, 4, 16, 128, 256, 1024, 32768, 4096, 2048, 8,
        ])
        .unwrap();
        let root = Assembly::new(b).unwrap();
        let area = root.area(b);
        assert_eq!(area.parent, 9);
        assert_eq!(area.work, 0xff);
        assert_eq!(area.target, 7); // 128; the 16 at [3,1] can wait.
        let mut c = Controller::with_search(32, 3);
        for turn in 0..6 {
            if b.values()[9] == 256 {
                break;
            }
            assert!(matches!(c.decide(b, turn != 0, true), Action::Move(_)));
            let p = c.pending.unwrap();
            assert_ne!(p.choice.direction, Direction::Up);
            assert_eq!(p.wanted.values()[8], 16);
            assert_eq!(p.wanted.values()[10..16], [256, 1024, 32768, 4096, 2048, 8]);
            b = p.wanted;
        }
        assert_eq!(b.values()[9], 256);
    }
    #[test]
    fn nested_waiting_four_feeds_the_next_row_without_touching_the_sixteen() {
        let mut b = Board::from_values([
            8, 8, 0, 2, 64, 32, 16, 4, 16, 128, 256, 1024, 32768, 4096, 2048, 8,
        ])
        .unwrap();
        let root = Assembly::new(b).unwrap();
        let area = root.area(b);
        assert_eq!(area.parent, 6);
        assert_eq!(area.work, 0x7); // Top-right 2 can also wait.
        let mut c = Controller::with_search(32, 3);
        for turn in 0..6 {
            if b.values()[6] == 32 {
                break;
            }
            assert!(matches!(c.decide(b, turn != 0, true), Action::Move(_)));
            let p = c.pending.unwrap();
            assert_ne!(p.choice.direction, Direction::Up);
            assert_eq!(p.wanted.values()[7..16], b.values()[7..16]);
            b = p.wanted;
        }
        assert_eq!(b.values()[6], 32);
    }
    #[test]
    fn capacity_does_not_authorize_a_nonexistent_geometric_route() {
        let b = Board::from_values([
            2, 4, 8, 4, 64, 32, 16, 4, 16, 128, 256, 1024, 32768, 4096, 2048, 8,
        ])
        .unwrap();
        let area = Assembly::new(b).unwrap().area(b);
        assert_eq!(area.parent, 6);
        assert!(area.delivery_policy(b).is_none());
        let mut nodes = Vec::new();
        area.children(b, None, None, &mut nodes);
        assert!(nodes.is_empty()); // Already full: handle this BEFORE this frame.
        assert!(analyze_escape(b).surviving_outcomes > 0); // UP still escapes.
    }
    #[test]
    fn overlapping_waiting_tiles_may_merge_during_a_proven_delivery() {
        let b = Board::from_values([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2048, 2, 8192, 4096, 2048, 2])
            .unwrap();
        let area = Assembly::new(b).unwrap().area(b);
        let p = area.delivery_policy(b).unwrap();
        assert_eq!(p.choice.direction, Direction::Down);
        let mut after = b.slide(p.choice.direction).unwrap().0;
        after.0[p.choice.cell] = p.choice.exponent;
        assert_eq!(after.values()[12..16], [8192, 4096, 4096, 4]);
        assert!(area.delivered(after));
    }
    #[test]
    fn delivery_capacity_does_not_count_stock_in_the_parents_own_row() {
        let b = Board::from_values([
            0, 0, 0, 0, 0, 0, 0, 0, 512, 2, 512, 1024, 8192, 4096, 2048, 4,
        ])
        .unwrap();
        let area = Assembly::new(b).unwrap().area(b);
        assert_eq!(area.parent, 10);
        assert_eq!(area.work, 0xff);
        assert!(area.delivery_policy(b).is_none()); // The lower 512 cannot be lifted.
    }
    #[test]
    fn an_inner_carry_must_not_double_the_first_half_in_the_wrong_column() {
        let b = Board::from_values([2, 0, 0, 4, 0, 0, 0, 512, 4, 8, 2, 512, 8192, 2048, 1024, 2])
            .unwrap();
        let root = Assembly::new(b).unwrap();
        let down = b.slide(Direction::Down).unwrap().0;
        assert_eq!(down.values()[11], 1024); // Legal, but stranded above the wrong column.
        assert!(!root.root_area(b).preserves(b, down));
        let mut fallback = Vec::new();
        children(b, None, None, &mut fallback);
        assert!(!fallback.is_empty());
        assert!(fallback.iter().all(|node| node.board.0[11] == b.0[11]));
        assert!(root.areas(b).iter().all(|area| area.parent != 11));
        let mut c = Controller::with_search(32, 3);
        c.window_goal = two_row::Goal::legacy_route_for_test(b);
        assert!(matches!(c.decide(b, false, true), Action::Move(_)));
        assert!(
            c.pending
                .unwrap()
                .window_goal
                .is_some_and(|goal| goal.is_route())
        );
        assert_primary_pair(b, 731);
    }
    #[test]
    fn a_legacy_unbypassable_delivery_column_grows_its_small_tile_first() {
        let b = Board::from_values([
            4, 0, 0, 2, 4, 16, 8, 4, 16, 128, 256, 1024, 32768, 4096, 2048, 8,
        ])
        .unwrap();
        let area = Assembly::new(b).unwrap().area(b);
        assert_eq!(area.parent, 4);
        assert_eq!(area.target, 2);
        let mut c = Controller::with_search(32, 3);
        // Exercise the earlier local-column policy explicitly. Fresh goals now
        // repair the earlier waiter in the main snake with a complete delivery.
        c.window_goal = two_row::Goal::legacy_route_for_test(b);
        assert_eq!(c.decide(b, false, true), Action::Move(Direction::Down));
        let after = c.pending.unwrap().wanted.values();
        assert_eq!(after[4], 8);
        assert_eq!(after[5..16], b.values()[5..16]);
    }
    #[test]
    fn the_historical_board_repairs_the_earlier_eight_before_growing_sixty_four() {
        assert_primary_pair(
            Board::from_values([
                0, 0, 4, 2, 2, 32, 8, 8, 16, 64, 256, 1024, 32768, 4096, 2048, 8,
            ])
            .unwrap(),
            731,
        );
    }
    // New contract: double an original primary tile before growing
    // unrelated work. Numbered [3,4] may move; all x cells are immutable.
    fn assert_primary_pair(initial: Board, seed: u64) {
        let proof = prepare_snake(initial).expect("complete strict route");
        assert_eq!(proof.recipient, 15);
        let mut game = crate::Game::new(seed);
        game.board = initial;
        let mut c = Controller::with_search(32, 3);
        let mut tag = 1u16 << proof.recipient;
        c.window_goal = two_row::Goal::legacy_route_for_test(initial);
        let mut undo_tag = tag;
        for _ in 0..10_000 {
            let action = c.decide(game.board, game.can_undo(), true);
            if c.completed.is_some()
                && tag == 1 << proof.recipient
                && game.board.values()[proof.recipient] > proof.initial_tile
            {
                return;
            }
            match action {
                Action::Move(d) => {
                    assert!(
                        c.pending
                            .unwrap()
                            .window_goal
                            .is_some_and(|goal| goal.is_route()),
                        "lost route: {:?}, pending {:?}",
                        game.board.values(),
                        c.pending
                    );
                    let (slid, _, next_tag) = game.board.slide_tracking(d, tag).unwrap();
                    for i in 0..16 {
                        if proof.protected & (1 << i) != 0 {
                            assert_eq!(slid.0[i], initial.0[i], "moved x at {i}");
                        }
                    }
                    undo_tag = tag;
                    tag = next_tag;
                    assert!(game.play(d));
                }
                Action::Undo => {
                    assert!(game.undo());
                    tag = undo_tag;
                }
                Action::Stop => panic!("stopped: {:?}", c.status),
            }
            // A rejected random spawn in an empty x must be undone, and
            // may never be accepted as part of the auxiliary certificate.
            if let Some(completed) = c.completed {
                for i in 0..16 {
                    if proof.protected & (1 << i) != 0 {
                        assert_eq!(completed.after.0[i], initial.0[i]);
                    }
                }
            }
        }
        panic!("strict repair did not finish: {:?}", game.board.values());
    }
    fn recursive_work_board() -> Board {
        Board::from_values([
            0, 2, 2, 4, 64, 32, 16, 8, 128, 256, 512, 1024, 8192, 4096, 2048, 2,
        ])
        .unwrap()
    }
    #[test]
    fn the_earlier_main_two_is_not_deferred_for_a_missing_large_half() {
        assert_primary_pair(recursive_work_board(), 7);
    }
    #[test]
    fn the_main_two_is_repaired_with_real_single_undo_and_fixed_x() {
        assert_primary_pair(recursive_work_board(), 731);
        assert_primary_pair(recursive_work_board(), 1945);
    }
    #[test]
    fn empty_x_cells_are_not_spent_to_build_an_unrelated_large_half() {
        let b = Board::from_values([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1024, 8192, 4096, 2048, 2])
            .unwrap();
        // A left swipe would move 1024 into an empty x, and UP would move
        // the fixed bottom anchors. No certificate may silently widen x.
        assert!(prepare_snake(b).is_none());
        assert!(analyze_escape(b).surviving_outcomes > 0);
    }
    #[test]
    fn slot_capacity_uses_pairs_and_requires_space_for_a_new_tile() {
        assert!(can_make_in_cells(&[3, 3], 4)); // 8+8 already makes 16.
        assert!(!can_make_in_cells(&[3, 2], 4));
        assert!(can_make_in_cells(&[3, 2, 0], 4));
        assert!(!can_make_in_cells(&[3, 2, 1], 4)); // Full 8,4,2 cannot spawn.
        assert!(can_make_in_cells(&[3, 1, 0], 4));
        assert!(!can_make_in_cells(&[3, 0], 4));
    }
    #[test]
    fn users_inner_snake_is_ordered_despite_the_waiting_bottom_two() {
        let b = Board::from_values([
            2, 2, 4, 8, 128, 64, 32, 16, 256, 512, 1024, 1024, 8192, 4096, 2048, 2,
        ])
        .unwrap();
        assert!(deferred_corner(b));
        assert_eq!(disorder(b), 0);
        let mut broken = b;
        broken.0.swap(8, 9);
        assert!(disorder(broken) > 0);
        let mut too_large = carry_board([0, 0, 0, 8192]);
        too_large.0[12] = 17;
        too_large.0[13] = 16;
        too_large.0[14] = 14; // Cannot make 16384 from scratch in 12 slots.
        assert!(!deferred_corner(too_large));
    }
    #[test]
    fn the_first_half_is_preserved_while_smaller_work_tiles_can_carry() {
        let mut b = carry_board([0, 512, 512, 1024]);
        b.0[0] = 1;
        let repair = Repair::new(b, b, 0);
        assert!(deferred_corner(b));
        assert!(repair.safe(b));
        assert!(!repair.safe(b.slide(Direction::Left).unwrap().0));
        assert!(repair.safe(b.slide(Direction::Right).unwrap().0));
        let mut nodes = Vec::new();
        children(b, None, None, &mut nodes);
        assert!(!nodes.is_empty());
        assert!(nodes.iter().all(|n| n.board.0[11] >= b.0[11]));
    }
    #[test]
    fn insufficient_parent_capacity_grows_the_waiting_corner_first() {
        let b = Board::from_values([
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4096, 65536, 32768, 16384, 2,
        ])
        .unwrap();
        assert!(!deferred_corner(b));
        assert!(work_focus(b).unwrap().reserved_above.is_some());
        let mut c = Controller::with_search(16, 3);
        assert_eq!(c.decide(b, false, true), Action::Move(Direction::Left));
        let next = c.pending.unwrap().wanted;
        assert_eq!(next.values()[11], 2);
        assert_eq!(c.decide(next, true, true), Action::Move(Direction::Down));
        assert_eq!(
            c.pending.unwrap().slid.values()[12..16],
            [65536, 32768, 16384, 4]
        );
    }
    #[test]
    fn a_canonical_last_carry_reaches_131072_without_moving_the_corner() {
        let mut b = Board::from_values([
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4096, 4096, 65536, 32768, 16384, 8192,
        ])
        .unwrap();
        let mut c = Controller::with_search(16, 3);
        for turn in 0..6 {
            if b.max_tile() == 131072 {
                break;
            }
            let Action::Move(direction) = c.decide(b, turn != 0, true) else {
                panic!("final carry stopped")
            };
            assert_ne!(direction, Direction::Up);
            let p = c.pending.unwrap();
            assert!(p.slid.values()[12] >= b.values()[12]);
            b = p.wanted;
        }
        assert_eq!(b.max_tile(), 131072);
        assert_eq!(c.decide(b, true, true), Action::Stop);
        assert_eq!(c.status, Status::Complete);
    }
    #[test]
    fn a_half_size_corner_remains_part_of_the_normal_snake() {
        let b = Board::from_values([
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2048, 2048, 32768, 16384, 8192, 4096,
        ])
        .unwrap();
        assert!(!deferred_corner(b));
        assert!(tail_carry_policy(b).is_some());
    }
    #[test]
    fn a_finished_inner_carry_is_joined_into_the_bottom_prefix() {
        let b =
            Board::from_values([0, 0, 0, 0, 0, 0, 0, 0, 2, 4, 0, 0, 8192, 4096, 4096, 2]).unwrap();
        let mut c = Controller::with_search(16, 3);
        assert_eq!(c.decide(b, false, true), Action::Move(Direction::Left));
        assert_eq!(c.pending.unwrap().slid.values()[12..16], [8192, 8192, 2, 0]);
    }
    #[test]
    fn capped_corner_tiles_do_not_pretend_to_be_a_bottom_join() {
        let b = Board([1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 31, 31, 4, 2]);
        assert!(b.slide(Direction::Left).is_some());
        assert!(bottom_join_policy(b, 8, 2).is_none());
    }
    fn carry_board(row: [u32; 4]) -> Board {
        Board::from_values([
            0, 0, 0, 0, 0, 0, 0, 0, row[0], row[1], row[2], row[3], 8192, 4096, 2048, 2,
        ])
        .unwrap()
    }
    #[test]
    fn horizontal_spacers_align_a_large_pair_before_down() {
        for row in [
            [0, 0, 1024, 1024],
            [2, 4, 1024, 1024],
            [2, 2, 1024, 1024],
            [2048, 0, 0, 2],
            [2, 4, 0, 2048],
            [2048, 0, 0, 0],
        ] {
            let mut board = carry_board(row);
            let mut c = Controller::with_search(16, 3);
            let mut delivered = false;
            for turn in 0..4 {
                let action = c.decide(board, turn != 0, true);
                let Action::Move(direction) = action else {
                    panic!("row {row:?}: {action:?}")
                };
                assert_ne!(direction, Direction::Up);
                assert_eq!(c.retry_count(), 0);
                let pending = c.pending.unwrap();
                assert_eq!(pending.slid.values()[12..14], [8192, 4096]);
                if direction == Direction::Down {
                    assert_eq!(
                        board.values()[10],
                        2048,
                        "DOWN before vertical alignment: {row:?}"
                    );
                    assert_eq!(pending.slid.values()[14], 4096);
                    assert!(matches!(pending.slid.values()[15], 2 | 4));
                    delivered = true;
                    break;
                }
                assert_eq!(pending.slid.values()[12..16], [8192, 4096, 2048, 2]);
                board = pending.wanted;
            }
            assert!(delivered, "no delivery for {row:?}");
        }
    }
    #[test]
    fn aligned_large_pair_and_matching_small_pair_are_carried_together() {
        let b = carry_board([0, 0, 2048, 2]);
        let plan = horizontal_carry_policy(b).unwrap();
        assert_eq!(plan.choice.direction, Direction::Down);
        assert_eq!(
            b.slide(Direction::Down).unwrap().0.values()[12..16],
            [8192, 4096, 4096, 4]
        );
    }
    #[test]
    fn either_small_right_spacer_is_accepted_without_undo() {
        let before = carry_board([0, 0, 1024, 1024]);
        for exponent in [1, 2] {
            let mut c = Controller::with_search(16, 3);
            assert_eq!(c.decide(before, false, true), Action::Move(Direction::Left));
            let slid = c.pending.unwrap().slid;
            assert_eq!(slid.0[11], 0);
            assert!(
                c.plans()
                    .iter()
                    .any(|p| p.cell == 11 && p.tile == 1 << exponent)
            );
            let mut observed = slid;
            observed.0[11] = exponent;
            assert_eq!(
                c.decide(observed, true, true),
                Action::Move(Direction::Right)
            );
            assert_eq!(c.completed.unwrap().rerolls, 0);
            let wanted = c.pending.unwrap().wanted;
            assert_eq!(c.decide(wanted, true, true), Action::Move(Direction::Down));
            assert_eq!(c.pending.unwrap().slid.values()[14], 4096);
        }
    }
    #[test]
    fn equal_left_spacers_do_not_authorize_premature_down() {
        let b = carry_board([2, 2, 1024, 1024]);
        let slid = b.slide(Direction::Left).unwrap().0;
        assert_eq!(slid.values()[8..12], [4, 2048, 0, 0]);
        let plan = horizontal_carry_policy(slid).unwrap();
        assert_ne!(plan.choice.direction, Direction::Down);
    }
    #[test]
    fn small_spacers_alone_are_not_a_large_pair_delivery() {
        assert!(horizontal_carry_policy(carry_board([2, 4, 16, 2])).is_none());
        let mut b = carry_board([0, 0, 2048, 2]);
        b.0[13] = b.0[14];
        assert!(horizontal_carry_policy(b).is_none());
    }
    #[test]
    fn horizontal_preparation_cannot_build_a_new_maximum_above_the_corner() {
        let mut b = carry_board([0, 0, 1024, 1024]);
        b.0[0] = 13;
        b.0[1] = 13;
        assert!(horizontal_carry_policy(b).is_none());
    }
    #[test]
    fn after_the_large_carry_a_new_two_finishes_the_waiting_small_pair() {
        let b = carry_board([2, 4, 2048, 0]);
        let mut c = Controller::with_search(16, 3);
        assert_eq!(c.decide(b, false, true), Action::Move(Direction::Down));
        let mut observed = c.pending.unwrap().slid;
        assert_eq!(observed.values()[14..16], [4096, 2]);
        assert_eq!(observed.0[11], 0);
        observed.0[11] = 1;
        assert!(
            c.plans()
                .iter()
                .any(|p| p.cell == 11 && p.tile == 2 && p.next_action == Direction::Down)
        );
        assert_eq!(
            c.decide(observed, true, true),
            Action::Move(Direction::Down)
        );
        assert_eq!(
            c.pending.unwrap().slid.values()[12..16],
            [8192, 4096, 4096, 4]
        );
        assert_eq!(c.completed.unwrap().rerolls, 0);
    }
    #[test]
    fn emergency_up_is_followed_by_corner_restoration_when_it_is_available() {
        let board =
            Board::from_values([4, 16, 4, 2, 16, 64, 128, 4, 8192, 1024, 2, 32, 0, 0, 0, 2])
                .unwrap();
        let mut c = Controller::with_search(16, 3);
        assert_eq!(c.decide(board, false, true), Action::Move(Direction::Down));
        assert_eq!(c.pending.unwrap().slid.values()[12], 8192);
    }
    #[test]
    fn a_new_maximum_is_not_built_above_the_anchor_when_a_safe_corner_merge_exists() {
        let board =
            Board::from_values([16, 16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 16, 8, 4, 2]).unwrap();
        assert_eq!(board.slide(Direction::Left).unwrap().0.values()[0], 32);
        let mut nodes = Vec::new();
        children(board, None, None, &mut nodes);
        assert!(nodes.iter().any(|n| n.board.values()[12] == 32));
        assert!(
            nodes
                .iter()
                .all(|n| n.board.0[12] == *n.board.0.iter().max().unwrap())
        );
    }
    #[test]
    fn bottom_row_gap_is_filled_before_farming_the_row_above() {
        for cell in 8..12 {
            let mut board =
                Board::from_values([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4096, 2048, 1024, 0])
                    .unwrap();
            board.0[cell] = 7; // 128 waiting above the unfinished bottom row.
            let mut controller = Controller::until_game_over();
            for turn in 0..2 {
                assert!(
                    matches!(controller.decide(board, turn != 0, true), Action::Move(d) if d != Direction::Up)
                );
                let pending = controller.pending.unwrap();
                board = pending.wanted;
                if board.0[15] != 0 && board.values()[12..15] == [4096, 2048, 1024] {
                    if cell == 11 {
                        assert_eq!(pending.choice.direction, Direction::Down);
                        assert_eq!(pending.slid.0[15], 7);
                    }
                    break;
                }
                assert_eq!(
                    turn, 0,
                    "bottom row still unfinished after two swipes: cell={cell} pending={pending:?}"
                );
            }
            assert_ne!(board.0[15], 0);
            assert_eq!(board.values()[12..15], [4096, 2048, 1024]);
        }
    }
    #[test]
    fn bottom_gap_accepts_both_spawn_values_and_preserves_the_large_prefix() {
        let before =
            Board::from_values([0, 4, 0, 0, 0, 0, 0, 0, 128, 0, 0, 0, 4096, 2048, 1024, 0])
                .unwrap();
        for exponent in [1, 2] {
            let mut c = Controller::until_game_over();
            assert!(matches!(c.decide(before, false, true), Action::Move(_)));
            let p = c.pending.unwrap();
            assert_eq!(p.choice.cell, 15);
            assert_eq!(p.slid.0[12..15], before.0[12..15]);
            assert!(
                c.plans()
                    .iter()
                    .any(|plan| plan.cell == 15 && plan.tile == 1 << exponent)
            );
            let mut actual = p.slid;
            actual.0[15] = exponent;
            assert!(matches!(c.decide(actual, true, true), Action::Move(_)));
            assert_eq!(c.completed.unwrap().rerolls, 0);
        }
    }
    #[test]
    fn bottom_gap_does_not_spawn_a_tiny_blocker_under_an_existing_right_column_tile() {
        let b = Board::from_values([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128, 4096, 2048, 1024, 0])
            .unwrap();
        for exponent in [1, 2] {
            let mut after = b;
            after.0[15] = exponent;
            assert!(!fills_bottom_gap(b, after));
        }
        let chosen = bottom_gap_policy(b).unwrap();
        assert_eq!(chosen.choice.direction, Direction::Down);
        assert_eq!(b.slide(chosen.choice.direction).unwrap().0.0[15], 7);
        let mut too_small = b;
        too_small.0[14] = 3;
        assert!(bottom_gap_policy(too_small).is_none());
    }
    fn finished_boards() -> (Board, Board) {
        (
            Board([2, 2, 4, 5, 9, 8, 7, 6, 10, 11, 12, 13, 17, 16, 15, 14]),
            Board([2, 3, 4, 5, 9, 8, 7, 6, 10, 11, 12, 13, 17, 16, 15, 14]),
        )
    }
    fn rare_rescue_board() -> Board {
        Board::from_values([
            16, 8, 2, 2, 32, 64, 32, 64, 64, 128, 256, 128, 4096, 1024, 512, 8,
        ])
        .unwrap()
    }
    #[test]
    fn an_ideal_final_game_is_complete_even_without_a_live_escape() {
        let (before, after) = finished_boards();
        let report = analyze_escape(before);
        assert_eq!(
            (
                report.legal_directions,
                report.outcomes,
                report.surviving_outcomes
            ),
            (2, 4, 0)
        );
        assert!(report.best.is_none());
        let mut c = Controller::until_game_over();
        assert!(matches!(
            c.decide_with_undo(after, Some(before), true),
            Action::Stop
        ));
        assert_eq!(c.status, Status::Complete);
        assert_eq!(c.retry_count(), 0);
        assert_eq!(c.escape_report.unwrap().outcomes, 4);
    }
    #[test]
    fn rescue_changes_a_doomed_direction_and_retries_until_a_live_spawn() {
        let before = rare_rescue_board();
        let slid = before.slide(Direction::Right).unwrap().0;
        let cell = (0..16).find(|&i| slid.0[i] == 0).unwrap();
        let mut bad = slid;
        bad.0[cell] = 1;
        assert!(bad.is_over());
        let mut c = Controller::until_game_over();
        c.width = 16;
        c.depth = 2;
        c.pending = Some(Pending {
            peak_origin: None,
            before,
            slid,
            wanted: bad,
            choice: Choice {
                direction: Direction::Right,
                cell,
                exponent: 1,
            },
            rerolls: 0,
            restoring: false,
            continuation: None,
            repair: None,
            rescue: false,
            retry_prefix: None,
            row_goal: None,
            window_goal: None,
        });
        assert!(matches!(c.decide(bad, true, true), Action::Undo));
        let report = c.escape_report.unwrap();
        assert_eq!(report.surviving_outcomes, 1);
        assert_eq!(report.best.unwrap().direction, Direction::Left);
        assert!(matches!(
            c.decide(before, true, true),
            Action::Move(Direction::Left)
        ));
        let left = before.slide(Direction::Left).unwrap().0;
        let mut another_bad = left;
        another_bad.0[3] = 1;
        assert!(matches!(c.decide(another_bad, true, true), Action::Undo));
        assert!(matches!(
            c.decide(before, true, true),
            Action::Move(Direction::Left)
        ));
        let mut good = left;
        good.0[3] = 2;
        assert!(!good.is_over());
        assert!(matches!(c.decide(good, true, true), Action::Move(_)));
        let turn = c.completed.unwrap();
        assert_eq!(turn.after, good);
        assert_eq!(turn.rerolls, 2);
        let prefix = turn.retry_prefix.unwrap();
        assert_eq!(prefix.direction, Direction::Right);
        assert_eq!(prefix.count, 1);
    }
    #[test]
    fn a_rescuable_board_at_retry_limit_is_not_reported_impossible() {
        let before = rare_rescue_board();
        let mut bad = before.slide(Direction::Right).unwrap().0;
        let cell = (0..16).find(|&i| bad.0[i] == 0).unwrap();
        bad.0[cell] = 1;
        let mut c = Controller::until_game_over();
        c.retry_limit = 0;
        assert!(matches!(
            c.decide_with_undo(bad, Some(before), true),
            Action::Stop
        ));
        assert_eq!(c.status, Status::RetryLimit);
        assert_eq!(c.escape_report.unwrap().surviving_outcomes, 1);
        c.retry_limit = 4096;
        assert!(matches!(
            c.decide_with_undo(bad, Some(before), false),
            Action::Stop
        ));
        assert_eq!(c.status, Status::UndoDisabled);
        assert!(c.escape_report.unwrap().best.is_some());
    }
    #[test]
    fn unknown_or_unrelated_undo_history_cannot_produce_an_impossibility_claim() {
        let (_, after) = finished_boards();
        let mut c = Controller::until_game_over();
        assert!(matches!(c.decide(after, true, true), Action::Stop));
        assert_eq!(c.status, Status::GameOver);
        assert!(c.escape_report.is_none());
        assert!(matches!(
            c.decide_with_undo(after, Some(rare_rescue_board()), true),
            Action::Stop
        ));
        assert_eq!(c.status, Status::InvalidSpawn);
        assert!(c.escape_report.is_none());
    }
    #[test]
    fn accepting_a_terminal_spawn_records_the_move_and_does_not_waste_undo() {
        let (before, after) = finished_boards();
        let slid = before.slide(Direction::Right).unwrap().0;
        let mut c = Controller::until_game_over();
        c.pending = Some(Pending {
            peak_origin: None,
            before,
            slid,
            wanted: after,
            choice: Choice {
                direction: Direction::Right,
                cell: 0,
                exponent: 2,
            },
            rerolls: 3,
            restoring: false,
            continuation: None,
            repair: None,
            rescue: false,
            retry_prefix: None,
            row_goal: None,
            window_goal: None,
        });
        assert!(matches!(c.decide(after, true, true), Action::Stop));
        assert_eq!(c.status, Status::Complete);
        let turn = c.completed.unwrap();
        assert_eq!(turn.after, after);
        assert_eq!(turn.rerolls, 3);
    }
    #[test]
    fn exhaustive_counts_match_an_independent_legal_swipe_oracle() {
        let mut rng = 7u64;
        for case in 0..512 {
            let b = Board(std::array::from_fn(|i| {
                rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
                if i < case % 4 {
                    0
                } else {
                    (rng >> 32) as u8 % 17 + 1
                }
            }));
            let mut outcomes = 0;
            let mut live = 0;
            for d in Direction::ALL {
                if let Some((slid, _)) = b.slide(d) {
                    for i in 0..16 {
                        if slid.0[i] == 0 {
                            for e in [1, 2] {
                                outcomes += 1;
                                let mut after = slid;
                                after.0[i] = e;
                                if Direction::ALL
                                    .into_iter()
                                    .any(|nd| after.slide(nd).is_some())
                                {
                                    live += 1;
                                }
                            }
                        }
                    }
                }
            }
            let report = analyze_escape(b);
            assert_eq!(
                (report.outcomes, report.surviving_outcomes),
                (outcomes, live)
            );
            assert_eq!(report.best.is_some(), live > 0);
        }
    }
    #[test]
    fn score_mode_continues_past_target_and_stops_only_on_a_terminal_board() {
        let mut c = Controller::until_game_over();
        c.width = 8;
        c.depth = 2;
        let mut b = Board::default();
        b.0[12] = 17;
        b.0[13] = 2;
        assert!(matches!(c.decide(b, false, true), Action::Move(_)));
        c.reset();
        assert_eq!(c.stop_at, None);
        let terminal = Board(std::array::from_fn(|i| i as u8 + 2));
        assert!(terminal.is_over());
        assert!(matches!(c.decide(terminal, true, true), Action::Stop));
        assert_eq!(c.status, Status::GameOver);
    }
    fn fixture() -> (Controller, Board, Board, Board) {
        let before = Board([0, 0, 0, 0, 0, 0, 0, 0, 5, 6, 7, 8, 11, 10, 0, 9]);
        let choice = Choice {
            direction: Direction::Left,
            cell: 0,
            exponent: 2,
        };
        let slid = before.slide(choice.direction).unwrap().0;
        let mut wanted = slid;
        wanted.0[0] = 2;
        let mut wrong = slid;
        wrong.0[15] = 1;
        let c = Controller {
            pending: Some(Pending {
                peak_origin: None,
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
            }),
            ..Controller::default()
        };
        (c, before, wanted, wrong)
    }
    fn rejected_fixture() -> (Controller, Board, Board, Board) {
        let (mut c, _, _, _) = fixture();
        let before = rare_rescue_board();
        let slid = before.slide(Direction::Left).unwrap().0;
        let mut wanted = slid;
        wanted.0[3] = 2;
        let mut wrong = slid;
        wrong.0[3] = 1;
        let p = c.pending.as_mut().unwrap();
        p.before = before;
        p.slid = slid;
        p.wanted = wanted;
        p.choice = Choice {
            direction: Direction::Left,
            cell: 3,
            exponent: 2,
        };
        (c, before, wanted, wrong)
    }
    #[test]
    fn only_the_immediately_preceding_move_is_retried_and_restoration_is_checked() {
        let (mut c, before, _, wrong) = rejected_fixture();
        assert!(matches!(c.decide(wrong, true, true), Action::Undo));
        assert!(matches!(
            c.decide(before, true, true),
            Action::Move(Direction::Left)
        ));
        assert!(matches!(c.decide(wrong, true, true), Action::Undo));
        let mut unrelated = before;
        unrelated.0[0] = 1;
        assert!(matches!(c.decide(unrelated, true, true), Action::Stop));
        assert_eq!(c.status, Status::InvalidRestoration);
    }
    #[test]
    fn undo_permission_and_retry_limit_are_enforced() {
        let (mut c, _, _, wrong) = rejected_fixture();
        assert!(matches!(c.decide(wrong, true, false), Action::Stop));
        assert_eq!(c.status, Status::UndoDisabled);
        let (mut c, before, _, wrong) = rejected_fixture();
        c.retry_limit = 2;
        for _ in 0..2 {
            assert!(matches!(c.decide(wrong, true, true), Action::Undo));
            assert!(matches!(
                c.decide(before, true, true),
                Action::Move(Direction::Left)
            ));
        }
        assert!(matches!(c.decide(wrong, true, true), Action::Stop));
        assert_eq!(c.status, Status::RetryLimit);
    }
    #[test]
    fn stale_or_unrelated_boards_cannot_trigger_undo() {
        let (mut c, before, _, _) = fixture();
        assert!(matches!(c.decide(before, true, true), Action::Stop));
        assert_eq!(c.status, Status::InvalidSpawn);
    }
    #[test]
    fn equivalent_spawn_is_recorded_and_the_proven_bridge_is_executed() {
        let (mut c, _, mut wanted, _) = fixture();
        wanted.0[0] = 0;
        wanted.0[2] = 2;
        c.pending.as_mut().unwrap().wanted = wanted;
        c.pending.as_mut().unwrap().choice.cell = 2;
        c.pending.as_mut().unwrap().continuation = Some(Choice {
            direction: Direction::Down,
            cell: 0,
            exponent: 2,
        });
        let mut equivalent = wanted;
        equivalent.0[2] = 0;
        equivalent.0[6] = 2;
        assert!(matches!(
            c.decide(equivalent, true, true),
            Action::Move(Direction::Down)
        ));
        assert_eq!(c.completed.unwrap().choice.cell, 6);
        assert_eq!(c.pending.unwrap().before, equivalent);
    }
    #[test]
    fn target_is_131072_and_high_tiles_are_not_truncated() {
        let mut b = Board::default();
        b.0[12] = 17;
        let mut c = Controller::default();
        assert!(matches!(c.decide(b, false, true), Action::Stop));
        assert_eq!(c.status, Status::Complete);
        let b = Board([16, 16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(b.slide(Direction::Left).unwrap().0.values()[0], 131072);
    }
    #[test]
    fn planner_considers_both_spawn_values_even_without_existing_twos() {
        let b = Board([0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 2, 0, 11, 10, 9, 8]);
        let mut nodes = Vec::new();
        children(b, None, None, &mut nodes);
        for exponent in [1, 2] {
            assert!(nodes.iter().any(|node| node.first.exponent == exponent));
        }
        let choice = plan(b, 16, 3).unwrap();
        let slid = b.slide(choice.direction).unwrap().0;
        assert_eq!(slid.0[choice.cell], 0);
        assert!(matches!(choice.exponent, 1 | 2));
    }
    #[test]
    fn useful_two_is_accepted_and_replanned_without_undo_or_stale_bridge() {
        let (mut c, _, _, _) = fixture();
        c.pending.as_mut().unwrap().continuation = Some(Choice {
            direction: Direction::Up,
            cell: 1,
            exponent: 2,
        });
        let mut actual = c.pending.unwrap().slid;
        actual.0[0] = 1;
        assert!(matches!(c.decide(actual, true, true), Action::Move(_)));
        let turn = c.completed.unwrap();
        assert_eq!(turn.choice.exponent, 1);
        assert_eq!(turn.rerolls, 0);
        assert_eq!(c.pending.unwrap().before, actual);
        assert!(c.pending.unwrap().repair.is_some() || c.pending.unwrap().continuation.is_some());
    }
    #[test]
    fn unplanned_four_at_an_ordered_tail_is_accepted() {
        let (mut c, _, _, _) = fixture();
        let mut actual = c.pending.unwrap().slid;
        actual.0[2] = 2;
        assert!(matches!(c.decide(actual, true, true), Action::Move(_)));
        assert_eq!(c.completed.unwrap().choice.cell, 2);
        assert_eq!(c.completed.unwrap().rerolls, 0);
    }
    #[test]
    fn working_space_allows_a_two_before_a_four_but_not_before_an_eight() {
        let mut slid = Board::default();
        slid.0[12] = 10;
        slid.0[8] = 2;
        let mut after = slid;
        after.0[11] = 1;
        assert!(useful_spawn(slid, after));
        slid.0[8] = 3;
        after.0[8] = 3;
        assert!(!useful_spawn(slid, after));
    }
    #[test]
    fn a_waiting_small_corner_is_allowed_when_the_inner_snake_has_capacity() {
        let slid = Board([0, 0, 0, 0, 0, 0, 0, 0, 3, 4, 5, 6, 10, 9, 8, 0]);
        for exponent in [1, 2] {
            let mut after = slid;
            after.0[15] = exponent;
            assert!(deferred_corner(after));
            assert!(useful_spawn(slid, after));
        }
    }
    #[test]
    fn crowded_board_rejects_lone_two_but_accepts_a_mergeable_pair() {
        let slid = Board([0, 0, 2, 3, 7, 6, 5, 4, 8, 9, 10, 11, 15, 14, 13, 12]);
        let mut after = slid;
        after.0[1] = 1;
        assert!(!useful_spawn(slid, after));
        let mut paired = slid;
        paired.0[0] = 1;
        let mut after = paired;
        after.0[1] = 1;
        assert!(useful_spawn(paired, after));
    }
    #[test]
    fn tracked_two_is_merged_into_four_then_joins_a_four_instead_of_undo() {
        let before =
            Board::from_values([0, 0, 0, 0, 0, 4, 0, 0, 0, 8, 2, 0, 64, 32, 16, 8]).unwrap();
        let slid = before.slide(Direction::Left).unwrap().0;
        let choice = Choice {
            direction: Direction::Left,
            cell: 10,
            exponent: 2,
        };
        let mut wanted = slid;
        wanted.0[10] = 2;
        let mut actual = slid;
        actual.0[10] = 1;
        assert!(
            !useful_spawn(slid, actual),
            "old static rule would reject this 2"
        );
        let mut c = Controller::until_game_over();
        c.pending = Some(Pending {
            peak_origin: None,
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
        });
        let mut action = c.decide(actual, true, true);
        assert_eq!(c.completed.unwrap().choice.exponent, 1);
        let mut tracked = 1 << 10;
        let mut saw_four = false;
        for _ in 0..3 {
            let Action::Move(d) = action else {
                panic!("repair must move, not Undo: {action:?}");
            };
            assert_ne!(d, Direction::Up);
            let (next, _, mask) = actual.slide_tracking(d, tracked).unwrap();
            tracked = mask;
            let exponent = next.0[mask.trailing_zeros() as usize];
            saw_four |= exponent == 2;
            assert_eq!(&next.values()[12..15], &[64, 32, 16]);
            if exponent >= 3 {
                assert!(saw_four);
                return;
            }
            actual = c.pending.unwrap().wanted;
            action = c.decide(actual, true, true);
        }
        panic!("tracked 2 did not reach 8");
    }
    #[test]
    fn repair_never_moves_the_large_snake_prefix_to_merge_an_unrelated_pair() {
        let slid =
            Board::from_values([0, 0, 0, 0, 0, 0, 0, 0, 32, 64, 128, 256, 2048, 1024, 512, 0])
                .unwrap();
        let mut actual = slid;
        actual.0[15] = 1;
        assert!(repair_policy(actual, Repair::new(slid, actual, 15)).is_none());
    }
    #[test]
    fn tracking_follows_the_correct_pair_in_all_four_directions() {
        for d in Direction::ALL {
            let indices = match d {
                Direction::Left => [0, 1, 2, 3],
                Direction::Right => [3, 2, 1, 0],
                Direction::Down => [12, 8, 4, 0],
                Direction::Up => [0, 4, 8, 12],
            };
            let mut b = Board::default();
            for i in indices {
                b.0[i] = 1;
            }
            let (next, score, tracked) = b.slide_tracking(d, 1 << indices[2]).unwrap();
            assert_eq!(tracked, 1 << indices[1]);
            assert_eq!(next.0[indices[1]], 2);
            assert_eq!(score, 8);
        }
    }
    #[test]
    fn ordinary_plans_keep_the_anchor_and_reserve_up_for_emergencies() {
        let b = Board::from_values([2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 64, 32, 0, 16]).unwrap();
        let mut nodes = Vec::new();
        children(b, None, None, &mut nodes);
        assert!(!nodes.is_empty());
        assert!(
            nodes
                .iter()
                .all(|n| n.first.direction != Direction::Up && n.board.0[12] >= 6)
        );
        let b = Board::from_values([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 64, 32, 16, 8]).unwrap();
        nodes.clear();
        children(b, None, None, &mut nodes);
        assert!(!nodes.is_empty());
        assert!(nodes.iter().all(|n| n.first.direction == Direction::Up));
    }
    #[test]
    fn several_two_and_four_outcomes_have_plans_before_the_swipe() {
        let (mut c, _, wanted, _) = fixture();
        let p = c.pending.unwrap();
        c.branches = prepare_branches(p, 8, 2);
        assert!(c.plans().len() > 2);
        for exponent in [1, 2] {
            let branch = c
                .branches
                .iter()
                .find(|b| b.spawn.exponent == exponent && b.board != wanted)
                .unwrap()
                .clone();
            assert!(branch.board.is_spawn_of(p.slid));
            assert!(!branch.board.is_over());
            assert!(branch.board.slide(branch.next.choice.direction).is_some());
            let mut observed = c.clone();
            assert!(matches!(
                observed.decide(branch.board, true, false),
                Action::Move(_)
            ));
            let accepted = observed.completed.unwrap();
            assert_eq!(accepted.choice.exponent, exponent);
            assert_eq!(accepted.rerolls, 0);
        }
    }
    #[test]
    fn undo_is_used_only_when_no_cached_plan_matches_and_keeps_the_other_plans() {
        let (mut c, before, wanted, _) = fixture();
        c.branches = prepare_branches(c.pending.unwrap(), 8, 2);
        let excluded = c
            .branches
            .iter()
            .find(|b| b.board != wanted && b.spawn.exponent == 2)
            .unwrap()
            .board;
        c.branches.retain(|b| b.board != excluded);
        let plans = c.plans();
        assert_eq!(c.decide(excluded, true, true), Action::Undo);
        assert_eq!(c.plans(), plans);
        assert!(matches!(c.decide(before, true, true), Action::Move(_)));
        assert_eq!(c.plans(), plans);
        let accepted = c.branches.iter().find(|b| b.board != wanted).unwrap().board;
        assert!(matches!(c.decide(accepted, true, true), Action::Move(_)));
        assert_eq!(c.completed.unwrap().rerolls, 1);
    }
    fn right_example() -> Pending {
        let before = Board::from_values([
            0, 0, 4, 0, 2, 8, 4, 16, 32, 64, 128, 256, 4096, 2048, 1024, 512,
        ])
        .unwrap();
        let slid = before.slide(Direction::Right).unwrap().0;
        let mut wanted = slid;
        wanted.0[2] = 2;
        Pending {
            peak_origin: None,
            before,
            slid,
            wanted,
            choice: Choice {
                direction: Direction::Right,
                cell: 2,
                exponent: 2,
            },
            rerolls: 0,
            restoring: false,
            // A real, legal DOWN plan on the wanted board, but one which
            // misses the fact that a different RIGHT plan also works.
            continuation: Some(Choice {
                direction: Direction::Down,
                cell: 0,
                exponent: 2,
            }),
            repair: None,
            rescue: false,
            retry_prefix: None,
            row_goal: None,
            window_goal: None,
        }
    }
    #[test]
    fn right_followup_accepts_fours_in_all_three_cells_and_twos_in_the_left_two() {
        let p = right_example();
        assert!(p.wanted.slide(Direction::Down).is_some());
        let branches = prepare_branches(p, 8, 2);
        for (cell, exponent) in [(0, 2), (1, 2), (2, 2), (0, 1), (1, 1)] {
            let mut actual = p.slid;
            actual.0[cell] = exponent;
            if exponent == 2 && actual != p.wanted {
                assert!(!useful_spawn(p.slid, actual));
                assert_ne!(
                    actual.slide(Direction::Down),
                    p.wanted.slide(Direction::Down)
                );
                assert_eq!(
                    actual.slide(Direction::Right),
                    p.wanted.slide(Direction::Right)
                );
            }
            let branch = branches
                .iter()
                .find(|b| b.board == actual)
                .unwrap_or_else(|| {
                    panic!(
                        "missing row 1 column {} tile {}",
                        cell + 1,
                        1u32 << exponent
                    )
                });
            if actual != p.wanted {
                // RIGHT is still a valid equivalent bridge. Under pressure
                // the new guard may instead pin an earlier MAIN delivery.
                assert_eq!(
                    alternative_bridge(p, actual, cell, exponent, 8, 2)
                        .unwrap()
                        .choice
                        .direction,
                    Direction::Right
                );
                let mut c = Controller::until_game_over();
                c.pending = Some(p);
                c.branches = branches.clone();
                assert_eq!(
                    c.decide(actual, true, true),
                    Action::Move(branch.next.choice.direction)
                );
                assert_eq!(c.completed.unwrap().rerolls, 0);
            }
        }
    }
    #[test]
    fn equivalent_bridges_are_not_specific_to_the_top_row_or_right_direction() {
        for direction in [Direction::Left, Direction::Right, Direction::Down] {
            let mut before = Board::default();
            before.0[5] = 2;
            let slid = before.slide(direction).unwrap().0;
            let line = match direction {
                Direction::Left | Direction::Right => [4, 5, 6, 7],
                _ => [1, 5, 9, 13],
            };
            let empty: Vec<_> = line.into_iter().filter(|&i| slid.0[i] == 0).collect();
            let mut wanted = slid;
            wanted.0[empty[0]] = 2;
            let p = Pending {
                peak_origin: None,
                before,
                slid,
                wanted,
                choice: Choice {
                    direction,
                    cell: empty[0],
                    exponent: 2,
                },
                rerolls: 0,
                restoring: false,
                continuation: None,
                repair: None,
                rescue: false,
                retry_prefix: None,
                row_goal: None,
                window_goal: None,
            };
            for &cell in &empty[1..] {
                let mut actual = slid;
                actual.0[cell] = 2;
                let bridge = alternative_bridge(p, actual, cell, 2, 8, 2).unwrap();
                assert_eq!(bridge.choice.direction, direction);
                assert_eq!(actual.slide(direction), wanted.slide(direction));
            }
        }
    }
    #[test]
    fn a_two_is_not_treated_as_an_equivalent_four_when_it_spends_the_last_working_slot() {
        let mut p = right_example();
        p.before.0[..4].copy_from_slice(&[0, 2, 0, 3]);
        p.slid = p.before.slide(Direction::Right).unwrap().0;
        p.wanted = p.slid;
        p.wanted.0[1] = 2;
        p.choice.cell = 1;
        let mut actual_four = p.slid;
        actual_four.0[0] = 2;
        assert!(alternative_bridge(p, actual_four, 0, 2, 8, 2).is_some());
        let mut actual_two = p.slid;
        actual_two.0[0] = 1;
        assert_eq!(
            actual_two.slide(Direction::Right).unwrap().0.empty_count(),
            1
        );
        assert!(alternative_bridge(p, actual_two, 0, 1, 8, 2).is_none());
    }
    #[test]
    fn useful_twos_keep_the_three_right_bridge_and_can_feed_the_earlier_main_pair() {
        let p = right_example();
        let mut actual = p.slid;
        actual.0[0] = 1;
        let branches = prepare_branches(p, 8, 2);
        assert!(branches.iter().any(|branch| branch.board == actual));
        let mut c = Controller::until_game_over();
        c.pending = Some(p);
        c.branches = branches;
        assert!(matches!(c.decide(actual, true, true), Action::Move(_)));
        assert_eq!(c.completed.unwrap().rerolls, 0);
        assert!(
            c.pending
                .unwrap()
                .window_goal
                .is_some_and(|g| g.preparation_recipient() == Some(4))
        );
        // Independently retain the useful horizontal 2 -> 4 -> 8 bridge;
        // current MAIN priority may execute DOWN before using this bridge.
        for _ in 0..3 {
            actual = actual.slide(Direction::Right).unwrap().0;
            assert_eq!(actual.0[1], 0);
            actual.0[1] = 1;
        }
        assert_eq!(actual.values()[3], 8);
    }
}
