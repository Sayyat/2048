//! Reconstruct an exact saved Game at a turn of a physically replayable trace.
use snake2048_core::{Game, apex::CompletedTurn};
use std::{
    fs::File,
    io::{BufRead, BufReader},
};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        5,
        "continuation-checkpoint INPUT TRACE MOVES OUTPUT"
    );
    let mut value: serde_json::Value =
        serde_json::from_reader(File::open(&args[1]).unwrap()).unwrap();
    if value.is_array() {
        value = value[0].take();
    }
    let mut game: Game = serde_json::from_value(value).unwrap();
    assert!(game.validate());
    let target: u32 = args[3].parse().unwrap();
    assert!(target > game.moves);
    for line in BufReader::new(File::open(&args[2]).unwrap()).lines() {
        let turn: CompletedTurn = serde_json::from_str(&line.unwrap()).unwrap();
        assert_eq!(game.board, turn.before);
        assert!(turn.rerolls <= 4096);
        for retry in 0..=turn.rerolls {
            assert_eq!(game.board, turn.before);
            let direction = turn
                .retry_prefix
                .filter(|p| retry < p.count)
                .map_or(turn.choice.direction, |p| p.direction);
            assert!(game.play(direction));
            if retry < turn.rerolls {
                assert!(game.undo());
            } else {
                assert_eq!(game.board, turn.after);
            }
        }
        if game.moves == target {
            assert!(game.validate());
            serde_json::to_writer(File::create(&args[4]).unwrap(), &game).unwrap();
            println!("CHECKPOINT PASS moves={} undos={}", game.moves, game.undos);
            return;
        }
    }
    panic!("trace ended at {} before target {target}", game.moves);
}
