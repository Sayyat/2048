//! Persistent bottom-right repair, independent of the optimistic large-carry
//! capacity estimate. Clearing the delivery column is part of the certificate.
use super::*;

impl Goal {
    pub(super) fn tail(b: Board) -> Option<Self> {
        let small = b.0[15];
        let row3_max = *b.0[8..12].iter().max().unwrap();
        let blocked_above = b.0[11] >= small;
        let larger_row3 =
            row3_max > small && (row3_max > small + 1 || small < 8 || b.0[13] > b.0[14] + 1);
        if b.is_over()
            || small == 0
            || b.0[14] < 4
            || small + 1 >= b.0[14]
            || (small > 3 && !blocked_above && !larger_row3)
            || b.0[12] < b.0[13]
            || b.0[13] < b.0[14]
            || b.0.iter().any(|&e| e > b.0[12])
            || (deferred_corner(b) && held_work_half(b).is_some())
        {
            return None;
        }
        let ceiling = if b.0[11] >= small && b.0[11] <= small + 3 {
            b.0[11].min(b.0[14])
        } else {
            small.min(b.0[14] - 1)
        };
        if ceiling > 12 {
            return None;
        }
        let mut goal = Self::base(b, 15);
        goal.chain = true;
        goal.gap = true;
        goal.tail = true;
        goal.ceiling = ceiling;
        goal.prefix = 0;
        goal.held_half = None;
        Some(goal)
    }
    pub(super) fn tail_valid(self, b: Board) -> bool {
        !b.is_over()
            && b.0[12..15] == self.baseline.0[12..15]
            && (self.target..=self.ceiling).contains(&b.0[15])
    }
    pub(super) fn tail_completed(self, b: Board) -> bool {
        let endpoint = if self.ceiling == self.baseline.0[14] {
            b.0[12..14] == self.baseline.0[12..14] && b.0[14] == self.ceiling + 1 && b.0[15] <= 2
        } else {
            b.0[12..15] == self.baseline.0[12..15] && b.0[15] == self.ceiling + 1
        };
        endpoint && !b.is_over() && mobility::has_followup(b)
    }
    #[cfg(test)]
    pub(super) fn tail_slide_allowed(self, b: Board, d: Direction) -> bool {
        let Some((after, _, merges)) = b.slide_with_merges(d) else {
            return false;
        };
        self.tail_slide_allowed_metadata(b, d, after, merges)
    }
    pub(super) fn tail_slide_allowed_metadata(
        self,
        b: Board,
        d: Direction,
        after: Board,
        merges: u16,
    ) -> bool {
        if d == Direction::Up {
            return false;
        }

        if after.0[12..14] != self.baseline.0[12..14] {
            return false;
        }
        let cap = self.baseline.0[..12]
            .iter()
            .copied()
            .max()
            .unwrap()
            .max(self.ceiling + 1)
            .max(if self.baseline.0[11] > self.ceiling {
                (self.baseline.0[11] + 1).min(self.baseline.0[14])
            } else {
                0
            })
            .min(self.baseline.0[12]);
        if (0..12).any(|i| merges & (1 << i) != 0 && after.0[i] > cap) {
            return false;
        }
        if after.0[14] != self.baseline.0[14] {
            return d == Direction::Left
                && self.ceiling == self.baseline.0[14]
                && b.0[15] == self.ceiling
                && after.0[14] == self.ceiling + 1
                && after.0[15] == 0;
        }
        (b.0[15]..=b.0[15] + 1).contains(&after.0[15]) && after.0[15] <= self.ceiling + 1
    }
    pub(super) fn tail_rank(self, b: Board) -> i64 {
        let small = b.0[15];
        let mut score = (small as i64 - self.target as i64) * 1_000_000_000;
        let mut need = small + 1;
        for i in [11, 10, 9, 8, 4, 5, 6, 7, 3, 2, 1, 0] {
            let e = b.0[i];
            if e == 0 || e >= need {
                break;
            }
            score += (1i64 << e) * 500;
            need = e;
        }
        if b.0[11] == 0 {
            score += 2_000_000;
        } else if b.0[11] < small {
            score += 1_000_000;
        }
        if b.0[11] == small {
            score += 5_000_000;
        }
        // A full third row cannot shift its rightmost blocker away. Retain
        // preparation in the row above until a merge opens that corridor.
        if b.0[11] > small {
            score += b.0[8..12].iter().filter(|&&e| e == 0).count() as i64 * 200_000;
            let mut limit = self.baseline.0[..12].iter().copied().max().unwrap() + 1;
            for i in 4..8 {
                let e = b.0[i];
                if e == 0 {
                    continue;
                }
                if e > limit {
                    break;
                }
                score += (1i64 << e) * 100;
                limit = e;
            }
            for i in 8..11 {
                if b.0[i] != 0 && b.0[i] == b.0[i + 1] {
                    score += (1i64 << b.0[i]) * 200 + 20_000;
                }
            }
            if b.0[4] > 0 && b.0[4] == b.0[8] {
                score += (1i64 << b.0[8]) * 150 + 15_000;
            }
            if b.0[7] > 0 && b.0[7] == b.0[11] {
                score += (1i64 << b.0[11]) * 150 + 15_000;
            }
            score += b.0[..8]
                .iter()
                .filter(|&&e| e > 0)
                .map(|&e| (1i64 << e) * 40)
                .sum::<i64>();
            score += b.0[..8].iter().filter(|&&e| e == 0).count() as i64 * 2_000;
        }
        score += b.0[..12]
            .iter()
            .filter(|&&e| e > 0 && e <= small)
            .map(|&e| (1i64 << e) * 20)
            .sum::<i64>();
        score + b.empty_count() as i64 * 200
    }
    #[cfg(test)]
    pub(super) fn tail_completed_reference(self, b: Board) -> bool {
        if b.is_over() || !mobility::has_followup(b) {
            return false;
        }
        if self.ceiling == self.baseline.0[14] {
            b.0[12..14] == self.baseline.0[12..14] && b.0[14] == self.ceiling + 1 && b.0[15] <= 2
        } else {
            b.0[12..15] == self.baseline.0[12..15] && b.0[15] == self.ceiling + 1
        }
    }
    #[cfg(test)]
    pub(super) fn tail_slide_allowed_reference(self, b: Board, d: Direction) -> bool {
        if d == Direction::Up {
            return false;
        }
        let Some((after, _, merges)) = b.slide_with_merges(d) else {
            return false;
        };
        if after.0[12..14] != self.baseline.0[12..14] {
            return false;
        }
        let cap = self.baseline.0[..12]
            .iter()
            .copied()
            .max()
            .unwrap()
            .max(self.ceiling + 1)
            .max(if self.baseline.0[11] > self.ceiling {
                (self.baseline.0[11] + 1).min(self.baseline.0[14])
            } else {
                0
            })
            .min(self.baseline.0[12]);
        if (0..12).any(|i| merges & (1 << i) != 0 && after.0[i] > cap) {
            return false;
        }
        if after.0[14] != self.baseline.0[14] {
            return d == Direction::Left
                && self.ceiling == self.baseline.0[14]
                && b.0[15] == self.ceiling
                && after.0[14] == self.ceiling + 1
                && after.0[15] == 0;
        }
        (b.0[15]..=b.0[15] + 1).contains(&after.0[15]) && after.0[15] <= self.ceiling + 1
    }
}

pub fn prepare_tail(b: Board) -> Option<PairProof> {
    gap::solve(Goal::tail(b)?, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screenshot(small: u32) -> Board {
        Board::from_values([
            2, 0, 2, 4, 0, 64, 8, 2, 8, 4, 256, 16, 32768, 8192, 4096, small,
        ])
        .unwrap()
    }
    #[test]
    fn clearing_the_column_or_doubling_once_is_not_completion() {
        let b = screenshot(4);
        let goal = Goal::tail(b).unwrap();
        let mut clear = b;
        clear.0[11] = 0;
        assert!(!goal.completed(clear));
        clear.0[15] += 1;
        assert!(!goal.completed(clear));
        assert!(!goal.tail_slide_allowed(b, Direction::Up));
        let mut bad = b;
        bad.0[14] -= 1;
        assert!(!goal.valid(bad));
    }
    #[test]
    fn a_matching_sixteen_is_collected_while_a_healthy_larger_waiter_can_wait() {
        let b = screenshot(16);
        let goal = Goal::tail(b).unwrap();
        let proof = prepare_tail(b).unwrap();
        assert_eq!(proof.steps.len(), 1);
        assert_eq!(proof.steps[0].choice.direction, Direction::Down);
        assert!(goal.completed(proof.steps[0].after));
        assert_eq!(proof.steps[0].after.values()[15], 32);
    }
    #[test]
    fn twos_fours_and_eights_are_repaired_with_the_main_prefix_fixed() {
        for small in [2, 4, 8] {
            for early in [false, true] {
                let b = if early {
                    Board::from_values([2, 0, 2, 4, 0, 16, 8, 2, 8, 4, 32, 16, 512, 128, 64, small])
                        .unwrap()
                } else {
                    screenshot(small)
                };
                let goal = Goal::tail(b).unwrap();
                let proof = prepare_tail(b).unwrap();
                let mut current = b;
                let mut tag = 1u16 << 15;
                for step in proof.steps {
                    assert_eq!(step.before, current);
                    assert!(goal.tail_slide_allowed(current, step.choice.direction));
                    let (mut after, _, tracked) =
                        current.slide_tracking(step.choice.direction, tag).unwrap();
                    assert_eq!(after.0[step.choice.cell], 0);
                    after.0[step.choice.cell] = step.choice.exponent;
                    assert_eq!(after, step.after);
                    assert_eq!(after.0[12..15], b.0[12..15]);
                    current = after;
                    tag = tracked;
                }
                assert!(goal.completed(current));
                assert_eq!(current.values()[15], 32);
                assert_eq!(tag, 1 << 15);
            }
        }
    }
    #[test]
    fn a_ready_large_delivery_keeps_priority_over_an_active_tail_repair() {
        let mut b = screenshot(4);
        b.0[10] = b.0[14];
        let goal = Goal::tail(b).unwrap();
        let mut bot = Controller::until_game_over();
        bot.window_goal = Some(goal);
        assert_eq!(bot.decide(b, false, true), Action::Move(Direction::Down));
        assert_eq!(bot.pending.unwrap().slid.values()[14], 8192);
    }
    #[test]
    fn the_original_four_reaches_thirty_two_with_real_single_move_undo() {
        for seed in [7, 731, 1945] {
            let b = screenshot(4);
            let goal = Goal::tail(b).unwrap();
            let mut game = crate::Game::new(seed);
            game.board = b;
            let mut bot = Controller::until_game_over();
            bot.window_goal = Some(goal); // Explicit archived broad-mask objective.
            let mut tag = 1u16 << 15;
            let mut undo_tag = tag;
            let mut done = false;
            for _ in 0..30_000 {
                let action = bot.decide(game.board, game.can_undo(), true);
                if goal.completed(game.board) && action != Action::Undo {
                    assert_eq!(bot.completed.unwrap().after, game.board);
                    assert_eq!(tag, 1 << 15);
                    done = true;
                    break;
                }
                match action {
                    Action::Move(d) => {
                        assert_ne!(d, Direction::Up);
                        assert!(
                            bot.pending
                                .unwrap()
                                .window_goal
                                .is_some_and(|g| g.is_tail())
                        );
                        undo_tag = tag;
                        tag = game.board.slide_tracking(d, tag).unwrap().2;
                        assert!(game.play(d));
                    }
                    Action::Undo => {
                        assert!(game.undo());
                        tag = undo_tag;
                    }
                    Action::Stop => panic!("seed {seed}: {:?}", bot.status),
                }
                assert_eq!(game.board.0[12..15], b.0[12..15]);
            }
            assert!(done, "seed {seed}");
        }
    }
    #[test]
    fn a_tail_that_reaches_the_adjacent_main_tile_is_merged_into_it() {
        let b =
            Board::from_values([2, 0, 2, 4, 0, 8, 4, 2, 8, 4, 16, 16, 512, 128, 16, 2]).unwrap();
        let goal = Goal::tail(b).unwrap();
        let proof = prepare_tail(b).unwrap();
        assert_eq!(proof.recipient, 14);
        let last = proof.steps.last().unwrap().after;
        assert!(goal.completed(last));
        assert_eq!(last.values()[14], 32);
        assert_eq!(last.0[12..14], b.0[12..14]);
    }
}
