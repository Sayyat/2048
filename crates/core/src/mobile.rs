//! Phone closed loop: validate each physical swipe/Undo before advancing Apex.
use crate::{
    Action, Board, Direction,
    apex::{self, Status},
};
use serde::Deserialize;
pub const SCREEN_MISMATCH: &str = "screen does not match the previous swipe; pause and recalibrate";
pub const UNDO_MISMATCH: &str = "Undo did not restore the previous board; paused";
#[derive(Clone, Copy)]
enum Pending {
    Move(Board, Direction),
    Undo(Board),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TerminalSpawn {
    cell: usize,
    tile: u32,
}
pub struct MobileSession {
    controller: apex::Controller,
    pending: Option<Pending>,
    undos: u32,
    observed: Option<Board>,
}
impl Default for MobileSession {
    fn default() -> Self {
        Self {
            controller: apex::Controller::until_game_over(),
            pending: None,
            undos: 0,
            observed: None,
        }
    }
}
impl MobileSession {
    fn observe_terminal_spawn(
        &mut self,
        spawn: TerminalSpawn,
        can_undo: bool,
        allow: bool,
    ) -> Result<Action, String> {
        if self.controller.terminal_finish_cell() != Some(spawn.cell)
            || !matches!(spawn.tile, 2 | 4)
        {
            return Err(SCREEN_MISMATCH.into());
        }
        let Some(Pending::Move(before, direction)) = self.pending else {
            return Err("no owned terminal swipe".into());
        };
        let mut board = before.slide(direction).ok_or(SCREEN_MISMATCH)?.0;
        if board.empty_count() != 1 || board.0[spawn.cell] != 0 {
            return Err(SCREEN_MISMATCH.into());
        }
        board.0[spawn.cell] = if spawn.tile == 2 { 1 } else { 2 };
        if !board.is_over() {
            return Err(SCREEN_MISMATCH.into());
        }
        self.decide(board, can_undo, allow)
    }
    pub fn recover_terminal(&mut self, can_undo: bool, allow: bool) -> Result<Action, String> {
        let before = match self.pending {
            Some(Pending::Move(before, _)) => Some(before),
            Some(Pending::Undo(_)) => return Err(UNDO_MISMATCH.into()),
            None => None,
        };
        let action = self
            .controller
            .recover_terminal_overlay(can_undo && before.is_some(), allow);
        self.pending = match action {
            Action::Undo => {
                self.undos += 1;
                Some(Pending::Undo(before.ok_or("no owned Undo position")?))
            }
            Action::Stop => None,
            Action::Move(_) => return Err("invalid terminal recovery".into()),
        };
        self.observed = None;
        Ok(action)
    }
    pub fn decide(&mut self, board: Board, can_undo: bool, allow: bool) -> Result<Action, String> {
        let before = match self.pending {
            Some(Pending::Move(before, d)) => {
                let slid = before.slide(d).ok_or("internal illegal move")?.0;
                if !board.is_spawn_of(slid) {
                    return Err(SCREEN_MISMATCH.into());
                }
                Some(before)
            }
            Some(Pending::Undo(before)) => {
                if board != before {
                    return Err(UNDO_MISMATCH.into());
                }
                None
            }
            None => None,
        };
        let action = self
            .controller
            .decide(board, can_undo && before.is_some(), allow);
        self.pending = match action {
            Action::Move(d) => Some(Pending::Move(board, d)),
            Action::Undo => {
                self.undos += 1;
                Some(Pending::Undo(before.ok_or("no owned Undo position")?))
            }
            Action::Stop => None,
        };
        self.observed = Some(board);
        Ok(action)
    }
    pub fn json(&mut self, input: &str) -> Result<String, String> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            tiles: Option<[u32; 16]>,
            #[serde(default)]
            terminal: bool,
            terminal_spawn: Option<TerminalSpawn>,
            can_undo: bool,
            allow_reroll: bool,
            #[serde(default = "default_depth")]
            depth: usize,
            #[serde(default = "default_width")]
            beam_width: usize,
        }
        fn default_depth() -> usize {
            apex::Controller::default().depth
        }
        fn default_width() -> usize {
            apex::Controller::default().width
        }
        let r: Request = serde_json::from_str(input).map_err(|e| e.to_string())?;
        if !(1..=12).contains(&r.depth) || !(1..=512).contains(&r.beam_width) {
            return Err("invalid Apex search limits".into());
        }
        self.controller.depth = r.depth;
        self.controller.width = r.beam_width;
        let action = if r.terminal {
            if r.tiles.is_some() {
                return Err("terminal observations cannot contain guessed tiles".into());
            }
            if let Some(spawn) = r.terminal_spawn {
                self.observe_terminal_spawn(spawn, r.can_undo, r.allow_reroll)?
            } else {
                self.recover_terminal(r.can_undo, r.allow_reroll)?
            }
        } else {
            if r.terminal_spawn.is_some() {
                return Err("terminal_spawn requires terminal observation".into());
            }
            let b =
                Board::from_values(r.tiles.ok_or("tiles are required")?).map_err(str::to_string)?;
            self.decide(b, r.can_undo, r.allow_reroll)?
        };
        let reason = match self.controller.status {
            Status::NoEscape => "no_one_undo_escape",
            Status::GameOver => "undo_position_unknown",
            Status::RetryLimit => "retry_limit",
            Status::UndoDisabled => "undo_disabled",
            Status::Complete => "target_reached",
            Status::NoPlan => "no_legal_moves",
            Status::InvalidSpawn | Status::InvalidRestoration => "verification_failed",
            _ => "",
        };
        let wanted=self.controller.wanted().map(|c|serde_json::json!({"row":c.cell/4+1,"column":c.cell%4+1,"cell":c.cell,"tile":1u32<<c.exponent}));
        let repair=self.controller.repair_target().map(|(cell,target)|serde_json::json!({"cell":cell,"row":cell/4+1,"column":cell%4+1,"target":target}));
        let plans = self.controller.plans();
        let info = self
            .observed
            .map(|board| self.controller.strategy_info(board));
        let activity = info.map(|info| match info.activity {
            apex::StrategyActivity::Planning => "Planning",
            apex::StrategyActivity::BuildingPair => "Building pair",
            apex::StrategyActivity::DeliveringPair => "Delivering pair",
            apex::StrategyActivity::RepairingSnake => "Repairing snake",
            apex::StrategyActivity::RestoringMove => "Restoring move",
            apex::StrategyActivity::FinishingTail => "Finishing tail",
            apex::StrategyActivity::KeepingSpace => "Keeping space",
            apex::StrategyActivity::Complete => "Complete",
            apex::StrategyActivity::Stopped => "Stopped",
        });
        let strategy_info = info.map(|info| {
            serde_json::json!({
                "target": info.target, "result": info.result, "activity": activity,
            })
        });
        Ok(serde_json::json!({"strategy":"apex","action":match action{Action::Move(d)=>d.name(),Action::Undo=>"UNDO",Action::Stop=>"STOP"},"accepted_turn":self.controller.completed.is_some(),"undos":self.undos,"search":{"depth":self.controller.depth,"beam_width":self.controller.width},"retry":{"attempts":if self.controller.status==Status::RetryLimit{self.controller.retry_limit}else{self.controller.retry_count()},"limit":self.controller.retry_limit},"wanted":wanted,"plans":plans,"repair":repair,"escape":self.controller.escape_report,"terminal_finish_cell":self.controller.terminal_finish_cell(),"observed_tiles":self.observed.map(Board::values),"strategy_info":strategy_info,"stop_reason":if action==Action::Stop{reason}else{""}}).to_string())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Game;
    #[test]
    fn phone_defaults_and_decisions_match_the_desktop_controller() {
        let mut phone = MobileSession::default();
        let mut desktop = apex::Controller::until_game_over();
        let mut game = Game::new(7);
        for _ in 0..80 {
            let request = serde_json::json!({
                "tiles": game.board.values(), "can_undo": game.can_undo(), "allow_reroll": true,
            });
            let reply: serde_json::Value =
                serde_json::from_str(&phone.json(&request.to_string()).unwrap()).unwrap();
            let action = desktop.decide(game.board, game.can_undo(), true);
            assert_eq!(reply["search"]["depth"], desktop.depth);
            assert_eq!(reply["search"]["beam_width"], desktop.width);
            assert_eq!(
                reply["observed_tiles"],
                serde_json::json!(game.board.values())
            );
            assert_eq!(
                phone.controller.strategy_info(game.board),
                desktop.strategy_info(game.board)
            );
            let expected = match action {
                Action::Move(d) => d.name(),
                Action::Undo => "UNDO",
                Action::Stop => "STOP",
            };
            assert_eq!(reply["action"], expected);
            match action {
                Action::Move(d) => assert!(game.play(d)),
                Action::Undo => assert!(game.undo()),
                Action::Stop => break,
            }
        }
    }
    #[test]
    fn a_visible_final_spawn_finishes_the_hidden_terminal_board() {
        let before = Board([2, 2, 4, 5, 9, 8, 7, 6, 10, 11, 12, 13, 17, 16, 15, 14]);
        let mut s = MobileSession::default();
        let request = serde_json::json!({"tiles":before.values(),"can_undo":true,"allow_reroll":true,"depth":1});
        let first: serde_json::Value =
            serde_json::from_str(&s.json(&request.to_string()).unwrap()).unwrap();
        let cell = first["terminal_finish_cell"]
            .as_u64()
            .expect("owned final cell");
        let bad = serde_json::json!({"terminal":true,"terminal_spawn":{"cell":cell,"tile":2},"can_undo":true,"allow_reroll":true});
        let reply: serde_json::Value =
            serde_json::from_str(&s.json(&bad.to_string()).unwrap()).unwrap();
        assert_eq!(reply["action"], "UNDO");
        let replay: serde_json::Value =
            serde_json::from_str(&s.json(&request.to_string()).unwrap()).unwrap();
        assert_eq!(replay["action"], "RIGHT");
        let good = serde_json::json!({"terminal":true,"terminal_spawn":{"cell":replay["terminal_finish_cell"],"tile":4},"can_undo":true,"allow_reroll":true});
        let reply: serde_json::Value =
            serde_json::from_str(&s.json(&good.to_string()).unwrap()).unwrap();
        assert_eq!(reply["action"], "STOP");
        assert_eq!(reply["stop_reason"], "target_reached");
        assert_eq!(reply["accepted_turn"], true);
        assert_eq!(reply["undos"], 1);
        assert_eq!(reply["strategy_info"]["activity"], "Complete");
        let observed: [u32; 16] = serde_json::from_value(reply["observed_tiles"].clone()).unwrap();
        assert_eq!(observed[cell as usize], 4);
    }

    #[test]
    fn partial_terminal_readings_require_an_owned_single_empty_cell() {
        let mut s = MobileSession::default();
        let unowned = r#"{"terminal":true,"terminal_spawn":{"cell":0,"tile":4},"can_undo":true,"allow_reroll":true}"#;
        assert_eq!(s.json(unowned).unwrap_err(), SCREEN_MISMATCH);
        let before = Board([2, 2, 4, 5, 9, 8, 7, 6, 10, 11, 12, 13, 17, 16, 15, 14]);
        let request = serde_json::json!({"tiles":before.values(),"can_undo":true,"allow_reroll":true,"depth":1});
        let reply: serde_json::Value =
            serde_json::from_str(&s.json(&request.to_string()).unwrap()).unwrap();
        let cell = reply["terminal_finish_cell"].as_u64().unwrap();
        for (bad_cell, bad_tile) in [(16, 4), (cell, 8), (cell, 3)] {
            let bad = serde_json::json!({"terminal":true,"terminal_spawn":{"cell":bad_cell,"tile":bad_tile},"can_undo":true,"allow_reroll":true});
            assert_eq!(s.json(&bad.to_string()).unwrap_err(), SCREEN_MISMATCH);
        }
        assert!(matches!(s.pending, Some(Pending::Move(_, _))));
    }
    fn first(s: &mut MobileSession, g: &Game) -> Direction {
        match s.decide(g.board, true, true).unwrap() {
            Action::Move(d) => d,
            _ => panic!("expected move"),
        }
    }
    #[test]
    fn phone_accepts_a_useful_random_two_without_rerolling() {
        let mut s = MobileSession::default();
        let mut g = Game::new(1);
        let mut action = s.decide(g.board, true, true).unwrap();
        for _ in 0..2000 {
            match action {
                Action::Move(d) => assert!(g.play(d)),
                Action::Undo => assert!(g.undo()),
                Action::Stop => panic!("stopped too early"),
            };
            action = s.decide(g.board, true, true).unwrap();
            if s.controller.completed.is_some() {
                assert_eq!(g.moves, 1);
                assert_eq!(g.board.0.iter().filter(|&&e| e == 1).count(), 1);
                assert_eq!(g.undos, 0);
                assert_eq!(s.undos, g.undos);
                return;
            }
        }
        panic!("no accepted turn");
    }
    #[test]
    fn stale_frame_does_not_consume_a_pending_move() {
        let mut s = MobileSession::default();
        let mut g = Game::new(1);
        let d = first(&mut s, &g);
        assert_eq!(s.decide(g.board, true, true).unwrap_err(), SCREEN_MISMATCH);
        g.play(d);
        assert!(s.decide(g.board, true, true).is_ok());
    }
    #[test]
    fn wrong_undo_frame_retains_the_restore_check() {
        let mut s = MobileSession::default();
        let (before, d, blocked) = blocked_spawn(&mut s);
        assert_eq!(s.decide(blocked, true, true).unwrap(), Action::Undo);
        assert_eq!(s.decide(blocked, true, true).unwrap_err(), UNDO_MISMATCH);
        assert_eq!(s.decide(before, true, true).unwrap(), Action::Move(d));
    }
    #[test]
    fn terminal_overlay_can_recover_without_inventing_hidden_tiles() {
        let before = Board::from_values([
            16, 8, 2, 2, 32, 64, 32, 64, 64, 128, 256, 128, 4096, 1024, 512, 8,
        ])
        .unwrap();
        let mut s = MobileSession::default();
        assert!(matches!(
            s.decide(before, true, true).unwrap(),
            Action::Move(_)
        ));
        assert_eq!(s.recover_terminal(true, true).unwrap(), Action::Undo);
        assert_eq!(s.recover_terminal(true, true).unwrap_err(), UNDO_MISMATCH);
        assert_eq!(
            s.decide(before, true, true).unwrap(),
            Action::Move(Direction::Left)
        );
    }
    #[test]
    fn no_escape_overlay_stops_without_any_undo() {
        let before = Board([2, 2, 4, 5, 9, 8, 7, 6, 10, 11, 12, 13, 17, 16, 15, 14]);
        let mut s = MobileSession::default();
        assert!(matches!(
            s.decide(before, true, true).unwrap(),
            Action::Move(_)
        ));
        assert_eq!(s.recover_terminal(true, true).unwrap(), Action::Stop);
        assert_eq!(s.controller.status, Status::NoEscape);
        assert_eq!(s.controller.escape_report.unwrap().outcomes, 4);
        assert_eq!(s.undos, 0);
    }
    #[test]
    fn unknown_terminal_never_undoes_user_history() {
        let mut s = MobileSession::default();
        assert_eq!(s.recover_terminal(true, true).unwrap(), Action::Stop);
        assert_eq!(s.controller.status, Status::GameOver);
        assert_eq!(s.undos, 0);
        let reply: serde_json::Value = serde_json::from_str(
            &s.json(r#"{"terminal":true,"can_undo":true,"allow_reroll":true}"#)
                .unwrap(),
        )
        .unwrap();
        assert!(reply["observed_tiles"].is_null());
        assert!(reply["strategy_info"].is_null());
    }
    #[test]
    fn high_tiles_do_not_end_the_phone_game() {
        let mut s = MobileSession::default();
        let b = Board([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 17, 2, 0, 0]);
        assert!(matches!(s.decide(b, true, true).unwrap(), Action::Move(_)));
    }
    #[test]
    fn disabled_undo_is_respected() {
        let mut s = MobileSession::default();
        let (_, _, blocked) = blocked_spawn(&mut s);
        assert_eq!(s.decide(blocked, true, false).unwrap(), Action::Stop);
        assert_eq!(s.controller.status, Status::UndoDisabled);
        assert_eq!(s.undos, 0);
    }
    fn blocked_spawn(s: &mut MobileSession) -> (Board, Direction, Board) {
        // Only LEFT + a new 4 can survive here. A 2 is truly terminal,
        // rather than merely failing an overly restrictive plan filter.
        let before = Board::from_values([
            16, 8, 2, 2, 32, 64, 32, 64, 64, 128, 256, 128, 4096, 1024, 512, 8,
        ])
        .unwrap();
        let Action::Move(d) = s.decide(before, true, true).unwrap() else {
            panic!("expected move");
        };
        let slid = before.slide(d).unwrap().0;
        for cell in 0..16 {
            if slid.0[cell] != 0 {
                continue;
            }
            let mut after = slid;
            after.0[cell] = 1;
            let mut probe = s.controller.clone();
            if probe.decide(after, true, true) == Action::Undo {
                return (before, d, after);
            }
        }
        panic!("fixture has no blocked spawn");
    }
    #[test]
    fn json_limits_and_terminal_tiles_are_rejected() {
        let mut s = MobileSession::default();
        assert!(s.json(r#"{"terminal":true,"tiles":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"can_undo":true,"allow_reroll":true}"#).is_err());
        assert!(
            s.json(r#"{"terminal":true,"can_undo":true,"allow_reroll":true,"beam_width":0}"#)
                .is_err()
        );
    }
}
