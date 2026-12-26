//! Exact four-cell movement metadata. No planning or random-spawn policy.
use crate::{Board, Direction};
#[inline]
pub(crate) fn scalar(
    board: Board,
    direction: Direction,
    first: u16,
    second: u16,
) -> Option<(Board, u64, u16, [u16; 2])> {
    let mut next = board;
    let mut score = 0;
    let mut merged = 0;
    let mut tags = [0; 2];
    for line in 0..4 {
        let indices: [usize; 4] = std::array::from_fn(|k| match direction {
            Direction::Left => line * 4 + k,
            Direction::Right => line * 4 + 3 - k,
            Direction::Up => k * 4 + line,
            Direction::Down => (3 - k) * 4 + line,
        });
        let mut packed = [0; 4];
        let mut tracking = [0u8; 4];
        let mut n = 0;
        for i in indices {
            if board.0[i] != 0 {
                packed[n] = board.0[i];
                tracking[n] =
                    u8::from(first & (1 << i) != 0) | (u8::from(second & (1 << i) != 0) << 1);
                n += 1;
            }
        }
        let mut output = [0; 4];
        let (mut src, mut dst) = (0, 0);
        while src < n {
            let value = packed[src];
            let mut tag = tracking[src];
            if src + 1 < n && packed[src + 1] == value && value < 31 {
                output[dst] = value + 1;
                score += 1u64 << (value + 1);
                merged |= 1 << indices[dst];
                tag |= tracking[src + 1];
                src += 2;
            } else {
                output[dst] = value;
                src += 1;
            }
            if tag & 1 != 0 {
                tags[0] |= 1 << indices[dst];
            }
            if tag & 2 != 0 {
                tags[1] |= 1 << indices[dst];
            }
            dst += 1;
        }
        for (k, i) in indices.into_iter().enumerate() {
            next.0[i] = output[k];
        }
    }
    (next != board).then_some((next, score, merged, tags))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_small_lines_and_every_source_mask_match_the_original_rules() {
        for code in 0..65536usize {
            let mut board = Board::default();
            for i in 0..4 {
                board.0[i] = ((code >> (i * 4)) & 15) as u8;
            }
            for tag in 0..16 {
                let original = board.slide_metadata_reference(Direction::Left, tag);
                assert_eq!(
                    board.slide_metadata(Direction::Left, tag),
                    original,
                    "line={code}, tag={tag}"
                );
                let pair = board.slide_tracking_pair(Direction::Left, tag, 15 ^ tag);
                assert_eq!(scalar(board, Direction::Left, tag, 15 ^ tag), pair);
                assert_eq!(pair.map(|(b, s, m, t)| (b, s, m, t[0])), original);
                assert_eq!(
                    pair.map(|(b, s, m, t)| (b, s, m, t[1])),
                    board.slide_metadata_reference(Direction::Left, 15 ^ tag)
                );
            }
        }
    }
    #[test]
    fn large_tiles_all_directions_and_two_source_sets_match_the_original_rules() {
        let mut state = 731u64;
        for _ in 0..20000 {
            let board = Board(std::array::from_fn(|_| {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                (state >> 59) as u8
            }));
            let first = state as u16;
            let second = (state >> 16) as u16;
            for direction in Direction::ALL {
                let pair = board.slide_tracking_pair(direction, first, second);
                assert_eq!(scalar(board, direction, first, second), pair);
                assert_eq!(
                    pair.map(|(b, s, m, t)| (b, s, m, t[0])),
                    board.slide_metadata_reference(direction, first)
                );
                assert_eq!(
                    pair.map(|(b, s, m, t)| (b, s, m, t[1])),
                    board.slide_metadata_reference(direction, second)
                );
            }
        }
        let board = Board([31; 16]);
        assert_eq!(board.slide(Direction::Left), None);
    }
}
