//! Complete the binary snake with a real final spawn, even when every
//! outcome is terminal. A live escape always has priority over this finish.
use super::*;

pub(super) fn ideal(b: Board) -> bool {
    let largest = b.0[SNAKE[0]];
    largest >= 16
        && SNAKE
            .iter()
            .enumerate()
            .all(|(n, &cell)| b.0[cell] == largest - n as u8)
}

pub(super) fn completed(board: Board, before: Board) -> bool {
    ideal(board) && analyze_escape(before).best.is_none()
}

pub(super) fn choice(before: Board, preferred: Option<Direction>) -> Option<Choice> {
    let directions = preferred
        .into_iter()
        .chain(Direction::ALL.into_iter().filter(|d| Some(*d) != preferred));
    for direction in directions {
        let Some((slid, _)) = before.slide(direction) else {
            continue;
        };
        for cell in 0..16 {
            if slid.0[cell] != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let mut after = slid;
                after.0[cell] = exponent;
                if ideal(after) && after.is_over() {
                    return Some(Choice {
                        direction,
                        cell,
                        exponent,
                    });
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn before() -> Board {
        Board([2, 2, 4, 5, 9, 8, 7, 6, 10, 11, 12, 13, 17, 16, 15, 14])
    }

    fn committed(before: Board) -> Controller {
        let slid = before.slide(Direction::Right).unwrap().0;
        let mut wanted = slid;
        wanted.0[0] = 1;
        let mut c = Controller::until_game_over();
        c.pending = Some(Pending {
            before,
            slid,
            wanted,
            choice: Choice {
                direction: Direction::Right,
                cell: 0,
                exponent: 1,
            },
            peak_origin: None,
            window_goal: None,
            row_goal: None,
            rerolls: 0,
            restoring: false,
            continuation: None,
            repair: None,
            rescue: false,
            retry_prefix: None,
        });
        c
    }

    #[test]
    fn real_single_undo_retries_the_last_two_until_the_full_snake_is_four() {
        let mut rejected = 0;
        for seed in [7, 731, 1945] {
            let mut game = crate::Game::new(seed);
            game.board = before();
            let mut c = committed(game.board);
            assert!(game.play(Direction::Right));
            let mut done = false;
            for _ in 0..20_000 {
                let action = c.decide(game.board, game.can_undo(), true);
                match action {
                    Action::Undo => {
                        assert_eq!(game.board.values()[0], 2);
                        assert!(game.undo());
                        assert_eq!(game.board, before());
                        assert_eq!((game.moves, game.score), (0, 0));
                        rejected += 1;
                    }
                    Action::Move(d) => {
                        assert_eq!(d, Direction::Right);
                        assert!(game.play(d));
                    }
                    Action::Stop => {
                        assert_eq!(c.status, Status::Complete);
                        assert!(ideal(game.board));
                        assert_eq!(game.board.values()[0], 4);
                        assert_eq!((game.moves, game.score), (1, 8));
                        let turn = c.completed.unwrap();
                        assert_eq!(turn.rerolls, game.undos);
                        assert_eq!(turn.choice.exponent, 2);
                        assert_eq!(turn.after, game.board);
                        eprintln!(
                            "FINAL_FOUR seed={seed} undos={} score={}",
                            game.undos, game.score
                        );
                        done = true;
                        break;
                    }
                }
            }
            assert!(done);
        }
        assert!(rejected > 0);
    }

    #[test]
    fn an_unrepairable_suffix_is_not_reported_as_a_completed_snake() {
        let mut b = before();
        b.0[7] = 4; // A missing 64 cannot be repaired by choosing a final 4.
        assert_eq!(analyze_escape(b).surviving_outcomes, 0);
        assert!(choice(b, None).is_none());
        let mut c = committed(b);
        let after = c.pending.unwrap().wanted;
        assert_eq!(c.decide(after, true, true), Action::Stop);
        assert_eq!(c.status, Status::NoEscape);
        assert_eq!(c.completed.unwrap().rerolls, 0);
    }

    #[test]
    fn undo_controls_retry_limit_and_exact_restoration_still_apply() {
        let mut c = committed(before());
        let bad = c.pending.unwrap().wanted;
        assert_eq!(c.decide(bad, true, false), Action::Stop);
        assert_eq!(c.status, Status::UndoDisabled);
        assert!(c.pending.is_some());
        c.retry_limit = 0;
        assert_eq!(c.decide(bad, true, true), Action::Stop);
        assert_eq!(c.status, Status::RetryLimit);
        c.retry_limit = 4096;
        assert_eq!(c.decide(bad, true, true), Action::Undo);
        assert_eq!(c.decide(bad, true, true), Action::Stop);
        assert_eq!(c.status, Status::InvalidRestoration);
        c.reset();
        assert!(c.pending.is_none());
    }

    #[test]
    fn a_live_escape_outranks_a_smaller_terminal_binary_snake() {
        let b = Board(before().0.map(|e| e - 1));
        let mut c = committed(b);
        let mut terminal = c.pending.unwrap().slid;
        terminal.0[0] = 1;
        assert!(ideal(terminal));
        assert!(analyze_escape(b).surviving_outcomes > 0);
        assert_eq!(c.decide(terminal, true, true), Action::Undo);
        assert_ne!(c.status, Status::Complete);
    }

    #[test]
    fn an_unreadable_terminal_overlay_cannot_confirm_the_final_spawn() {
        let mut c = committed(before());
        assert_eq!(c.recover_terminal_overlay(true, true), Action::Stop);
        assert_eq!(c.status, Status::NoEscape);
        assert!(c.completed.is_none());
    }
}
