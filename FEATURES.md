# GR-1 Phoenix features

Phoenix is an alternate firmware for the GR-1. It keeps the original granular
engine and adds a new interface, 8 new modules, 53 effects, serial and parallel
routing, modulation and 4 macros per part. This list covers version 0.2;
current limits and deferred work are at the end.

## Main screen

- Waveforms with live grains for every playing part, each showing its own
  sample, with the focused part highlighted.
- A right-hand column with the amplitude envelope, grain window, both LFOs
  with their destinations, CV routes and the four macro sliders.
- Patch steps through the playing modules on the big faders, showing a small
  version of each in the right-hand column while the waveforms stay visible;
  the press after the last returns to Main.
- The bottom bar shows the chain's modules. Select picks one, turning moves
  along them, Select switches it on or off and Escape lets go.
- Optional DSP meter with percentage, load rail and peak.

## Controls and navigation

- Designed around the GR-1's Select encoder, buttons, knobs and seven sliders;
  no touchscreen required.
- The same keys everywhere: turn to move, Select to enter, edit or keep,
  Escape to cancel or go back. Shift + Escape returns to Main from any menu.
- Fader assignments are shown beside the controls. A moved control shows a
  large temporary readout, and displaced faders pick up on return, with
  direction and target markers, instead of jumping the setting.
- Nine skins (Dark, Light, Slate, Slate Mono, Matrix, Synthwave, Blueprint,
  Panel, Panel Dark). Beyond colour, most change the lettering, plates, dials
  and cables; Dark and Light keep the classic look. Brightness dims the
  rendered image, not the hardware backlight.

## Modules and routing

- Modules is one bar: Routing first, then a full page for each module in the
  chain, on or off. Turning previews each page, Select enters its controls,
  Escape returns to the same stop and then to where you came from, and
  Shift + Select switches the module on or off.
- Nine factory chains: Original (the stock GR-1 sound), Linear, Serial Echo,
  Parallel Space, Dual Resonators, Ambient Wash, Resonant Pluck, Lo-fi Grime
  and Reverb Send, each with its FX programs, settings and connections.
  Turning previews a chain, Select loads it and Escape keeps the sounding one.
- Linear keeps the native effects and current settings, followed by Resonate,
  Breathe, Bands, Grime, FX 1, Delay and Reverb.
- Stereo serial and parallel routes drawn with named modules, signal lines,
  branch gains and program names. The sounding chain is edited directly, with
  Keep and Cancel.
- Connection editing with removal, signed gains and crossed left/right
  channels. Resonate has separate Mix, Out and Aux connections.
- Add after or Add beside any module, or add an FX unconnected; each added FX
  has its own program, controls, mix and CV routes. A second Resonate has its
  own settings, modulation and Scatter triggers. Take out of chain removes a
  module, and Revert returns to the saved chain.
- Modules taken out of the chain leave the diagram and stay available through
  Connect existing.
- Save chains by name, replace them, and recall them in any performance.
  Saving a performance keeps its complete processing setup.
- Switching to a different set of processors fades briefly instead of running
  both chains at once.

## Sound modules

| Module | What it adds |
| --- | --- |
| Resonate | Rings-derived Modal, Sympathetic and String models; 1/2/4 voices; Structure, Brightness, Damping, Position, Pitch, Mix and Width; bypass, live modulation markers and separate output and trigger connections. |
| Resonate 2 | A second resonator with independent settings, routing, CV and trigger mask. |
| Breathe | Streams-derived stereo Comp, Vactrol and Follow modes; independent L/R processing, linked controls, detector sensitivity and optional Scatter EXCITE inputs alongside normal audio excitation. |
| Bands | Three resonant band-pass bands, each with frequency, resonance and level, plus overall mix. |
| Grime | Drive and noise, noise tone and frequency, Low-pass/Band-pass choices and wet/dry mix. |
| FX 1, FX 2, ... | A 53-program FV-1 library chosen by category, with program names and descriptions, three controls, wet/dry mix and program gestures. Added instances stay independent. |
| Delay/Reverb | Delay time, feedback and mix; reverb time, damping and mix, with grouped slider assignments. |

Every module page shows its fader bindings and live feedback.

## Modulation

- Drift: a Tides 2-derived generator with four related outputs, rate, slope,
  shape, smoothness and shift controls, and live waveforms.
- Scatter: a Marbles-derived source with four continuous outputs, three
  trigger outputs, bias, spread, steps, jitter, looping, seed and regeneration.
- All eight Drift and Scatter outputs can reach all 40 supported primary
  controls: 320 source/destination pairs. Resonate 2 adds 56 pairs and each
  added FX 32, without drawing on a shared pool of route slots; processing
  capacity still limits what plays at once.
- Patch from the source to named controls with signed depth, cables that show
  their endpoints, and inline editing of existing connections. Keeping zero
  removes a route; Escape restores it.
- Scatter T1/T2/T3 trigger each resonator independently. Breathe can also take
  trigger excitation without needing it for normal audio response.
- Envelope: an audio follower with Attack, Release and Sensitivity, live
  input and envelope display, and signed destination routes. Sources include
  Granular, the processed Output, Resonate Mix/Out/Aux and routing-node taps;
  an unavailable source is named and releases toward zero.
- MIDI Learn for supported Resonate, Drift, Scatter, effect controls and route
  depths, saved with the performance.
- Hold the native LFO DEST and turn a supported knob to set that destination's
  amount while keeping its base. A short DEST tap keeps native cycling.
- Modules, routing and their modulation belong to the performance and are
  shared by all parts.

## 4 macros per part

- Each part's patch has four macros, each with up to four destinations and its
  own dedicated LFO. Values, destinations, polarity, LFO settings and the
  Random seed are saved with the patch.
- A four-column Macros overview with manual values, live output, destination
  names, LFO traces and direct Routes and LFO access.
- Relative destinations: the knob stays the base value and the macro adds an
  offset. The Routes editor shows signed amounts and the base and result.
- Unipolar or bipolar operation for each macro, shared by its manual value and
  LFO; bipolar macros have an explicit zero point.
- LFO shapes Sine, Triangle, Ramp up, Ramp down, Square and Random, with rate
  and depth. Random plays a repeatable eight-step sequence with Regenerate.
- Mapping: on Macros, press Patch, turn a supported knob to set its amount
  (shown as base and result at full macro), then press Patch to keep or Escape
  to cancel. Select switches polarity.
- Perf puts macros 1-4 on the A/D/S/R sliders, and Main's right-hand column
  shows them with targets and values. Values stay until a fader moves; leaving
  Perf restores the envelope through pickup.
- Macros can reach the shared modules as well as the part's own controls.

## Capture and sound creation

- Record the processed stereo mix after the effects for up to 30 seconds.
- Record, Stop and Use take with elapsed time and take status on the mix
  capture page (the third page of Shift + Sample) and on Resonate's page.
- Save a take and assign it to the current granular patch through an explicit
  replacement confirmation, allowing processed sounds to become new material.
- Keep the original sample workflows for recording, sample selection, trimming,
  looping and editing, with visible waveform/context and physical navigation.

## NES sound tool and sampling

- Hold Shift + Escape for two seconds to open the NES sound tool.
- Built-in Sound playground with Pulse 1, Pulse 2, Triangle and Noise channels.
- Channel selection, pulse duty/waveform choices, pitch, fine tuning, noise rate,
  levels and a live audio scope, with the active physical bindings labelled.
- Dedicated fader control of the two pulse levels, triangle gate and noise level.
- Pause/resume, capture, use take, game library and return-to-synth controls.
- User-supplied supported NES/Famicom ROMs from internal storage or USB, using
  a separate FCEUmm worker. No third-party ROMs are supplied.
- Panel and USB-gamepad controls, including held directions/actions, optional
  on-screen instructions and an enlarged game view.
- Audio monitoring on the GR-1 and mono 44.1 kHz, 16-bit WAV captures up to
  60 seconds, saved under unique names.
- Direct assignment of the latest NES capture to the current granular patch,
  plus a library action for using the saved capture.
- Return control pickup prevents displaced gameplay controls from jumping the
  synth parameters. CV inputs retain their native handling.

## Patch, performance and file workflows

These are replacements and improvements to the interface around the existing
instrument, rather than claims that the original GR-1 lacked these functions.

- Patch pages for Play, Timing, Shape, native FX, Voices, Keys, Patch Mod and
  both native LFOs, alongside the new Macros and Modules entry points.
- Performance, preset, part, file and System pages with physical navigation.
- Clear part selection, enable and level feedback, including voice-level controls.
- Load/save browsers, naming and replacement confirmations, file operations
  and internal/USB locations, with the current sound kept in view.
- Temporary A/B comparison of two settings versions for the same sample.
- Compatibility with existing GR-1 patch/performance data; extended settings
  are saved alongside the original formats.
- Staged saves and retained previous/trash entries provide recovery paths for
  interrupted saves or file removal.

## Installation, preview and engineering work

- One Rust interface using the original GR-1 engine on the existing OS,
  targeting official firmware 3.4.4 on the boards 3.4.4 supports: Raspberry Pi
  3 Model B Plus (tested), and Pi 3 Model B, Pi 4 Model B, Compute Module 3,
  Compute Module 3 Plus and Zero 2 (untested).
- An owner-side browser installer that combines the public UI package with
  the owner's official firmware file locally, producing a private USB update.
- The original interface still starts from a startup file on a USB stick, or
  automatically with a `gr1-phoenix-log.txt` report if Phoenix cannot start.
- A separate desktop preview with disposable demonstration state, keyboard
  equivalents of panel navigation and screenshot/render-benchmark tools.
- Reproducible source and device packages with dependency licenses, exact NES
  patch/source and effect provenance. Public downloads exclude proprietary
  GR-1 firmware, engine and user sounds.
- Optimized DSP and rendering: the reviewed FX programs run as native code
  checked against the original programs' audio, with an interpreter for any
  other program. The original granular DSP is unchanged.

## Limits and deferred work

- FX programs load on Select. Audition while scrolling is deferred.
- Macros and MIDI Learn reach the first Resonate and FX 1; added instances
  have their own CV routes only.
- Continuous audio return into the original granular engine is not implemented;
  recording and assigning a take is the supported route back into a patch.
- NES support is not universal. VS arcade files, battery saves and game save
  states are unavailable. SNES support is not implemented.
- A route count or program count is not a guarantee of simultaneous hardware
  capacity. Four-part granular load, effects and routing share the device budget.

See the [known limits](RELEASE-NOTES.md#known-limits) and
[UI usage](ui/README.md) for control details.

## Included FX programs

The FX page lists them by these categories.

- **Space (8):** Stereo Echo, Cedar Room, Strata, Fog Bank, Pendulum Tremolo, Tesseract, Noocytes, Ventifact.
- **Rhythm (8):** Clockwork Gate, Grain Bloom, Step Mutator, Zeno's Arrow, Numbers Station, Copper Drive, Bit Interleave, Positive / Negative.
- **Resonant (8):** Ember Bandpass, Twin Peaks, Bronze Modes, Wire String, Velvet Lowpass, Vowel Pair, Envelope Wah, Orbit Phaser.
- **Modulation (8):** Harbor Chorus, Cloud Ensemble, Silk Vibrato, Mercury Flanger, Zero Cross Flanger, Prism Pitch, Opal Detuner, Prism Echo.
- **Capture (8):** Reel Loop, Backspin Loop, Layer Loop, Pulse Slicer, Drift Grains, Undertow Grains, Glass Snapshot, Mist Freeze.
- **Delay and glitch (8):** Kiln Twins, Crossfire, Tape Weather, Afterglow, Section Relay, Transport Fault, Bit Break, Held Wander.
- **Character (5):** Tape Disintegration, Resonant Freeze, Reverse Clouds, Bloom Reverb, Feedback Instrument.
