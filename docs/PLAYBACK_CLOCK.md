# Clock follows visible completion

The individual-move queue lets calculation finish before every accepted board is rendered. Previously `Session::accept_result` paused the clock immediately when the worker returned Stop, even though presentation still had committed turns queued.

When a completed worker has queued presentation, the clock now defers its stop. It keeps using elapsed wall time until `bot_tick` presents the last queued frame. The clock system then pauses once and writes the final visual completion duration to the existing clock sidecar. Manual Pause, Undo, closing the window, and new-game behavior still stop/reset immediately as before. Resume clears a deferred stop. Manual play is not auto-paused merely because the bot is idle.

The solver, Turbo batching and frame queue ordering are unchanged. No sleeps or search limits were added. The clock sidecar format is unchanged.

Validation: all 28 desktop tests pass, including a regression where calculation has stopped but three committed frames remain. The timer runs for the first two updates, stops on the third/final frame, persists that exact duration, and remains stopped on subsequent updates. Explicit Pause during pending playback still clears the queue and immediately stops the clock. Existing timer reload/Undo/new-game and Turbo dispatch tests pass. Clippy with warnings denied and formatting pass.

Native isolated-save Turbo validation: calculation finished in 7.083 seconds, while the final accepted frame was shown at 17.395 seconds. The clock persisted 17.395 seconds and stayed constant afterward. The final ideal Game/RNG/history matched the existing saved-state reference exactly. Both Windows release paths were updated; the user save was unchanged during installation. [Validation and hashes](playback-clock-results.json).
