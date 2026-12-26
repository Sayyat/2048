# Visible milestone times

A minimal Milestones panel lists powers of two from 2048 through 131072, extending when a larger tile appears. Each time is the active game clock at the first visible appearance. Under an hour it uses MM:SS; from one hour it uses H:MM:SS. Unrecorded arrivals display --:--.

The last row, **Ideal snake**, records the first visible complete descending snake across all 16 cells, using the same condition as the controller's finish check. Having 131072 alone is insufficient. The row remains unknown until the full board appears; solver lookahead cannot fill it early. Its first timestamp survives pause, Undo and reload and resets with New Game. Saves made before this field existed retain an unknown finish time instead of inventing one.

Undo and pause preserve the first arrival; New Game resets the list with the clock. Worker lookahead cannot record a milestone before its accepted frame is displayed. Manual moves and nonqueued final results also record before the clock stops.

The versioned session_clock metadata inside the atomic Game save includes highest_seen and milestone pairs. Existing Game, RNG and Undo formats stay readable. Older saves have no historical arrival times, so their existing maximum becomes the observation baseline and earlier times remain unknown. Subsequent newly reached tiles are recorded normally. Solver and worker sources are unchanged.

The 16:9 canvas retains the square board and square 2/4 table, with a third column for times. Controls retain their positions relative to the spawn table.

## Validation

31 desktop release tests, Clippy with warnings denied, and formatting checks pass. Tests cover first arrival retention, hours, persistence, legacy unknown times, queued final frames and idle change detection. All 36 core files and the desktop worker are byte-identical to the previously validated release.

An isolated native layout fixture showed the full list at 1280x720 and fullscreen 1920x1080, including H:MM:SS entries. New Game cleared its timestamps and clock. A second isolated fixture on the final build merged two 1024 tiles, recorded 2048 at 02:05, then retained that timestamp after Undo restored the 1024 tiles. The saved metadata was verified after closing that test window. These fixtures contain synthetic elapsed values, not measured user game achievements.

Both distributed desktop executables were updated to SHA-256 `705C9C15639E973A19DB1D61952D88C0C189124F55EAA2C37A8997B18846680E`. The user's actual save hash remained unchanged across installation. Existing app instances were left running. See [results](milestones-results.json).

## Ideal snake footer validation

The subsequent Ideal snake footer build passes 33 release tests, Clippy with warnings denied and formatting. A saved-game native Turbo continuation kept the footer unknown with the incomplete board displayed at 02:21, then displayed 02:22 beside both Ideal snake and the frozen main clock when the final frame appeared. The synthetic initial clock was 125 seconds; these are fixture values, not a historical user achievement. Solver finish occurred at 132.514 active seconds; the ideal timestamp was 142.346953 seconds, within 0.01 second of visible completion. Final Game/RNG/Undo history matched the previous reference exactly, and all 36 core source files plus the worker were unchanged.

Both desktop executables were updated to SHA-256 `96302ABF8B9DBF1701191B0E7D78089BB885B0EC42049FD9F1A8DD1D748E0596`. The user's save remained unchanged and actual user app instances were left running. See [Ideal snake time results](ideal-snake-time-results.json).

## More space for long times

The center column is now 304 px wide (previously 352), with a square 304x304 spawn grid, 70x70 cells, 70x52 primary buttons and centered controls. Milestones is 296 px wide (previously 248); labels and times retain at least 24 px separation and do not flex-shrink into one another. The board remains 576x576 on the 1280x720 canvas.

Clippy with warnings denied, format checks and the release build pass. Native window and fullscreen checks showed Ideal snake alongside the synthetic 10:11:05 fixture time without overlap. No new tests were added or repeated for this layout change. Core and worker are byte-identical. Both desktop binaries were updated to SHA-256 `898C8A4F39F36CD59B3FFBB671C3E20B3A9C130407063D3469DC773AD777F8E8`; the actual user save was unchanged and user app instances were left running. See [spacing validation](milestone-spacing-results.json).
