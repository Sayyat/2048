"""Compare cold latency and exact saved-game continuations in fresh processes."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess


ROOT = Path(__file__).resolve().parents[1]


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def run(executable, arguments, log):
    with log.open("w", encoding="utf-8") as output:
        process = subprocess.Popen(
            [str(executable.resolve()), *map(str, arguments)],
            cwd=ROOT,
            stdout=output,
            stderr=subprocess.STDOUT,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        code = process.wait()
        if code:
            raise subprocess.CalledProcessError(code, process.args)
        if os.name == "nt":
            import ctypes
            from ctypes import wintypes

            class Counters(ctypes.Structure):
                _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
                    (name, ctypes.c_size_t) for name in [
                        "peak_working", "working", "peak_paged", "paged",
                        "peak_nonpaged", "nonpaged", "commit", "peak_commit",
                    ]
                ]

            counters = Counters()
            counters.cb = ctypes.sizeof(counters)
            query = ctypes.WinDLL("psapi", use_last_error=True).GetProcessMemoryInfo
            query.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
            query.restype = wintypes.BOOL
            if not query(wintypes.HANDLE(int(process._handle)), ctypes.byref(counters), counters.cb):
                raise ctypes.WinError(ctypes.get_last_error())
            return {"peak_working_set_bytes": counters.peak_working, "peak_commit_bytes": counters.peak_commit}
        return {}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, default=ROOT / ".tools/perf-32768")
    parser.add_argument("--moves", type=int, default=512)
    parser.add_argument("--scope", default="Cold recorded board and a saved-game continuation; not a new full-game time to 32768")
    args = parser.parse_args()
    directory = args.directory.resolve()
    samples = {"baseline": [], "candidate": []}
    memory = {"baseline": [], "candidate": []}
    reference = None
    # Reverse order for the second pair. Each measurement has fresh caches.
    for index, version in enumerate(["baseline", "candidate", "candidate", "baseline"]):
        output = directory / f"cold-{index}-{version}.json"
        memory[version].append(run(
            directory / f"{version}-phone-case.exe",
            [directory / "slow-board.json", output],
            output.with_suffix(".txt"),
        ))
        result = read(output)
        state = (result["action"], result["controller"])
        if reference is None:
            reference = state
        if state != reference:
            raise RuntimeError("Cold action or full controller state changed")
        samples[version].append(result["seconds"])
        print(f"cold {version}: {result['seconds']:.3f}s", flush=True)

    continuations = {}
    for version in ["baseline", "candidate"]:
        runner = directory / f"{version}-continuation-bench.exe"
        prefix = directory / f"continuation-{version}"
        run(runner, [directory / "save.json", prefix, args.moves], prefix.with_suffix(".txt"))
        run(
            runner,
            ["--replay", directory / "save.json", prefix],
            directory / f"continuation-{version}-replay.txt",
        )
        continuations[version] = read(directory / f"continuation-{version}-result.json")
        print(f"continuation {version}: {continuations[version]['seconds']:.3f}s", flush=True)

    traces = [directory / f"continuation-{version}-trace.jsonl" for version in samples]
    if traces[0].read_bytes() != traces[1].read_bytes():
        raise RuntimeError("Accepted moves or rejected-spawn/Undo sequences changed")
    games = [read(directory / f"continuation-{version}-game.json") for version in samples]
    if games[0] != games[1]:
        raise RuntimeError("Final Game, score, RNG or full Undo history changed")
    for field in ["status", "sample_limit", "ideal_snake", "moves", "undos", "score"]:
        if continuations["baseline"][field] != continuations["candidate"][field]:
            raise RuntimeError(f"Continuation result changed: {field}")
    medians = {version: statistics.median(values) for version, values in samples.items()}
    report = {
        "scope": args.scope,
        "cold_seconds": samples,
        "cold_process_memory": memory,
        "cold_median_seconds": medians,
        "cold_reduction_percent": (1 - medians["candidate"] / medians["baseline"]) * 100,
        "cold_full_controller_equal": True,
        "continuations": continuations,
        "continuation_reduction_percent": (
            1 - continuations["candidate"]["seconds"] / continuations["baseline"]["seconds"]
        ) * 100,
        "all_accepted_turns_and_retries_equal": True,
        "full_Game_RNG_Undo_history_equal": True,
        "physical_replays": "PASS for both versions",
        "trace_sha256": hashlib.sha256(traces[0].read_bytes()).hexdigest(),
        "executables": {
            path.name: hashlib.sha256(path.read_bytes()).hexdigest()
            for path in directory.glob("*-*.exe")
            if not path.name.startswith("profile-")
        },
    }
    (directory / "comparison.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report["cold_median_seconds"]), flush=True)


if __name__ == "__main__":
    main()
