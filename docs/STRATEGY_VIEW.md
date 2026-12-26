# Strategy alongside the spawn table

The desktop marks the committed target tile with a thin accent outline on the board and on the corresponding cell of the 2/4 table. Two compact lines below the table show the merge endpoint and activity. A direct doubling displays `32 + 32 -> 64` (with an arrow glyph in the app); a longer committed route displays `32 -> 128`. Complete tail plans show Ideal snake / Finishing tail. General planning or workspace moves have no fabricated tile target.

Controller::strategy_info is read-only. It inspects already committed MAIN delivery, window, row-carry and repair goals; it runs no policy, ranking, proof search or additional planning. The snapshot stores target, result and activity together with the board, score, spawn masks and direction. All labels and both outlines read that same displayed Frame. They never read a future worker result when a previous frame is on screen.

## How the current solver judges moves

This is a cooperative spawn planner using one-move Undo rejection sampling, not a winning probability estimator. It considers legal swipes and candidate 2/4 spawns in empty cells, rejects outcomes that violate goal invariants or seal the workspace, and looks for complete physical routes for specialized goals. The controller does not inspect or rewind the RNG. Accepted 2/4 table entries have an allowed continuation under the active strategy; they are not a guarantee of an eventual ideal game.

The heuristic evaluate() rewards free cells and larger values in earlier snake positions, penalizes unmatched 2s, inversions including those separated by gaps, empty prefix slots, moving the largest tile away from the bottom-left anchor, and terminal boards. Specialized MAIN/window/repair policies have their own completion and safety conditions, so a high local score alone cannot override a required complete route.

A descending large-to-small step is normal. The difficult case is a small tile inserted before larger stock later in the snake, such as 512,16,128. The 16 cannot merge with 128. The solver must grow or route its mate while preserving the settled prefix and enough working space, then show a safe continuation after the merge. A partial doubling that later blocks delivery can be rejected despite its immediate score improvement.

Search cost grows through swipes x empty spawn cells x 2/4 outcomes across multiple preparation stages. The generic beam keeps a limited ranked frontier; specialized route searches can go much deeper. For example the blocker search has a shared 3,000,000-expansion allowance and may invoke up to 320-stage searches with width 256. MAIN exact searches use bounded node/depth allowances and can fall back to other route searches. These budgets count states, not seconds, and several alternative goals/outcomes can require checking.

A failed bounded search means no route was found within that method's bounds, not a proof that the position is impossible. analyze_escape separately enumerates immediate swipe/spawn outcomes without those strategy filters; even its surviving-outcome count is only one-step physical survival, not a game-winning percentage. Long CPU planning and repeated rejected spawns/Undo are distinct sources of visible waiting.

Turbo's 25 ms batch check happens between accepted turns. It does not interrupt a single Controller::decide_with_undo call; a deep proof search can exceed that interval while running on the worker thread. This update exposes committed strategy state and does not alter those search limits.

The window-goal diagnostic follows the existing tracked waiter identity when it moves. Delivery goals use the same full endpoint as delivery_completed (including multi-doubling and bypass cases), chain goals use their bottom carry endpoint, and tail repairs use their ceiling endpoint. Gap repairs with alternative endpoints show Repairing snake without inventing one merge target. A dedicated regression test distinguishes 16 -> 256 from the incorrect first doubling 16 -> 32 and checks tracked movement.

## Validation and installation

34 desktop release tests and two targeted core diagnostic tests pass. Clippy with warnings denied and formatting checks pass. Existing solver source matches the pre-change source after removing the new read-only accessors, visibility/export declarations and their tests; worker execution matches after removing the added Frame metadata field and capture. No search ranking, branch ordering, budgets or RNG behavior changed.

On the final native build, one accepted Step from saved move 109120 highlighted the 16 at row 2, column 3 in both grids and displayed 16 + 16 -> 32 / Delivering pair, with the arrow glyph readable in window and fullscreen modes. During Turbo playback at displayed 00:12, the solver had already finished but the visible board still highlighted 128 at row 2, column 1 with 128 + 128 -> 256 / Delivering pair. Complete appeared only on the final ideal frame and all target outlines cleared. The saved continuation ended with Game/RNG/Undo history exactly matching the previous reference (110134 moves, score 3848428). This is a continuation check, not a new full-game speed benchmark.

Both desktop executables were updated to SHA-256 FE0C272095800ACE33331F8D4D8E16686F55B20B2DCA8A608E6307472422CD62. The actual user save hash was unchanged across installation; existing user app instances were left running. See [machine-readable results](strategy-ui-results.json).
