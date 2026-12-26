//! Export and replay an exact mate/delivery certificate, including both
//! original tile identities and real single-move Undo sampling.
use snake2048_core::{Action, Board, Game, apex};
fn main() {
    let values = if let Some(path) = std::env::args().skip(1).find(|s| !s.starts_with("--")) {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    } else {
        [2, 0, 2, 4, 0, 64, 8, 2, 8, 4, 256, 16, 32768, 8192, 4096, 4]
    };
    let initial = Board::from_values(values).unwrap();
    let start = std::time::Instant::now();
    let proof = apex::prepare_delivery(initial);
    if let Some(p) = &proof {
        let mut b = initial;
        let mut t = p.tracker();
        for step in &p.steps {
            assert_eq!(step.before, b);
            t = t.slide(b, step.choice.direction).unwrap();
            let mut after = b.slide(step.choice.direction).unwrap().0;
            for i in 0..16 {
                if p.protected & (1 << i) != 0 {
                    assert_eq!(after.0[i], initial.0[i]);
                }
            }
            assert_eq!(after.0[step.choice.cell], 0);
            assert_eq!(p.protected & (1 << step.choice.cell), 0);
            after.0[step.choice.cell] = step.choice.exponent;
            assert_eq!(after, step.after);
            b = after;
        }
        assert!(p.completed(b, t));
        if !p.bypass {
            assert_eq!(t.waiter, t.blocker);
        }
    }
    let mut cases = Vec::new();
    if std::env::args().any(|s| s == "--simulate")
        && let Some(p) = &proof
    {
        for seed in [7, 731, 1945] {
            let mut game = Game::new(seed);
            game.board = initial;
            let mut bot = apex::Controller::until_game_over();
            let mut t = p.tracker();
            let mut undo = t;
            let mut events = Vec::new();
            let mut done = false;
            for _ in 0..500_000 {
                let before = game.board;
                let action = bot.decide(before, game.can_undo(), true);
                if bot.completed.is_some() && p.completed(before, t) {
                    done = true;
                    break;
                }
                match action {
                    Action::Move(d) => {
                        undo = t;
                        t = t.slide(before, d).unwrap();
                        assert!(game.play(d));
                    }
                    Action::Undo => {
                        assert!(game.undo());
                        t = undo;
                    }
                    Action::Stop => panic!("seed {seed}: {:?}", bot.status),
                }
                events.push(serde_json::json!({"before":before.values(),"after":game.board.values(),
                    "action":match action{Action::Move(d)=>d.name(),Action::Undo=>"Undo",Action::Stop=>unreachable!()},
                    "score":game.score,"moves":game.moves,"undos":game.undos,"tracker":t}));
            }
            assert!(done, "seed {seed}: incomplete exact delivery");
            cases.push(
                serde_json::json!({"seed":seed,"moves":game.moves,"undos":game.undos,
                "score":game.score,"final":game.board.values(),"tracker":t,"events":events}),
            );
        }
    }
    println!("{}",serde_json::to_string_pretty(&serde_json::json!({"initial":values,
        "seconds":start.elapsed().as_secs_f64(),"status":if proof.is_some(){"complete-exact-delivery"}else{"bounded-search-inconclusive"},
        "goalCell":proof.as_ref().map(|p|p.recipient),"goalTile":proof.as_ref().map(|p|p.goal_tile),"proof":proof,"cases":cases})).unwrap());
}
