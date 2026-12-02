#!/usr/bin/env python3
"""Read-only observer for the real App/public-DSP mixed-instance stress test.

Owns its test child and observes separate flushed progress, exit status and OS
RSS/CPU. First proves stall detection and resumed frame/workflow advancement,
then requires successful completion of the full 3600 virtual audio seconds.
Never loads or contacts the original engine or device.
"""
import argparse
import json
import os
from pathlib import Path
import signal
import subprocess
import time


def run(args, witness):
    prefix = 'witness' if witness else 'hour'
    progress = args.output / f'{prefix}-progress.jsonl'
    env = dict(os.environ, GR1_RESONATOR_TEST_LIBRARY=str(args.library),
               GR1_INSTANCE_TRACE=str(progress))
    env.pop('GR1_INSTANCE_STALL', None)
    if witness:
        env['GR1_INSTANCE_STALL'] = '1'
    observed = []
    with (args.output / f'{prefix}-child.log').open('x') as log:
        child = subprocess.Popen([str(args.test_binary),
            'app::capture_ui::tests::compiled_instance_mixed_hour', '--exact',
            '--ignored', '--nocapture', '--test-threads=1'], env=env,
            stdout=log, stderr=subprocess.STDOUT)
        print(json.dumps(dict(event='start', mode=prefix, pid=child.pid)), flush=True)
        changed = time.monotonic()
        last = None
        detected = recovered = False
        resumed_at = None
        try:
            while True:
                rows = []
                if progress.exists():
                    lines = progress.read_text().splitlines()
                    for line in lines:
                        try:
                            rows.append(json.loads(line))
                        except json.JSONDecodeError:
                            # A still-writing final line is observed next poll.
                            break
                current = rows[-1] if rows else None
                if current != last:
                    if last and current:
                        assert current['frames'] >= last['frames']
                    changed = time.monotonic()
                    last = current
                sample = subprocess.run(['ps', '-o', 'rss=,time=,%cpu=', '-p', str(child.pid)],
                                        text=True, capture_output=True, check=False)
                if sample.stdout.strip():
                    observed.append(dict(wall=time.monotonic(), os=sample.stdout.strip(), progress=current))
                if witness and current and current.get('phase', 0) == 2 and not detected and time.monotonic()-changed > args.stall_seconds:
                    detected = True
                    resumed_at = current['frames']
                    print(json.dumps(dict(event='stall_detected', pid=child.pid,
                                          frames=current['frames'], phase=current['phase'])), flush=True)
                    child.send_signal(signal.SIGCONT)
                    changed = time.monotonic()
                if witness and detected and current and current['frames'] > resumed_at and current.get('phase', 0) > 2:
                    recovered = True
                    print(json.dumps(dict(event='recovery_observed', frames=current['frames'], phase=current['phase'])), flush=True)
                    child.terminate()
                    child.wait(timeout=10)
                    break
                code = child.poll()
                if code is not None:
                    if witness:
                        raise RuntimeError(f'witness exited before detection/recovery: {code}')
                    assert code == 0, f'stress child exit {code}'
                    assert current and current.get('complete')
                    assert current['frames'] >= 158760000 and current['virtual_seconds'] >= 3600
                    assert current['captures'] >= 30 and current['recalls'] >= 60
                    assert current['adds'] >= 60 and current['removes'] == current['adds']
                    assert current['edits'] >= 2000 and current['retirements'] > 720
                    print(json.dumps(dict(event='complete', summary=current)), flush=True)
                    break
                if time.monotonic()-changed > args.timeout_seconds:
                    raise RuntimeError(f'no advancing frames/workflow for {args.timeout_seconds}s')
                time.sleep(.5)
            if witness:
                assert detected and recovered
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()
            (args.output / f'{prefix}-observer.json').write_text(json.dumps(observed, indent=2)+'\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--test-binary', type=Path, required=True)
    parser.add_argument('--library', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--stall-seconds', type=float, default=3.)
    parser.add_argument('--timeout-seconds', type=float, default=60.)
    args = parser.parse_args()
    args.test_binary = args.test_binary.resolve()
    args.library = args.library.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    run(args, True)
    run(args, False)


if __name__ == '__main__':
    main()
