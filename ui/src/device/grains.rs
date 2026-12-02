//! Bounded read-only views of the pinned 3.4.4 current-part voice pools.
//! No engine focus changes, sample reads, audio work or synthetic fallback.
use super::storage::Result;
use libloading::Library;

pub const VOICES_PER_PART: usize = 11;
pub const GRAINS_PER_VOICE: usize = 128;
pub const MAX_PART_GRAINS: usize = VOICES_PER_PART * GRAINS_PER_VOICE;
const VOICE_BYTES: usize = 0x1474;
const ENVELOPE_BYTES: usize = 96;
const PATCH_BYTES: usize = 0x1838;
// gr_get_grain_positions loads 0x42fd0000 at 0x1dcbc. Its phase is a
// grain-window table index, not a normalized 0..1 fraction.
const VISIBLE_PHASE_END: f32 = 126.5;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grain {
    pub voice: u8,
    pub x: f32,
    pub y: f32,
    /// This part's actual native window level at the grain phase.
    pub level: f32,
}

type ActualMode = unsafe extern "C" fn(*const u8) -> i32;
pub(super) struct Reader {
    voices: *const u8,
    envelopes: *const u8,
    patches: *const u8,
    actual_mode: ActualMode,
}
impl Reader {
    pub(super) unsafe fn bind(lib: &Library) -> Result<Self> {
        let getter = *lib
            .get::<unsafe extern "C" fn(i32, *mut f32, *mut f32, *mut i32)>(
                b"gr_get_grain_positions\0",
            )
            .map_err(|e| e.to_string())?;
        let base = (getter as usize)
            .checked_sub(0x1db0c)
            .ok_or("Invalid grain reader base")?;
        let reader = Self {
            voices: *lib
                .get::<*const u8>(b"grvoices\0")
                .map_err(|e| e.to_string())?,
            envelopes: *lib
                .get::<*const u8>(b"vca_envs\0")
                .map_err(|e| e.to_string())?,
            patches: *lib
                .get::<*const u8>(b"patches\0")
                .map_err(|e| e.to_string())?,
            actual_mode: *lib
                .get::<ActualMode>(b"_ZN5Patch18get_actual_splmodeEv\0")
                .map_err(|e| e.to_string())?,
        };
        if reader.voices as usize != base + 0x1c11a4
            || reader.envelopes as usize != base + 0x1bf0a4
            || reader.patches as usize != base + 0x40802e8
            || reader.actual_mode as usize != base + 0x118f0
        {
            return Err("Grain readback differs from pinned 3.4.4".into());
        }
        Ok(reader)
    }
    pub(super) fn read(&self, part: usize, slot: usize, output: &mut Vec<Grain>) {
        output.clear();
        if part >= 4 || slot >= 32 {
            return;
        }
        // This pure native getter reads the named patch, never active_patch.
        let patch = unsafe { self.patches.add(slot * PATCH_BYTES) };
        let mode = unsafe { (self.actual_mode)(patch) };
        // gr_fetch_grainwin at 0x1f7b8 reads Patch+0x2c0, then the 128
        // unsigned bytes at GrainWin+0x880 (scalar path 0x1f8a0), /255.
        // Snapshot this named patch's table once; never reuse active_patch.
        let mut window = [0u8; 128];
        unsafe {
            let ptr = patch.add(0x2c0).cast::<*const u8>().read_volatile();
            if !ptr.is_null() {
                for (i, level) in window.iter_mut().enumerate() {
                    *level = ptr.add(0x880 + i).read_volatile();
                }
            }
            self.copy_part(part, mode, &window, output)
        };
    }
    unsafe fn copy_part(
        &self,
        part: usize,
        mode: i32,
        window: &[u8; 128],
        output: &mut Vec<Grain>,
    ) {
        if part >= 4 {
            return;
        }
        for voice in part * VOICES_PER_PART..(part + 1) * VOICES_PER_PART {
            let envelope = self.envelopes.add(voice * ENVELOPE_BYTES);
            if envelope.add(84).cast::<i32>().read_volatile() == 4 {
                continue;
            }
            let data = self.voices.add(voice * VOICE_BYTES);
            let frames = data.add(0x1410).cast::<u32>().read_volatile();
            if frames == 0 {
                continue;
            }
            for grain in 0..GRAINS_PER_VOICE {
                let at = grain * 4;
                let phase = data.add(0x604 + at).cast::<f32>().read_volatile();
                if !phase.is_finite() || phase >= VISIBLE_PHASE_END {
                    continue;
                }
                let step = data.add(0x404 + at).cast::<u32>().read_volatile();
                if step & 0x7fff_ffff == 0 && mode == 0 {
                    continue;
                }
                let position = data.add(0xa04 + at).cast::<i32>().read_volatile();
                // ARM's signed /256 truncates before float conversion and fmod.
                let x = ((position / 256) as f32 / frames as f32) % 1.;
                let y = data.add(0xc08 + at).cast::<f32>().read_volatile();
                if x.is_finite() && y.is_finite() {
                    output.push(Grain {
                        voice: voice as u8,
                        x,
                        y,
                        level: window[phase.clamp(0., 127.).round() as usize] as f32 / 255.,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture {
        voices: Vec<u32>,
        envelopes: Vec<u32>,
        patches: Vec<u32>,
        windows: Vec<u8>,
    }
    unsafe extern "C" fn actual_mode(patch: *const u8) -> i32 {
        if patch.add(0x1818).read() != 0 {
            1
        } else {
            patch.add(0x39c).cast::<i32>().read()
        }
    }
    impl Fixture {
        fn new() -> Self {
            let mut f = Self {
                voices: vec![0; 88 * VOICE_BYTES / 4],
                envelopes: vec![0; 88 * ENVELOPE_BYTES / 4],
                patches: vec![0; 32 * PATCH_BYTES / 4],
                windows: vec![255; 32 * 0x900],
            };
            for slot in 0..32 {
                unsafe {
                    f.patches
                        .as_mut_ptr()
                        .cast::<u8>()
                        .add(slot * PATCH_BYTES + 0x2c0)
                        .cast::<*const u8>()
                        .write(f.windows.as_ptr().add(slot * 0x900));
                }
            }
            for voice in 0..88 {
                f.envelopes[voice * ENVELOPE_BYTES / 4 + 84 / 4] = 4;
                for grain in 0..128 {
                    f.voices[voice * VOICE_BYTES / 4 + 0x604 / 4 + grain] = 128f32.to_bits();
                }
            }
            f
        }
        fn reader(&self) -> Reader {
            Reader {
                voices: self.voices.as_ptr().cast(),
                envelopes: self.envelopes.as_ptr().cast(),
                patches: self.patches.as_ptr().cast(),
                actual_mode,
            }
        }
        fn grain(&mut self, voice: usize, index: usize, frames: u32, position: i32, pan: f32) {
            self.envelopes[voice * 24 + 21] = 0;
            let start = voice * VOICE_BYTES / 4;
            self.voices[start + 0x1410 / 4] = frames;
            for (offset, value) in [
                (0x404, 256),
                (0x604, 64f32.to_bits()),
                (0xa04, position as u32),
                (0xc08, pan.to_bits()),
            ] {
                self.voices[start + offset / 4 + index] = value;
            }
        }
    }
    #[test]
    fn current_part_pools_keep_every_voice_distinct_without_copying_focus_or_spare_pools() {
        let mut f = Fixture::new();
        for part in 0..4 {
            for lane in 0..11 {
                f.grain(
                    part * 11 + lane,
                    lane,
                    1000,
                    ((part * 100 + lane) * 256) as i32,
                    lane as f32 / 10.,
                );
            }
        }
        f.grain(44, 0, 1000, 999 * 256, 0.99);
        let reader = f.reader();
        let mut output = Vec::with_capacity(MAX_PART_GRAINS);
        for part in 0..4 {
            reader.read(part, 31 - part, &mut output);
            assert_eq!(output.len(), 11);
            for (lane, point) in output.iter().enumerate() {
                assert_eq!(point.voice as usize, part * 11 + lane);
                assert!((point.x - (part * 100 + lane) as f32 / 1000.).abs() < 1e-6);
                assert_eq!(point.y, lane as f32 / 10.);
            }
        }
        reader.read(4, 0, &mut output);
        assert!(output.is_empty());
        reader.read(0, 32, &mut output);
        assert!(output.is_empty());
    }
    #[test]
    fn native_phase_step_signed_position_and_actual_patch_mode_filter_the_copied_points() {
        let mut f = Fixture::new();
        f.grain(11, 0, 1000, 256 * 1250 + 255, 0.2);
        f.grain(11, 1, 1000, -257, 0.3);
        f.grain(11, 2, 1000, 512, 0.4);
        f.voices[(11 * VOICE_BYTES + 0x404) / 4 + 2] = 0x8000_0000;
        f.grain(11, 3, 1000, 768, f32::NAN);
        f.grain(11, 4, 1000, 1024, 0.5);
        f.voices[(11 * VOICE_BYTES + 0x604) / 4 + 4] = f32::NAN.to_bits();
        f.grain(12, 0, 1000, 500, 0.5);
        f.envelopes[12 * 24 + 21] = 4;
        f.grain(13, 0, 0, 500, 0.5);
        let mut output = Vec::with_capacity(MAX_PART_GRAINS);
        f.reader().read(1, 5, &mut output);
        assert_eq!(output.len(), 2);
        assert_eq!(output[0].x, 0.25);
        assert!((output[1].x + 0.001).abs() < 1e-6);
        // The nonfocused part's own native override, not the UI/global focus.
        f.patches[(5 * PATCH_BYTES + 0x1818) / 4] = 1;
        f.reader().read(1, 5, &mut output);
        assert_eq!(output.len(), 3);
        assert_eq!(output[2].y, 0.4);
    }
    #[test]
    fn each_part_uses_its_named_patch_window_at_the_actual_grain_phase() {
        let mut f = Fixture::new();
        f.grain(11, 0, 1000, 256, 0.5);
        f.grain(11, 1, 1000, 512, 0.5);
        f.voices[(11 * VOICE_BYTES + 0x604) / 4 + 1] = 32f32.to_bits();
        f.windows[5 * 0x900 + 0x880 + 64] = 51;
        f.windows[5 * 0x900 + 0x880 + 32] = 204;
        f.windows[6 * 0x900 + 0x880 + 64] = 153;
        let mut output = Vec::new();
        f.reader().read(1, 5, &mut output);
        assert_eq!(
            output.iter().map(|g| g.level).collect::<Vec<_>>(),
            [0.2, 0.8]
        );
        f.reader().read(1, 6, &mut output);
        assert_eq!(
            output.iter().map(|g| g.level).collect::<Vec<_>>(),
            [0.6, 1.]
        );
        unsafe {
            f.patches
                .as_mut_ptr()
                .cast::<u8>()
                .add(6 * PATCH_BYTES + 0x2c0)
                .cast::<*const u8>()
                .write(std::ptr::null());
        }
        f.reader().read(1, 6, &mut output);
        assert!(output.iter().all(|g| g.level == 0.));
    }
    #[test]
    fn firmware_phase_literal_keeps_the_window_body_and_excludes_its_end() {
        let mut f = Fixture::new();
        for (index, phase) in [0.5f32, 64., 126.499, 126.5, 128., f32::NAN]
            .into_iter()
            .enumerate()
        {
            f.grain(22, index, 1000, index as i32 * 256, index as f32 / 10.);
            f.voices[(22 * VOICE_BYTES + 0x604) / 4 + index] = phase.to_bits();
        }
        let mut output = Vec::with_capacity(MAX_PART_GRAINS);
        f.reader().read(2, 2, &mut output);
        assert_eq!(
            output.iter().map(|g| g.x).collect::<Vec<_>>(),
            [0., 0.001, 0.002]
        );
        assert!(output.iter().all(|g| g.voice == 22));
    }
    #[test]
    fn the_full_eleven_voice_pool_fits_reusable_capacity_and_clears_old_points() {
        let mut f = Fixture::new();
        for voice in 0..11 {
            for grain in 0..128 {
                f.grain(voice, grain, 10000, (grain * 256) as i32, 0.5);
            }
        }
        let mut output = Vec::with_capacity(MAX_PART_GRAINS);
        let capacity = output.capacity();
        let pointer = output.as_ptr();
        f.reader().read(0, 0, &mut output);
        assert_eq!(output.len(), MAX_PART_GRAINS);
        assert_eq!(output.capacity(), capacity);
        assert_eq!(output.as_ptr(), pointer);
        f.reader().read(1, 1, &mut output);
        assert!(output.is_empty());
        assert_eq!(output.capacity(), capacity);
    }
}
