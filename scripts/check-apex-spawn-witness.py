"""Independently replay the published MAIN certificates using ordinary 2048 rules."""
import json
from pathlib import Path


def slide(board, direction):
    result = [0] * 16
    for line in range(4):
        indices = {
            "left": [line * 4 + n for n in range(4)],
            "right": [line * 4 + n for n in reversed(range(4))],
            "down": [n * 4 + line for n in reversed(range(4))],
            "up": [n * 4 + line for n in range(4)],
        }[direction]
        tiles = [board[i] for i in indices if board[i]]
        merged = []
        cursor = 0
        while cursor < len(tiles):
            value = tiles[cursor]
            if cursor + 1 < len(tiles) and tiles[cursor + 1] == value:
                value *= 2
                cursor += 1
            merged.append(value)
            cursor += 1
        for i, value in zip(indices, merged):
            result[i] = value
    return result


def check_route(route, initial, baseline):
    current = initial
    fixed = route["protected"]
    for step in route["steps"]:
        assert step["before"] == current
        choice = step["choice"]
        after = slide(current, choice["direction"])
        assert after != current
        assert all(not (fixed & (1 << i)) or after[i] == baseline[i] for i in range(16))
        assert after[choice["cell"]] == 0
        assert choice["exponent"] in (1, 2)
        after[choice["cell"]] = 1 << choice["exponent"]
        assert after == step["after"]
        assert all(not (fixed & (1 << i)) or after[i] == baseline[i] for i in range(16))
        current = after
    assert current[route["recipient"]] == route["target"]


if __name__ == "__main__":
    root = Path(__file__).resolve().parents[1]
    case = json.loads((root / "docs/apex-tight-spawn-witness.json").read_text())
    reference = case["reference"]
    check_route(reference, case["before"], case["before"])
    slid = slide(case["before"], case["direction"])
    count = 0
    for outcome in case["outcomes"]:
        if "witness" not in outcome:
            continue
        assert not outcome["accepted"] and outcome["same_goal_witness"]
        initial = slid.copy()
        assert initial[outcome["cell"]] == 0 and outcome["tile"] in (2, 4)
        initial[outcome["cell"]] = outcome["tile"]
        route = outcome["witness"]
        assert route["initial"] == initial
        assert (route["recipient"], route["target"], route["protected"]) == (
            reference["recipient"], reference["target"], reference["protected"]
        )
        check_route(route, initial, case["before"])
        count += 1
    assert count == 5
    print("PASS: original route and all five rejected same-goal spawn certificates")
