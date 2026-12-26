//! Display-only controls: fullscreen, 16:9/9:16 layout, and clean recording mode
//! never change or pause the game.
use super::*;
use bevy::window::{MonitorSelection, PrimaryWindow, WindowMode, WindowPosition};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Aspect {
    #[default]
    Wide,
    Portrait,
}

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ViewMode {
    pub aspect: Aspect,
    pub clean: bool,
}

#[derive(Resource, Default)]
pub(super) struct WindowState {
    windowed: Option<(WindowResolution, WindowPosition)>,
}

pub(super) fn default_resolution(aspect: Aspect) -> WindowResolution {
    match aspect {
        Aspect::Wide => WindowResolution::new(1280, 720),
        Aspect::Portrait => WindowResolution::new(540, 960),
    }
}

fn exit(window: &mut Window, state: &mut WindowState, aspect: Aspect) {
    window.mode = WindowMode::Windowed;
    if let Some((resolution, position)) = state.windowed.take() {
        window.resolution = resolution;
        window.position = position;
    } else {
        window.resolution = default_resolution(aspect);
        window.position = WindowPosition::Centered(MonitorSelection::Current);
    }
}

pub(super) fn toggle(window: &mut Window, state: &mut WindowState, aspect: Aspect) {
    if window.mode == WindowMode::Windowed {
        state.windowed = Some((window.resolution.clone(), window.position));
        window.mode = WindowMode::BorderlessFullscreen(MonitorSelection::Current);
    } else {
        exit(window, state, aspect);
    }
}

pub(super) fn toggle_aspect(window: &mut Window, state: &mut WindowState, view: &mut ViewMode) {
    view.aspect = match view.aspect {
        Aspect::Wide => Aspect::Portrait,
        Aspect::Portrait => Aspect::Wide,
    };
    let resolution = default_resolution(view.aspect);
    if window.mode == WindowMode::Windowed {
        window.resolution = resolution;
        window.position = WindowPosition::Centered(MonitorSelection::Current);
    } else {
        state.windowed = Some((
            resolution,
            WindowPosition::Centered(MonitorSelection::Current),
        ));
    }
}

pub(super) fn alt_enter(keys: &ButtonInput<KeyCode>) -> bool {
    keys.just_pressed(KeyCode::Enter)
        && (keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight])
            || keys.any_just_pressed([KeyCode::AltLeft, KeyCode::AltRight]))
}

pub(super) fn keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut state: ResMut<WindowState>,
    mut view: Option<ResMut<ViewMode>>,
) {
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    let aspect = view.as_ref().map_or(Aspect::Wide, |v| v.aspect);
    if keys.just_pressed(KeyCode::Escape) && window.mode != WindowMode::Windowed {
        exit(&mut window, &mut state, aspect);
    } else if keys.just_pressed(KeyCode::F11) || alt_enter(&keys) {
        toggle(&mut window, &mut state, aspect);
    } else if keys.just_pressed(KeyCode::KeyV)
        && let Some(ref mut mode) = view
    {
        toggle_aspect(&mut window, &mut state, mode);
    } else if keys.just_pressed(KeyCode::KeyH)
        && let Some(ref mut mode) = view
    {
        mode.clean = !mode.clean;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_restore_window_geometry_and_escape_is_not_a_toggle() {
        let mut app = App::new();
        app.init_resource::<WindowState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, keyboard);
        let original = WindowResolution::new(960, 540);
        let position = WindowPosition::At(IVec2::new(40, 70));
        let id = app
            .world_mut()
            .spawn((
                Window {
                    resolution: original.clone(),
                    position,
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F11);
        app.update();
        assert!(matches!(
            app.world().get::<Window>(id).unwrap().mode,
            WindowMode::BorderlessFullscreen(_)
        ));
        app.world_mut().get_mut::<Window>(id).unwrap().resolution =
            WindowResolution::new(1920, 1080);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        let window = app.world().get::<Window>(id).unwrap();
        assert_eq!(window.mode, WindowMode::Windowed);
        assert_eq!(window.resolution, original);
        assert_eq!(window.position, position);
        // An Escape while already windowed must leave the size untouched.
        app.update();
        assert_eq!(
            app.world().get::<Window>(id).unwrap().mode,
            WindowMode::Windowed
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::AltRight);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        assert!(matches!(
            app.world().get::<Window>(id).unwrap().mode,
            WindowMode::BorderlessFullscreen(_)
        ));
    }

    #[test]
    fn fast_alt_enter_keeps_the_modifier_even_if_released_within_one_frame() {
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::AltLeft);
        keys.press(KeyCode::Enter);
        keys.release(KeyCode::Enter);
        keys.release(KeyCode::AltLeft);
        assert!(alt_enter(&keys));
    }

    #[test]
    fn v_switches_between_wide_and_portrait_and_h_toggles_clean_view() {
        let mut app = App::new();
        app.init_resource::<WindowState>()
            .init_resource::<ViewMode>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, keyboard);
        let id = app
            .world_mut()
            .spawn((
                Window {
                    resolution: WindowResolution::new(1280, 720),
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyV);
        app.update();
        assert_eq!(app.world().resource::<ViewMode>().aspect, Aspect::Portrait);
        assert_eq!(
            app.world().get::<Window>(id).unwrap().resolution,
            WindowResolution::new(540, 960)
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyH);
        app.update();
        assert!(app.world().resource::<ViewMode>().clean);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyV);
        app.update();
        assert_eq!(app.world().resource::<ViewMode>().aspect, Aspect::Wide);
        assert_eq!(
            app.world().get::<Window>(id).unwrap().resolution,
            WindowResolution::new(1280, 720)
        );
    }
}
