# 2048 / Apex — Rust Ideal-Snake Solver & Offline Android Bot

A deterministic **Rust** solver (**Apex**), a **Bevy** desktop visualizer (`16:9` / `9:16`), and a **100% offline, no-root Android Accessibility overlay bot** that plays the real classic 4×4 mobile 2048 app (`com.androbaby.original2048`) using only the game's standard 1-move Undo.

## Verified Real-Phone Run: Mathematical Maximum Reached

On **2026-12-27**, running continuously on a real Android phone (no root, no memory hacks, live screen capture + Accessibility swipe gestures), the bot reached the mathematical limit of classic 4×4 2048 — all 16 unique tiles in a perfect **Ideal Snake (`4 → 131,072`)**:

```text
     4       8      16      32
   512     256     128      64
 1,024   2,048   4,096   8,192
131,072 65,536  32,768  16,384
```

- **Total Game Clock:** `34h 11m 39s`
- **Final Score:** `3,876,560`
- **Ending:** Zero legal moves remaining → the original app simply shows `"Game Over!"` on top of the perfect 16-tile board.
- **Full 10-Minute Video (All 8 Cascades in 1× Real Time):** https://youtu.be/4gt6K7Oy0-Y
- **Channel:** [Sayat Labs (`@sayatlabs`)](https://www.youtube.com/@sayatlabs)

### Milestone Log (Real Phone Run)

| Milestone | Game Clock |
|---|---:|
| `2,048` | `00:22:00` |
| `4,096` | `00:38:06` |
| `8,192` | `01:08:32` |
| `16,384` | `02:25:25` |
| `32,768` | `04:26:11` |
| `65,536` | `08:43:14` |
| `131,072` | `16:57:39` |
| **Full 16-Tile Ideal Snake (`4..131,072`)** | **`34:11:39`** |

---

## Architecture

| Component | Path | Role |
|---|---|---|
| **Apex Core** | [`crates/core`](crates/core) | Pure Rust solver shared identically by desktop & Android. Beam search (`depth = 3`, `width = 128`), main-chain delivery, row-carry maneuvers, sealed-workspace guard, late-game tail finish, and exact 1-move terminal Undo verification. Backed by **284+ unit & RNG replay tests**. |
| **Desktop Visualizer** | [`crates/desktop`](crates/desktop) | Native **Bevy** app (`1280×720`, `F11` / `Alt+Enter` fullscreen) with live `2/4` acceptable-spawn matrix, active merge-target highlighting, persistent game clock, Milestones tracker, and `Slow / Normal / Fast / Turbo` playback. |
| **JNI Bridge** | [`crates/android-bridge`](crates/android-bridge) | Native Rust shared library exposed to the Android assistant over JNI. |
| **Android Assistant** | [`android`](android) | Offline Android 11+ Accessibility Service + `MediaProjection`/`ImageReader` screen stream with tile visual caching, calibration overlay, and automated touch gestures (no root required). |

---

## How the Apex Algorithm Works

1. **Snake Ordering:** Anchors the largest tile in the bottom-left corner and builds a strict monotonic snake along the bottom row and alternating rows above (`131072 → 65536 → 32768 → 16384 → ... → 4`).
2. **Dual `2`/`4` Planning:** Evaluates both `2` and `4` spawns across planned delivery paths and accepts alternative helpful spawns when a complete continuation exists.
3. **1-Move Undo Discipline:** Uses only the mobile app's built-in single-step Undo when an adverse spawn breaks a protected chain or traps a narrow workspace (never inspects or modifies RNG state).
4. **Endgame & Final Four:** Once `131,072` is locked, switches to dedicated narrow-workspace repair (`tail_finish`) and waits for the exact final `4` spawn to seal all 16 tiles cleanly.

Detailed engineering notes, benchmarks, and proof logs live in [`docs/`](docs/) (see [`docs/APEX.md`](docs/APEX.md), [`docs/REPAIR_41237.md`](docs/REPAIR_41237.md), [`docs/ANDROID.md`](docs/ANDROID.md), and [`docs/VALIDATION.md`](docs/VALIDATION.md); earlier Kazakh devlog notes are archived in [`docs/CHANGELOG_KZ.md`](docs/CHANGELOG_KZ.md)).

---

## Quick Start & Build

### Prerequisites
- Rust toolchain (`cargo`, `clippy`)
- For Android builds: Android SDK + NDK + JDK

### Run Tests & Checks
```powershell
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

### Run Desktop Visualizer
```powershell
cargo run --release -p snake2048-desktop
# Or use helper scripts:
./scripts/run-desktop.ps1 -Fullscreen
./scripts/build-desktop.ps1
```

| Action | Controls |
|---|---|
| Manual move | `↑ ↓ ← →`, `WASD`, or NumPad `8/2/4/6` |
| Start / Pause bot | `Space` or Start/Pause button |
| Single accepted move | `B` or Step (including any Undo retries) |
| Undo last move | `U`, `Backspace`, or Undo button |
| New game | `R` or New button |
| Fullscreen | `F11`, `Alt+Enter`, `Esc` to exit |
| Speed / Bot Undo | `›…››››` (`Slow → Turbo`) / `∞` (`Bot Undo ON/OFF`) |

Game state, milestones, and clock persist to `%LOCALAPPDATA%/Snake2048/save.json` (override with `SNAKE2048_SAVE` / `SNAKE2048_SEED` for deterministic QA).

### Build & Use Android Assistant
```powershell
./scripts/build-android.ps1 -Sdk <SDK> -JavaHome <JDK>
./scripts/check-jni.ps1 -JavaHome <JDK>
```
1. Disable Wi-Fi / mobile data (keeps the target app ad-free and 100% offline) and open `com.androbaby.original2048`.
2. Enable the Accessibility Service for **Snake2048 Assistant**.
3. Tap **Calibrate** in the overlay to mark the 4×4 board bounds and Undo button, then verify all 16 cells with **Read**.
4. Tap **▶** to start (`∞` toggles automatic 1-move Undo; tap the timer to view Milestones).

---

## License

[MIT](LICENSE)
