//! Pinned final-format converter bridge. The engine retains ALSA ownership.
use super::storage::Result;
use crate::nes_audio::Monitor;
use std::sync::{Arc, OnceLock};
mod timing;
type Convert = unsafe extern "C" fn(u32, *const f32, *mut i32);
struct Hook {
    original: Convert,
    resonator: Option<crate::resonator::Processor>,
    monitor: Arc<Monitor>,
    capture: Arc<crate::capture::Recorder>,
    timing: Option<timing::Timing>,
}
static HOOK: OnceLock<Hook> = OnceLock::new();
unsafe fn render(
    original: Convert,
    resonator: Option<&crate::resonator::Processor>,
    monitor: &Monitor,
    capture: &crate::capture::Recorder,
    frames: u32,
    input: *const f32,
    output: *mut i32,
) {
    let processed = resonator.map(|r| r.input(frames, input)).unwrap_or(input);
    original(frames, processed, output);
    if frames != 0 && !output.is_null() {
        let stereo = std::slice::from_raw_parts_mut(output, frames as usize * 2);
        capture.render_i32(stereo);
        monitor.render_i32(stereo);
    }
}
unsafe extern "C" fn convert(frames: u32, input: *const f32, output: *mut i32) {
    if let Some(h) = HOOK.get() {
        let mark = h.timing.as_ref().and_then(|_| timing::Mark::now());
        render(
            h.original,
            h.resonator.as_ref(),
            &h.monitor,
            &h.capture,
            frames,
            input,
            output,
        );
        if let (Some(timing), Some(mark)) = (&h.timing, mark) {
            timing.finish(mark, frames);
        }
    }
}

/// Silent test input replaces the closed engine and final-format converter.
/// Processing, capture placement and monitor composition use the real owner.
#[cfg(test)]
pub(crate) fn render_fixture(
    processor: &crate::resonator::Processor,
    capture: &crate::capture::Recorder,
    input: &[f32],
) -> Vec<i32> {
    unsafe extern "C" fn converter(frames: u32, input: *const f32, output: *mut i32) {
        for i in 0..frames as usize * 2 {
            assert!((*input.add(i)).is_finite(), "nonfinite public DSP PCM");
            output.add(i).write((*input.add(i) * 65536.) as i32);
        }
    }
    assert_eq!(input.len() % 2, 0);
    assert!(input.len() <= 4096);
    let mut output = vec![0; input.len()];
    unsafe {
        render(
            converter,
            Some(processor),
            &Monitor::default(),
            capture,
            (input.len() / 2) as u32,
            input.as_ptr(),
            output.as_mut_ptr(),
        );
    }
    output
}

pub(super) fn timing_trace() -> Option<String> {
    HOOK.get()?.timing.as_ref().map(timing::Timing::trace)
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
    #[cfg(test)]
    pub(super) unsafe fn install(self) -> Result<()> {
        self.install_with_processor(None)
    }
    pub(super) unsafe fn install_with_processor(
        self,
        resonator: Option<crate::resonator::Processor>,
    ) -> Result<()> {
        let monitor = Monitor::global();
        let capture = crate::capture::Recorder::prepare();
        HOOK.set(Hook {
            original: self.original,
            resonator,
            monitor: monitor.clone(),
            capture,
            timing: (std::env::var("GR1_AUDIO_TRACE").as_deref() == Ok("1"))
                .then(timing::Timing::default),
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
        let capture = crate::capture::Recorder::installed().unwrap();
        capture.start().unwrap();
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
        capture.stop();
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
        assert_eq!(capture.status(), crate::capture::Status::Ready);
        assert_eq!(capture.frames(), 2048);
        let root =
            std::env::temp_dir().join(format!("gr1-converter-capture-{}", std::process::id()));
        let mut save = capture.save(root.clone()).unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let path = loop {
            if let Some(result) = save.poll() {
                break result.unwrap();
            }
            assert!(std::time::Instant::now() < until);
            std::thread::yield_now();
        };
        let bytes = std::fs::read(path).unwrap();
        let expected: Vec<_> = [12345678i32, -87654321]
            .into_iter()
            .flat_map(|v| ((v >> 16) as i16).to_le_bytes())
            .collect();
        assert_eq!(bytes.len(), 44 + 2048 * 4);
        assert!(
            bytes[44..].chunks_exact(4).all(|p| p == expected),
            "capture precedes NES mixing in the actual converter"
        );
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(CALLS.load(Relaxed), 4);
    }
}

#[cfg(test)]
mod resonator_composition {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering::*};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    unsafe extern "C" fn scale(frames: u32, input: *const f32, output: *mut i32) {
        COUNT.fetch_add(1, Relaxed);
        for i in 0..frames as usize * 2 {
            assert!((*input.add(i)).is_finite(), "nonfinite public DSP PCM");
            output.add(i).write((*input.add(i) * 65536.) as i32);
        }
    }
    #[test]
    #[ignore = "requires current public DSP library; run compiled tests serially"]
    fn compiled_matrix_disk_restart_independent_channels_and_converter_capture() {
        unsafe extern "C" fn converter(frames: u32, input: *const f32, output: *mut i32) {
            for i in 0..frames as usize * 2 {
                assert!((*input.add(i)).is_finite(), "nonfinite public DSP PCM");
                output.add(i).write((*input.add(i) * 65536.) as i32);
            }
        }
        use crate::audio_graph::{Graph, Port};
        let mut shared = crate::resonator::Shared::default();
        let mut graph = Graph::default();
        graph.routes.clear();
        for program in [7., 43.] {
            let id = graph.add().unwrap();
            let node = graph.numberz.iter_mut().find(|n| n.id == id).unwrap();
            node.bank.set("post_numberz_program", program).unwrap();
            node.bank.set("post_numberz_pot1", 73.).unwrap();
            node.bank.set("post_numberz_enabled", 1.).unwrap();
            for channel in 0..2 {
                graph.set_gain(Port { node: 0, channel }, Port { node: id, channel }, 1.);
            }
        }
        graph.set_gain(
            Port {
                node: 9,
                channel: 0,
            },
            Port {
                node: 0,
                channel: 0,
            },
            0.7,
        );
        graph.set_gain(
            Port {
                node: 10,
                channel: 1,
            },
            Port {
                node: 0,
                channel: 1,
            },
            0.4,
        );
        shared.graph = Some(graph);
        let path = std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap();
        let source: Vec<f32> = (0..16000)
            .flat_map(|n| {
                [
                    (n as f32 * 0.043).sin() * 4096.,
                    (n as f32 * 0.071).cos() * 2048.,
                ]
            })
            .collect();
        let run = |shared: &crate::resonator::Shared, partition: usize, remove_unused: bool| {
            let processor = crate::resonator::Processor::load(std::path::Path::new(&path)).unwrap();
            crate::resonator::publish_shared(
                shared.sound,
                [0.; 7],
                shared.motion.raw([0.; 12]),
                shared.post.raw(),
            );
            crate::resonator::publish_graph(shared).unwrap();
            let silent = Monitor::default();
            let capture = crate::capture::Recorder::fixture(20000);
            let off = crate::capture::Recorder::fixture(1);
            let mut zero = [0; 2];
            for _ in 0..4096 {
                unsafe {
                    render(
                        converter,
                        Some(&processor),
                        &silent,
                        &off,
                        1,
                        [0.; 2].as_ptr(),
                        zero.as_mut_ptr(),
                    );
                }
            }
            capture.start().unwrap();
            let mut output = vec![0; source.len()];
            let mut position = 0;
            while position < source.len() / 2 {
                let count = partition.min(source.len() / 2 - position);
                unsafe {
                    render(
                        converter,
                        Some(&processor),
                        &silent,
                        &capture,
                        count as u32,
                        source[position * 2..].as_ptr(),
                        output[position * 2..].as_mut_ptr(),
                    );
                }
                position += count;
                if remove_unused {
                    let mut edited = shared.clone();
                    edited.graph.as_mut().unwrap().remove(11);
                    crate::resonator::publish_graph(&edited).unwrap();
                }
            }
            capture.stop();
            capture.render_i32(&[]);
            let root =
                std::env::temp_dir().join(format!("gr1-matrix-capture-{}", std::process::id()));
            let mut save = capture.save(root.clone()).unwrap();
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let path = loop {
                if let Some(result) = save.poll() {
                    break result.unwrap();
                }
                assert!(std::time::Instant::now() < until);
                std::thread::yield_now();
            };
            let bytes = std::fs::read(path).unwrap();
            let expected: Vec<_> = output
                .iter()
                .flat_map(|v| ((*v >> 16) as i16).to_le_bytes())
                .collect();
            assert_eq!(&bytes[44..], expected, "processed mix capture precedes NES");
            std::fs::remove_dir_all(root).unwrap();
            output
        };
        // The stereo view grammar writes the same flat routes consumed here.
        let mut paired = crate::resonator::Shared::default();
        let mut graph = Graph::default();
        graph.routes.clear();
        graph.replace_pair(0, 0, &[(0, 0, 1.), (1, 1, 1.)]);
        paired.graph = Some(graph);
        let unity = run(&paired, 128, false);
        let snapshot = paired.graph.as_ref().unwrap().routes.clone();
        paired
            .graph
            .as_mut()
            .unwrap()
            .scale_pair_from(0, 0, &snapshot, 0.5);
        let half = super::super::tests::matrix_disk_roundtrip(&paired);
        let actual = run(&half, 73, false);
        assert!(
            unity
                .chunks_exact(2)
                .zip(actual.chunks_exact(2))
                .all(|(a, b)| a
                    .iter()
                    .zip(b)
                    .all(|(a, b)| (*a as i64 - 2 * *b as i64).abs() <= 1)),
            "paired level reaches both converter channels"
        );
        paired.graph.as_mut().unwrap().set_channel(
            Port {
                node: 0,
                channel: 0,
            },
            Port {
                node: 0,
                channel: 1,
            },
            -0.25,
        );
        let crossed = run(&paired, 257, false);
        assert!(actual
            .chunks_exact(2)
            .zip(crossed.chunks_exact(2))
            .all(|(a, b)| a[0] == b[0]));
        assert!(
            actual
                .chunks_exact(2)
                .zip(crossed.chunks_exact(2))
                .any(|(a, b)| a[1] != b[1]),
            "scoped crossed edit reaches only its destination"
        );
        let baseline = run(&shared, 128, false);
        assert!(baseline.iter().any(|v| v.abs() > 10000));
        let recalled = super::super::tests::matrix_disk_roundtrip(&shared);
        assert_eq!(
            baseline,
            run(&recalled, 73, false),
            "disk restart preserves deterministic PCM independently of callback partitions"
        );
        let mut with_unused = shared.clone();
        assert_eq!(with_unused.graph.as_mut().unwrap().add().unwrap(), 11);
        assert_eq!(
            baseline,
            run(&with_unused, 128, true),
            "removing an unrelated node preserves the active histories"
        );
        for channel in 0..2 {
            let mut one = shared.clone();
            let g = one.graph.as_mut().unwrap();
            g.routes
                .retain(|r| r.destination.node != 0 || r.destination.channel == channel);
            let isolated = run(&one, 257, false);
            assert!(baseline
                .chunks_exact(2)
                .zip(isolated.chunks_exact(2))
                .all(|(a, b)| a[channel as usize] == b[channel as usize]));
            assert!(isolated
                .chunks_exact(2)
                .all(|f| f[1 - channel as usize] == 0));
        }
    }
    #[test]
    #[ignore = "requires current public DSP library; run compiled tests serially"]
    fn compiled_capture_keeps_centered_and_wide_processed_stereo_before_nes() {
        unsafe extern "C" fn converter(frames: u32, input: *const f32, output: *mut i32) {
            for i in 0..frames as usize * 2 {
                assert!((*input.add(i)).is_finite(), "nonfinite public DSP PCM");
                output.add(i).write((*input.add(i) * 65536.) as i32);
            }
        }
        let file = std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap();
        for width in [0., 100.] {
            let mut shared = crate::resonator::Shared::default();
            shared.sound.set("rings_enabled", 1.).unwrap();
            shared.sound.set("rings_mix", 100.).unwrap();
            shared.sound.set("rings_width", width).unwrap();
            let processor = crate::resonator::Processor::load(std::path::Path::new(&file)).unwrap();
            let reference = crate::resonator::Processor::load(std::path::Path::new(&file)).unwrap();
            crate::resonator::publish_shared(
                shared.sound,
                [0.; 7],
                shared.motion.raw([0.; 12]),
                shared.post.raw(),
            );
            let capture = crate::capture::Recorder::fixture(8192);
            let off_capture = crate::capture::Recorder::fixture(1);
            let monitor = Monitor::default();
            monitor.available.store(true, Release);
            monitor.push(&vec![0.25; 20000]);
            monitor.active.store(true, Release);
            let silent = Monitor::default();
            capture.start().unwrap();
            let mut expected = vec![];
            let mut differs = false;
            for block in 0..8 {
                let input: Vec<_> = (0..2048)
                    .map(|i| ((i + block * 2048) as f32 * 0.071).sin() * 12000.)
                    .collect();
                let mut actual = vec![0; 2048];
                let mut original_mix = vec![0; 2048];
                unsafe {
                    render(
                        converter,
                        Some(&reference),
                        &silent,
                        &off_capture,
                        1024,
                        input.as_ptr(),
                        original_mix.as_mut_ptr(),
                    );
                    render(
                        converter,
                        Some(&processor),
                        &monitor,
                        &capture,
                        1024,
                        input.as_ptr(),
                        actual.as_mut_ptr(),
                    );
                }
                differs |= actual != original_mix;
                expected.extend(
                    original_mix
                        .iter()
                        .flat_map(|v| ((*v >> 16) as i16).to_le_bytes()),
                );
            }
            assert!(
                differs,
                "the audible NES overlay must differ from the captured native mix"
            );
            assert_eq!(capture.status(), crate::capture::Status::Ready);
            let root = std::env::temp_dir().join(format!(
                "gr1-capture-compiled-{}-{width}",
                std::process::id()
            ));
            let mut save = capture.save(root.clone()).unwrap();
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let path = loop {
                if let Some(result) = save.poll() {
                    break result.unwrap();
                }
                assert!(std::time::Instant::now() < until);
                std::thread::yield_now();
            };
            let bytes = std::fs::read(path).unwrap();
            assert_eq!(&bytes[44..], expected, "width {width}: saved PCM matches a separate identical DSP/converter, before NES monitoring");
            assert!(expected.iter().any(|b| *b != 0));
            std::fs::remove_dir_all(root).unwrap();
        }
        crate::resonator::publish_motion(
            crate::resonator::Sound::default(),
            [0.; 7],
            Default::default(),
        );
    }
    #[test]
    #[ignore = "requires separately built original Rings processor library"]
    fn compiled_resonator_preserves_converter_ownership_scale_and_nes_monitor() {
        let file = std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap();
        let p = crate::resonator::Processor::load(std::path::Path::new(&file)).unwrap();
        crate::resonator::set("rings_enabled", 0.).unwrap();
        let m = Monitor::default();
        let capture = crate::capture::Recorder::prepare();
        let input: Vec<f32> = (0..2048).map(|i| ((i % 53) as f32 - 26.) * 400.).collect();
        let mut output = vec![0i32; 2048];
        unsafe {
            render(
                scale,
                Some(&p),
                &m,
                &capture,
                1024,
                input.as_ptr(),
                output.as_mut_ptr(),
            );
        }
        assert_eq!(
            output,
            input
                .iter()
                .map(|v| (*v * 65536.) as i32)
                .collect::<Vec<_>>()
        );
        crate::resonator::set("rings_enabled", 1.).unwrap();
        crate::resonator::set("rings_bypass", 1.).unwrap();
        unsafe {
            render(
                scale,
                Some(&p),
                &m,
                &capture,
                1024,
                input.as_ptr(),
                output.as_mut_ptr(),
            );
        }
        for i in 1024..2048 {
            assert_eq!(output[i], (input[i - 256] * 65536.) as i32);
        }
        m.available.store(true, Release);
        m.push(&vec![0.25; 4096]);
        m.active.store(true, Release);
        unsafe {
            render(
                scale,
                Some(&p),
                &m,
                &capture,
                1024,
                input.as_ptr(),
                output.as_mut_ptr(),
            );
        }
        let expected = (0.25f64 * 0.35f32 as f64 * i32::MAX as f64).round() as i32;
        assert!((output[2047] - expected).abs() < 8);
        assert_eq!(COUNT.load(Relaxed), 3);
        crate::resonator::set("rings_enabled", 0.).unwrap();
    }
}
