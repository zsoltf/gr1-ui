//! Mix capture: the Sample root's Capture page and Resonate's compact
//! buttons. Sample replacement uses the existing confirmation.
use super::rack::brackets;
use super::*;
use crate::capture::{Recorder, Save, Status, RATE, SECONDS};
use std::{path::PathBuf, sync::Arc};

/// Record/Stop (0) and Use take (1) on the Capture page; pointer hits use
/// the same rectangles.
pub(super) fn button_rect(n: usize) -> Rect {
    match n {
        0 => Rect(299, 338, 94, 30),
        _ => Rect(401, 338, 100, 30),
    }
}

#[derive(Default)]
pub(super) struct Ui {
    recorder: Option<Arc<Recorder>>,
    directory: Option<PathBuf>,
    job: Option<Save>,
    saved: Option<PathBuf>,
    auto_save: bool,
    error: Option<String>,
}
impl App {
    fn capture_recorder(&self) -> Option<Arc<Recorder>> {
        self.capture_ui.recorder.clone()
    }
    pub(super) fn capture_init(&mut self) {
        if let Some(device) = &self.device {
            self.capture_ui.recorder = Recorder::installed();
            self.capture_ui.directory =
                Some(device.layout.internal().join("samples/Rings Captures"));
        }
    }
    pub(super) fn capture_can_use(&self) -> bool {
        self.capture_ui.saved.is_some()
            && self
                .capture_ui
                .recorder
                .as_ref()
                .is_some_and(|r| r.status() == Status::Saved)
    }
    pub(super) fn capture_action(&mut self, action: usize) {
        let Some(recorder) = self.capture_recorder() else {
            self.notify("Mix capture is available on the GR-1");
            return;
        };
        if action == 1 {
            if recorder.status() == Status::Saved {
                if let Some(path) = self.capture_ui.saved.clone() {
                    self.confirm_capture(path);
                }
            }
            return;
        }
        match recorder.status() {
            Status::Recording => recorder.stop(),
            Status::Idle | Status::Saved => {
                if self.nes_active() || self.recording.is_some() {
                    self.notify("Stop the other recording before capturing the mix");
                    return;
                }
                match recorder.start() {
                    Ok(()) => {
                        self.capture_ui.auto_save = true;
                        self.capture_ui.error = None;
                    }
                    Err(e) => self.notify(&e),
                }
            }
            Status::Ready if recorder.frames() == 0 => {
                if self.nes_active() || self.recording.is_some() {
                    self.notify("Stop the other recording before capturing the mix");
                } else if let Err(e) = recorder.start() {
                    self.notify(&e);
                } else {
                    self.capture_ui.auto_save = true;
                    self.capture_ui.error = None;
                }
            }
            Status::Ready => self.capture_save(&recorder),
            Status::Stopping | Status::Saving => {}
        }
    }
    fn capture_save(&mut self, recorder: &Arc<Recorder>) {
        self.capture_ui.auto_save = false;
        let Some(directory) = self.capture_ui.directory.clone() else {
            return;
        };
        match recorder.save(directory) {
            Ok(job) => {
                self.capture_ui.error = None;
                self.capture_ui.job = Some(job);
            }
            Err(e) => {
                self.capture_ui.error = Some(e.clone());
                self.notify(&e);
            }
        }
    }
    pub(super) fn capture_frame(&mut self) -> bool {
        if let Some(result) = self.capture_ui.job.as_mut().and_then(Save::poll) {
            self.capture_ui.job = None;
            match result {
                Ok(path) => {
                    self.notify(&format!(
                        "Mix saved: {}",
                        path.file_name().unwrap().to_string_lossy()
                    ));
                    self.capture_ui.saved = Some(path);
                }
                Err(e) => {
                    self.capture_ui.error = Some(e.clone());
                    self.notify(&e);
                }
            }
            return true;
        }
        let Some(recorder) = self.capture_recorder() else {
            return false;
        };
        if self.capture_ui.auto_save && recorder.status() == Status::Ready {
            if recorder.frames() == 0 {
                self.capture_ui.auto_save = false;
                self.notify("The take was empty; record again");
            } else {
                self.capture_save(&recorder);
            }
            return true;
        }
        matches!(recorder.status(), Status::Recording | Status::Stopping)
    }
    /// The Sample root's Capture page; `focus` is the focused button.
    pub(super) fn draw_capture_page(&mut self, p: &mut Painter, focus: Option<usize>) {
        p.text_in(Face::Bold, 24, 55, 20, "Capture", INK);
        p.text_in(Face::Condensed, 24, 92, 16, "Processed stereo mix", INK2);
        p.text_in(
            Face::Condensed,
            24,
            116,
            16,
            &self.capture_path_label(),
            crate::draw::CONTROL_LABEL,
        );
        let recorder = self.capture_recorder();
        let frames = recorder.as_ref().map_or(0, |r| r.frames());
        let recording = recorder
            .as_ref()
            .is_some_and(|r| r.status() == Status::Recording);
        let seconds = frames as f32 / RATE as f32;
        p.round_rect(Rect(128, 162, 544, 154), 5, WELL);
        p.text_centered(
            Face::Bold,
            400.,
            215.,
            42,
            &format!("{seconds:04.1}"),
            if recording { VALUE_FOCUS } else { INK },
        );
        p.text_centered(
            Face::Condensed,
            400.,
            252.,
            16,
            &format!("seconds / {SECONDS} maximum"),
            INK3,
        );
        p.rect(Rect(152, 286, 496, 3), TRACK);
        p.rect(
            Rect(
                152,
                286,
                (496. * seconds / SECONDS as f32).clamp(0., 496.) as i32,
                3,
            ),
            if recording { VALUE_FOCUS } else { INK2 },
        );
        self.draw_capture_buttons(p, true, focus);
    }
    fn capture_path_label(&self) -> String {
        format!("Chain {}  >  processed stereo output", self.chain_name())
    }
    /// Resonate's compact capture buttons, with the Patch root's focus.
    pub(super) fn draw_capture(&mut self, p: &mut Painter) {
        let focus = (0..2).find(|n| {
            !self.patch_ui.on_strip && self.patch_active() == patch_root::Item::Capture(*n)
        });
        self.draw_capture_buttons(p, false, focus);
    }
    fn draw_capture_buttons(&mut self, p: &mut Painter, dedicated: bool, focus: Option<usize>) {
        use patch_root::Item;
        let recorder = self.capture_recorder();
        let status = recorder.as_ref().map_or(Status::Idle, |r| r.status());
        let frames = recorder.as_ref().map_or(0, |r| r.frames());
        let record = match status {
            Status::Recording => "Stop",
            Status::Stopping => "Stopping",
            Status::Saving => "Saving",
            Status::Ready if frames != 0 => "Retry save",
            _ => "Record",
        };
        let (x, y) = if dedicated { (299, 338) } else { (228, 386) };
        for (n, r, name, enabled) in [
            (0, Rect(x, y, 94, 30), record, recorder.is_some()),
            (
                1,
                Rect(x + 102, y, 100, 30),
                "Use take",
                status == Status::Saved && self.capture_ui.saved.is_some(),
            ),
        ] {
            let focused = focus == Some(n);
            super::components::action_button_state(p, r, name, focused, enabled);
            if focused {
                brackets(p, r, VALUE_FOCUS);
            }
            // The Sample root hits its fields itself.
            if !dedicated && (n == 0 || enabled) {
                self.rack_hit(r, Item::Capture(n));
            }
        }
        let idle = frames == 0
            && !matches!(
                status,
                Status::Recording | Status::Stopping | Status::Saving | Status::Saved
            );
        let caption = if recorder.is_none() || (idle && !dedicated) {
            // Nothing to report: no capture filler on the module face.
            String::new()
        } else if self.capture_ui.error.is_some() {
            "Take retained - retry save".into()
        } else if status == Status::Saved {
            self.capture_ui
                .saved
                .as_ref()
                .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            format!(
                "{} {:04.1} / {SECONDS}s",
                match status {
                    Status::Recording => "Recording",
                    Status::Stopping => "Stopping",
                    Status::Saving => "Saving",
                    Status::Ready => "Take",
                    _ => "Mix capture",
                },
                frames as f32 / RATE as f32
            )
        };
        if dedicated {
            p.text_centered(Face::Condensed, 400., 393., 16, &caption, INK3);
        } else {
            p.text_right(Face::Condensed, 780, 64, 13, &caption, INK3);
        }
        if frames != 0 && !dedicated {
            p.rect(Rect(230, 419, 198, 2), TRACK);
            p.rect(
                Rect(
                    230,
                    419,
                    (198. * frames as f32 / (RATE * SECONDS) as f32) as i32,
                    2,
                ),
                if status == Status::Recording {
                    VALUE_FOCUS
                } else {
                    INK3
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        panel_tests::Panel,
        patch_root::Item,
        sample_root::{Field, Page},
    };
    use super::*;

    #[test]
    #[ignore = "sustained public-DSP/App/capture/storage composition; use observe_instance_stress.py"]
    fn compiled_instance_mixed_hour() {
        use crate::capture::{Recorder, Status};
        use crate::resonator::{publish_graph, publish_shared, Processor};
        use std::io::Write;
        fn cpu_us() -> f64 {
            let mut t = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            assert_eq!(
                unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) },
                0
            );
            t.tv_sec as f64 * 1e6 + t.tv_nsec as f64 * 0.001
        }
        use super::super::instance_tests::{enter, focus};
        let path = std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap();
        let library = unsafe { libloading::Library::new(&path).unwrap() };
        let stats = unsafe {
            *library
                .get::<unsafe extern "C" fn(*mut u32)>(b"gr1_graph_stats\0")
                .unwrap()
        };
        let processor = Processor::load(Path::new(&path)).unwrap();
        let mut p = enter();
        let mut shared = p.app.shared.clone();
        let graph = shared.graph.as_mut().unwrap();
        graph.second.set("rings_enabled", 1.).unwrap();
        graph.routes.clear();
        for node in [1, 2, 9, 10] {
            graph.replace_pair(0, node, &[(0, 0, 1.), (1, 1, 1.)]);
            graph.replace_pair(node, 3, &[(0, 0, 0.2), (1, 1, 0.2)]);
        }
        for (from, to) in [(3, 4), (4, 5), (5, 7), (7, 8), (8, 0)] {
            graph.replace_pair(from, to, &[(0, 0, 1.), (1, 1, 1.)]);
        }
        for n in &mut graph.numberz {
            n.bank.set("post_numberz_enabled", 1.).unwrap();
            n.bank.set("post_numberz_mix", 70.).unwrap();
        }
        shared.sound.set("rings_enabled", 1.).unwrap();
        for id in [
            "post_streams_enabled",
            "post_bands_enabled",
            "post_drive_enabled",
            "post_delay_enabled",
            "post_reverb_enabled",
        ] {
            shared.post.set(id, 1.).unwrap();
        }
        shared.post.set("post_noise", 4.).unwrap();
        shared.motion.set("motion_tides_enabled", 1.).unwrap();
        shared.motion.set("motion_marbles_enabled", 1.).unwrap();
        p.app.write_shared(shared);
        focus(&mut p, Item::AudioMode(1));
        p.events(&[(7, 0)]);
        assert!(p.app.shared.graph.as_ref().unwrap().enabled);
        let recorder = Recorder::fixture(44100);
        let root = std::env::temp_dir().join(format!("gr1-instance-soak-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        p.app.capture_ui.recorder = Some(recorder.clone());
        p.app.capture_ui.directory = Some(root.clone());
        let mut trace = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(std::env::var("GR1_INSTANCE_TRACE").unwrap())
            .unwrap();
        let mut frames = 0u64;
        let mut edits = 0u64;
        let mut recalls = 0u64;
        let mut captures = 0u64;
        let mut adds = 0u64;
        let mut removes = 0u64;
        let mut callbacks = 0u64;
        let mut times = vec![];
        let mut cpus = vec![];
        let begin = Instant::now();
        let cpu_begin = cpu_us();
        let mut input = [0f32; 4096];
        let mut checksum = 0i64;
        let mut last_capture = None;
        let mut consumed = [0u32; 9];
        for phase in 0..720u32 {
            if phase % 24 == 0 {
                // Resonate's face keeps its own capture buttons.
                p.app.open_module_page(2);
                p.events(&[]);
                focus(&mut p, Item::Capture(0));
                p.events(&[(7, 0)]);
                assert_eq!(recorder.status(), Status::Recording);
            }
            // Every five virtual seconds: real source-first panel entry, extra face,
            // CV depth and program/POT/Mix edits, signed route and trigger changes.
            let source = phase as usize % 8;
            p.app.open_module_page(if source < 4 { 3 } else { 4 });
            p.events(&[]);
            focus(&mut p, Item::MotionSource(source));
            p.events(&[(7, 0)]);
            p.app.open_module_page(11);
            p.events(&[]);
            let node = if phase % 3 == 0 { 2 } else { 9 + phase % 2 };
            focus(&mut p, Item::AudioNode(node));
            p.events(&[(7, 0)]);
            let target = if node == 2 {
                phase as usize % 7
            } else {
                36 + phase as usize % 4
            };
            let setting = Item::Setting(
                p.app
                    .setting_index(crate::motion::target_id(target).unwrap()),
            );
            focus(&mut p, setting);
            p.events(&[(7, 0), (5, if phase & 1 == 0 { 3 } else { 253 }), (7, 0)]);
            edits += 1;
            p.app
                .assignment_input()
                .button(crate::panel::PATCH, true, false);
            p.app.poll_assignment();
            p.events(&[]);
            if node >= 9 {
                for id in [
                    crate::numberz::PROGRAM,
                    "post_numberz_pot0",
                    "post_numberz_mix",
                ] {
                    let setting = Item::Setting(p.app.setting_index(id));
                    focus(&mut p, setting);
                    p.events(&[(7, 0), (5, if phase % 12 < 6 { 1 } else { 255 }), (7, 0)]);
                    edits += 1;
                }
            } else {
                p.app.motion_arm(12 + phase as usize % 3);
                focus(&mut p, Item::MotionTrigger);
                p.events(&[(7, 0)]);
                p.app
                    .assignment_input()
                    .button(crate::panel::PATCH, true, false);
                p.app.poll_assignment();
                p.events(&[]);
                edits += 1;
            }
            p.events(&[(14, 0)]);
            focus(&mut p, Item::AudioConn(node, 3));
            p.events(&[(7, 0)]);
            let desired = if phase & 1 == 0 { -0.25 } else { 0.35 };
            let mut delta = ((desired - p.app.audio_gain()) * 100.).round() as i32;
            while delta != 0 {
                let step = delta.clamp(-100, 100);
                p.events(&[(5, step as i8 as u8)]);
                delta -= step;
            }
            p.events(&[(7, 0), (14, 0)]);
            edits += 1;
            if phase % 6 == 0 {
                focus(&mut p, Item::AudioConn(node, 3));
                p.events(&[(7, 0), (7, 0)]);
                focus(&mut p, Item::AudioDetail(2));
                p.events(&[(7, 0)]);
                focus(&mut p, Item::AudioChannel(0, 1));
                p.events(&[(7, 0), (5, 236), (7, 0)]);
                focus(&mut p, Item::AudioChannel(1, 0));
                p.events(&[(7, 0), (5, 10), (7, 0), (14, 0), (14, 0)]);
                edits += 2;
            }
            if phase % 12 == 0 {
                focus(&mut p, Item::AudioAdd);
                super::super::audio_add::tests::place_unconnected(&mut p);
                adds += 1;
            }
            if phase % 12 == 6 {
                let id = p
                    .app
                    .shared
                    .graph
                    .as_ref()
                    .unwrap()
                    .numberz
                    .last()
                    .unwrap()
                    .id;
                focus(&mut p, Item::AudioRemove(id));
                // Opens the confirmation on Cancel; turn to Remove, press.
                p.events(&[(7, 0), (5, 1), (7, 0)]);
                removes += 1;
            }
            let end = frames + 220500;
            while frames < end {
                publish_shared(
                    p.app.shared.sound,
                    [0.; 7],
                    p.app.shared.motion.raw([0.; 12]),
                    p.app.shared.post.raw(),
                );
                publish_graph(&p.app.shared).unwrap();
                let count = ([73, 128, 255, 1024, 2048][callbacks as usize % 5] as u64)
                    .min(end - frames) as usize;
                for n in 0..count {
                    let t = (frames + n as u64) as f64;
                    input[n * 2] = (t * 0.043).sin() as f32 * 4096.;
                    input[n * 2 + 1] = (t * 0.071).cos() as f32 * 2048.;
                }
                let cpu = cpu_us();
                let mark = Instant::now();
                let pcm = crate::device::render_fixture(&processor, &recorder, &input[..count * 2]);
                if callbacks % 16 == 0 {
                    times.push(mark.elapsed().as_secs_f64() * 1e6);
                    cpus.push((cpu_us() - cpu) as f64);
                }
                // Independently inspect floating-point processor output too: the
                // converter intentionally saturates and would otherwise hide NaNs.
                let live = crate::resonator::live().unwrap();
                assert!(live.0.iter().chain(live.1.iter()).all(|v| v.is_finite()));
                checksum = checksum.wrapping_add(pcm.iter().map(|v| *v as i64).sum::<i64>());
                frames += count as u64;
                callbacks += 1;
                p.app.capture_frame();
            }
            if phase % 24 == 0 {
                let deadline = Instant::now() + Duration::from_secs(5);
                while recorder.status() != Status::Saved || p.app.capture_ui.saved == last_capture {
                    p.app.capture_frame();
                    assert!(Instant::now() < deadline);
                    std::thread::yield_now();
                }
                let take = p.app.capture_ui.saved.clone().unwrap();
                assert_eq!(std::fs::metadata(&take).unwrap().len(), 44 + 44100 * 4);
                let recalled = crate::device::tests::capture_disk_roundtrip(&p.app.shared, &take);
                p.app.write_shared(recalled);
                last_capture = Some(take);
                captures += 1;
                recalls += 1;
            } else if phase % 12 == 0 {
                let recalled = crate::device::tests::matrix_disk_roundtrip(&p.app.shared);
                p.app.write_shared(recalled);
                recalls += 1;
            }
            p.events(&[]);
            let mut counters = [0u32; 3];
            unsafe {
                stats(counters.as_mut_ptr());
            }
            for (i, node) in [1, 2, 3, 4, 5, 7, 8, 9, 10].into_iter().enumerate() {
                let now = processor.observed_node_frames(node);
                assert!(
                    now > consumed[i],
                    "node{node} must process in every mixed phase"
                );
                consumed[i] = now;
            }
            let row = serde_json::json!({"node_frames":consumed,"phase":phase+1,"frames":frames,"edits":edits,"adds":adds,"removes":removes,"captures":captures,"recalls":recalls,"callbacks":callbacks,"resources":counters[0],"plans":counters[1],"retirements":counters[2],"elapsed_seconds":begin.elapsed().as_secs_f64()});
            writeln!(trace, "{row}").unwrap();
            trace.flush().unwrap();
            if std::env::var_os("GR1_INSTANCE_STALL").is_some() && phase == 1 {
                unsafe {
                    libc::raise(libc::SIGSTOP);
                }
            }
        }
        times.sort_by(f64::total_cmp);
        cpus.sort_by(f64::total_cmp);
        let percentile = |v: &Vec<f64>, n: usize| v[(v.len() - 1) * n / 100];
        let mut counters = [0; 3];
        unsafe {
            stats(counters.as_mut_ptr());
        }
        let summary = serde_json::json!({"complete":true,"frames":frames,"virtual_seconds":frames as f64/44100.,"wall_seconds":begin.elapsed().as_secs_f64(),"cpu_seconds":(cpu_us()-cpu_begin) as f64/1e6,"edits":edits,"adds":adds,"removes":removes,"captures":captures,"recalls":recalls,"callbacks":callbacks,"retirements":counters[2],"resources":counters[0],"plans":counters[1],"callback_wall_us":[percentile(&times,50),percentile(&times,95),percentile(&times,99),times.last().unwrap()],"callback_cpu_us":[percentile(&cpus,50),percentile(&cpus,95),percentile(&cpus,99),cpus.last().unwrap()],"checksum":checksum});
        writeln!(trace, "{summary}").unwrap();
        trace.flush().unwrap();
        println!("{summary}");
        assert_eq!(frames, 158760000);
        assert_eq!(adds, removes);
        assert!(counters[2] > 720);
        drop(processor);
        unsafe {
            stats(counters.as_mut_ptr());
        }
        assert_eq!(&counters[..2], &[0, 0]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires the matched public Envelope DSP library"]
    fn compiled_envelope_capture_edit_save_drop_and_reopen() {
        use super::super::envelope_tests::{focus, module, setup};
        let processor = crate::resonator::Processor::load(Path::new(
            &std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap(),
        ))
        .unwrap();
        let mut p = setup();
        module(&mut p, 12);
        focus(&mut p, Item::EnvelopeTap);
        p.events(&[(7, 0), (5, 1), (7, 0)]);
        assert_eq!(
            p.app.shared.motion.envelope.tap,
            crate::follower::Tap::Output
        );
        let recorder = Recorder::fixture(44100);
        let directory =
            std::env::temp_dir().join(format!("gr1-envelope-capture-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        p.app.capture_ui.recorder = Some(recorder.clone());
        p.app.capture_ui.directory = Some(directory.clone());
        // Resonate's face keeps its own capture buttons.
        module(&mut p, 2);
        focus(&mut p, Item::Capture(0));
        p.events(&[(7, 0)]);
        let mut captured = vec![];
        for block in 0..360 {
            if matches!(block, 70 | 120) {
                module(&mut p, 12);
                let item = Item::Setting(p.app.setting_index("envelope_sensitivity"));
                focus(&mut p, item);
                p.events(&[(7, 0), (5, if block == 70 { 3 } else { 253 }), (7, 0)]);
            }
            crate::resonator::publish_shared(
                p.app.shared.sound,
                [0.; 7],
                p.app.shared.motion.raw([0.; 12]),
                p.app.shared.post.raw(),
            );
            crate::resonator::publish_graph(&p.app.shared).unwrap();
            let signal: Vec<_> = (0..128)
                .flat_map(|n| {
                    let t = (block * 128 + n) as f32;
                    [(t * 0.043).sin() * 12000., (t * 0.071).cos() * 8000.]
                })
                .collect();
            captured.extend(crate::device::render_fixture(
                &processor, &recorder, &signal,
            ));
            p.app.capture_frame();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while p.app.capture_ui.saved.is_none() {
            p.app.capture_frame();
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        let take = p.app.capture_ui.saved.clone().unwrap();
        let wav = std::fs::read(&take).unwrap();
        let expected: Vec<u8> = captured[..44100 * 2]
            .iter()
            .flat_map(|v| ((*v >> 16) as i16).to_le_bytes())
            .collect();
        assert_eq!(&wav[44..], &expected);
        assert!(expected.iter().any(|v| *v != 0));
        module(&mut p, 10);
        focus(&mut p, Item::Capture(1));
        p.events(&[(7, 0), (5, 1), (7, 0)]);
        assert_eq!(
            p.app.patch().sample,
            take.file_name().unwrap().to_str().unwrap()
        );
        p.events(&[(35, 0), (2, 1), (2, 1)]);
        assert_eq!(p.app.performance_shared[0], p.app.shared);
        let saved = p.app.shared.clone();
        let reopened = crate::device::tests::capture_disk_roundtrip(&saved, &take);
        drop(processor);
        let mut fresh = Panel::new();
        fresh.app.write_shared(reopened);
        assert_eq!(fresh.app.shared, saved);
        assert_eq!(
            fresh.app.shared.motion.envelope.tap,
            crate::follower::Tap::Output
        );
        let next = crate::resonator::Processor::load(Path::new(
            &std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap(),
        ))
        .unwrap();
        crate::resonator::publish_shared(
            fresh.app.shared.sound,
            [0.; 7],
            fresh.app.shared.motion.raw([0.; 12]),
            fresh.app.shared.post.raw(),
        );
        crate::resonator::publish_graph(&fresh.app.shared).unwrap();
        let silence = [0.; 256];
        for _ in 0..64 {
            unsafe {
                next.input(128, silence.as_ptr());
            }
            crate::resonator::publish_graph(&fresh.app.shared).unwrap();
        }
        assert_eq!(
            crate::resonator::envelope_live().unwrap().1,
            0.,
            "history is not saved or shared across processor instances"
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    #[ignore = "requires public DSP library; run compiled tests serially"]
    fn compiled_combined_edit_capture_midi_save_and_reopen() {
        use crate::app::patch_root::Item;
        use crate::device::{render_fixture, tests::capture_disk_roundtrip};
        use crate::resonator::{publish_graph, publish_shared, Processor};
        fn focus_any(p: &mut Panel, item: Item) {
            let items = p.app.page_items(p.app.patch_ui.page);
            let from = items
                .iter()
                .position(|i| *i == p.app.patch_active())
                .unwrap();
            let to = items.iter().position(|i| *i == item).unwrap();
            p.events(&[(5, (to as i32 - from as i32) as i8 as u8)]);
            assert_eq!(p.app.patch_active(), item);
        }
        fn setting(p: &mut Panel, id: &str, delta: i8, keep: bool) {
            let item = Item::Setting(p.app.setting_index(id));
            focus_any(p, item);
            p.events(&[(7, 0), (5, delta as u8), (if keep { 7 } else { 14 }, 0)]);
        }
        fn connect(p: &mut Panel, source: u32, target: u32) {
            focus_any(p, Item::AudioOut(source, false));
            p.events(&[(7, 0)]);
            focus_any(
                p,
                Item::AudioNode(if target == 0 {
                    super::super::audio_canvas::OUTPUT
                } else {
                    target
                }),
            );
            p.events(&[(7, 0), (7, 0), (14, 0)]);
        }
        fn tick(p: &Panel, processor: &Processor, recorder: &Recorder, pcm: &mut Vec<i32>) {
            // Device is absent: explicitly bridge App's accepted Shared to the
            // production publisher. The original engine's granular mix and
            // final-format conversion are substituted, never loaded here.
            publish_shared(
                p.app.shared.sound,
                [0.; 7],
                p.app.shared.motion.raw([0.; 12]),
                p.app.shared.post.raw(),
            );
            publish_graph(&p.app.shared).unwrap();
            let input: Vec<f32> = (0..128)
                .flat_map(|n| {
                    let t = (pcm.len() / 2 + n) as f32;
                    [(t * 0.043).sin() * 4096., (t * 0.071).cos() * 2048.]
                })
                .collect();
            pcm.extend(render_fixture(processor, recorder, &input));
        }
        let processor = Processor::load(Path::new(
            &std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap(),
        ))
        .unwrap();
        let mut p = Panel::new();
        let recorder = Recorder::fixture(44100);
        let root =
            std::env::temp_dir().join(format!("gr1-combined-workflow-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        p.app.capture_ui.recorder = Some(recorder.clone());
        p.app.capture_ui.directory = Some(root.clone());
        let original_patch = p.app.patch().clone();
        let mut pcm = vec![];
        assert_eq!(
            p.app.capture_path_label(),
            "Chain Linear  >  processed stereo output"
        );
        // Start capture on Resonate's face, then open Chain while it keeps
        // recording.
        p.app.open_module_page(2);
        p.events(&[]);
        focus(&mut p, Item::Capture(0));
        p.events(&[(7, 0)]);
        p.app.open_module_page(11);
        assert_eq!(p.app.patch_ui.page, super::super::patch_root::AUDIO_MATRIX);
        tick(&p, &processor, &recorder, &mut pcm);
        for _ in 0..2 {
            focus_any(&mut p, Item::AudioAdd);
            super::super::audio_add::tests::place_unconnected(&mut p);
            tick(&p, &processor, &recorder, &mut pcm);
        }
        focus_any(&mut p, Item::AudioMode(1));
        p.events(&[(7, 0)]);
        assert!(p.app.capture_path_label().starts_with("Chain Custom chain"));
        for (node, program) in [(9, 7), (10, 43)] {
            connect(&mut p, 0, node);
            connect(&mut p, node, 0);
            let original = p.app.shared.graph.clone();
            focus_any(&mut p, Item::AudioConn(node, 0));
            p.events(&[(7, 0), (5, 231)]); // 1.00 -> 0.75, then cancel.
            assert_ne!(p.app.shared.graph, original);
            tick(&p, &processor, &recorder, &mut pcm);
            p.events(&[(14, 0)]);
            assert_eq!(p.app.shared.graph, original);
            p.events(&[(7, 0), (5, 241), (7, 0), (14, 0)]);
            let routes = p.app.shared.graph.as_ref().unwrap().pair_routes(node, 0);
            assert_eq!(routes.len(), 2);
            assert!(routes.iter().all(|r| (r.2 - 0.85).abs() < 0.00001));
            focus_any(&mut p, Item::AudioNode(node));
            p.events(&[(7, 0)]);
            assert_eq!(p.app.audio_ui.instance, Some(node));
            let on = Item::Setting(p.app.setting_index("post_numberz_enabled"));
            focus_any(&mut p, on);
            p.events(&[(7, 0)]);
            assert_eq!(p.app.get("post_numberz_enabled"), 1.);
            setting(&mut p, crate::numberz::PROGRAM, program, true);
            tick(&p, &processor, &recorder, &mut pcm);
            let old = p.app.get("post_numberz_pot0");
            setting(&mut p, "post_numberz_pot0", 5, false);
            assert_eq!(p.app.get("post_numberz_pot0"), old);
            setting(&mut p, "post_numberz_pot0", 3, true);
            // Bypass and re-enable this exact instance during capture.
            focus_any(&mut p, on);
            p.events(&[(7, 0)]);
            tick(&p, &processor, &recorder, &mut pcm);
            p.events(&[(7, 0)]);
            for _ in 0..20 {
                tick(&p, &processor, &recorder, &mut pcm);
            }
            p.events(&[(14, 0)]);
            assert_eq!(
                p.app.patch_active(),
                Item::PluginTab(super::super::patch_menu::Plug::Fv1(node))
            );
        }
        // Ordinary controller input still belongs to the primary control,
        // even while an extra NumberZ instance is visible.
        let target = crate::midi::target("post_numberz_pot1").unwrap();
        let mut shared = p.app.shared.clone();
        shared.midi.push(crate::midi::Binding {
            channel: 2,
            cc: 20,
            target,
        });
        p.app.write_shared(shared);
        focus_any(&mut p, Item::AudioNode(10));
        p.events(&[(7, 0)]);
        let extra = p.app.shared.graph.as_ref().unwrap().numberz.clone();
        assert!(p.app.midi_input().capture(2, 20, 127));
        p.app.poll_resonator_midi();
        assert_eq!(p.app.shared.post.get("post_numberz_pot1"), Some(100.));
        assert_eq!(p.app.shared.graph.as_ref().unwrap().numberz, extra);
        tick(&p, &processor, &recorder, &mut pcm);
        p.app.open_module_page(2);
        p.events(&[]);
        focus(&mut p, Item::Capture(0));
        p.events(&[(7, 0)]);
        assert_eq!(recorder.status(), Status::Stopping);
        render_fixture(&processor, &recorder, &[0.; 256]);
        let until = Instant::now() + Duration::from_secs(5);
        while p.app.capture_ui.saved.is_none() {
            p.app.capture_frame();
            assert!(Instant::now() < until);
            std::thread::yield_now();
        }
        let take = p.app.capture_ui.saved.clone().unwrap();
        let wav = std::fs::read(&take).unwrap();
        let expected: Vec<u8> = pcm
            .iter()
            .flat_map(|v| ((*v >> 16) as i16).to_le_bytes())
            .collect();
        assert_eq!(&wav[44..], expected);
        assert!(expected.iter().any(|v| *v != 0));
        focus(&mut p, Item::Capture(1));
        p.events(&[(7, 0), (14, 0)]);
        assert_eq!(p.app.patch().sample, original_patch.sample);
        p.events(&[(7, 0), (5, 1), (7, 0)]);
        assert_eq!(
            p.app.patch().sample,
            take.file_name().unwrap().to_str().unwrap()
        );
        assert_eq!(p.app.patch().routes, original_patch.routes);
        assert_eq!(p.app.patch().macros, original_patch.macros);
        // The real Save sheet and bulk dispatch; desktop persistence is memory.
        // The separate production directory transaction below exercises disk.
        p.events(&[(35, 0), (2, 1), (2, 1)]);
        assert!(!p.app.overlay_active());
        let saved = p.app.shared.clone();
        assert_eq!(p.app.performance_shared[0], saved);
        let disk = capture_disk_roundtrip(&saved, &take);
        let mut reopened = Panel::new();
        reopened.app.write_shared(disk);
        assert_eq!(reopened.app.shared, saved);
        assert!(reopened.app.midi_input().capture(2, 20, 0));
        reopened.app.poll_resonator_midi();
        assert_eq!(reopened.app.shared.post.get("post_numberz_pot1"), Some(0.));
        assert_eq!(reopened.app.shared.graph, saved.graph);
        // Retain an actual production-renderer frame for visual inspection.
        p.app.open_module_page(10);
        p.app.render(&mut p.painter);
        if let Some(out) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.painter
                .png(&Path::new(&out).join("combined-capture-matrix.png"))
                .unwrap();
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    fn sample_focus(p: &mut Panel, field: Field) {
        let fields = Page::Capture.fields();
        let from = fields
            .iter()
            .position(|f| *f == p.app.sample_field())
            .unwrap();
        let to = fields.iter().position(|f| *f == field).unwrap();
        p.events(&[(5, (to as i32 - from as i32) as i8 as u8)]);
        assert_eq!(p.app.sample_field(), field);
    }
    fn focus(p: &mut Panel, item: Item) {
        let items = p.app.motion_items();
        let from = items
            .iter()
            .position(|i| *i == p.app.patch_active())
            .unwrap();
        let to = items.iter().position(|i| *i == item).unwrap();
        p.events(&[(5, (to as i32 - from as i32) as i8 as u8)]);
        assert_eq!(p.app.patch_active(), item);
    }
    #[test]
    fn panel_records_stops_saves_after_exit_and_uses_the_existing_guarded_confirmation() {
        let mut p = Panel::new();
        let recorder = Recorder::fixture(4096);
        let root = std::env::temp_dir().join(format!("gr1-mix-panel-{}", std::process::id()));
        p.app.capture_ui.recorder = Some(recorder.clone());
        p.app.capture_ui.directory = Some(root.clone());
        let original = p.app.patch().clone();
        // Shift+Sample: Record, then Sample, then Capture.
        p.events(&[(15, 0), (15, 0), (15, 0)]);
        assert_eq!(p.app.sample_ui.page, Page::Capture);
        sample_focus(&mut p, Field::Capture(0));
        assert!(!p.app.capture_can_use(), "Use take waits for a take");
        let before = p.painter.save(Rect(299, 338, 94, 30));
        p.events(&[(7, 0)]);
        assert_eq!(recorder.status(), Status::Recording);
        assert_ne!(
            before,
            p.painter.save(Rect(299, 338, 94, 30)),
            "Record becomes Stop in the retained scene"
        );
        // Substitute already-converted native PCM. The C-ABI test covers the tap.
        recorder.render_i32(&vec![0x23456789; 4096]);
        p.app.capture_frame();
        p.app.render(&mut p.painter);
        if let Some(out) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.painter
                .png(&Path::new(&out).join("mix-recording.png"))
                .unwrap();
        }
        p.events(&[(7, 0)]);
        assert_eq!(recorder.status(), Status::Stopping);
        assert!(
            p.app.capture_ui.job.is_none(),
            "no copy before the callback acknowledgement"
        );
        recorder.render_i32(&[]);
        p.app.shift = true;
        p.events(&[(14, 0)]);
        p.app.shift = false;
        assert_eq!(p.app.tab, 0);
        let until = Instant::now() + Duration::from_secs(5);
        while p.app.capture_ui.saved.is_none() {
            p.app.capture_frame();
            assert!(Instant::now() < until);
            std::thread::yield_now();
        }
        let saved = p.app.capture_ui.saved.clone().unwrap();
        assert_eq!(recorder.status(), Status::Saved);
        assert!(saved.is_file());
        assert_eq!(p.app.patch().sample, original.sample);
        // Shift+Sample lands on Record; Capture is two steps on.
        p.events(&[(15, 0)]);
        assert_eq!(p.app.sample_ui.page, Page::Record);
        p.events(&[(15, 0), (15, 0)]);
        assert_eq!(p.app.sample_ui.page, Page::Capture);
        sample_focus(&mut p, Field::Capture(1));
        p.events(&[(7, 0)]);
        assert!(matches!(
            p.app.files_ui.layers.last(),
            Some(overlay::Layer::Confirm(_))
        ));
        p.events(&[(14, 0)]);
        assert_eq!(p.app.patch().sample, original.sample);
        assert!(saved.is_file());
        p.events(&[(7, 0)]);
        p.app.snapshot += 1;
        p.events(&[(5, 1), (7, 0)]);
        assert!(p.app.toast.contains("target patch changed"));
        assert_eq!(p.app.patch().sample, original.sample);
        p.app.snapshot -= 1;
        sample_focus(&mut p, Field::Capture(1));
        p.events(&[(7, 0), (5, 1), (7, 0)]);
        assert_eq!(
            p.app.patch().sample,
            saved.file_name().unwrap().to_str().unwrap()
        );
        assert_eq!(p.app.patch().routes, original.routes);
        assert_eq!(p.app.patch().macros, original.macros);
        assert!(saved.is_file());
        std::fs::remove_dir_all(root).unwrap();
    }
}
