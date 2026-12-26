# Android desktop feature update

APK: [Snake2048Assistant.apk](../dist/android/Snake2048Assistant.apk),
**0.10.0-apex-desktop-parity / versionCode 23**. Android remains an offline
Accessibility assistant for the external Androbaby game.

## Included features

- Both ARM libraries are rebuilt from the current shared Apex source. This
  includes owned spawn continuations, tail finishing, complete route replanning,
  sealed workspace checks and search optimizations added since version 22.
  Android now inherits the controller's depth 3 / width 128 defaults instead of
  overriding depth with 6. The planner still validates each physical swipe and
  Undo; it cannot run ahead of the phone's observed game.
- The compact overlay has Start/Pause, Step, four speed levels and Bot Undo.
  Long press an icon for its name. Calibrate and Read remain available.
  Slow/Normal/Fast/Turbo add 1500/700/250/0 ms before a gesture. All speeds retain
  Android's 350 ms screenshot spacing and the existing OCR/physical checks.
- The active clock uses a monotonic clock, pauses immediately, survives
  Start/Step and service restarts, and formats hours as H:MM:SS.
- Tap the clock or Milestones to see first arrival times from 2048 onward and
  the Ideal snake footer. Opening this dialog pauses play. Reset time resets
  only the assistant's measurements. An observed full descending 16-cell snake
  is required for the finish timestamp; 131072 alone is insufficient.
- The 2/4 table shows the direction, committed merge endpoint and activity.
  The same accent marks the target in the table and over the physical board.
  This transparent outline accepts no touches. It clears before swiping,
  reading, calibration or leaving the game, and remains on a verified Step
  result. A future or mismatched board cannot supply its target metadata.

## Observation and persistence

The native response includes `observed_tiles` and `strategy_info` only after
validating the physical transition. The strategy accessor reads existing
controller state and performs no extra search. A hidden Game Over screen has
no invented board or target. The existing owned single-cell terminal spawn
check can reconstruct a complete board from its verified previous swipe.

Arrival timestamps use the monotonic time of the verified screenshot, before
native planning delay. The last Step or terminal observation freezes the clock
at that observation. Pause during planning discards the pending result using
the existing generation token. UI updates, clock changes and physical action
dispatch remain on the main thread.

Progress is stored locally in the separate `progress` SharedPreferences file,
keyed by the target package, with a version, last verified board, elapsed time,
highest seen tile, first arrivals and finish time. A paused period is excluded.
Undo preserves first arrivals. Existing games supply a baseline, so historical
times remain `--:--`. Manual play while the assistant is paused has no measured
arrival times. A changed board containing only the two initial small tiles
resets the measurements on the next Start. An identical initial board cannot
identify a new external game; Reset time handles that case. Switching an
external saved game with a different history also requires Reset time.

The assistant does not own the external game's save, RNG, score or New Game
action. Desktop fullscreen and desktop frame playback are platform-specific;
on Android, each action already waits for an actual screenshot observation.

Device validation and build results are recorded after the final build in
[android-desktop-parity-results.json](android-desktop-parity-results.json).

## Validation on OPPO CPH2371

The update was installed with `adb install -r` on Android 13. The original
calibration, target package and verification settings remained identical.
The assistant was left paused, with its Accessibility service bound.

All 268 Rust workspace tests passed (225 core, 35 desktop, 8 proof-tool tests),
as did Clippy with warnings denied, formatting, 16 Android unit tests, Android
lint and 12 host Java-to-Rust JNI checks. ARM64 and ARMv7 are included.

Device fixtures cover Step, pause/resume of the active timer, final 2-to-4
completion, terminal no-escape detection, delayed win overlay dismissal, all
four speeds, alternative 2/4 spawn acceptance and a committed delivery target.
These are isolated fixture boards, not a new full Androbaby game.

The [target preview](phone-desktop-parity-target.png) shows the native target at
row 2, column 2, the `32 + 32 → 64` endpoint, Delivering pair, and matching
outlines on the physical board and spawn table. The board overlay explicitly
disables system-bar insets so its origin matches calibration's absolute screen
coordinates. The [Milestones preview](phone-desktop-parity-milestones.png)
shows unknown historical times for a fixture that already contained 131072;
its incomplete snake does not acquire a finish time.

An additional Android instrumentation run passed its four JNI/OCR/strategy
checks, but its Accessibility lifecycle test timed out: starting the runner
left the service in Android's Crashed services set. There was no app crash
stack in the crash log. OPPO rejected secure-settings writes from adb. The
existing service was restored through its normal Settings switch and its bound
state was checked. The hardware screenshot/swipe/Stop path is covered by the
separate passing fixtures; this is not a claim that all five instrumentation
tests passed.
