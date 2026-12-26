//! Local timings of accepted worker batches; no game strategy changes.
use super::*;
use std::time::{Duration, Instant};
#[derive(Default)]
pub(super) struct Performance {
    batches: u64,
    decisions: u64,
    reused: u64,
    planning: Duration,
    workers: Duration,
    longest: Duration,
    board: [u32; 16],
    last_saved: Option<Instant>,
}
impl Performance {
    pub(super) fn record(&mut self, stats: bot_worker::WorkStats) {
        self.batches += 1;
        self.decisions += stats.decisions;
        self.reused += stats.reused;
        self.planning += stats.planning;
        self.workers += stats.elapsed;
        if stats.longest > self.longest {
            self.longest = stats.longest;
            self.board = stats.longest_board;
        }
    }
    pub(super) fn save(&mut self, path: &std::path::Path, game: &Game, force: bool) {
        if !force
            && self
                .last_saved
                .is_some_and(|t| t.elapsed() < Duration::from_secs(15))
        {
            return;
        }
        let value = serde_json::json!({"scope":"Accepted worker batches in this app session", "batches":self.batches,
            "planning_calls":self.decisions,"reused_actions":self.reused,"planning_seconds":self.planning.as_secs_f64(),
            "worker_seconds":self.workers.as_secs_f64(),"longest_planning_seconds":self.longest.as_secs_f64(),"longest_planning_board":self.board,
            "moves":game.moves,"undos":game.undos,"score":game.score});
        let temp = path.with_extension("performance.tmp");
        if let Ok(bytes) = serde_json::to_vec_pretty(&value)
            && std::fs::write(&temp, bytes).is_ok()
            && std::fs::rename(temp, path.with_extension("performance.json")).is_ok()
        {
            self.last_saved = Some(Instant::now());
        }
    }
}
