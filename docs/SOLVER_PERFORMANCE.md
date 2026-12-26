# Solver search optimization — 2026-12-18

The desktop solver avoids repeated computation while preserving search depths, node budgets, scores, protected MAIN cells, source tracking and complete-route requirements. The phone package was not updated.

## Changes

- Compute both source masks and new merges in one scalar slide. Ordinary single-mask movement keeps the original scalar rules; a measured lookup-table experiment was rejected.
- Read cached choices before copying route maps. Memoize pure delivery searches by the full goal, board, allowed directions, input budget and depth; restore the exact remaining budget. A bounded miss remains inconclusive.
- Calculate duplicate-state scores lazily; cache sorting scores. Select a partial prefix only when the comparator totally orders unique states. Diversity buckets and score-only unstable ties retain their original sorting.
- Use integer hashing in temporary tables that are subsequently deterministically ordered. Keep auxiliary order on the stack instead of allocating per score.
- On desktop, evaluate independent LEFT/RIGHT proofs concurrently, collecting LEFT first to preserve ties. Android retains sequential evaluation.
- Check numeric endpoints before expensive followup/risk predicates. Share one slide and merge mask between the gap/tail guard and successor generation. After a validated delivery slide, a 2/4 spawn in an empty non-prefix cell cannot alter source tags, protected cells or the protected maximum; only the terminal check remains necessary.

## Complete fresh games

All games start at `Game::new(seed)` with actual FreshSpawn Undo, the production observation controller and no artificial board or prefix shortcut. Intermediate/final versions produced byte-identical whole turn/retry traces and serialized Game/RNG/Undo histories in all three games. All traces replay successfully.

| Seed | Final outcome | Moves | Undo | Elapsed |
|---|---|---:|---:|---:|
| 11 | NoEscape, 65536, non-ideal | 52,392 | 115,572 | 36:36 |
| 12 | Complete, 131072, ideal | 109,437 | 285,171 | 1:03:50 |
| 13 | Complete, 131072, ideal | 108,870 | 301,061 | 1:08:33 |

Both successful boards are `[4,8,16,32,512,256,128,64,1024,2048,4096,8192,131072,65536,32768,16384]`: every snake exponent decreases by one, including the final 4. A separate full original pre-optimization solver run also terminates seed 11 with exactly the same non-ideal Game/RNG/history bytes (SHA256 `ED2A5A0B9CC7AAFBC7AEC5CDB12FEF0C139F90A5BCC3CBB2124C8B80D3FC8AAE`). This failure predates the optimization; universal ideal wins are not established.

Full runs overlapped with other benchmark games. Their elapsed/CPU times are observations under different concurrent loads, not controlled complete-game speed ratios. The user's earlier 3 h 8 min run has no matched seed trace and cannot supply a controlled comparison. The intermediate/final complete-game times also cannot isolate the gap/tail change.

Long pauses remain: final games recorded longest decisions of 26.73, 50.09 and 35.48 seconds under concurrent load. No deadline or reduced budget was introduced to manufacture faster numbers. The common seed-11 1000-move case was measured with isolated sequential original/final processes: **90.527 to 59.416 seconds (34.4% less elapsed time)**, longest decision **11.129 to 9.549 seconds**. Both serialized Game/RNG/Undo histories are byte-identical, including 1389 Undo operations and score 21160.

## Proof cases and validation

Two local repair cases produced identical full certificates and expansion counts: 620,313 nodes / 30 moves, 0.281 to 0.085 seconds; 5,477,343 nodes / 296 moves, 2.981 to 1.051 seconds. These measurements overlapped with three games and are local repair tests. See [proof cases](solver-search-proof-cases.json).

216 core tests, 20 desktop tests, JNI's 8 checks, all-target/all-feature workspace Clippy and formatting passed. Exhaustive movement checks cover every four-cell nibble line/source mask and random large tiles through exponent 31 in every direction. Original endpoint/slide predicates are compared on 15,000 boards; spawn-invariant checks cover over 10,000 legal spawns. Partial selection and cached budget/certificate preservation are also checked.

15 isolated spawn-audit trials covered 4,902 roomy positions and probed 2,946 outcomes in 259 fork cases: zero single-accepted cases and zero missed proved same-goal alternatives. Probe isolation passed 38 outcomes; the endgame domain covered 29 cases / 232 outcomes. This is sampled coverage, not a universal guarantee for every possible board.

See [machine report](solver-search-performance.json) and [complete-game equivalence](solver-full-game-equivalence.json). Reproduce with `scripts/benchmark-full-solver.mjs EXE OUTPUT` and `scripts/compare-full-solver.mjs BEFORE AFTER REPLAY`. The strict all-ideal benchmark intentionally fails for seed 11; that failure is retained. Superseded incomplete runs under `.tools/solver-perf/full` are excluded. Raw evidence is under `.tools/solver-perf`.

Release SHA256: `FCE4CE044CE27F6BA4284CE8242B391B61FBA2CD52BAF2DD5F3D1297616646F3`. [Evidence archive](solver-search-evidence.zip) includes the full six intermediate/final traces, original control, relevant source and validation logs.
