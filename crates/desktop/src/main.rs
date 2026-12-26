#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use bevy::{
    picking::hover::Hovered,
    ui::Pressed,
    ui_widgets::{Activate, Button},
};
use bevy::{prelude::*, window::WindowResolution};
use snake2048_core::{Action, Direction, Game, apex};
use std::{
    path::PathBuf,
    sync::{Mutex, mpsc},
    time::{SystemTime, UNIX_EPOCH},
};
mod bot_worker;
use bot_worker::{BotJob, BotResult};
mod display;
mod game_clock;
mod layout;
mod milestones;
mod native_menu;
mod performance;
mod presentation;
mod spawn_panel;
mod strategy_panel;

const INK: Color = Color::srgb(0.16, 0.19, 0.23);
const MUTED: Color = Color::srgb(0.43, 0.47, 0.50);
const ACCENT: Color = Color::srgb(0.89, 0.36, 0.18);
const PANEL: Color = Color::srgb(0.98, 0.97, 0.94);
const SPEED_NAMES: [&str; 4] = ["Slow", "Normal", "Fast", "Turbo"];
const SPEED_DELAYS: [f32; 4] = [0.45, 0.15, 0.035, 0.0];
#[derive(Component, Clone, Copy)]
enum Control {
    Bot,
    Step,
    Undo,
    New,
    Speed,
    Reroll,
    Up,
    Down,
    Left,
    Right,
}
#[derive(Component)]
struct Tile(usize);
#[derive(Component)]
struct TileNumber(usize);
#[derive(Component)]
struct Stat(u8);
#[derive(Component)]
struct Status;
#[derive(Component)]
struct GameTimer;
#[derive(Component)]
struct BotIndicator;
#[derive(Component)]
struct ButtonLabel(Control);
#[derive(Resource)]
struct Session {
    game: Game,
    best: u64,
    seed: u64,
    bot: bool,
    step: bool,
    reroll: bool,
    speed: usize,
    elapsed: f32,
    clock: game_clock::GameClock,
    apex: apex::Controller,
    worker: Option<Mutex<mpsc::Receiver<BotResult>>>,
    deferred: Option<(snake2048_core::Board, Action)>,
    performance: performance::Performance,
    presentation: presentation::Presentation,
    revision: u64,
    message: String,
    save_path: PathBuf,
    last_saved: Option<std::time::Instant>,
}
fn seed() -> u64 {
    if let Some(seed) = std::env::var("SNAKE2048_SEED")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
    {
        return seed.max(1);
    }
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64
}
impl Session {
    fn load() -> Self {
        let save_path = std::env::var_os("SNAKE2048_SAVE")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var_os("LOCALAPPDATA")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join("Snake2048")
                    .join("save.json")
            });
        let seed = seed();
        let saved = std::fs::read_to_string(&save_path)
            .ok()
            .and_then(|s| serde_json::from_str::<(Game, u64)>(&s).ok())
            .filter(|(g, _)| g.validate());
        let (game, best) = saved.unwrap_or_else(|| (Game::new(seed), 0));
        let clock = game_clock::GameClock::load(&save_path, &game);
        Self {
            game,
            best,
            seed,
            bot: false,
            step: false,
            reroll: true,
            speed: 1,
            elapsed: 0.0,
            clock,
            apex: apex::Controller::until_game_over(),
            worker: None,
            deferred: None,
            performance: default(),
            presentation: default(),
            revision: 0,
            message: "Apex ready. Play until Game Over; Bot undo ON recommended.".into(),
            save_path,
            last_saved: None,
        }
    }
    fn save(&mut self) {
        self.best = self.best.max(self.game.score);
        let result = (|| -> std::io::Result<()> {
            if let Some(parent) = self.save_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut saved_game = serde_json::to_value(&self.game)?;
            saved_game
                .as_object_mut()
                .unwrap()
                .insert("session_clock".into(), self.clock.metadata());
            // Game's deserializer ignores this additional field, so the
            // existing (Game, best) format remains readable by older builds.
            let bytes = serde_json::to_vec(&(saved_game, self.best))?;
            let temp = self.save_path.with_extension("tmp");
            std::fs::write(&temp, bytes)?;
            std::fs::rename(temp, &self.save_path)
        })();
        if let Err(e) = result {
            self.message = format!("Save failed: {e}");
        } else {
            self.last_saved = Some(std::time::Instant::now());
            self.save_clock();
        }
    }
    fn save_clock(&mut self) {
        if let Err(e) = self.clock.save(&self.save_path, &self.game) {
            self.message = format!("Save failed: {e}");
        }
    }
    fn invalidate(&mut self) {
        self.presentation.clear();
        self.deferred = None;
        self.revision += 1;
        self.worker = None;
        self.apex.reset();
        self.step = false;
    }
    fn pause(&mut self) {
        self.presentation.clear();
        self.performance.save(&self.save_path, &self.game, true);
        self.clock.pause();
        self.save();
        self.bot = false;
        self.step = false;
        self.revision += 1;
        self.worker = None;
    }
    fn ready_to_dispatch(&self) -> bool {
        self.worker.is_none()
            && (self.bot || self.step)
            && (self.step || self.elapsed >= SPEED_DELAYS[self.speed])
    }
    fn job(&self) -> BotJob {
        BotJob {
            revision: self.revision,
            apex: self.apex.clone(),
            game: self.game.clone(),
            reroll: self.reroll,
            turbo: self.speed == 3 && self.bot && !self.step,
            deferred: self
                .deferred
                .filter(|(board, _)| *board == self.game.board && self.apex.wanted().is_some())
                .map(|(_, action)| action),
        }
    }
    fn accept_result(&mut self, result: BotResult) -> bool {
        let BotResult {
            stats,
            revision,
            apex,
            action,
            game,
        } = result;
        if revision != self.revision {
            return false;
        }
        self.apex = apex;
        self.game = game;
        self.best = self.best.max(self.game.score);
        self.performance.record(stats);
        self.performance
            .save(&self.save_path, &self.game, matches!(action, Action::Stop));
        self.deferred = (!matches!(action, Action::Stop)).then_some((self.game.board, action));
        if matches!(action, Action::Stop) {
            self.bot = false;
        }
        if !self.bot || self.game.board.is_over() {
            self.clock.finish_after_presentation();
            if !self.presentation.has_pending() {
                self.clock.observe(self.game.board);
                self.clock.finish_presentation();
            }
        }
        self.message = self.apex_message();
        self.revision += 1;
        if !self.bot
            || self
                .last_saved
                .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(1))
        {
            self.save();
        }
        if !self.bot && !matches!(action, Action::Stop) {
            self.message = format!("Step complete. {}", self.message);
        }
        self.elapsed = 0.0;
        true
    }
    fn poll_worker(&mut self) -> bool {
        let Some(worker) = self.worker.as_ref() else {
            return false;
        };
        let polled = worker.lock().map(|rx| rx.try_recv()).map_err(|_| ());
        match polled {
            Ok(Ok(result)) => {
                self.worker = None;
                self.accept_result(result);
                true
            }
            Ok(Err(mpsc::TryRecvError::Empty)) => false,
            _ => {
                self.pause();
                self.message = "Bot worker failed. Bot paused.".into();
                true
            }
        }
    }
    fn apply(&mut self, action: Action) {
        match action {
            Action::Move(d) => {
                if self.game.play(d) {
                    self.clock.resume();
                    self.clock.observe(self.game.board);
                    if self.game.board.is_over() {
                        self.clock.pause();
                    }
                    self.message = self.apex_message();
                }
            }
            Action::Undo => {
                if self.game.undo() {
                    self.message = "UNDO / trying a better spawn".into();
                }
            }
            Action::Stop => {
                self.clock.pause();
                self.bot = false;
                self.message = self.apex_message();
            }
        }
        self.revision += 1;
        self.save();
    }
    fn apex_message(&self) -> String {
        let label = "Apex";
        match self.apex.status {
            apex::Status::Complete => "131072 reached. Bot stopped.".into(),
            apex::Status::GameOver => "No legal moves. Undo history not verified.".into(),
            apex::Status::NoEscape => format!(
                "No rescue: {} outcomes checked. Score: {}.",
                self.apex.escape_report.map_or(0, |r| r.outcomes),
                self.game.score
            ),
            apex::Status::RetryLimit => if self
                .apex
                .escape_report
                .is_some_and(|r| r.surviving_outcomes > 0)
            {
                "Retry limit reached; rescue outcomes still exist."
            } else {
                "Retry limit reached; impossibility is not proven."
            }
            .into(),
            apex::Status::UndoDisabled => "Enable Bot undo to continue.".into(),
            apex::Status::InvalidSpawn | apex::Status::InvalidRestoration => {
                "Board verification failed. Bot stopped.".into()
            }
            apex::Status::NoPlan => "No continuation found. Bot stopped.".into(),
            _ => self.apex.wanted().map_or_else(
                || format!("{label}: planning..."),
                |c| {
                    let plans = self.apex.plans();
                    let twos = plans.iter().filter(|p| p.tile == 2).count();
                    let fours = plans.len() - twos;
                    format!(
                        "{label}: {} / plans {} (2: {}, 4: {}) / retry {}",
                        c.direction.name(),
                        plans.len(),
                        twos,
                        fours,
                        self.apex.retry_count()
                    )
                },
            ),
        }
    }
    fn control(&mut self, c: Control) {
        match c {
            Control::Bot => {
                if self.is_playing() {
                    self.pause();
                    self.message = "Bot paused.".into();
                } else {
                    if !self.game.board.is_over() {
                        self.clock.resume();
                    }
                    self.bot = true;
                    self.step = false;
                    self.message = "Bot is thinking...".into();
                }
            }
            Control::Step => {
                self.pause();
                self.step = true;
                if !self.game.board.is_over() {
                    self.clock.resume();
                }
                self.message = "Thinking one step...".into();
            }
            Control::Undo => {
                self.clock.pause();
                self.bot = false;
                self.invalidate();
                let available = self.game.can_undo();
                self.apply(Action::Undo);
                self.message = if available {
                    "Undo complete. Bot paused."
                } else {
                    "No move to undo."
                }
                .into();
            }
            Control::New => {
                self.bot = false;
                self.invalidate();
                self.seed = seed();
                self.game = Game::new(self.seed);
                self.performance = default();
                self.clock = default();
                self.message = "New game. Your move.".into();
                self.save();
            }
            Control::Speed => {
                self.speed = (self.speed + 1) % 4;
                self.message = format!("Speed: {}.", SPEED_NAMES[self.speed]);
            }
            Control::Reroll => {
                self.clock.pause();
                self.save();
                self.bot = false;
                self.reroll = !self.reroll;
                self.invalidate();
                self.message = format!(
                    "Bot undo: {}. Bot paused.",
                    if self.reroll { "ON" } else { "OFF" }
                );
            }
            Control::Up | Control::Down | Control::Left | Control::Right => {
                self.bot = false;
                self.invalidate();
                let d = match c {
                    Control::Up => Direction::Up,
                    Control::Down => Direction::Down,
                    Control::Left => Direction::Left,
                    _ => Direction::Right,
                };
                let before = self.game.board;
                self.apply(Action::Move(d));
                self.message = if self.game.board != before {
                    format!("{} / manual move. Bot paused.", d.name())
                } else {
                    format!("{}: no tiles can move. Bot paused.", d.name())
                };
            }
        }
    }
    fn is_playing(&self) -> bool {
        self.bot || self.clock.finishing()
    }
}
fn main() {
    let initial_aspect = if std::env::args().any(|arg| arg == "--portrait" || arg == "--shorts") {
        display::Aspect::Portrait
    } else {
        display::Aspect::Wide
    };
    App::new()
        .insert_resource(ClearColor(Color::srgb(0.94, 0.93, 0.90)))
        .insert_resource(Session::load())
        .init_resource::<display::WindowState>()
        .insert_resource(display::ViewMode {
            aspect: initial_aspect,
            clean: false,
        })
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "2048".into(),
                resolution: display::default_resolution(initial_aspect),
                mode: if std::env::args().any(|arg| arg == "--fullscreen") {
                    bevy::window::WindowMode::BorderlessFullscreen(
                        bevy::window::MonitorSelection::Current,
                    )
                } else {
                    bevy::window::WindowMode::Windowed
                },
                resizable: true,
                resize_constraints: bevy::window::WindowResizeConstraints {
                    min_width: 360.0,
                    min_height: 360.0,
                    ..default()
                },
                ..default()
            }),
            ..default()
        }))
        .add_observer(activate_control)
        .add_observer(layout::activate_view_control)
        .add_systems(Startup, layout::setup)
        .add_systems(
            Update,
            (
                display::keyboard,
                keyboard,
                buttons,
                layout::view_buttons,
                native_menu::update,
                layout::apply_mode,
                layout::resize,
                layout::center_icons,
                bot_tick,
                game_clock::tick,
                refresh,
                spawn_panel::refresh,
                strategy_panel::refresh,
                milestones::refresh,
            )
                .chain(),
        )
        .run();
}
fn font(size: f32) -> TextFont {
    TextFont {
        font_size: FontSize::Px(size),
        ..default()
    }
}
fn keyboard(keys: Res<ButtonInput<KeyCode>>, mut s: ResMut<Session>) {
    for (c, alternatives) in [
        (Control::Bot, &[KeyCode::Space] as &[KeyCode]),
        (Control::Step, &[KeyCode::KeyB]),
        (Control::Undo, &[KeyCode::KeyU, KeyCode::Backspace]),
        (Control::New, &[KeyCode::KeyR]),
        (
            Control::Up,
            &[KeyCode::ArrowUp, KeyCode::KeyW, KeyCode::Numpad8],
        ),
        (
            Control::Down,
            &[KeyCode::ArrowDown, KeyCode::KeyS, KeyCode::Numpad2],
        ),
        (
            Control::Left,
            &[KeyCode::ArrowLeft, KeyCode::KeyA, KeyCode::Numpad4],
        ),
        (
            Control::Right,
            &[KeyCode::ArrowRight, KeyCode::KeyD, KeyCode::Numpad6],
        ),
    ] {
        // Alt+Space belongs to the native window menu, not Start/Pause.
        let alt_keys = [KeyCode::AltLeft, KeyCode::AltRight];
        let native_menu_key = matches!(c, Control::Bot)
            && (keys.any_pressed(alt_keys)
                || keys.any_just_pressed(alt_keys)
                || keys.any_just_released(alt_keys));
        if !native_menu_key && keys.any_just_pressed(alternatives.iter().copied()) {
            s.control(c);
        }
    }
}
fn activate_control(
    event: On<Activate>,
    q: Query<&Control>,
    keys: Res<ButtonInput<KeyCode>>,
    mut s: ResMut<Session>,
) {
    // Space is the app-wide Start/Pause shortcut. Focused Bevy buttons also
    // emit Activate on Space; handling both would toggle twice or click Speed.
    if keys.just_pressed(KeyCode::Space) || display::alt_enter(&keys) {
        return;
    }
    if let Ok(&c) = q.get(event.entity) {
        s.control(c);
    }
}
fn buttons(
    s: Res<Session>,
    mut q: Query<(
        &Control,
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
                Control::Bot => "Play / pause · Space",
                Control::Step => "Step · B",
                Control::Undo => "Undo · U",
                Control::New => "New game · R",
                Control::Speed => "Speed",
                Control::Reroll => {
                    if s.reroll {
                        "Auto undo on"
                    } else {
                        "Auto undo off"
                    }
                }
                _ => "",
            };
        }
        *bg = BackgroundColor(if matches!(control, Control::Bot) {
            if s.is_playing() {
                Color::srgb(0.20, 0.48, 0.38)
            } else if hovered {
                Color::srgb(0.97, 0.44, 0.23)
            } else {
                ACCENT
            }
        } else if matches!(control, Control::Reroll) && s.reroll {
            Color::srgb(0.80, 0.88, 0.83)
        } else if hovered {
            Color::srgb(0.80, 0.81, 0.77)
        } else {
            Color::srgb(0.87, 0.87, 0.83)
        });
    }
    for mut label in &mut hints {
        **label = if s.message.starts_with("Save failed:")
            || matches!(
                s.apex.status,
                apex::Status::RetryLimit
                    | apex::Status::UndoDisabled
                    | apex::Status::InvalidSpawn
                    | apex::Status::InvalidRestoration
                    | apex::Status::NoPlan
            ) {
            s.message.clone()
        } else {
            hint.into()
        };
    }
}
fn bot_tick(time: Res<Time>, mut s: ResMut<Session>) {
    let (polled, presented) = {
        let session = s.bypass_change_detection();
        session.elapsed += time.delta_secs();
        let polled = session.poll_worker();
        (polled, session.presentation.advance(session.game.moves))
    };
    if polled || presented {
        s.set_changed();
    }
    if (polled && (!s.bot || s.speed != 3)) || !s.ready_to_dispatch() {
        return;
    }
    let job = s.job();
    s.step = false;
    let (tx, rx) = mpsc::channel();
    let (frames_tx, frames_rx) = mpsc::channel();
    s.presentation.attach(frames_rx);
    s.worker = Some(Mutex::new(rx));
    std::thread::spawn(move || {
        let _ = tx.send(job.run_with_progress(frames_tx));
    });
}
fn palette(e: u8) -> Color {
    match e {
        0 => Color::srgb(0.80, 0.78, 0.73),
        1 => Color::srgb(0.93, 0.91, 0.86),
        2 => Color::srgb(0.91, 0.86, 0.74),
        3 => Color::srgb(0.94, 0.68, 0.39),
        4 => Color::srgb(0.95, 0.55, 0.30),
        5 => Color::srgb(0.93, 0.40, 0.26),
        6 => Color::srgb(0.86, 0.27, 0.20),
        7 => Color::srgb(0.79, 0.62, 0.25),
        8 => Color::srgb(0.72, 0.54, 0.17),
        9 => Color::srgb(0.58, 0.44, 0.12),
        10 => Color::srgb(0.38, 0.50, 0.43),
        11 => Color::srgb(0.20, 0.42, 0.35),
        _ => Color::srgb(0.16, 0.24, 0.28),
    }
}
type StatsOnly = (Without<TileNumber>, Without<ButtonLabel>, Without<Status>);
type LabelsOnly = (Without<TileNumber>, Without<Stat>, Without<Status>);
fn refresh(
    s: Res<Session>,
    view: Option<Res<display::ViewMode>>,
    mut tiles: Query<(&Tile, &mut BackgroundColor)>,
    mut numbers: Query<(&TileNumber, &mut Text, &mut TextColor, &mut TextFont)>,
    mut stats: Query<(&Stat, &mut Text, &mut TextFont), StatsOnly>,
    mut labels: Query<(&ButtonLabel, &mut Text), LabelsOnly>,
    mut indicators: Query<&mut BackgroundColor, (With<BotIndicator>, Without<Tile>)>,
) {
    let view_changed = view.as_ref().is_some_and(|v| v.is_changed());
    if !s.is_changed() && !view_changed {
        return;
    }
    let portrait = view
        .as_ref()
        .is_some_and(|v| v.aspect == display::Aspect::Portrait);
    let board = s.presentation.shown.map_or(s.game.board, |f| f.board);
    let values = board.values();
    for (tile, mut bg) in &mut tiles {
        *bg = BackgroundColor(palette(board.0[tile.0]));
    }
    for (tile, mut text, mut color, mut f) in &mut numbers {
        let v = values[tile.0];
        **text = if v == 0 { String::new() } else { v.to_string() };
        *color = TextColor(if v <= 4 { INK } else { Color::WHITE });
        let base = if v >= 100000 {
            22.0
        } else if v >= 10000 {
            28.0
        } else {
            36.0
        };
        f.font_size = FontSize::Px(if portrait { base * 1.18 } else { base });
    }
    for (stat, mut text, mut font) in &mut stats {
        **text = match stat.0 {
            0 => s
                .presentation
                .shown
                .map_or(s.game.score, |f| f.score)
                .to_string(),
            1 => s.best.to_string(),
            _ => String::new(),
        };
        if stat.0 < 2 {
            font.font_size = FontSize::Px(if text.len() >= 7 { 21.0 } else { 26.0 });
        }
    }
    for (label, mut text) in &mut labels {
        **text = match label.0 {
            Control::Bot => if s.is_playing() { "⏸" } else { "▶" }.into(),
            Control::Speed => "›".repeat(s.speed + 1),
            _ => continue,
        };
    }
    for mut fill in &mut indicators {
        *fill = BackgroundColor(
            if s.message.starts_with("Save failed:")
                || matches!(
                    s.apex.status,
                    apex::Status::RetryLimit
                        | apex::Status::InvalidSpawn
                        | apex::Status::InvalidRestoration
                        | apex::Status::NoPlan
                )
            {
                ACCENT
            } else if s.worker.is_some() {
                Color::srgb(0.82, 0.60, 0.21)
            } else if s.bot || s.apex.status == apex::Status::Complete {
                Color::srgb(0.20, 0.48, 0.38)
            } else {
                MUTED
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_SAVE: AtomicU64 = AtomicU64::new(0);
    struct SaveGuard(PathBuf);
    impl Drop for SaveGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
            let _ = std::fs::remove_file(self.0.with_extension("tmp"));
            let _ = std::fs::remove_file(self.0.with_extension("clock.json"));
            let _ = std::fs::remove_file(self.0.with_extension("clock.tmp"));
            let _ = std::fs::remove_file(self.0.with_extension("clock-events.jsonl"));
            let _ = std::fs::remove_file(self.0.with_extension("performance.json"));
            let _ = std::fs::remove_file(self.0.with_extension("performance.tmp"));
        }
    }
    fn fixture() -> (Session, SaveGuard) {
        let path = std::env::temp_dir().join(format!(
            "snake2048-controls-{}-{}.json",
            std::process::id(),
            NEXT_SAVE.fetch_add(1, Ordering::Relaxed)
        ));
        let s = Session {
            game: Game::new(1),
            best: 0,
            seed: 1,
            bot: false,
            step: false,
            reroll: true,
            speed: 1,
            elapsed: 0.0,
            clock: default(),

            apex: apex::Controller::until_game_over(),

            worker: None,
            deferred: None,
            performance: default(),
            presentation: default(),
            revision: 0,
            message: String::new(),
            save_path: path.clone(),
            last_saved: None,
        };
        (s, SaveGuard(path))
    }
    fn advance(s: &mut Session) {
        let job = s.job();
        s.step = false;
        assert!(s.accept_result(job.run()));
    }
    #[test]
    fn turbo_dispatches_the_next_batch_in_the_same_update() {
        let (mut session, _save) = fixture();
        session.speed = 3;
        session.control(Control::Bot);
        let result = session.job().run();
        let expected = result.game.moves;
        let (tx, rx) = mpsc::channel();
        tx.send(result).unwrap();
        session.worker = Some(Mutex::new(rx));
        let mut app = App::new();
        app.insert_resource(session)
            .insert_resource(Time::<()>::default())
            .add_systems(Update, bot_tick);
        app.update();
        let session = app.world().resource::<Session>();
        assert_eq!(session.game.moves, expected);
        assert!(
            session.bot && session.worker.is_some(),
            "Turbo must not wait an extra display frame"
        );
    }
    #[test]
    fn ui_shows_one_accepted_board_per_frame_without_waiting_for_a_worker_result() {
        let (mut session, _save) = fixture();
        let (frames, receiver) = mpsc::channel();
        session.presentation.attach(receiver);
        let (_busy_worker, result_receiver) = mpsc::channel();
        session.worker = Some(Mutex::new(result_receiver));
        let mut expected = Vec::new();
        let mut game = session.game.clone();
        for _ in 0..3 {
            let direction = Direction::ALL
                .into_iter()
                .find(|&d| game.board.slide(d).is_some())
                .unwrap();
            assert!(game.play(direction));
            let target = game.board.0.iter().position(|&e| e > 0).unwrap();
            let frame = bot_worker::Frame {
                board: game.board,
                score: game.score,
                moves: game.moves,
                undos: game.undos,
                masks: [0; 16],
                strategy: apex::StrategyInfo {
                    target: Some(target),
                    result: Some(1u32 << (game.board.0[target] + 1)),
                    activity: apex::StrategyActivity::BuildingPair,
                },
                direction: Some(direction),
            };
            expected.push(frame);
            frames.send(frame).unwrap();
        }
        // These frames belong to the previous, committed batch. The next
        // worker may be busy for seconds while its accepted history renders.
        session.game = game;
        let mut app = App::new();
        app.insert_resource(session)
            .insert_resource(Time::<()>::default())
            .add_systems(Update, (bot_tick, refresh, strategy_panel::refresh).chain());
        let goal = app
            .world_mut()
            .spawn((strategy_panel::GoalLabel, Text::new(""), font(18.0)))
            .id();
        let activity = app
            .world_mut()
            .spawn((strategy_panel::ActivityLabel, Text::new("")))
            .id();
        let highlights: Vec<_> = (0..16)
            .map(|i| {
                app.world_mut()
                    .spawn((strategy_panel::TargetCell(i), Outline::default()))
                    .id()
            })
            .collect();
        let tile = app
            .world_mut()
            .spawn((TileNumber(0), Text::new(""), TextColor(INK), font(36.0)))
            .id();
        let score = app
            .world_mut()
            .spawn((Stat(0), Text::new(""), font(26.0)))
            .id();
        for frame in expected {
            app.update();
            let session = app.world().resource::<Session>();
            assert_eq!(session.presentation.shown, Some(frame));
            assert_eq!(
                session.game.moves, 3,
                "rendering must not change the authoritative game"
            );
            assert!(
                session.worker.is_some(),
                "a busy planner must not block presentation"
            );
            assert_eq!(
                app.world().get::<Text>(activity).unwrap().as_str(),
                "Building pair"
            );
            let target = frame.strategy.target.unwrap();
            let value = frame.board.values()[target];
            assert_eq!(
                app.world().get::<Text>(goal).unwrap().as_str(),
                format!("{value} + {value} → {}", value * 2)
            );
            for (i, &entity) in highlights.iter().enumerate() {
                assert_eq!(
                    app.world().get::<Outline>(entity).unwrap().color,
                    if i == target { ACCENT } else { Color::NONE }
                );
            }
            let value = frame.board.values()[0];
            let label = if value == 0 {
                String::new()
            } else {
                value.to_string()
            };
            assert_eq!(app.world().get::<Text>(tile).unwrap().as_str(), label);
            assert_eq!(
                app.world().get::<Text>(score).unwrap().as_str(),
                frame.score.to_string()
            );
        }
    }

    #[test]
    fn clock_runs_until_the_last_visible_turn_and_persists_that_finish_time() {
        let (mut session, _save) = fixture();
        session.bot = true;
        session.speed = 3;
        session.clock.resume();
        let (tx, rx) = mpsc::channel();
        session.presentation.attach(rx);
        let mut game = session.game.clone();
        for n in 0..3 {
            let d = Direction::ALL
                .into_iter()
                .find(|&d| game.board.slide(d).is_some())
                .unwrap();
            assert!(game.play(d));
            let mut visible_board = game.board;
            visible_board.0[0] = if n == 2 { 11 } else { 10 };
            tx.send(bot_worker::Frame {
                board: visible_board,
                score: game.score,
                moves: game.moves,
                undos: game.undos,
                masks: [0; 16],
                strategy: Default::default(),
                direction: Some(d),
            })
            .unwrap();
        }
        assert!(session.accept_result(BotResult {
            stats: default(),
            revision: session.revision,
            apex: apex::Controller::until_game_over(),
            action: Action::Stop,
            game
        }));
        assert!(!session.bot);
        assert!(
            session.clock.is_running(),
            "solver completion must not freeze queued playback time"
        );
        session
            .clock
            .elapse_running_for_test(std::time::Duration::from_secs(365));
        let mut app = App::new();
        app.insert_resource(session)
            .insert_resource(Time::<()>::default())
            .add_message::<bevy::window::WindowCloseRequested>()
            .add_systems(Update, (bot_tick, game_clock::tick, refresh).chain());
        let timer = app.world_mut().spawn((GameTimer, Text::new(""))).id();
        let button = app
            .world_mut()
            .spawn((ButtonLabel(Control::Bot), Text::new("")))
            .id();
        for n in 1..=3 {
            app.update();
            let session = app.world().resource::<Session>();
            assert_eq!(session.presentation.shown.unwrap().moves, n);
            assert_eq!(session.clock.is_running(), n < 3);
            assert_eq!(session.is_playing(), n < 3);
            assert_eq!(
                session.clock.metadata()["milestones"]
                    .as_array()
                    .unwrap()
                    .len(),
                usize::from(n == 3)
            );
            assert_eq!(
                app.world().get::<Text>(button).unwrap().as_str(),
                if n < 3 { "⏸" } else { "▶" }
            );
            assert_eq!(app.world().get::<Text>(timer).unwrap().as_str(), "06:05");
        }
        let session = app.world().resource::<Session>();
        let saved: (f64, snake2048_core::Board, u64, u32, u32) = serde_json::from_slice(
            &std::fs::read(session.save_path.with_extension("clock.json")).unwrap(),
        )
        .unwrap();
        assert!((saved.0 - session.clock.total().as_secs_f64()).abs() < 0.000001);
        assert_eq!(saved.1, session.game.board);
        assert!(
            saved.0 >= 365.0,
            "a six-minute gap between frames must not disappear"
        );
        let events: Vec<serde_json::Value> =
            std::fs::read_to_string(session.save_path.with_extension("clock-events.jsonl"))
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
        let names: Vec<_> = events
            .iter()
            .map(|e| e["timing"]["event"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["resume", "solver_finished", "visible_finished"]);
        assert!(!app.world().get::<Text>(timer).unwrap().is_empty());
        let stopped = session.clock.total();
        app.update();
        assert_eq!(app.world().resource::<Session>().clock.total(), stopped);
    }

    #[test]
    fn ideal_finish_waits_for_visible_frame_persists_and_resets_for_new_game() {
        let (mut session, _guard) = fixture();
        let ideal = snake2048_core::Board([2, 3, 4, 5, 9, 8, 7, 6, 10, 11, 12, 13, 17, 16, 15, 14]);
        let mut before = ideal;
        before.0[0] = 1;
        session.clock.resume();
        session
            .clock
            .elapse_running_for_test(std::time::Duration::from_secs(65));
        let (tx, rx) = mpsc::channel();
        session.presentation.attach(rx);
        for (n, board) in [before, ideal].into_iter().enumerate() {
            tx.send(bot_worker::Frame {
                board,
                moves: n as u32 + 1,
                score: 0,
                undos: 0,
                masks: [0; 16],
                strategy: Default::default(),
                direction: None,
            })
            .unwrap();
        }
        let mut game = session.game.clone();
        game.board = ideal;
        game.moves = 2;
        session.accept_result(BotResult {
            stats: default(),
            revision: session.revision,
            apex: apex::Controller::until_game_over(),
            action: Action::Stop,
            game,
        });
        assert!(session.clock.metadata()["snake_finished_seconds"].is_null());
        let mut app = App::new();
        app.insert_resource(session)
            .insert_resource(Time::<()>::default())
            .add_message::<bevy::window::WindowCloseRequested>()
            .add_systems(Update, (bot_tick, game_clock::tick).chain());
        app.update();
        assert!(
            app.world().resource::<Session>().clock.metadata()["snake_finished_seconds"].is_null()
        );
        app.update();
        let mut session = app.world_mut().resource_mut::<Session>();
        let finish = session.clock.metadata()["snake_finished_seconds"]
            .as_f64()
            .unwrap();
        assert!((65.0..66.0).contains(&finish));
        assert!(!session.clock.is_running());
        let restored = game_clock::GameClock::load(&session.save_path, &session.game);
        assert_eq!(restored.metadata(), session.clock.metadata());
        // Old completed saves have no historical finish timestamp to infer.
        std::fs::write(
            &session.save_path,
            serde_json::to_vec(&(&session.game, session.best)).unwrap(),
        )
        .unwrap();
        let mut legacy = game_clock::GameClock::load(&session.save_path, &session.game);
        legacy.resume();
        legacy.observe(ideal);
        assert!(legacy.metadata()["snake_finished_seconds"].is_null());
        session.control(Control::New);
        assert!(session.clock.metadata()["snake_finished_seconds"].is_null());
        assert!(session.clock.milestone_text().1.ends_with("--:--"));
    }

    #[test]
    fn explicit_pause_cancels_playback_and_stops_the_clock_immediately() {
        let (mut session, _save) = fixture();
        session.clock.resume();
        session.clock.finish_after_presentation();
        let (tx, rx) = mpsc::channel();
        session.presentation.attach(rx);
        tx.send(bot_worker::Frame {
            board: session.game.board,
            score: 0,
            moves: 1,
            undos: 0,
            masks: [0; 16],
            strategy: Default::default(),
            direction: None,
        })
        .unwrap();
        assert!(
            session.is_playing(),
            "queued playback must still offer Pause"
        );
        session.control(Control::Bot);
        assert!(!session.clock.is_running());
        assert!(
            !session.bot,
            "clicking Pause during playback must not restart the bot"
        );
        assert!(!session.presentation.has_pending());
        session.clock.resume();
        assert!(session.clock.is_running());
    }

    #[test]
    fn turbo_throttles_disk_writes_and_pause_flushes_the_latest_game() {
        let (mut session, _save) = fixture();
        session.bot = true;
        session.speed = 3;
        session.save();
        let old_save = std::fs::read(&session.save_path).unwrap();
        let mut next = session.game.clone();
        let direction = Direction::ALL
            .into_iter()
            .find(|&d| next.board.slide(d).is_some())
            .unwrap();
        assert!(next.play(direction));
        let result = BotResult {
            stats: default(),
            revision: session.revision,
            apex: apex::Controller::until_game_over(),
            action: Action::Move(direction),
            game: next,
        };
        assert!(session.accept_result(result));
        assert_eq!(
            std::fs::read(&session.save_path).unwrap(),
            old_save,
            "rapid Turbo results should not each rewrite history"
        );
        assert_eq!(session.game.moves, 1);
        session.pause();
        let (saved, _): (Game, u64) =
            serde_json::from_slice(&std::fs::read(&session.save_path).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_string(&saved).unwrap(),
            serde_json::to_string(&session.game).unwrap()
        );
        assert_eq!(saved.moves, 1);
    }
    #[test]
    fn idle_worker_polling_does_not_rebuild_the_interface_every_frame() {
        #[derive(Resource, Default)]
        struct Changes(Vec<bool>);
        fn record(session: Res<Session>, mut changes: ResMut<Changes>) {
            changes.0.push(session.is_changed());
        }
        let (mut session, _save) = fixture();
        session.clock.resume();
        let mut app = App::new();
        app.insert_resource(session)
            .insert_resource(Time::<()>::default())
            .init_resource::<Changes>()
            .add_message::<bevy::window::WindowCloseRequested>()
            .add_systems(Update, (bot_tick, game_clock::tick, record).chain());
        app.update();
        app.update();
        assert_eq!(app.world().resource::<Changes>().0, vec![true, false]);
    }
    #[test]
    fn timer_survives_reload_and_undo_but_resets_for_a_new_game() {
        let (mut session, _guard) = fixture();
        session.save();
        // Explicitly exercise migration from the original sidecar-only save.
        std::fs::write(
            &session.save_path,
            serde_json::to_vec(&(&session.game, session.best)).unwrap(),
        )
        .unwrap();
        let bytes = serde_json::to_vec(&(
            65.0,
            session.game.board,
            session.game.score,
            session.game.moves,
            session.game.undos,
        ))
        .unwrap();
        std::fs::write(session.save_path.with_extension("clock.json"), bytes).unwrap();
        session.clock = game_clock::GameClock::load(&session.save_path, &session.game);
        assert_eq!(session.clock.total().as_secs(), 65);
        let control = Direction::ALL
            .into_iter()
            .find(|&d| session.game.board.slide(d).is_some())
            .map(|d| match d {
                Direction::Up => Control::Up,
                Direction::Down => Control::Down,
                Direction::Left => Control::Left,
                Direction::Right => Control::Right,
            })
            .unwrap();
        session.control(control);
        session.control(Control::Undo);
        assert_eq!(session.clock.total().as_secs(), 65);
        let restored = game_clock::GameClock::load(&session.save_path, &session.game);
        assert_eq!(restored.total().as_secs(), 65);
        let legacy_save: (Game, u64) =
            serde_json::from_slice(&std::fs::read(&session.save_path).unwrap()).unwrap();
        assert_eq!(legacy_save.0.board, session.game.board);
        session.game = Game::new(731);
        assert_eq!(
            game_clock::GameClock::load(&session.save_path, &session.game)
                .total()
                .as_secs(),
            0
        );
        session.control(Control::New);
        assert_eq!(session.clock.total().as_secs(), 0);
        assert_eq!(
            game_clock::GameClock::load(&session.save_path, &session.game)
                .total()
                .as_secs(),
            0
        );
    }

    #[test]
    fn milestones_persist_atomically_and_legacy_saves_do_not_invent_arrivals() {
        let (mut s, _guard) = fixture();
        s.clock.resume();
        s.clock
            .elapse_running_for_test(std::time::Duration::from_secs(125));
        let mut board = s.game.board;
        board.0[0] = 11;
        assert!(s.clock.observe(board));
        s.clock.pause();
        s.save();
        let restored = game_clock::GameClock::load(&s.save_path, &s.game);
        assert_eq!(restored.metadata(), s.clock.metadata());
        assert!(restored.milestone_text().1.starts_with("02:05"));
        s.game.board = board;
        std::fs::write(
            &s.save_path,
            serde_json::to_vec(&(&s.game, s.best)).unwrap(),
        )
        .unwrap();
        let mut legacy = game_clock::GameClock::load(&s.save_path, &s.game);
        legacy.resume();
        assert!(!legacy.observe(board));
        assert!(legacy.milestone_text().1.starts_with("--:--"));
        board.0[0] = 12;
        assert!(legacy.observe(board));
        assert!(legacy.milestone_text().1.starts_with("--:--\n00:00"));
    }

    #[test]
    fn atomic_game_clock_survives_stale_or_missing_sidecar_and_stays_legacy_readable() {
        let (mut session, _guard) = fixture();
        session.clock.resume();
        session
            .clock
            .elapse_running_for_test(std::time::Duration::from_secs(365));
        session.clock.pause();
        session.save();
        let expected = session.clock.total();
        let old = serde_json::to_vec(&(
            10.0,
            session.game.board,
            session.game.score,
            session.game.moves,
            session.game.undos,
        ))
        .unwrap();
        std::fs::write(session.save_path.with_extension("clock.json"), old).unwrap();
        assert_eq!(
            game_clock::GameClock::load(&session.save_path, &session.game).total(),
            expected
        );
        std::fs::remove_file(session.save_path.with_extension("clock.json")).unwrap();
        assert_eq!(
            game_clock::GameClock::load(&session.save_path, &session.game).total(),
            expected
        );
        let (legacy, best): (Game, u64) =
            serde_json::from_slice(&std::fs::read(&session.save_path).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(legacy).unwrap(),
            serde_json::to_value(&session.game).unwrap()
        );
        assert_eq!(best, session.best);
        assert_eq!(
            game_clock::GameClock::load(&session.save_path, &Game::new(731)).total(),
            std::time::Duration::ZERO
        );
    }

    #[test]
    fn all_four_speeds_advance_repeated_batches_instead_of_reaccepting_the_same_turn() {
        for speed in 0..4 {
            let (mut s, _save) = fixture();
            s.speed = speed;
            s.control(Control::Bot);
            for _ in 0..3 {
                let before = s.game.moves;
                s.elapsed = SPEED_DELAYS[speed];
                assert!(s.ready_to_dispatch());
                advance(&mut s);
                assert!(
                    s.game.moves > before,
                    "{} batch stalled",
                    SPEED_NAMES[speed]
                );
                if speed < 3 {
                    assert_eq!(s.game.moves, before + 1);
                }
                assert!(s.bot);
            }
        }
    }
    #[test]
    fn step_is_immediate_exactly_one_new_turn_and_stays_paused() {
        let (mut s, _save) = fixture();
        s.speed = 0;
        for expected in 1..=3 {
            s.control(Control::Step);
            assert!(s.ready_to_dispatch());
            advance(&mut s);
            assert_eq!(s.game.moves, expected);
            assert!(!s.bot && !s.step && !s.ready_to_dispatch());
            assert!(s.message.starts_with("Step complete."));
        }
    }
    #[test]
    fn step_cancels_running_work_and_does_not_resume_continuous_play() {
        let (mut s, _save) = fixture();
        s.control(Control::Bot);
        let old = s.job().run();
        s.control(Control::Step);
        assert!(!s.accept_result(old));
        assert_eq!(s.game.moves, 0);
        advance(&mut s);
        assert_eq!(s.game.moves, 1);
        assert!(!s.bot && !s.step);
    }
    #[test]
    fn pause_rejects_inflight_results_and_start_resumes_progress() {
        let (mut s, _save) = fixture();
        s.control(Control::Bot);
        advance(&mut s);
        let committed = serde_json::to_string(&s.game).unwrap();
        let old = s.job().run();
        s.control(Control::Bot);
        assert!(!s.bot);
        assert!(!s.accept_result(old));
        assert_eq!(serde_json::to_string(&s.game).unwrap(), committed);
        s.control(Control::Bot);
        advance(&mut s);
        assert_eq!(s.game.moves, 2);
    }
    #[test]
    fn cancelling_controls_prevent_old_workers_from_overwriting_the_game() {
        for control in [Control::New, Control::Undo, Control::Reroll, Control::Left] {
            let (mut s, _save) = fixture();
            s.control(Control::Step);
            advance(&mut s);
            s.control(Control::Bot);
            let old = s.job().run();
            s.control(control);
            let committed = serde_json::to_string(&s.game).unwrap();
            assert!(!s.bot && !s.step);
            assert!(!s.accept_result(old));
            assert_eq!(serde_json::to_string(&s.game).unwrap(), committed);
        }
    }
    #[test]
    fn undo_restores_board_score_and_move_count_and_save_keeps_history() {
        let (mut s, _save) = fixture();
        let before = s.game.board;
        s.control(Control::Left);
        assert_eq!(s.game.moves, 1);
        assert!(s.game.can_undo());
        let earned = s.game.score;
        s.control(Control::Undo);
        assert_eq!(s.game.board, before);
        assert_eq!(s.game.score, 0);
        assert_eq!(s.game.moves, 0);
        assert_eq!(s.game.undos, 1);
        assert!(!s.game.can_undo());
        assert!(s.best >= earned && !s.bot);
        let (saved, best): (Game, u64) =
            serde_json::from_slice(&std::fs::read(&s.save_path).unwrap()).unwrap();
        assert!(saved.validate());
        assert_eq!(saved.board, before);
        assert_eq!((saved.moves, saved.undos), (0, 1));
        assert_eq!(best, s.best);
        s.control(Control::Undo);
        assert_eq!(s.game.undos, 1);
        assert_eq!(s.message, "No move to undo.");
    }
    #[test]
    fn new_clears_game_and_history_keeps_best_and_stays_paused() {
        let (mut s, _save) = fixture();
        s.control(Control::Step);
        advance(&mut s);
        let best = s.best;
        s.control(Control::New);
        assert_eq!((s.game.score, s.game.moves, s.game.undos), (0, 0, 0));
        assert_eq!(s.game.board.empty_count(), 14);
        assert!(!s.game.can_undo());
        assert_eq!(s.best, best);
        assert!(!s.bot && !s.step);
    }
    #[test]
    fn undo_toggle_pauses_and_off_never_sends_automatic_undo() {
        let (mut s, _save) = fixture();
        s.bot = true;
        s.control(Control::Reroll);
        assert!(!s.reroll && !s.bot);
        s.control(Control::Bot);
        for _ in 0..8 {
            if !s.bot {
                break;
            }
            advance(&mut s);
        }
        assert_eq!(s.game.undos, 0);
        assert!(s.game.moves > 0);
        if !s.bot {
            assert_eq!(s.apex.status, apex::Status::UndoDisabled);
        }
        s.control(Control::Reroll);
        assert!(s.reroll && !s.bot);
    }
    #[test]
    fn speed_cycle_does_not_modify_the_game_and_step_bypasses_the_delay() {
        let (mut s, _save) = fixture();
        let before = s.game.board;
        for expected in [2, 3, 0, 1] {
            s.control(Control::Speed);
            assert_eq!(s.speed, expected);
        }
        assert_eq!(s.game.board, before);
        assert_eq!(s.game.moves, 0);
        for (speed, &delay) in SPEED_DELAYS.iter().enumerate() {
            s.speed = speed;
            s.bot = true;
            s.step = false;
            s.elapsed = 0.0;
            assert_eq!(s.ready_to_dispatch(), speed == 3);
            s.elapsed = delay;
            assert!(s.ready_to_dispatch());
            s.control(Control::Step);
            s.elapsed = 0.0;
            assert!(s.ready_to_dispatch());
        }
    }
    #[test]
    fn failed_worker_stops_instead_of_leaving_start_stuck_forever() {
        let (mut s, _save) = fixture();
        let (tx, rx) = mpsc::channel();
        drop(tx);
        s.bot = true;
        s.worker = Some(Mutex::new(rx));
        assert!(s.poll_worker());
        assert!(!s.bot && s.worker.is_none());
        assert!(s.message.contains("worker failed"));
    }
    #[test]
    fn alt_space_opens_the_native_menu_without_starting_or_pausing_the_bot() {
        for (playing, released) in [(false, false), (true, false), (false, true), (true, true)] {
            let (mut session, _save) = fixture();
            session.bot = playing;
            let mut app = App::new();
            app.insert_resource(session)
                .insert_resource(ButtonInput::<KeyCode>::default())
                .add_observer(activate_control)
                .add_systems(Update, keyboard);
            let button = app.world_mut().spawn(Control::Speed).id();
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::AltLeft);
            keys.press(KeyCode::Space);
            if released {
                keys.release(KeyCode::Space);
                keys.release(KeyCode::AltLeft);
            }
            app.world_mut().trigger(Activate { entity: button });
            app.update();
            let session = app.world().resource::<Session>();
            assert_eq!(session.bot, playing);
            assert_eq!(session.game.moves, 0);
            assert_eq!(session.speed, 1);
        }
    }

    #[test]
    fn space_toggles_once_even_when_a_button_also_emits_activate() {
        for focused in [Control::Bot, Control::Speed] {
            let (s, _save) = fixture();
            let mut app = App::new();
            app.insert_resource(s)
                .insert_resource(ButtonInput::<KeyCode>::default())
                .add_observer(activate_control)
                .add_systems(Update, keyboard);
            let button = app.world_mut().spawn(focused).id();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Space);
            app.world_mut().trigger(Activate { entity: button });
            app.update();
            let s = app.world().resource::<Session>();
            assert!(s.bot);
            assert_eq!(s.speed, 1);
        }
    }
    #[test]
    fn arrows_and_wasd_each_make_one_manual_move_and_pause() {
        for (key, direction) in [
            (KeyCode::ArrowUp, Direction::Up),
            (KeyCode::KeyW, Direction::Up),
            (KeyCode::ArrowDown, Direction::Down),
            (KeyCode::KeyS, Direction::Down),
            (KeyCode::ArrowLeft, Direction::Left),
            (KeyCode::KeyA, Direction::Left),
            (KeyCode::ArrowRight, Direction::Right),
            (KeyCode::KeyD, Direction::Right),
            (KeyCode::Numpad8, Direction::Up),
            (KeyCode::Numpad2, Direction::Down),
            (KeyCode::Numpad4, Direction::Left),
            (KeyCode::Numpad6, Direction::Right),
        ] {
            let (mut s, _save) = fixture();
            s.game.board = snake2048_core::Board([0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            s.bot = true;
            let slid = s.game.board.slide(direction).unwrap().0;
            let mut app = App::new();
            app.insert_resource(s)
                .insert_resource(ButtonInput::<KeyCode>::default())
                .add_systems(Update, keyboard);
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
            let s = app.world().resource::<Session>();
            assert!(!s.bot);
            assert!(s.game.moves >= 1);
            assert!(s.game.board.is_spawn_of(slid));
            assert!(s.message.contains("manual move"));
        }
    }
    #[test]
    fn b_u_backspace_r_and_widget_activate_route_to_the_expected_control() {
        let (s, _save) = fixture();
        let mut app = App::new();
        app.insert_resource(s)
            .insert_resource(ButtonInput::<KeyCode>::default())
            .add_observer(activate_control)
            .add_systems(Update, keyboard);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyB);
        app.update();
        {
            let mut s = app.world_mut().resource_mut::<Session>();
            assert!(s.step && !s.bot);
            advance(&mut s);
            assert_eq!(s.game.moves, 1);
        }
        for key in [KeyCode::KeyU, KeyCode::Backspace] {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
            assert_eq!(app.world().resource::<Session>().game.moves, 0);
            if key == KeyCode::KeyU {
                let mut s = app.world_mut().resource_mut::<Session>();
                s.control(Control::Step);
                advance(&mut s);
            }
        }
        let button = app.world_mut().spawn(Control::Speed).id();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut().trigger(Activate { entity: button });
        assert_eq!(app.world().resource::<Session>().speed, 2);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyR);
        app.update();
        let s = app.world().resource::<Session>();
        assert_eq!((s.game.moves, s.game.undos), (0, 0));
        assert!(!s.bot);
    }
    #[test]
    fn high_tiles_continue_and_terminal_game_stops_in_every_speed() {
        for speed in 0..4 {
            let (mut s, _save) = fixture();
            s.speed = speed;
            s.game.board = snake2048_core::Board([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 17, 2, 0, 0]);
            s.control(Control::Bot);
            advance(&mut s);
            assert!(s.bot);
            assert!(s.game.moves >= 1);
            s.pause();
            s.apex.reset();
            s.game = Game::new(1);
            s.game.board = snake2048_core::Board(std::array::from_fn(|i| i as u8 + 2));
            s.control(Control::Bot);
            advance(&mut s);
            assert!(!s.bot);
            assert_eq!(s.apex.status, apex::Status::GameOver);
        }
    }
}
