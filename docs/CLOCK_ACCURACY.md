# Playback control and clock accuracy

The Pause label previously reflected `Session::bot`, which becomes false when computation stops. The displayed board could still be draining accepted moves. The button now reflects calculation **or** active final playback. It remains Pause through the final queued frame, then becomes Play. Clicking it during final playback immediately pauses/cancels playback instead of restarting a completed solver.

The clock still uses `std::time::Instant` elapsed time, independently of frame count and Bevy delta-time clamping. Its deferred stop follows the final visible frame. A regression test simulates a six-minute gap between rendered updates and checks that the displayed/saved duration retains all 365 seconds, the button remains Pause until the final frame, and both freeze/change together on completion.

## Observed last game

The saved game is ideal, with score 3,850,400 and 110,627 accepted moves. The clock sidecar records 2587.328 seconds (43:07); worker batches total 2478.746 seconds (41:18.746). Two `Snake2048.exe` processes were observed. The latest process was created at 10:59:21 and the final clock file was written at 11:42:42, approximately 43:20 later. That leaves roughly 13 seconds before the recorded active game time; it does not substantiate a five-to-ten-minute loss.

Process creation is not an exact game-start event and prior loaded time/pauses cannot be reconstructed from the old sidecar alone. No historical duration was guessed or rewritten. Multiple instances normally use the same default save path, which also makes retrospective attribution ambiguous.

## Independent event evidence for subsequent games

The clock now appends a small local `save.clock-events.jsonl` journal when pending events are saved. It records resume, solver finish, visible finish, manual pause and active-window close with UTC milliseconds, elapsed seconds and process ID. The attached Game fields are the **save checkpoint**, not a claim that the board existed at every earlier timestamp. Separate process IDs make concurrent instance events distinguishable. The existing clock sidecar format remains compatible.

Events are emitted only on timing transitions and flushed during existing saves; there is no per-frame event log or change to the solver, RNG, Turbo batching or move presentation order. Previously completed games have no historical events to backfill.

## Atomic clock persistence

Game saves now embed a versioned `session_clock` property inside the Game object, in the same atomic replacement as the board, RNG and history. A stale or missing separate clock file can no longer reset a newer embedded duration. The old `[Game, best]` shape stays readable by legacy Game deserializers; old files without embedded timing still load their matching sidecar. A regression test verifies missing/stale sidecar recovery and exact legacy Game/RNG/history compatibility. No duration was added to an old game by estimation.

## Validation and installed build

All 29 desktop release tests pass; Clippy with warnings denied and formatting checks pass. The controller's 36 core Rust source files and desktop worker remain byte-identical to the validated release.

In an isolated native Turbo continuation from accepted move 109120, the solver finished at 7.480 seconds. At displayed 00:12, the board was still incomplete (score 3,842,700 versus final 3,848,428), the button still showed Pause and the clock continued. The ideal board appeared at 17.278 seconds and the button changed to Play. Independent UTC event difference was 17.278 seconds versus monotonic active duration 17.2780317 seconds (difference under 0.001 second). The clock then remained frozen, including after closing only the test window. The embedded duration and sidecar agree exactly. Final Game/RNG/Undo history matches the existing reference exactly. This is a continuation timing check, not a new full-game speed benchmark.

Both distributed executables were updated to SHA-256 `BC2411A8D3593DD02398DD0CE17DA39A575AA55733EF06E5799CAFD675E5E2B7`. Existing app processes were left running; relaunch is needed to use the new build. The user's actual save hash was identical immediately before and after installing. The fullscreen shortcut was preserved. See [machine-readable results](clock-accuracy-results.json).
