# GR-1 Phoenix 0.2

GR-1 Phoenix continues the GR-1 UI project and is released as a preview while
it is tested. The original GR-1 granular engine, the firmware 3.4.4 target and
saved data are retained.

## 0.2.1

- Phoenix also starts on GR-1 units with a Raspberry Pi 3 Model B. It is
  untested there and has less processing headroom than on the 3 Model B Plus
  (1.2 GHz instead of 1.4 GHz), so heavy routing may need lighter settings.
  Other boards keep the original interface.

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

- Built for GR-1 units with a Raspberry Pi 3 Model B Plus; the 3 Model B is
  untested and has less headroom. Processing capacity
  depends on the chosen effects, routes and granular load.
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
