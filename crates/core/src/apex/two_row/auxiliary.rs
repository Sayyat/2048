//! Two mirrored preparation snakes. MAIN prefix and physical delivery rules
//! are shared; orientation only changes work ordering and certificate choice.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuxiliaryDirection {
    Left,
    Right,
}
// The two bounded proofs are independent. Always collect LEFT then RIGHT so
// equal-quality proofs keep the original choice, regardless of finish order.
pub(super) fn both<T: Send>(f: impl Fn(AuxiliaryDirection) -> T + Sync) -> [T; 2] {
    #[cfg(feature = "parallel-search")]
    {
        std::thread::scope(|scope| {
            let left = scope.spawn(|| f(AuxiliaryDirection::Left));
            let right = f(AuxiliaryDirection::Right);
            [left.join().unwrap(), right]
        })
    }
    #[cfg(not(feature = "parallel-search"))]
    {
        AuxiliaryDirection::BOTH.map(f)
    }
}
impl AuxiliaryDirection {
    #[cfg(any(test, not(feature = "parallel-search")))]
    pub(super) const BOTH: [Self; 2] = [Self::Left, Self::Right];
    fn cell_order(self, g: Goal) -> ([usize; 16], usize) {
        let mut out = [0; 16];
        let mut len = 0;
        for (offset, row) in (0..g.recipient / 4).rev().enumerate() {
            let reverse = (self == Self::Right) != (offset % 2 != 0);
            for k in 0..4 {
                let column = if reverse { 3 - k } else { k };
                let cell = row * 4 + column;
                if g.prefix & (1 << cell) == 0 {
                    out[len] = cell;
                    len += 1;
                }
            }
        }
        (out, len)
    }
    #[cfg(test)]
    fn cells(self, g: Goal) -> Vec<usize> {
        let mut out = Vec::new();
        for (offset, row) in (0..g.recipient / 4).rev().enumerate() {
            let reverse = (self == Self::Right) != (offset % 2 != 0);
            for k in 0..4 {
                let column = if reverse { 3 - k } else { k };
                let cell = row * 4 + column;
                if g.prefix & (1 << cell) == 0 {
                    out.push(cell);
                }
            }
        }
        out
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct AuxiliaryTrial {
    pub direction: AuxiliaryDirection,
    pub status: &'static str,
    pub expanded: usize,
    pub moves: Option<usize>,
    pub score: Option<i64>,
    pub final_work_empty: Option<usize>,
}
impl AuxiliaryTrial {
    pub(super) fn new(g: Goal, steps: Option<&[PairStep]>, expanded: usize) -> Self {
        Self {
            direction: g.auxiliary.unwrap(),
            status: if steps.is_some() {
                "complete"
            } else {
                "bounded_search_inconclusive"
            },
            expanded,
            moves: steps.map(<[_]>::len),
            score: steps.map(|s| quality(g, s)),
            final_work_empty: steps.and_then(|s| s.last()).map(|s| work_empty(g, s.after)),
        }
    }
}
fn work_empty(g: Goal, b: Board) -> usize {
    (0..16)
        .filter(|&i| g.prefix & (1 << i) == 0 && b.0[i] == 0)
        .count()
}
pub(super) fn rank(g: Goal, b: Board) -> i64 {
    let Some(direction) = g.auxiliary else {
        return 0;
    };
    let (storage, len) = direction.cell_order(g);
    let cells = &storage[..len];
    let mut score = 0;
    let mut previous = None;
    let mut gaps = 0;
    for (at, &i) in cells.iter().enumerate() {
        if (g.tracked | g.stock_tracked) & (1 << i) != 0 {
            continue;
        }
        let e = b.0[i];
        if e == 0 {
            gaps += 1;
            continue;
        }
        score += i64::from(e) * (cells.len() - at) as i64 * 1200;
        score -= i64::from(e) * gaps * 1800;
        if let Some(p) = previous
            && e > p
        {
            score -= i64::from(e - p) * 12000;
        }
        previous = Some(e);
    }
    if let Some(&head) = cells.first() {
        score -= (head % 4).abs_diff(g.recipient % 4) as i64 * 8000;
    }
    if g.recipient >= 4 {
        let entrance = g.recipient - 4;
        if g.prefix & (1 << entrance) == 0 && b.0[entrance] == g.target {
            score += 200_000;
        }
    }
    score
}
pub(super) fn quality(g: Goal, steps: &[PairStep]) -> i64 {
    let Some(last) = steps.last() else {
        return i64::MIN;
    };
    let b = last.after;
    let mut end = g;
    for step in steps {
        let Some((next, _)) = end.route_move(step.before, step.choice.direction) else {
            return i64::MIN;
        };
        end = next;
    }
    let live = [Direction::Down, Direction::Left, Direction::Right]
        .into_iter()
        .filter(|&d| {
            b.slide(d).is_some_and(|(slid, _)| {
                (0..16).all(|i| g.prefix & (1 << i) == 0 || slid.0[i] == g.baseline.0[i])
                    && mobility::live_spawn(slid)
            })
        })
        .count();
    let progress = b.0[g.recipient].saturating_sub(g.target);
    i64::from(progress) * 500_000 + work_empty(g, b) as i64 * 50000 + live as i64 * 15000
        - steps.len() as i64 * 2000
        + rank(g, g.baseline) / 4
        + rank(end, b) / 16
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(values: [u32; 8]) -> (Goal, Board) {
        let mut all = [0; 16];
        all[..8].copy_from_slice(&values);
        all[11] = 512;
        all[12..].copy_from_slice(&[32768, 16384, 8192, 2048]);
        let b = Board::from_values(all).unwrap();
        let mut g = Goal::base(b, 11);
        g.prefix = 0xf000;
        g.tracked = 1 << 11;
        (g, b)
    }
    #[test]
    fn stack_order_matches_the_original_for_every_recipient_and_prefix() {
        let (mut g, _) = fixture([16, 8, 4, 2, 32, 64, 128, 256]);
        for recipient in 0..16 {
            for prefix in 0..=u16::MAX {
                for direction in AuxiliaryDirection::BOTH {
                    g.recipient = recipient;
                    g.prefix = prefix;
                    let (storage, len) = direction.cell_order(g);
                    assert_eq!(&storage[..len], direction.cells(g));
                }
            }
        }
    }
    #[test]
    fn both_directions_are_the_two_mirrored_upper_snakes() {
        let (g, _) = fixture([16, 8, 4, 2, 32, 64, 128, 256]);
        assert_eq!(AuxiliaryDirection::Left.cells(g), [4, 5, 6, 7, 3, 2, 1, 0]);
        assert_eq!(AuxiliaryDirection::Right.cells(g), [7, 6, 5, 4, 0, 1, 2, 3]);
    }
    #[test]
    fn the_users_right_feeding_shape_and_its_mirror_get_opposite_preferences() {
        for (values, wanted) in [
            ([16, 8, 4, 2, 32, 64, 128, 256], AuxiliaryDirection::Right),
            ([2, 4, 8, 16, 256, 128, 64, 32], AuxiliaryDirection::Left),
        ] {
            let (mut g, b) = fixture(values);
            g.auxiliary = Some(wanted);
            let good = rank(g, b);
            g.auxiliary = Some(if wanted == AuxiliaryDirection::Left {
                AuxiliaryDirection::Right
            } else {
                AuxiliaryDirection::Left
            });
            assert!(good > rank(g, b));
        }
    }
    #[test]
    fn protected_main_cells_cannot_affect_auxiliary_ordering() {
        let (mut g, b) = fixture([16, 8, 4, 2, 32, 64, 128, 256]);
        g.prefix |= 1 << 5;
        g.auxiliary = Some(AuxiliaryDirection::Right);
        let score = rank(g, b);
        let mut changed = b;
        changed.0[5] += 3;
        assert_eq!(score, rank(g, changed));
        assert!(!AuxiliaryDirection::Right.cells(g).contains(&5));
    }
}
