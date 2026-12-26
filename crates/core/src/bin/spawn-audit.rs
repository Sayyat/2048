//! Test natural trajectories and fork all physical 2/4 outcomes at roomy,
//! single-listed-plan positions. Shared memo state is restored after probes.
use snake2048_core::{
    Action, Board, Game,
    apex::{CompletedTurn, Controller},
};
use std::{
    collections::HashSet,
    fs::File,
    io::{BufWriter, Write},
};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.get(1).is_some_and(|s| s == "--probe-parity") {
        println!(
            "PROBE PARITY PASS outcomes={}",
            snake2048_core::apex::audit::verify_probe_parity()
        );
        return;
    }
    if let Some(path) = args.get(1).and_then(|s| s.strip_prefix("--tail-domain=")) {
        let cases = snake2048_core::apex::audit::audit_tail_domain();
        serde_json::to_writer_pretty(File::create(path).unwrap(), &cases).unwrap();
        println!(
            "TAIL DOMAIN cases={} outcomes={}",
            cases.len(),
            cases.iter().map(|c| c.outcomes.len()).sum::<usize>()
        );
        return;
    }
    if let Some(prefix) = args.get(1).and_then(|s| s.strip_prefix("--replay=")) {
        use std::io::BufRead;
        let mut game: Game =
            serde_json::from_reader(File::open(format!("{prefix}-start.json")).unwrap()).unwrap();
        for line in
            std::io::BufReader::new(File::open(format!("{prefix}-trace.jsonl")).unwrap()).lines()
        {
            let turn: CompletedTurn = serde_json::from_str(&line.unwrap()).unwrap();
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
        }
        let end: Game =
            serde_json::from_reader(File::open(format!("{prefix}-end.json")).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(&game).unwrap(),
            serde_json::to_value(&end).unwrap()
        );
        println!(
            "REPLAY PASS moves={} undos={} score={}",
            game.moves, game.undos, game.score
        );
        return;
    }
    let seed: u64 = args.get(1).unwrap().parse().unwrap();
    let turns: u32 = args.get(2).unwrap().parse().unwrap();
    let limit: usize = args.get(3).unwrap().parse().unwrap();
    let dest = args.get(4).unwrap();
    let mut game = if let Some(path) = args.iter().find_map(|s| s.strip_prefix("--save=")) {
        serde_json::from_reader::<_, (Game, u64)>(File::open(path).unwrap())
            .unwrap()
            .0
    } else {
        Game::new(seed)
    };
    if let Some(values) = args.iter().find_map(|s| s.strip_prefix("--board=")) {
        let values: Vec<u32> = values.split(',').map(|s| s.parse().unwrap()).collect();
        game.board = Board::from_values(values.try_into().unwrap()).unwrap();
    }
    let start = game.clone();
    serde_json::to_writer(File::create(format!("{dest}-start.json")).unwrap(), &start).unwrap();
    let mut bot = Controller::until_game_over();
    bot.depth = 6;
    let mut cases = BufWriter::new(File::create(format!("{dest}-cases.jsonl")).unwrap());
    let mut trace = BufWriter::new(File::create(format!("{dest}-trace.jsonl")).unwrap());
    let mut audited = 0;
    let mut singleton = 0;
    let mut missed_same_goal = 0;
    let mut rejected_local = 0;
    let mut seen = HashSet::new();
    let mut actions = 0;
    let mut roomy_seen = 0usize;
    let mut outcomes_probed = 0usize;
    let stride: u32 = args
        .iter()
        .find_map(|s| s.strip_prefix("--stride="))
        .map_or(1, |s| s.parse().unwrap());
    let all = args.iter().any(|s| s == "--all");
    let sample_every: u32 = args
        .iter()
        .find_map(|s| s.strip_prefix("--sample-every="))
        .map_or(0, |s| s.parse().unwrap());
    loop {
        actions += 1;
        assert!(actions < 2_000_000);
        let action = bot.decide_with_undo(game.board, game.undo_board(), true);
        if args
            .iter()
            .find_map(|s| s.strip_prefix("--context-at="))
            .is_some_and(|s| s.parse::<u32>().unwrap() == game.moves)
            && matches!(action, Action::Move(_))
        {
            println!("CONTEXT {} {}", game.moves, bot.audit_goal_context());
            break;
        }
        if let Some(turn) = bot.completed {
            writeln!(trace, "{}", serde_json::to_string(&turn).unwrap()).unwrap();
            if game.moves - start.moves >= turns {
                break;
            }
        }
        if matches!(action, Action::Move(_))
            && audited < limit
            && (game.moves - start.moves).is_multiple_of(stride)
            && seen.insert((
                game.board,
                match action {
                    Action::Move(d) => d,
                    _ => unreachable!(),
                },
            ))
        {
            if bot.roomy_plan_summary().is_some() {
                roomy_seen += 1;
            }
            let probe_all = all
                || (sample_every > 0 && (game.moves - start.moves).is_multiple_of(sample_every));
            if let Some(case) = bot.audit_spawn_options(!probe_all) {
                outcomes_probed += case.outcomes.len();
                let accepted = case.outcomes.iter().filter(|o| o.accepted).count();
                let missed = case
                    .outcomes
                    .iter()
                    .filter(|o| !o.accepted && o.same_goal_witness)
                    .count();
                let local = case
                    .outcomes
                    .iter()
                    .filter(|o| !o.accepted && o.local_witness)
                    .count();
                if accepted == 1 {
                    singleton += 1;
                }
                missed_same_goal += missed;
                rejected_local += local;
                audited += 1;
                writeln!(cases,"{}",serde_json::json!({"turn":game.moves,"case":case,"accepted":accepted,"missed_same_goal":missed,"rejected_local":local})).unwrap();
                cases.flush().unwrap();
                println!(
                    "AUDIT seed={seed} case={audited} turn={} kind={} accepted={accepted} missed_same_goal={missed}",
                    game.moves, case.kind
                );
            }
        }
        match action {
            Action::Move(d) => assert!(game.play(d)),
            Action::Undo => assert!(game.undo()),
            Action::Stop => break,
        }
    }
    cases.flush().unwrap();
    trace.flush().unwrap();
    serde_json::to_writer(File::create(format!("{dest}-end.json")).unwrap(), &game).unwrap();
    let report = serde_json::json!({"seed":seed,"start":start.board.values(),"end":game.board.values(),"moves":game.moves-start.moves,"undos":game.undos-start.undos,"score":game.score,"max":game.board.max_tile(),"cases":audited,"roomy_seen":roomy_seen,"outcomes_probed":outcomes_probed,"single_accepted_cases":singleton,"missed_same_goal":missed_same_goal,"rejected_local":rejected_local,"status":format!("{:?}",bot.status)});
    std::fs::write(
        format!("{dest}-result.json"),
        serde_json::to_string_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("{report}");
}
