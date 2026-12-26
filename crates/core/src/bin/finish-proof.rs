//! Resume recorded final checkpoints with their real saved RNG. Earlier
//! accepted turns are reused, not replanned; the resulting full traces replay.
use snake2048_core::{
    Action, Game,
    apex::{CompletedTurn, Controller, Status},
};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, BufWriter, Write},
    path::Path,
};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let source = args.get(1).expect("source trace directory");
    let dest = args.get(2).expect("output directory");
    assert_ne!(
        Path::new(source).canonicalize().unwrap(),
        fs::canonicalize(dest).unwrap_or_default()
    );
    fs::create_dir_all(dest).unwrap();
    let mut results = Vec::new();
    for seed in [11, 12, 13] {
        let (mut game, _): (Game, u64) =
            serde_json::from_reader(File::open(format!("{source}/seed{seed}-save.json")).unwrap())
                .unwrap();
        assert!(game.validate() && game.board.is_over());
        let initial = game.clone();
        let mut out = BufWriter::new(File::create(format!("{dest}/seed{seed}.jsonl")).unwrap());
        let mut last = None;
        for line in
            BufReader::new(File::open(format!("{source}/seed{seed}.jsonl")).unwrap()).lines()
        {
            let record: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
            match record["type"].as_str().unwrap() {
                "header" => writeln!(out, "{record}").unwrap(),
                "turn" => {
                    if let Some(previous) = last.replace(record) {
                        writeln!(out, "{previous}").unwrap();
                    }
                }
                "end" => assert_eq!(record["moves"].as_u64(), Some(u64::from(game.moves))),
                other => panic!("unexpected record {other}"),
            }
        }
        let last = last.unwrap();
        let old_turn: CompletedTurn = serde_json::from_value(last["turn"].clone()).unwrap();
        assert_eq!(old_turn.after, game.board);
        assert_eq!(game.undo_board(), Some(old_turn.before));
        let mut bot = Controller::until_game_over();
        let mut completed = None;
        let mut stopped = false;
        for _ in 0..20_000 {
            let action = bot.decide_with_undo(game.board, game.undo_board(), true);
            if let Some(turn) = bot.completed {
                completed = Some(turn);
            }
            match action {
                Action::Undo => assert!(game.undo()),
                Action::Move(d) => assert!(game.play(d)),
                Action::Stop => {
                    stopped = true;
                    break;
                }
            }
        }
        assert!(stopped);
        assert_eq!((game.moves, game.score), (initial.moves, initial.score));
        let extra_undos = game.undos - initial.undos;
        let final_turn = if let Some(mut turn) = completed {
            assert_eq!(turn.before, old_turn.before);
            // These checkpoints used the same final direction throughout.
            assert_eq!(turn.choice.direction, old_turn.choice.direction);
            assert!(turn.retry_prefix.is_none() && old_turn.retry_prefix.is_none());
            turn.rerolls += old_turn.rerolls;
            assert_eq!(turn.rerolls, old_turn.rerolls + extra_undos);
            assert_eq!(bot.status, Status::Complete);
            serde_json::json!({"type":"turn", "turn":turn})
        } else {
            assert_eq!(bot.status, Status::NoEscape);
            assert_eq!(extra_undos, 0);
            last
        };
        writeln!(out, "{final_turn}").unwrap();
        let status = format!("{:?}", bot.status);
        writeln!(
            out,
            "{}",
            serde_json::json!({"type":"end", "max":game.board.max_tile(),
            "moves":game.moves,"undos":game.undos,"score":game.score,"status":status})
        )
        .unwrap();
        out.flush().unwrap();
        serde_json::to_writer_pretty(
            File::create(format!("{dest}/seed{seed}-save.json")).unwrap(),
            &(&game, game.score),
        )
        .unwrap();
        results.push(
            serde_json::json!({"seed":seed,"status":status,"extra_undos":extra_undos,
            "before":initial.board.values(),"after":game.board.values(),"score":game.score,
            "moves":game.moves,"undos":game.undos}),
        );
    }
    let result = serde_json::json!({"scope":"Real saved RNG resumed only at the final checkpoint. Earlier accepted turns reused; not three new planner runs.", "games":results});
    fs::write(
        format!("{dest}/results.json"),
        serde_json::to_string_pretty(&result).unwrap(),
    )
    .unwrap();
    println!("{}", serde_json::to_string_pretty(&result).unwrap());
}
