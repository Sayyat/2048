//! First visible arrival times, measured by the active game clock.
use super::*;

#[derive(Component)]
pub(super) struct Column(bool);

pub(super) fn setup(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn((
            layout::Slot::MilestonesPanel,
            Node {
                width: px(296),
                height: px(576),
                padding: UiRect::all(px(20)),
                flex_direction: FlexDirection::Column,
                row_gap: px(24),
                border_radius: BorderRadius::all(px(18)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(PANEL),
        ))
        .with_children(|panel| {
            panel.spawn((
                layout::Slot::MilestonesTitle,
                Text::new("Milestones"),
                font(22.0),
                TextColor(INK),
            ));
            panel
                .spawn(Node {
                    width: percent(100),
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: px(24),
                    ..default()
                })
                .with_children(|row| {
                    for is_time in [false, true] {
                        row.spawn((
                            Node {
                                flex_shrink: 0.0,
                                ..default()
                            },
                            Text::new(""),
                            font(18.0),
                            TextColor(if is_time { MUTED } else { INK }),
                            Column(is_time),
                        ));
                    }
                });
        });
}

pub(super) fn refresh(session: Res<Session>, mut labels: Query<(&Column, &mut Text)>) {
    if !session.is_changed() {
        return;
    }
    let (tiles, times) = session.clock.milestone_text();
    for (column, mut text) in &mut labels {
        let value = if column.0 { &times } else { &tiles };
        if text.as_str() != value {
            **text = value.clone();
        }
    }
}
