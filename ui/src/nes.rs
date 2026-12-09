//! One worker owns emulation, musical controls and WAV capture.
use crate::nes_audio::{Monitor, RATE};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::*},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
mod core;
mod process;
mod save;
use core::Core;
pub mod playground;
pub mod sound;
pub const WIDTH: usize = 256;
pub const HEIGHT: usize = 240;
pub const MAX_ROM: usize = 8 * 1024 * 1024;
pub const MAX_SAMPLES: usize = RATE as usize * 60;
pub const A: u32 = 1;
pub const B: u32 = 2;
pub const SELECT: u32 = 4;
pub const START: u32 = 8;
pub const UP: u32 = 16;
pub const DOWN: u32 = 32;
pub const LEFT: u32 = 64;
pub const RIGHT: u32 = 128;
pub const ACCEPT: u32 = 1;
pub const BACK: u32 = 2;
pub const CAPTURE: u32 = 4;
pub const PAUSE: u32 = 8;
pub const LIBRARY: u32 = 16;
pub const NAV_UP: u32 = 32;
pub const NAV_DOWN: u32 = 64;
pub const NAV_ACCEPT: u32 = 128;
pub const NAV_BACK: u32 = 256;
pub const USE_CAPTURE: u32 = 512;
pub const HELP: u32 = 1024;
const HELD_BUTTONS: [(i32, u32); 8] = [
    (28, UP),    // Bank 1
    (24, DOWN),  // Bank 2
    (21, LEFT),  // LFO 1 DEST
    (22, RIGHT), // LFO 2 DEST
    (25, B),     // Bank 3
    (26, A),     // Bank 4
    (20, B),     // LFO 1 Shape, alternate B
    (27, A),     // LFO 2 Shape, alternate A
];
pub struct Controls {
    pub active: AtomicBool,
    pub sound_tool: AtomicBool,
    pub sound_buttons: AtomicU32,
    pub sound_faders: [AtomicI32; 7],
    pub entry: AtomicBool,
    pub entry_eligible: AtomicBool,
    pub entry_used: AtomicBool,
    pub encoder: AtomicI32,
    pub generation: AtomicU32,
    held: [AtomicU32; 4],
    pressed: [AtomicU32; 4],
    physical_down: AtomicU32,
    pub commands: AtomicU32,
}
impl Default for Controls {
    fn default() -> Self {
        Self {
            active: AtomicBool::new(false),
            sound_tool: AtomicBool::new(false),
            sound_buttons: AtomicU32::new(0),
            sound_faders: std::array::from_fn(|_| AtomicI32::new(-1)),
            entry: AtomicBool::new(false),
            entry_eligible: AtomicBool::new(false),
            entry_used: AtomicBool::new(false),
            encoder: AtomicI32::new(0),
            generation: AtomicU32::new(1),
            held: std::array::from_fn(|_| AtomicU32::new(0)),
            pressed: std::array::from_fn(|_| AtomicU32::new(0)),
            physical_down: AtomicU32::new(0),
            commands: AtomicU32::new(0),
        }
    }
}
impl Controls {
    pub fn button(&self, source: usize, mask: u32, down: bool) {
        if down {
            self.held[source].fetch_or(mask, Relaxed);
            self.pressed[source].fetch_or(mask, Release);
        } else {
            self.held[source].fetch_and(!mask, Release);
        }
    }
    pub fn set(&self, source: usize, mask: u32) {
        let old = self.held[source].swap(mask, AcqRel);
        self.pressed[source].fetch_or(mask & !old, Release);
    }
    pub fn clear(&self) {
        self.encoder.store(0, Release);
        self.sound_buttons.store(0, Release);
        for f in &self.sound_faders {
            f.store(-1, Release);
        }
        for source in 0..4 {
            self.clear_source(source);
        }
    }
    pub fn clear_source(&self, source: usize) {
        if source == 0 {
            self.physical_down.store(0, Release);
        }
        self.held[source].store(0, Release);
        self.pressed[source].store(0, Release);
    }
    pub fn mask(&self) -> u32 {
        let buttons = (0..3).fold(0, |mask, n| {
            mask | self.held[n].load(Acquire) | self.pressed[n].swap(0, AcqRel)
        });
        let slider = self.held[3].load(Acquire) | self.pressed[3].swap(0, AcqRel);
        // A direction button overrides the absolute slider while pressed;
        // otherwise the two sources can hold Left and Right simultaneously.
        buttons
            | if buttons & (LEFT | RIGHT) != 0 {
                slider & !(LEFT | RIGHT)
            } else {
                slider
            }
    }
    pub fn physical_button(&self, id: i32, down: bool) {
        if self.sound_tool.load(Acquire) && (0..8).contains(&id) {
            if down {
                self.sound_buttons.fetch_or(1 << id, Release);
            }
            return;
        }
        let mask = match id {
            0 => UP,
            1 => DOWN,
            2 => LEFT,
            3 => RIGHT,
            4 => B,
            5 => A,
            6 => SELECT,
            7 => START,
            _ => 0,
        };
        if mask != 0 {
            // The MCU sends only presses for preset buttons, never releases.
            if down {
                self.pressed[0].fetch_or(mask, Release);
            }
        }
        if HELD_BUTTONS.iter().any(|(button, _)| *button == id) {
            // Track physical identities so releasing an alternate A/B button
            // does not cancel another button still holding the same action.
            let bit = 1 << id;
            let held = if down {
                self.physical_down.fetch_or(bit, AcqRel) | bit
            } else {
                self.physical_down.fetch_and(!bit, AcqRel) & !bit
            };
            let mask = HELD_BUTTONS.iter().fold(0, |mask, (button, action)| {
                mask | if held & (1 << button) != 0 {
                    *action
                } else {
                    0
                }
            });
            self.set(0, mask);
        }
        if down {
            let command = match id {
                0 => NAV_UP,
                1 => NAV_DOWN,
                5 => NAV_ACCEPT,
                4 => NAV_BACK,
                18 => ACCEPT,
                23 => BACK,
                12 => CAPTURE,
                14 => PAUSE,
                15 => LIBRARY,
                8 => USE_CAPTURE,
                9 => HELP,
                _ => 0,
            };
            self.commands.fetch_or(command, Release);
        }
    }
    pub fn slider(&self, raw: i32) {
        self.set(
            3,
            if raw < 406 {
                LEFT
            } else if raw > 606 {
                RIGHT
            } else {
                0
            },
        );
    }
}
#[derive(Clone)]
pub struct View {
    pub scope: Vec<f32>,
    pub revision: u64,
    pub pixels: Vec<u8>,
    pub title: String,
    pub running: bool,
    pub paused: bool,
    pub recording: bool,
    pub samples: usize,
    pub frames: u64,
    pub fps: f32,
    pub level: f32,
    pub saved: Option<PathBuf>,
    pub error: Option<String>,
    pub pending: bool,
    pub saving: bool,
    pub roms: Vec<PathBuf>,
}
impl Default for View {
    fn default() -> Self {
        Self {
            scope: vec![0.; 256],
            revision: 0,
            pixels: vec![0; WIDTH * HEIGHT * 4],
            title: String::new(),
            running: false,
            paused: false,
            recording: false,
            samples: 0,
            frames: 0,
            fps: 0.,
            level: 0.,
            saved: None,
            error: None,
            pending: false,
            saving: false,
            roms: vec![],
        }
    }
}
pub enum Command {
    List(Vec<PathBuf>),
    Load(Option<PathBuf>),
    Sound(sound::Sound),
    Capture,
    Pause,
    Stop,
    Quit,
}
pub struct Worker {
    tx: mpsc::SyncSender<Command>,
    sound_update: Arc<Mutex<Option<sound::Sound>>>,
    pub view: Arc<Mutex<View>>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Worker {
    pub fn start(controls: Arc<Controls>, monitor: Arc<Monitor>, directory: PathBuf) -> Self {
        Self::with_save(controls, monitor, directory, save::Save::default())
    }
    fn with_save(
        controls: Arc<Controls>,
        monitor: Arc<Monitor>,
        directory: PathBuf,
        saver: save::Save,
    ) -> Self {
        let (tx, rx) = mpsc::sync_channel(8);
        let view = Arc::new(Mutex::new(View::default()));
        let v = view.clone();
        let c = controls.clone();
        let sound_update = Arc::new(Mutex::new(None));
        let updates = sound_update.clone();
        // If the system refuses the thread, its receiver drops with the
        // closure and every send reports the error instead of a panic.
        let thread = thread::Builder::new()
            .name("NES".into())
            .spawn(move || run(rx, c, monitor, directory, v, updates, saver))
            .map_err(|e| eprintln!("GR-1 NES: worker thread: {e}"))
            .ok();
        Self {
            tx,
            sound_update,
            view,
            thread,
        }
    }
    pub fn send(&self, command: Command) -> Result<(), String> {
        // Musical motion is a latest-value command, not a history of fader samples.
        // It must never consume the bounded queue used by Play/Save/Load/Exit.
        if let Command::Sound(value) = command {
            *self
                .sound_update
                .lock()
                .map_err(|_| "NES sound controls stopped")? = Some(value);
            return Ok(());
        }
        self.tx
            .try_send(command)
            .map_err(|_| "NES is busy; try again".into())
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
fn read_bounded(reader: impl Read) -> Result<Vec<u8>, String> {
    // Fixed chunks keep allocation bounded even if the file grows after stat.
    let mut reader = reader.take(MAX_ROM as u64 + 1);
    let mut bytes = Vec::new();
    let mut chunk = [0; 16384];
    loop {
        let n = reader.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(bytes);
        }
        if bytes.len() + n > MAX_ROM {
            return Err("Choose an iNES ROM up to 8 MB".into());
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
}
pub fn load_rom_file(path: &Path) -> Result<Vec<u8>, String> {
    let metadata = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > MAX_ROM as u64 {
        return Err("Choose a regular iNES ROM file up to 8 MB".into());
    }
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > MAX_ROM as u64 {
        return Err("Choose a regular iNES ROM file up to 8 MB".into());
    }
    read_bounded(file)
}
pub fn validate_rom(bytes: &[u8]) -> Result<([u8; 16], usize), String> {
    if bytes.len() < 16 || bytes.len() > MAX_ROM || &bytes[..4] != b"NES\x1a" {
        return Err("Choose an iNES or NES 2.0 .nes ROM (up to 8 MB)".into());
    }
    let mut header: [u8; 16] = bytes[..16].try_into().unwrap();
    if header[7] & 3 != 0 {
        return Err("Use the normal NES/Famicom version; arcade/VS ROMs are not supported".into());
    }
    let trainer = if header[6] & 4 != 0 { 512 } else { 0 };
    header[6] &= !4; // Previous core skipped trainer bytes without applying RAM.
    if header[7] & 12 != 8 {
        // Preserve the preceding core's dirty iNES-header interpretation.
        if header[11..16].iter().any(|v| *v != 0) {
            header[7] &= 0x0f;
        }
        header[7] &= !12;
        header[11..16].fill(0);
    }
    let nes2 = header[7] & 12 == 8;
    if nes2 && (header[9] & 15 == 15 || header[9] >> 4 == 15) {
        return Err("NES 2.0 exponent-encoded sizes are not supported".into());
    }
    let prg = header[4] as usize
        | if nes2 {
            ((header[9] & 15) as usize) << 8
        } else {
            0
        };
    let chr = header[5] as usize
        | if nes2 {
            ((header[9] >> 4) as usize) << 8
        } else {
            0
        };
    let mapper = (header[6] >> 4) as u16
        | (header[7] & 0xf0) as u16
        | if nes2 {
            ((header[8] & 15) as u16) << 8
        } else {
            0
        };
    let expected = 16 + trainer + prg * 16384 + chr * 8192;
    if prg == 0 || bytes.len() < expected || (mapper == 0 && (prg > 2 || chr > 1)) {
        return Err("NES ROM is truncated or has an unsupported bank layout".into());
    }
    Ok((header, 16 + trainer))
}
fn load_core(bytes: &[u8]) -> Result<Box<Core>, String> {
    Core::load(bytes).map(Box::new)
}
fn step_core(core: &mut Core, mask: u32) -> Result<(), String> {
    core.step(mask)
}
pub fn save_wav(directory: &Path, samples: &[i16]) -> Result<PathBuf, String> {
    if samples.is_empty() {
        return Err("No game audio captured yet".into());
    }
    std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    for number in 1..=99999 {
        let path = directory.join(format!("NES-{number:05}.wav"));
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        };
        let bytes = (samples.len() * 2) as u32;
        let result = (|| -> std::io::Result<()> {
            file.write_all(b"RIFF")?;
            file.write_all(&(36 + bytes).to_le_bytes())?;
            file.write_all(b"WAVEfmt ")?;
            file.write_all(&16u32.to_le_bytes())?;
            file.write_all(&1u16.to_le_bytes())?;
            file.write_all(&1u16.to_le_bytes())?;
            file.write_all(&RATE.to_le_bytes())?;
            file.write_all(&(RATE * 2).to_le_bytes())?;
            file.write_all(&2u16.to_le_bytes())?;
            file.write_all(&16u16.to_le_bytes())?;
            file.write_all(b"data")?;
            file.write_all(&bytes.to_le_bytes())?;
            let pcm: Vec<u8> = samples.iter().flat_map(|v| v.to_le_bytes()).collect();
            file.write_all(&pcm)?;
            file.sync_all()
        })();
        if let Err(e) = result {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(format!("Could not save capture: {e}; audio retained"));
        }
        return Ok(path);
    }
    Err("NES capture folder is full; choose another folder".into())
}
fn stop_before_save(monitor: &Monitor, save: impl FnOnce()) {
    // Library playback ends before potentially blocking file writes/sync.
    monitor.playing.store(false, Release);
    save();
    monitor.clear();
}
fn run(
    rx: mpsc::Receiver<Command>,
    controls: Arc<Controls>,
    monitor: Arc<Monitor>,
    directory: PathBuf,
    view: Arc<Mutex<View>>,
    sound_update: Arc<Mutex<Option<sound::Sound>>>,
    mut saver: save::Save,
) {
    let mut nes: Option<Box<Core>> = None;
    let mut sound = sound::Sound::default();
    let mut tool = false;
    let mut state = View::default();
    let mut pcm = Vec::new();
    let mut deadline = Instant::now();
    let mut was_active = false;
    let mut fps_at = Instant::now();
    let mut fps_frames = 0;
    let mut deferred = None;
    loop {
        saver.poll(&mut pcm, &mut state);
        let active = controls.active.load(Acquire);
        if was_active && !active {
            saver.start(&directory, &mut pcm, &mut state);
            state.paused = true;
        }
        was_active = active;
        while let Some((command, resumed)) = if saver.busy() && deferred.is_some() {
            None
        } else {
            deferred
                .take()
                .map(|c| (c, true))
                .or_else(|| rx.try_recv().ok().map(|c| (c, false)))
        } {
            state.revision = state.revision.wrapping_add(1);
            match command {
                Command::Sound(value) => {
                    sound = value;
                }
                Command::List(roots) => {
                    state.roms = roots
                        .into_iter()
                        .flat_map(|root| std::fs::read_dir(root).into_iter().flatten())
                        .filter_map(|entry| entry.ok().map(|e| e.path()))
                        .filter(|p| p.is_file())
                        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("nes")))
                        .take(1024)
                        .collect();
                    state.roms.sort();
                    state.roms.dedup();
                }
                Command::Quit => {
                    saver.start(&directory, &mut pcm, &mut state);
                    saver.finish(&mut pcm, &mut state);
                    *view.lock().unwrap() = state;
                    return;
                }
                Command::Stop => {
                    state.paused = true;
                    stop_before_save(&monitor, || saver.start(&directory, &mut pcm, &mut state));
                }
                Command::Capture => {
                    if state.recording || state.pending || state.saving {
                        saver.start(&directory, &mut pcm, &mut state);
                    } else if nes.is_some() {
                        pcm.clear();
                        state.samples = 0;
                        state.recording = true;
                        state.error = None;
                    }
                }
                Command::Pause => {
                    state.paused = !state.paused;
                    monitor.playing.store(false, Release);
                    monitor.clear();
                    deadline = Instant::now() - Duration::from_millis(60);
                }
                Command::Load(path) => {
                    if !resumed {
                        saver.start(&directory, &mut pcm, &mut state);
                    }
                    if saver.busy() {
                        deferred = Some(Command::Load(path));
                        break;
                    }
                    if state.pending {
                        continue;
                    }
                    let bytes = path
                        .as_ref()
                        .map_or_else(|| Ok(playground::sound_rom()), |p| load_rom_file(p));
                    let result = bytes.and_then(|bytes| {
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| load_core(&bytes)))
                            .map_err(|_| "NES core could not load this ROM".to_string())?
                    });
                    match result {
                        Ok(core) => {
                            tool = path.is_none();
                            nes = Some(core);
                            state.running = true;
                            state.paused = false;
                            state.frames = 0;
                            state.fps = 0.;
                            fps_at = Instant::now();
                            fps_frames = 0;
                            state.title = path
                                .as_ref()
                                .and_then(|p| p.file_name())
                                .map_or("Sound tool".into(), |p| p.to_string_lossy().into());
                            state.error = None;
                            monitor.clear();
                            deadline = Instant::now() - Duration::from_millis(60);
                            controls.clear();
                        }
                        Err(e) => {
                            state.error = Some(e);
                        }
                    }
                }
            }
        }
        // Read after ordered load/pause/capture verbs, immediately before the
        // next frame. A newly loaded tool must use the latest host session value.
        if let Some(value) = sound_update.lock().unwrap().take() {
            sound = value;
        }
        monitor
            .playing
            .store(active && !state.paused && nes.is_some(), Release);
        if active && !state.paused {
            if let Some(core) = nes.as_mut() {
                let mask = controls.mask();
                if tool {
                    core.set_sound(sound.registers());
                }
                let stepped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    step_core(core, mask)
                }))
                .unwrap_or_else(|_| Err("NES worker stopped".into()));
                if stepped.is_err() {
                    nes = None; // Drop reaps a failed or timed-out emulator child.
                    state.running = false;
                    saver.start(&directory, &mut pcm, &mut state);
                    state.paused = true;
                    state.error = Some(
                        "NES core stopped on this ROM; your synth session is preserved".into(),
                    );
                } else {
                    state.pixels.copy_from_slice(core.frame_buffer());
                    let audio = core.audio_samples();
                    state.frames += 1;
                    state.level = audio.iter().fold(0f32, |m, v| m.max(v.abs()));
                    state.scope.clear();
                    state.scope.extend(audio.iter().take(256).copied());
                    monitor.push(audio);
                    if state.recording {
                        let remaining = MAX_SAMPLES.saturating_sub(pcm.len());
                        pcm.extend(
                            audio
                                .iter()
                                .take(remaining)
                                .map(|v| (v.clamp(-1., 1.) * 32767.).round() as i16),
                        );
                        state.samples = pcm.len();
                        if pcm.len() == MAX_SAMPLES {
                            saver.start(&directory, &mut pcm, &mut state);
                        }
                    }
                    deadline += Duration::from_secs_f64(audio.len() as f64 / RATE as f64);
                }
            }
        }
        if !active || state.paused || nes.is_none() {
            state.fps = 0.;
            fps_at = Instant::now();
            fps_frames = state.frames;
        } else if fps_at.elapsed() >= Duration::from_millis(500) {
            state.fps =
                state.frames.saturating_sub(fps_frames) as f32 / fps_at.elapsed().as_secs_f32();
            fps_at = Instant::now();
            fps_frames = state.frames;
        }
        *view.lock().unwrap() = state.clone();
        let now = Instant::now();
        if !active || state.paused || nes.is_none() {
            deadline = now;
            thread::sleep(Duration::from_millis(10));
        } else if deadline > now {
            thread::sleep((deadline - now).min(Duration::from_millis(20)));
        } else if now.duration_since(deadline) > Duration::from_millis(100) {
            deadline = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn playground_is_still_at_idle_and_button_feedback_stays_local() {
        let mut core = load_core(&playground::rom()).unwrap();
        for _ in 0..20 {
            step_core(&mut core, 0).unwrap();
        }
        let idle = core.frame_buffer().to_vec();
        for frame in 0..120 {
            step_core(&mut core, 0).unwrap();
            assert!(
                core.frame_buffer() == idle,
                "idle picture changed at frame {frame}"
            );
        }
        for mask in [A, B, SELECT, START, UP, DOWN, LEFT, RIGHT, 255, 0] {
            for _ in 0..6 {
                step_core(&mut core, mask).unwrap();
                let changed = idle
                    .chunks_exact(4)
                    .zip(core.frame_buffer().chunks_exact(4))
                    .filter(|(a, b)| a != b)
                    .count();
                assert!(
                    changed <= 16 * 16,
                    "button {mask}: changed {changed} pixels"
                );
            }
            if mask != 0 {
                assert_ne!(core.frame_buffer(), idle, "button feedback is visible");
            } else {
                assert_eq!(core.frame_buffer(), idle, "release restores idle");
            }
        }
    }
    #[test]
    fn real_6502_playground_generates_pixels_and_apu_audio_and_responds_to_buttons() {
        let rom = playground::rom();
        validate_rom(&rom).unwrap();
        let mut a = load_core(&rom).unwrap();
        let mut b = load_core(&rom).unwrap();
        let mut count = 0;
        let mut peak = 0f32;
        for _ in 0..20 {
            step_core(&mut a, 0).unwrap();
            step_core(&mut b, 0).unwrap();
            let audio = a.audio_samples();
            count += audio.len();
            peak = audio.iter().fold(peak, |m, v| m.max(v.abs()));
        }
        assert!(
            count > 10000 && peak > 0.01,
            "real APU must generate nonzero PCM"
        );
        let mut changed_pixels = false;
        let mut changed_audio = false;
        for _ in 0..6 {
            step_core(&mut a, A).unwrap();
            step_core(&mut b, 0).unwrap();
            changed_pixels |= a.frame_buffer() != b.frame_buffer();
            changed_audio |= a.audio_samples() != b.audio_samples();
        }
        assert!(
            changed_pixels,
            "emulated input must reach the PPU after the ROM's vblank poll"
        );
        assert!(
            changed_audio,
            "emulated input must change the APU pulse pitch"
        );
    }
    #[test]
    fn worker_captures_silently_and_never_replaces_an_existing_wav() {
        let root = std::env::temp_dir().join(format!("gr1-nes-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("NES-00001.wav"), b"preserve this existing file").unwrap();
        let controls = Arc::new(Controls::default());
        let monitor = Arc::new(Monitor::default());
        assert!(!monitor.available.load(Acquire)); // No OS audio device in this test.
        controls.active.store(true, Release);
        let worker = Worker::start(controls, monitor, root.clone());
        worker.send(Command::Load(None)).unwrap();
        let wait = |predicate: &dyn Fn(&View) -> bool| {
            let until = Instant::now() + Duration::from_secs(4);
            loop {
                let view = worker.view.lock().unwrap().clone();
                if predicate(&view) {
                    return view;
                }
                assert!(
                    Instant::now() < until,
                    "NES worker deadline: {:?}",
                    view.error
                );
                thread::sleep(Duration::from_millis(10));
            }
        };
        wait(&|v| v.frames >= 4);
        let diagnostic = wait(&|v| v.fps > 0.);
        assert!(diagnostic.fps.is_finite());
        worker.send(Command::Capture).unwrap();
        wait(&|v| v.samples > 4410);
        worker.send(Command::Stop).unwrap();
        let view = wait(&|v| v.saved.is_some());
        let path = view.saved.unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), RATE);
        assert_eq!(u16::from_le_bytes(bytes[22..24].try_into().unwrap()), 1);
        assert_eq!(bytes.len(), 44 + view.samples * 2);
        assert!(bytes[44..]
            .chunks_exact(2)
            .any(|v| i16::from_le_bytes([v[0], v[1]]).abs() > 100));
        assert_eq!(
            std::fs::read(root.join("NES-00001.wav")).unwrap(),
            b"preserve this existing file"
        );
        drop(worker);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn latest_sound_mailbox_preserves_capture_load_and_game_frames() {
        let root = std::env::temp_dir().join(format!("gr1-nes-mailbox-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let game = playground::rom();
        let path = root.join("original.nes");
        std::fs::write(&path, &game).unwrap();
        let controls = Arc::new(Controls::default());
        controls.active.store(true, Release);
        let worker = Worker::start(controls, Arc::default(), root.clone());
        let wait = |predicate: &dyn Fn(&View) -> bool| {
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                let view = worker.view.lock().unwrap().clone();
                if predicate(&view) {
                    return view;
                }
                assert!(
                    Instant::now() < until,
                    "mailbox transition deadline: {:?}",
                    view.error
                );
                thread::sleep(Duration::from_millis(10));
            }
        };
        let burst = || {
            for note in 33..96 {
                let mut sound = sound::Sound::default();
                sound.note[0] = note;
                worker.send(Command::Sound(sound)).unwrap();
            }
        };
        worker.send(Command::Load(None)).unwrap();
        wait(&|v| v.frames > 20);
        worker.send(Command::Capture).unwrap();
        wait(&|v| v.samples > 4000);
        burst();
        worker.send(Command::Stop).unwrap();
        let stopped = wait(&|v| v.saved.is_some() && v.paused);
        assert!(!stopped.recording);
        assert!(stopped.error.is_none());
        let wav = std::fs::read(stopped.saved.unwrap()).unwrap();
        assert_eq!(wav.len(), 44 + stopped.samples * 2);
        burst();
        worker.send(Command::Load(Some(path))).unwrap();
        wait(&|v| v.title == "original.nes" && v.frames > 20);
        worker.send(Command::Pause).unwrap();
        let game_view = wait(&|v| v.paused);
        let mut reference = Core::load(&game).unwrap();
        for _ in 0..game_view.frames {
            reference.step(0).unwrap();
        }
        assert_eq!(
            game_view.scope,
            reference.audio_samples()[..256],
            "sound mailbox must not affect a game"
        );
        burst();
        let mut latest = sound::Sound::default();
        latest.note[0] = 72;
        worker.send(Command::Sound(latest)).unwrap();
        worker.send(Command::Load(None)).unwrap();
        wait(&|v| v.title == "Sound tool" && v.frames > 20);
        worker.send(Command::Pause).unwrap();
        let tool_view = wait(&|v| v.paused);
        let mut reference = Core::load(&playground::sound_rom()).unwrap();
        reference.set_sound(latest.registers());
        for _ in 0..tool_view.frames {
            reference.step(0).unwrap();
        }
        assert_eq!(
            tool_view.scope,
            reference.audio_samples()[..256],
            "new tool must start with the latest session value"
        );
        drop(worker);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn slow_capture_save_keeps_pcm_running_and_preserves_ordered_load_and_quit() {
        let root = std::env::temp_dir().join(format!("gr1-nes-save-job-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("original.nes");
        std::fs::write(&path, playground::rom()).unwrap();
        let controls = Arc::new(Controls::default());
        controls.active.store(true, Release);
        let mut saver = save::Save::default();
        // Substitute the observed slow filesystem phase, then run the real WAV
        // writer; the emulator, command queue and worker loop are unchanged.
        saver.delay = Some(Duration::from_millis(400));
        let worker = Worker::with_save(controls, Arc::default(), root.clone(), saver);
        let wait = |predicate: &dyn Fn(&View) -> bool| {
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                let state = worker.view.lock().unwrap().clone();
                if predicate(&state) {
                    return state;
                }
                assert!(
                    Instant::now() < until,
                    "save-job deadline {:?}",
                    state.error
                );
                thread::sleep(Duration::from_millis(5));
            }
        };
        worker.send(Command::Load(None)).unwrap();
        wait(&|v| v.frames > 20);
        worker.send(Command::Capture).unwrap();
        wait(&|v| v.samples > 4410);
        worker.send(Command::Capture).unwrap();
        let saving = wait(&|v| v.saving);
        let moving = wait(&|v| v.frames >= saving.frames + 10);
        assert!(
            moving.saving && !moving.recording && !moving.pending,
            "PCM must keep advancing while the actual save job is outstanding"
        );
        worker.send(Command::Capture).unwrap();
        worker.send(Command::Capture).unwrap();
        worker.send(Command::Stop).unwrap();
        wait(&|v| v.paused && v.saving);
        worker.send(Command::Load(Some(path))).unwrap();
        let loaded = wait(&|v| v.title == "original.nes" && v.frames > 3);
        assert!(!loaded.saving && !loaded.pending);
        assert!(loaded.saved.as_ref().unwrap().ends_with("NES-00001.wav"));
        let bytes = std::fs::read(loaded.saved.unwrap()).unwrap();
        assert_eq!(bytes.len(), 44 + saving.samples * 2);
        worker.send(Command::Capture).unwrap();
        wait(&|v| v.recording && v.samples > 4410);
        worker.send(Command::Capture).unwrap();
        wait(&|v| v.saving);
        let view = worker.view.clone();
        let at = Instant::now();
        drop(worker);
        assert!(
            at.elapsed() >= Duration::from_millis(200),
            "final destruction finishes the in-flight take"
        );
        let final_state = view.lock().unwrap();
        assert!(!final_state.saving && !final_state.pending);
        let bytes = std::fs::read(final_state.saved.as_ref().unwrap()).unwrap();
        assert_eq!(bytes.len(), 44 + final_state.samples * 2);
        assert_eq!(
            std::fs::read_dir(&root)
                .unwrap()
                .filter_map(Result::ok)
                .filter(|e| e.path().extension().is_some_and(|e| e == "wav"))
                .count(),
            2,
            "repeated Save during one job must not enqueue extra takes"
        );
        drop(final_state);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn deferred_load_reports_one_failed_save_and_keeps_take_for_retry() {
        let root =
            std::env::temp_dir().join(format!("gr1-nes-save-failure-{}", std::process::id()));
        std::fs::write(&root, b"file blocks capture directory").unwrap();
        let controls = Arc::new(Controls::default());
        controls.active.store(true, Release);
        let mut saver = save::Save::default();
        saver.delay = Some(Duration::from_millis(200));
        let worker = Worker::with_save(controls, Arc::default(), root.clone(), saver);
        let wait = |predicate: &dyn Fn(&View) -> bool| {
            let until = Instant::now() + Duration::from_secs(3);
            loop {
                let state = worker.view.lock().unwrap().clone();
                if predicate(&state) {
                    return state;
                }
                assert!(
                    Instant::now() < until,
                    "failed-save deadline {:?}",
                    state.error
                );
                thread::sleep(Duration::from_millis(5));
            }
        };
        worker.send(Command::Load(None)).unwrap();
        wait(&|v| v.frames > 20);
        worker.send(Command::Capture).unwrap();
        wait(&|v| v.samples > 4000);
        worker.send(Command::Capture).unwrap();
        let saving = wait(&|v| v.saving);
        worker.send(Command::Load(None)).unwrap();
        // Pause is ordered after Load and must still run when that save fails.
        worker.send(Command::Pause).unwrap();
        let failed = wait(&|v| v.pending && !v.saving && v.paused);
        assert!(failed.error.is_some());
        assert_eq!(failed.samples, saving.samples);
        std::fs::remove_file(&root).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        worker.send(Command::Capture).unwrap();
        let retried = wait(&|v| v.saved.is_some() && !v.saving);
        assert!(!retried.pending && retried.error.is_none());
        assert_eq!(
            std::fs::read(retried.saved.unwrap()).unwrap().len(),
            44 + saving.samples * 2
        );
        drop(worker);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn press_only_presets_release_between_repeated_presses() {
        let c = Controls::default();
        c.button(1, A, true); // USB holds remain independent of panel taps.
        for (id, mask) in [UP, DOWN, LEFT, RIGHT, B, A, SELECT, START]
            .into_iter()
            .enumerate()
        {
            for _ in 0..3 {
                c.physical_button(id as i32, true); // Exact MCU sequence: no up.
                assert_eq!(c.mask(), mask | A);
                assert_eq!(c.mask(), A);
            }
        }
        c.button(1, A, false);
        for (id, mask) in [
            (28, UP),
            (24, DOWN),
            (21, LEFT),
            (22, RIGHT),
            (25, B),
            (26, A),
            (20, B),
            (27, A),
        ] {
            c.physical_button(id, true);
            assert_eq!(c.mask(), mask);
            assert_eq!(c.mask(), mask);
            c.physical_button(id, false);
            assert_eq!(c.mask(), 0);
        }
    }
    #[test]
    fn alternate_action_buttons_keep_the_action_held_until_both_release() {
        let c = Controls::default();
        for (bank, shape, action) in [(25, 20, B), (26, 27, A)] {
            for (first, second) in [(bank, shape), (shape, bank)] {
                c.physical_button(first, true);
                c.physical_button(second, true);
                assert_eq!(c.mask(), action);
                c.physical_button(first, false);
                assert_eq!(c.mask(), action);
                c.physical_button(second, false);
                assert_eq!(c.mask(), 0);
            }
        }
        c.physical_button(26, true);
        c.clear();
        c.physical_button(21, true);
        assert_eq!(c.mask(), LEFT, "new session retains no old action holds");
    }
    #[test]
    fn controller_sources_and_latched_taps_do_not_cancel_one_another() {
        let c = Controls::default();
        c.button(0, A, true);
        c.button(1, A, true);
        c.button(1, A, false);
        assert_eq!(c.mask(), A);
        assert_eq!(c.mask(), A);
        c.button(0, A, false);
        assert_eq!(c.mask(), 0);
        c.button(2, B, true);
        c.button(2, B, false);
        assert_eq!(c.mask(), B);
        assert_eq!(c.mask(), 0);
        c.slider(700);
        assert_eq!(c.mask(), RIGHT);
        c.slider(506);
        assert_eq!(c.mask(), 0);
        c.button(2, A, true);
        c.clear_source(2);
        assert_eq!(c.mask(), 0);
    }
    #[test]
    fn library_save_in_progress_does_not_count_as_audio_starvation() {
        use std::sync::Barrier;
        let root =
            std::env::temp_dir().join(format!("gr1-nes-saving-diagnostics-{}", std::process::id()));
        let monitor = Arc::new(Monitor::default());
        monitor.active.store(true, Release);
        monitor.playing.store(true, Release);
        let started = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let (m, s, r, dir) = (
            monitor.clone(),
            started.clone(),
            release.clone(),
            root.clone(),
        );
        let saving = thread::spawn(move || {
            let mut state = View::default();
            let mut pcm = vec![1000; 4410];
            stop_before_save(&m, || {
                s.wait(); // Hold the actual save phase until the consumer runs.
                r.wait();
                let mut saver = save::Save::default();
                saver.start(&dir, &mut pcm, &mut state);
                saver.finish(&mut pcm, &mut state);
            });
            state.saved.unwrap()
        });
        started.wait();
        monitor.render_i32(&mut [0; 1024]);
        assert_eq!(monitor.underruns.load(Relaxed), 0);
        release.wait();
        assert!(saving.join().unwrap().is_file());
        monitor.playing.store(true, Release);
        monitor.render_i32(&mut [0; 1024]);
        assert_eq!(monitor.underruns.load(Relaxed), 0); // Resume prefill.
        monitor.available.store(true, Release);
        monitor.push(&[0.25; 4096]);
        monitor.render_i32(&mut [0; 1024]);
        monitor.render_i32(&mut [0; 8192]); // Real starvation after starting.
        assert_eq!(monitor.underruns.load(Relaxed), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn rom_file_reads_are_bounded_before_allocation_and_if_a_file_grows() {
        let root = std::env::temp_dir().join(format!("gr1-rom-limit-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("large.nes");
        std::fs::File::create(&path)
            .unwrap()
            .set_len((MAX_ROM + 1) as u64)
            .unwrap();
        assert!(load_rom_file(&path).is_err());
        assert!(load_rom_file(&root).is_err());
        let mut growing = std::io::repeat(0).take((MAX_ROM * 2) as u64);
        assert!(read_bounded(&mut growing).is_err());
        assert_eq!(growing.limit(), (MAX_ROM - 1) as u64);
        std::fs::write(&path, playground::rom()).unwrap();
        validate_rom(&load_rom_file(&path).unwrap()).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn malformed_roms_fail_before_allocation_and_unsupported_mappers_fail_cleanly() {
        for bytes in [vec![], vec![0; 16]] {
            assert!(validate_rom(&bytes).is_err());
        }
        let mut rom = playground::rom();
        rom[6] = 0xf0;
        rom[7] = 0xf8;
        rom[8] = 3; // unsupported mapper 1023
        assert!(load_core(&rom).is_err());
        let mut rom = playground::rom();
        rom.truncate(100);
        assert!(validate_rom(&rom).is_err());
        let mut rom = playground::rom();
        rom[7] = 8;
        rom[9] = 0x0e;
        assert!(
            validate_rom(&rom).is_err(),
            "declared large ROM must fail before allocation"
        );
        let mut rom = playground::rom();
        rom[7] = 1;
        assert!(load_core(&rom).unwrap_err().contains("arcade/VS"));
    }
    #[test]
    fn region_headers_trainer_compatibility_and_additional_mapper_use_real_core() {
        let rom = playground::rom();
        let mut rates = Vec::new();
        for nes2 in [false, true] {
            for pal in [false, true] {
                let mut bytes = rom.clone();
                if nes2 {
                    bytes[7] = 8;
                    bytes[12] = u8::from(pal);
                } else {
                    bytes[9] = u8::from(pal);
                }
                let mut core = load_core(&bytes).unwrap();
                let mut samples = 0;
                for _ in 0..30 {
                    step_core(&mut core, 0).unwrap();
                    samples += core.audio_samples().len();
                }
                assert!((if pal { 25000..28000 } else { 21000..24000 }).contains(&samples));
                rates.push(samples);
            }
        }
        assert_eq!(rates[0], rates[2]);
        assert_eq!(rates[1], rates[3]);
        let mut trainer = rom[..16].to_vec();
        trainer[6] |= 4;
        trainer.extend([0xa5; 512]);
        trainer.extend_from_slice(&rom[16..]);
        let mut a = load_core(&rom).unwrap();
        let mut b = load_core(&trainer).unwrap();
        for _ in 0..10 {
            step_core(&mut a, 0).unwrap();
            step_core(&mut b, 0).unwrap();
            assert_eq!(a.frame_buffer(), b.frame_buffer());
            assert_eq!(a.audio_samples(), b.audio_samples());
        }
        // The authored program duplicated into a valid 32 KiB GxROM PRG bank.
        // Mapper 66 was rejected by the previous core's support list.
        let mut gxrom = rom[..16].to_vec();
        gxrom[4] = 2;
        gxrom[6] = 0x20;
        gxrom[7] = 0x40;
        gxrom.extend_from_slice(&rom[16..16 + 16384]);
        gxrom.extend_from_slice(&rom[16..]);
        let mut core = load_core(&gxrom).unwrap();
        for _ in 0..20 {
            step_core(&mut core, 0).unwrap();
        }
        assert!(core.audio_samples().iter().any(|v| v.abs() > 0.01));
        assert!(core
            .frame_buffer()
            .chunks_exact(4)
            .any(|p| p[..3] != [0; 3]));
    }
    #[test]
    fn isolated_core_keeps_the_pcm_rate_across_many_frames() {
        let mut core = load_core(&playground::rom()).unwrap();
        // The high-quality resampler has a short startup delay in its first block.
        for _ in 0..4 {
            step_core(&mut core, 0).unwrap();
        }
        for _ in 0..600 {
            step_core(&mut core, 0).unwrap();
            let samples = core.audio_samples().len();
            assert!(
                (720..=750).contains(&samples),
                "generated {samples} samples"
            );
        }
    }
}
