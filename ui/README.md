# UI usage

Run `./ui/run.sh` from the source root. The desktop demo uses disposable state;
its file operations do not write instrument patch or performance files.
On macOS, `./ui/run.sh --bundle` prepares a local app linked to installed SDL2.

The waveform and grains stay visible on Main. Patch contains Macros, Play, Timing,
Shape, FX, Voices, Keys, Matrix, LFO 1 and LFO 2. Sample contains Record
and Sample. Perf contains Performances, Presets, Parts, Files and System.

The physical Select encoder moves focus; Select enters or grabs. Turning a
grabbed numeric field changes its value; Select keeps it and Escape restores it.
Escape returns to a page strip, then Main. Shift+Escape returns directly to Main.
Load and Save open the browser and Save sheet. Loss confirmations begin on
Cancel; NES capture assignment opens on OK.
Shift+Patch, Shift+Sample and Shift+Perf open their roots. The first physical
encoder report establishes a reference after startup and does not move focus.

Pressing either LFO's DEST button immediately shows its selected target, even
at zero Amount. Amount edits that target; other nonzero destinations stay active.
DEST, Amount, LFO Frequency and window Sides/Tilt/Curve show their values in
the large amber readout for 1.5 seconds after the last change. LFO shape changes
show the waveform name and a larger shape icon for the same time, also in menus.
The selected destination remains visible below the LFO after the readout clears.

System > DSP meter enables the bottom status area's DSP percentage, load rail
and peak marker.

## Performance macros

The first Patch tab holds four macros, each with up to four relative targets and
an optional LFO. Routes edits the destinations and amounts; LFO edits enable,
shape, rate and depth. Available shapes are Sine, Triangle, Ramp up, Ramp down,
Square and Random (eight held values repeating each cycle). On Random's LFO
page, Regenerate makes a new sequence for that macro. The seed saves with the
patch; Rate sets full loops per second. The physical knobs remain the base
settings while macros add movement.

On this page, Patch toggles mapping: turn a supported physical knob to assign
its relative amount, then Patch keeps or Escape cancels. Select while mapping
toggles the whole macro between unipolar (0 to 100) and bipolar (-100 to 100).
Routes also offers this same whole-macro Polarity choice directly.
Both the routes and the LFO share that polarity. Unsupported controls are silent.

Perf toggles A/D/S/R between envelopes and macros 1/2/3/4. Entry keeps the macro
values until a slider moves, then the value follows immediately. The four
controls occupy the bottom strip with all parts visible. Perf or Escape returns
the envelope controls with pickup; arrows point toward each saved value.
Knob pickup uses turn arrows and current/target markers across the macro page
and moved-control readout; sliders use arrows along their physical travel.

Hold a native LFO's DEST and turn a supported knob to edit its modulation
amount without moving the base. A short DEST tap still cycles. The native
engine's destination list is retained; Scan and Resonance are not native targets.

Patch's A/B comparison holds two temporary versions of settings for the same
sample. It is separate from saving the patch to disk.

## Hidden NES sampling

Hold Shift+Escape for two seconds to open the library. Choose Sound playground
or supply supported .nes files in Internal/user/nes or USB/nes. The active
FCEUmm core supports many NES/Famicom files, not every ROM; arcade VS files,
battery saves and game save states are unavailable. No third-party ROMs ship.

Presets 1/2/3/4 are Up/Down/Left/Right, 5/6 are B/A, and 7/8 are Select/Start.
Preset buttons provide taps. Hold LFO 1/2 DEST for Left/Right, Bank 1/2 for
Up/Down and Bank 3/4 for B/A (run/jump in Mario). LFO 1/2 Shape remain alternate
B/A buttons. Releasing one alternate keeps another held button active.
Patch hides/shows instructions and enlarges the game view. USB X or desktop H
also toggles it. The large slider also moves left/right. USB gamepads work
alongside the panel. Direction buttons override the slider while held.
Save starts/stops a take, Play pauses, Load opens the library and Escape
returns to the synth. USB left/right shoulders capture/pause; Guide or
Back+Start returns. Monitoring uses the GR-1 output while capturing.

Takes are mono 44.1 kHz, 16-bit WAV, up to 60 seconds, saved under
Internal/user/samples/NES Captures with unique names. After saving, press
Sample to use the latest capture, then press Select on the default OK. Load
also confirms directly. USB Y or desktop U opens the same confirmation.
The library's Use capture in current patch action remains available. Failed saves
retain the take for retry while the app remains running. Desktop emulation and
capture stay silent. Smooth game audio, panel play and the controller-style
layout were confirmed on a GR-1. USB gameplay, native assignment of a new take
and broader capture/return checks remain. CV inputs retain their native handling
and do not trigger knob pickup.

Build the emulator before Rust checks:
`python3 tools/nes/build.py --output ui/target/debug`. The normal run script
prepares its release worker automatically. No desktop audio device is opened.

## Desktop preview

For desktop panel preview, use `./ui/run.sh --panel-preview`. F1, F2 and F3
open Patch, Sample and Perf, F4 returns to Main; arrow keys turn Select and
Enter presses it. Escape returns. F5/F6 stand in for Load/Save. Hold Shift
for alternate panel actions. Number keys 1-8 edit Position, Size, Spray, Density,
Scan, Pan spray, Loop start and Loop end on Main; Shift selects alternate roles. Space
toggles demo Play. The name editor accepts desktop keyboard text.

The default is Dark at 50% brightness; saved preferences take precedence.
System > Appearance selects Light or Dark. Brightness dims pixels, not the
hardware backlight. Desktop preferences persist separately from the demo.
`GR1_UI_SETTINGS` selects a preference file; `--theme light` or `--theme dark`
overrides startup appearance for one run. `--theme white` remains accepted for
compatibility. `GR1_UI_FONT` selects a regular
TrueType font; bundled DejaVu Bold and Condensed fall back to the regular face
if unavailable. Their full license is in [fonts/LICENSE-DejaVu.txt](fonts/LICENSE-DejaVu.txt).

F12 captures the framebuffer in the OS temporary directory. `--captures DIR`
writes demonstration frames. `--benchmark-render 600` measures desktop drawing
without engine calls or display presentation. Synthetic waveforms and motion
are demonstration only. Never run device mode on a Mac, generic Pi or emulator.
