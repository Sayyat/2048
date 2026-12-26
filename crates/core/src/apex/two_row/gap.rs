//! Grow the small bottom blocker before combining stock elsewhere.
use super::*;

impl Goal {
    pub(super) fn gap(b: Board) -> Option<Self> {
        let small = b.0[14];
        let stock = b.0[8..12].iter().copied().max().unwrap().max(b.0[15]);
        if b.is_over()
            || b.0[12] < 11
            || b.0[12] < b.0[13]
            || b.0[13] <= small
            || small == 0
            || b.0[15] == 0
            || stock <= small
            || stock >= b.0[12]
            || stock > 12
            || b.0.iter().any(|&e| e > b.0[12])
        {
            return None;
        }
        let mut goal = Self::base(b, 14);
        goal.chain = true;
        goal.gap = true;
        goal.ceiling = stock;
        goal.prefix = 0;
        goal.held_half = None;
        Some(goal)
    }
    pub(super) fn gap_valid(self, b: Board) -> bool {
        if self.tail {
            return self.tail_valid(b);
        }
        !b.is_over()
            && b.0[12] == self.baseline.0[12]
            && (self.baseline.0[13]..=self.baseline.0[13].max(self.ceiling)).contains(&b.0[13])
            && (self.target..=self.ceiling).contains(&b.0[14])
            && b.0[15] <= self.baseline.0[15].max(self.target.saturating_sub(1))
    }
    pub(super) fn gap_completed(self, b: Board) -> bool {
        if self.tail {
            return self.tail_completed(b);
        }
        let endpoint = (b.0[13] > self.baseline.0[13]
            && b.0[13] <= self.baseline.0[13].max(self.ceiling) + 1
            && (b.0[14] == self.baseline.0[15] || b.0[14] < self.target)
            && b.0[15] == 0)
            || (b.0[13] > self.ceiling
                && b.0[13] >= self.baseline.0[13]
                && b.0[14] == self.ceiling + 1
                && b.0[15] <= self.baseline.0[15].max(self.target.saturating_sub(1)));
        endpoint && !b.is_over() && b.0[12] == self.baseline.0[12] && mobility::has_followup(b)
    }
    pub(super) fn gap_slide_allowed(self, b: Board, direction: Direction) -> bool {
        let Some((after, _, merges)) = b.slide_with_merges(direction) else {
            return false;
        };
        self.gap_slide_allowed_metadata(b, direction, after, merges)
    }
    pub(super) fn gap_slide_allowed_metadata(
        self,
        b: Board,
        direction: Direction,
        after: Board,
        merges: u16,
    ) -> bool {
        if self.tail {
            return self.tail_slide_allowed_metadata(b, direction, after, merges);
        }
        if direction == Direction::Up {
            return false;
        }

        if after.0[12] != self.baseline.0[12] {
            return false;
        }
        // A blocked delivery column can require a preparatory merge. Limit
        // that stock and charge it in the search; it is accepted only as part
        // of a complete route that consumes the small blocker.
        let cap = self.baseline.0[..12]
            .iter()
            .copied()
            .max()
            .unwrap()
            .max(self.ceiling + 1);
        if (0..12).any(|i| merges & (1 << i) != 0 && after.0[i] > cap) {
            return false;
        }
        if after.0[13] != b.0[13] {
            if direction == Direction::Left
                && b.0[14] == b.0[13]
                && after.0[13] == b.0[13] + 1
                && after.0[14] == b.0[15]
                && after.0[15] == 0
            {
                return true;
            }
            if direction != Direction::Down
                || after.0[13] != b.0[13] + 1
                || after.0[13] > self.ceiling
            {
                return false;
            }
        }
        (b.0[14]..=b.0[14] + 1).contains(&after.0[14])
            && after.0[14] <= self.ceiling + 1
            && after.0[15] <= self.baseline.0[15].max(self.target.saturating_sub(1))
    }
    #[cfg(test)]
    pub(super) fn gap_completed_reference(self, b: Board) -> bool {
        if self.tail {
            return self.tail_completed_reference(b);
        }
        if b.is_over() || b.0[12] != self.baseline.0[12] || !mobility::has_followup(b) {
            return false;
        }
        (b.0[13] > self.baseline.0[13]
            && b.0[13] <= self.baseline.0[13].max(self.ceiling) + 1
            && (b.0[14] == self.baseline.0[15] || b.0[14] < self.target)
            && b.0[15] == 0)
            || (b.0[13] > self.ceiling
                && b.0[13] >= self.baseline.0[13]
                && b.0[14] == self.ceiling + 1
                && b.0[15] <= self.baseline.0[15].max(self.target.saturating_sub(1)))
    }
    #[cfg(test)]
    pub(super) fn gap_slide_allowed_reference(self, b: Board, direction: Direction) -> bool {
        if self.tail {
            return self.tail_slide_allowed_reference(b, direction);
        }
        if direction == Direction::Up {
            return false;
        }
        let Some((after, _, merges)) = b.slide_with_merges(direction) else {
            return false;
        };
        if after.0[12] != self.baseline.0[12] {
            return false;
        }
        // A blocked delivery column can require a preparatory merge. Limit
        // that stock and charge it in the search; it is accepted only as part
        // of a complete route that consumes the small blocker.
        let cap = self.baseline.0[..12]
            .iter()
            .copied()
            .max()
            .unwrap()
            .max(self.ceiling + 1);
        if (0..12).any(|i| merges & (1 << i) != 0 && after.0[i] > cap) {
            return false;
        }
        if after.0[13] != b.0[13] {
            if direction == Direction::Left
                && b.0[14] == b.0[13]
                && after.0[13] == b.0[13] + 1
                && after.0[14] == b.0[15]
                && after.0[15] == 0
            {
                return true;
            }
            if direction != Direction::Down
                || after.0[13] != b.0[13] + 1
                || after.0[13] > self.ceiling
            {
                return false;
            }
        }
        (b.0[14]..=b.0[14] + 1).contains(&after.0[14])
            && after.0[14] <= self.ceiling + 1
            && after.0[15] <= self.baseline.0[15].max(self.target.saturating_sub(1))
    }
}

#[derive(Clone, Copy)]
struct State {
    board: Board,
    parent: Option<usize>,
    choice: Option<Choice>,
    rank: i64,
    detours: u32,
}
fn rank(goal: Goal, b: Board) -> i64 {
    if goal.tail {
        return goal.tail_rank(b);
    }
    let small = b.0[14];
    let mut score = (small as i64 - goal.target as i64) * 1_000_000_000;
    let mut need = small + 1;
    // Build toward the delivery cell [3,3], using the remaining snake as
    // its work area. Preparatory growth of other stock is charged separately.
    for i in [10, 9, 8, 4, 5, 6, 7, 3, 2, 1, 0, 11] {
        let e = b.0[i];
        if e == 0 || e >= need {
            break;
        }
        score += (1i64 << e) * 500;
        need = e;
    }
    score += b.0[..12]
        .iter()
        .filter(|&&e| e > 0 && e <= small)
        .map(|&e| (1i64 << e) * 20)
        .sum::<i64>();
    score + b.empty_count() as i64 * 200
}
pub(super) fn solve(goal: Goal, b: Board) -> Option<PairProof> {
    profile_scope!("gap.solve");
    if !goal.valid(b) {
        return None;
    }
    let mut arena = vec![State {
        board: b,
        parent: None,
        choice: None,
        rank: rank(goal, b),
        detours: 0,
    }];
    let mut layer = vec![0];
    let mut seen = [b].into_iter().collect::<rustc_hash::FxHashSet<_>>();
    let mut expanded = 0;
    for _ in 0..512 {
        let mut next = rustc_hash::FxHashMap::default();
        for index in layer {
            let before = arena[index].board;
            for direction in [Direction::Down, Direction::Left, Direction::Right] {
                let Some((slid, _, merges)) = before.slide_with_merges(direction) else {
                    continue;
                };
                if !goal.gap_slide_allowed_metadata(before, direction, slid, merges) {
                    continue;
                }
                let detours = arena[index].detours
                    + (0..12)
                        .filter(|&i| merges & (1 << i) != 0 && slid.0[i] > before.0[goal.recipient])
                        .count() as u32;
                for cell in 0..16 {
                    if slid.0[cell] != 0 {
                        continue;
                    }
                    for exponent in [1, 2] {
                        expanded += 1;
                        if expanded > 18_000_000 {
                            return None;
                        }
                        let mut after = slid;
                        after.0[cell] = exponent;
                        let complete = goal.completed(after);
                        if (!complete && !goal.valid(after)) || seen.contains(&after) {
                            continue;
                        }
                        let choice = Choice {
                            direction,
                            cell,
                            exponent,
                        };
                        if complete {
                            let mut steps = vec![PairStep {
                                before,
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
                            let recipient = if goal.tail {
                                if after.0[14] > before.0[14] { 14 } else { 15 }
                            } else if after.0[13] > before.0[13] {
                                13
                            } else {
                                14
                            };
                            return Some(PairProof {
                                recipient,
                                tile: 1 << (after.0[recipient] - 1),
                                expanded,
                                steps,
                            });
                        }
                        next.entry(after).or_insert_with(|| State {
                            board: after,
                            parent: Some(index),
                            choice: Some(choice),
                            rank: rank(goal, after) - detours as i64 * 1_000,
                            detours,
                        });
                    }
                }
            }
        }
        let mut next: Vec<_> = next.into_values().collect();
        next.sort_by(|a, b| b.rank.cmp(&a.rank).then_with(|| a.board.0.cmp(&b.board.0)));
        // Keep alternative stock placements; the highest-ranked local merge
        // alone is not enough to establish a complete repair.
        let mut buckets = [0; 12];
        let mut chosen = Vec::new();
        let mut rest = Vec::new();
        for state in next {
            let pos = state.board.0[..12]
                .iter()
                .position(|e| e == state.board.0[..12].iter().max().unwrap())
                .unwrap();
            if buckets[pos] < 86 {
                buckets[pos] += 1;
                chosen.push(state);
            } else {
                rest.push(state);
            }
        }
        chosen.extend(rest);
        chosen.truncate(1024);
        layer = Vec::new();
        for state in chosen {
            seen.insert(state.board);
            layer.push(arena.len());
            arena.push(state);
        }
        if layer.is_empty() {
            break;
        }
    }
    None
}

/// Complete physical repair: grow the middle tile into existing larger stock.
pub fn prepare_gap(b: Board) -> Option<PairProof> {
    solve(Goal::gap(b)?, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reordered_endpoints_and_shared_slides_match_original_predicates() {
        let tail = Board::from_values([
            4, 0, 0, 0, 8, 2, 2, 0, 4, 64, 512, 16, 32768, 16384, 2048, 128,
        ])
        .unwrap();
        let gap = Board::from_values([
            2, 16, 8, 2, 8, 32, 2, 2, 8, 64, 256, 1024, 32768, 16384, 4, 128,
        ])
        .unwrap();
        let goals = [
            Goal::gap(toy()).unwrap(),
            Goal::gap(gap).unwrap(),
            Goal::tail(tail).unwrap(),
        ];
        let mut rng = 731u64;
        for goal in goals {
            for n in 0..5000 {
                let mut b = if n % 2 == 0 {
                    goal.baseline
                } else {
                    Board(std::array::from_fn(|_| {
                        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
                        ((rng >> 59) % 20) as u8
                    }))
                };
                if n % 3 == 0 {
                    b.0[15] = goal.ceiling + 1;
                }
                if n % 5 == 0 {
                    b.0[14] = goal.ceiling + 1;
                }
                assert_eq!(goal.gap_completed(b), goal.gap_completed_reference(b));
                for d in Direction::ALL {
                    assert_eq!(
                        goal.gap_slide_allowed(b, d),
                        goal.gap_slide_allowed_reference(b, d)
                    );
                    if let Some((after, _, merges)) = b.slide_with_merges(d) {
                        assert_eq!(
                            goal.gap_slide_allowed_metadata(b, d, after, merges),
                            goal.gap_slide_allowed_reference(b, d)
                        );
                    }
                }
                if goal.tail {
                    assert_eq!(goal.tail_completed(b), goal.tail_completed_reference(b));
                    for d in Direction::ALL {
                        assert_eq!(
                            goal.tail_slide_allowed(b, d),
                            goal.tail_slide_allowed_reference(b, d)
                        );
                    }
                }
            }
        }
    }
    fn toy() -> Board {
        Board::from_values([2, 0, 0, 0, 4, 0, 0, 0, 16, 32, 8, 0, 2048, 256, 8, 64]).unwrap()
    }
    #[test]
    fn a_larger_main_parent_does_not_finish_an_unrepaired_gap() {
        let b = Board::from_values([2, 0, 0, 4, 4, 8, 2, 2, 32, 256, 512, 32, 32768, 256, 32, 2])
            .unwrap();
        let goal = Goal::gap(b).unwrap();
        let after = b.slide(Direction::Down).unwrap().0;
        assert_eq!(after.values()[13], 512);
        assert_eq!(after.values()[14], 32);
        assert!(goal.gap_slide_allowed(b, Direction::Down));
        assert!(!goal.completed(after));
    }
    #[test]
    fn a_single_doubling_is_not_the_end_of_the_repair() {
        let b = toy();
        let goal = Goal::gap(b).unwrap();
        let after = b.slide(Direction::Down).unwrap().0;
        assert_eq!(after.values()[14], 16);
        assert!(!goal.completed(after));
        assert!(!goal.gap_slide_allowed(b, Direction::Up));
        let mut changed = b;
        changed.0[12] -= 1;
        assert!(!goal.valid(changed));
    }
    #[test]
    fn the_small_gap_is_built_into_existing_stock_with_physical_swipes() {
        let initial = toy();
        let goal = Goal::gap(initial).unwrap();
        let proof = prepare_gap(initial).unwrap();
        let mut b = initial;
        for step in proof.steps {
            assert_eq!(step.before, b);
            assert!(goal.gap_slide_allowed(b, step.choice.direction));
            let mut next = b.slide(step.choice.direction).unwrap().0;
            assert_eq!(next.0[step.choice.cell], 0);
            next.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(next, step.after);
            assert_eq!(next.0[12], initial.0[12]);
            b = next;
        }
        assert!(goal.completed(b));
        assert_eq!(b.values()[14], 128);
    }
    #[test]
    fn a_persistent_repair_survives_real_twos_fours_and_single_move_undo() {
        for seed in [7, 731, 1945] {
            let initial = toy();
            let goal = Goal::gap(initial).unwrap();
            let mut game = crate::Game::new(seed);
            game.board = initial;
            let mut bot = Controller::until_game_over();
            bot.window_goal = Some(goal); // Explicit legacy certificate.
            let mut done = false;
            for _ in 0..20_000 {
                let action = bot.decide(game.board, game.can_undo(), true);
                if goal.completed(game.board) && action != Action::Undo {
                    assert_eq!(bot.completed.unwrap().after, game.board);
                    done = true;
                    break;
                }
                match action {
                    Action::Move(d) => {
                        assert_ne!(d, Direction::Up);
                        assert!(bot.pending.unwrap().window_goal.is_some_and(|g| g.is_gap()));
                        assert!(game.play(d));
                    }
                    Action::Undo => assert!(game.undo()),
                    Action::Stop => panic!("seed {seed}: {:?}", bot.status),
                }
                assert_eq!(game.board.0[12], initial.0[12]);
            }
            assert!(done, "seed {seed}");
        }
    }
    #[test]
    fn recorded_middle_blockers_are_consumed_before_work_is_released() {
        let boards = [
            [2, 0, 0, 4, 4, 8, 2, 2, 32, 256, 512, 32, 32768, 256, 32, 2],
            [2, 0, 0, 0, 0, 2, 2, 0, 2, 128, 8, 4, 2048, 1024, 64, 32],
            [2, 16, 0, 0, 4, 8, 2, 2, 8, 256, 32, 0, 8192, 1024, 8, 256],
        ];
        for values in boards {
            let initial = Board::from_values(values).unwrap();
            let goal = Goal::gap(initial).unwrap();
            let proof = prepare_gap(initial).unwrap();
            let mut b = initial;
            for step in proof.steps {
                assert_eq!(step.before, b);
                assert!(goal.gap_slide_allowed(b, step.choice.direction));
                let mut after = b.slide(step.choice.direction).unwrap().0;
                assert_eq!(after.0[step.choice.cell], 0);
                after.0[step.choice.cell] = step.choice.exponent;
                assert_eq!(after, step.after);
                assert_eq!(after.0[12], initial.0[12]);
                assert!(after.0[13] >= initial.0[13]);
                b = after;
            }
            assert!(goal.completed(b));
            assert!(b.0[14] <= b.0[13]);
            assert!(b.0[15] <= b.0[14]);
        }
    }
}
