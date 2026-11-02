//! Pinned final-format converter bridge. The engine retains ALSA ownership.
use super::storage::Result;
use crate::nes_audio::Monitor;
use std::sync::{Arc, OnceLock};
type Convert = unsafe extern "C" fn(u32, *const f32, *mut i32);
struct Hook {
    original: Convert,
    monitor: Arc<Monitor>,
}
static HOOK: OnceLock<Hook> = OnceLock::new();
unsafe extern "C" fn convert(frames: u32, input: *const f32, output: *mut i32) {
    if let Some(h) = HOOK.get() {
        (h.original)(frames, input, output);
        // Original routine writes exactly two signed words per frame. Its caller
        // supplies a persistent native buffer; no pointers leave this call.
        if frames != 0 && !output.is_null() {
            h.monitor
                .render_i32(std::slice::from_raw_parts_mut(output, frames as usize * 2));
        }
    }
}
pub(super) struct Prepared {
    original: Convert,
    slot: *mut Convert,
}
pub(super) unsafe fn prepare(lib: &libloading::Library) -> Result<Prepared> {
    let original: Convert = *lib.get(b"synth_to_splword\0").map_err(|e| e.to_string())?;
    let base = (original as usize)
        .checked_sub(0x1f11c)
        .ok_or("Invalid audio converter base")?;
    let slot = (base + SLOT) as *mut Convert;
    if slot.read() as usize != original as usize {
        return Err("Audio dispatch slot differs from pinned 3.4.4".into());
    }
    if HOOK.get().is_some() {
        return Err("NES audio bridge already installed".into());
    }
    Ok(Prepared { original, slot })
}
// Verified against R_ARM_JUMP_SLOT and the sole native caller before build.
const SLOT: usize = 0x1b6214;
impl Prepared {
    pub(super) unsafe fn install(self) -> Result<()> {
        let monitor = Monitor::global();
        HOOK.set(Hook {
            original: self.original,
            monitor: monitor.clone(),
        })
        .map_err(|_| "NES audio bridge already installed")?;
        self.slot.write(convert);
        monitor
            .available
            .store(true, std::sync::atomic::Ordering::Release);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering::*};
    static CALLS: AtomicU32 = AtomicU32::new(0);
    unsafe extern "C" fn original(frames: u32, _: *const f32, output: *mut i32) {
        CALLS.fetch_add(1, Relaxed);
        for n in 0..frames as usize * 2 {
            output
                .add(n)
                .write(if n % 2 == 0 { 12345678 } else { -87654321 });
        }
    }
    #[test]
    fn c_abi_converter_keeps_original_samples_then_fades_game_pcm_in_and_out() {
        // This slot and original callback substitute for the pinned vendor ELF;
        // no vendor machine code is loaded. No OS audio output is opened.
        let mut slot: Convert = original;
        unsafe {
            Prepared {
                original,
                slot: &mut slot,
            }
            .install()
            .unwrap();
        }
        let m = Monitor::global();
        let mut output = vec![0i32; 2048];
        unsafe {
            slot(1024, std::ptr::null(), output.as_mut_ptr());
        }
        assert!(output.chunks_exact(2).all(|f| f == [12345678, -87654321]));
        m.push(&vec![0.25; 4096]);
        m.active.store(true, Release);
        unsafe {
            slot(1024, std::ptr::null(), output.as_mut_ptr());
        }
        let expected = (0.25f64 * 0.35f32 as f64 * i32::MAX as f64).round() as i32;
        assert!((output[2047] - expected).abs() < 8);
        assert_eq!(output[2046], output[2047]);
        m.active.store(false, Release);
        m.clear(); // Production Stop may clear an empty queue before exit fade.
        unsafe {
            slot(1024, std::ptr::null(), output.as_mut_ptr());
        }
        assert!(
            output[0] > expected / 100 * 99,
            "Stop must retain the start of the fade"
        );
        assert_eq!(&output[2046..], [12345678, -87654321]);
        unsafe {
            slot(1024, std::ptr::null(), output.as_mut_ptr());
        }
        assert!(output.chunks_exact(2).all(|f| f == [12345678, -87654321]));
        assert_eq!(CALLS.load(Relaxed), 4);
    }
}
