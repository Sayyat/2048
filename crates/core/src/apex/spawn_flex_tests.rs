//! Host cases based on the paused phone board. Its original goal/cache was
//! not logged: this explicitly owns a reconstructed blocker certificate.
use super::*;

fn phone_boards() -> (Board, Board) {
    (
        Board::from_values([0, 0, 0, 0, 4, 32, 0, 2, 8, 64, 2, 0, 2048, 256, 128, 64]).unwrap(),
        Board::from_values([0, 0, 0, 2, 4, 32, 0, 0, 8, 64, 2, 2, 2048, 256, 128, 64]).unwrap(),
    )
}

#[test]
fn owned_blocker_accepts_alternative_spawns_with_complete_delivery_witnesses() {
    let (origin, before) = phone_boards();
    let (goal, _) = two_row::Goal::choose(origin).unwrap();
    let slid = before.slide(Direction::Down).unwrap().0;
    let mut wanted = slid;
    wanted.0[0] = 2;
    let pending = Pending {
        before,
        slid,
        wanted,
        choice: Choice {
            direction: Direction::Down,
            cell: 0,
            exponent: 2,
        },
        peak_origin: None,
        window_goal: Some(goal),
        row_goal: None,
        rerolls: 0,
        restoring: false,
        continuation: None,
        repair: None,
        rescue: false,
        retry_prefix: None,
    };
    let mut outcomes = vec![(0, 2)];
    outcomes.extend(
        (0..16)
            .filter(|&i| slid.0[i] == 0)
            .flat_map(|i| [1, 2].map(move |e| (i, e)))
            .filter(|&x| x != (0, 2)),
    );
    let mut accepted = Vec::new();
    for (cell, exponent) in outcomes {
        let mut observed = slid;
        observed.0[cell] = exponent;
        if goal.policy(observed, true).is_none() {
            continue;
        }
        // Replay the entire owned proof, not merely its first small merge.
        let mut board = observed;
        for step in 0..256 {
            if goal.completed(board) {
                break;
            }
            assert!(step < 255, "certificate failed to finish");
            let choice = goal.policy(board, false).expect("cached suffix").choice;
            assert_ne!(choice.direction, Direction::Up);
            let mut next = board.slide(choice.direction).expect("legal swipe").0;
            assert_eq!(next.0[choice.cell], 0);
            next.0[choice.cell] = choice.exponent;
            assert!(next.is_spawn_of(board.slide(choice.direction).unwrap().0));
            assert_eq!(next.0[12..14], before.0[12..14]);
            board = next;
        }
        assert!(goal.completed(board));
        assert!(board.values()[14] > before.values()[14]);
        let mut controller = Controller::until_game_over();
        controller.depth = 6;
        controller.window_goal = Some(goal);
        controller.pending = Some(pending);
        assert!(matches!(
            controller.decide(observed, true, true),
            Action::Move(_)
        ));
        let turn = controller.completed.expect("accepted without Undo");
        assert_eq!(turn.after, observed);
        assert_eq!(
            (turn.choice.cell, turn.choice.exponent, turn.rerolls),
            (cell, exponent, 0)
        );
        accepted.push((cell, 1u32 << exponent));
    }
    eprintln!("OWNED_BLOCKER_ALTERNATIVES {accepted:?}");
    assert_eq!(
        accepted.len(),
        12,
        "lost certified alternatives: {accepted:?}"
    );
    for cell in [1, 2, 3, 6, 7] {
        assert!(accepted.contains(&(cell, 2)));
        assert!(accepted.contains(&(cell, 4)));
    }
}

#[test]
fn owned_goal_rejects_space_at_the_cost_of_the_protected_bottom() {
    let (origin, before) = phone_boards();
    let (goal, _) = two_row::Goal::choose(origin).unwrap();
    let mut bad = before;
    bad.0[12] = 0;
    bad.0[0] = before.0[12];
    assert!(bad.empty_count() >= 3);
    assert!(goal.policy(bad, true).is_none());
}
