//! Dedicated game view; the synth's patch/sample and ordinary navigation survive.
#[path = "sound_tool.rs"]
mod sound_tool;
#[cfg(test)]
#[path = "nes_tests.rs"]
mod tests;
use super::*;
use crate::{
    nes::{self, Command},
    nes_audio::Monitor,
};
use sdl2::{
    controller::{Axis, Button, GameController},
    joystick::{HatState, Joystick},
};
use std::{
    path::PathBuf,
    sync::{atomic::Ordering::*, Arc},
};
pub(super) type CaptureContext = (usize, usize, usize, usize, String, String);
struct Pad {
    _controller: Option<GameController>,
    _joystick: Option<Joystick>,
    buttons: u32,
    x: i16,
    y: i16,
    hat: u32,
}
impl Pad {
    fn mask(&self) -> u32 {
        self.buttons
            | self.hat
            | if self.x < -12000 {
                nes::LEFT
            } else if self.x > 12000 {
                nes::RIGHT
            } else {
                0
            }
            | if self.y < -12000 {
                nes::UP
            } else if self.y > 12000 {
                nes::DOWN
            } else {
                0
            }
    }
}
pub(super) struct NesUi {
    worker: Option<nes::Worker>,
    view: nes::View,
    playing: bool,
    focus: usize,
    entry: Option<Instant>,
    monitor: Option<Arc<Monitor>>,
    controllers: Option<sdl2::GameControllerSubsystem>,
    joysticks: Option<sdl2::JoystickSubsystem>,
    pads: HashMap<u32, Pad>,
    rom_dirs: Vec<PathBuf>,
    capture_dir: Option<PathBuf>,
    muted: bool,
    error: Option<String>,
    last_saved: Option<PathBuf>,
    audio_baseline: (u32, u32),
    show_help: bool,
    tool: bool,
    sound: nes::sound::Sound,
    sound_sent: Option<nes::sound::Sound>,
    sound_channel: usize,
    sound_focus: usize,
    pub(super) sound_grab: Option<nes::sound::Sound>,
}
impl Default for NesUi {
    fn default() -> Self {
        Self {
            worker: None,
            view: Default::default(),
            playing: false,
            focus: 0,
            entry: None,
            monitor: None,
            controllers: None,
            joysticks: None,
            pads: HashMap::new(),
            rom_dirs: vec![],
            capture_dir: None,
            muted: false,
            error: None,
            last_saved: None,
            audio_baseline: (0, 0),
            show_help: true,
            tool: false,
            sound: Default::default(),
            sound_sent: None,
            sound_channel: 0,
            sound_focus: 0,
            sound_grab: None,
        }
    }
}
impl App {
    pub(super) fn nes_context(&self) -> String {
        if !self.nes_ui.playing {
            format!("nes:library:{}", self.nes_ui.focus)
        } else if self.nes_ui.tool {
            format!(
                "nes:sound:channel{}:field{}:grab{}:{:?}",
                self.nes_ui.sound_channel,
                self.nes_ui.sound_focus,
                self.nes_ui.sound_grab.is_some(),
                self.nes_ui.sound
            )
            .replace(' ', "")
        } else {
            "nes:game".into()
        }
    }
    pub(super) fn nes_active(&self) -> bool {
        self.assignment_input().game.active.load(Acquire)
    }
    pub(super) fn nes_init(&mut self, sdl: &sdl2::Sdl, args: &[String]) -> Result<(), String> {
        let value = |flag: &str| -> Result<Option<PathBuf>, String> {
            args.iter()
                .position(|a| a == flag)
                .map(|i| {
                    args.get(i + 1)
                        .map(PathBuf::from)
                        .ok_or_else(|| format!("{flag} needs a path"))
                })
                .transpose()
        };
        if let Some(path) = value("--nes-rom-dir")? {
            self.nes_ui.rom_dirs.push(path);
        }
        self.nes_ui.capture_dir = value("--nes-capture-dir")?;
        self.nes_ui.monitor = Some(Monitor::global());
        self.nes_ui.controllers = sdl.game_controller().ok();
        self.nes_ui.joysticks = sdl.joystick().ok();
        let count = self
            .nes_ui
            .controllers
            .as_ref()
            .and_then(|c| c.num_joysticks().ok())
            .unwrap_or(0);
        for index in 0..count {
            self.nes_add_pad(index);
        }
        if args.iter().any(|a| a == "--nes-preview") || args.iter().any(|a| a == "--nes-rom") {
            self.nes_enter()?;
            let path = value("--nes-rom")?;
            self.nes_ui.tool = path.is_none();
            self.assignment_input()
                .game
                .sound_tool
                .store(self.nes_ui.tool, Release);
            self.nes_send(Command::Sound(self.nes_ui.sound));
            self.nes_send(Command::Load(path));
            self.nes_ui.playing = true;
        }
        Ok(())
    }
    fn nes_add_pad(&mut self, index: u32) {
        if let Some(c) = self
            .nes_ui
            .controllers
            .as_ref()
            .filter(|c| c.is_game_controller(index))
        {
            if let Ok(pad) = c.open(index) {
                self.nes_ui.pads.insert(
                    pad.instance_id(),
                    Pad {
                        _controller: Some(pad),
                        _joystick: None,
                        buttons: 0,
                        x: 0,
                        y: 0,
                        hat: 0,
                    },
                );
            }
        } else if let Some(j) = &self.nes_ui.joysticks {
            if let Ok(pad) = j.open(index) {
                self.nes_ui.pads.insert(
                    pad.instance_id(),
                    Pad {
                        _controller: None,
                        _joystick: Some(pad),
                        buttons: 0,
                        x: 0,
                        y: 0,
                        hat: 0,
                    },
                );
            }
        }
    }
    pub(super) fn nes_enter(&mut self) -> Result<(), String> {
        if self.assignment_input().held() {
            return Err("Release the mapping button before opening NES".into());
        }
        if self.recording.is_some() {
            return Err("Stop synth recording before opening NES".into());
        }
        self.assignment_invalidate();
        let controls = self.assignment_input().game.clone();
        controls.clear();
        controls.commands.store(0, Release);
        controls.generation.fetch_add(1, AcqRel);
        let monitor = self
            .nes_ui
            .monitor
            .get_or_insert_with(|| {
                if self.device.is_some() {
                    Monitor::global()
                } else {
                    Arc::default()
                }
            })
            .clone();
        let directory = self.nes_ui.capture_dir.clone().unwrap_or_else(|| {
            self.device.as_ref().map_or_else(
                || std::env::temp_dir().join("gr1-nes-captures"),
                |d| d.layout.internal().join("samples/NES Captures"),
            )
        });
        if self.nes_ui.worker.is_none() {
            self.nes_ui.worker = Some(nes::Worker::start(
                controls.clone(),
                monitor.clone(),
                directory,
            ));
        }
        let mut roots = self.nes_ui.rom_dirs.clone();
        if let Some(d) = &self.device {
            roots.push(d.layout.internal().join("nes"));
        }
        if let Some(root) = self.location_root(1) {
            roots.push(PathBuf::from(root).join("nes"));
        }
        self.nes_send(Command::List(roots));
        if controls.entry.load(Acquire) {
            controls.entry_used.store(true, Release);
            controls.entry_eligible.store(false, Release);
        }
        controls.active.store(true, Release);
        self.nes_ui.audio_baseline = (
            monitor.underruns.load(Relaxed),
            monitor.dropped.load(Relaxed),
        );
        monitor.clear();
        monitor.active.store(true, Release);
        self.nes_ui.playing = false;
        self.nes_ui.focus = 0;
        self.live = None;
        self.drag = None;
        Ok(())
    }
    fn nes_send(&mut self, command: Command) -> bool {
        let result = self
            .nes_ui
            .worker
            .as_ref()
            .ok_or_else(|| "NES is not open".to_string())
            .and_then(|w| w.send(command));
        if let Err(e) = result {
            self.nes_ui.error = Some(e);
            false
        } else {
            true
        }
    }
    pub(super) fn nes_exit(&mut self) {
        self.nes_send(Command::Stop);
        self.assignment_input().game.active.store(false, Release);
        self.assignment_input().game.clear();
        if let Some(monitor) = &self.nes_ui.monitor {
            monitor.active.store(false, Release);
        }
        self.nes_ui.playing = false;
        self.nes_ui.sound_grab = None;
        self.assignment_input()
            .game
            .sound_tool
            .store(false, Release);
        self.assignment_invalidate();
        self.navigation_dirty = true;
        self.device_context();
    }
    fn nes_move(&mut self, delta: i32) {
        self.nes_ui.focus = (self.nes_ui.focus as i32 + delta).clamp(
            0,
            self.nes_ui.view.roms.len() as i32 + 2 * i32::from(self.nes_ui.view.saved.is_some()),
        ) as usize;
    }
    fn nes_accept(&mut self) {
        let focus = self.nes_ui.focus;
        let count = 1 + self.nes_ui.view.roms.len();
        if focus == count {
            self.use_capture();
        } else if focus == count + 1 {
            if let Some(path) = self.nes_ui.view.saved.clone() {
                self.nes_exit();
                if self.device.is_some() {
                    self.open_browser(overlay::DataKind::Sample);
                    let dir = path.parent().unwrap().to_string_lossy().into_owned();
                    let name = path.file_name().unwrap().to_string_lossy().into_owned();
                    let job = self
                        .device
                        .as_ref()
                        .unwrap()
                        .start_listing(PathBuf::from(&dir));
                    self.begin_listing(
                        job,
                        listing::Target::Browser {
                            place: overlay::Place::Folder(dir),
                            focus: Some(name),
                        },
                    );
                } else {
                    self.notify(&format!("Captured WAV: {}", path.display()));
                }
            }
        } else {
            let path = focus
                .checked_sub(1)
                .and_then(|i| self.nes_ui.view.roms.get(i))
                .cloned();
            let tool = path.is_none();
            self.nes_send(Command::Sound(self.nes_ui.sound));
            if self.nes_send(Command::Load(path)) {
                self.nes_ui.tool = tool;
                self.nes_ui.sound_sent = None;
                self.nes_ui.sound_grab = None;
                self.assignment_input().game.sound_tool.store(tool, Release);
                self.nes_ui.playing = true;
                self.nes_ui.error = None;
            }
        }
    }
    fn capture_context(&self) -> CaptureContext {
        (
            self.performance_slot,
            self.snapshot,
            self.part,
            self.parts[self.part],
            self.performance.clone(),
            self.patch().sample.clone(),
        )
    }
    fn use_capture(&mut self) {
        if self.nes_ui.view.recording || self.nes_ui.view.pending || self.nes_ui.view.saving {
            self.nes_ui.error = Some("Save the current take before using a capture".into());
            return;
        }
        let Some(path) = self.nes_ui.view.saved.clone() else {
            return;
        };
        if !path.is_file() {
            self.nes_ui.error = Some("Captured WAV is no longer available".into());
            return;
        }
        self.nes_exit();
        self.confirm_capture(path);
    }
    pub(super) fn confirm_capture(&mut self, path: PathBuf) {
        if !path.is_file() {
            self.error("Captured WAV is no longer available");
            return;
        }
        let context = self.capture_context();
        let name = path.file_name().unwrap().to_string_lossy();
        let lines = vec![
            format!("Use {name}"),
            format!("in preset {:02}: {}", context.3 + 1, self.patch().name),
        ];
        self.files_ui
            .layers
            .push(overlay::Layer::Confirm(overlay::Confirm {
                lines,
                loss: "The current sample is replaced. The captured WAV stays on disk.".into(),
                verb: "OK".into(),
                keycap: "Load",
                on_verb: true,
                action: overlay::Verb::UseCapture {
                    path: path.to_string_lossy().into_owned(),
                    context,
                },
            }));
    }
    pub(super) fn run_use_capture(&mut self, path: &str, context: CaptureContext) {
        if context != self.capture_context() {
            self.error("Capture load cancelled: the target patch changed");
            return;
        }
        if !Path::new(path).is_file() {
            self.error("Captured WAV is no longer available; current sample retained");
            return;
        }
        let name = Path::new(path).file_name().unwrap().to_string_lossy();
        self.load_sample_target(
            path,
            &name,
            Some((context.0, context.1, context.2, context.3, context.5)),
        );
    }
    fn nes_command(&mut self, commands: u32) {
        if commands & nes::HELP != 0 {
            self.nes_ui.show_help = !self.nes_ui.show_help;
        }
        if commands & nes::USE_CAPTURE != 0
            && self.nes_ui.view.saved.is_some()
            && !self.nes_ui.view.recording
            && !self.nes_ui.view.pending
            && !self.nes_ui.view.saving
        {
            self.use_capture();
            return;
        }
        if !self.nes_ui.playing {
            if commands & nes::NAV_UP != 0 {
                self.nes_move(-1);
            }
            if commands & nes::NAV_DOWN != 0 {
                self.nes_move(1);
            }
            if commands & nes::NAV_ACCEPT != 0 {
                self.nes_accept();
            }
            if commands & nes::NAV_BACK != 0 {
                self.nes_exit();
                return;
            }
        }
        if commands & nes::BACK != 0 {
            if self.nes_ui.playing && self.nes_ui.tool && self.nes_ui.sound_grab.is_some() {
                self.sound_cancel();
                return;
            }
            self.nes_exit();
            return;
        }
        if commands & nes::LIBRARY != 0 {
            self.nes_send(Command::Stop);
            self.nes_ui.playing = false;
            self.nes_ui.sound_grab = None;
            self.assignment_input()
                .game
                .sound_tool
                .store(false, Release);
        }
        if commands & nes::ACCEPT != 0 && self.nes_ui.playing && self.nes_ui.tool {
            self.sound_select();
        }
        if commands & nes::CAPTURE != 0 && (self.nes_ui.playing || self.nes_ui.view.pending) {
            self.nes_send(Command::Capture);
        }
        if commands & nes::PAUSE != 0 && self.nes_ui.playing {
            self.nes_send(Command::Pause);
        }
        if commands & nes::ACCEPT != 0 && !self.nes_ui.playing {
            self.nes_accept();
        }
    }
    pub(super) fn nes_frame(&mut self) -> bool {
        let entry = self.assignment_input().game.entry_eligible.load(Acquire);
        if entry && !self.nes_active() {
            let at = self.nes_ui.entry.get_or_insert_with(Instant::now);
            if at.elapsed() >= Duration::from_secs(2) {
                if let Err(e) = self.nes_enter() {
                    self.notify(&e);
                }
            }
        } else if !entry {
            self.nes_ui.entry = None;
        }
        if let Some(worker) = &self.nes_ui.worker {
            if let Ok(view) = worker.view.try_lock() {
                self.nes_ui.view = view.clone();
            }
        }
        if self.nes_ui.last_saved != self.nes_ui.view.saved {
            self.nes_ui.last_saved = self.nes_ui.view.saved.clone();
            if !self.nes_active() {
                if let Some(path) = &self.nes_ui.view.saved {
                    self.notify(&format!(
                        "NES capture saved: {}",
                        path.file_name().unwrap().to_string_lossy()
                    ));
                }
            }
        }
        if !self.nes_active() {
            return false;
        }
        let delta = self.assignment_input().game.encoder.swap(0, AcqRel);
        if delta != 0 {
            if self.nes_ui.playing && self.nes_ui.tool {
                self.sound_turn(delta);
            } else if !self.nes_ui.playing {
                self.nes_move(delta);
            }
        }
        if self.nes_ui.playing && self.nes_ui.tool {
            self.sound_frame();
        }
        let commands = self.assignment_input().game.commands.swap(0, AcqRel);
        self.nes_command(commands);
        if let Some(m) = &self.nes_ui.monitor {
            let gain = if self.nes_ui.muted {
                0.
            } else {
                self.device
                    .as_ref()
                    .map_or(0.35, |d| 0.35 * d.master_volume() / 100.)
            };
            m.gain.store(gain.to_bits(), Release);
        }
        true
    }
    pub(super) fn nes_panel_event(&mut self, event: &crate::device::native::PanelEvent) -> bool {
        if !self.nes_active() {
            return false;
        }
        match event.action {
            5 if self.nes_ui.playing && self.nes_ui.tool => {
                self.sound_turn(event.value as i8 as i32)
            }
            5 if !self.nes_ui.playing => self.nes_move(event.value as i8 as i32),
            7 => self.nes_command(nes::ACCEPT),
            14 => self.nes_command(nes::BACK),
            _ => {}
        }
        true // All ordinary synth GUI actions remain suspended during the game.
    }
    pub(super) fn nes_event(&mut self, event: &Event) -> bool {
        if self.nes_active() && self.nes_ui.playing && self.nes_ui.tool && self.sound_event(event) {
            return true;
        }
        match *event {
            Event::ControllerDeviceAdded { which, .. } | Event::JoyDeviceAdded { which, .. } => {
                self.nes_add_pad(which);
                return true;
            }
            Event::ControllerDeviceRemoved { which, .. }
            | Event::JoyDeviceRemoved { which, .. } => {
                self.nes_ui.pads.remove(&which);
                self.assignment_input().game.clear_source(2);
            }
            Event::ControllerButtonDown { which, button, .. }
            | Event::ControllerButtonUp { which, button, .. } => {
                if !self.nes_ui.pads.contains_key(&which) {
                    return self.nes_active();
                }
                let down = matches!(event, Event::ControllerButtonDown { .. });
                let mask = match button {
                    Button::A => nes::A,
                    Button::B => nes::B,
                    Button::Back => nes::SELECT,
                    Button::Start => nes::START,
                    Button::DPadUp => nes::UP,
                    Button::DPadDown => nes::DOWN,
                    Button::DPadLeft => nes::LEFT,
                    Button::DPadRight => nes::RIGHT,
                    _ => 0,
                };
                if let Some(pad) = self.nes_ui.pads.get_mut(&which) {
                    if down {
                        pad.buttons |= mask;
                    } else {
                        pad.buttons &= !mask;
                    }
                }
                if self.nes_active() && down {
                    if !self.nes_ui.playing {
                        self.nes_command(match button {
                            Button::A => nes::NAV_ACCEPT,
                            Button::B => nes::NAV_BACK,
                            Button::DPadUp => nes::NAV_UP,
                            Button::DPadDown => nes::NAV_DOWN,
                            _ => 0,
                        });
                    }
                    self.nes_command(match button {
                        Button::LeftShoulder => nes::CAPTURE,
                        Button::RightShoulder => nes::PAUSE,
                        Button::Guide => nes::BACK,
                        Button::Y => nes::USE_CAPTURE,
                        Button::X => nes::HELP,
                        _ => 0,
                    });
                }
            }
            Event::ControllerAxisMotion {
                which, axis, value, ..
            } => {
                if !self.nes_ui.pads.contains_key(&which) {
                    return self.nes_active();
                }
                let old = self.nes_ui.pads.get(&which).map_or(0, |p| p.y);
                if let Some(pad) = self.nes_ui.pads.get_mut(&which) {
                    match axis {
                        Axis::LeftX => pad.x = value,
                        Axis::LeftY => pad.y = value,
                        _ => {}
                    }
                }
                if self.nes_active() && !self.nes_ui.playing && axis == Axis::LeftY {
                    if value > 12000 && old <= 12000 {
                        self.nes_move(1);
                    } else if value < -12000 && old >= -12000 {
                        self.nes_move(-1);
                    }
                }
            }
            Event::JoyButtonDown {
                which, button_idx, ..
            }
            | Event::JoyButtonUp {
                which, button_idx, ..
            } => {
                if !self
                    .nes_ui
                    .pads
                    .get(&which)
                    .is_some_and(|p| p._controller.is_none())
                {
                    return self.nes_active();
                }
                let down = matches!(event, Event::JoyButtonDown { .. });
                if let Some(pad) = self
                    .nes_ui
                    .pads
                    .get_mut(&which)
                    .filter(|p| p._controller.is_none())
                {
                    let mask = match button_idx {
                        0 => nes::A,
                        1 => nes::B,
                        8 => nes::SELECT,
                        9 => nes::START,
                        _ => 0,
                    };
                    if down {
                        pad.buttons |= mask;
                    } else {
                        pad.buttons &= !mask;
                    }
                    if down && self.assignment_input().game.active.load(Acquire) {
                        if !self.nes_ui.playing {
                            self.nes_command(match button_idx {
                                0 => nes::NAV_ACCEPT,
                                1 => nes::NAV_BACK,
                                _ => 0,
                            });
                        }
                        self.nes_command(match button_idx {
                            4 => nes::CAPTURE,
                            5 => nes::PAUSE,
                            3 => nes::USE_CAPTURE,
                            2 => nes::HELP,
                            _ => 0,
                        });
                    }
                }
            }
            Event::JoyAxisMotion {
                which,
                axis_idx,
                value,
                ..
            } => {
                if !self
                    .nes_ui
                    .pads
                    .get(&which)
                    .is_some_and(|p| p._controller.is_none())
                {
                    return self.nes_active();
                }
                let old = self.nes_ui.pads.get(&which).map_or(0, |p| p.y);
                if let Some(pad) = self
                    .nes_ui
                    .pads
                    .get_mut(&which)
                    .filter(|p| p._controller.is_none())
                {
                    if axis_idx == 0 {
                        pad.x = value;
                    } else if axis_idx == 1 {
                        pad.y = value;
                    }
                }
                if self.nes_active() && !self.nes_ui.playing && axis_idx == 1 {
                    if value > 12000 && old <= 12000 {
                        self.nes_move(1);
                    } else if value < -12000 && old >= -12000 {
                        self.nes_move(-1);
                    }
                }
            }
            Event::JoyHatMotion { which, state, .. } => {
                if !self
                    .nes_ui
                    .pads
                    .get(&which)
                    .is_some_and(|p| p._controller.is_none())
                {
                    return self.nes_active();
                }
                if let Some(pad) = self
                    .nes_ui
                    .pads
                    .get_mut(&which)
                    .filter(|p| p._controller.is_none())
                {
                    pad.hat = match state {
                        HatState::Up => nes::UP,
                        HatState::Down => nes::DOWN,
                        HatState::Left => nes::LEFT,
                        HatState::Right => nes::RIGHT,
                        HatState::LeftUp => nes::LEFT | nes::UP,
                        HatState::LeftDown => nes::LEFT | nes::DOWN,
                        HatState::RightUp => nes::RIGHT | nes::UP,
                        HatState::RightDown => nes::RIGHT | nes::DOWN,
                        _ => 0,
                    };
                }
                if self.nes_active() && !self.nes_ui.playing {
                    match state {
                        HatState::Up => self.nes_move(-1),
                        HatState::Down => self.nes_move(1),
                        _ => {}
                    }
                }
            }
            Event::KeyDown {
                keycode: Some(Keycode::F9),
                repeat: false,
                ..
            } if !self.nes_active() => {
                if let Err(e) = self.nes_enter() {
                    self.notify(&e);
                }
                return true;
            }
            Event::KeyDown {
                keycode: Some(key),
                repeat,
                ..
            }
            | Event::KeyUp {
                keycode: Some(key),
                repeat,
                ..
            } if self.nes_active() => {
                let down = matches!(event, Event::KeyDown { .. });
                if key == Keycode::F12 {
                    return false;
                }
                let mask = match key {
                    Keycode::Up => nes::UP,
                    Keycode::Down => nes::DOWN,
                    Keycode::Left => nes::LEFT,
                    Keycode::Right => nes::RIGHT,
                    Keycode::X => nes::A,
                    Keycode::Z => nes::B,
                    Keycode::Tab => nes::SELECT,
                    Keycode::Return => nes::START,
                    _ => 0,
                };
                if self.nes_ui.playing {
                    self.assignment_input().game.button(1, mask, down);
                } else if down {
                    match key {
                        Keycode::Up => self.nes_move(-1),
                        Keycode::Down => self.nes_move(1),
                        Keycode::Return => self.nes_accept(),
                        _ => {}
                    }
                }
                if down && !repeat {
                    if key == Keycode::M {
                        self.nes_ui.muted = !self.nes_ui.muted;
                    }
                    self.nes_command(match key {
                        Keycode::R => nes::CAPTURE,
                        Keycode::Space => nes::PAUSE,
                        Keycode::Escape | Keycode::F9 => nes::BACK,
                        Keycode::L => nes::LIBRARY,
                        Keycode::U => nes::USE_CAPTURE,
                        Keycode::H => nes::HELP,
                        _ => 0,
                    });
                }
                return true;
            }
            Event::Window {
                win_event: WindowEvent::FocusLost,
                ..
            } if self.nes_active() => {
                self.assignment_input().game.clear_source(1);
                self.assignment_input().game.clear_source(2);
                for pad in self.nes_ui.pads.values_mut() {
                    pad.buttons = 0;
                    pad.x = 0;
                    pad.y = 0;
                    pad.hat = 0;
                }
            }
            Event::MouseButtonDown { .. }
            | Event::MouseButtonUp { .. }
            | Event::MouseMotion { .. }
            | Event::FingerDown { .. }
            | Event::FingerUp { .. }
            | Event::FingerMotion { .. }
            | Event::MouseWheel { .. }
                if self.nes_active() =>
            {
                return true
            }
            _ => return false,
        }
        let mask = self
            .nes_ui
            .pads
            .values()
            .fold(0, |mask, pad| mask | pad.mask());
        self.assignment_input()
            .game
            .set(2, if self.nes_active() { mask } else { 0 });
        if self.nes_active() && mask & (nes::START | nes::SELECT) == nes::START | nes::SELECT {
            self.nes_command(nes::BACK);
        }
        self.nes_active()
    }
    pub(super) fn draw_nes(&self, p: &mut Painter) {
        p.theme = self.appearance.theme;
        p.brightness = self.appearance.brightness;
        p.clear();
        let view = &self.nes_ui.view;
        if !self.nes_ui.playing {
            p.text_in(Face::Bold, 24, 20, 28, "NES / Game sampler", INK);
            p.text_in(Face::Regular, 24, 60, 18, "Select a game", INK2);
            let rows = 1 + view.roms.len() + 2 * usize::from(view.saved.is_some());
            let top = self.nes_ui.focus.saturating_sub(5);
            for row in top..rows.min(top + 7) {
                let y = 98 + (row - top) as i32 * 40;
                let r = Rect(20, y, 760, 36);
                if row == self.nes_ui.focus {
                    p.round_rect(r, 4, BLUE_WASH);
                    p.border(r, BLUE);
                }
                let name = if row == 0 {
                    "Sound tool  /  built in".into()
                } else if row <= view.roms.len() {
                    view.roms[row - 1]
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .into_owned()
                } else if row == 1 + view.roms.len() {
                    "Use capture in current patch".into()
                } else {
                    format!(
                        "Browse captured sample: {}",
                        view.saved
                            .as_ref()
                            .unwrap()
                            .file_name()
                            .unwrap()
                            .to_string_lossy()
                    )
                };
                p.fit_in(Face::Regular, 32, y + 6, 20, 732, &name, INK);
            }
            p.text_in(
                Face::Condensed,
                24,
                400,
                18,
                if view.saving {
                    "Saving take..."
                } else {
                    "ROMs: Internal / nes  or  USB / nes"
                },
                INK2,
            );
            p.text_in(
                Face::Condensed,
                24,
                426,
                18,
                "Select: play    Escape: synth    Save: capture during play",
                INK2,
            );
        } else if self.nes_ui.tool {
            self.draw_sound_tool(p);
        } else {
            let compact = !self.nes_ui.show_help;
            let (left, width) = if compact { (80, 640) } else { (0, 512) };
            for y in 0..480usize {
                for x in 0..width {
                    let source_x = if compact { x * 2 / 5 } else { x / 2 };
                    let from = ((y / 2) * nes::WIDTH + source_x) * 4;
                    let to = (y * 800 + left + x) * 4;
                    for color in 0..3 {
                        p.pixels[to + color] =
                            (view.pixels[from + color] as u16 * p.brightness as u16 / 100) as u8;
                    }
                    p.pixels[to + 3] = 255;
                }
            }
            if compact {
                if self.device.is_none() {
                    p.text_in(Face::Condensed, 8, 386, 16, "Silent", INK3);
                    p.text_in(Face::Condensed, 8, 406, 16, "Demo", INK3);
                }
                p.text_in(Face::Condensed, 8, 433, 16, "Patch", INK2);
                p.text_in(Face::Condensed, 8, 453, 16, "Help", INK2);
                if view.recording {
                    p.text_in(Face::Bold, 8, 12, 18, "REC", RED);
                    p.text_in(
                        Face::Condensed,
                        8,
                        36,
                        16,
                        &format!(
                            "{:.1}s",
                            view.samples as f32 / crate::nes_audio::RATE as f32
                        ),
                        INK,
                    );
                } else if view.paused {
                    p.text_in(Face::Condensed, 8, 12, 16, "Paused", INK2);
                }
                if view.saved.is_some() && !view.recording && !view.pending && !view.saving {
                    p.text_in(Face::Condensed, 726, 433, 16, "Sample", BLUE);
                    p.text_in(Face::Condensed, 726, 453, 16, "Use take", BLUE);
                }
            } else {
                p.text_in(Face::Bold, 532, 16, 24, "NES sampler", INK);
                p.fit_in(Face::Condensed, 532, 51, 18, 248, &view.title, INK2);
                let status = if view.saving {
                    "Saving take..."
                } else if view.pending {
                    "Save needs retry"
                } else if view.recording && view.paused {
                    "Capture paused"
                } else if view.recording {
                    "CAPTURING"
                } else if view.paused {
                    "Paused"
                } else if view.running {
                    "Playing"
                } else {
                    "Loading..."
                };
                p.text_in(
                    Face::Bold,
                    532,
                    90,
                    20,
                    status,
                    if view.recording { RED } else { INK },
                );
                p.text_in(
                    Face::Bold,
                    532,
                    123,
                    28,
                    &format!(
                        "{:.1} s",
                        view.samples as f32 / crate::nes_audio::RATE as f32
                    ),
                    INK,
                );
                p.rect(Rect(532, 164, 240, 5), OUTLINE);
                p.rect(Rect(532, 164, (240. * view.level.min(1.)) as i32, 5), AMBER);
                for (n, line) in [
                    "1/2 Up/Down   3/4 Left/Right",
                    "DEST 1/2: Left/Right",
                    "5 B   6 A   7 Select   8 Start",
                    "Bank 1/2: Up/Down   3/4: B/A",
                    "Slider: Left / Right",
                    "Save: capture / save",
                    if view.paused {
                        "Play: resume   Load: games"
                    } else {
                        "Play: pause   Load: games"
                    },
                    "Esc: synth   Patch: hide help",
                ]
                .iter()
                .enumerate()
                {
                    p.fit_in(
                        Face::Condensed,
                        532,
                        190 + n as i32 * 19,
                        16,
                        248,
                        line,
                        INK2,
                    );
                }
                let available = self
                    .nes_ui
                    .monitor
                    .as_ref()
                    .is_some_and(|m| m.available.load(Acquire));
                p.text_in(
                    Face::Condensed,
                    532,
                    344,
                    18,
                    if self.device.is_none() {
                        "Silent preview / capture works"
                    } else if !available {
                        "Monitor unavailable"
                    } else if self.nes_ui.muted {
                        "Monitor muted"
                    } else {
                        "Monitor on  /  Volume knob"
                    },
                    if available || self.device.is_none() {
                        INK2
                    } else {
                        AMBER
                    },
                );
                p.text_in(
                    Face::Condensed,
                    532,
                    366,
                    16,
                    &format!("USB gamepads: {}", self.nes_ui.pads.len()),
                    INK2,
                );
                p.text_in(
                    Face::Condensed,
                    532,
                    389,
                    16,
                    &if view.fps == 0. && view.running && !view.paused {
                        "NES measuring fps".into()
                    } else {
                        format!("NES {:.1} fps", view.fps)
                    },
                    INK2,
                );
                let health = self
                    .nes_ui
                    .monitor
                    .as_ref()
                    .filter(|m| m.available.load(Acquire))
                    .map(|m| {
                        (
                            m.underruns
                                .load(Relaxed)
                                .wrapping_sub(self.nes_ui.audio_baseline.0),
                            m.dropped
                                .load(Relaxed)
                                .wrapping_sub(self.nes_ui.audio_baseline.1),
                        )
                    });
                let text = health.map_or("Audio gaps -- / dropped --".into(), |(gaps, dropped)| {
                    format!("Gaps {gaps} / dropped {dropped}")
                });
                p.fit_in(
                    Face::Condensed,
                    532,
                    412,
                    16,
                    248,
                    &text,
                    if health.is_some_and(|(g, d)| g != 0 || d != 0) {
                        AMBER
                    } else {
                        INK2
                    },
                );
                if let Some(path) = &view.saved {
                    if !view.recording && !view.pending && !view.saving {
                        let r = Rect(532, 432, 248, 25);
                        p.round_rect(r, 4, BLUE_WASH);
                        p.border(r, BLUE);
                        p.fit_in(Face::Bold, 540, 435, 16, 232, "Sample: use capture", BLUE);
                    } else {
                        p.fit_in(
                            Face::Condensed,
                            532,
                            435,
                            16,
                            248,
                            &format!("Saved {}", path.file_name().unwrap().to_string_lossy()),
                            BLUE,
                        );
                    }
                }
                if self.device.is_none() {
                    p.text_in(
                        Face::Condensed,
                        532,
                        459,
                        16,
                        "Desktop NES / synth simulated",
                        INK3,
                    );
                }
            }
        }
        if let Some(error) = view.error.as_ref().or(self.nes_ui.error.as_ref()) {
            p.rect(Rect(12, 444, 776, 32), WELL);
            p.fit_in(Face::Bold, 22, 450, 16, 756, error, RED);
        }
    }
}
