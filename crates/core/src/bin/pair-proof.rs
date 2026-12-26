use snake2048_core::{Board, apex};
fn main() {
    if let Some(path) =
        std::env::args().find_map(|s| s.strip_prefix("--replay=").map(str::to_owned))
    {
        let report: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        for case in report["cases"].as_array().unwrap() {
            let mut game = snake2048_core::Game::new(case["seed"].as_u64().unwrap());
            let initial: [u32; 16] = serde_json::from_value(report["initial"].clone()).unwrap();
            game.board = Board::from_values(initial).unwrap();
            for event in case["events"].as_array().unwrap() {
                assert_eq!(
                    serde_json::to_value(game.board.values()).unwrap(),
                    event["before"]
                );
                let action = event["action"].as_str().unwrap().to_ascii_lowercase();
                if action == "undo" {
                    assert!(game.undo());
                } else {
                    let direction = match action.as_str() {
                        "down" => snake2048_core::Direction::Down,
                        "left" => snake2048_core::Direction::Left,
                        "right" => snake2048_core::Direction::Right,
                        "up" => snake2048_core::Direction::Up,
                        _ => panic!("invalid action"),
                    };
                    assert!(game.play(direction));
                }
                assert_eq!(
                    serde_json::to_value(game.board.values()).unwrap(),
                    event["after"]
                );
                assert_eq!(game.score, event["score"].as_u64().unwrap());
                assert_eq!(u64::from(game.moves), event["moves"].as_u64().unwrap());
                assert_eq!(u64::from(game.undos), event["undos"].as_u64().unwrap());
            }
            let goal_cell = report["goalCell"].as_u64().unwrap_or(9) as usize;
            let goal_tile = report["goalTile"].as_u64().unwrap_or(256) as u32;
            assert_eq!(game.board.values()[goal_cell], goal_tile);
        }
        println!("SIMULATION REPLAY PASS: every random spawn, score and single-move Undo checked.");
        return;
    }
    let blocker = std::env::args().find_map(|s| {
        s.strip_prefix("--blocker=")
            .map(|v| v.parse::<u32>().expect("blocker must be 2, 4 or 8"))
    });
    let secondary = std::env::args().any(|s| s == "--secondary");
    let gap = std::env::args().any(|s| s == "--gap");
    let tail = std::env::args().any(|s| s == "--tail");
    let board_file = std::env::args().find_map(|s| s.strip_prefix("--board=").map(str::to_owned));
    let b = if let Some(path) = board_file {
        let values = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        Board::from_values(values).unwrap()
    } else if secondary {
        Board::from_values([
            2, 4, 8, 0, 256, 128, 32, 8, 32, 512, 1024, 256, 65536, 8192, 4096, 512,
        ])
        .unwrap()
    } else if let Some(tile) = blocker {
        assert!([2, 4, 8].contains(&tile));
        Board::from_values([
            2, 0, 4, 0, 0, 32, 0, 0, 16, tile, 128, 256, 4096, 1024, 512, 8,
        ])
        .unwrap()
    } else {
        Board::from_values([
            8, 16, 32, 0, 16, 2, 4, 4, 4, 128, 256, 4, 4096, 2048, 1024, 128,
        ])
        .unwrap()
    };
    let started = std::time::Instant::now();
    let chain = std::env::args().any(|s| s == "--chain");
    let (goal_cell, goal_tile) = if secondary {
        (14, b.values()[14] * 2)
    } else if blocker.is_some() {
        (14, 1024)
    } else if chain {
        (14, 2048)
    } else {
        (9, 256)
    };
    let proof = if tail {
        apex::prepare_tail(b)
    } else if gap {
        apex::prepare_gap(b)
    } else if secondary {
        apex::prepare_secondary(b)
    } else if blocker.is_some() {
        apex::prepare_blocker(b)
    } else if chain {
        apex::prepare_chain(b, 9)
    } else {
        apex::prepare_pair(b, 9, 512, 96)
    }
    .expect("bounded search found no complete route");
    let (goal_cell, goal_tile) = if gap || tail {
        (proof.recipient, proof.tile * 2)
    } else {
        (goal_cell, goal_tile)
    };
    println!(
        "steps={} expanded={} seconds={:.2}",
        proof.steps.len(),
        proof.expanded,
        started.elapsed().as_secs_f64()
    );
    for step in &proof.steps {
        println!(
            "{:?} spawn {} at [{},{}]: {:?}",
            step.choice.direction,
            1u32 << step.choice.exponent,
            step.choice.cell / 4 + 1,
            step.choice.cell % 4 + 1,
            step.after.values()
        );
    }
    if let Some(path) = std::env::args().find_map(|s| s.strip_prefix("--save=").map(str::to_owned))
    {
        std::fs::write(path, serde_json::to_string_pretty(&proof).unwrap()).unwrap();
    }
    if let Some(path) =
        std::env::args().find_map(|s| s.strip_prefix("--simulate-save=").map(str::to_owned))
    {
        let mut cases = Vec::new();
        for seed in [7, 731, 1945] {
            let mut game = snake2048_core::Game::new(seed);
            game.board = b;
            let mut bot = apex::Controller::until_game_over();
            let mut events = Vec::new();
            let physical_limit = if secondary || gap || tail {
                250_000
            } else {
                20_000
            };
            for _ in 0..physical_limit {
                let before = game.board.values();
                let decision = bot.decide(game.board, game.can_undo(), true);
                if game.board.values()[goal_cell] == goal_tile
                    && decision != snake2048_core::Action::Undo
                {
                    assert_eq!(bot.completed.unwrap().after, game.board);
                    break;
                }
                let action = match decision {
                    snake2048_core::Action::Move(direction) => {
                        assert_ne!(direction, snake2048_core::Direction::Up);
                        assert!(game.play(direction));
                        direction.name()
                    }
                    snake2048_core::Action::Undo => {
                        assert!(game.undo());
                        "undo"
                    }
                    snake2048_core::Action::Stop => panic!("stopped {:?}", bot.status),
                };
                events.push(serde_json::json!({"action":action,"before":before,"after":game.board.values(),"score":game.score,"moves":game.moves,"undos":game.undos}));
            }
            assert_eq!(game.board.values()[goal_cell], goal_tile);
            assert_eq!(bot.completed.unwrap().after, game.board);
            println!(
                "SIMULATION seed={seed} moves={} undos={} score={} goal={goal_tile}",
                game.moves, game.undos, game.score
            );
            cases.push(serde_json::json!({"seed":seed,"moves":game.moves,"undos":game.undos,"score":game.score,"final":game.board.values(),"events":events}));
        }
        std::fs::write(path,serde_json::to_string_pretty(&serde_json::json!({"schema":"two-row-simulation-v2","initial":b.values(),"goalCell":goal_cell,"goalTile":goal_tile,"cases":cases})).unwrap()).unwrap();
    }
}
