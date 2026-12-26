"""Independently verify the recorded ending and its finite forced-loss graph."""
import argparse
from collections import deque
from functools import lru_cache
import json
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
DIRECTIONS = ("down", "left", "right", "up")


def values(board):
    return tuple(0 if e == 0 else 1 << e for e in board)


def slide(board, direction):
    output = [0] * 16
    score = 0
    for line in range(4):
        indices = {
            "left": [line * 4 + k for k in range(4)],
            "right": [line * 4 + k for k in reversed(range(4))],
            "up": [k * 4 + line for k in range(4)],
            "down": [k * 4 + line for k in reversed(range(4))],
        }[direction]
        tiles = [board[i] for i in indices if board[i]]
        merged = []
        at = 0
        while at < len(tiles):
            tile = tiles[at]
            if at + 1 < len(tiles) and tiles[at + 1] == tile and tile < 1 << 31:
                tile *= 2
                score += tile
                at += 1
            merged.append(tile)
            at += 1
        for i, tile in zip(indices, merged):
            output[i] = tile
    return tuple(output), score


def children(board):
    for direction in DIRECTIONS:
        slid, gain = slide(board, direction)
        if slid == board:
            continue
        for cell, tile in enumerate(slid):
            if tile:
                continue
            for spawn in (2, 4):
                after = list(slid)
                after[cell] = spawn
                yield tuple(after), {"direction": direction, "cell": cell, "tile": spawn}, gain


def audit(game):
    records = game["history"] + [game]
    for before, after in zip(records, records[1:]):
        matches = [
            choice for board, choice, gain in children(values(before["board"]))
            if board == values(after["board"]) and before["score"] + gain == after["score"]
        ]
        assert matches, f"Invalid board or score transition at {after['moves']}"
        assert after["moves"] == before["moves"] + 1

    final = values(game["board"])
    assert not list(children(final)), "Expected a terminal recorded game"
    undo = values(game["history"][-1]["board"])
    undo_outcomes = [
        {"choice": choice, "board": board, "live": bool(list(children(board)))}
        for board, choice, _ in children(undo)
    ]
    assert len(undo_outcomes) == 4 and not any(item["live"] for item in undo_outcomes)

    start = values(next(s for s in records if s["moves"] == 41229)["board"])
    queue = deque([start])
    graph = {}
    while queue:
        board = queue.popleft()
        if board in graph:
            continue
        if len(graph) >= 100_000:
            raise RuntimeError("Exploration limit: no exhaustive claim may be made")
        graph[board] = list(children(board))
        for after, _, _ in graph[board]:
            assert sum(after) > sum(board), "Spawn mass must strictly increase"
            if after not in graph:
                queue.append(after)

    @lru_cache(None)
    def longest(board):
        return 0 if not graph[board] else 1 + max(longest(after) for after, _, _ in graph[board])

    snake = [12, 13, 14, 15, 11, 10, 9, 8, 4, 5, 6, 7, 3, 2, 1, 0]
    assert not any(
        b[12] >= 65536 and all(b[i] * (1 << n) == b[12] for n, i in enumerate(snake))
        for b in graph
    ), "An ideal ending must not be classified as a loss"

    return {
        "observed": {"moves": game["moves"], "undos": game["undos"], "score": game["score"]},
        "physical_board_and_score_transitions_verified": len(records) - 1,
        "final_board_values": final,
        "one_undo_outcomes": undo_outcomes,
        "critical_move": 41229,
        "critical_board_values": start,
        "graph": {
            "states": len(graph), "edges": sum(len(v) for v in graph.values()),
            "terminal_states": sum(not v for v in graph.values()),
            "longest_remaining_moves": longest(start),
            "all_four_directions_and_all_2_4_spawns": True,
            "prefix_or_anchor_constraints": False,
            "finite_acyclic_graph_all_paths_terminal": True,
            "any_ideal_ending_reachable": False,
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--save", type=Path, default=ROOT / "docs/fixtures/loss-41237.json")
    parser.add_argument("--output", type=Path, default=ROOT / ".tools/latest-loss-41237/independent-audit.json")
    args = parser.parse_args()
    game = json.loads(args.save.read_text(encoding="utf-8-sig"))
    if isinstance(game, list):
        game = game[0]
    report = audit(game)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report["graph"]))


if __name__ == "__main__":
    main()
