"""Exhaust the recorded small trap with independent numeric 2048 rules."""
import importlib.util
import json
from functools import cache
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "numeric_rules", ROOT / "scripts/check-apex-spawn-witness.py"
)
RULES = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(RULES)


def slide(board, direction):
    if direction == "up":
        return tuple(RULES.slide(board[::-1], "down")[::-1])
    return tuple(RULES.slide(board, direction))


def main():
    case = json.loads((ROOT / "docs/late-game-trap.json").read_text(encoding="utf-8"))
    origin = case["origin"]
    fixed = case["protected_cells"]
    snake = [12, 13, 14, 15, 11, 10, 9, 8, 4, 5, 6, 7, 3, 2, 1, 0]
    initial = list(slide(origin, case["direction"]))
    spawn = case["rejected_spawn"]
    assert initial[spawn["cell"]] == 0 and spawn["tile"] in (2, 4)
    initial[spawn["cell"]] = spawn["tile"]
    states, edges, leaves = set(), 0, 0

    @cache
    def walk(board):
        nonlocal edges, leaves
        states.add(board)
        longest = 0
        for direction in ("down", "left", "right", "up"):
            moved = slide(board, direction)
            if moved == board:
                continue
            first = next((i for i in snake if moved[i] != origin[i]), None)
            if first in fixed:
                assert moved[first] < origin[first], "a protected-prefix advance exists"
                continue
            assert all(moved[i] == origin[i] for i in fixed)
            for cell, value in enumerate(moved):
                if value:
                    continue
                for tile in (2, 4):
                    after = list(moved)
                    after[cell] = tile
                    assert sum(after) > sum(board)
                    edges += 1
                    longest = max(longest, 1 + walk(tuple(after)))
        if longest == 0:
            leaves += 1
        return longest

    longest = walk(tuple(initial))
    assert (len(states), edges, leaves, longest) == (
        case["reachable_states"], case["edges"],
        case["leaves_without_preserving_move"], case["maximum_further_moves"],
    )
    print(f"PASS: {len(states)} states, {edges} edges, all paths end within {longest} further moves")
    repair = json.loads(
        (ROOT / "docs/late-game-repair-witness.json").read_text(encoding="utf-8")
    )
    assert repair["initial"] == origin
    assert repair["protected"] == sum(1 << i for i in fixed)
    RULES.check_route(repair, origin, origin)
    assert repair["target"] > origin[repair["recipient"]]
    print(f"PASS: complete {len(repair['steps'])}-step repair preserves the same protected prefix")
    vertical = json.loads(
        (ROOT / "docs/late-game-2-main-witness.json").read_text(encoding="utf-8")
    )
    RULES.check_route(vertical, vertical["initial"], vertical["initial"])
    assert any(step["choice"]["direction"] == "up" for step in vertical["steps"])
    assert vertical["target"] == 8192 and vertical["protected"] == 0x3000
    print(f"PASS: complete {len(vertical['steps'])}-step vertical MAIN certificate")


if __name__ == "__main__":
    main()
