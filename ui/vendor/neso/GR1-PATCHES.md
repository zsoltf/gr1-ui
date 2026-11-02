# neso 0.5.0 for the GR-1 host

Source: the published neso 0.5.0 crate, upstream
https://gitlab.com/jeffrey-xiao/neso-rs, copyright 2018 Jeffrey Xiao.
This copy selects its MIT license; the complete notice is in LICENSE-MIT.
The Cargo manifest names this note and license, disables publication and omits
the ignored dependency release-profile settings. Warnings are capped for this
upstream crate as Cargo normally does for registry dependencies. Host warnings
remain enabled. The emulation source is
unchanged except for the following correction in src/apu/mod.rs.

The APU sample clock compared adjacent integer CPU cycles after converting them
to f32. Once those cycles exceed f32 integer precision, sample boundaries are
lost. A core restored to cycle 2^30 generated only 233 samples per NES frame
at 44.1 kHz, instead of about 734. Keep the two cycle-to-sample divisions in f64.
Oscillator, mixer, filters, mapper, CPU and PPU behavior remain upstream code.
The host's apu_sample_clock_keeps_the_output_rate_after_ten_minutes check uses
the real public state API to reproduce that elapsed-clock condition.
