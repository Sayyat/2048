# Desktop worker performance

The completed user game contains 109,921 moves, 271,532 Undo operations, score 3,847,576 and the full ideal snake ending in 4. The reported 3 h 8 min run has no per-decision timing trace, so its longest pauses cannot be attributed to particular solver functions retrospectively.

The previous desktop host computed the next action after accepting a turn, then restored a controller snapshot and computed that action again in the next batch. It also cloned the controller on every internal action, including Undo. The new host retains the computed action and executes it once in the next batch. The action is tied to its board and invalidated by manual changes or controller reset.

Turbo now dispatches the next batch in the same UI update instead of waiting an additional frame. Idle worker polling no longer marks the entire session changed every frame. Game saves during continuous play are limited to once per second; pause, manual controls, completion and window close flush immediately. Clock snapshots also flush the matching game state. The game strategy and search budgets are unchanged.

`save.performance.json`, next to the game save, records accepted batch counts, planning call counts, reused actions, planning/worker time and the slowest observed input board. It covers the current app session, rather than reconstructing earlier elapsed time. It is flushed periodically and on pause/completion.

## Validation

The independent headless harness imports the actual desktop worker and compares it with a frozen copy of the previous worker. Processes run sequentially, without compilation competing for CPU. The new worker is also compared byte for byte with an uninterrupted controller, including RNG state and Undo history. Three seeded ideal-finish fixtures verify the full snake, including the required 64.

Results: [desktop-worker-performance.json](desktop-worker-performance.json). The suite includes three 256-turn prefixes in step and Turbo modes and a heavier 1000-turn prefix. These are targeted timing and correctness tests, not new full-game runtime measurements.

For two exactly matching Turbo outcomes, measured time fell from 19.013 to 13.085 seconds and from 18.223 to 10.882 seconds (31% and 40% less elapsed time). The heavier prefix fell from 136.174 to 118.109 seconds, but followed a different valid seeded path. Its longest individual planning call remained about 15.15 seconds, so this update does not eliminate all long solver pauses.

All seven new-worker/direct-controller comparisons passed with identical serialized game/RNG/Undo history; all six legacy/new finish checks reached the ideal snake. Twenty desktop tests, Clippy and formatting passed. In an isolated native UI test, 354 moves and 849 Undo operations completed in 82 batches, reusing 81 computed actions; pause flushed matching game, clock and performance snapshots. This UI fixture is a functional check, not a full-game timing comparison.

Legacy outcomes can depend on batch boundaries because discarded planning still warms shared memo tables. Some legacy/new seeded prefixes therefore take different valid paths. The JSON explicitly records exact legacy equality where checked; new-worker results must always match the uninterrupted controller. Timing comparisons with different paths are throughput observations, not estimates for an identical full-game trace.

Reproduction uses `.tools/desktop-perf/Cargo.toml` and `scripts/benchmark-desktop-worker.mjs`; raw timings and end-game states are kept in `.tools/desktop-perf/results`.
