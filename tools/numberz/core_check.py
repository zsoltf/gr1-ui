#!/usr/bin/env python3
"""Compare optimized public FV-1 state/audio/debug behavior with the pinned core."""
import argparse
import ctypes as c
import json
from pathlib import Path
import random
import struct
import time


class Config(c.Structure):
    _fields_ = [('rate', c.c_double), ('delay', c.c_int)]


class Digest(c.Structure):
    _fields_ = [('architecture', c.c_uint64), ('delay', c.c_uint64), ('samples', c.c_uint64)]


class Snapshot(c.Structure):
    _fields_ = [('acc', c.c_int32), ('pacc', c.c_int32), ('lr', c.c_int32),
                ('regs', c.c_int32 * 64), ('pointer', c.c_uint32),
                ('sine', c.c_int32 * 2), ('cosine', c.c_int32 * 2),
                ('ramp', c.c_int32 * 2), ('pc', c.c_uint32),
                ('first', c.c_uint8), ('active', c.c_uint8),
                ('sample', c.c_uint64), ('instruction', c.c_uint32)]


class Trace(c.Structure):
    _fields_ = [('before', c.c_uint32), ('after', c.c_uint32), ('raw', c.c_uint32),
                ('opcode', c.c_uint8), ('acc_before', c.c_int32), ('acc', c.c_int32),
                ('pacc', c.c_int32), ('lr', c.c_int32), ('skipped', c.c_uint8),
                ('finished', c.c_uint8), ('sample', c.c_uint64), ('instruction', c.c_uint32)]


def library(path):
    lib = c.CDLL(str(path.resolve()))
    ptr, fp = c.c_void_p, c.POINTER(c.c_float)
    lib.fv1_create.argtypes = [c.POINTER(Config)]
    lib.fv1_create.restype = ptr
    lib.fv1_destroy.argtypes = [ptr]
    lib.fv1_destroy.restype = None
    lib.fv1_reset.argtypes = [ptr, c.c_int]
    lib.fv1_reset.restype = None
    lib.fv1_load_words.argtypes = [ptr, c.POINTER(c.c_uint32), c.c_size_t]
    lib.fv1_set_pots.argtypes = [ptr, c.c_float, c.c_float, c.c_float]
    lib.fv1_set_pots.restype = None
    lib.fv1_process_block.argtypes = [ptr, fp, fp, fp, fp, c.c_size_t]
    lib.fv1_process_sample.argtypes = [ptr, c.c_float, c.c_float, fp, fp]
    lib.fv1_debug_begin_sample.argtypes = [ptr, c.c_float, c.c_float]
    lib.fv1_debug_step_instruction.argtypes = [ptr, c.POINTER(Trace)]
    lib.fv1_debug_finish_sample.argtypes = [ptr, fp, fp]
    lib.fv1_get_program_words.argtypes = [ptr, c.POINTER(c.c_uint32), c.c_size_t]
    lib.fv1_analyze_program.argtypes = [ptr, c.POINTER(c.c_uint32)]
    lib.fv1_read_delay_word.argtypes = [ptr, c.c_uint32, c.POINTER(c.c_int32)]
    lib.fv1_get_snapshot.argtypes = [ptr, c.POINTER(Snapshot)]
    lib.fv1_get_snapshot.restype = None
    lib.fv1_get_state_digest.argtypes = [ptr, c.POINTER(Digest)]
    return lib


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--library', type=Path, required=True)
    parser.add_argument('--reference-library', type=Path, required=True)
    parser.add_argument('--programs', type=Path,
                        default=Path(__file__).resolve().parents[2] / 'ui/assets/numberz/programs.bin')
    parser.add_argument('--native-trace', action='store_true', help='Require exact native/fallback IDs and executed sample counts in an instrumented candidate')
    parser.add_argument('--benchmark', action='store_true', help='Time core-only blocks instead of comparisons')
    parser.add_argument('--reverse', action='store_true', help='Reverse benchmark order for matched ABBA runs')
    parser.add_argument('--program', type=int, default=2)
    parser.add_argument('--frames', type=int, default=32768 * 8)
    a = parser.parse_args()
    libs = [library(a.reference_library), library(a.library)]
    if a.native_trace:
        candidate = libs[1]
        candidate.fv1_test_native_program.argtypes = [c.c_void_p]
        candidate.fv1_test_native_samples.argtypes = [c.c_void_p]
        candidate.fv1_test_native_samples.restype = c.c_uint64
    images = a.programs.read_bytes()
    assert len(images) == 53 * 512, 'expected the pinned 53-program image set'
    programs = [list(struct.unpack('>128I', images[i:i + 512])) for i in range(0, len(images), 512)]
    rng = random.Random(4410032768)
    input_l = (c.c_float * 1024)(*[rng.uniform(-1.2, 1.2) for _ in range(1024)])
    input_r = (c.c_float * 1024)(*[rng.uniform(-1.2, 1.2) for _ in range(1024)])

    def render(lib, engine, frames=1024):
        l, r = (c.c_float * 1024)(), (c.c_float * 1024)()
        assert lib.fv1_process_block(engine, input_l, input_r, l, r, frames) == 0
        return bytes(l)[:frames * 4] + bytes(r)[:frames * 4]

    if a.benchmark:
        assert 0 <= a.program < len(programs) and a.frames > 0
        ordered = list(zip(['reference', 'candidate'], libs))
        for label, lib in reversed(ordered) if a.reverse else ordered:
            e = lib.fv1_create(c.byref(Config(32768, 0)))
            assert e and lib.fv1_load_words(e, (c.c_uint32 * 128)(*programs[a.program]), 128) == 0
            lib.fv1_set_pots(e, .37, .61, .83)
            render(lib, e)
            output_l, output_r = (c.c_float * 1024)(), (c.c_float * 1024)()
            begin = time.process_time_ns()
            for _ in range((a.frames + 1023) // 1024):
                assert lib.fv1_process_block(e, input_l, input_r, output_l, output_r, 1024) == 0
            elapsed = time.process_time_ns() - begin
            print(json.dumps(dict(variant=label, program=a.program, frames=((a.frames + 1023) // 1024) * 1024,
                                  cpu_ns=elapsed, cpu_ns_per_sample=elapsed / (((a.frames + 1023) // 1024) * 1024))))
            lib.fv1_destroy(e)
        return

    compared = 0
    for model in [0, 1]:
        engines = [lib.fv1_create(c.byref(Config(32768, model))) for lib in libs]
        assert all(engines)
        try:
            def call(name, *args):
                results = [getattr(lib, name)(e, *args) for lib, e in zip(libs, engines)]
                assert results[0] == results[1], (name, results)
                return results[0]

            def state(context):
                states = []
                for lib, e in zip(libs, engines):
                    d = Digest()
                    assert lib.fv1_get_state_digest(e, c.byref(d)) == 0
                    snapshot = Snapshot()
                    lib.fv1_get_snapshot(e, c.byref(snapshot))
                    states.append((bytes(d), bytes(snapshot)))
                assert states[0] == states[1], ('state', model, context)

            def selection(expected):
                if a.native_trace:
                    assert candidate.fv1_test_native_program(engines[1]) == expected

            def block(context):
                if a.native_trace:
                    before = candidate.fv1_test_native_samples(engines[1])
                    selected = candidate.fv1_test_native_program(engines[1]) >= 0
                outputs = [render(lib, e) for lib, e in zip(libs, engines)]
                if a.native_trace:
                    assert candidate.fv1_test_native_samples(engines[1]) == before + (1024 if selected else 0)
                assert outputs[0] == outputs[1], ('audio', model, context)
                state(context)

            def debug(context):
                if a.native_trace:
                    before = candidate.fv1_test_native_samples(engines[1])
                for left, right in [(.9, -.8), (float('nan'), float('inf')), (-2., 2.), (1e-40, -1e-40)]:
                    assert call('fv1_debug_begin_sample', left, right) == 0
                    # Ordinary processing must still reject a partial debug sample.
                    l, r = c.c_float(), c.c_float()
                    assert call('fv1_process_sample', left, right, c.byref(l), c.byref(r)) == -3
                    for _ in range(129):
                        traces = [Trace(), Trace()]
                        for lib, e, t in zip(libs, engines, traces):
                            assert lib.fv1_debug_step_instruction(e, c.byref(t)) == 0
                        assert bytes(traces[0]) == bytes(traces[1]), ('trace', context)
                        if traces[0].finished:
                            break
                    else:
                        raise AssertionError('debug sample never finished')
                    state(('debug complete', context))
                    outputs = []
                    for lib, e in zip(libs, engines):
                        l, r = c.c_float(), c.c_float()
                        assert lib.fv1_debug_finish_sample(e, c.byref(l), c.byref(r)) == 0
                        outputs.append(bytes(l) + bytes(r))
                    assert outputs[0] == outputs[1]
                    state(('debug finish', context))
                if a.native_trace:
                    assert candidate.fv1_test_native_samples(engines[1]) == before

            synthetic = [[17] * 128, [17] * 127 + [20], [0] * 128]
            # Every opcode, flag/skip combination, register and coefficient endpoints.
            for n in range(96):
                code = [(rng.getrandbits(27) << 5) | ((i + n) % 21) for i in range(128)]
                code[-(n % 64 + 1):] = [17] * (n % 64 + 1)
                synthetic.append(code)
            for coeff in [0, 1, 16383, 16384, 16385, 65535]:
                code = [(0x14 << 5) | 5, (0x20 << 5) | 6,
                        (0x15 << 5) | 5, (coeff << 16) | (0x20 << 5) | 4,
                        (7 << 5) | 2, (7 << 5) | (512 << 21),
                        14, (coeff << 16) | (1024 << 5) | 13,
                        (0x16 << 5) | 6]
                synthetic.append(code + [17] * (128 - len(code)))
            for n, code in enumerate(programs + synthetic):
                assert call('fv1_load_words', (c.c_uint32 * 128)(*code), 128) == 0
                expected = n if n < len(programs) else -1
                selection(expected)
                if n < len(programs):
                    reports = []
                    for lib, e in zip(libs, engines):
                        raw = (c.c_uint32 * 128)()
                        report = (c.c_uint32 * (11 + 32))()
                        assert lib.fv1_get_program_words(e, raw, 128) == 0 and list(raw) == code
                        assert lib.fv1_analyze_program(e, report) == 0
                        reports.append(bytes(report))
                    assert reports[0] == reports[1]
                    assert call('fv1_load_words', None, 128) == -1
                    assert call('fv1_load_words', (c.c_uint32 * 128)(*code), 127) == -1
                    selection(expected)
                for pots in [(0, 0, 0), (1, 1, 1), (.37, .61, .83), (float('nan'), float('inf'), -float('inf'))]:
                    call('fv1_set_pots', *pots)
                    block((n, pots))
                if n in (2, 24, 32):
                    for address in range(32768):
                        values = [c.c_int32(), c.c_int32()]
                        for lib, e, value in zip(libs, engines, values):
                            assert lib.fv1_read_delay_word(e, address, c.byref(value)) == 0
                        assert values[0].value == values[1].value, ('delay word', n, address)
                debug(n)
                call('fv1_reset', 0)
                selection(expected)
                block(('retained delay reset', n))
                call('fv1_reset', 1)
                selection(expected)
                state(('clear reset', n))
                compared += 1
            # Fill the entire delay through the public path, including negative
            # amounts smaller than a reference-16 step. Observe wrap and both
            # reset modes directly after a partially rejected program edit.
            code = [(0x14 << 5) | 5, 2, 17] + [17] * 125
            assert call('fv1_load_words', (c.c_uint32 * 128)(*code), 128) == 0
            pattern = [-8388608, -257, -256, -255, -1, 0, 1, 255, 256, 257, 8388607]
            length = 32768 + 137
            left = (c.c_float * length)(*(pattern[i % len(pattern)] / 8388608 for i in range(length)))
            out_l, out_r = (c.c_float * length)(), (c.c_float * length)()
            assert call('fv1_process_block', left, left, out_l, out_r, length) == 0
            code[2] = 31
            assert call('fv1_load_words', (c.c_uint32 * 128)(*code), 128) == -2
            for clear in (0, 1):
                call('fv1_reset', clear)
                for address in range(32768):
                    tick = (-address) % 32768
                    if tick + 32768 < length:
                        tick += 32768
                    expected = pattern[tick % len(pattern)]
                    if model == 0:
                        expected &= ~255
                    for lib, e in zip(libs, engines):
                        value = c.c_int32()
                        assert lib.fv1_read_delay_word(e, address, c.byref(value)) == 0
                        assert value.value == (0 if clear else expected), ('delay reset', model, clear, address)
            # A near-match at any end of a real image must use the interpreter.
            # Exercise fallback after a successful match, then match it again.
            for index, code in enumerate(programs):
                for at in (0, 63, 127):
                    changed = code.copy()
                    changed[at] ^= 1 << 20  # same legal opcode, different raw word
                    assert changed not in programs
                    assert call('fv1_load_words', (c.c_uint32 * 128)(*changed), 128) == 0
                    selection(-1)
                    block(('single-word edit', index, at))
                    assert call('fv1_load_words', (c.c_uint32 * 128)(*code), 128) == 0
                    selection(index)
                    block(('reselected', index, at))
            # A rejected load partially mutates the upstream program; derived
            # execution bounds must not hide newly written instructions.
            assert call('fv1_load_words', (c.c_uint32 * 128)(*([17] * 128)), 128) == 0
            bad = [17] * 128
            bad[70] = (0x14 << 5) | 5  # LDAX ADCL
            bad[71] = (0x16 << 5) | 6  # WRAX DACL,0
            bad[90] = 31
            assert call('fv1_load_words', (c.c_uint32 * 128)(*bad), 128) == -2
            block('rejected partial load')
            # A skip may land directly on the LDAX of a decoded pair. Also
            # read back the store destination itself and inspect both debug steps.
            code = [(0x14 << 5) | 5, (1 << 21) | (16 << 27) | 17,
                    (32 << 5) | 6, (32 << 5) | 5, (0x16 << 5) | 6]
            assert call('fv1_load_words', (c.c_uint32 * 128)(*code, *([17] * 123)), 128) == 0
            block('entry into store/load pair')
            debug('single stepping store/load')
            # Place a pair at the program end and at a trimmed execution
            # bound. SKP RUN lands on the store or on its load in successive
            # fixtures. Follow debug stepping with normal block processing.
            for end in [63, 127]:
                for target in [end - 1, end]:
                    code = [17] * 128
                    code[end - 4] = (0x14 << 5) | 5
                    code[end - 3] = (16 << 27) | ((target - (end - 2)) << 21) | 17
                    code[end - 1] = (32 << 5) | 6
                    code[end] = (32 << 5) | 5
                    assert call('fv1_load_words', (c.c_uint32 * 128)(*code), 128) == 0
                    debug(('pair boundary', end, target))
                    block(('pair boundary', end, target))
                    for rejected in [end - 1, end]:
                        bad = code.copy()
                        bad[rejected] = 31
                        assert call('fv1_load_words', (c.c_uint32 * 128)(*bad), 128) == -2
                        debug(('partial pair', rejected))
                        block(('partial pair', rejected))
                        assert call('fv1_load_words', (c.c_uint32 * 128)(*code), 128) == 0
            # After rejection, invalid raw opcodes must remain unknown no-ops
            # even when their numbers coincide with internal dispatch forms.
            for opcode in range(21, 32):
                assert call('fv1_load_words', (c.c_uint32 * 128)(*([17] * 128)), 128) == 0
                bad = [(0x14 << 5) | 5, opcode] + [17] * 126
                assert call('fv1_load_words', (c.c_uint32 * 128)(*bad), 128) == -2
                debug(('rejected raw opcode', opcode))
                block(('rejected raw opcode', opcode))
                # Start on a native entry before a rejection near the front,
                # middle or last word. Its partially mutated image must fall back.
                assert call('fv1_load_words', (c.c_uint32 * 128)(*programs[2]), 128) == 0
                selection(2)
                bad = programs[2].copy()
                bad[0] = (0x14 << 5) | 5
                bad[[1, 64, 127][opcode % 3]] = opcode
                assert call('fv1_load_words', (c.c_uint32 * 128)(*bad), 128) == -2
                selection(-1)
                debug(('rejected raw opcode', opcode))
                block(('rejected raw opcode', opcode))
            print('MODEL', model, 'all programs/synthetic cases, PCM/state/debug/reset/error exact', flush=True)
        finally:
            for lib, e in zip(libs, engines):
                lib.fv1_destroy(e)
    if a.native_trace:
        print('NATIVE all 53 IDs and sample counts, debug bypass, arbitrary/mutated/rejected fallback and reselection verified')
    print('CORE', compared, 'program/model journeys exact against pinned reference', flush=True)


if __name__ == '__main__':
    main()
