//! Runs the same observation-only controller used by the desktop app.
use serde::{Deserialize, Serialize};
use snake2048_core::{
    Action, Game,
    apex::{self, CompletedTurn},
};
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
    time::Instant,
};
#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Record {
    Header {
        version: u8,
        seed: u64,
        width: usize,
        depth: usize,
        retry_limit: u32,
    },
    Turn {
        turn: CompletedTurn,
    },
    End {
        max: u32,
        moves: u32,
        undos: u32,
        score: u64,
        status: String,
    },
}
fn replay(path: &str) {
    let mut game = None;
    let mut turns = 0;
    let mut finished = false;
    for line in BufReader::new(File::open(path).unwrap()).lines() {
        match serde_json::from_str::<Record>(&line.unwrap()).unwrap() {
            Record::Header { version, seed, .. } => {
                assert_eq!(version, 1);
                assert!(game.is_none());
                game = Some(Game::new(seed));
            }
            Record::Turn { turn } => {
                assert!(!finished);
                let g = game.as_mut().unwrap();
                assert_eq!(g.board, turn.before);
                assert!(turn.rerolls <= 4096);
                let slid = g.board.slide(turn.choice.direction).unwrap().0;
                assert!(
                    turn.choice.cell < 16
                        && slid.0[turn.choice.cell] == 0
                        && matches!(turn.choice.exponent, 1 | 2)
                );
                let mut wanted = slid;
                wanted.0[turn.choice.cell] = turn.choice.exponent;
                assert_eq!(wanted, turn.after);
                if let Some(prefix) = turn.retry_prefix {
                    assert!(prefix.count <= turn.rerolls);
                }
                for retry in 0..=turn.rerolls {
                    assert_eq!(g.board, turn.before);
                    let direction = turn
                        .retry_prefix
                        .filter(|p| retry < p.count)
                        .map_or(turn.choice.direction, |p| p.direction);
                    let attempted = turn.before.slide(direction).unwrap().0;
                    assert!(g.play(direction));
                    assert!(g.board.is_spawn_of(attempted));
                    if retry < turn.rerolls {
                        assert!(g.undo());
                    } else {
                        assert_eq!(g.board, wanted);
                    }
                }
                turns += 1;
            }
            Record::End {
                max,
                moves,
                undos,
                score,
                status,
            } => {
                assert!(!finished);
                let g = game.as_ref().unwrap();
                assert_eq!(
                    (g.board.max_tile(), g.moves, g.undos, g.score),
                    (max, moves, undos, score)
                );
                if status == "Complete" {
                    assert!(max >= 131072);
                } else if status == "NoEscape" {
                    assert!(g.board.is_over());
                    assert_eq!(
                        apex::analyze_escape(g.undo_board().expect("known final Undo position"))
                            .surviving_outcomes,
                        0
                    );
                } else {
                    assert_eq!(status, "SampleLimit");
                }
                assert_eq!(turns, moves);
                finished = true;
            }
        }
    }
    assert!(finished, "incomplete trace");
    let g = game.unwrap();
    println!(
        "REPLAY PASS max={} moves={} undos={} score={}; every rejected spawn and single-move Undo replayed",
        g.board.max_tile(),
        g.moves,
        g.undos,
        g.score
    );
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    if let Some(path) = args.iter().find_map(|s| s.strip_prefix("--analyze-save=")) {
        let (g, _): (Game, u64) = serde_json::from_reader(File::open(path).unwrap()).unwrap();
        assert!(g.validate(), "invalid save");
        let directions: Vec<_> = snake2048_core::Direction::ALL
            .into_iter()
            .filter(|&d| g.board.slide(d).is_some())
            .collect();
        let before = g.undo_board();
        let verified = before.is_some_and(|b| {
            snake2048_core::Direction::ALL.into_iter().any(|d| {
                b.slide(d)
                    .is_some_and(|(slid, _)| g.board.is_spawn_of(slid))
            })
        });
        let report = before.filter(|_| verified).map(apex::analyze_escape);
        let status = if !g.board.is_over() {
            "moves_available"
        } else if report.is_none() {
            "undo_position_unknown"
        } else if report.is_some_and(|r| r.surviving_outcomes == 0) {
            "no_one_undo_escape"
        } else {
            "rescue_exists"
        };
        println!("{}",serde_json::to_string_pretty(&serde_json::json!({"status":status,"score":g.score,"current_legal_directions":directions,"undo_origin_verified":verified,"undo_check":report.map(|r|serde_json::json!({"legal_directions":r.legal_directions,"checked_outcomes":r.outcomes,"surviving_outcomes":r.surviving_outcomes,"example":r.best.map(|c|serde_json::json!({"direction":c.direction,"row":c.cell/4+1,"column":c.cell%4+1,"tile":1u32<<c.exponent}))}))})).unwrap());
        return;
    }
    if let Some(path) = args.iter().find_map(|s| s.strip_prefix("--replay=")) {
        replay(path);
        return;
    }
    let seed = args.get(1).and_then(|x| x.parse().ok()).unwrap_or(1);
    let width = args.get(2).and_then(|x| x.parse().ok()).unwrap_or(128);
    let depth = args.get(3).and_then(|x| x.parse().ok()).unwrap_or(3);
    let mut trace = args
        .iter()
        .find_map(|s| s.strip_prefix("--trace="))
        .map(|p| BufWriter::new(File::create(p).unwrap()));
    let mut write_record = |r: Record| {
        if let Some(out) = &mut trace {
            serde_json::to_writer(&mut *out, &r).unwrap();
            writeln!(out).unwrap();
        }
    };
    write_record(Record::Header {
        version: 1,
        seed,
        width,
        depth,
        retry_limit: 4096,
    });
    let mut g = Game::new(seed);
    let mut bot = apex::Controller::with_search(width, depth);
    if args.iter().any(|s| s == "--until-game-over") {
        bot.stop_at = None;
    }
    let start = Instant::now();
    let mut milestone = 0;
    let mut actions = 0u64;
    let mut anchor_departures = 0;
    let mut up_moves = 0;
    let max_moves = args
        .iter()
        .find_map(|s| s.strip_prefix("--max-moves="))
        .map(|s| s.parse::<u32>().expect("max-moves must be an integer"));
    let mut sample_limit = false;
    loop {
        actions += 1;
        assert!(actions <= 20_000_000, "physical action limit");
        let action = bot.decide(g.board, g.can_undo(), true);
        if let Some(turn) = bot.completed {
            write_record(Record::Turn { turn });
            let max = g.board.max_tile();
            if max > milestone || g.moves.is_multiple_of(5000) {
                milestone = max;
                println!(
                    "seed={seed} moves={} max={max} sum={} undos={} elapsed_s={:.1} board={:?}",
                    g.moves,
                    g.board.sum(),
                    g.undos,
                    start.elapsed().as_secs_f64(),
                    g.board.values()
                );
            }
            if max_moves.is_some_and(|limit| g.moves >= limit) {
                sample_limit = true;
                break;
            }
        }
        match action {
            Action::Move(d) => {
                let before = g.board;
                assert!(g.play(d));
                let max = before.max_tile();
                if max >= 2048 && before.values()[12] == max && g.board.values()[12] < max {
                    anchor_departures += 1;
                }
                if d == snake2048_core::Direction::Up {
                    up_moves += 1;
                }
            }
            Action::Undo => {
                assert!(g.undo());
            }
            Action::Stop => break,
        }
    }
    write_record(Record::End {
        max: g.board.max_tile(),
        moves: g.moves,
        undos: g.undos,
        score: g.score,
        status: if sample_limit {
            "SampleLimit".into()
        } else {
            format!("{:?}", bot.status)
        },
    });
    if let Some(path) = args.iter().find_map(|s| s.strip_prefix("--save=")) {
        serde_json::to_writer_pretty(File::create(path).unwrap(), &(&g, g.score)).unwrap();
    }
    println!(
        "FINAL seed={seed} max={} moves={} undos={} score={} status={:?} sample_limit={sample_limit} physical_actions={actions} anchor_departures={anchor_departures} up_moves={up_moves} elapsed_s={:.1} board={:?}",
        g.board.max_tile(),
        g.moves,
        g.undos,
        g.score,
        bot.status,
        start.elapsed().as_secs_f64(),
        g.board.values()
    );
}
