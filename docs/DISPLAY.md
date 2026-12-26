# Desktop display

The default client area is 1280×720. A centered 16:9 canvas scales uniformly with the window or monitor, preserving square game tiles and the square spawn table. Non-16:9 windows retain the full canvas without cropping or stretching.

- F11 or Alt+Enter toggles borderless fullscreen on the current monitor.
- The top-right fullscreen button provides the same action.
- Escape exits fullscreen, restoring the saved window size and position. Escape in windowed mode does not toggle fullscreen or close the app.
- `Snake2048.exe --fullscreen` starts fullscreen. `scripts/run-desktop.ps1 -Fullscreen` provides the development launcher equivalent.
- Display controls do not dispatch game commands, reset the clock, or pause the solver. Alt+Enter and Space are excluded from the focused fullscreen button's activation observer to avoid duplicate actions.

Validation: 22 desktop tests cover fullscreen geometry restoration and modifier taps released within a single frame, in addition to the existing controls/worker tests. Clippy and formatting pass. Native Windows checks cover the 1280×720 client, 1920×1080 borderless fullscreen, fullscreen-button input, F11/Escape, and a maximized non-16:9 client. UI checks use an isolated save copy.

The installed Windows release also includes `dist/windows/2048 Fullscreen.lnk`, targeting `Snake2048.exe --fullscreen`. Native verification of the final build confirms Alt+Enter enters fullscreen and Escape restores 1280×720. [Validation and artifact hashes](widescreen-results.json).

Control icons are centered using the union of rendered glyph rectangles, including multi-character speed labels, rather than the font line/advance box. Both control rows are explicitly centered beneath the spawn grid. Native windowed/fullscreen and changing-speed checks pass. [Centering validation](control-centering-results.json).
