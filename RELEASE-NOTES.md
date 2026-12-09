# GR-1 Phoenix 0.2

GR-1 Phoenix continues the GR-1 UI project and is released as a preview while
it is tested. The original GR-1 granular engine, the firmware 3.4.4 target and
saved data are retained.

## 0.2.2

- Phoenix accepts the same GR-1 boards official firmware 3.4.4 supports:
  Raspberry Pi 3 Model B Plus (tested), and Pi 3 Model B, Pi 4 Model B, Compute
  Module 3, Compute Module 3 Plus and Zero 2 (untested), by device-tree model
  or CPU revision.
- Phoenix finds performances in folders named `performance1` to
  `performance9`, as the original interface names new slots. Such a folder as
  the current performance stopped Phoenix at startup.
- Phoenix loads damaged or unexpected data as the original interface does, at
  startup and in **Load > Patch** and **Revert**. Individual out-of-range or
  malformed patch and multi settings are repaired in place instead of resetting
  the whole patch; a missing or unreadable performance, patch or setting loads
  its defaults; a preset folder with several patch files uses the first; a
  missing sample is replaced by the folder's first supported audio file (`.wav`,
  `.avr`, `.ogg`, `.flac`, `.aiff`, `.aif`), else silence. A notice names each
  replacement, and nothing is changed on disk until you save.
- The Phoenix logo appears immediately on startup, and GPT-formatted USB sticks
  with an unmounted `EFI` partition no longer add a 30-second startup wait. If
  Phoenix cannot start—including an unsupported board, a failed file check or a
  runtime error—the GR-1 saves `gr1-phoenix-log.txt` to the USB stick and
  internal storage (and copies an internal log onto a `gr1-use-original.txt`
  recovery stick), shows runtime startup errors on screen, and starts the
  original interface instead of a black screen.
- Every place in the Phoenix source that could stop it was checked. Fixed:
  eight or more update files on a USB stick stopped every start (Firmware now
  lists the six newest); a patch with a negative slider range stopped Phoenix
  when a voice pitch was edited; an oversized settings, performance or patch
  file now loads defaults with a notice; optional UART read gating and transient
  frame errors degrade without stopping synthesis.
- Lower DSP load when running all four parts and the shared modules together:
  faster sample-rate conversion, 44.1 kHz Delay/Reverb, block-rate post-effects
  and Envelope follower, lock-free routing updates, and keeping VideoCore
  display worker threads on CPU 0 away from synthesis.
- Stale panel serial bytes queued on `/dev/ttyAMA0` before synthesis starts are
  flushed on startup, so restarting the GR-1 cannot alter the focused part's
  loaded patch.

## 0.2.1

- The startup check also accepts a Raspberry Pi 3 Model B; it is untested
  there. Other boards keep the original interface.

## New in 0.2

- **Modules:** one bar, Routing first, then each module in the chain, on or
  off, with its full face; Shift + Select switches a module on or off. Serial
  and parallel effect chains with nine presets, including Original (the stock
  sound), edited from Routing and each module's face (add after, add beside,
  take out, Revert) and saved by name. Mix capture is a Sample page.
- **Processing:** Resonate, Drift, Scatter, Breathe, Bands, Grime,
  Delay/Reverb, Envelope and 53 FV-1 effect programs, chosen by category.
  Add FX creates further independent instances.
- **Main:** the bottom bar shows the chain's modules; Select picks one,
  turning moves along them, Select switches it on or off and Escape lets go.
  Patch steps through the playing modules on the big faders while the
  waveforms stay visible.
- **Macros:** 4 per part, each with its own dedicated LFO and up to four
  destinations, mapped by pressing Patch on Macros and turning a knob; Perf
  puts them on A/D/S/R with pickup on return.
- **Modulation and capture:** Drift, Scatter and Envelope patch to supported
  controls with signed depth; mix capture records up to 30 seconds of the
  processed mix.
- **Skins:** Dark, Light, Slate, Slate Mono, Matrix, Synthwave, Blueprint,
  Panel and Panel Dark. Beyond colour, most change the lettering, plates,
  dials and cables; Dark and Light keep the classic look.
- **One interface:** shared header and footer on every page; orange corner
  brackets mark focus and close into a frame while a value is being edited.
- **Sound tools:** a sound playground and sampling from user-supplied NES
  games (hold Shift + Escape for two seconds).

## Known limits

- Tested on GR-1 units with a Raspberry Pi 3 Model B Plus; Pi 3 Model B, Pi 4
  Model B, Compute Module 3 / 3 Plus and Zero 2 are accepted as in firmware
  3.4.4 and untested. Processing capacity depends on the chosen effects, routes
  and granular load.
- FX programs load on Select. Changing between processor sets briefly fades.
- Added FX and Resonate instances have their own CV; MIDI and macro
  assignments address the first instances.
- No firmware, engine, games or sounds are included. You supply the official
  firmware file; the USB update you prepare stays private. Back up your work
  before installing.

Install from the [website](https://zsoltf.github.io/gr1-ui/phoenix/), following
the [guide](README.md#installation); [UI usage](ui/README.md) covers the controls.

## Earlier GR-1 UI releases

### 0.1.1

Clearer feedback from the physical LFO and grain-window controls.

- Pressing DEST immediately shows the newly selected target for either LFO,
  including when Amount is zero. The target remains visible below the LFO.
- Turning Amount shows the selected target and signed amount in the large
  amber readout. Other active modulation destinations remain active.
- LFO Frequency and window Sides, Tilt and Curve now show their large readouts.
- Changing either LFO's shape shows its name and a larger amber waveform icon
  for 1.5 seconds, including in menus.
- Removed the redundant "Dest" prefix from the small LFO target labels.

The updated controls were tested on a GR-1 running official firmware 3.4.4;
both LFO shape buttons were confirmed on the instrument. The sound engine,
saved sounds and firmware target are unchanged.

### 0.1.0

The first public release of the redesigned GR-1 interface, retaining the original
Tasty Chips sound engine and physical controls.

- Dedicated Sample, Patch and Performance pages with waveform and grain feedback.
- Responsive Sample, Patch and Performance loading menus.
- Light and Dark appearance; fresh settings start in Dark at 50% brightness.
- Existing appearance preferences survive the firmware 3.4.4 data-layout change.
- Browser preparation for installation through the normal USB firmware updater.

Install from the [GR-1 UI website](https://zsoltf.github.io/gr1-ui/). You supply
the official firmware file locally; this project distributes no proprietary
firmware or sound engine.
