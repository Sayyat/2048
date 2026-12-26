//! Offline counterfactual analysis. Does not change the production controller.
use serde::{Deserialize, Serialize};
use snake2048_core::{
    Action, Board, Direction, Game,
    apex::{Choice, CompletedTurn},
};
use std::{collections::HashMap, fs};

#[derive(Clone, Serialize, Deserialize)]
struct Step {
    before: Board,
    choice: Choice,
    after: Board,
}
enum Search {
    Found(Vec<Step>),
    No,
    Unknown,
}
fn preserves(root: Board, b: Board) -> bool {
    if b.0[12] < root.0[12] || b.0[12] != *b.0.iter().max().unwrap() {
        return false;
    }
    for i in 12..15 {
        match b.0[i].cmp(&root.0[i]) {
            std::cmp::Ordering::Greater => return true,
            std::cmp::Ordering::Less => return false,
            std::cmp::Ordering::Equal => {}
        }
    }
    true
}
fn children(b: Board) -> Vec<Step> {
    let mut steps = Vec::new();
    for direction in [Direction::Down, Direction::Left, Direction::Right] {
        let Some((slid, _)) = b.slide(direction) else {
            continue;
        };
        for cell in 0..16 {
            if slid.0[cell] == 0 {
                for exponent in [1, 2] {
                    let mut after = slid;
                    after.0[cell] = exponent;
                    steps.push(Step {
                        before: b,
                        choice: Choice {
                            direction,
                            cell,
                            exponent,
                        },
                        after,
                    });
                }
            }
        }
    }
    steps
}
fn search(
    root: Board,
    b: Board,
    depth: u8,
    budget: &mut usize,
    memo: &mut HashMap<(Board, u8), bool>,
) -> Search {
    if !preserves(root, b) || b.is_over() {
        return Search::No;
    }
    if b.0[..8].iter().filter(|&&e| e == 0).count() >= 2
        && children(b)
            .iter()
            .any(|s| preserves(root, s.after) && !s.after.is_over())
    {
        return Search::Found(Vec::new());
    }
    if depth == 0 {
        return Search::No;
    }
    if memo.get(&(b, depth)) == Some(&false) {
        return Search::No;
    }
    if *budget == 0 {
        return Search::Unknown;
    }
    *budget -= 1;
    let mut unknown = false;
    let mut steps = children(b);
    steps.sort_by_key(|s| {
        (
            std::cmp::Reverse(s.after.0[..8].iter().filter(|&&e| e == 0).count()),
            s.choice.exponent,
            s.after.0,
        )
    });
    for step in steps {
        match search(root, step.after, depth - 1, budget, memo) {
            Search::Found(mut tail) => {
                tail.insert(0, step);
                return Search::Found(tail);
            }
            Search::Unknown => unknown = true,
            Search::No => {}
        }
    }
    if unknown {
        Search::Unknown
    } else {
        memo.insert((b, depth), false);
        Search::No
    }
}
fn run(b: Board, after: Board, depth: u8) -> (Search, usize) {
    let mut budget = 2_000_000;
    let r = search(b, after, depth, &mut budget, &mut HashMap::new());
    (r, 2_000_000 - budget)
}
fn shortest(root: Board, b: Board, depth: u8) -> Option<Vec<Step>> {
    for horizon in 0..=depth {
        if let (Search::Found(path), _) = run(root, b, horizon) {
            return Some(path);
        }
    }
    None
}
fn survival(
    root: Board,
    b: Board,
    budget: &mut usize,
    memo: &mut HashMap<Board, usize>,
) -> Option<usize> {
    if let Some(&n) = memo.get(&b) {
        return Some(n);
    }
    if *budget == 0 {
        return None;
    }
    *budget -= 1;
    let mut longest = 0;
    for step in children(b) {
        if preserves(root, step.after) && !step.after.is_over() {
            longest = longest.max(1 + survival(root, step.after, budget, memo)?);
        }
    }
    memo.insert(b, longest);
    Some(longest)
}
fn checkpoint(seed: u64, turns: &[CompletedTurn], count: usize) -> Game {
    let mut game = Game::new(seed);
    for t in turns.iter().take(count) {
        assert_eq!(game.board, t.before);
        for retry in 0..=t.rerolls {
            let direction = t
                .retry_prefix
                .filter(|p| retry < p.count)
                .map_or(t.choice.direction, |p| p.direction);
            assert!(game.play(direction));
            if retry < t.rerolls {
                assert!(game.undo());
            }
        }
        assert_eq!(game.board, t.after);
    }
    game
}
fn perform(game: &mut Game, action: Action, events: &mut Vec<serde_json::Value>) {
    let before = game.board;
    let label = match action {
        Action::Move(d) => {
            assert!(game.play(d));
            d.name()
        }
        Action::Undo => {
            assert!(game.undo());
            "UNDO"
        }
        Action::Stop => panic!("cannot execute stop"),
    };
    events.push(serde_json::json!({"action":label,"before":before,"after":game.board,"score":game.score,"moves":game.moves,"undos":game.undos}));
}
fn rollout(mut game: Game, path: &[Step], limit: usize) -> serde_json::Value {
    let origin = game.clone();
    let mut events = Vec::new();
    let mut bottom_growth_after = None;
    for (i, step) in path.iter().enumerate() {
        assert_eq!(game.board, step.before);
        let mut matched = false;
        for _ in 0..4096 {
            perform(&mut game, Action::Move(step.choice.direction), &mut events);
            if game.board == step.after {
                matched = true;
                break;
            }
            perform(&mut game, Action::Undo, &mut events);
        }
        assert!(matched, "witness spawn retry limit");
        if bottom_growth_after.is_none()
            && game.board.0[12..14] == origin.board.0[12..14]
            && game.board.0[14] > origin.board.0[14]
        {
            bottom_growth_after = Some(i + 1);
        }
    }
    let recovered = game.board;
    let mut bot = snake2048_core::apex::Controller::until_game_over();
    let mut accepted = path.len();
    let mut status = "PhysicalLimit".to_string();
    let mut first_corner_loss = None;
    for _ in 0..200_000 {
        let action = bot.decide(game.board, game.can_undo(), true);
        if let Some(turn) = bot.completed {
            accepted += 1;
            if bottom_growth_after.is_none()
                && turn.after.0[12..14] == origin.board.0[12..14]
                && turn.after.0[14] > origin.board.0[14]
            {
                bottom_growth_after = Some(accepted);
            }
            if turn.after.0[12] < origin.board.0[12] && first_corner_loss.is_none() {
                first_corner_loss = Some(accepted);
            }
        }
        if accepted >= limit {
            status = "AcceptedMoveLimit".into();
            break;
        }
        if action == Action::Stop {
            status = format!("{:?}", bot.status);
            break;
        }
        perform(&mut game, action, &mut events);
    }
    serde_json::json!({"initial":origin,"events":events,"forcedSteps":path.len(),"recoveredBoard":recovered,"acceptedAdditionalMoves":accepted,"additionalScore":game.score-origin.score,"additionalUndos":game.undos-origin.undos,"max":game.board.max_tile(),"firstCornerLossAfter":first_corner_loss,"bottomGrowthAfter":bottom_growth_after,"status":status,"final":game.board,"score":game.score,"moves":game.moves,"undos":game.undos})
}
fn load_turns(prefix: &str, seed: u64) -> Vec<CompletedTurn> {
    fs::read_to_string(format!("{prefix}/seed{seed}.jsonl"))
        .unwrap()
        .lines()
        .filter_map(|line| {
            let r: serde_json::Value = serde_json::from_str(line).unwrap();
            (r["type"] == "turn").then(|| serde_json::from_value(r["turn"].clone()).unwrap())
        })
        .collect()
}
fn replay_experiments(path: &str) {
    let cases: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    for case in cases.as_array().unwrap() {
        for key in ["resetBaseline", "forcedRecovery"] {
            let data = &case[key];
            let mut game: Game = serde_json::from_value(data["initial"].clone()).unwrap();
            assert!(game.validate());
            for event in data["events"].as_array().unwrap() {
                assert_eq!(serde_json::to_value(game.board).unwrap(), event["before"]);
                match event["action"].as_str().unwrap() {
                    "DOWN" => assert!(game.play(Direction::Down)),
                    "LEFT" => assert!(game.play(Direction::Left)),
                    "RIGHT" => assert!(game.play(Direction::Right)),
                    "UP" => assert!(game.play(Direction::Up)),
                    "UNDO" => assert!(game.undo()),
                    other => panic!("invalid event {other}"),
                }
                assert_eq!(serde_json::to_value(game.board).unwrap(), event["after"]);
                assert_eq!(serde_json::to_value(game.score).unwrap(), event["score"]);
                assert_eq!(serde_json::to_value(game.moves).unwrap(), event["moves"]);
                assert_eq!(serde_json::to_value(game.undos).unwrap(), event["undos"]);
            }
            assert_eq!(serde_json::to_value(game.board).unwrap(), data["final"]);
            println!(
                "REPLAY PASS seed={} {key}: every physical move, spawn and single Undo",
                case["seed"]
            );
        }
    }
}
fn delivery_proof(root: Board, width: usize, max_steps: usize) -> serde_json::Value {
    #[derive(Clone)]
    struct Node {
        board: Board,
        parent: Option<usize>,
        choice: Option<Choice>,
        rank: i64,
    }
    let valid = |b: Board| {
        b.0[12..14] == root.0[12..14]
            && b.0[15] == root.0[15]
            && !b.is_over()
            && b.0[..12].iter().all(|&e| e <= root.0[14])
            && b.0[14] <= root.0[14] + 1
    };
    let rank = |b: Board| {
        let path = [11, 10, 9, 8, 4, 5, 6, 7, 3, 2, 1, 0];
        let mut need = root.0[14];
        let mut score = 0i64;
        for i in path {
            let e = b.0[i];
            if e == 0 || e >= need {
                break;
            }
            score += (1i64 << e) * 100;
            need = e;
        }
        score += b.0[..12]
            .iter()
            .filter(|&&e| e > 0)
            .map(|&e| (1i64 << e) * 10)
            .sum::<i64>();
        score += b.0[..12].iter().filter(|&&e| e == 0).count() as i64 * 250;
        score
    };
    let mut arena = vec![Node {
        board: root,
        parent: None,
        choice: None,
        rank: rank(root),
    }];
    let mut layer = vec![0];
    let mut seen = std::collections::HashSet::from([root]);
    let mut expanded = 0;
    for depth in 0..max_steps {
        let mut next = HashMap::new();
        for index in layer {
            let b = arena[index].board;
            for direction in [Direction::Down, Direction::Left, Direction::Right] {
                let Some((slid, _)) = b.slide(direction) else {
                    continue;
                };
                if !valid(slid) {
                    continue;
                }
                for cell in 0..12 {
                    if slid.0[cell] == 0 {
                        for exponent in [1, 2] {
                            let mut after = slid;
                            after.0[cell] = exponent;
                            expanded += 1;
                            if !valid(after) || seen.contains(&after) {
                                continue;
                            }
                            let choice = Choice {
                                direction,
                                cell,
                                exponent,
                            };
                            if after.0[14] > root.0[14]
                                && after.0[..8].iter().filter(|&&e| e == 0).count() >= 2
                            {
                                let mut steps = vec![Step {
                                    before: b,
                                    choice,
                                    after,
                                }];
                                let mut cursor = index;
                                while let Some(parent) = arena[cursor].parent {
                                    steps.push(Step {
                                        before: arena[parent].board,
                                        choice: arena[cursor].choice.unwrap(),
                                        after: arena[cursor].board,
                                    });
                                    cursor = parent;
                                }
                                steps.reverse();
                                return serde_json::json!({"status":"Found","initial":root,"expanded":expanded,"depth":depth+1,"steps":steps});
                            }
                            next.entry(after).or_insert(Node {
                                board: after,
                                parent: Some(index),
                                choice: Some(choice),
                                rank: rank(after),
                            });
                        }
                    }
                }
            }
        }
        let mut next: Vec<_> = next.into_values().collect();
        next.sort_by(|a, b| b.rank.cmp(&a.rank).then_with(|| a.board.0.cmp(&b.board.0)));
        // Preserve different locations of the largest working tile.
        let mut counts = [0usize; 12];
        let mut chosen = Vec::new();
        let mut rest = Vec::new();
        for n in next {
            let pos = n.board.0[..12]
                .iter()
                .position(|&e| e == *n.board.0[..12].iter().max().unwrap())
                .unwrap();
            if counts[pos] < width / 12 + 1 {
                counts[pos] += 1;
                chosen.push(n);
            } else {
                rest.push(n);
            }
        }
        chosen.extend(rest);
        chosen.truncate(width);
        layer = Vec::new();
        for n in chosen {
            seen.insert(n.board);
            layer.push(arena.len());
            arena.push(n);
        }
        if layer.is_empty() {
            break;
        }
    }
    serde_json::json!({"status":"BoundedUnknown","initial":root,"expanded":expanded,"width":width,"maxSteps":max_steps})
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let prefix = args
        .get(1)
        .map(String::as_str)
        .unwrap_or(".tools/blocker-final");
    let window: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(50);
    let depth: u8 = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(12);
    if args.iter().any(|s| s == "--verify-delivery") {
        let scan: serde_json::Value = serde_json::from_str(
            &fs::read_to_string("docs/large-pair-delivery-scan-100-2048.json").unwrap(),
        )
        .unwrap();
        let record = scan
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["move"] == 33406)
            .unwrap();
        let path: Vec<Step> = serde_json::from_value(record["proof"]["steps"].clone()).unwrap();
        let turns = load_turns(prefix, 2);
        let game = checkpoint(2, &turns, 33405);
        let baseline = rollout(game.clone(), &[], 1024);
        let delivery = rollout(game, &path, path.len() + 128);
        assert_eq!(delivery["recoveredBoard"][14], 13);
        println!(
            "DELIVERY steps={} actualGrowth={} additionalMoves={} score={} undos={}",
            path.len(),
            delivery["bottomGrowthAfter"],
            delivery["acceptedAdditionalMoves"],
            delivery["additionalScore"],
            delivery["additionalUndos"]
        );
        let cases = serde_json::json!([{"seed":2,"move":33406,"resetBaseline":baseline,"forcedRecovery":delivery}]);
        fs::write(
            "docs/large-pair-delivery-execution.json",
            serde_json::to_string_pretty(&cases).unwrap(),
        )
        .unwrap();
        return;
    }
    if args.iter().any(|s| s == "--pair-scan") {
        let width = args
            .iter()
            .find_map(|s| s.strip_prefix("--width="))
            .map(|s| s.parse::<usize>().unwrap())
            .unwrap_or(256)
            .clamp(1, 4096);
        let turns = load_turns(prefix, 2);
        let end = turns.len();
        let start = end.saturating_sub(window + 1);
        let mut out = Vec::new();
        for i in [start, start + window / 2, end - 4] {
            let proof = delivery_proof(turns[i].before, width, 1024);
            println!(
                "PAIR move={} {} expanded={}",
                i + 1,
                proof["status"],
                proof["expanded"]
            );
            out.push(serde_json::json!({"move":i+1,"proof":proof}));
        }
        let path = format!("docs/large-pair-delivery-scan-{window}-{width}.json");
        fs::write(path, serde_json::to_string_pretty(&out).unwrap()).unwrap();
        return;
    }
    if let Some(path) = args
        .iter()
        .find_map(|s| s.strip_prefix("--replay-experiments="))
    {
        replay_experiments(path);
        return;
    }
    if args.iter().any(|s| s == "--verify") {
        let limit = args
            .iter()
            .find_map(|s| s.strip_prefix("--limit="))
            .map(|s| s.parse::<usize>().unwrap())
            .unwrap_or(512);
        let findings: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(format!("docs/loss-audit-{window}-{depth}.json")).unwrap(),
        )
        .unwrap();
        let mut results = Vec::new();
        for case in findings.as_array().unwrap() {
            let seed = case["seed"].as_u64().unwrap();
            let f = &case["finding"];
            let turns = load_turns(prefix, seed);
            let game = checkpoint(seed, &turns, f["move"].as_u64().unwrap() as usize - 1);
            assert_eq!(serde_json::to_value(game.board).unwrap(), f["before"]);
            let steps: Vec<Step> = serde_json::from_value(f["witness"].clone()).unwrap();
            let baseline = rollout(game.clone(), &[], limit);
            let detour = rollout(game, &steps, limit);
            println!(
                "VERIFIED seed={seed} original move={} baseline {}moves/{}score {} recovery {}moves/{}score {}",
                f["move"],
                baseline["acceptedAdditionalMoves"],
                baseline["additionalScore"],
                baseline["status"],
                detour["acceptedAdditionalMoves"],
                detour["additionalScore"],
                detour["status"]
            );
            results.push(serde_json::json!({"seed":seed,"move":f["move"],"resetBaseline":baseline,"forcedRecovery":detour}));
        }
        let output = args
            .iter()
            .find_map(|s| s.strip_prefix("--output="))
            .unwrap_or("docs/loss-counterfactuals.json");
        fs::write(output, serde_json::to_string_pretty(&results).unwrap()).unwrap();
        return;
    }
    let mut output = Vec::new();
    for seed in [1, 2, 3] {
        let records: Vec<serde_json::Value> =
            fs::read_to_string(format!("{prefix}/seed{seed}.jsonl"))
                .unwrap()
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect();
        let turns: Vec<CompletedTurn> = records
            .iter()
            .filter(|r| r["type"] == "turn")
            .map(|r| serde_json::from_value(r["turn"].clone()).unwrap())
            .collect();
        let event = turns
            .iter()
            .position(|t| {
                t.before.0[12] >= 11
                    && t.before.0[12] == *t.before.0.iter().max().unwrap()
                    && t.after.0[12] < t.before.0[12]
            })
            .unwrap_or(turns.len() - 1);
        let start = event.saturating_sub(window);
        let mut counts = [0usize; 3];
        let mut found = None;
        for (i, &t) in turns.iter().enumerate().take(event + 1).skip(start) {
            if !preserves(t.before, t.after) {
                continue;
            }
            let (actual, nodes) = run(t.before, t.after, depth);
            match actual {
                Search::Found(_) => {
                    counts[0] += 1;
                    continue;
                }
                Search::Unknown => {
                    counts[1] += 1;
                    continue;
                }
                Search::No => counts[2] += 1,
            }
            let mut alternatives = Vec::new();
            for alt in children(t.before) {
                if alt.after == t.after {
                    continue;
                }
                if let Some(mut tail) = shortest(t.before, alt.after, depth) {
                    tail.insert(0, alt.clone());
                    alternatives.push((alt.choice, tail));
                }
            }
            alternatives.sort_by_key(|(choice, steps)| (steps.len(), choice.exponent, choice.cell));
            if let Some((alternative, witness)) = alternatives.first() {
                let mut budget = 2_000_000;
                let longest = survival(t.before, t.after, &mut budget, &mut HashMap::new());
                let mut reset = snake2048_core::apex::Controller::until_game_over();
                let action = reset.decide(t.before, true, true);
                let wanted = reset.wanted();
                fs::write(
                    format!("docs/large-pair-controller-seed{seed}.txt"),
                    format!("{reset:#?}"),
                )
                .unwrap();
                let observed = reset.decide(t.after, true, true);
                let observed_accepted = reset.completed.is_some_and(|turn| turn.after == t.after);
                found = Some(
                    serde_json::json!({"move":i+1,"before":t.before,"chosen":t,"chosenNoRecoveryWithin":depth,"chosenExhaustive":true,"chosenExpanded":nodes,"chosenMaximumCornerSafeMoves":longest,"survivalGraphComplete":longest.is_some(),"survivalGraphExpanded":2_000_000-budget,"resetAction":format!("{action:?}"),"resetWanted":wanted,"resetObservedAction":format!("{observed:?}"),"resetObservedAccepted":observed_accepted,"alternative":alternative,"alternatives":alternatives.iter().map(|(c,s)|serde_json::json!({"choice":c,"steps":s.len()})).collect::<Vec<_>>(),"witness":witness}),
                );
            }
            if found.is_some() {
                break;
            }
        }
        let entry = serde_json::json!({"seed":seed,"eventMove":event+1,"windowStart":start+1,"window":window,"horizon":depth,"chosenRecoverable":counts[0],"chosenBudgetUnknown":counts[1],"chosenNoRecovery":counts[2],"finding":found});
        println!("{}", serde_json::to_string(&entry).unwrap());
        output.push(entry);
    }
    let target = format!("docs/loss-audit-{window}-{depth}.json");
    fs::write(target, serde_json::to_string_pretty(&output).unwrap()).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixtures() -> [(Board, Choice, Choice, usize); 3] {
        [
            (
                Board::from_values([
                    0, 2, 8, 4, 2, 16, 8, 4, 4, 64, 4, 64, 16384, 4096, 2048, 256,
                ])
                .unwrap(),
                Choice {
                    direction: Direction::Left,
                    cell: 3,
                    exponent: 1,
                },
                Choice {
                    direction: Direction::Down,
                    cell: 0,
                    exponent: 1,
                },
                6,
            ),
            (
                Board::from_values([
                    2, 8, 4, 4, 64, 128, 64, 4, 128, 256, 512, 128, 16384, 1024, 128, 2,
                ])
                .unwrap(),
                Choice {
                    direction: Direction::Right,
                    cell: 0,
                    exponent: 1,
                },
                Choice {
                    direction: Direction::Down,
                    cell: 3,
                    exponent: 2,
                },
                19,
            ),
            (
                Board::from_values([
                    16, 4, 4, 2, 2, 32, 4, 2, 16, 2, 32, 64, 16384, 8192, 1024, 128,
                ])
                .unwrap(),
                Choice {
                    direction: Direction::Down,
                    cell: 2,
                    exponent: 1,
                },
                Choice {
                    direction: Direction::Down,
                    cell: 3,
                    exponent: 2,
                },
                2,
            ),
        ]
    }
    fn apply(b: Board, c: Choice) -> Board {
        let mut after = b.slide(c.direction).unwrap().0;
        assert_eq!(after.0[c.cell], 0);
        after.0[c.cell] = c.exponent;
        after
    }
    #[test]
    fn three_recorded_decisions_exhaust_the_corner_safe_graph_but_have_recovery_alternatives() {
        for (before, bad, good, expected) in fixtures() {
            let bad_board = apply(before, bad);
            assert!(matches!(run(before, bad_board, 64).0, Search::No));
            let mut budget = 2_000_000;
            assert_eq!(
                survival(before, bad_board, &mut budget, &mut HashMap::new()),
                Some(expected)
            );
            let mut board = apply(before, good);
            let path = shortest(before, board, 64).expect("recorded alternative must recover");
            for step in path {
                assert_eq!(step.before, board);
                assert_ne!(step.choice.direction, Direction::Up);
                board = apply(board, step.choice);
                assert_eq!(board, step.after);
                assert!(preserves(before, board));
            }
            assert!(board.0[..8].iter().filter(|&&e| e == 0).count() >= 2);
        }
    }
    #[test]
    fn a_useful_two_at_a_different_cell_does_not_need_to_be_rerolled_into_four() {
        let (before, bad, _, _) = fixtures()[2];
        assert!(matches!(run(before, apply(before, bad), 64).0, Search::No));
        let good_two = Choice {
            direction: Direction::Down,
            cell: 3,
            exponent: 1,
        };
        assert!(shortest(before, apply(before, good_two), 64).is_some());
    }
    #[test]
    fn exhausting_a_search_budget_is_not_an_impossibility_result() {
        let (before, bad, _, _) = fixtures()[0];
        assert!(matches!(
            search(before, apply(before, bad), 64, &mut 0, &mut HashMap::new()),
            Search::Unknown
        ));
    }
    #[test]
    fn a_terminal_random_spawn_does_not_invalidate_the_original_direction() {
        let (before, _, good, _) = fixtures()[1];
        let terminal = Choice {
            exponent: 1,
            ..good
        };
        assert!(apply(before, terminal).is_over());
        assert!(shortest(before, apply(before, good), 64).is_some());
        let (before, _, _, _) = fixtures()[2];
        let planned = Choice {
            direction: Direction::Left,
            cell: 3,
            exponent: 1,
        };
        assert!(shortest(before, apply(before, planned), 64).is_some());
        assert!(
            apply(
                before,
                Choice {
                    exponent: 2,
                    ..planned
                }
            )
            .is_over()
        );
    }
    #[test]
    fn the_65536_game_needs_the_two_and_not_the_four_at_the_recorded_cell() {
        let before = Board::from_values([
            2, 4, 8, 0, 256, 128, 32, 8, 32, 512, 1024, 256, 65536, 8192, 4096, 512,
        ])
        .unwrap();
        let bad = Choice {
            direction: Direction::Right,
            cell: 0,
            exponent: 2,
        };
        let good = Choice { exponent: 1, ..bad };
        assert!(matches!(run(before, apply(before, bad), 64).0, Search::No));
        let mut budget = 2_000_000;
        assert_eq!(
            survival(before, apply(before, bad), &mut budget, &mut HashMap::new()),
            Some(2)
        );
        let path = shortest(before, apply(before, good), 64).unwrap();
        assert_eq!(path.len(), 6);
        let mut b = apply(before, good);
        for step in path {
            assert_eq!(b, step.before);
            b = apply(b, step.choice);
            assert_eq!(b, step.after);
            assert_eq!(b.0[12..], before.0[12..]);
        }
        assert!(b.0[..8].iter().filter(|&&e| e == 0).count() >= 2);
    }
    #[test]
    fn the_other_two_recent_losses_have_distinct_spawn_sensitive_recovery_routes() {
        for (values, bad, good, longest) in [
            (
                [
                    4, 16, 4, 4, 4, 64, 128, 4, 32, 128, 1024, 128, 8192, 4096, 2048, 1024,
                ],
                Choice {
                    direction: Direction::Down,
                    cell: 3,
                    exponent: 1,
                },
                Choice {
                    direction: Direction::Down,
                    cell: 3,
                    exponent: 2,
                },
                29,
            ),
            (
                [
                    2, 0, 16, 8, 256, 128, 64, 8, 128, 512, 1024, 512, 16384, 4096, 64, 16,
                ],
                Choice {
                    direction: Direction::Down,
                    cell: 3,
                    exponent: 1,
                },
                Choice {
                    direction: Direction::Down,
                    cell: 1,
                    exponent: 1,
                },
                4,
            ),
        ] {
            let before = Board::from_values(values).unwrap();
            let mut budget = 2_000_000;
            assert_eq!(
                survival(before, apply(before, bad), &mut budget, &mut HashMap::new()),
                Some(longest)
            );
            assert!(matches!(run(before, apply(before, bad), 64).0, Search::No));
            assert!(shortest(before, apply(before, good), 64).is_some());
        }
    }
    #[test]
    fn a_delivery_witness_includes_the_real_bottom_merge() {
        let b = Board::from_values([
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4096, 2, 65536, 8192, 4096, 512,
        ])
        .unwrap();
        let p = delivery_proof(b, 32, 4);
        assert_eq!(p["status"], "Found");
        let steps: Vec<Step> = serde_json::from_value(p["steps"].clone()).unwrap();
        let mut current = b;
        for step in steps {
            assert_eq!(step.before, current);
            current = apply(current, step.choice);
            assert_eq!(current, step.after);
            assert_eq!(current.0[12..14], b.0[12..14]);
        }
        assert_eq!(current.values()[14], 8192);
        assert!(current.0[..8].iter().filter(|&&e| e == 0).count() >= 2);
    }
    #[test]
    fn recorded_726_move_delivery_really_makes_the_missing_4096_pair() {
        let proof: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/large-pair-65536.json"))
                .unwrap();
        let initial: Board = serde_json::from_value(proof["initial"].clone()).unwrap();
        let steps: Vec<Step> = serde_json::from_value(proof["steps"].clone()).unwrap();
        assert_eq!(steps.len(), 726);
        assert_eq!(steps[0].choice.direction, Direction::Right);
        assert_eq!(steps[0].choice.exponent, 1);
        let mut b = initial;
        for step in steps {
            assert_ne!(step.choice.direction, Direction::Up);
            assert_eq!(b, step.before);
            b = apply(b, step.choice);
            assert_eq!(b, step.after);
            assert_eq!(b.0[12..14], initial.0[12..14]);
            assert_eq!(b.0[15], initial.0[15]);
            assert!(!b.is_over());
        }
        assert_eq!(b.values()[12..], [65536, 8192, 8192, 512]);
        assert!(b.0[..8].iter().filter(|&&e| e == 0).count() >= 2);
    }
}
