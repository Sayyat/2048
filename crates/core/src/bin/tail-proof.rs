//! Replay an old prefix with its original RNG, then replan only its tail.
use snake2048_core::{
    Action, Game,
    apex::{CompletedTurn, Controller, Status},
};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, BufWriter, Write},
};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let source = args.get(1).expect("source JSONL trace");
    let cut: u32 = args
        .get(2)
        .expect("accepted turns to reuse")
        .parse()
        .unwrap();
    let dest = args.get(3).expect("new output directory");
    fs::create_dir_all(dest).unwrap();
    let mut out = BufWriter::new(File::create(format!("{dest}/tail.jsonl")).unwrap());
    let mut game = None;
    let mut bot = Controller::until_game_over();
    for line in BufReader::new(File::open(source).unwrap()).lines() {
        let line = line.unwrap();
        let record: serde_json::Value = serde_json::from_str(&line).unwrap();
        match record["type"].as_str().unwrap() {
            "header" => {
                assert_eq!(record["version"], 1);
                game = Some(Game::new(record["seed"].as_u64().unwrap()));
                bot.width = record["width"].as_u64().unwrap() as usize;
                bot.depth = record["depth"].as_u64().unwrap() as usize;
                writeln!(out, "{line}").unwrap();
            }
            "turn" => {
                let turn: CompletedTurn = serde_json::from_value(record["turn"].clone()).unwrap();
                let game = game.as_mut().unwrap();
                assert_eq!(game.board, turn.before);
                for retry in 0..=turn.rerolls {
                    let direction = turn
                        .retry_prefix
                        .filter(|p| retry < p.count)
                        .map_or(turn.choice.direction, |p| p.direction);
                    assert!(game.play(direction));
                    if retry < turn.rerolls {
                        assert!(game.undo());
                    }
                }
                assert_eq!(game.board, turn.after);
                writeln!(out, "{line}").unwrap();
                if game.moves == cut {
                    break;
                }
            }
            other => panic!("trace ended before checkpoint: {other}"),
        }
    }
    let mut game = game.unwrap();
    assert_eq!(game.moves, cut);
    let checkpoint = game.clone();
    let mut stopped = false;
    for _ in 0..100_000 {
        let action = bot.decide_with_undo(game.board, game.undo_board(), true);
        if let Some(turn) = bot.completed {
            writeln!(out, "{}", serde_json::json!({"type":"turn", "turn":turn})).unwrap();
        }
        match action {
            Action::Move(d) => assert!(game.play(d)),
            Action::Undo => assert!(game.undo()),
            Action::Stop => {
                stopped = true;
                break;
            }
        }
    }
    assert!(stopped);
    assert_eq!(bot.status, Status::Complete);
    let expected = [
        4, 8, 16, 32, 512, 256, 128, 64, 1024, 2048, 4096, 8192, 131072, 65536, 32768, 16384,
    ];
    assert_eq!(game.board.values(), expected);
    writeln!(out, "{}", serde_json::json!({"type":"end","max":game.board.max_tile(),"moves":game.moves,"undos":game.undos,"score":game.score,"status":"Complete"})).unwrap();
    out.flush().unwrap();
    serde_json::to_writer_pretty(
        File::create(format!("{dest}/tail-save.json")).unwrap(),
        &(&game, game.score),
    )
    .unwrap();
    let result = serde_json::json!({
        "scope":"Historical seed trace prefix reused with real RNG; tail replanned from a checkpoint. Not a new complete game or the user game.",
        "source":source,"cutTurn":cut,"before":checkpoint.board.values(),"after":game.board.values(),
        "tailMoves":game.moves-checkpoint.moves,"tailUndos":game.undos-checkpoint.undos,
        "moves":game.moves,"undos":game.undos,"score":game.score,"status":"Complete"
    });
    fs::write(
        format!("{dest}/result.json"),
        serde_json::to_string_pretty(&result).unwrap(),
    )
    .unwrap();
    println!("{result}");
}
