//! Replayable physical certificate for a strictly masked auxiliary snake.
use snake2048_core::{Action, Board, Game, apex};
fn main() {
    let values = if let Some(path) = std::env::args().skip(1).find(|s| !s.starts_with("--")) {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    } else {
        [2, 0, 2, 4, 0, 64, 8, 2, 8, 4, 256, 16, 32768, 8192, 4096, 4]
    };
    let board = Board::from_values(values).unwrap();
    let started = std::time::Instant::now();
    let proof = apex::prepare_snake(board);
    if let Some(proof) = &proof {
        let mut current = board;
        for step in &proof.steps {
            assert_eq!(current, step.before);
            let mut slid = current.slide(step.choice.direction).unwrap().0;
            for (i, &value) in board.0.iter().enumerate() {
                if proof.protected & (1 << i) != 0 {
                    assert_eq!(slid.0[i], value);
                }
            }
            assert_eq!(slid.0[step.choice.cell], 0);
            assert_eq!(proof.protected & (1 << step.choice.cell), 0);
            slid.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(slid, step.after);
            current = slid;
        }
        assert!(current.values()[proof.recipient] > proof.initial_tile);
    }
    let mut cases = Vec::new();
    if std::env::args().any(|s| s == "--simulate")
        && let Some(proof) = &proof
    {
        for seed in [7, 731, 1945] {
            let mut game = Game::new(seed);
            game.board = board;
            let mut bot = apex::Controller::until_game_over();
            let mut events = Vec::new();
            let mut done = false;
            for _ in 0..10_000 {
                let before = game.board;
                let action = bot.decide(before, game.can_undo(), true);
                if bot.completed.is_some()
                    && game.board.values()[proof.recipient] > proof.initial_tile
                {
                    done = true;
                    break;
                }
                match action {
                    Action::Move(d) => assert!(game.play(d)),
                    Action::Undo => assert!(game.undo()),
                    Action::Stop => panic!("seed {seed}: {:?}", bot.status),
                }
                events.push(serde_json::json!({
                    "before": before.values(), "action": match action {
                        Action::Move(d) => d.name(), Action::Undo => "Undo", Action::Stop => unreachable!()
                    }, "after": game.board.values(), "score": game.score,
                    "moves": game.moves, "undos": game.undos
                }));
            }
            assert!(done, "seed {seed}: route did not complete");
            cases.push(serde_json::json!({"seed": seed, "moves": game.moves,
                "undos": game.undos, "score": game.score, "final": game.board.values(), "events": events}));
        }
    }
    println!("{}", serde_json::to_string_pretty(&serde_json::json!({
        "initial": values, "seconds": started.elapsed().as_secs_f64(),
        "goalCell": proof.as_ref().map(|p| p.recipient),
        "goalTile": proof.as_ref().map(|p| p.initial_tile * 2),
        "status": if proof.is_some() { "complete-certificate" } else { "bounded-search-inconclusive" },
        "proof": proof, "cases": cases
    })).unwrap());
}
