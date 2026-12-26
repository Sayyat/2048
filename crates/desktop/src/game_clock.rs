use super::*;
use std::time::{Duration, Instant};

struct ClockEvent {
    event: &'static str,
    unix_millis: u128,
    elapsed_seconds: f64,
    process_id: u32,
}

#[derive(Default)]
pub(super) struct GameClock {
    accumulated: Duration,
    started: Option<Instant>,
    saved_second: u64,
    stop_after_presentation: bool,
    events: Vec<ClockEvent>,
    highest_seen: u8,
    snake_finished: Option<Duration>,
    snake_seen: bool,
    milestones: std::collections::BTreeMap<u8, Duration>,
}

impl GameClock {
    pub(super) fn load(path: &std::path::Path, game: &Game) -> Self {
        let embedded = std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<(serde_json::Value, u64)>(&bytes).ok())
            .and_then(|(value, _)| {
                let board =
                    serde_json::from_value::<snake2048_core::Board>(value.get("board")?.clone())
                        .ok()?;
                if board != game.board
                    || value.get("score")?.as_u64()? != game.score
                    || value.get("moves")?.as_u64()? != u64::from(game.moves)
                    || value.get("undos")?.as_u64()? != u64::from(game.undos)
                {
                    return None;
                }
                let clock = value.get("session_clock")?;
                if clock.get("version")?.as_u64()? != 1 {
                    return None;
                }
                let elapsed =
                    Duration::try_from_secs_f64(clock.get("elapsed_seconds")?.as_f64()?).ok()?;
                Some((elapsed, clock.clone()))
            });
        let saved = std::fs::read(path.with_extension("clock.json"))
            .ok()
            .and_then(|bytes| {
                serde_json::from_slice::<(f64, snake2048_core::Board, u64, u32, u32)>(&bytes).ok()
            });
        let legacy = saved
            .filter(|(_, board, score, moves, undos)| {
                (*board, *score, *moves, *undos) == (game.board, game.score, game.moves, game.undos)
            })
            .and_then(|(seconds, ..)| Duration::try_from_secs_f64(seconds).ok());
        // The clock embedded in the same atomic save is authoritative.
        // A missing/stale sidecar must not silently discard elapsed minutes.
        let accumulated = embedded
            .as_ref()
            .map(|(elapsed, _)| *elapsed)
            .or(legacy)
            .unwrap_or_default();
        // Old saves contain no historical arrival times. Start observing from
        // their current maximum rather than inventing earlier timestamps.
        let highest_seen = embedded
            .as_ref()
            .and_then(|(_, value)| value.get("highest_seen")?.as_u64())
            .and_then(|v| u8::try_from(v).ok())
            .filter(|&v| v <= 31)
            .unwrap_or_else(|| game.board.0.into_iter().max().unwrap_or(0));
        let milestones = embedded
            .as_ref()
            .and_then(|(_, value)| value.get("milestones")?.as_array())
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let exponent = u8::try_from(entry.get(0)?.as_u64()?).ok()?;
                let duration = Duration::try_from_secs_f64(entry.get(1)?.as_f64()?).ok()?;
                (exponent >= 11 && exponent <= highest_seen && duration <= accumulated)
                    .then_some((exponent, duration))
            })
            .collect();
        let snake_finished = embedded
            .as_ref()
            .and_then(|(_, value)| value.get("snake_finished_seconds")?.as_f64())
            .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
            .filter(|duration| *duration <= accumulated);
        let snake_seen = snake_finished.is_some()
            || embedded
                .as_ref()
                .and_then(|(_, value)| value.get("snake_seen")?.as_bool())
                .unwrap_or_else(|| ideal_snake(game.board));
        Self {
            accumulated,
            started: None,
            saved_second: accumulated.as_secs(),
            stop_after_presentation: false,
            events: Vec::new(),
            highest_seen,
            snake_finished,
            snake_seen,
            milestones,
        }
    }
    pub(super) fn metadata(&self) -> serde_json::Value {
        serde_json::json!({"version":1,"elapsed_seconds":self.total().as_secs_f64(),
            "highest_seen":self.highest_seen,
            "snake_finished_seconds":self.snake_finished.map(|time| time.as_secs_f64()),
            "snake_seen":self.snake_seen,
            "milestones":self.milestones.iter().map(|(&exponent, duration)|
                (exponent, duration.as_secs_f64())).collect::<Vec<_>>()})
    }
    pub(super) fn observe(&mut self, board: snake2048_core::Board) -> bool {
        if !self.is_running() {
            return false;
        }
        let highest = board.0.into_iter().max().unwrap_or(0).min(31);
        let elapsed = self.total();
        let mut added = false;
        for exponent in (self.highest_seen.saturating_add(1).max(11))..=highest {
            self.milestones.entry(exponent).or_insert(elapsed);
            added = true;
        }
        if !self.snake_seen && ideal_snake(board) {
            self.snake_finished = Some(elapsed);
            self.snake_seen = true;
            added = true;
        }
        self.highest_seen = self.highest_seen.max(highest);
        added
    }
    pub(super) fn milestone_text(&self) -> (String, String) {
        let exponents = 11..=self.highest_seen.max(17);
        let mut tiles = exponents
            .clone()
            .map(|e| (1u64 << e).to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let mut times = exponents
            .map(|e| {
                self.milestones
                    .get(&e)
                    .map_or_else(|| "--:--".into(), |t| display_time(t.as_secs()))
            })
            .collect::<Vec<_>>()
            .join("\n");
        tiles.push_str("\n\nIdeal snake");
        times.push_str("\n\n");
        times.push_str(
            &self
                .snake_finished
                .map_or_else(|| "--:--".into(), |time| display_time(time.as_secs())),
        );
        (tiles, times)
    }
    pub(super) fn total(&self) -> Duration {
        self.accumulated + self.started.map_or(Duration::ZERO, |start| start.elapsed())
    }
    pub(super) fn resume(&mut self) {
        self.stop_after_presentation = false;
        if self.started.is_none() {
            self.started = Some(Instant::now());
            self.record("resume");
        }
    }
    pub(super) fn pause(&mut self) {
        self.stop("pause");
    }
    fn stop(&mut self, reason: &'static str) {
        self.stop_after_presentation = false;
        if let Some(start) = self.started.take() {
            self.accumulated += start.elapsed();
            self.record(reason);
        }
    }
    pub(super) fn finish_after_presentation(&mut self) {
        if !self.stop_after_presentation && self.started.is_some() {
            self.record("solver_finished");
        }
        self.stop_after_presentation = self.started.is_some();
    }
    pub(super) fn finishing(&self) -> bool {
        self.stop_after_presentation && self.is_running()
    }
    pub(super) fn finish_presentation(&mut self) {
        self.stop("visible_finished");
    }
    pub(super) fn is_running(&self) -> bool {
        self.started.is_some()
    }
    #[cfg(test)]
    pub(super) fn elapse_running_for_test(&mut self, duration: Duration) {
        self.started = Some(
            self.started
                .expect("running clock")
                .checked_sub(duration)
                .unwrap(),
        );
    }
    fn record(&mut self, event: &'static str) {
        self.events.push(ClockEvent {
            event,
            unix_millis: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
            elapsed_seconds: self.total().as_secs_f64(),
            process_id: std::process::id(),
        });
    }
    pub(super) fn save(&mut self, path: &std::path::Path, game: &Game) -> std::io::Result<()> {
        let duration = self.total();
        let bytes = serde_json::to_vec(&(
            duration.as_secs_f64(),
            game.board,
            game.score,
            game.moves,
            game.undos,
        ))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension("clock.tmp");
        std::fs::write(&temp, bytes)?;
        std::fs::rename(temp, path.with_extension("clock.json"))?;
        self.saved_second = duration.as_secs();
        if !self.events.is_empty() {
            use std::io::Write;
            let mut journal = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path.with_extension("clock-events.jsonl"))?;
            let mut bytes = Vec::new();
            for event in &self.events {
                let record = serde_json::json!({
                    "timing": {"event":event.event,"unix_millis":event.unix_millis,
                        "elapsed_seconds":event.elapsed_seconds,"process_id":event.process_id},
                    "saved_checkpoint": {"board":game.board,"score":game.score,
                        "moves":game.moves,"undos":game.undos}
                });
                serde_json::to_writer(&mut bytes, &record)?;
                bytes.push(b'\n');
            }
            journal.write_all(&bytes)?;
            self.events.clear();
        }
        Ok(())
    }
}

// Same full descending snake condition as the controller's finish check.
// The desktop observes displayed boards without changing solver state.
fn ideal_snake(board: snake2048_core::Board) -> bool {
    const ORDER: [usize; 16] = [12, 13, 14, 15, 11, 10, 9, 8, 4, 5, 6, 7, 3, 2, 1, 0];
    let largest = board.0[ORDER[0]];
    largest >= 16
        && ORDER
            .iter()
            .enumerate()
            .all(|(index, &cell)| board.0[cell] == largest - index as u8)
}

fn display_time(seconds: u64) -> String {
    if seconds < 3600 {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    } else {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    }
}

pub(super) fn tick(
    mut session: ResMut<Session>,
    mut labels: Query<&mut Text, With<GameTimer>>,
    mut closing: MessageReader<bevy::window::WindowCloseRequested>,
) {
    let milestone_added = {
        let session = session.bypass_change_detection();
        let visible = session
            .presentation
            .shown
            .map_or(session.game.board, |frame| frame.board);
        session.clock.observe(visible)
    };
    if milestone_added {
        session.set_changed();
    }
    if closing.read().next().is_some() {
        session.clock.stop("window_closed");
        session.save();
    } else if session.clock.stop_after_presentation && !session.presentation.has_pending() {
        // bot_tick has just displayed the final accepted frame. Persist the
        // visual completion time, rather than the earlier solver finish time.
        session.clock.finish_presentation();
        session.save();
    } else if session.clock.started.is_some()
        && session
            .clock
            .total()
            .as_secs()
            .saturating_sub(session.clock.saved_second)
            >= 15
    {
        session.save();
    }
    if milestone_added {
        session.save();
    }
    let label = display_time(session.clock.total().as_secs());
    for mut text in &mut labels {
        if text.as_str() != label {
            **text = label.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ideal_time_requires_every_snake_cell_and_keeps_the_first_finish() {
        let ideal = snake2048_core::Board([2, 3, 4, 5, 9, 8, 7, 6, 10, 11, 12, 13, 17, 16, 15, 14]);
        let mut clock = GameClock::default();
        clock.resume();
        clock.elapse_running_for_test(Duration::from_secs(3665));
        let mut incomplete = ideal;
        incomplete.0[0] = 1;
        clock.observe(incomplete);
        assert!(clock.snake_finished.is_none());
        incomplete = ideal;
        incomplete.0.swap(1, 2);
        clock.observe(incomplete);
        assert!(clock.snake_finished.is_none());
        assert!(clock.observe(ideal));
        let first = clock.snake_finished;
        assert!(clock.milestone_text().0.ends_with("Ideal snake"));
        assert!(clock.milestone_text().1.ends_with("1:01:05"));
        clock.elapse_running_for_test(Duration::from_secs(60));
        clock.observe(incomplete);
        assert!(!clock.observe(ideal));
        assert_eq!(clock.snake_finished, first);
    }

    #[test]
    fn milestones_keep_first_arrival_through_undo_and_pause_and_format_hours() {
        let mut clock = GameClock::default();
        let mut board = snake2048_core::Board::default();
        board.0[0] = 11;
        assert!(!clock.observe(board));
        clock.resume();
        clock.elapse_running_for_test(Duration::from_secs(65));
        assert!(clock.observe(board));
        let first = clock.milestones[&11];
        board.0[0] = 10;
        assert!(!clock.observe(board));
        clock.elapse_running_for_test(Duration::from_secs(3600));
        board.0[0] = 11;
        assert!(!clock.observe(board));
        assert_eq!(clock.milestones[&11], first);
        board.0[0] = 12;
        assert!(clock.observe(board));
        assert!(clock.milestone_text().1.starts_with("01:05\n1:01:05"));
        clock.pause();
        board.0[0] = 13;
        assert!(!clock.observe(board));
        assert!(GameClock::default().milestones.is_empty());
    }

    #[test]
    fn elapsed_time_pauses_resumes_and_formats_hours() {
        let mut clock = GameClock {
            started: Some(Instant::now() - Duration::from_secs(65)),
            ..default()
        };
        clock.pause();
        assert_eq!(clock.total().as_secs(), 65);
        assert_eq!(display_time(clock.total().as_secs()), "01:05");
        let paused = clock.total();
        assert_eq!(clock.total(), paused);
        clock.resume();
        clock.resume();
        clock.pause();
        assert!(clock.total() >= paused);
        assert_eq!(display_time(3600), "1:00:00");
        assert_eq!(display_time(3661), "1:01:01");
    }
}
