//! Standalone, single-threaded counterfactual probes. Restore every shared
//! memo table after each fork, so testing alternatives cannot warm the game.
use super::*;
use std::sync::{Mutex, OnceLock};
thread_local! {static OBSERVE_ONLY:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};}
pub(super) fn observation_only() -> bool {
    OBSERVE_ONLY.with(|v| v.get())
}
struct Observation(bool);
impl Observation {
    fn new(value: bool) -> Self {
        Self(OBSERVE_ONLY.with(|v| v.replace(value)))
    }
}
impl Drop for Observation {
    fn drop(&mut self) {
        OBSERVE_ONLY.with(|v| v.set(self.0));
    }
}
pub(super) type Restore = Box<dyn Fn()>;
pub(super) fn snapshot<T: Clone + Default + 'static>(
    cache: &'static OnceLock<Mutex<T>>,
) -> Restore {
    let saved = cache
        .get()
        .map(|m| m.lock().unwrap().clone())
        .unwrap_or_default();
    Box::new(move || {
        *cache
            .get_or_init(|| Mutex::new(T::default()))
            .lock()
            .unwrap() = saved.clone()
    })
}
struct Memos(Vec<Restore>);
impl Memos {
    fn capture() -> Self {
        let mut memos = two_row::audit_memos();
        memos.extend(mobility::audit_memos());
        memos.extend(prevention::audit_memos());
        memos.extend(row_carry::audit_memos());
        memos.extend(main_delivery::audit_memos());
        memos.extend(tail_finish::audit_memos());
        memos.extend(sealed::audit_memos());
        Self(memos)
    }
    fn restore(&self) {
        for reset in &self.0 {
            reset();
        }
    }
}
impl Drop for Memos {
    fn drop(&mut self) {
        self.restore();
    }
}

#[derive(Serialize)]
pub struct Outcome {
    pub cell: usize,
    pub tile: u32,
    pub accepted: bool,
    pub same_goal_witness: bool,
    pub local_witness: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub witness: Option<serde_json::Value>,
}
#[derive(Serialize)]
pub struct SpawnCase {
    pub before: [u32; 16],
    pub direction: Direction,
    pub empty_after_spawn: u32,
    pub listed: usize,
    pub kind: &'static str,
    pub context: Option<String>,
    pub outcomes: Vec<Outcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<serde_json::Value>,
}
impl Controller {
    pub fn audit_goal_context(&self) -> String {
        let main = self
            .main_delivery
            .as_ref()
            .map(|p| (p.recipient, 1u32 << p.target, p.fixed, p.steps.len()));
        let pending = self.pending;
        format!(
            "main(recipient,value,fixed,remaining)={main:?}; window={:?}; row={:?}; peak={:?}",
            pending.and_then(|p| p.window_goal),
            pending.and_then(|p| p.row_goal),
            pending.and_then(|p| p.peak_origin)
        )
    }
    pub fn roomy_plan_summary(&self) -> Option<(usize, usize)> {
        let p = self.pending?;
        (!p.restoring && p.rerolls == 0 && p.slid.empty_count() >= 4)
            .then(|| (p.slid.empty_count() - 1, self.plans().len()))
    }
    pub fn audit_single_spawn(&self) -> Option<SpawnCase> {
        self.audit_spawn_options(true)
    }
    pub fn audit_spawn_options(&self, only_single: bool) -> Option<SpawnCase> {
        self.audit_options(only_single, 4)
    }
    /// Inspect the existing cheap same-goal joins when only 1-2 cells remain.
    /// This is a counterfactual probe, not a change to production acceptance.
    pub fn audit_tight_spawn_options(&self) -> Option<SpawnCase> {
        if self.pending?.slid.empty_count() > 3 {
            return None;
        }
        self.audit_options(false, 2)
    }
    fn audit_options(&self, only_single: bool, minimum_empty: usize) -> Option<SpawnCase> {
        let p = self.pending?;
        if p.restoring
            || p.rerolls != 0
            || p.slid.empty_count() < minimum_empty
            || (only_single && self.plans().len() != 1)
        {
            return None;
        }
        let memos = Memos::capture();
        let kind = if self.mdp_tail.is_some() {
            "exact_finish"
        } else if let Some(plan) = &self.main_delivery {
            if plan.finish {
                "exact_finish"
            } else {
                "main_delivery"
            }
        } else if p.window_goal.is_some() {
            "window_goal"
        } else if p.row_goal.is_some() {
            "row_goal"
        } else if p.repair.is_some() {
            "repair"
        } else if p
            .peak_origin
            .is_some_and(|b| !prevention::settled(b, p.wanted))
        {
            "peak"
        } else {
            "ordinary"
        };
        let mut outcomes = Vec::new();
        for cell in 0..16 {
            if p.slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                memos.restore();
                let mut board = p.slid;
                board.0[cell] = exponent;
                let mut fork = self.clone();
                let observation = Observation::new(true);
                let _ = fork.decide(board, true, true);
                drop(observation);
                let accepted = fork.completed.is_some_and(|t| t.after == board);
                memos.restore();
                let mut witness = None;
                let same_goal_witness = if accepted {
                    true
                } else if let Some(plan) = &self.main_delivery {
                    if let Some(route) = main_delivery::audit_replan(plan, board) {
                        witness = Some(serde_json::json!({
                            "initial":board.values(),"recipient":route.recipient,
                            "target":1u32<<route.target,"protected":route.fixed,
                            "steps":route.steps.iter().map(|s| serde_json::json!({
                                "before":s.before.values(),"choice":s.choice,"after":s.after.values()
                            })).collect::<Vec<_>>()
                        }));
                        true
                    } else {
                        false
                    }
                } else if let Some(goal) = p.row_goal {
                    goal.expanded_plan(board).is_some()
                } else if let Some(goal) = p.window_goal {
                    goal.branch(p, board, true).is_some()
                } else {
                    false
                };
                memos.restore();
                let relaxed = Pending {
                    window_goal: None,
                    row_goal: None,
                    repair: None,
                    peak_origin: None,
                    ..p
                };
                let local_witness = roomy::continuation(relaxed, board).is_some();
                outcomes.push(Outcome {
                    cell,
                    tile: 1u32 << exponent,
                    accepted,
                    same_goal_witness,
                    local_witness,
                    witness,
                });
            }
        }
        Some(SpawnCase {
            before: p.before.values(),
            direction: p.choice.direction,
            empty_after_spawn: p.slid.empty_count() as u32 - 1,
            listed: self.plans().len(),
            kind,
            context: Some(self.audit_goal_context()),
            outcomes,
            reference: self.main_delivery.as_ref().map(|p| serde_json::json!({
                "recipient":p.recipient,"target":1u32<<p.target,"protected":p.fixed,"finish":p.finish,
                "steps":p.steps.iter().map(|s| serde_json::json!({
                    "before":s.before.values(),"choice":s.choice,"after":s.after.values()
                })).collect::<Vec<_>>()
            })),
        })
    }
}

pub fn audit_tail_domain() -> Vec<SpawnCase> {
    let work = [0, 1, 2, 3, 7];
    let mut cases = Vec::new();
    for key in 0..7usize.pow(5) {
        let mut board = Board::default();
        for (n, &i) in SNAKE.iter().enumerate() {
            board.0[i] = 17 - n as u8;
        }
        let mut code = key;
        for cell in work {
            board.0[cell] = (code % 7) as u8;
            code /= 7;
        }
        if board.empty_count() < 3 || tail_finish::choose(board).is_none() {
            continue;
        }
        let mut controller = Controller::until_game_over();
        let _ = controller.decide(board, false, true);
        if let Some(case) = controller.audit_spawn_options(false) {
            cases.push(case);
        }
    }
    cases
}

pub fn verify_probe_parity() -> usize {
    let ordinary =
        Board::from_values([0, 0, 2, 2, 0, 4, 4, 2, 4, 8, 16, 16, 1024, 512, 256, 128]).unwrap();
    let main = Board::from_values([
        2, 16, 0, 0, 2, 2, 16, 4, 64, 64, 256, 1024, 32768, 16384, 4096, 2048,
    ])
    .unwrap();
    let finish = Board::from_values([
        0, 0, 0, 2, 512, 256, 128, 0, 1024, 2048, 4096, 8192, 131072, 65536, 32768, 16384,
    ])
    .unwrap();
    let mut controllers = Vec::new();
    for board in [ordinary, main, finish] {
        let mut c = Controller::until_game_over();
        c.depth = 6;
        let _ = c.decide(board, false, true);
        controllers.push(c);
    }
    let board = Board::from_values([8, 0, 0, 0, 4, 8, 2, 0, 8, 32, 2, 4, 256, 128, 4, 2]).unwrap();
    let policy = row_carry::policy(board).unwrap();
    let goal = row_carry::goal(board, policy.choice).unwrap();
    let slid = board.slide(policy.choice.direction).unwrap().0;
    let mut wanted = slid;
    wanted.0[policy.choice.cell] = policy.choice.exponent;
    let mut c = Controller::until_game_over();
    c.depth = 6;
    c.pending = Some(Pending {
        before: board,
        slid,
        wanted,
        choice: policy.choice,
        peak_origin: None,
        window_goal: None,
        row_goal: Some(goal),
        rerolls: 0,
        restoring: false,
        continuation: None,
        repair: None,
        rescue: false,
        retry_prefix: None,
    });
    c.branches = prepare_branches(c.pending.unwrap(), 128, 6);
    controllers.push(c);
    let mut count = 0;
    for controller in controllers {
        let p = controller.pending.unwrap();
        let memos = Memos::capture();
        for cell in 0..16 {
            if p.slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let mut board = p.slid;
                board.0[cell] = exponent;
                let mut results = Vec::new();
                for fast in [false, true] {
                    memos.restore();
                    let observation = Observation::new(fast);
                    let mut fork = controller.clone();
                    let _ = fork.decide(board, true, true);
                    drop(observation);
                    results.push(fork.completed.is_some_and(|t| t.after == board));
                }
                assert_eq!(results[0], results[1], "probe parity {cell}/{exponent}");
                count += 1;
            }
        }
    }
    count
}
