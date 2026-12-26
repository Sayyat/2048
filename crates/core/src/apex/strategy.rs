//! Read-only presentation of an already selected goal. Never runs a search.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StrategyActivity {
    #[default]
    Planning,
    BuildingPair,
    DeliveringPair,
    RepairingSnake,
    RestoringMove,
    FinishingTail,
    KeepingSpace,
    Complete,
    Stopped,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StrategyInfo {
    /// Existing tile in this displayed board, not a predicted spawn cell.
    pub target: Option<usize>,
    /// Endpoint value; a long carry can require more than one doubling.
    pub result: Option<u32>,
    pub activity: StrategyActivity,
}

impl Controller {
    pub fn strategy_info(&self, board: Board) -> StrategyInfo {
        let mut info = StrategyInfo::default();
        match self.status {
            Status::Complete => {
                info.activity = StrategyActivity::Complete;
                return info;
            }
            Status::Planning => return info,
            Status::Moving | Status::Restoring => {}
            _ => {
                info.activity = StrategyActivity::Stopped;
                return info;
            }
        }
        let goal = if self.mdp_tail.is_some() {
            let reference = self.pending.map_or(board, |p| p.before);
            if tail_finish::is_final9(reference) {
                info.activity = if self.status == Status::Restoring {
                    StrategyActivity::RestoringMove
                } else {
                    StrategyActivity::FinishingTail
                };
                return info;
            }
            Some((4, reference.0[4] + 1, StrategyActivity::DeliveringPair))
        } else if let Some(plan) = &self.main_delivery {
            if plan.finish {
                info.activity = StrategyActivity::FinishingTail;
                return info;
            }
            Some((
                plan.recipient,
                plan.target,
                StrategyActivity::DeliveringPair,
            ))
        } else if let Some(p) = self.pending {
            if let Some(goal) = p.window_goal {
                let Some((cell, result)) = goal.strategy_goal() else {
                    info.activity = StrategyActivity::RepairingSnake;
                    return info;
                };
                Some((
                    cell,
                    result,
                    if goal.is_route() {
                        StrategyActivity::DeliveringPair
                    } else {
                        StrategyActivity::BuildingPair
                    },
                ))
            } else if let Some(goal) = p.row_goal {
                let (cell, result) = goal.strategy_goal();
                Some((cell, result, StrategyActivity::DeliveringPair))
            } else {
                p.repair
                    .map(|r| (r.cell, r.goal, StrategyActivity::RepairingSnake))
            }
        } else {
            None
        };
        if let Some((cell, exponent, activity)) = goal {
            info.result = 1u32.checked_shl(u32::from(exponent));
            info.target = board
                .0
                .get(cell)
                .filter(|&&e| e > 0)
                .filter(|&&e| {
                    info.result
                        .is_some_and(|result| (1u64 << e) < u64::from(result))
                })
                .map(|_| cell);
            info.activity = activity;
        } else {
            info.activity = StrategyActivity::KeepingSpace;
        }
        if self.status == Status::Restoring {
            info.activity = StrategyActivity::RestoringMove;
        }
        info
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shows_the_committed_endpoint_without_guessing_a_target_or_changing_state() {
        let mut c = Controller::until_game_over();
        let mut board = Board::default();
        board.0[9] = 5;
        c.status = Status::Moving;
        c.main_delivery = Some(main_delivery::Plan {
            finish: false,
            options: Vec::new(),
            recipient: 9,
            target: 7,
            fixed: 0,
            steps: std::collections::VecDeque::new(),
        });
        let before = format!("{c:?}");
        assert_eq!(
            c.strategy_info(board),
            StrategyInfo {
                target: Some(9),
                result: Some(128),
                activity: StrategyActivity::DeliveringPair,
            }
        );
        assert_eq!(format!("{c:?}"), before);
        board.0[9] = 0;
        assert_eq!(c.strategy_info(board).target, None);
        c.main_delivery.as_mut().unwrap().finish = true;
        assert_eq!(
            c.strategy_info(board).activity,
            StrategyActivity::FinishingTail
        );
        assert_eq!(c.strategy_info(board).target, None);
        c.reset();
        assert_eq!(c.strategy_info(board), StrategyInfo::default());
    }
}
