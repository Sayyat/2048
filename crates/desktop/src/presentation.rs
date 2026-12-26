//! A lossless display queue. Planning never waits for the renderer.
use crate::bot_worker::Frame;
use std::{
    collections::VecDeque,
    sync::{Mutex, mpsc},
};

#[derive(Default)]
pub(super) struct Presentation {
    receiver: Option<Mutex<mpsc::Receiver<Frame>>>,
    frames: VecDeque<Frame>,
    pub(super) shown: Option<Frame>,
}
impl Presentation {
    pub(super) fn collect(&mut self) {
        if let Some(receiver) = &self.receiver {
            self.frames.extend(receiver.lock().unwrap().try_iter());
        }
    }
    pub(super) fn attach(&mut self, receiver: mpsc::Receiver<Frame>) {
        // A finished worker may have published after the last UI poll.
        self.collect();
        self.receiver = Some(Mutex::new(receiver));
    }
    pub(super) fn advance(&mut self, committed_moves: u32) -> bool {
        self.collect();
        // Keep the controller, saved RNG/history and rendered moves in the
        // same transaction. A cancelled in-flight batch must never roll back
        // a move already shown to the user.
        if self
            .frames
            .front()
            .is_some_and(|f| f.moves > committed_moves)
        {
            return false;
        }
        if let Some(frame) = self.frames.pop_front() {
            self.shown = Some(frame);
            true
        } else {
            false
        }
    }
    pub(super) fn has_pending(&mut self) -> bool {
        self.collect();
        !self.frames.is_empty()
    }
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use snake2048_core::{Direction, Game};

    #[test]
    fn queued_moves_are_shown_one_per_frame_even_while_the_worker_is_busy() {
        let mut game = Game::new(7);
        let (tx, rx) = mpsc::channel();
        let mut presentation = Presentation::default();
        presentation.attach(rx);
        let mut expected = Vec::new();
        for _ in 0..5 {
            let d = Direction::ALL
                .into_iter()
                .find(|&d| game.board.slide(d).is_some())
                .unwrap();
            assert!(game.play(d));
            let frame = Frame {
                board: game.board,
                score: game.score,
                moves: game.moves,
                undos: game.undos,
                masks: [0; 16],
                strategy: Default::default(),
                direction: Some(d),
            };
            expected.push(frame);
            tx.send(frame).unwrap();
        }
        // Sender remains alive: receiving a completed worker is not required.
        for frame in expected {
            assert!(presentation.advance(game.moves));
            assert_eq!(presentation.shown, Some(frame));
        }
        assert!(!presentation.advance(game.moves));
    }

    #[test]
    fn switching_workers_keeps_every_frame_but_manual_cancellation_discards_stale_frames() {
        let (first, rx) = mpsc::channel();
        let mut p = Presentation::default();
        p.attach(rx);
        let frame = Frame {
            board: Game::new(1).board,
            score: 0,
            moves: 1,
            undos: 0,
            masks: [0; 16],
            strategy: Default::default(),
            direction: None,
        };
        first.send(frame).unwrap();
        let (_next, next_rx) = mpsc::channel();
        p.attach(next_rx);
        assert!(
            !p.advance(0),
            "an uncommitted worker cannot change the visible saved game"
        );
        assert!(p.advance(1));
        assert_eq!(p.shown, Some(frame));
        p.clear();
        assert!(!p.advance(1));
        assert!(p.shown.is_none());
    }
}
