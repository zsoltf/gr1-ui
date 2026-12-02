//! Session-owned musical controls for the original built-in four-channel ROM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sound {
    pub note: [u8; 3],
    pub fine: [i8; 3],
    pub wave: [u8; 4],
    pub level: [u8; 4],
    pub rate: u8,
}
impl Default for Sound {
    fn default() -> Self {
        Self {
            note: [57, 64, 45],
            fine: [0; 3],
            wave: [2, 2, 0, 0],
            level: [10, 0, 0, 0],
            rate: 8,
        }
    }
}
impl Sound {
    fn target_hz(&self, channel: usize) -> f32 {
        440. * 2f32.powf((self.note[channel] as f32 - 69. + self.fine[channel] as f32 / 100.) / 12.)
    }
    fn divider(channel: usize) -> f32 {
        if channel == 2 {
            32.
        } else {
            16.
        }
    }
    fn period(&self, channel: usize) -> u16 {
        (1_789_773. / (Self::divider(channel) * self.target_hz(channel)) - 1.)
            .round()
            .clamp(8., 2047.) as u16
    }
    /// The readout describes the quantized timer actually sent to the APU.
    pub fn hz(&self, channel: usize) -> f32 {
        1_789_773. / (Self::divider(channel) * (self.period(channel) as f32 + 1.))
    }
    pub fn fine_limits(&self, channel: usize) -> (i8, i8) {
        let base = 440. * 2f32.powf((self.note[channel] as f32 - 69.) / 12.);
        let low = 1_789_773. / (Self::divider(channel) * 2048.);
        let high = 1_789_773. / (Self::divider(channel) * 9.);
        (
            (1200. * (low / base).log2()).ceil().clamp(-50., 50.) as i8,
            (1200. * (high / base).log2()).floor().clamp(-50., 50.) as i8,
        )
    }
    pub fn note_name(&self, channel: usize) -> String {
        let n = self.note[channel];
        format!(
            "{}{}",
            ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"][(n % 12) as usize],
            n / 12 - 1
        )
    }
    pub fn registers(&self) -> [u8; 16] {
        let mut r = [0; 16];
        for ch in 0..3 {
            let period = self.period(ch);
            let i = ch * 4;
            r[i] = if ch == 2 {
                0x80 | if self.level[ch] > 0 { 0x7f } else { 0 }
            } else {
                (self.wave[ch].min(3) << 6) | 0x30 | self.level[ch].min(15)
            };
            // Disabled positive sweep still mutes low pulse notes when its
            // target overflows. Negate keeps the full legal timer range audible.
            r[i + 1] = if ch < 2 { 0x08 } else { 0 };
            r[i + 2] = period as u8;
            r[i + 3] = 0xf8 | ((period >> 8) as u8);
        }
        r[12] = 0x30 | self.level[3].min(15);
        r[14] = (self.wave[3].min(1) << 7) | self.rate.min(15);
        r[15] = 0xf8;
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nes::{core::Core, playground};
    #[test]
    fn four_channel_tool_controls_real_apu_and_keeps_unchanged_tone_running() {
        let mut core = Core::load(&playground::sound_rom()).unwrap();
        let mut sound = Sound::default();
        for ch in 0..4 {
            sound.level = [0; 4];
            sound.level[ch] = if ch == 2 { 1 } else { 12 };
            for wave in 0..if ch == 2 {
                1
            } else if ch == 3 {
                2
            } else {
                4
            } {
                sound.wave[ch] = wave;
                core.set_sound(sound.registers());
                for _ in 0..20 {
                    core.step(0).unwrap();
                }
                let mut samples = vec![];
                for _ in 0..30 {
                    core.step(0).unwrap();
                    samples.extend_from_slice(core.audio_samples());
                }
                let rms =
                    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
                assert!(rms > 0.002, "channel {ch} wave {wave} silent: {rms}");
                if ch < 3 {
                    let crossings = samples
                        .windows(2)
                        .filter(|s| s[0] < 0. && s[1] >= 0.)
                        .count();
                    let hz = crossings as f32 * 44100. / samples.len() as f32;
                    assert!(
                        (hz - sound.hz(ch)).abs() < 4.,
                        "channel {ch} wave{wave} got {hz}, want {}",
                        sound.hz(ch)
                    );
                }
            }
        }
        sound.level = [0; 4];
        core.set_sound(sound.registers());
        for _ in 0..120 {
            core.step(0).unwrap();
        }
        assert!(
            core.audio_samples().iter().all(|s| s.abs() < 0.002),
            "all levels zero must settle silent"
        );
        // A settled tone does not restart its phase at each frame boundary.
        sound = Sound::default();
        core.set_sound(sound.registers());
        for _ in 0..120 {
            core.step(0).unwrap();
        }
        let mut counts = vec![];
        let mut continuous = vec![];
        for _ in 0..180 {
            core.set_sound(sound.registers());
            core.step(0).unwrap();
            counts.push(core.audio_samples().iter().filter(|s| **s > 0.).count());
            continuous.extend_from_slice(core.audio_samples());
        }
        assert!(
            counts.windows(2).any(|w| w[0] != w[1]),
            "unchanged parameters must not reset the waveform each frame"
        );
        let crossings = continuous
            .windows(2)
            .enumerate()
            .filter_map(|(i, s)| (s[0] < 0. && s[1] >= 0.).then_some(i))
            .collect::<Vec<_>>();
        let period = 44100. / sound.hz(0);
        assert!(
            crossings
                .windows(2)
                .all(|w| ((w[1] - w[0]) as f32 - period).abs() < 3.),
            "tone phase must stay continuous across frame boundaries"
        );
    }
    #[test]
    fn legal_pitch_endpoints_report_the_frequency_in_real_pcm() {
        for ch in 0..3 {
            for (label, note, high) in [("low", 33, false), ("high", 96, true)] {
                let mut sound = Sound::default();
                sound.note[ch] = note;
                let limits = sound.fine_limits(ch);
                assert_eq!(
                    limits,
                    if ch < 2 && note == 33 {
                        (-12, 50)
                    } else {
                        (-50, 50)
                    }
                );
                sound.fine[ch] = if high { limits.1 } else { limits.0 };
                sound.level = [0; 4];
                sound.level[ch] = if ch == 2 { 1 } else { 12 };
                let mut core = Core::load(&playground::sound_rom()).unwrap();
                core.set_sound(sound.registers());
                for _ in 0..60 {
                    core.step(0).unwrap();
                }
                let mut pcm = Vec::new();
                for _ in 0..300 {
                    core.step(0).unwrap();
                    pcm.extend_from_slice(core.audio_samples());
                }
                let crossings = pcm
                    .windows(2)
                    .enumerate()
                    .filter_map(|(i, v)| {
                        (v[0] < 0. && v[1] >= 0.)
                            .then(|| i as f64 - v[0] as f64 / (v[1] - v[0]) as f64)
                    })
                    .collect::<Vec<_>>();
                assert!(
                    crossings.len() > 2,
                    "channel{ch} {label} must produce periodic PCM"
                );
                let measured = (crossings.len() - 1) as f64 * 44100.
                    / (crossings.last().unwrap() - crossings[0]);
                println!(
                    "channel{ch} {label} note{note} fine{}: display={:.5} PCM={measured:.5}",
                    sound.fine[ch],
                    sound.hz(ch)
                );
                assert!((measured - sound.hz(ch) as f64).abs() < 0.05);
                if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
                    let bytes = pcm.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
                    std::fs::write(
                        std::path::PathBuf::from(dir)
                            .join(format!("sound-channel{ch}-{label}.f32")),
                        bytes,
                    )
                    .unwrap();
                }
            }
        }
    }
}
