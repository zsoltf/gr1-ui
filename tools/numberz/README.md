# NumberZ processing

All53 reviewed programs run through the pinned public FV-1 core at32768Hz,
with ahead-of-time compiled catalog programs and an interpreter for other images. GR-1 audio remains44100Hz.
`pins.py` owns both source pins and the upstream archive hash. No proprietary engine is loaded by these tools.

Prepare/build the standalone bridge:

```sh
python3 tools/numberz/prepare.py
python3 tools/numberz/build.py --output /tmp/libgr1-numberz.dylib
python3 tools/numberz/build.py --cross --output /tmp/libgr1-numberz.so
```

Preparation checks the bundled source/image hashes and needs no NumberZ sibling
checkout or assembler. Updating the reviewed assets is a separate maintenance
operation: `import_library.py --update-assets` reads the exact pinned sibling
commit and uses its pinned asfv1 assembler; it changes no NumberZ project file.
The original source, provenance and imported notices remain under `programs/`.

`check.py --library <local bridge>`, with NumPy available, checks all53 images,
irregular partitions, stereo,128-frame dry/wet alignment, stopband rejection,
echo time, pitch and all continuous Hold gestures. Add `--combined-library`
with the normal Rings/post-FX helper to check actual callback selection,
defaults, exact disable and Grime -> NumberZ -> Delay composition.
It also checks all53 live program transitions against an independent fade
calculation,53 rapid choices and twelve repeated bypass/Mix changes.
Live program changes fade out over5ms, load at zero stage gain, prime128
host frames, then fade in over5ms; normal POT edits never reload the program.
`build.py --sanitize-probe --output /tmp/numberz-probe` builds and runs the
public-only ASan/UBSan probe in the existing Linux build image. None opens audio.

The normal `tools/rings/build.py --library` embeds this processor in the existing
helper, and emits `NUMBERZ-LICENSE.txt` and `NUMBERZ-SOURCE.tar.gz`. The latter
contains the exact compiled core/API sources, MPL license, this adapter and all
program sources, images and metadata. Uncompiled upstream GUI/assets are omitted.
To build the standalone C API from that extracted source bundle on Linux:

```sh
c++ -std=c++20 -O3 -fPIC -shared -fno-exceptions -fno-rtti \
  -pthread -fno-sized-deallocation -Icore/include numberz/processor.cc \
  core/src/core/engine.cpp -o libgr1-numberz.so
```

These are component proofs. Combined GR-1 CPU, native saved-file workflows and
physical/listening acceptance require the instrument and are not established
by desktop builds or the silent probes.

## Profiling and matrix prototype

NumberZ converters share immutable phase tables; histories and core memories
remain private. LTO is enabled by default, without fast-math. Use `--no-lto`
for a controlled compiler comparison. The normal Rings/post helper build uses
the same optimized path. Table initialization can synchronize before audio;
processing performs no synchronization.

```sh
python3 tools/numberz/build.py --capacity-probe --output /tmp/numberz-capacity
python3 tools/numberz/capacity.py --probe /tmp/numberz-capacity \
  --output /tmp/numberz-capacity.json --instances 1 2 4 8
python3 tools/numberz/build.py --matrix-probe --output /tmp/numberz-matrix
/tmp/numberz-matrix
```

The capacity runner writes checked source/default inputs and JSON measurements.
The executable also supports `PROGRAM_RECORDS --profile PROGRAM_INDEX COUNT`
for a30-second virtual-audio steady workload. It never opens an audio device.
`check.py --reference-library <pre-optimization bridge>` requires bit-exact
audio for every program and control edits. The sanitizer probe also checks
eight concurrent first initializations and independent audio histories.

The matrix prototype checks real two-processor serial/parallel routing,
signed gains, gain ramps, causal feedback, stereo and sparse/dense port-grid
costs. The tested dimensions are research cases, not an instrument slot limit.
It is not yet the instrument's matrix page or saved graph.

## Converter layout comparison

The shared converter keeps each channel in its own mirrored history row.
This gives the ordered64-tap FIR contiguous channel loads. Its coefficients,
rational clocks, startup padding and every per-channel accumulation retain
their existing semantics. Rings, post-effects and NumberZ use this same path.

For a converter change, preserve the preceding header and compare complete
output bits, floating-point exception flags, emission clocks and all history
slots through startup, wraps and resets. The standalone diagnostic covers
all five production rate pairs and four rounding modes, with FZ off/on on ARM.
Build it with the production compiler and arithmetic flags; it opens no audio.

```sh
git show 91d416c:tools/dsp/converter.h > /tmp/gr1-converter-reference.h
c++ -std=c++20 -O3 -flto -fwrapv -pthread -fno-sized-deallocation \
  '-DGR1_CONVERTER_REFERENCE="/tmp/gr1-converter-reference.h"' \
  tools/dsp/converter_check.cc -o /tmp/gr1-converter-check
/tmp/gr1-converter-check
```

For ARM, use the target flags/sysroot from `tools/rings/build.py` and execute
the resulting public-only probe with the target loader. The reference header
is an explicit pre-change input. Full combined graph PCM and matched timing
remain the acceptance boundary for a performance claim.

## Native catalog programs

Preparation verifies the pinned images and emits one C++ function per image
in `core/src/core/native-programs.inc`. Each function calls the same
compile-time decoder and instruction implementation as the interpreter with
constant raw words. Forward SKP destinations become C++ labels. The existing
engine still owns all registers, clocks, delay and LFO state. Both paths share
the same sample entry and completion. The input and output converters retain
their original rates, filters and 128-frame alignment.

After a successful load, the engine compares all 128 words before selecting a
compiled function. Any other valid image executes in the interpreter. A failed
load that partially mutates the image clears the selection before mutation.
Debugging always steps individual raw words. Reset preserves the loaded image
and its selection.

`prepare.py` regenerates the include. The standalone build checks it against
the generator and current catalog, and the combined build runs preparation.
The source bundle includes the exact generated include, generator, verified
image bytes and original program sources alongside their licenses.

To observe actual compiled program selection and execution, build the
test-only instrumented core and run the normal differential checks:

```sh
python3 tools/numberz/build.py --core-library --native-trace --output /tmp/fv1-trace.dylib
python3 tools/numberz/core_check.py --library /tmp/fv1-trace.dylib \
  --reference-library /tmp/fv1-reference.dylib --native-trace
```

This build counts native samples and exposes the selected catalog index.
The release helper and timing probes contain neither diagnostic. For an
interpreter-only build, pass `--interpreter-only` to either the standalone
builder or the normal `tools/rings/build.py --library` command. This compiles
the current interpreter without the catalog functions.

`--conformance-probe` builds a public-core differential executable. Pass an
unmodified reference library, a native-trace candidate and the verified program
image file. The probe requires native execution witnesses; it checks both delay
models, debug/reset/error transitions, changed-image fallback and independently
calculated complete delay memory. Production reference-16 also covers every
POT threshold under four rounding modes, C floating-point exception flags and
FZ off/on, with an arithmetic witness for the FZ control.

```sh
python3 tools/numberz/build.py --core-library --reference-core --output /tmp/reference.dylib
python3 tools/numberz/build.py --core-library --native-trace --output /tmp/candidate.dylib
python3 tools/numberz/build.py --conformance-probe --output /tmp/core-conformance
/tmp/core-conformance /tmp/reference.dylib /tmp/candidate.dylib ui/assets/numberz/programs.bin
/tmp/core-conformance /tmp/reference.dylib /tmp/candidate.dylib ui/assets/numberz/programs.bin --ftz
```

Use `.so` on Linux. Add `--cross` to all three builds for the target ABI;
execute those ARM binaries only in a compatible ARM environment or QEMU with
the target sysroot. This loads the public FV-1 libraries only. Emulated times
are not Cortex-A53 performance measurements.

## FV-1 dispatch optimization

Preparation verifies the unchanged upstream archive, retains its engine as
`device-build/numberz/reference-engine.cpp`, and applies `core-performance.patch`
with zero fuzz. The decoder specializes ten common constant operand forms.
In normal interpreter audio it also executes adjacent WRAX register,0 and LDAX in
one dispatch and skips trailing unconditional SKP0 padding. Skips can still
land on either instruction. Debugging steps every raw instruction individually.
Before mutating a program, the loader clears the normal execution bound and
all store/load pairs. A partially applied rejected load retains upstream
behavior, including unknown instructions that have the same numerical values
as private dispatch codes.

Fixed-point products use 64 bits before the original shift. Compiled
coefficient products in (-1, 1] need no clamp because a Q1.23 input keeps the
result within Q1.23. A coefficient of -1 retains the positive endpoint clamp.
Multiplication of two Q1.23 words only needs the upper clamp. Each engine now
stores one 32,768-word delay array. Reference-16 writes clear the low eight
bits, so both models return their original signed Q1.23 delay words from a
common read path. This saves 64 KiB per engine. POT sanitization, per-sample
rounding, filters, clocks and converter histories retain their existing owners.

The source bundle includes the modified engine, pinned reference and patch.
`patch` must be available when preparing public sources.

```sh
python3 tools/numberz/prepare.py
python3 tools/numberz/build.py --core-library --output /tmp/fv1-core.dylib
python3 tools/numberz/build.py --core-library --reference-core \
  --output /tmp/fv1-reference.dylib
python3 tools/numberz/core_check.py --library /tmp/fv1-core.dylib \
  --reference-library /tmp/fv1-reference.dylib
```

Use `.so` on Linux. In an extracted source bundle, pass
`--programs assets/programs.bin` to the check. The check compares complete architectural/delay digests,
PCM, instruction traces, normal/debug interleaving, both delay models, reset
with/without delay clear, all53 programs, synthetic opcodes and rejected loads.
`--benchmark --program 2 --frames 2097152` times core-only blocks after warmup;
`--reverse` reverses the two variants for ABBA. Full host-rate measurements use
the existing capacity probe. These local measurements do not prove GR-1 capacity.
