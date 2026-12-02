# GR-1 Phoenix usage

## Modules: Routing and module stops

On Main, Patch steps through every enabled module the chain plays: each press
shows a small version of the next module in the right-hand column, its
controls on the big faders as in Modules, while the waveforms stay; the
press after the last returns to Main. The column names the module, its place
in the cycle and what the next press shows. Perf toggles macro faders.
Escape restores ordinary controls with pickup. Main's bottom bar shows the
chain's modules, lit when on: Select selects one, turning moves along them,
Select switches the selected one on or off and Escape lets go. Shift+Patch
opens the page bar; choose Modules.

Modules is one bar: Routing first, then each module the chain plays (Drift,
Scatter and Envelope always). Turn the bar to see each module's full face;
Select enters its controls and Escape returns to the bar. Shift+Select on a
stop, or on a station or Modulation entry in Routing, switches that module on
or off at once; off modules are dimmed on the bar. Leaving Modules
keeps your place: it reopens on the same stop. Browsing alone does
not change sound. Shift+Escape returns to Main.

Routing shows the audible effect chain. Its top row is the chain name, + Add,
Connect existing, Save as and, once you have changed the chain, Revert, named
after the chain it returns to. Select the chain name and turn to preview a
chain: Original (the stock GR-1 sound, every Phoenix module off), Linear (the
fixed chain with your current module settings), Ambient Wash, Resonant Pluck,
Lo-fi Grime, Reverb Send, Serial Echo, Parallel Space, Dual Resonators, or one
you saved. Select loads it; Escape keeps the current sound. Each preset
switches its modules on. Select a module in the chain, or Drift, Scatter or
Envelope on the Modulation line, to open its controls; Escape brings you back
to it.

Each module's face has a Routing button beside its On switch (Delay/Reverb has
one per half). It opens Add after, Add beside (in parallel), Take out of chain,
and its connections with their levels. Add opens a picker with unconnected
modules first, then every FX program; Select connects the module there and
switches it on. A new parallel branch starts at 50%. Take out joins the
module's inputs to its outputs and keeps its settings, so it can be added
back; Connect existing on Routing lists such modules. Changes are live; Revert
undoes everything since the chain was loaded or saved, even after you leave
Modules.

Save as names a reusable chain. An existing name offers Replace or Cancel.
Save the performance to keep the whole module setup with it.

The fixed chain is native effects, Resonate, Breathe, Bands, Grime, FX 1,
Delay and Reverb. Breathe offers Comp/Vactrol/Follow and linked controls;
optional Scatter EXCITE connections supplement audio self-excitation. FX
programs have named controls and program-specific gestures. Connection
Channels allows signed and crossed stereo routing; Resonate also has Out/Aux.

The primary controls retain CV, macros and learned MIDI CC assignments. Added
FX instances and Resonate 2 have independent direct controls and CV
connections; Resonate 2 also has its own Scatter Trigger mask. They do not
inherit the primary instance's assignments.

Capture, the third Sample page (Shift+Sample, then Shift+Sample twice more),
records the processed stereo mix. Record, Stop and Use take save and assign a
take through the existing replacement confirmation. Takes are limited
to 30 seconds. Save the performance to retain the shared module controls and
routes. All eight Drift/Scatter CV outputs can connect to all 40 supported
primary controls: 320 distinct continuous connections. The old indexed routes
retain compatibility space for repeated legacy pairs. Each macro has four
destinations. Processing capacity still depends on the patch and the device.
On Drift/Scatter, scroll past an output jack through its connected targets;
the two-line window follows focus and shows the total. The full selected name
and signed depth appear above the source graph. Select edits depth in place;
Escape restores it. Keeping zero removes that connection and selects its jack.

See the release notes for known limits.


Run `./ui/run.sh` from the source root. The desktop demo uses disposable state;
its file operations do not write instrument patch or performance files.
On macOS, `./ui/run.sh --bundle` prepares a local app linked to installed SDL2.

The waveform and grains stay visible on Main. Patch contains Macros, Modules, Play,
Timing, Shape, FX, Voices, Keys, Patch Mod, LFO 1 and LFO 2. Sample contains
Record, Sample and Capture. Perf contains Performances, Presets, Parts, Files and System.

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
controls occupy a separate right-hand panel on Main, keeping all part
waveforms visible; other pages retain their compact strip. Perf or Escape returns
the envelope controls with pickup; arrows point toward each saved value.
Knob pickup uses turn arrows and current/target markers across the macro page
and moved-control readout; sliders use arrows along their physical travel.

Hold a native LFO's DEST and turn a supported knob to edit its modulation
amount without moving the base. A short DEST tap still cycles. The native
engine's destination list is retained; Scan and Resonance are not native targets.

Patch's A/B comparison holds two temporary versions of settings for the same
sample. It is separate from saving the patch to disk.

## NES sound tool

Hold Shift+Escape for two seconds and select Sound playground. Presets 1-4
select Pulse 1, Pulse 2, Triangle or Noise. Turn Select to choose a parameter,
press to edit, then Select keeps or Escape cancels. For a selected pulse,
presets 5-8 choose 12.5%, 25%, 50% or 75% duty.

Sides controls the selected pitched channel's pitch and Tilt its fine tuning;
on Noise, Sides controls rate. A and D control the two pulse levels, S controls
the triangle gate, and R controls noise level. Curve is unused. The screen
labels the active bindings. Play pauses, Save starts/stops capture, Sample
uses the take, Load opens the game library and Escape returns to the synth.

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
System > Appearance selects Dark, Slate, Slate Mono, Matrix, Synthwave,
Blueprint, Panel Dark, Panel or Light, ordered from dark to light; Matrix, Panel and Slate draw with the bundled JetBrains Mono, Barlow
and Inter (SIL Open Font License, in `fonts/LICENSE-*.txt`). Each skin also
has its own interface (wires, plates and dials);
Dark and Light keep the classic one. Brightness dims pixels, not the
hardware backlight. Desktop preferences persist separately from the demo.
`GR1_UI_SETTINGS` selects a preference file; `--theme` with a skin name
(`light`, `dark`, `slate`, `slate-mono`, `panel`, `panel-dark`, `matrix`, `synthwave`, `blueprint`)
overrides startup appearance for one run. `--theme white` remains accepted for
compatibility. `GR1_UI_FONT` selects a regular
TrueType font; bundled DejaVu Bold and Condensed fall back to the regular face
if unavailable. Their full license is in [fonts/LICENSE-DejaVu.txt](fonts/LICENSE-DejaVu.txt).

F12 captures the framebuffer in the OS temporary directory. `--captures DIR`
writes demonstration frames. `--benchmark-render 600` measures the real
App/Painter input/render path with disposable demo signals, without device
engine calls or display presentation. `--benchmark-scene all` visits Main,
module faces/all53 NumberZ programs and Matrix layouts; `--benchmark-phase`
selects steady, focus, edit or Matrix arm/level/channel/return. JSON includes
scene witnesses, preparation and wall percentiles. `--benchmark-capture DIR`
writes complete RGBA/hit/control files as validation only, with throughput
fields null. Benchmark options reject `--device` before any engine loading.
Synthetic waveforms and motion are demonstration only. Never run device mode
on a Mac, generic Pi or emulator.


## Added-instance CV and triggers

Select a Drift/Scatter source on its face, Escape to the Modules bar, and
open the second Resonate's or an added FX's stop. Select a continuous control
and turn Select for its signed depth; Select keeps and Escape restores only
that connection. Patch finishes patching. Base settings remain independent.
Resonate 2's Trigger socket accepts T1/T2/T3 independently of Resonate 1;
audio-onset excitation remains available.

Source faces list links by instance and control name. Select a link to edit
inline; zero removes it when kept, while Escape restores it. Removing an
instance removes only its own links. Shared saves stable node identities with
the performance. Existing primary CV, macro and MIDI identities retain their
meanings; added faces do not offer primary-indexed MIDI Learn or macro actions.


## Envelope audio follower

Choose Modules > Envelope for an audio-driven modulation source independent
of Breathe. Enable it, choose Source, and set Attack (Sides), Release (Tilt)
and Sensitivity (Curve). Input and envelope feedback comes from the audio
consumer. Select the output jack to arm Envelope; select a supported control
on a primary or added module to edit signed depth. Select keeps, Escape
restores the connection, and Patch finishes. The Envelope face lists named
links for inline editing; keeping zero removes a link.
New performances start Off with Granular selected, Attack 10 ms, Release
150 ms and Sensitivity 0 dB.

Granular, processed Output and faithful primary Resonate Mix/Out/Aux taps are
available. Stable matrix-node taps are Unavailable in Fixed mode and Missing
if removed; they feed silence and release toward zero. A selected Matrix node
can run for analysis without an audible output route. Save the performance
for settings and routes; detector history is transient. Off clears the source
without removing authored settings. Envelope does not offer MIDI Learn or
macro assignment. Desktop mode shows
No audio consumer when no real processing is running.
