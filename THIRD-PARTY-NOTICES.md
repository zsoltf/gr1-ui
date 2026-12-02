# Third-party notices

The source license covers authored source only and grants no rights to vendor
firmware, synthesis engine, factory content or system image. Those inputs are
obtained privately from the manufacturer and are absent from this export.

Bundled DejaVu Sans Bold and Condensed 2.37 retain the complete Bitstream Vera
and Arev notices in [ui/fonts/LICENSE-DejaVu.txt](ui/fonts/LICENSE-DejaVu.txt).
The Matrix, Panel and Slate skins draw with JetBrains Mono 2.304, Barlow 1.408
and Inter 4.1, compiled unmodified into `gr1-ui` under the SIL Open Font
License 1.1; their copyright notices and licenses are in
[ui/fonts/LICENSE-JetBrainsMono.txt](ui/fonts/LICENSE-JetBrainsMono.txt),
[ui/fonts/LICENSE-Barlow.txt](ui/fonts/LICENSE-Barlow.txt) and
[ui/fonts/LICENSE-Inter.txt](ui/fonts/LICENSE-Inter.txt).
The source also includes photos of the redesigned interface.

The earlier neso source is retained under `ui/vendor/neso` for reference and
rollback and is not compiled into this build. The preceding TetaNES license
is retained with its historical source reference; it is no longer a dependency.
Other Rust crate sources are not bundled. UI downloads include full dependency license
texts in `DEPENDENCY-LICENSES.txt`, alongside the font and SDL licenses.
Exact resolved versions are in
[ui/Cargo.lock](ui/Cargo.lock). Retrieve their complete license inventory with:

```sh
cargo metadata --locked --format-version 1 --manifest-path ui/Cargo.toml
```

NES emulation uses the separate FCEUmm worker process, pinned to
[ac0d00a7fc01166f84c7bac01d1084ebfd2b865e](https://github.com/libretro/libretro-fceumm/tree/ac0d00a7fc01166f84c7bac01d1084ebfd2b865e).
FCEUmm is GPLv2 and is not linked into the Rust synth host. Binary downloads
include its exact complete upstream source as `nes/fceumm-source.tar.gz`,
its `nes/COPYING` license, the exact applied `nes/ppu-palette-cache.patch`,
and the helper source as `nes/bridge.c` (MIT).
The build script documents the archive hash and compiler commands. The built-in
sound playground is original project code; no third-party ROMs are bundled.

The inventory includes dependencies beyond MIT/Apache-2.0: `sdl2` and
`sdl2-sys` declare MIT and Zlib licensing; `libloading` uses ISC; `foldhash`
and `zlib-rs` use Zlib; `unicode-ident` declares
`(MIT OR Apache-2.0) AND Unicode-3.0`. Respect each crate's own notices when
redistributing builds. SDL2 itself uses the Zlib license; private device
packaging includes its license and the image's font copyright.

Python build/inspection dependencies are pinned in
[tools/device/requirements.txt](tools/device/requirements.txt); their packages
and system build tools are installed separately and are not bundled here.

Mutable Instruments Rings, Tides 2, Marbles and Streams firmware DSP by
Emilie Gillet is pinned by `tools/rings/prepare.py` and built as the separate
`lib/libgr1-resonator.so` helper. The source retains the upstream MIT notices;
binary downloads include the collected complete notices in
`lib/RINGS-DSP-LICENSE.txt`. The Breathe analogue signal path is a software
model around the original Streams controllers, not a hardware-exact replica.
No proprietary GR-1 engine is included in a UI-only download.

The 53-program FX library uses the original Spin FV-1 Emulator at
`b12e26e50c274de88f967a9fe25f6c262e35d7da` under MPL-2.0. The core is built
into the same DSP helper; its complete compiled core sources and the adapter
are included in `lib/NUMBERZ-SOURCE.tar.gz`, with notices in
`lib/NUMBERZ-LICENSE.txt`. The source export carries all 53 program images,
their assembly sources and exact source/image hashes. Imported Otherworld
programs retain their MIT notice and bit-rot programs their EPL-1.0 notice in
`tools/numberz/programs/licenses/`; `tools/numberz/provenance.json` identifies
their original sources and licenses. These notices remain separate from the
authored project's source license.
