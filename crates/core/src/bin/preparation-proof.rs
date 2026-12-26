//! Export the next required pair certificate and replay real observed spawns.
use snake2048_core::{Action, Board, Game, apex};
fn main() {
    let values = std::env::args()
        .skip(1)
        .find(|s| !s.starts_with("--"))
        .map(|path| serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap())
        .unwrap_or([
            4, 8, 8, 0, 32, 64, 256, 8, 512, 1024, 2048, 4096, 65536, 32768, 16384, 8192,
        ]);
    let initial = Board::from_values(values).unwrap();
    let start = std::time::Instant::now();
    let proof = apex::prepare_next_pair(initial);
    let mut cases = Vec::new();
    if std::env::args().any(|s| s == "--simulate")
        && let Some(p) = &proof
    {
        for seed in [7, 731, 1945] {
            let mut game = Game::new(seed);
            game.board = initial;
            let mut bot = p.controller();
            let mut tag = p.tracker();
            let mut undo = tag;
            let mut events = Vec::new();
            let mut done = false;
            for _ in 0..500_000 {
                let before = game.board;
                let action = bot.decide(before, game.can_undo(), true);
                if bot.completed.is_some() && p.completed(before, tag) {
                    done = true;
                    break;
                }
                match action {
                    Action::Move(d) => {
                        undo = tag;
                        tag = tag.slide(before, d).unwrap();
                        assert!(game.play(d));
                    }
                    Action::Undo => {
                        assert!(game.undo());
                        tag = undo;
                    }
                    Action::Stop => panic!("{seed}: {:?}", bot.status),
                }
                events.push(serde_json::json!({"before":before.values(),"after":game.board.values(),"action":match action{Action::Move(d)=>d.name(),Action::Undo=>"Undo",Action::Stop=>unreachable!()},"score":game.score,"moves":game.moves,"undos":game.undos,"tag":tag.waiter,"tracker":tag}));
            }
            assert!(done, "seed {seed}: no completed required pair");
            cases.push(serde_json::json!({"seed":seed,"moves":game.moves,"undos":game.undos,"score":game.score,"final":game.board.values(),"tag":tag.waiter,"tracker":tag,"events":events}));
        }
    }
    println!("{}",serde_json::to_string_pretty(&serde_json::json!({"initial":values,"goalCell":proof.as_ref().map(|p|p.recipient),"goalTile":proof.as_ref().map(|p|p.tile*2),"status":if proof.is_some(){"complete-next-pair"}else{"bounded-search-inconclusive"},"seconds":start.elapsed().as_secs_f64(),"proof":proof,"cases":cases})).unwrap());
}
