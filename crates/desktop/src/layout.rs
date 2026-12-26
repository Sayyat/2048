//! Compact desktop layout supporting both 16:9 widescreen (full video)
//! and 9:16 portrait (Shorts/Reels) modes, plus clean recording mode (H).
use super::*;

const WIDE_WIDTH: f32 = 1280.0;
const WIDE_HEIGHT: f32 = 720.0;
const PORTRAIT_WIDTH: f32 = 720.0;
const PORTRAIT_HEIGHT: f32 = 1280.0;
pub(super) const SIDE_WIDTH: f32 = 304.0;

#[derive(Component)]
pub(super) struct CenterIcon;

#[derive(Component, Clone, Copy)]
pub(super) enum Slot {
    Root,
    Header,
    Content,
    Board,
    BoardRow,
    Tile,
    Side,
    WideSideTop,
    ControlsGroup,
    ControlsRow(u8),
    ControlBtn(Control),
    MilestonesPanel,
    MilestonesTitle,
    BestStat,
    ViewButtons,
}

#[derive(Component, Clone, Copy)]
pub(super) enum ViewControl {
    Aspect,
    Clean,
}

#[derive(Component)]
pub(super) struct ViewButtonLabel(ViewControl);

/// Font advance boxes are not the visible bounds of arrow/transport glyphs.
/// Center the rendered ink, including multi-character speed indicators.
pub(super) fn center_icons(
    mut icons: Query<(&bevy::text::TextLayoutInfo, &mut UiTransform), With<CenterIcon>>,
) {
    for (layout, mut transform) in &mut icons {
        let mut min = Vec2::splat(f32::INFINITY);
        let mut max = Vec2::splat(f32::NEG_INFINITY);
        for glyph in &layout.glyphs {
            let half = glyph.atlas_info.rect.size() * 0.5;
            min = min.min(glyph.position - half);
            max = max.max(glyph.position + half);
        }
        if min.is_finite() && max.is_finite() && layout.scale_factor > 0.0 {
            let offset = (layout.size - min - max) * (0.5 / layout.scale_factor);
            let translation = Val2::px(offset.x, offset.y);
            if transform.translation != translation {
                transform.translation = translation;
            }
        }
    }
}

pub(super) fn resize(
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    view: Res<display::ViewMode>,
    mut scale: ResMut<UiScale>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let (target_w, target_h) = match view.aspect {
        display::Aspect::Wide => (WIDE_WIDTH, WIDE_HEIGHT),
        display::Aspect::Portrait => (PORTRAIT_WIDTH, PORTRAIT_HEIGHT),
    };
    let next = (window.width() / target_w).min(window.height() / target_h);
    if next.is_finite() && next > 0.0 && (scale.0 - next).abs() > 0.0001 {
        scale.0 = next;
    }
}

pub(super) fn apply_mode(
    view: Res<display::ViewMode>,
    mut initialized: Local<bool>,
    mut slots: Query<(&Slot, &mut Node)>,
    mut milestone_fonts: Query<&mut TextFont, With<milestones::Column>>,
    mut view_labels: Query<(&ViewButtonLabel, &mut Text)>,
) {
    if *initialized && !view.is_changed() {
        return;
    }
    *initialized = true;
    let portrait = view.aspect == display::Aspect::Portrait;
    let clean = view.clean;
    let (board_size, board_pad, board_gap, tile_size) = if portrait {
        (672.0, 14.0, 14.0, 150.5)
    } else {
        (576.0, 12.0, 12.0, 129.0)
    };

    for (&slot, mut node) in &mut slots {
        match slot {
            Slot::Root => {
                if portrait {
                    node.width = px(PORTRAIT_WIDTH);
                    node.height = px(PORTRAIT_HEIGHT);
                    node.padding = UiRect::all(px(24));
                    node.row_gap = px(if clean { 24 } else { 18 });
                } else {
                    node.width = px(WIDE_WIDTH);
                    node.height = px(WIDE_HEIGHT);
                    node.padding = UiRect {
                        left: px(28),
                        right: px(28),
                        top: px(32),
                        bottom: px(32),
                    };
                    node.row_gap = px(24);
                }
            }
            Slot::Header => {
                node.display = if portrait && clean {
                    Display::None
                } else {
                    Display::Flex
                };
                node.height = px(if portrait { 52 } else { 56 });
            }
            Slot::Content => {
                if portrait {
                    node.flex_direction = FlexDirection::Column;
                    node.column_gap = px(0);
                    node.row_gap = px(if clean { 24 } else { 18 });
                    node.align_items = AlignItems::Center;
                } else {
                    node.flex_direction = FlexDirection::Row;
                    node.column_gap = px(24);
                    node.row_gap = px(0);
                    node.align_items = AlignItems::FlexStart;
                }
            }
            Slot::Board => {
                node.width = px(board_size);
                node.height = px(board_size);
                node.padding = UiRect::all(px(board_pad));
                node.row_gap = px(board_gap);
            }
            Slot::BoardRow => {
                node.column_gap = px(board_gap);
            }
            Slot::Tile => {
                node.width = px(tile_size);
                node.height = px(tile_size);
            }
            Slot::Side => {
                if portrait {
                    node.display = if clean { Display::None } else { Display::Flex };
                    node.width = px(672);
                    node.height = px(52);
                    node.justify_content = JustifyContent::Center;
                } else {
                    node.display = Display::Flex;
                    node.width = px(SIDE_WIDTH);
                    node.height = px(576);
                    node.justify_content = JustifyContent::SpaceBetween;
                }
            }
            Slot::WideSideTop => {
                node.display = if portrait {
                    Display::None
                } else {
                    Display::Flex
                };
            }
            Slot::ControlsGroup => {
                node.display = if clean { Display::None } else { Display::Flex };
                if portrait {
                    node.flex_direction = FlexDirection::Row;
                    node.column_gap = px(8);
                    node.row_gap = px(0);
                } else {
                    node.flex_direction = FlexDirection::Column;
                    node.column_gap = px(0);
                    node.row_gap = px(12);
                }
            }
            Slot::ControlsRow(row) => {
                node.width = if portrait {
                    if row == 0 { px(444) } else { px(220) }
                } else {
                    percent(100)
                };
            }
            Slot::ControlBtn(control) => {
                node.width = if portrait {
                    px(105)
                } else if matches!(control, Control::Speed | Control::Reroll) {
                    px((SIDE_WIDTH - 8.0) / 2.0)
                } else {
                    px((SIDE_WIDTH - 24.0) / 4.0)
                };
            }
            Slot::MilestonesPanel => {
                if portrait {
                    node.width = px(672);
                    node.height = px(if clean { 480 } else { 392 });
                    node.padding = UiRect::all(px(if clean { 28 } else { 22 }));
                    node.row_gap = px(14);
                } else {
                    node.width = px(296);
                    node.height = px(576);
                    node.padding = UiRect::all(px(20));
                    node.row_gap = px(24);
                }
            }
            Slot::MilestonesTitle => {
                node.display = if portrait && clean {
                    Display::None
                } else {
                    Display::Flex
                };
            }
            Slot::BestStat => {
                node.display = if portrait {
                    Display::None
                } else {
                    Display::Flex
                };
            }
            Slot::ViewButtons => {
                node.display = if clean { Display::None } else { Display::Flex };
            }
        }
    }
    for mut font in &mut milestone_fonts {
        font.font_size = FontSize::Px(if portrait {
            if clean { 30.0 } else { 25.0 }
        } else {
            18.0
        });
    }
    for (label, mut text) in &mut view_labels {
        **text = match label.0 {
            ViewControl::Aspect => if portrait { "▭" } else { "▯" }.into(),
            ViewControl::Clean => if clean { "◌" } else { "◉" }.into(),
        };
    }
}

pub(super) fn activate_view_control(
    event: On<Activate>,
    q: Query<&ViewControl>,
    keys: Res<ButtonInput<KeyCode>>,
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
    mut state: ResMut<display::WindowState>,
    mut view: ResMut<display::ViewMode>,
) {
    if keys.just_pressed(KeyCode::Space) || display::alt_enter(&keys) {
        return;
    }
    let Ok(&control) = q.get(event.entity) else {
        return;
    };
    match control {
        ViewControl::Aspect => {
            if let Ok(mut window) = windows.single_mut() {
                display::toggle_aspect(&mut window, &mut state, &mut view);
            }
        }
        ViewControl::Clean => {
            view.clean = !view.clean;
        }
    }
}

pub(super) fn view_buttons(
    view: Res<display::ViewMode>,
    mut q: Query<(
        &ViewControl,
        Option<&Hovered>,
        Has<Pressed>,
        &mut BackgroundColor,
    )>,
    mut hints: Query<&mut Text, With<Status>>,
) {
    let mut hint = "";
    for (&control, hovered, pressed, mut bg) in &mut q {
        let hovered = pressed || hovered.is_some_and(|h| h.0);
        if hovered {
            hint = match control {
                ViewControl::Aspect => {
                    if view.aspect == display::Aspect::Portrait {
                        "Wide 16:9 · V"
                    } else {
                        "Shorts 9:16 · V"
                    }
                }
                ViewControl::Clean => "Clean view · H",
            };
        }
        *bg = BackgroundColor(if hovered {
            Color::srgb(0.80, 0.81, 0.77)
        } else {
            Color::srgb(0.87, 0.87, 0.83)
        });
    }
    if !hint.is_empty() {
        for mut label in &mut hints {
            **label = hint.into();
        }
    }
}

fn system_font(fonts: &mut Assets<Font>, name: &str) -> Handle<Font> {
    std::env::var_os("WINDIR")
        .and_then(|root| std::fs::read(PathBuf::from(root).join("Fonts").join(name)).ok())
        .map(|bytes| fonts.add(Font::from_bytes(bytes)))
        .unwrap_or_default()
}

fn symbol(size: f32, icons: &Handle<Font>) -> TextFont {
    TextFont {
        font: icons.clone().into(),
        ..font(size)
    }
}

fn button(
    parent: &mut ChildSpawnerCommands,
    control: Control,
    label: &str,
    width: f32,
    icons: &Handle<Font>,
) {
    parent
        .spawn((
            Button,
            Hovered::default(),
            control,
            Slot::ControlBtn(control),
            Node {
                width: px(width),
                height: px(52),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::all(px(12)),
                ..default()
            },
            BackgroundColor(PANEL),
        ))
        .with_children(|p| {
            p.spawn((
                Text::new(label),
                symbol(24.0, icons),
                TextColor(if matches!(control, Control::Bot) {
                    Color::WHITE
                } else {
                    INK
                }),
                ButtonLabel(control),
                CenterIcon,
            ));
        });
}

fn header_view_button(
    parent: &mut ChildSpawnerCommands,
    control: ViewControl,
    label: &str,
    icons: &Handle<Font>,
) {
    parent
        .spawn((
            Button,
            Hovered::default(),
            control,
            Node {
                width: px(40),
                height: px(40),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::all(px(10)),
                ..default()
            },
            BackgroundColor(Color::srgb(0.87, 0.87, 0.83)),
        ))
        .with_children(|p| {
            p.spawn((
                Text::new(label),
                symbol(20.0, icons),
                TextColor(INK),
                ViewButtonLabel(control),
                CenterIcon,
            ));
        });
}

pub(super) fn setup(mut commands: Commands, mut fonts: ResMut<Assets<Font>>) {
    let icons = system_font(&mut fonts, "seguisym.ttf");
    let regular = system_font(&mut fonts, "segoeui.ttf");
    commands.spawn(Camera2d);
    commands
        .spawn(Node {
            width: percent(100),
            height: percent(100),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_children(|frame| {
            frame
                .spawn((
                    Slot::Root,
                    Node {
                        width: px(WIDE_WIDTH),
                        height: px(WIDE_HEIGHT),
                        flex_shrink: 0.0,
                        padding: UiRect {
                            left: px(28),
                            right: px(28),
                            top: px(32),
                            bottom: px(32),
                        },
                        flex_direction: FlexDirection::Column,
                        row_gap: px(24),
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                ))
                .with_children(|root| {
                    root.spawn((
                        Slot::Header,
                        Node {
                            width: percent(100),
                            height: px(56),
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                    ))
                    .with_children(|header| {
                        header.spawn((Text::new("2048"), font(54.0), TextColor(INK)));
                        header
                            .spawn(Node {
                                column_gap: px(8),
                                align_items: AlignItems::Center,
                                ..default()
                            })
                            .with_children(|timer| {
                                timer.spawn((
                                    Text::new("◷"),
                                    symbol(22.0, &icons),
                                    TextColor(MUTED),
                                ));
                                timer.spawn((
                                    Text::new("00:00"),
                                    font(22.0),
                                    TextColor(MUTED),
                                    GameTimer,
                                ));
                            });
                        header
                            .spawn(Node {
                                column_gap: px(24),
                                align_items: AlignItems::Center,
                                ..default()
                            })
                            .with_children(|right| {
                                right
                                    .spawn(Node {
                                        column_gap: px(24),
                                        align_items: AlignItems::Center,
                                        ..default()
                                    })
                                    .with_children(|stats| {
                                        for (index, icon) in ["Σ", "★"].into_iter().enumerate() {
                                            let mut item = stats.spawn(Node {
                                                column_gap: px(10),
                                                align_items: AlignItems::Center,
                                                ..default()
                                            });
                                            if index == 1 {
                                                item.insert(Slot::BestStat);
                                            }
                                            item.with_children(|stat| {
                                                stat.spawn((
                                                    Text::new(icon),
                                                    symbol(20.0, &icons),
                                                    TextColor(MUTED),
                                                ));
                                                stat.spawn((
                                                    Text::new("0"),
                                                    font(26.0),
                                                    TextColor(INK),
                                                    Stat(index as u8),
                                                ));
                                            });
                                        }
                                    });
                                right
                                    .spawn((
                                        Slot::ViewButtons,
                                        Node {
                                            column_gap: px(8),
                                            align_items: AlignItems::Center,
                                            ..default()
                                        },
                                    ))
                                    .with_children(|vb| {
                                        header_view_button(vb, ViewControl::Aspect, "▯", &icons);
                                        header_view_button(vb, ViewControl::Clean, "◉", &icons);
                                    });
                            });
                    });
                    root.spawn((
                        Slot::Content,
                        Node {
                            column_gap: px(24),
                            ..default()
                        },
                    ))
                    .with_children(|content| {
                        content
                            .spawn((
                                Slot::Board,
                                Node {
                                    width: px(576),
                                    height: px(576),
                                    padding: UiRect::all(px(12)),
                                    flex_direction: FlexDirection::Column,
                                    row_gap: px(12),
                                    border_radius: BorderRadius::all(px(18)),
                                    ..default()
                                },
                                BackgroundColor(Color::srgb(0.72, 0.70, 0.65)),
                            ))
                            .with_children(|board| {
                                for row in 0..4 {
                                    board
                                        .spawn((
                                            Slot::BoardRow,
                                            Node {
                                                column_gap: px(12),
                                                ..default()
                                            },
                                        ))
                                        .with_children(|line| {
                                            for col in 0..4 {
                                                let index = row * 4 + col;
                                                line.spawn((
                                                    Slot::Tile,
                                                    Node {
                                                        width: px(129),
                                                        height: px(129),
                                                        align_items: AlignItems::Center,
                                                        justify_content: JustifyContent::Center,
                                                        border_radius: BorderRadius::all(px(10)),
                                                        ..default()
                                                    },
                                                    BackgroundColor(Color::WHITE),
                                                    Tile(index),
                                                    strategy_panel::TargetCell(index),
                                                    Outline::new(px(3), px(0), Color::NONE),
                                                ))
                                                .with_children(|tile| {
                                                    tile.spawn((
                                                        Text::new(""),
                                                        font(36.0),
                                                        TextColor(INK),
                                                        TileNumber(index),
                                                    ));
                                                });
                                            }
                                        });
                                }
                            });
                        content
                            .spawn((
                                Slot::Side,
                                Node {
                                    width: px(SIDE_WIDTH),
                                    height: px(576),
                                    flex_direction: FlexDirection::Column,
                                    justify_content: JustifyContent::SpaceBetween,
                                    ..default()
                                },
                            ))
                            .with_children(|side| {
                                side.spawn((
                                    Slot::WideSideTop,
                                    Node {
                                        width: percent(100),
                                        flex_grow: 1.0,
                                        flex_direction: FlexDirection::Column,
                                        justify_content: JustifyContent::SpaceBetween,
                                        padding: UiRect::bottom(px(14)),
                                        ..default()
                                    },
                                ))
                                .with_children(|top| {
                                    spawn_panel::setup(top);
                                    strategy_panel::setup(top, &regular);
                                    top.spawn(Node {
                                        height: px(24),
                                        column_gap: px(12),
                                        align_items: AlignItems::Center,
                                        justify_content: JustifyContent::Center,
                                        ..default()
                                    })
                                    .with_children(|state| {
                                        state.spawn((
                                            Node {
                                                width: px(8),
                                                height: px(8),
                                                border_radius: BorderRadius::all(percent(50)),
                                                ..default()
                                            },
                                            BackgroundColor(MUTED),
                                            BotIndicator,
                                        ));
                                        state.spawn((
                                            Text::new(""),
                                            symbol(24.0, &icons),
                                            TextColor(MUTED),
                                            spawn_panel::Summary,
                                        ));
                                        state.spawn((
                                            Text::new(""),
                                            TextFont {
                                                font: regular.clone().into(),
                                                ..font(13.0)
                                            },
                                            TextColor(MUTED),
                                            Status,
                                        ));
                                    });
                                });
                                side.spawn((
                                    Slot::ControlsGroup,
                                    Node {
                                        width: percent(100),
                                        flex_direction: FlexDirection::Column,
                                        align_items: AlignItems::Center,
                                        row_gap: px(12),
                                        ..default()
                                    },
                                ))
                                .with_children(|controls| {
                                    controls
                                        .spawn((
                                            Slot::ControlsRow(0),
                                            Node {
                                                width: percent(100),
                                                justify_content: JustifyContent::Center,
                                                column_gap: px(8),
                                                ..default()
                                            },
                                        ))
                                        .with_children(|row| {
                                            for (control, label) in [
                                                (Control::Bot, "▶"),
                                                (Control::Step, "⏭"),
                                                (Control::Undo, "↶"),
                                                (Control::New, "↻"),
                                            ] {
                                                button(
                                                    row,
                                                    control,
                                                    label,
                                                    (SIDE_WIDTH - 24.0) / 4.0,
                                                    &icons,
                                                );
                                            }
                                        });
                                    controls
                                        .spawn((
                                            Slot::ControlsRow(1),
                                            Node {
                                                width: percent(100),
                                                justify_content: JustifyContent::Center,
                                                column_gap: px(8),
                                                ..default()
                                            },
                                        ))
                                        .with_children(|row| {
                                            button(
                                                row,
                                                Control::Speed,
                                                "››",
                                                (SIDE_WIDTH - 8.0) / 2.0,
                                                &icons,
                                            );
                                            button(
                                                row,
                                                Control::Reroll,
                                                "∞",
                                                (SIDE_WIDTH - 8.0) / 2.0,
                                                &icons,
                                            );
                                        });
                                });
                            });
                        milestones::setup(content);
                    });
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_mode_switches_between_wide_portrait_and_clean_without_query_conflicts() {
        let mut app = App::new();
        app.init_resource::<Assets<Font>>()
            .init_resource::<UiScale>()
            .init_resource::<display::ViewMode>()
            .add_systems(Startup, setup)
            .add_systems(Update, (apply_mode, view_buttons, resize).chain());
        app.world_mut().spawn((
            Window {
                resolution: WindowResolution::new(1280, 720),
                ..default()
            },
            bevy::window::PrimaryWindow,
        ));
        app.update();
        app.world_mut().resource_mut::<display::ViewMode>().aspect = display::Aspect::Portrait;
        app.update();
        app.world_mut().resource_mut::<display::ViewMode>().clean = true;
        app.update();
    }
}
