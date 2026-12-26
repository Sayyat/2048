//! Probe tight-space alternatives without changing the observed trajectory.
use snake2048_core::{Action, Game, apex::Controller};
use std::{collections::HashSet, io::Write};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let mut game = Game::new(11);
    let mut controller = Controller::until_game_over();
    let mut output = std::io::BufWriter::new(std::fs::File::create(&args[1]).unwrap());
    let mut seen = HashSet::new();
    let mut cases = 0;
    for _ in 0..2400 {
        let action = controller.decide(game.board, game.can_undo(), true);
        if matches!(action, Action::Move(_))
            && controller.plans().len() == 1
            && seen.insert(game.board)
            && let Some(case) = controller.audit_tight_spawn_options()
        {
            let missed = case
                .outcomes
                .iter()
                .filter(|o| !o.accepted && o.same_goal_witness)
                .count();
            serde_json::to_writer(&mut output, &case).unwrap();
            writeln!(output).unwrap();
            output.flush().unwrap();
            cases += 1;
            println!(
                "case={cases} moves={} undos={} same_goal_missed={missed} kind={}",
                game.moves, game.undos, case.kind
            );
            if missed > 0 || cases >= 24 {
                break;
            }
        }
        match action {
            Action::Move(d) => assert!(game.play(d)),
            Action::Undo => assert!(game.undo()),
            Action::Stop => break,
        }
    }
}
