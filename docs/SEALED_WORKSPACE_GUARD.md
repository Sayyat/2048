# Sealed workspace reliability guard РІР‚вЂќ 2026-12-18

## Observed failure

The real desktop game stopped at move 109,146, score 3,825,016, with 131072 but an unfinished snake. Its full final board had no empty cell or equal neighboring tiles. At move 109,124 an emergency UP displaced 16384 from [4,4] into [3,4], leaving a new 2 below it. The cause was earlier: the algorithm accepted a spawn that sealed the remaining working region.

At move 109,120, the exponent board was `[2,3,0,0,7,5,4,1,8,10,12,13,17,16,15,14]`. RIGHT leaves `[0,0,2,3]` in the top row. A 2 at top-row column 2 produces `[0,1,2,3]`, whose prefix-preserving moves run into a short forced dead end. A 2 in column 1 and a 4 in column 2 still provide useful routes. The existing general peak guard accepted the bad outcome, and the fallback kept a short-lived legal continuation even though its search score already indicated a later terminal position.

The pre-performance C9 solver reproduces the same failure with the original saved RNG state. Starting at move 108,890, all 256 accepted boards match the actual user history through the terminal move 109,146; the revised version reaches the ideal board from that same snapshot. A second reproduction starts at move 109,120. The lossless optimization did not introduce that failure. The earlier full-game equivalence tests were valid for their three seeds but did not establish general reliability.

## Change

Ordinary spawn branches in a nearly sealed working region now receive a small cooperative survival check. It applies when at least ten ordered prefix cells are fixed, the slide leaves at most two empty cells, and there are at least two candidate branches. It checks every legal direction and every 2/4 spawn for up to four accepted moves, preserving the fixed prefix or allowing a real lexicographic prefix advance.

A branch is rejected only if all such continuations end before that horizon and another branch remains viable or unknown. Budget exhaustion (4,096 nodes), reaching the horizon, gaining two free cells or an already certified delivery is conservative acceptance, not negative evidence. If every branch is negative, the existing emergency fallback is retained; this check does not invent a global NoEscape or endless mandatory reroll. Owned window goals keep their original proof rules. The general peak guard no longer bypasses this ordinary-spawn check.

This is a finite short-trap check, not a proof of eventual ideal completion. It sees boards only; the real RNG is used exclusively by the game and independent replay.

## Regression checks

- The recorded harmful 2 is rejected by the actual observation controller with Undo; a useful 2 elsewhere is accepted.
- Both useful 2 and 4 branches remain available in the recorded nearly sealed position.
- Budget exhaustion is not classified as a dead end.
- Negative classifications on 1,024 generated five-cell workspaces agree with an independent exhaustive four-turn oracle.

All 222 core tests and workspace Clippy with all targets/features and warnings denied pass. Original assertions are retained.

## Real saved-game continuations

These are five saved-state suffix tests per version, not five fresh full games. Both versions start with identical original Game/RNG/history state. Every rejected spawn and single-move Undo is independently replayed and the final Game state compared.

| Saved state | C9 baseline | Revised |
|---|---|---|
| User game, move 108,890 | NoEscape at 109,146 | Ideal 131072 at 110,134 |
| User game, move 109,110 | Ideal at 110,144 | Identical final Game/RNG/history |
| User game, move 109,120 | NoEscape at 109,146 | Ideal 131072 at 110,134 |
| Previously winning seed 12, last 256 moves | Ideal at 109,437 | Identical final Game/RNG/history |
| Previously winning seed 13, last 256 moves | Ideal at 108,870 | Identical final Game/RNG/history |

Every revised suffix ends at exponents `[2,3,4,5,9,8,7,6,10,11,12,13,17,16,15,14]`, including the final 4. The user's open game and save were not changed or rewound.

## Three complete fresh games

All three games started with `Game::new(seed)` and the production observation controller. They ended naturally with actual FreshSpawn Undo. Every accepted move/retry and the serialized final Game/RNG/history are byte-identical to the previously installed lossless release. All three independent full RNG/Undo replays pass.

| Seed | Outcome | Moves | Undo | Elapsed | CPU seconds | Longest decision |
|---|---|---:|---:|---:|---:|---:|
| 11 | NoEscape, 65536, nonideal | 52,392 | 115,572 | 37:03 | 2318.4 | 28.58 s |
| 12 | Complete, ideal 131072 | 109,437 | 285,171 | 1:02:46 | 3952.8 | 31.76 s |
| 13 | Complete, ideal 131072 | 108,870 | 301,061 | 1:06:44 | 4306.5 | 34.23 s |

The unchanged seed-11 failure is a separate unresolved case. The strict all-ideal benchmark therefore still fails; it has not been weakened. The exact equivalence and independent replay checks pass. This fix repairs the observed user scenario without regressing the three established full trajectories; it does not establish a higher global fresh-game win rate or universal ideal completion.

Times overlap different build, audit and desktop workloads. They are observations, not controlled speed comparisons. Long searches remain, including 34 seconds in the final runs.

## Additional validation and installed release

Desktop's 20 tests, JNI's 8 checks, workspace all-target/all-feature Clippy with warnings denied, formatting and the release build pass. A separate 15-trial spawn audit covers 6,694 accepted moves, 4,902 roomy decisions, 259 fork cases and 2,946 outcomes, with no missed proved same-goal outcome or singleton in that finite sample. All traces replay real RNG/Undo. The independent exact final-five graph agrees on 232 outcomes in 29 cases (16,807 states, 2,253 winning states), and acceptance probe parity passes 38 outcomes. That roomy audit does not directly exercise this guard's nearly sealed region; the recorded-case tests, independent four-turn oracle and saved continuations cover it.

Both `dist/windows/Snake2048.exe` and `dist/experiments/Minimal2048.exe` now contain this validated release. The previous installed binary is retained at `.tools/current-game-audit/previous-Snake2048.exe`. An already open game keeps its loaded executable until restarted. The user's game was not rewound, replaced or played by this task. Its save hash before/after installation is recorded in the JSON. Android was not repackaged.

[Machine-readable results](sealed-workspace-results.json) contain all five paired saved continuations, the three full games, hashes, limitations and audits. [Evidence archive](sealed-workspace-evidence.zip) retains the source, original saved-state fixtures, old/new suffix traces, full final/reference traces, replays and validation logs.

