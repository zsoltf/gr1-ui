<img src="web/images/phoenix-logo.png" width="80" alt="GR-1 Phoenix logo">

# GR-1 Phoenix

An alternate firmware for the Tasty Chips GR-1 granular synthesizer. Phoenix
turns the GR-1 into a patchable instrument: resonators, modulation sources and
effects routed in series or parallel, performance macros, and resampling of
the result.

![GR-1 Phoenix on the instrument: four parts playing on Main, its module bar, macros and their mapping, the Modules pages, routing previews and Resonate in seven skins](web/images/phoenix.gif)

[Installation website](https://zsoltf.github.io/gr1-ui/phoenix/) ·
[Feature list](FEATURES.md) · [Release notes](RELEASE-NOTES.md)

## Features

- **8 new modules:** Resonate (based on Mutable Instruments Rings), Drift
  (Tides), Scatter (Marbles), Breathe (Streams), Bands, Grime, an envelope
  follower and Delay/Reverb.
- **4 macros per part:** each with its own dedicated LFO and up to four
  destinations. Press Patch on Macros and turn a knob to map it; Perf mode
  puts all four on the A/D/S/R sliders.
- **53 new effects:** FV-1 programs in seven categories (Space, Rhythm,
  Resonant, Modulation, Capture, Delay and glitch, Character). Each FX slot
  runs its own program.
- **Effect routing:** stereo serial and parallel chains with a gain on every
  connection. Start from nine preset chains, including the original GR-1
  sound, add FX or a second Resonate anywhere, and save your own chains by
  name.
- **Modulation everywhere:** Drift and Scatter's eight outputs reach 40
  synthesis and effect controls with signed depth; Scatter's triggers strike
  the resonators. Supported controls also take MIDI Learn.
- **Resampling:** capture up to 30 seconds of the processed mix and load it
  back as a granular sample.
- **Hands-on control:** the panel's knobs and faders adjust module parameters
  and macros directly. Hold an LFO's DEST and turn a knob to route that LFO to
  it. On Main, Patch steps through the playing modules on the big faders, and
  the bottom bar switches them on and off.
- **9 skins:** Dark, Light, Slate, Slate Mono, Matrix, Synthwave, Blueprint,
  Panel and Panel Dark. Beyond colour, most change the lettering, plates,
  dials and cables.
- **NES sound tool:** play and sample the NES sound chip and your own NES
  games, then load the capture as a granular sample.

<table>
<tr>
<td><img src="web/images/main.png" width="400" alt="Main screen with four parts, their waveforms and grains"><br>Four parts on Main</td>
<td><img src="web/images/main-patch.png" width="400" alt="Main screen with Resonate 1's controls in the right-hand column and the chain's modules in the footer"><br>Patch steps through the modules on Main</td>
</tr>
<tr>
<td><img src="web/images/routing.png" width="400" alt="Modules at Routing: the Parallel Space chain, two FX branches merging into Reverb"><br>Routing: Parallel Space</td>
<td><img src="web/images/dual-resonators.png" width="400" alt="Modules at Routing: the Dual Resonators chain"><br>Routing: Dual Resonators</td>
</tr>
<tr>
<td><img src="web/images/modules.png" width="400" alt="Resonate 1's page in Modules, its seven controls on the faders"><br>Resonate in Modules</td>
<td><img src="web/images/effects.png" width="400" alt="The Bands page in Modules: three resonant bands"><br>Bands in Modules</td>
</tr>
<tr>
<td><img src="web/images/main-macros.png" width="400" alt="Main screen with the four macro sliders"><br>Macros on Main</td>
<td><img src="web/images/nes-sound.png" width="400" alt="NES sound tool with Pulse 1, Pulse 2, Triangle and Noise channels and an output scope"><br>NES sound tool</td>
</tr>
<tr>
<td colspan="2"><img src="web/images/skins.png" width="800" alt="Resonate 1's page in six skins: Slate Mono, Panel, Matrix, Synthwave, Blueprint and Light"><br>Skins</td>
</tr>
</table>

The animation was recorded on the instrument. Still images are rendered by the
application with demonstration data.

## Installation

Requirements: a GR-1 on official firmware 3.4.4 (tested on Raspberry Pi 3
Model B Plus; Pi 3 Model B, Pi 4 Model B, Compute Module 3 / 3 Plus and Zero 2
are also accepted, untested), a USB stick, and the official firmware 3.4.4 file
from Tasty Chips. The installation website combines that file with Phoenix
locally in the browser; the firmware is not uploaded.

1. Back up your sounds. Update to [official firmware 3.4.4](https://www.tastychips.nl/gr-1-support/#Firmware)
   if needed, and keep the downloaded file.
2. On the [Phoenix website](https://zsoltf.github.io/gr1-ui/phoenix/), choose that
   file, click **Prepare USB update**, then **Download USB update**.
3. Copy the prepared file, `gr1_firmware_3.4.4_ui_….tgz`, to the root of a USB
   stick. Do not copy the official firmware file, keep only one firmware update
   there, and do not unpack it.
4. Unplug Ethernet, insert the stick and restart the GR-1. Press **Select** as
   soon as the update prompt appears.
5. Let the update finish, remove the stick and restart.

New to Phoenix? Read [First steps](https://zsoltf.github.io/gr1-ui/phoenix/web/#first-steps)
for the controls, turning modules on, saving, and updating to other versions.

If the original interface still starts, make sure the stick has no
`gr1-use-original.txt` and repeat the update with Ethernet unplugged. If it
still starts, restart with a USB stick inserted: whenever Phoenix cannot start
(including an unsupported board, a damaged file or a runtime error), the GR-1
saves `gr1-phoenix-log.txt` to the stick and internal storage before starting
the original interface. Please [report it](https://github.com/zsoltf/gr1-ui/issues)
with that file.

If no update prompt appears, choose **Shift + Perf → System → Firmware
upgrade** in the original interface (**Firmware** there in Phoenix). With
Ethernet connected, the original updater installs the official firmware from
the internet instead of the stick, so reconnect Ethernet only after the
update. Keep the GR-1 powered on while it updates. The prepared file contains
Tasty Chips firmware and is for personal use only.

If you installed an earlier version through the network procedure, restore
stock startup before updating; see the [earlier installation guide](docs/owner-install.md).

### Original interface

Download the website's **Original interface startup file** and save it as
`gr1-use-original.txt` in the root of a USB stick. Insert the stick and
restart the GR-1. Remove the file or the stick and restart to return to
Phoenix. To remove Phoenix completely, install the official 3.4.4 file from
**Shift + Perf → System → Firmware**.

### Earlier versions

The previous, interface-only version is prepared on the
[GR-1 UI website](https://zsoltf.github.io/gr1-ui/).

## Compatibility

Phoenix runs on GR-1 units with official firmware 3.4.4 and the boards 3.4.4
supports: tested on Raspberry Pi 3 Model B Plus; Pi 3 Model B, Pi 4 Model B,
Compute Module 3 / 3 Plus and Zero 2 are accepted and untested. Other boards
log `gr1-phoenix-log.txt` and keep the original interface. It uses the original
data folders; patches, performances and
samples remain readable by the original interface. See the
[known limits](RELEASE-NOTES.md#known-limits).

## Build from source

- [Using the interface](ui/README.md), including the desktop demo
- [Building the device package](docs/device-build.md)

The desktop demo runs with synthetic state and makes no sound. Device mode must
only run on a supported GR-1. The included GitHub Actions workflow builds the
interface and the installer website and publishes the website to GitHub Pages.
Published files exclude the proprietary firmware and sound engine.

## Credits and licenses

GR-1 Phoenix is an independent project and not an official Tasty Chips release. The
GR-1, its firmware and sound engine belong to Tasty Chips and are not included
here. Resonate, Drift, Scatter and Breathe build on Mutable Instruments DSP by
Émilie Gillet (MIT). The FX library runs Spin FV-1 programs through an MPL-2.0
emulator, and the NES tool uses FCEUmm (GPLv2) in a separate process. Details
are in the [third-party notices](THIRD-PARTY-NOTICES.md).

[MIT license](LICENSE) for the Phoenix source.
