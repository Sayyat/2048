# Lossless search early returns вЂ” 2026-12-18

The accepted change removes provably impossible work while retaining the original move selection, complete route ranking, search limits, original waiter/blocker identities and protected snake prefix. Faster tactical prototypes changed later outcomes and were rejected. Android was not repackaged.

## Why a decision took 50 seconds

The recorded seed-12 position at move 61,838 is the exponent board `[0,0,0,0,1,2,5,0,2,3,4,3,17,14,9,8]`. Profiling attributes almost all its latency to the staged original-source delivery search. That search enumerates helper milestones in two auxiliary orientations and also retries with UP enabled. When the occupied bottom row is fixed, UP cannot preserve it: any changing upward lane leaves its bottom cell empty. The UP-enabled retry therefore repeats exactly the same unsuccessful D/L/R search.

A second recorded slow board is `[1,0,0,0,2,0,6,1,1,5,2,5,14,13,12,7]`. It exposes the same repeated staged work. Cold-entry measurements below use a fresh controller; they are not a reproduction of all active-controller cache state from the historical game.

## Accepted implementation

- Reject a direction before moving tiles when its entire trailing edge is fixed and nonzero. A changed lane must have compressed or merged and leaves that trailing cell empty, violating the fixed prefix. Use baseline values, and do not apply the rule to fixed zeros.
- Normalize the pure bounded delivery cache key when UP is provably unavailable. Identical failed searches return immediately with the exact previous remaining budget. Goal, board, depth and input budget remain part of the key.
- Before the 64-layer direct completion search, compare available non-fixed mass plus 64 possible fours against the minimum completed target. A shortfall is an exact bounded miss. Fixed anchor mass cannot fund work; this never declares the whole game lost.
- Reuse the merge mask already produced by the tracked slide rather than calculating the same slide twice while checking helper growth.

No timeout, lower budget, partial delivery, numerical-only replacement goal, or unobserved RNG information was introduced. Original LEFT/RIGHT quality ranking and source tracking remain intact.

## Validation

218 core tests, 20 desktop tests, JNI smoke's 8 checks, workspace Clippy with all targets/features and warnings denied, and formatting passed. New edge checks cover 4,096 generated boards in all four directions and explicit fixed-zero counterexamples. A funded direct proof is byte-identical with and without the mass bound.

The separate spawn audit ran 15 seeded trials with 6,694 accepted moves, 4,902 roomy decisions, 259 fork cases and 2,946 tested outcomes. No proved same-goal outcome was rejected and no singleton acceptance was observed in this sample. Every sampled trace replayed actual RNG and Undo. The independently generated final-five graph agrees on all 232 outcomes in 29 cases (16,807 states, 2,253 winning states). Acceptance probe parity covers 38 outcomes. These are finite samples, not a universal claim that waiting for one spawn is impossible.

## Rejected experiments

Expanded numerical MAIN routes, bounded hypothetical previews and early completion of a different first full route were tried before the final lossless version. These were physically valid but changed global trajectories. The completed C2 prototype won seeds 11/12 and failed 13; C3 won 11/13 and failed 12; C4 won only 11, while 12/13 stopped at 131072 without the ideal tail. They were not installed. Incomplete superseded trials are excluded from complete-game totals. Original test assertions were retained.

## Isolated cold latency

| Recorded case | Before | After | Reduction |
|---|---:|---:|---:|
| Historical 50-second board | 36.098 s | 18.110 s | 49.8% |
| Second slow board | 29.941 s | 29.445 s | 1.7% |

Each version ran once in a fresh unprofiled process, sequentially, after all game/build jobs ended. Both complete controller debug states and selected actions are identical. The original historical 50-second call had active caches and concurrent load; cold-entry results are a separate measurement. The second case shows why this is not a general twofold speedup.

## Three complete fresh games

All three runs started with `Game::new(seed)` and actual FreshSpawn Undo. They ended naturally. Every turn and retry, final serialized Game/RNG/history, status and ideal/nonideal outcome is byte-identical to the previous release. All three independent physical/RNG/Undo replays pass.

| Seed | Outcome | Moves | Undo | Elapsed | CPU seconds | Longest decision |
|---|---|---:|---:|---:|---:|---:|
| 11 | NoEscape, 65536, nonideal | 52,392 | 115,572 | 32:18 | 2027.0 | 23.11 s |
| 12 | Complete, ideal 131072 | 109,437 | 285,171 | 59:19 | 3701.4 | 29.72 s |
| 13 | Complete, ideal 131072 | 108,870 | 301,061 | 1:03:12 | 4066.7 | 33.09 s |

Both wins end at `[4,8,16,32,512,256,128,64,1024,2048,4096,8192,131072,65536,32768,16384]`, including the formerly missing 64 and smallest 4. Seed 11 is the exact pre-existing failure, not a new regression. The strict all-ideal benchmark assertion remains failed because this outcome is preserved; the separate equivalence/replay verification passes all three. Universal ideal completion is not established.

Old reference games and new runs overlapped with different builds and audit jobs. Their whole-game elapsed/CPU figures are raw observations, not controlled speed ratios. The user's 3 h 8 min run has no matched trace. Searches as long as 33 seconds remain; no global hard deadline or truncated search was added.

## Installed artifacts and evidence

Both `dist/windows/Snake2048.exe` and `dist/experiments/Minimal2048.exe` contain the accepted release. The previous binary is retained at `.tools/early-return/previous-Snake2048.exe`. The user's save was unchanged before/after copying the binaries. No phone installation was performed.

[Machine-readable results](search-early-return-results.json) include source/binary hashes, isolated latency, all complete outcomes, rejected variants, exact equivalence and the spawn audit. [Evidence archive](search-early-return-evidence.zip) retains final source, full final/reference traces, replay output, sampled audit and test logs.

