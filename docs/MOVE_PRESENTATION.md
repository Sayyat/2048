# Individual move presentation in Turbo

Turbo keeps its existing 25 ms computation batches, node budgets, deferred-action reuse and controller. Each accepted turn now publishes a compact board/score/accepted-spawn-table snapshot through an unbounded in-process channel. The UI retains every snapshot and displays one committed move per application frame, including while the next batch is still busy. Rejected spawns and internal Undo retries are not displayed as accepted moves.

The solver's authoritative Game/RNG/history stays independent of the display queue. In-flight snapshots are buffered until their batch commits, so pausing or closing cannot roll back a move already displayed. New batches are dispatched immediately as before. There is no frame acknowledgment, channel-capacity wait, added sleep or minimum move delay in the worker. No core solver source was changed. Pausing, undoing, starting a new game or taking manual control cancels stale presentation and synchronizes with the authoritative game.

The current board, score and 2/4 table use the same presentation snapshot; they do not jump straight to the end of a batch. Final frames continue draining after computation finishes. When calculation exceeds monitor refresh rate, visual playback can lag behind calculation; displaying every move cannot exceed the screen's frame rate. This preserves computation throughput rather than blocking computation for each rendered frame.

## Validation

26 desktop tests pass, including:

- A still-busy worker does not prevent three accepted boards and their scores from appearing on three consecutive UI updates.
- A five-frame burst is retained and drained in order, one frame per update.
- Switching workers retains unscreened frames; cancellation discards stale frames.
- Turbo finishes an ideal tail without any renderer consuming its progress channel. Streamed and unstreamed final Game/RNG/history match exactly, and every accepted snapshot matches a direct observation-controller reference.
- Existing dispatch, deferred actions, pause/undo/new-game cancellation, step, keyboard and fullscreen behavior remain covered.

Clippy with warnings denied and formatting pass. A separate fresh-process benchmark compares the previous worker with the streamed worker on saved late-game continuations. Its measurements are suffix tests, not new full-game win-rate evidence. The core source is byte-identical to the validated reliability release.

## Worker throughput comparison

Three fresh-process repetitions per mode, alternating order, after builds/tests finished. No renderer consumes progress until the worker returns. These are saved-game suffixes, not three new full games.

| Fixture | Accepted snapshots per run | Previous worker median | Streamed worker median |
|---|---:|---:|---:|
| Recorded game at 108890 | 1244 | 8.783 s | 8.574 s |
| Winning seed 12 tail | 256 | 0.2962 s | 0.2957 s |
| Winning seed 13 tail | 256 | 0.4152 s | 0.4152 s |

All 18 suffix runs finish with the ideal 131072-to-4 snake. Every streamed accepted board matches the direct-controller reference, with contiguous move numbers and no duplicate or missing accepted turn. Final serialized Game/RNG/history is byte-identical between modes in all nine pairs. These measurements show no material worker throughput regression in the tested cases; small timing differences are not a claim of a solver speedup.

## Installed build

Both Windows release paths contain the validated build. A native isolated-save Turbo continuation also reached the ideal 131072-to-4 board; its complete final Game/RNG/history matched the existing reference exactly. Native observation confirmed board, score and spawn grid advance together, then the presentation queue reaches the final state. The user's open game was not controlled, and its save hash was unchanged across installation. [Validation and artifact hashes](move-presentation-results.json).

Clock completion now follows the final presented frame rather than the earlier solver result. Explicit Pause still stops immediately. [Clock regression fix](PLAYBACK_CLOCK.md).
