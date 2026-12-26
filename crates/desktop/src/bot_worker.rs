use snake2048_core::{Action, Game, apex};
use std::time::{Duration, Instant};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Frame {
    pub(super) board: snake2048_core::Board,
    pub(super) score: u64,
    pub(super) moves: u32,
    pub(super) undos: u32,
    pub(super) masks: [u8; 16],
    pub(super) strategy: apex::StrategyInfo,
    pub(super) direction: Option<snake2048_core::Direction>,
}
impl Frame {
    fn capture(game: &Game, apex: &apex::Controller) -> Self {
        let mut masks = [0; 16];
        for plan in apex.plans() {
            if plan.cell < 16 {
                masks[plan.cell] |= match plan.tile {
                    2 => 1,
                    4 => 2,
                    _ => 0,
                };
            }
        }
        Self {
            board: game.board,
            score: game.score,
            moves: game.moves,
            undos: game.undos,
            masks,
            strategy: apex.strategy_info(game.board),
            direction: apex.wanted().map(|c| c.direction),
        }
    }
}
#[derive(Default)]
pub(super) struct WorkStats {
    pub(super) decisions: u64,
    pub(super) reused: u64,
    pub(super) planning: Duration,
    pub(super) elapsed: Duration,
    pub(super) longest: Duration,
    pub(super) longest_board: [u32; 16],
}
pub(super) struct BotResult {
    pub(super) stats: WorkStats,
    pub(super) revision: u64,
    pub(super) apex: apex::Controller,
    pub(super) action: Action,
    pub(super) game: Game,
}
pub(super) struct BotJob {
    pub(super) revision: u64,
    pub(super) apex: apex::Controller,
    pub(super) game: Game,
    pub(super) reroll: bool,
    pub(super) turbo: bool,
    pub(super) deferred: Option<Action>,
}
impl BotJob {
    #[allow(dead_code)] // Offline benchmarks and tests omit the presentation stream.
    pub(super) fn run(self) -> BotResult {
        self.run_inner(None)
    }
    pub(super) fn run_with_progress(self, frames: std::sync::mpsc::Sender<Frame>) -> BotResult {
        self.run_inner(Some(frames))
    }
    fn run_inner(self, frames: Option<std::sync::mpsc::Sender<Frame>>) -> BotResult {
        let Self {
            revision,
            mut apex,
            mut game,
            reroll,
            turbo,
            mut deferred,
        } = self;
        let start_board = game.board;
        let start_moves = game.moves;
        let began = Instant::now();
        let mut stats = WorkStats::default();
        let mut reported = start_moves;
        let action = {
            let start = std::time::Instant::now();
            loop {
                let action = if let Some(action) = deferred.take() {
                    stats.reused += 1;
                    action
                } else {
                    let planning = Instant::now();
                    let action = apex.decide_with_undo(game.board, game.undo_board(), reroll);
                    let duration = planning.elapsed();
                    stats.decisions += 1;
                    stats.planning += duration;
                    if duration > stats.longest {
                        stats.longest = duration;
                        stats.longest_board = game.board.values();
                    }
                    action
                };
                if apex.completed.is_some() && game.moves > reported {
                    if let Some(sender) = &frames {
                        let _ = sender.send(Frame::capture(&game, &apex));
                    }
                    reported = game.moves;
                }
                if matches!(action, Action::Stop) {
                    break action;
                }
                // Return the already computed next action with its controller.
                // The next batch executes it exactly once before observing a new
                // board; expensive planning is never rolled back and repeated.
                let advanced = game.board != start_board || game.moves != start_moves;
                if apex.completed.is_some()
                    && advanced
                    && (!turbo || start.elapsed() >= std::time::Duration::from_millis(25))
                {
                    break action;
                }
                match action {
                    Action::Move(d) => {
                        assert!(game.play(d));
                    }
                    Action::Undo => {
                        assert!(game.undo());
                    }
                    Action::Stop => break action,
                }
            }
        };
        stats.elapsed = began.elapsed();
        BotResult {
            stats,
            revision,
            apex,
            action,
            game,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn finish_board() -> Game {
        let mut g = Game::new(731);
        g.board = snake2048_core::Board::from_values([
            0, 0, 0, 2, 512, 256, 128, 0, 1024, 2048, 4096, 8192, 131072, 65536, 32768, 16384,
        ])
        .unwrap();
        g
    }
    fn finish(stream: bool) -> (Game, Vec<Frame>) {
        let mut game = finish_board();
        let mut controller = apex::Controller::until_game_over();
        let mut deferred = None;
        let mut all = Vec::new();
        for revision in 0..4096 {
            let job = BotJob {
                revision,
                apex: controller,
                game,
                reroll: true,
                turbo: true,
                deferred,
            };
            let (tx, rx) = std::sync::mpsc::channel();
            // No UI consumes this channel until the worker has returned.
            let result = if stream {
                job.run_with_progress(tx)
            } else {
                job.run()
            };
            if stream {
                all.extend(rx.try_iter());
            }
            game = result.game;
            controller = result.apex;
            if result.action == Action::Stop {
                assert_eq!(controller.status, apex::Status::Complete);
                return (game, all);
            }
            deferred = Some(result.action);
        }
        panic!("fixture did not finish");
    }
    #[test]
    fn streamed_turbo_finishes_without_a_renderer_and_preserves_every_accepted_turn() {
        let (baseline, _) = finish(false);
        let (streamed, frames) = finish(true);
        assert_eq!(
            serde_json::to_value(&baseline).unwrap(),
            serde_json::to_value(&streamed).unwrap()
        );
        assert_eq!(frames.len(), streamed.moves as usize);
        assert_eq!(frames.last().unwrap().board, streamed.board);
        let mut reference = finish_board();
        let mut c = apex::Controller::until_game_over();
        let mut index = 0;
        loop {
            let action = c.decide_with_undo(reference.board, reference.undo_board(), true);
            if c.completed.is_some() {
                assert_eq!(frames[index], Frame::capture(&reference, &c));
                index += 1;
            }
            match action {
                Action::Move(d) => assert!(reference.play(d)),
                Action::Undo => assert!(reference.undo()),
                Action::Stop => break,
            }
        }
        assert_eq!(index, frames.len());
        assert_eq!(
            serde_json::to_value(reference).unwrap(),
            serde_json::to_value(streamed).unwrap()
        );
    }
}
