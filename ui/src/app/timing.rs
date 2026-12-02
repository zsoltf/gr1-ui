use std::time::{Duration, Instant};

/// An explicitly requested isolated capture trial can start the stock Play
/// path without the timed part/mode changes of the other diagnostic walks.
pub(super) fn start_capture_playback(app: &mut super::App) {
    if std::env::var("GR1_UI_TRACE").as_deref() != Ok("1")
        || std::env::var("GR1_UI_TRACE_CAPTURE_PLAY").as_deref() != Ok("1")
    {
        return;
    }
    if let Some(device) = &mut app.device {
        let already_playing = device.is_playing();
        if !already_playing {
            device.play();
        }
        eprintln!("[gr1-capture-trial] explicit original-engine Play probe; already_playing={already_playing}; no part/shared/save changes; temporary host shutdown ends probe");
    }
}

/// Opt-in measurements from the running path, not a target-frame-rate claim.
pub(super) struct FrameTiming {
    enabled: bool,
    screen: String,
    phase: String,
    last: Option<Instant>,
    intervals: Vec<f64>,
    stages: [f64; 4],
    display_stages: [f64; 3],
    display_frames: usize,
    transfers: [usize; 5],
    frames: usize,
    event_max: f64,
    waits: [u64; 4],
    wait_events: [u64; 6],
    early_wait_us: u64,
    early_wait_max_us: u64,
}
impl FrameTiming {
    pub fn new() -> Self {
        Self {
            enabled: std::env::var_os("GR1_UI_TRACE").is_some(),
            screen: String::new(),
            phase: String::new(),
            last: None,
            intervals: Vec::with_capacity(300),
            stages: [0.; 4],
            display_stages: [0.; 3],
            display_frames: 0,
            transfers: [0; 5],
            frames: 0,
            event_max: 0.,
            waits: [0; 4],
            wait_events: [0; 6],
            early_wait_us: 0,
            early_wait_max_us: 0,
        }
    }
    pub fn frame(
        &mut self,
        poll: Duration,
        sync: Duration,
        draw: Duration,
        present: Duration,
        display_stages: Option<[Duration; 3]>,
        upload_bytes: usize,
        upload_calls: usize,
        input: Option<Instant>,
        screen: &str,
    ) {
        if !self.enabled {
            return;
        }
        if self.screen != screen {
            self.emit();
            self.screen = screen.into();
            eprintln!("[gr1-stage] screen={screen}");
        }
        let now = Instant::now();
        if let Some(last) = self.last {
            self.intervals.push((now - last).as_secs_f64() * 1000.);
        }
        self.last = Some(now);
        self.frames += 1;
        for (i, t) in [poll, sync, draw, present].into_iter().enumerate() {
            self.stages[i] += t.as_secs_f64() * 1000.;
        }
        self.transfers[0] += upload_bytes;
        self.transfers[4] += upload_calls;
        self.transfers[if upload_bytes == 0 {
            3
        } else if upload_bytes == 800 * 480 * 4 {
            1
        } else {
            2
        }] += 1;
        if let Some(stages) = display_stages {
            self.display_frames += 1;
            for (sum, t) in self.display_stages.iter_mut().zip(stages) {
                *sum += t.as_secs_f64() * 1000.;
            }
        }
        if let Some(input) = input {
            self.event_max = self.event_max.max((now - input).as_secs_f64() * 1000.);
        }
        if self.intervals.len() == 300 {
            self.emit();
        }
    }
    pub fn wait(&mut self, timeout_ms: u32, remaining: Duration, event_kind: usize) {
        if !self.enabled {
            return;
        }
        let has_event = event_kind > 0;
        if has_event {
            self.wait_events[event_kind - 1] += 1;
        }
        self.waits[0] += 1;
        self.waits[1] += u64::from(timeout_ms == 0);
        if !remaining.is_zero() {
            if has_event {
                self.waits[3] += 1;
            } else {
                self.waits[2] += 1;
                let us = remaining.as_micros() as u64;
                self.early_wait_us += us;
                self.early_wait_max_us = self.early_wait_max_us.max(us);
            }
        }
    }
    pub fn phase(&mut self, phase: &str) {
        if self.enabled && self.phase != phase {
            self.emit();
            self.phase = phase.into();
            eprintln!("[gr1-phase] {phase}");
        }
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn disable(&mut self) {
        self.enabled = false;
    }
    fn emit(&mut self) {
        if !self.intervals.is_empty() {
            self.intervals.sort_by(f64::total_cmp);
            let n = self.intervals.len();
            let at = |q: usize| self.intervals[(n * q / 100).min(n - 1)];
            let frames = self.frames.max(1) as f64;
            eprintln!("[gr1-frame] interval_ms p50={:.2} p95={:.2} p99={:.2} max={:.2}; mean_ms native={:.2} view={:.2} draw={:.2} present={:.2}; received_event_to_present_max_ms={:.2} screen={} frames={}",at(50),at(95),at(99),at(100),self.stages[0]/frames,self.stages[1]/frames,self.stages[2]/frames,self.stages[3]/frames,self.event_max,self.screen,self.frames);
        }
        if self.display_frames > 0 {
            let [upload, copy, present] =
                self.display_stages.map(|t| t / self.display_frames as f64);
            eprintln!("[gr1-present] mean_ms texture_update={upload:.3} clear_copy={copy:.3} present={present:.3} screen={} frames={}",self.screen,self.display_frames);
        }
        if self.frames > 0 {
            eprintln!(
                "[gr1-transfer] bytes={} full={} partial={} unchanged={} screen={} frames={} calls={}",
                self.transfers[0],
                self.transfers[1],
                self.transfers[2],
                self.transfers[3],
                self.screen,
                self.frames,
                self.transfers[4]
            );
        }
        if self.waits[0] > 0 {
            eprintln!("[gr1-wait] calls={} zero_timeout={} early_none={} early_none_us={} early_none_max_us={} early_event={} event_kinds_window_mouse_key_controller_user_other={:?} screen={}", self.waits[0], self.waits[1], self.waits[2], self.early_wait_us, self.early_wait_max_us, self.waits[3], self.wait_events, self.screen);
        }
        self.waits = [0; 4];
        self.wait_events = [0; 6];
        self.early_wait_us = 0;
        self.early_wait_max_us = 0;
        self.transfers = [0; 5];
        self.display_stages = [0.; 3];
        self.display_frames = 0;
        self.intervals.clear();
        self.stages = [0.; 4];
        self.frames = 0;
        self.event_max = 0.;
    }
}

/// What the readback check compares from one poll to the next: the grain
/// coordinates, the focused part's scan, position and spray, and both LFO
/// outputs .
#[derive(Clone, Default, PartialEq)]
pub(super) struct Readback {
    pub grains: Vec<(f32, f32)>,
    pub scan: f32,
    pub position: f32,
    pub spray: f32,
    pub lfo: [f32; 2],
}

/// GR1_UI_TRACE=1: once per second, and whenever the screen id or the
/// focused part changes, one `[gr1-readback]` line: the screen id the engine
/// ran under, whether each readback changed during that span, the most grains
/// seen, and the cost of drawing the live strip on the frames that drew it.
pub(super) struct ReadbackTrace {
    enabled: bool,
    since: Option<Instant>,
    screen: Option<i32>,
    part: usize,
    frames: usize,
    last: Option<Readback>,
    /// grains, scan, position, spray, LFO 1, LFO 2
    changed: [bool; 6],
    grains_max: usize,
    strip_frames: usize,
    strip_total: f64,
    strip_max: f64,
    strip_mode: &'static str,
}
impl ReadbackTrace {
    pub fn new() -> Self {
        Self::with(std::env::var_os("GR1_UI_TRACE").is_some())
    }
    pub fn with(enabled: bool) -> Self {
        Self {
            enabled,
            since: None,
            screen: None,
            part: 0,
            frames: 0,
            last: None,
            changed: [false; 6],
            grains_max: 0,
            strip_frames: 0,
            strip_total: 0.,
            strip_max: 0.,
            strip_mode: "none",
        }
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    /// One frame's readback under `screen`, and the strip's drawing time and
    /// mode if this frame drew it. Returns the line when a span ends.
    pub fn frame(
        &mut self,
        now: Instant,
        t: f64,
        screen: Option<i32>,
        part: usize,
        readback: Readback,
        strip: Option<(Duration, &'static str)>,
    ) -> Option<String> {
        if !self.enabled {
            return None;
        }
        let mut line = None;
        let started = *self.since.get_or_insert(now);
        if self.frames > 0
            && (screen != self.screen
                || part != self.part
                || now - started >= Duration::from_secs(1))
        {
            line = Some(self.line(t, (now - started).as_secs_f64()));
            self.since = Some(now);
            self.frames = 0;
            self.changed = [false; 6];
            self.grains_max = 0;
            self.strip_frames = 0;
            self.strip_total = 0.;
            self.strip_max = 0.;
            self.strip_mode = "none";
        }
        self.screen = screen;
        self.part = part;
        self.frames += 1;
        if let Some(last) = &self.last {
            let differs = |a: f32, b: f32| a.to_bits() != b.to_bits();
            for (flag, moved) in self.changed.iter_mut().zip([
                last.grains != readback.grains,
                differs(last.scan, readback.scan),
                differs(last.position, readback.position),
                differs(last.spray, readback.spray),
                differs(last.lfo[0], readback.lfo[0]),
                differs(last.lfo[1], readback.lfo[1]),
            ]) {
                *flag |= moved;
            }
        }
        self.grains_max = self.grains_max.max(readback.grains.len());
        self.last = Some(readback);
        if let Some((time, mode)) = strip {
            let ms = time.as_secs_f64() * 1000.;
            self.strip_frames += 1;
            self.strip_total += ms;
            self.strip_max = self.strip_max.max(ms);
            self.strip_mode = mode;
        }
        line
    }
    fn line(&self, t: f64, seconds: f64) -> String {
        let [grains, scan, position, spray, lfo1, lfo2] = self.changed.map(u8::from);
        let mut line = format!(
            "[gr1-readback] t={t:.3} screen={} seconds={seconds:.2} frames={} part={} \
             changed grains={grains} scan={scan} position={position} spray={spray} \
             lfo1={lfo1} lfo2={lfo2} grains_max={} strip={}",
            self.screen.map_or("-".into(), |s| s.to_string()),
            self.frames,
            self.part + 1,
            self.grains_max,
            self.strip_mode,
        );
        if self.strip_frames > 0 {
            line += &format!(
                " strip_frames={} strip_draw_ms_mean={:.3} strip_draw_ms_max={:.3}",
                self.strip_frames,
                self.strip_total / self.strip_frames as f64,
                self.strip_max
            );
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(scan: f32, lfo: f32, grains: usize) -> Readback {
        Readback {
            grains: vec![(0.5, 0.5); grains],
            scan,
            position: 0.25,
            spray: 0.1,
            lfo: [lfo, 0.],
        }
    }

    #[test]
    fn readback_line_reports_each_second_and_each_screen_change() {
        let mut trace = ReadbackTrace::with(true);
        let start = Instant::now();
        let ms = |n: u64| start + Duration::from_millis(n);
        let strip = Some((Duration::from_micros(400), "live-60hz"));
        assert!(trace
            .frame(ms(0), 0., Some(4), 0, sample(0.1, 0.0, 3), strip)
            .is_none());
        assert!(trace
            .frame(ms(500), 0.5, Some(4), 0, sample(0.2, 0.5, 5), strip)
            .is_none());
        let line = trace
            .frame(ms(1000), 1., Some(4), 0, sample(0.2, 0.5, 5), None)
            .expect("one line per second");
        assert!(
            line.starts_with("[gr1-readback] t=1.000 screen=4 seconds=1.00 frames=2 part=1"),
            "{line}"
        );
        assert!(
            line.contains(
                "changed grains=1 scan=1 position=0 spray=0 lfo1=1 lfo2=0 grains_max=5 \
                 strip=live-60hz strip_frames=2 strip_draw_ms_mean=0.400 strip_draw_ms_max=0.400"
            ),
            "{line}"
        );
        // A new screen id closes the span at once; nothing moved under it.
        let line = trace
            .frame(ms(1100), 1.1, Some(0), 0, sample(0.2, 0.5, 5), None)
            .expect("a screen change ends the span");
        assert!(line.contains("screen=4 seconds=0.10 frames=1"), "{line}");
        assert!(
            line.contains(
                "changed grains=0 scan=0 position=0 spray=0 lfo1=0 lfo2=0 grains_max=5 strip=none"
            ),
            "{line}"
        );
        assert!(!line.contains("strip_frames"), "{line}");
    }

    #[test]
    fn the_trace_is_silent_unless_enabled() {
        let mut trace = ReadbackTrace::with(false);
        let now = Instant::now();
        for i in 0..200 {
            let at = now + Duration::from_millis(i * 20);
            assert!(trace
                .frame(at, 0., Some(4), 0, sample(i as f32, 0., 1), None)
                .is_none());
        }
    }
}

/// CLOCK_MONOTONIC aligns diagnostic phase boundaries with perf sample time.
fn monotonic_seconds() -> f64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) } == 0 {
        t.tv_sec as f64 + t.tv_nsec as f64 * 1e-9
    } else {
        f64::NAN
    }
}

/// Explicit, bounded device-only renderer exercise. No instrument/user-data,
/// note or transport writes unless MAIN_PLAY is explicitly requested;
/// optional diagnostic PNGs go to the requested
/// capture directory. The shared section is restored after the final view.
pub(super) struct RackWalk {
    original: crate::resonator::Shared,
    next: Instant,
    step: usize,
    done: bool,
    capture_dir: Option<std::path::PathBuf>,
    pending_capture: Option<(usize, String, Instant)>,
    parts: Option<PartsExercise>,
    main: Option<MainExercise>,
    compare: bool,
}
struct PartsExercise {
    volumes: [f32; 4],
    adsr_mode: f32,
    adsr_mode_text: String,
    next_input: Instant,
    reports: usize,
    stayed_in_parts: bool,
}
struct MainExercise {
    original: crate::device::abi::Multi,
    configured: crate::resonator::Shared,
    valid: bool,
    probe_playing: Option<bool>,
    post: Option<PostExercise>,
}
#[derive(Clone, Copy)]
struct PostExercise {
    mask: u32,
    mode: Option<u32>,
    parts: Option<u32>,
}
impl PostExercise {
    fn parse(mask: Option<&str>, mode: Option<&str>, parts: Option<&str>) -> Result<Self, String> {
        fn value(text: Option<&str>, lo: u32, hi: u32) -> Result<Option<u32>, String> {
            text.map(|s| {
                s.parse::<u32>()
                    .ok()
                    .filter(|v| (lo..=hi).contains(v))
                    .ok_or_else(|| format!("invalid diagnostic value {s:?}; expected {lo}..{hi}"))
            })
            .transpose()
        }
        Ok(Self {
            mask: value(mask, 0, 31)?.unwrap_or(31),
            mode: value(mode, 0, 2)?,
            parts: value(parts, 1, 4)?,
        })
    }
}
fn main_configuration(
    original: crate::device::abi::Multi,
    step: usize,
    fixed_parts: Option<u32>,
) -> crate::device::abi::Multi {
    let mut desired = original;
    if step < 3 {
        desired.partenables = [[1, 0, 0, 0], [1, 1, 0, 1], [1; 4]][step];
        desired.stencilnr_in_focus = if step == 1 { 1 } else { 0 };
        if let Some(parts) = fixed_parts {
            desired.partenables = match parts {
                1 => [1, 0, 0, 0],
                2 => [1, 1, 0, 0],
                3 => [1, 1, 0, 1],
                _ => [1; 4],
            };
            desired.stencilnr_in_focus = 0;
        }
    }
    desired
}
impl RackWalk {
    fn enabled(trace: Option<&str>, rack: Option<&str>, device: bool) -> bool {
        trace == Some("1") && rack == Some("1") && device
    }
    pub fn start(app: &mut super::App) -> Option<Self> {
        let compare = std::env::var("GR1_UI_TRACE_COMPARE").as_deref() == Ok("1");
        let parts_only = !compare && std::env::var("GR1_UI_TRACE_PARTS").as_deref() == Ok("1");
        let main_only =
            !compare && !parts_only && std::env::var("GR1_UI_TRACE_MAIN").as_deref() == Ok("1");
        let native_only =
            main_only && std::env::var("GR1_UI_TRACE_MAIN_NATIVE_ONLY").as_deref() == Ok("1");
        let requested = if parts_only || compare || main_only {
            Some("1".into())
        } else {
            std::env::var("GR1_UI_TRACE_RACK").ok()
        };
        if !Self::enabled(
            std::env::var("GR1_UI_TRACE").ok().as_deref(),
            requested.as_deref(),
            app.device.is_some(),
        ) {
            return None;
        }
        let parts = parts_only.then(|| PartsExercise {
            volumes: app
                .device
                .as_ref()
                .map(|d| d.performance.multis[d.performance.current].part_volumes)
                .unwrap(),
            adsr_mode: app.get("adsr_mode"),
            adsr_mode_text: app
                .device
                .as_ref()
                .unwrap()
                .system
                .text("adsr_slider_mode")
                .into(),
            next_input: Instant::now(),
            reports: 0,
            stayed_in_parts: true,
        });
        let setup_started = Instant::now();
        // These overrides exist only inside the explicitly enabled temporary
        // POST/Main exercise. Normal startup never reads or applies them.
        let post = if main_only && std::env::var("GR1_UI_TRACE_POST").as_deref() == Ok("1") {
            match PostExercise::parse(
                std::env::var("GR1_UI_TRACE_POST_MASK").ok().as_deref(),
                std::env::var("GR1_UI_TRACE_POST_MODE").ok().as_deref(),
                std::env::var("GR1_UI_TRACE_POST_PARTS").ok().as_deref(),
            ) {
                Ok(post) => Some(post),
                Err(error) => {
                    eprintln!("[gr1-post-walk] refused before writes: {error}");
                    return None;
                }
            }
        } else {
            None
        };
        let original = app.shared.clone();
        let mut active = original.clone();
        let modules = if native_only { 0. } else { 1. };
        active.sound.set("rings_enabled", modules).ok()?;
        active.motion.set("motion_tides_enabled", modules).ok()?;
        active.motion.set("motion_marbles_enabled", modules).ok()?;
        active.motion.routes = [crate::motion::Route::default(); crate::motion::ROUTE_CAPACITY];
        for (source, target, amount) in [(0, 1, 20.), (5, 2, 15.), (4, 4, 20.)] {
            active.motion.set_depth(target, source, amount).ok()?;
        }
        let all_routes =
            post.is_some() && std::env::var("GR1_UI_TRACE_POST_ALL_ROUTES").as_deref() == Ok("1");
        if all_routes {
            active.motion.routes = [crate::motion::Route::default(); crate::motion::ROUTE_CAPACITY];
            for target in 0..7 {
                for source in 0..8 {
                    active.motion.set_depth(target, source, 1.).ok()?;
                }
            }
        }
        if let Some(post) = post {
            for (id, bit) in [
                ("post_streams_enabled", 1),
                ("post_bands_enabled", 16),
                ("post_drive_enabled", 2),
                ("post_delay_enabled", 4),
                ("post_reverb_enabled", 8),
            ] {
                active
                    .post
                    .set(id, if post.mask & bit != 0 { 1. } else { 0. })
                    .ok()?;
            }
        }
        app.write_shared(active.clone());
        if app.shared != active {
            eprintln!("[gr1-rack-walk] refused: shared processor settings were not applied");
            return None;
        }
        let main = main_only.then(|| MainExercise {
            original: app
                .device
                .as_ref()
                .map(|d| d.performance.multis[d.performance.current])
                .unwrap(),
            configured: active.clone(),
            valid: true,
            probe_playing: (std::env::var("GR1_UI_TRACE_MAIN_PLAY").as_deref() == Ok("1"))
                .then(|| app.device.as_ref().unwrap().is_playing()),
            post,
        });
        eprintln!("[gr1-rack-walk] started: temporary Resonate/Drift/Scatter {}; Drift1->Structure20 X2->Brightness15 X1->Position20; no saves/recording; transport unchanged unless explicit MAIN_PLAY probe", if native_only { "off (native-only comparison)" } else { "on" });
        if all_routes {
            eprintln!("[gr1-post-walk] routes=all56 depth=1 replaces the three-route fixture; restored at completion");
        }
        eprintln!(
            "[gr1-rack-walk] setup_ms={:.2}",
            setup_started.elapsed().as_secs_f64() * 1000.
        );
        let capture_dir = std::env::var_os("GR1_UI_TRACE_RACK_CAPTURE")
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from);
        if capture_dir.is_some() {
            eprintln!("[gr1-rack-walk] CAPTURE MODE: PNG encoding enabled; frame/strip timing measurements suppressed");
        }
        Some(Self {
            capture_dir,
            pending_capture: None,
            parts,
            main,
            compare,
            original,
            next: Instant::now(),
            step: 0,
            done: false,
        })
    }
    pub fn frame(&mut self, app: &mut super::App, painter: &mut crate::draw::Painter) -> bool {
        if self.compare {
            return self.compare_frame(app);
        }
        if self.parts.is_some() {
            return self.parts_frame(app, painter);
        }
        if self.main.is_some() {
            return self.main_frame(app);
        }
        if self.done || Instant::now() < self.next {
            return false;
        }
        let navigation_started = Instant::now();
        match self.step {
            0..=3 => {
                let view = [3, 0, 1, 2][self.step];
                app.open_patch_page(super::patch_root::RESONATOR, None);
                if app.motion_ui.view != 3 {
                    app.action(super::Action::PatchItem(
                        super::patch_root::Item::MotionView(3),
                    ));
                }
                if view != 3 {
                    app.action(super::Action::PatchItem(
                        super::patch_root::Item::MotionView(view),
                    ));
                }
            }
            4 => {
                app.open_patch_page(super::patch_root::MACROS, None);
                for _ in 0..2 {
                    if app.macros_ui.view != super::macros_ui::View::Overview {
                        app.macros_escape();
                    }
                }
            }
            5 => app.action(super::Action::Nav(0)),
            6..=14 => app.open_patch_page(self.step - 4, None),
            15 | 16 => {
                app.open_sample_root(false);
                let page = if self.step == 15 {
                    super::sample_root::Page::Record
                } else {
                    super::sample_root::Page::Sample
                };
                if app.sample_ui.page != page {
                    app.open_sample_root(true);
                }
            }
            17..=21 => app.action(super::Action::OpenMenu(4, self.step - 17)),
            _ => {
                app.write_shared(self.original.clone());
                app.action(super::Action::Nav(0));
                self.done = true;
                eprintln!("[gr1-rack-walk] complete: original shared section restored; no saved files changed");
            }
        }
        eprintln!(
            "[gr1-rack-walk] step={} screen={} navigation_ms={:.2}",
            self.step,
            app.trace_screen(),
            navigation_started.elapsed().as_secs_f64() * 1000.
        );
        if !self.done && self.capture_dir.is_some() {
            self.pending_capture = Some((
                self.step,
                app.trace_screen(),
                Instant::now() + Duration::from_secs(1),
            ));
        }
        self.step += 1;
        self.next = Instant::now() + Duration::from_secs(6);
        true
    }
    pub fn phase(&self) -> &str {
        if self.main.is_some() {
            return match self.step {
                1 => "Main/one-part",
                2 => "Main/three-parts",
                3 => "Main/four-parts",
                4 => "Main/restored",
                _ => "Main/complete",
            };
        }
        if self.compare {
            return match self.step {
                1 => "compare-1/Main",
                2 => "compare-1/Parts",
                3 => "compare-1/ResonatorSound",
                4 => "compare-2/Main",
                5 => "compare-2/Parts",
                6 => "compare-2/ResonatorSound",
                _ => "compare/complete",
            };
        }
        if self.parts.is_none() {
            return "";
        }
        match self.step {
            1 => "Parts/idle",
            2 => "Parts/focus",
            3 => "Parts/encoder-volume",
            4 => "Parts/slider-pickup",
            5 => "Parts/restored-idle",
            _ => "Parts/complete",
        }
    }
    fn compare_frame(&mut self, app: &mut super::App) -> bool {
        let now = Instant::now();
        if self.done || now < self.next {
            return false;
        }
        let boundary = monotonic_seconds();
        let started = Instant::now();
        if self.step < 6 {
            match self.step % 3 {
                0 => app.action(super::Action::Nav(0)),
                1 => app.action(super::Action::OpenMenu(4, super::perf_root::PARTS)),
                _ => {
                    app.open_patch_page(super::patch_root::RESONATOR, None);
                    if app.motion_ui.view != 0 {
                        app.action(super::Action::PatchItem(
                            super::patch_root::Item::MotionView(0),
                        ));
                    }
                }
            }
        } else {
            app.write_shared(self.original.clone());
            app.action(super::Action::Nav(0));
            self.done = true;
            eprintln!("[gr1-compare] complete: original shared section restored={}; no saved files changed",app.shared==self.original);
        }
        self.step += 1;
        self.next = now + Duration::from_secs(6);
        eprintln!("[gr1-compare] phase={} screen={} monotonic_s={boundary:.6} navigation_ms={:.3} brightness={} parts={:?} enabled={:?}",self.phase(),app.trace_screen(),started.elapsed().as_secs_f64()*1000.,app.appearance.brightness,app.parts,app.enabled);
        if !self.done && self.capture_dir.is_some() {
            self.pending_capture = Some((
                self.step - 1,
                app.trace_screen(),
                now + Duration::from_secs(1),
            ));
        }
        true
    }
    fn main_frame(&mut self, app: &mut super::App) -> bool {
        if self.done {
            return false;
        }
        let main = self.main.as_mut().unwrap();
        if self.step > 0
            && (app.shared != main.configured
                || app
                    .device
                    .as_ref()
                    .is_some_and(|d| d.shared != main.configured))
            && main.valid
        {
            main.valid = false;
            eprintln!(
                "[gr1-main-walk] FAILED: shared section changed during part enable/focus phase"
            );
        }
        if Instant::now() < self.next {
            return false;
        }
        let started = Instant::now();
        if let Some(post) = main.post.filter(|_| self.step < 3) {
            let mut configured = main.configured.clone();
            let mode = post.mode.unwrap_or(self.step as u32);
            configured
                .post
                .set("post_streams_l_mode", mode as f32)
                .unwrap();
            configured
                .post
                .set("post_streams_r_mode", mode as f32)
                .unwrap();
            app.write_shared(configured.clone());
            main.configured = configured;
            eprintln!(
                "[gr1-post-walk] mode={} enabled_mask={} fixed_parts={:?} restored_at_completion=true",
                mode,
                main.configured.post.raw().enabled,
                post.parts
            );
        }
        let desired = main_configuration(main.original, self.step, main.post.and_then(|p| p.parts));
        let result = app.device.as_mut().unwrap().multi(|m| *m = desired);
        let applied = app.device_result(result).is_some();
        if self.step < 3 && main.probe_playing == Some(false) {
            let device = app.device.as_mut().unwrap();
            // Parts enabled after the first Play did not acquire notes in the
            // original probe. Retrigger only transport owned by this probe.
            if device.is_playing() {
                device.play();
            }
            device.play();
            eprintln!(
                "[gr1-main-walk] explicit playing probe: Play retriggered for phase={}; restored at completion", self.step
            );
        }
        app.action(super::Action::Nav(0));
        let observed = app.device.as_ref().unwrap().performance.multis[app.snapshot];
        let shared_ok =
            app.shared == main.configured && app.device.as_ref().unwrap().shared == main.configured;
        let exact = applied
            && observed == desired
            && observed.part_volumes.map(f32::to_bits) == desired.part_volumes.map(f32::to_bits)
            && shared_ok
            && app.tab == 0
            && app.enabled == desired.partenables.map(|v| v != 0)
            && app.part == desired.stencilnr_in_focus as usize;
        main.valid &= exact;
        if !exact {
            eprintln!("[gr1-main-walk] FAILED before rollback: applied={applied} desired={desired:?} observed={observed:?} app_enabled={:?} app_focus={} screen={} shared_preserved={shared_ok}", app.enabled, app.part + 1, app.trace_screen());
        }
        if self.step >= 4 || !exact {
            if !exact {
                let result = app.device.as_mut().unwrap().multi(|m| *m = main.original);
                app.device_result(result);
            }
            app.write_shared(self.original.clone());
            if let Some(original_playing) = main.probe_playing {
                let d = app.device.as_mut().unwrap();
                if d.is_playing() != original_playing {
                    d.play();
                }
                eprintln!(
                    "[gr1-main-walk] playing_restored={}",
                    d.is_playing() == original_playing
                );
            }
            self.done = true;
            let original = main.original;
            let d = app.device.as_ref().unwrap();
            let restored = d.performance.multis[d.performance.current] == original
                && d.performance.multis[d.performance.current]
                    .part_volumes
                    .map(f32::to_bits)
                    == original.part_volumes.map(f32::to_bits)
                && d.shared == self.original
                && app.shared == self.original
                && app.enabled == original.partenables.map(|v| v != 0)
                && app.part == original.stencilnr_in_focus as usize;
            eprintln!("[gr1-main-walk] complete: phases_valid={} original_multi_shared_restored={restored}; transport_probe={}; no recording/saves", main.valid, main.probe_playing.is_some());
        }
        self.step += 1;
        self.next = Instant::now() + Duration::from_secs(6);
        eprintln!("[gr1-main-walk] phase={} screen={} enabled={:?} focus={} shared_preserved={shared_ok} valid={exact} navigation_ms={:.3} monotonic_s={:.6}",self.phase(),app.trace_screen(),app.enabled,app.part + 1,started.elapsed().as_secs_f64()*1000.,monotonic_seconds());
        if !self.done && self.capture_dir.is_some() {
            self.pending_capture = Some((
                self.step - 1,
                app.trace_screen(),
                Instant::now() + Duration::from_secs(1),
            ));
        }
        true
    }
    fn parts_panel(
        app: &mut super::App,
        painter: &mut crate::draw::Painter,
        action: u8,
        value: u8,
    ) {
        app.dispatch_panel_events(
            painter,
            vec![crate::device::native::PanelEvent {
                action,
                value,
                text: None,
            }],
        );
    }
    fn restore_parts(&self, app: &mut super::App) -> bool {
        let Some(parts) = &self.parts else {
            return false;
        };
        let mode_restored = if let Some(d) = &mut app.device {
            let result = d.diagnostic_parts_slider_mode(&parts.adsr_mode_text);
            let success = result.is_ok();
            app.device_result(result);
            success
        } else {
            false
        };
        let success = if let Some(d) = &mut app.device {
            let result = d.part_volumes(parts.volumes);
            let success = result.is_ok();
            app.device_result(result);
            success
        } else {
            false
        };
        app.sync_device_view();
        let exact = success
            && mode_restored
            && app.get("adsr_mode") == parts.adsr_mode
            && app.device.as_ref().is_some_and(|d| {
                d.system.text("adsr_slider_mode") == parts.adsr_mode_text
                    && d.performance.multis[d.performance.current]
                        .part_volumes
                        .map(f32::to_bits)
                        == parts.volumes.map(f32::to_bits)
            });
        if !exact {
            eprintln!("[gr1-parts-walk] RESTORE FAILED: native volumes/mode did not match original readback");
        }
        exact
    }
    fn parts_frame(&mut self, app: &mut super::App, painter: &mut crate::draw::Painter) -> bool {
        if self.done {
            return false;
        }
        let now = Instant::now();
        if matches!(self.step, 3 | 4)
            && app.trace_screen() != "Perf/Parts"
            && self.parts.as_ref().unwrap().stayed_in_parts
        {
            self.parts.as_mut().unwrap().stayed_in_parts = false;
            eprintln!(
                "[gr1-parts-walk] JOURNEY FAILED: phase={} left Parts for {}",
                self.phase(),
                app.trace_screen()
            );
        }
        let transition = now >= self.next;
        if transition {
            let started = Instant::now();
            match self.step {
                0 => {
                    app.action(super::Action::OpenMenu(4, super::perf_root::PARTS));
                    for _ in 0..4 {
                        Self::parts_panel(app, painter, 5, 255);
                    }
                    eprintln!("[gr1-parts-walk] temporary original-engine Parts exercise: idle,focus,encoder volume restore,part-volume mode slider pickup,restored idle; original part/enabled/presets/channels unchanged; no notes/transport/saves");
                }
                1 => {}
                2 => {
                    for _ in 0..4 {
                        Self::parts_panel(app, painter, 5, 255);
                    }
                    Self::parts_panel(app, painter, 5, 1);
                    Self::parts_panel(app, painter, 7, 0);
                    Self::parts_panel(app, painter, 7, 0);
                }
                3 => {
                    Self::parts_panel(app, painter, 14, 0);
                    Self::parts_panel(app, painter, 14, 0);
                    // A genuine leave/entry rearms the menu's pickup even
                    // when the saved fader mode was already Part volume.
                    app.action(super::Action::Nav(0));
                    app.assignment_context();
                    if let Some(d) = &mut app.device {
                        let result = d.diagnostic_parts_slider_mode("2");
                        app.device_result(result);
                    }
                    app.action(super::Action::OpenMenu(4, super::perf_root::PARTS));
                    app.assignment_context();
                }
                4 => {
                    self.restore_parts(app);
                }
                _ => {
                    let parts_restored = self.restore_parts(app);
                    app.write_shared(self.original.clone());
                    let restored = parts_restored && app.shared == self.original;
                    app.action(super::Action::Nav(0));
                    self.done = true;
                    eprintln!("[gr1-parts-walk] complete: original native part volumes,ADSR mode,shared section restored={restored}; stayed_in_parts={}; no saved files changed", self.parts.as_ref().unwrap().stayed_in_parts);
                }
            }
            if !self.done && self.capture_dir.is_some() {
                self.pending_capture =
                    Some((self.step, app.trace_screen(), now + Duration::from_secs(1)));
            }
            self.step += 1;
            self.next = now + Duration::from_secs(6);
            let parts = self.parts.as_mut().unwrap();
            parts.reports = 0;
            parts.next_input = now;
            eprintln!(
                "[gr1-parts-walk] phase={} screen={} transition_ms={:.2}",
                self.phase(),
                app.trace_screen(),
                started.elapsed().as_secs_f64() * 1000.
            );
        }
        if self.done {
            return true;
        }
        let parts = self.parts.as_mut().unwrap();
        if now >= parts.next_input {
            match self.step {
                2 => {
                    Self::parts_panel(app, painter, 5, if parts.reports % 8 < 4 { 1 } else { 255 })
                }
                3 => Self::parts_panel(
                    app,
                    painter,
                    5,
                    if parts.reports % 2 == 0 { 255 } else { 1 },
                ),
                4 => {
                    let raw = match parts.reports {
                        0 => 900,
                        1 => crate::panel::native_fader_raw(app.volumes[0] / 100.),
                        n => {
                            if n % 2 == 0 {
                                220
                            } else {
                                200
                            }
                        }
                    };
                    app.assignment_input().pot(2, 2, raw);
                    app.poll_assignment();
                }
                _ => {}
            }
            parts.reports += 1;
            parts.next_input = now + Duration::from_millis(if self.step == 2 { 500 } else { 100 });
        }
        transition
    }
    pub fn capture_mode(&self) -> bool {
        self.capture_dir.is_some()
    }
    pub fn capture(&mut self, painter: &crate::draw::Painter) -> Option<std::path::PathBuf> {
        let Some((step, screen, after)) = &self.pending_capture else {
            return None;
        };
        if Instant::now() < *after {
            return None;
        }
        let mut captured = None;
        if let Some(dir) = &self.capture_dir {
            let path = dir.join(format!("{:02}-{}.png", step, screen.replace('/', "-")));
            let result = std::fs::create_dir_all(dir)
                .map_err(|e| e.to_string())
                .and_then(|_| painter.png(&path));
            match result {
                Ok(()) => {
                    eprintln!(
                        "[gr1-rack-capture] screen={screen} framebuffer={}",
                        path.display()
                    );
                    captured = Some(path);
                }
                Err(e) => eprintln!("[gr1-rack-capture] screen={screen} failed={e}"),
            }
        }
        self.pending_capture = None;
        captured
    }
}
/// Only the explicitly requested device capture pass calls this. The measured
/// walk never reads the renderer back or encodes either CPU/GPU PNG.
pub(super) fn capture_gpu(
    cpu_path: &std::path::Path,
    painter: &crate::draw::Painter,
    size: (u32, u32),
    rgb: &[u8],
) {
    let gpu_path = cpu_path.with_file_name(format!(
        "{}-gpu.png",
        cpu_path.file_stem().unwrap_or_default().to_string_lossy()
    ));
    let save = (|| -> Result<(), String> {
        if rgb.len() != size.0 as usize * size.1 as usize * 3 {
            return Err("unexpected RGB24 readback length".into());
        }
        let file = std::fs::File::create(&gpu_path).map_err(|e| e.to_string())?;
        let mut encoder = png::Encoder::new(file, size.0, size.1);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .map_err(|e| e.to_string())?
            .write_image_data(rgb)
            .map_err(|e| e.to_string())
    })();
    let mismatches = if size == (800, 480) && rgb.len() == 800 * 480 * 3 {
        Some(
            painter
                .pixels
                .chunks_exact(4)
                .zip(rgb.chunks_exact(3))
                .filter(|(cpu, gpu)| &cpu[..3] != *gpu)
                .count(),
        )
    } else {
        None
    };
    eprintln!("[gr1-gpu-capture] framebuffer={} dimensions={}x{} rgb_mismatching_pixels={mismatches:?} save={save:?}",gpu_path.display(),size.0,size.1);
}

impl super::App {
    pub(super) fn trace_screen(&self) -> String {
        match self.tab {
            0 => "Main".into(),
            1 if self.patch_ui.on_strip => "Patch/Pages".into(),
            1 if self.patch_ui.page == super::patch_root::RESONATOR => format!(
                "Patch/{}",
                ["Resonate", "Drift", "Scatter", "Rack"][self.motion_ui.view.min(3)]
            ),
            1 => format!("Patch/{}", super::patch_root::PAGES[self.patch_ui.page]),
            3 => format!("Sample/{}", self.sample_ui.page.name()),
            4 => format!("Perf/{}", super::perf_root::PAGES[self.perf.page]),
            _ => self.focus_context(),
        }
    }
}
#[cfg(test)]
mod rack_walk_tests {
    use super::*;
    #[test]
    fn main_walk_only_changes_enable_focus_then_restores_original_exactly() {
        let mut original = crate::device::abi::Multi::default();
        original.name[..5].copy_from_slice(b"Trial");
        original.patchnums = [3, 5, 12, 25];
        original.part_volumes = [-0., 0.51, 0.07, 1.];
        original.partenables = [1, 0, 1, 0];
        original.stencilnr_in_focus = 3;
        for (step, enables, focus) in [(0, [1, 0, 0, 0], 0), (1, [1, 1, 0, 1], 1), (2, [1; 4], 0)] {
            let value = main_configuration(original, step, None);
            assert_eq!(value.name, original.name);
            assert_eq!(value.patchnums, original.patchnums);
            assert_eq!(
                value.part_volumes.map(f32::to_bits),
                original.part_volumes.map(f32::to_bits)
            );
            assert_eq!(
                (value.partenables, value.stencilnr_in_focus),
                (enables, focus)
            );
        }
        for step in [3, 4] {
            let restored = main_configuration(original, step, None);
            assert_eq!(restored, original);
            assert_eq!(
                restored.part_volumes.map(f32::to_bits),
                original.part_volumes.map(f32::to_bits)
            );
        }
        for parts in 1..=4 {
            for step in 0..5 {
                let configured = main_configuration(original, step, Some(parts));
                if step < 3 {
                    assert_eq!(configured.partenables.iter().sum::<i32>(), parts as i32);
                    let mut rest = configured;
                    rest.partenables = original.partenables;
                    rest.stencilnr_in_focus = original.stencilnr_in_focus;
                    assert_eq!(rest, original);
                } else {
                    assert_eq!(configured, original);
                }
                assert_eq!(
                    configured.part_volumes.map(f32::to_bits),
                    original.part_volumes.map(f32::to_bits)
                );
            }
        }
        let defaults = PostExercise::parse(None, None, None).unwrap();
        assert_eq!(
            (defaults.mask, defaults.mode, defaults.parts),
            (31, None, None)
        );
        let fixed = PostExercise::parse(Some("16"), Some("2"), Some("3")).unwrap();
        assert_eq!(
            (fixed.mask, fixed.mode, fixed.parts),
            (16, Some(2), Some(3))
        );
        assert!(PostExercise::parse(Some("32"), None, None).is_err());
        assert!(PostExercise::parse(None, Some("3"), None).is_err());
        assert!(PostExercise::parse(None, None, Some("0")).is_err());
    }
    #[test]
    fn device_walk_requires_both_explicit_flags() {
        for (trace, rack, device, expected) in [
            (None, None, true, false),
            (Some("1"), None, true, false),
            (Some("1"), Some("0"), true, false),
            (Some("0"), Some("1"), true, false),
            (Some("1"), Some("1"), false, false),
            (Some("1"), Some("1"), true, true),
        ] {
            assert_eq!(RackWalk::enabled(trace, rack, device), expected);
        }
    }
}
