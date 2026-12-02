#!/usr/bin/env python3
"""Measure off/few/busy workloads through the public production DSP consumer."""
import argparse
import hashlib
import json
import platform
import statistics
import subprocess
from pathlib import Path


def workloads():
    cases = []

    def add(name, count, topology, programs="2", state="active", routes=2, voices=1):
        cases.append(dict(name=name, instances=count, topology=topology,
                          programs=programs, state=state, routes=routes, voices=voices))

    add("legacy-off", 0, "legacy")
    add("matrix-dry", 0, "parallel")
    add("modules-only", 0, "combined")
    for count in (1, 2, 4):
        for program in (2, 24, 32):
            for topology in ("parallel", "combined"):
                add(f"{topology}-{count}-program{program}", count, topology, str(program))
    for count in (2, 4):
        for topology in ("serial", "parallel", "combined"):
            add(f"mixed-{topology}-{count}", count, topology, "2,24,32")
    for count in (1, 4):
        for state in ("off", "unreachable", "mix-zero"):
            for topology in ("parallel", "combined"):
                add(f"{topology}-{count}-{state}", count, topology, state=state)
    add("busy-modules-no-numberz", 0, "combined", routes=56)
    add("busy-modules-mixed-two", 2, "combined", "2,24,32", routes=56)
    add("busy-modules-mixed-four", 4, "combined", "2,24,32", routes=56)
    for count in (0, 2, 4):
        add(f"busy-four-voices-{count}", count, "combined", "2,24,32", routes=56, voices=4)
    return cases


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--probe", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--seconds", type=int, default=8)
    parser.add_argument("--repetitions", type=int, default=3)
    parser.add_argument("--callback", type=int, choices=(128, 256), default=256)
    args = parser.parse_args()
    if args.seconds < 1 or args.repetitions < 1:
        parser.error("seconds and repetitions must be positive")
    probe = args.probe.resolve()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    rows = []
    cases = workloads()
    with args.output.with_suffix(".jsonl").open("x") as raw:
        for repetition in range(args.repetitions):
            for case in (cases if repetition % 2 == 0 else reversed(cases)):
                command = [str(probe), "--capacity", str(case["instances"]), case["topology"],
                           "--programs", case["programs"], "--state", case["state"],
                           "--routes", str(case["routes"]), "--callback", str(args.callback),
                           "--voices", str(case["voices"]),
                           "--seconds", str(args.seconds)]
                run = subprocess.run(command, capture_output=True, text=True)
                if run.returncode:
                    raise RuntimeError(f"{case['name']} failed ({run.returncode}): {run.stderr}")
                row = dict(json.loads(run.stdout), case=case["name"], repetition=repetition)
                expected = [int(p) for p in case["programs"].split(",")]
                assert row["programs"] == [expected[n % len(expected)] for n in range(case["instances"])]
                assert row["program"] == expected[0] and row["topology"] == case["topology"]
                assert row["modulation_routes"] == (case["routes"] if case["topology"] == "combined" else 0)
                assert row["resonate_voices"] == (case["voices"] if case["topology"] == "combined" else 0)
                assert row["instances"] == case["instances"] and row["state"] == case["state"]
                assert row["callback_frames"] == args.callback and row["frames"] == 44100 * args.seconds
                rows.append(row)
                raw.write(json.dumps(row) + "\n")
                raw.flush()
    metrics = ["cpu_percent_one_core", "callback_p50_us", "callback_p95_us",
               "callback_p99_us", "callback_max_us", "peak_rss_bytes",
               "creation_ms", "preparation_ms"]
    summary = []
    for case in cases:
        selected = [r for r in rows if r["case"] == case["name"]]
        assert len(selected) == args.repetitions
        # Check deterministic summaries; complete-PCM comparisons are separate.
        assert len({r["checksum"] for r in selected}) == 1, case["name"]
        summary.append(dict(case, **{
            metric: dict(median=statistics.median(r[metric] for r in selected),
                         minimum=min(r[metric] for r in selected),
                         maximum=max(r[metric] for r in selected)) for metric in metrics}))
    result = dict(scope="Measured on this host; no conversion to GR-1 CPU or safe effect count",
                  host=platform.platform(), machine=platform.machine(),
                  probe_sha256=hashlib.sha256(probe.read_bytes()).hexdigest(),
                  callback_frames=args.callback, seconds=args.seconds,
                  repetitions=args.repetitions, measured=summary,
                  target=dict(cpu_percent=None, safe_instances=None,
                              reason="No matching full-path Cortex-A53 calibration for this candidate"))
    with args.output.open("x") as out:
        out.write(json.dumps(result, indent=2) + "\n")
    print(f"Measured {len(cases)} workloads x {args.repetitions} fresh processes; {args.output}")
    print("Includes legacy off, dry matrix, all modules, off/disconnected/zero-mix, mixed programs and 56 routes.")
    print("Original granular engine, UI/driver scheduling and target CPU are outside this public-only consumer.")


if __name__ == "__main__":
    main()
