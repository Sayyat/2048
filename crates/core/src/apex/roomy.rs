//! Productive alternatives for ordinary turns with working space. These
//! never cancel an owned delivery, repair, row goal or unresolved peak.
use super::*;

pub(super) fn continuation(p: Pending, board: Board) -> Option<Policy> {
    if p.window_goal.is_some()
        || p.row_goal.is_some()
        || p.repair.is_some()
        || p.peak_origin
            .is_some_and(|origin| !prevention::settled(origin, board))
        || p.rescue
        || board.empty_count() < 3
        || !mobility::protect(p.before)
        || !board.is_spawn_of(p.slid)
    {
        return None;
    }
    let original_fixed = mobility::prefix_mask(p.before);
    if (0..16).any(|i| original_fixed & (1 << i) != 0 && board.0[i] != p.before.0[i]) {
        return None;
    }
    let fixed = original_fixed | mobility::prefix_mask(board);
    // These bounded macros carry an existing primary pair through a
    // particular column. Merging an unrelated small pair must not skip
    // their horizontal alignment or consume a required spacer.
    if primary_carry(p.before) || primary_carry(board) {
        return None;
    }
    let mut best: Option<(usize, u8, Policy)> = None;
    for direction in [Direction::Down, Direction::Left, Direction::Right] {
        let Some((slid, _, merged)) = board.slide_with_merges(direction) else {
            continue;
        };
        // Earlier fixed cells must stay exact; the first changed fixed cell in
        // SNAKE order may strictly grow (a direct MAIN snake merge!).
        let mut advanced_fixed = None;
        let mut broke_prefix = false;
        for &i in &SNAKE {
            if fixed & (1 << i) == 0 {
                continue;
            }
            match slid.0[i].cmp(&board.0[i]) {
                std::cmp::Ordering::Equal => {}
                std::cmp::Ordering::Greater => {
                    advanced_fixed = Some(i);
                    break;
                }
                std::cmp::Ordering::Less => {
                    broke_prefix = true;
                    break;
                }
            }
        }
        if broke_prefix {
            continue;
        }
        let Some(priority) = SNAKE.iter().position(|&i| {
            merged & (1 << i) != 0 && (fixed & (1 << i) == 0 || advanced_fixed == Some(i))
        }) else {
            continue;
        };
        for cell in 0..16 {
            if slid.0[cell] != 0 || fixed & (1 << cell) != 0 {
                continue;
            }
            for exponent in [1, 2] {
                let mut after = slid;
                after.0[cell] = exponent;
                let after_fixed = if advanced_fixed.is_some() {
                    mobility::prefix_mask(after)
                } else {
                    fixed | mobility::prefix_mask(after)
                };
                if after.empty_count() < 3
                    || !mobility::protect(after)
                    || !mobility::workspace(after, after_fixed)
                {
                    continue;
                }
                let next = Policy {
                    choice: Choice {
                        direction,
                        cell,
                        exponent,
                    },
                    continuation: None,
                    value: evaluate(after),
                };
                if best.is_none_or(|(rank, exp, old)| {
                    priority < rank
                        || (priority == rank
                            && (exponent < exp || (exponent == exp && next.value > old.value)))
                }) {
                    best = Some((priority, exponent, next));
                }
            }
        }
    }
    best.map(|(_, _, next)| next)
}

fn primary_carry(board: Board) -> bool {
    horizontal_carry_policy(board).is_some()
        || bottom_prefix_repair_policy(board).is_some()
        || small_tail_merge_policy(board).is_some()
        || tail_carry_policy(board).is_some()
}
