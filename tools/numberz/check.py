#!/usr/bin/env python3
"""Silent checks through the compiled host-rate bridge; no proprietary engine."""
import argparse
import ctypes as c
import hashlib
import json
from pathlib import Path

import numpy as np
from pins import PROGRAM_COUNT

RATE = 44100
DELAY = 128


def open_library(path):
    lib = c.CDLL(str(path.resolve()))
    fp = c.POINTER(c.c_float)
    lib.gr1_numberz_create.restype = c.c_void_p
    lib.gr1_numberz_destroy.argtypes = [c.c_void_p]
    lib.gr1_numberz_load.argtypes = [c.c_void_p, c.c_void_p, c.c_uint32]
    lib.gr1_numberz_pots.argtypes = [c.c_void_p, c.c_float, c.c_float, c.c_float]
    lib.gr1_numberz_process.argtypes = [c.c_void_p, fp, fp, c.c_uint32, c.c_float]
    lib.gr1_numberz_clock.argtypes = [c.c_void_p]
    lib.gr1_numberz_clock.restype = c.c_uint64
    return lib


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--library', type=Path, required=True)
    p.add_argument('--inputs', type=Path, default=Path('device-build/numberz'))
    p.add_argument('--combined-library', type=Path, help='Also check the real Rings/post-FX callback boundary')
    p.add_argument('--previous-library', type=Path, help='Compare ABI13 PCM with NumberZ Off')
    p.add_argument('--reference-library', type=Path, help='Require bit-exact audio against a pre-optimization public bridge')
    a = p.parse_args()
    lib = open_library(a.library)
    reference = open_library(a.reference_library) if a.reference_library else None
    fp = c.POINTER(c.c_float)
    entries = json.loads((a.inputs / 'catalog.json').read_text())['programs']
    assert len(entries) == PROGRAM_COUNT

    def render(image, pots, audio, partition, mix=1, events=(), backend=lib):
        audio = np.ascontiguousarray(audio, dtype=np.float32)
        output = np.zeros_like(audio)
        handle = backend.gr1_numberz_create()
        assert handle
        try:
            binary = bytes(image)
            assert backend.gr1_numberz_load(handle, binary, len(binary))
            assert backend.gr1_numberz_pots(handle, *pots)
            # A zero-frame callback leaves the virtual clock and both histories
            # at startup. The following audio comparison observes those histories.
            assert backend.gr1_numberz_process(handle, audio.ctypes.data_as(fp),
                                              output.ctypes.data_as(fp), 0, mix)
            assert backend.gr1_numberz_clock(handle) == 0
            boundaries = [(0, pots), *events, (len(audio), None)]
            for (start, values), (end, _) in zip(boundaries, boundaries[1:]):
                assert backend.gr1_numberz_pots(handle, *values)
                for pos in range(start, end, partition):
                    n = min(partition, end - pos)
                    inp = audio[pos:].ctypes.data_as(fp)
                    out = output[pos:].ctypes.data_as(fp)
                    assert backend.gr1_numberz_process(handle, inp, out, n, mix)
            clock = backend.gr1_numberz_clock(handle)
            assert clock == (len(audio) * 32768 + 44099) // 44100, clock
            assert np.isfinite(output).all()
            return output
        finally:
            backend.gr1_numberz_destroy(handle)

    t = np.arange(RATE, dtype=np.float64) / RATE
    source = np.column_stack((.12 * np.sin(2 * np.pi * 997 * t), .07 * np.cos(2 * np.pi * 433 * t))).astype(np.float32)
    tail_source = np.vstack((source, np.zeros((RATE * 2, 2), dtype=np.float32)))
    for entry in entries:
        assert hashlib.sha256(bytes(entry['image'])).hexdigest() == entry['programSha256']
        whole = render(entry['image'], entry['defaults'], tail_source, len(tail_source))
        split = render(entry['image'], entry['defaults'], tail_source, 257)
        assert np.array_equal(whole, split), entry['id']
        if reference:
            before = render(entry['image'], entry['defaults'], tail_source, 73, backend=reference)
            assert whole.tobytes() == before.tobytes(), entry['id']
            events = [(RATE // 4, [0, 0, 0]), (RATE // 2, [1, 1, 1]), (RATE * 3 // 4, [.37, .37, .37])]
            edited = render(entry['image'], entry['defaults'], tail_source, 73, events=events)
            before = render(entry['image'], entry['defaults'], tail_source, 257, events=events, backend=reference)
            assert edited.tobytes() == before.tobytes(), ('optimized edits changed audio', entry['id'])
        print('PROGRAM', entry['id'], 'finite stereo, exact partition/32768Hz clock', flush=True)
    if reference:
        print(f'OPTIMIZATION all{len(entries)} programs/defaults and POT endpoint edits bit-exact against reference', flush=True)

    identity = (a.inputs / 'stereo-through.bin').read_bytes()
    dry = render(identity, [0, 0, 0], source, 73, 0)
    expected = np.zeros_like(source)
    expected[DELAY:] = source[:-DELAY]
    assert np.array_equal(dry, expected), 'exact128-frame stereo dry alignment'
    wet = render(identity, [0, 0, 0], source, 128)
    error = np.max(abs(wet[1024:] - expected[1024:]))
    assert error < .0001, error
    mixed = render(identity, [0, 0, 0], source, 7, .35)
    assert np.max(abs(mixed - (dry + .35 * (wet - dry)))) < 1e-7
    left_only = source.copy(); left_only[:, 1] = 0
    assert not render(identity, [0, 0, 0], left_only, 128)[:, 1].any()
    high = np.column_stack((.1 * np.sin(2 * np.pi * 19000 * t), np.zeros(RATE)))
    rejected = render(identity, [0, 0, 0], high, 128)
    ratio = np.sqrt(np.mean(rejected[1024:, 0] ** 2) / np.mean(high[1024:, 0] ** 2))
    assert ratio < .01, ratio
    print('TRANSPORT exact dry128, stereo separation, passband/mix and19kHz rejection', float(error), float(ratio), flush=True)

    impulse = np.zeros((RATE, 2), dtype=np.float32); impulse[0] = [.25, .25]
    echo = next(e for e in entries if e['id'] == 'stereo-echo')
    echoes = render(echo['image'], [1, 0, 1], impulse, 73)
    for side, seconds in [(0, .25), (1, .375)]:
        peak = int(np.argmax(abs(echoes[:, side])))
        assert abs(peak - (seconds * RATE + DELAY)) < 3, peak
    print('CLOCK original250/375ms stereo echoes retain host timing', flush=True)

    pitch = next(e for e in entries if e['id'] == 'prism-pitch')
    steady = np.tile(source, (3, 1))
    for value in [.25, .75]:
        shifted = render(pitch['image'], [value, 1, 1], steady, 257)
        spectrum = abs(np.fft.rfft(shifted[RATE:, 0] * np.hanning(2 * RATE)))
        frequency = float(np.argmax(spectrum) / 2)
        assert abs(frequency - 997 * (.5 + value)) < 12, (value, frequency)
        print('PITCH', value, frequency, 'Hz, original approximate ratio preserved', flush=True)

    rng = np.random.default_rng(23013)
    capture = rng.uniform(-.08, .08, (RATE * 3, 2)).astype(np.float32)
    silent = capture.copy(); silent[RATE:] = 0
    for entry in entries:
        if 'gesture' not in entry:
            continue
        live = entry['defaults'].copy()
        for n, label in enumerate(entry['labels']):
            if label == 'Wet mix': live[n] = 1
        live[entry['gesture']['pot']] = 0
        hold = live.copy()
        hold[entry['gesture']['pot']] = next(v['value'] for v in entry['gesture']['choices'] if v['label'].startswith('Hold'))
        x = render(entry['image'], live, capture, 257, events=[(RATE, hold)])
        y = render(entry['image'], live, silent, 73, events=[(RATE, hold)])
        delta = float(np.max(abs(x[RATE + 2048:] - y[RATE + 2048:])))
        energy = float(np.sqrt(np.mean(x[RATE + 2048:] ** 2)))
        assert delta < 2e-6 and energy > 1e-7, (entry['id'], delta, energy)
        print('HOLD', entry['id'], 'continuous history, new wet input rejected', delta, energy, flush=True)
    if a.combined_library:
        check_combined(a.combined_library, entries, source, render, a.previous_library)
    print(f'PASS NumberZ{PROGRAM_COUNT} host-rate contracts', flush=True)


def check_combined(path, entries, source, render, previous):
    class Post(c.Structure):
        _fields_ = [('enabled', c.c_uint32), ('mode', c.c_uint32 * 2),
                    *[(n, c.c_float * 2) for n in ['shape', 'amount', 'curve', 'level']],
                    *[(n, c.c_float) for n in ['drive', 'noise', 'drive_mix', 'delay_ms', 'feedback', 'delay_mix', 'reverb_time', 'damping', 'reverb_mix']],
                    *[(n, c.c_float * 3) for n in ['frequency', 'resonance', 'band_level']],
                    ('band_mix', c.c_float), ('noise_hz', c.c_float), ('streams_link', c.c_uint32),
                    ('excite_gain', c.c_float), ('noise_filter', c.c_uint32),
                    ('numberz_program', c.c_uint32), ('numberz_pots', c.c_float * 3), ('numberz_mix', c.c_float)]
    def params_type(motion_size):
        class Params(c.Structure):
            _fields_ = [*[(n, c.c_uint32) for n in ['enabled', 'bypass', 'model', 'voices']],
                        *[(n, c.c_float) for n in ['mix', 'note', 'structure', 'brightness', 'damping', 'position', 'width']],
                        ('motion', c.c_ubyte * motion_size), ('post', Post)]
        return Params

    lib = c.CDLL(str(path.resolve()))
    abi = lib.gr1_rings_abi()
    assert abi in (15, 18), f'Unsupported combined helper ABI {abi}'
    LegacyParams = params_type(740)
    Params = params_type(4768) if abi == 18 else LegacyParams
    assert c.sizeof(Post) == 156 and c.sizeof(LegacyParams) == 940
    if abi == 18:
        assert c.sizeof(Params) == lib.gr1_rings_params_size() == 4968
    fp = c.POINTER(c.c_float)
    lib.gr1_rings_create.restype = c.c_void_p
    lib.gr1_rings_destroy.argtypes = [c.c_void_p]
    lib.gr1_rings_process.argtypes = [c.c_void_p, c.POINTER(Params), c.c_uint32, fp, fp]

    def native(entry, audio, mask, mix_change=None, backend=lib, rings=False, mode=0,
               events=(), partition=128, layout=Params):
        cfg = layout(); cfg.voices = 1; cfg.note = 48
        if rings:
            cfg.enabled = 1; cfg.mix = .85; cfg.structure = .35
            cfg.brightness = .6; cfg.damping = .7; cfg.position = .3; cfg.width = .7
        post = cfg.post
        post.enabled = mask
        post.shape[:] = [.5, .5]; post.amount[:] = [.25, .25]
        post.curve[:] = [1, 1]; post.level[:] = [1, 1]
        post.mode[:] = [mode, mode]
        if mode:
            post.amount[:] = [.75, .75]; post.curve[:] = [0, 0]
        post.drive = .25; post.drive_mix = 1
        post.delay_ms = 300; post.feedback = .35; post.delay_mix = .25
        post.reverb_time = .65; post.damping = .5; post.reverb_mix = .25
        post.frequency[:] = [125, 693, 3834]; post.resonance[:] = [.5] * 3
        post.band_level[:] = [1] * 3; post.band_mix = 1; post.noise_hz = 1000
        post.excite_gain = 15.8489319
        post.numberz_program = entries.index(entry)
        post.numberz_pots[:] = entry['defaults']; post.numberz_mix = 1
        audio = np.ascontiguousarray(audio, dtype=np.float32)
        output = np.zeros_like(audio)
        ctx = backend.gr1_rings_create(); assert ctx
        try:
            changes = dict(events)
            if mix_change is not None:
                changes.setdefault(32768, {})['mix'] = mix_change
            boundaries = sorted({0, len(audio), *changes})
            for start, end in zip(boundaries, boundaries[1:]):
                change = changes.get(start, {})
                if 'program' in change:
                    chosen = change['program']
                    post.numberz_program = entries.index(chosen)
                    post.numberz_pots[:] = chosen['defaults']
                if 'mix' in change: post.numberz_mix = change['mix']
                if 'enabled' in change: post.enabled = change['enabled']
                for pos in range(start, end, partition):
                    n = min(partition, end - pos)
                    result = backend.gr1_rings_process(ctx, c.byref(cfg), n, audio[pos:].ctypes.data_as(fp), output[pos:].ctypes.data_as(fp))
                    if not result:
                        assert not rings and post.enabled == 0
                        output[pos:pos + n] = audio[pos:pos + n]
            if mask == 32 and post.enabled & 32:
                # Completed disable fade must return the exact current input.
                post.enabled = 0
                dry = np.empty_like(audio[:1024])
                assert backend.gr1_rings_process(ctx, c.byref(cfg), len(dry), audio.ctypes.data_as(fp), dry.ctypes.data_as(fp))
                assert np.array_equal(dry[256:], audio[256:1024])
            return output
        finally:
            backend.gr1_rings_destroy(ctx)

    if previous:
        old = c.CDLL(str(previous.resolve()))
        assert old.gr1_rings_abi() == 13
        old.gr1_rings_create.restype = c.c_void_p
        old.gr1_rings_destroy.argtypes = [c.c_void_p]
        # ABI14 appends20 bytes after the exact ABI13 prefix; it is safe for
        # the old public callback to read only its original920-byte layout.
        old.gr1_rings_process.argtypes = [c.c_void_p, c.POINTER(LegacyParams), c.c_uint32, fp, fp]
        for rings in [False, True]:
            for mode in range(3):
                for mask in [0, 31]:
                    before = native(entries[0], source * 32768, mask, backend=old, rings=rings, mode=mode, layout=LegacyParams)
                    after = native(entries[0], source * 32768, mask, rings=rings, mode=mode)
                    assert np.array_equal(before, after), (rings, mode, mask, float(np.max(abs(before-after))))
        print(f'PRESERVATION twelve ABI13/{abi} PCM cases exact with NumberZ Off', flush=True)

    for entry in entries:
        actual = native(entry, source * 32768, 32)
        expected = render(entry['image'], entry['defaults'], source, 73) * 32768
        assert np.array_equal(actual[512:], expected[512:]), entry['id']
    echo = entries[0]
    changed = native(echo, source * 32768, 32, mix_change=0)
    wet = render(echo['image'], echo['defaults'], source, 73) * 32768
    dry = np.zeros_like(source); dry[128:] = source[:-128] * 32768
    phase = np.arange(1, 883, dtype=np.float32)[:, None] / 882
    expected = wet[32768:32768 + 882] + phase * (dry[32768:32768 + 882] - wet[32768:32768 + 882])
    assert np.max(abs(changed[32768:32768 + 882] - expected)) < .1
    assert np.array_equal(changed[32768 + 882:], dry[32768 + 882:]), 'Mix0 reaches exact delayed dry after20ms'
    drive = next(e for e in entries if e['id'] == 'copper-drive')
    driven = native(drive, source * 32768, 2)
    expected = render(drive['image'], drive['defaults'], driven / 32768, 73) * 32768
    actual = native(drive, source * 32768, 2 | 32)
    assert np.array_equal(actual[512:], expected[512:]), 'NumberZ must follow Grime'
    delayed = native(drive, actual, 4)
    together = native(drive, source * 32768, 2 | 32 | 4)
    assert np.array_equal(delayed, together), 'NumberZ must precede Delay'
    print(f'COMPOSITION all{len(entries)} actual callback images/defaults, exact Off/Mix0,20ms ramp and Grime -> NumberZ -> Delay', flush=True)

    # A program load resets its delay/FIR memory. It must happen at zero
    # stage gain, with the replacement primed before it becomes audible.
    at = 4096
    constant = np.full((8192, 2), .1 * 32768, dtype=np.float32)
    down = np.maximum(0, 1 - np.arange(1, 222, dtype=np.float32)[:, None] / 220.5)
    for i, entry in enumerate(entries):
        chosen = entries[(i + 1) % len(entries)]
        steady = native(entry, constant, 32)
        switched = native(entry, constant, 32, events=[(at, {'program': chosen})])
        expected = constant.copy()
        expected[:at] = steady[:at]
        expected[at:at + 221] += down * (steady[at:at + 221] - constant[at:at + 221])
        new = render(chosen['image'], chosen['defaults'], constant[at + 221:] / 32768, 73) * 32768
        up = np.minimum(1, np.arange(1, len(new) - 127, dtype=np.float32)[:, None] / 220.5)
        expected[at + 349:] += up * (new[128:] - constant[at + 349:])
        error = float(np.max(abs(switched - expected)) / 32768)
        assert error < 2e-5, (entry['id'], chosen['id'], error)
        assert np.array_equal(switched[at + 221:at + 349], constant[at + 221:at + 349])
        print('SWITCH', entry['id'], '->', chosen['id'], '5ms out,128-frame prime,5ms in', error, flush=True)

    # Repeated and interrupted edits run through the same callback, not a
    # parallel transition model. Irregular blocks must not change the result.
    long = np.tile(source, (2, 1)) * 32768
    edits = [(4096 + i * 128, {'program': e}) for i, e in enumerate(entries)]
    rapid = native(entries[0], long, 32, events=edits)
    split = native(entries[0], long, 32, events=edits, partition=73)
    assert np.array_equal(rapid, split), 'rapid program choice depends on block size'
    last = edits[-1][0]
    fresh = render(entries[-1]['image'], entries[-1]['defaults'], long[last:] / 32768, 73) * 32768
    assert np.array_equal(rapid[last + 512:], fresh[512:]), 'rapid choice did not settle on last program'
    toggles = [(4096 + i * 4096, {'enabled': 0 if i % 2 == 0 else 32}) for i in range(12)]
    toggled = native(drive, long, 32, events=toggles)
    assert np.isfinite(toggled).all()
    assert np.array_equal(toggled, native(drive, long, 32, events=toggles, partition=73))
    for pos, change in toggles:
        if not change['enabled']:
            assert np.array_equal(toggled[pos + 221:pos + 4096], long[pos + 221:pos + 4096])
    mix_edits = [(4096 + i * 4096, {'mix': 0 if i % 2 == 0 else 1}) for i in range(12)]
    mixed = native(drive, long, 32, events=mix_edits)
    assert np.array_equal(mixed, native(drive, long, 32, events=mix_edits, partition=73))
    aligned = np.zeros_like(long); aligned[128:] = long[:-128]
    for pos, change in mix_edits:
        if change['mix'] == 0:
            assert np.array_equal(mixed[pos + 882:pos + 4096], aligned[pos + 882:pos + 4096])
    print(f'EDIT STRESS {len(entries)} rapid choices and twelve bypass/Mix changes: exact partitions, last choice and dry endpoints', flush=True)


if __name__ == '__main__':
    main()
