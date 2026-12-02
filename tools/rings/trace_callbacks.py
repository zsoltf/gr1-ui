#!/usr/bin/env python3
"""Distinguish elapsed callback time from thread CPU; public DSP only."""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import signal
import statistics
import subprocess
import time


def spans(path):
    with path.open() as file:
        return [dict(callback=int(row["callback"]), frames=int(row["frames"]),
                     wall_us=float(row["wall_us"]), thread_cpu_us=float(row["thread_cpu_us"]))
                for row in csv.DictReader(file)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--probe", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--seconds", type=int, default=120)
    parser.add_argument("--repetitions", type=int, default=3)
    args = parser.parse_args()
    if args.seconds < 1 or args.repetitions < 1:
        parser.error("seconds and repetitions must be positive")
    probe = args.probe.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    base = [str(probe), "--capacity", "4", "combined", "--callback", "256"]
    # The probe stops only at the explicit callback marker. Observe its OS stop
    # independently, hold it for30ms, then release that same child process.
    trace = args.output / "controlled-pause.csv"
    with (args.output / "controlled-pause.json").open("w") as out, (args.output / "controlled-pause.stderr").open("w") as err:
        child = subprocess.Popen(base + ["--program", "32", "--seconds", "2",
                                         "--callback-trace", str(trace), "--stop-callback", "32"],
                                 stdout=out, stderr=err)
        pid, status = os.waitpid(child.pid, os.WUNTRACED)
        assert pid == child.pid and os.WIFSTOPPED(status) and os.WSTOPSIG(status) == signal.SIGSTOP
        started = time.monotonic_ns()
        time.sleep(.03)
        os.kill(child.pid, signal.SIGCONT)
        held_us = (time.monotonic_ns() - started) / 1000
        assert child.wait() == 0
    pause = next(row for row in spans(trace) if row["callback"] == 32)
    assert pause["wall_us"] - pause["thread_cpu_us"] >= 20000, pause
    # A pause is not DSP work. Require the observed CPU span to stay well below
    # the externally imposed wait, without asserting a machine-specific speed.
    assert pause["thread_cpu_us"] < pause["wall_us"] / 4, pause
    result = dict(scope="Diagnostic clock tracing; not uninstrumented throughput or target CPU",
                  probe_sha256=hashlib.sha256(probe.read_bytes()).hexdigest(),
                  controlled_pause=dict(os_stop_observed=True, held_us=held_us, span=pause),
                  observations=[])
    cases = [("prior-reel-workload", ["--program", "32"]),
             ("busy-mixed", ["--programs", "2,24,32", "--voices", "4", "--routes", "56"]),
             ("numberz-off", ["--state", "off", "--program", "32"])]
    for repetition in range(args.repetitions):
        for name, options in (cases if repetition % 2 == 0 else reversed(cases)):
            stem = args.output / f"{name}-{repetition}"
            with stem.with_suffix(".json").open("w") as out, stem.with_suffix(".stderr").open("w") as err:
                subprocess.run(base + options + ["--seconds", str(args.seconds), "--callback-trace", str(stem.with_suffix(".csv"))],
                               stdout=out, stderr=err, check=True)
            rows = spans(stem.with_suffix(".csv"))
            assert sum(row["frames"] for row in rows) == args.seconds * 44100
            assert [row["callback"] for row in rows] == list(range(len(rows)))
            ordered = sorted(row["thread_cpu_us"] for row in rows)
            result["observations"].append(dict(case=name, repetition=repetition, callbacks=len(rows),
                cpu_median_us=statistics.median(ordered), cpu_p99_us=ordered[(len(ordered)-1)*99//100],
                largest_wall=max(rows, key=lambda row: row["wall_us"]),
                largest_cpu=max(rows, key=lambda row: row["thread_cpu_us"]),
                largest_non_cpu=max(rows, key=lambda row: row["wall_us"] - row["thread_cpu_us"])))
    (args.output / "summary.json").write_text(json.dumps(result, indent=2) + "\n")
    print("Controlled pause detected with little CPU advancement;", len(result["observations"]), "long observations retained.")
    print("Original M48 outlier remains unclassified; these are new paired spans.")


if __name__ == "__main__":
    main()
