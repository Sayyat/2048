//! All strategy labels and highlights use the same snapshot as the board.
use super::*;
use apex::{StrategyActivity, StrategyInfo};

#[derive(Component)]
pub(super) struct TargetCell(pub(super) usize);
#[derive(Component)]
pub(super) struct GoalLabel;
#[derive(Component)]
pub(super) struct ActivityLabel;

pub(super) fn setup(parent: &mut ChildSpawnerCommands, regular: &Handle<Font>) {
    parent
        .spawn(Node {
            width: percent(100),
            height: px(48),
            row_gap: px(4),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_children(|info| {
            info.spawn((
                Text::new(""),
                TextFont {
                    font: regular.clone().into(),
                    ..font(18.0)
                },
                TextColor(INK),
                GoalLabel,
            ));
            info.spawn((
                Text::new("Planning"),
                font(14.0),
                TextColor(MUTED),
                ActivityLabel,
            ));
        });
}

fn goal_text(info: StrategyInfo, board: snake2048_core::Board) -> String {
    if matches!(
        info.activity,
        StrategyActivity::FinishingTail | StrategyActivity::Complete
    ) {
        return "Ideal snake".into();
    }
    let Some(result) = info.result else {
        return String::new();
    };
    let current = info
        .target
        .and_then(|cell| board.0.get(cell))
        .copied()
        .filter(|&e| e > 0)
        .map(|e| 1u64 << e);
    match current {
        Some(value) if value * 2 == u64::from(result) => format!("{value} + {value} → {result}"),
        Some(value) => format!("{value} → {result}"),
        None => format!("→ {result}"),
    }
}

fn activity_text(activity: StrategyActivity) -> &'static str {
    match activity {
        StrategyActivity::Planning => "Planning",
        StrategyActivity::BuildingPair => "Building pair",
        StrategyActivity::DeliveringPair => "Delivering pair",
        StrategyActivity::RepairingSnake => "Repairing snake",
        StrategyActivity::RestoringMove => "Restoring move",
        StrategyActivity::FinishingTail => "Finishing tail",
        StrategyActivity::KeepingSpace => "Keeping space",
        StrategyActivity::Complete => "Complete",
        StrategyActivity::Stopped => "Stopped",
    }
}

type GoalOnly = (With<GoalLabel>, Without<ActivityLabel>);

pub(super) fn refresh(
    session: Res<Session>,
    mut targets: Query<(&TargetCell, &mut Outline)>,
    mut goals: Query<(&mut Text, &mut TextFont), GoalOnly>,
    mut activities: Query<&mut Text, (With<ActivityLabel>, Without<GoalLabel>)>,
) {
    if !session.is_changed() {
        return;
    }
    let (board, info) = session.presentation.shown.map_or_else(
        || {
            (
                session.game.board,
                session.apex.strategy_info(session.game.board),
            )
        },
        |frame| (frame.board, frame.strategy),
    );
    for (cell, mut outline) in &mut targets {
        outline.color = if info.target == Some(cell.0) {
            ACCENT
        } else {
            Color::NONE
        };
    }
    let goal = goal_text(info, board);
    for (mut text, mut font) in &mut goals {
        if text.as_str() != goal {
            **text = goal.clone();
        }
        font.font_size = FontSize::Px(if goal.chars().count() > 28 {
            13.0
        } else {
            18.0
        });
    }
    for mut text in &mut activities {
        let activity = activity_text(info.activity);
        if text.as_str() != activity {
            **text = activity.into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pair_and_multistage_goals_are_not_confused() {
        let mut board = snake2048_core::Board::default();
        board.0[9] = 5;
        let mut info = StrategyInfo {
            target: Some(9),
            result: Some(64),
            activity: StrategyActivity::BuildingPair,
        };
        assert_eq!(goal_text(info, board), "32 + 32 → 64");
        info.result = Some(128);
        assert_eq!(goal_text(info, board), "32 → 128");
        info.target = None;
        assert_eq!(goal_text(info, board), "→ 128");
        info.activity = StrategyActivity::FinishingTail;
        assert_eq!(goal_text(info, board), "Ideal snake");
    }
}
