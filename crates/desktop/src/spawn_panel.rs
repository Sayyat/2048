//! The same row-major accepted-spawn table used by the phone overlay.
use super::*;

#[derive(Component)]
pub(super) struct Cell(usize);
#[derive(Component)]
pub(super) struct Value(usize);
#[derive(Component)]
pub(super) struct Summary;

const LABELS: [&str; 4] = ["", "2", "4", "2/4"];
const FILLS: [Color; 4] = [
    Color::srgb_u8(226, 232, 240),
    Color::srgb_u8(219, 234, 254),
    Color::srgb_u8(254, 243, 199),
    Color::srgb_u8(237, 233, 254),
];
const INKS: [Color; 4] = [
    Color::srgb_u8(100, 116, 139),
    Color::srgb_u8(30, 64, 175),
    Color::srgb_u8(146, 64, 14),
    Color::srgb_u8(109, 40, 217),
];

fn masks(plans: &[apex::PlanOption]) -> [u8; 16] {
    let mut result = [0; 16];
    for plan in plans {
        if let Some(mask) = result.get_mut(plan.cell) {
            *mask |= match plan.tile {
                2 => 1,
                4 => 2,
                _ => 0,
            };
        }
    }
    result
}

pub(super) fn setup(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            width: px(layout::SIDE_WIDTH),
            height: px(layout::SIDE_WIDTH),
            row_gap: px(8),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|grid| {
            for row in 0..4 {
                grid.spawn(Node {
                    column_gap: px(8),
                    ..default()
                })
                .with_children(|line| {
                    for col in 0..4 {
                        let index = row * 4 + col;
                        line.spawn((
                            Node {
                                width: px((layout::SIDE_WIDTH - 24.0) / 4.0),
                                height: px((layout::SIDE_WIDTH - 24.0) / 4.0),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                border_radius: BorderRadius::all(px(12)),
                                ..default()
                            },
                            BackgroundColor(FILLS[0]),
                            Cell(index),
                            strategy_panel::TargetCell(index),
                            Outline::new(px(3), px(0), Color::NONE),
                        ))
                        .with_children(|cell| {
                            cell.spawn((
                                Text::new(""),
                                font(20.0),
                                TextColor(INKS[0]),
                                Value(index),
                            ));
                        });
                    }
                });
            }
        });
}

pub(super) fn refresh(
    session: Res<Session>,
    mut cells: Query<(&Cell, &mut BackgroundColor)>,
    mut values: Query<(&Value, &mut Text, &mut TextColor), Without<Summary>>,
    mut summary: Query<&mut Text, (With<Summary>, Without<Value>)>,
) {
    if !session.is_changed() {
        return;
    }
    let plans = session.apex.plans();
    let masks = session
        .presentation
        .shown
        .map_or_else(|| masks(&plans), |f| f.masks);
    for (cell, mut fill) in &mut cells {
        *fill = BackgroundColor(FILLS[masks[cell.0] as usize]);
    }
    for (value, mut label, mut ink) in &mut values {
        let mask = masks[value.0] as usize;
        **label = LABELS[mask].into();
        *ink = TextColor(INKS[mask]);
    }
    for mut label in &mut summary {
        let direction = session.presentation.shown.map_or_else(
            || session.apex.wanted().map(|c| c.direction),
            |f| f.direction,
        );
        **label = direction
            .map_or("", |direction| match direction {
                Direction::Up => "↑",
                Direction::Down => "↓",
                Direction::Left => "←",
                Direction::Right => "→",
            })
            .into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn table_preserves_board_positions_and_both_accepted_values() {
        let plans = [
            (0, 2),
            (3, 4),
            (6, 2),
            (6, 4),
            (6, 2),
            (15, 4),
            (16, 2),
            (5, 8),
        ]
        .map(|(cell, tile)| apex::PlanOption {
            cell,
            tile,
            next_action: Direction::Down,
            merge_target: None,
        });
        let result = masks(&plans);
        assert_eq!(result, [1, 0, 0, 2, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 2]);
        assert_eq!(LABELS[result[6] as usize], "2/4");
        assert_eq!(masks(&[]), [0; 16]);
    }
}
