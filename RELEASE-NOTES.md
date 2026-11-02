# GR-1 UI 0.2.0-rc.1 (unreleased)

Four performance macros add relative movement to your patch, with hands-on
mapping and an independent LFO for each macro.

- Macros is the first Patch tab. Each macro controls up to four destinations;
  target names and large LFO plots keep the movement visible.
- Press Patch on the Macros page to map actual knobs without changing their
  base settings. Press Patch again to keep, or Escape to cancel.
- Press Perf to play the four macros with the A/D/S/R sliders. Values respond
  on movement; the compact strip keeps all four parts visible. Perf or Escape
  returns the sliders to their envelope roles with directional pickup arrows.
- Select during mapping switches the whole macro between unipolar and bipolar.
  The same Polarity choice is directly available in Routes.
  Signed controls show a center zero and fill in either direction.
- Consistent graphical pickup arrows replace text chevrons after mapping.
- Each macro has its own optional Sine, Triangle, Ramp up, Ramp down, Square or
  Random LFO. Random repeats eight held values per cycle; Regenerate creates
  a new sequence, and its seed saves with the patch.
- Hold either native LFO's DEST and turn a supported knob to assign its amount.
  Ordinary DEST taps still cycle. Unsupported controls are ignored quietly.
- Same-sample A/B comparison keeps two temporary versions of patch settings.
- Clearer modulation routes and a more visible DSP percentage, rail and peak.
- Hidden NES mode includes an original sound playground, panel and USB-gamepad
  controls, WAV capture and Use capture in current patch. Hold Shift+Escape for
  two seconds to enter. FCEUmm handles supported user-supplied ROMs; no
  third-party ROMs are included. Desktop mode stays silent. Sample directly
  opens assignment with OK selected. Hold LFO 1/2 DEST for Left/Right and
  Bank 3/4 for B/A; Shape B/A remain alternates. Direction buttons take
  priority over the slider. Save starts/stops capture, and Patch toggles
  instructions and a larger game view. CV inputs avoid false knob pickup.

This candidate is prepared for testing and screenshots, not published. The
installed GR-1 received positive feedback on the latest macro displays. Earlier
instrument checks confirmed direct macro faders, their compact strip, the first
Patch tab and normal DEST cycling. Repeating Random, Regenerate, seed recall,
whole-macro polarity and pickup graphics were confirmed. NES audio is smooth
on the tested games, and the controller-style panel layout was accepted while
playing Mario. Broader macro sound/recall, A/B sound comparison, USB gameplay,
native use of a captured take and broader workflows still need instrument checks. Native LFO assignment retains the engine's target
limits; it does not add Scan or Resonance as native LFO targets.

The original sound engine and official firmware 3.4.4 target are retained.
The website currently serves 0.1.1; this candidate does not change that release.

## 0.1.1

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

## 0.1.0

The first public release of the redesigned GR-1 interface, retaining the original
Tasty Chips sound engine and physical controls.

- Dedicated Sample, Patch and Performance pages with waveform and grain feedback.
- Responsive Sample, Patch and Performance loading menus.
- Light and Dark appearance; fresh settings start in Dark at 50% brightness.
- Existing appearance preferences survive the firmware 3.4.4 data-layout change.
- Browser preparation for installation through the normal USB firmware updater.

Install from the [website](https://zsoltf.github.io/gr1-ui/), following the
[short guide](README.md#install). You supply the official firmware file locally;
this project distributes no proprietary firmware or sound engine.

## Tested scope

USB installation and redesigned startup were observed on a Pi 3 Model B Plus
GR-1 running official firmware 3.4.4. Sound, screen and physical controls have
been checked in use. The control-feedback update passed desktop and ARM
builds, renderer and panel-event checks, and a native preview before the
instrument trial. Software tests substitute readback state for physical input.

USB recovery-file startup, a full power-off boot and exhaustive recording,
backup and save/recall workflows remain unverified on hardware. Testing covers
one instrument, not every GR-1 hardware revision. Back up your sounds first.
