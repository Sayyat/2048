//! Replayable saved-game continuations. Only board observations reach Apex.
use snake2048_core::{Action, Board, Game, apex};
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
    time::Instant,
};

fn load(path: &str) -> Game {
    let mut value: serde_json::Value = serde_json::from_reader(File::open(path).unwrap()).unwrap();
    if value.is_array() {
        value = value[0].take();
    }
    let game: Game = serde_json::from_value(value).unwrap();
    assert!(game.validate(), "invalid saved game");
    game
}

fn ideal(board: Board) -> bool {
    let snake = [12, 13, 14, 15, 11, 10, 9, 8, 4, 5, 6, 7, 3, 2, 1, 0];
    let largest = board.0[12];
    largest >= 16
        && snake
            .iter()
            .enumerate()
            .all(|(n, &i)| board.0[i] == largest - n as u8)
}

fn replay(input: &str, prefix: &str) {
    let mut game = load(input);
    let start = game.moves;
    let mut turns = 0;
    for line in BufReader::new(File::open(format!("{prefix}-trace.jsonl")).unwrap()).lines() {
        let turn: apex::CompletedTurn = serde_json::from_str(&line.unwrap()).unwrap();
        assert_eq!(game.board, turn.before);
        assert!(turn.rerolls <= 4096);
        let mut wanted = turn.before.slide(turn.choice.direction).unwrap().0;
        assert!(turn.choice.cell < 16 && wanted.0[turn.choice.cell] == 0);
        assert!(matches!(turn.choice.exponent, 1 | 2));
        wanted.0[turn.choice.cell] = turn.choice.exponent;
        assert_eq!(wanted, turn.after);
        if let Some(retry) = turn.retry_prefix {
            assert!(retry.count <= turn.rerolls);
        }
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
        turns += 1;
    }
    let expected = load(&format!("{prefix}-game.json"));
    assert_eq!(
        serde_json::to_value(&game).unwrap(),
        serde_json::to_value(expected).unwrap()
    );
    assert_eq!(turns, game.moves - start);
    println!(
        "REPLAY PASS turns={turns} moves={} undos={}",
        game.moves, game.undos
    );
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.get(1).is_some_and(|s| s == "--replay") {
        replay(&args[2], &args[3]);
        return;
    }
    assert!(
        args.len() >= 3,
        "continuation-bench INPUT_GAME OUTPUT_PREFIX [MOVE_LIMIT]"
    );
    let mut game = load(&args[1]);
    let prefix = &args[2];
    let limit: u32 = args.get(3).map_or(100_000, |s| s.parse().unwrap());
    let start_moves = game.moves;
    let mut reported = start_moves;
    let mut controller = apex::Controller::until_game_over();
    let began = Instant::now();
    let mut longest = 0f64;
    let mut longest_board = game.board;
    let mut slow = BufWriter::new(File::create(format!("{prefix}-slow.jsonl")).unwrap());
    let mut trace = BufWriter::new(File::create(format!("{prefix}-trace.jsonl")).unwrap());
    let sample_limit;
    loop {
        let start = Instant::now();
        let action = controller.decide_with_undo(game.board, game.undo_board(), true);
        let seconds = start.elapsed().as_secs_f64();
        if seconds > longest {
            longest = seconds;
            longest_board = game.board;
        }
        if seconds >= 1.0 {
            let entry = serde_json::json!({"moves":game.moves,"undos":game.undos,
                "board":game.board,"seconds":seconds,"action":format!("{action:?}")});
            serde_json::to_writer(&mut slow, &entry).unwrap();
            writeln!(slow).unwrap();
            slow.flush().unwrap();
        }
        if let Some(turn) = controller.completed {
            serde_json::to_writer(&mut trace, &turn).unwrap();
            writeln!(trace).unwrap();
        }
        if game.moves >= reported + 1000 {
            println!(
                "PROGRESS moves={} undos={} seconds={:.1}",
                game.moves,
                game.undos,
                began.elapsed().as_secs_f64()
            );
            trace.flush().unwrap();
            reported = game.moves;
        }
        if action == Action::Stop {
            sample_limit = false;
            break;
        }
        if game.moves - start_moves >= limit {
            sample_limit = true;
            break;
        }
        match action {
            Action::Move(d) => assert!(game.play(d)),
            Action::Undo => assert!(game.undo()),
            Action::Stop => unreachable!(),
        }
    }
    trace.flush().unwrap();
    let result = serde_json::json!({
        "start":start_moves,"moves":game.moves,"undos":game.undos,"score":game.score,
        "board":game.board,"status":format!("{:?}",controller.status),
        "ideal_snake":ideal(game.board),"sample_limit":sample_limit,
        "seconds":began.elapsed().as_secs_f64(),"longest":longest,"longest_board":longest_board
    });
    serde_json::to_writer_pretty(
        File::create(format!("{prefix}-result.json")).unwrap(),
        &result,
    )
    .unwrap();
    serde_json::to_writer(File::create(format!("{prefix}-game.json")).unwrap(), &game).unwrap();
    println!("{result}");
}
