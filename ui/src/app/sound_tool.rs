//! Musical controls and their actual PCM feedback, inside the existing NES view.
use super::*;
const FIELDS: [(usize, u8); 14] = [
    (0, 0),
    (0, 1),
    (0, 2),
    (0, 3),
    (1, 0),
    (1, 1),
    (1, 2),
    (1, 3),
    (2, 0),
    (2, 1),
    (2, 3),
    (3, 0),
    (3, 2),
    (3, 3),
];
impl App {
    fn sound_value(&self, ch: usize, field: u8) -> i32 {
        let s = &self.nes_ui.sound;
        match field {
            0 => {
                if ch == 3 {
                    s.rate as i32
                } else {
                    s.note[ch] as i32
                }
            }
            1 => s.fine[ch] as i32,
            2 => s.wave[ch] as i32,
            _ => s.level[ch] as i32,
        }
    }
    fn sound_set(&mut self, ch: usize, field: u8, value: i32) {
        let s = &mut self.nes_ui.sound;
        match field {
            0 => {
                if ch == 3 {
                    s.rate = value.clamp(0, 15) as u8
                } else {
                    s.note[ch] = value.clamp(33, 96) as u8
                }
            }
            1 => {
                s.fine[ch] =
                    value.clamp(s.fine_limits(ch).0 as i32, s.fine_limits(ch).1 as i32) as i8
            }
            2 => s.wave[ch] = value.clamp(0, if ch == 3 { 1 } else { 3 }) as u8,
            _ => s.level[ch] = value.clamp(0, if ch == 2 { 1 } else { 15 }) as u8,
        }
        if field == 0 && ch < 3 {
            let (min, max) = s.fine_limits(ch);
            s.fine[ch] = s.fine[ch].clamp(min, max);
        }
    }
    pub(super) fn sound_select(&mut self) {
        if self.nes_ui.sound_grab.take().is_none() {
            self.nes_ui.sound_grab = Some(self.nes_ui.sound);
        }
    }
    pub(super) fn sound_cancel(&mut self) {
        if let Some(s) = self.nes_ui.sound_grab.take() {
            let (ch, field) = FIELDS[self.nes_ui.sound_focus];
            let current = &mut self.nes_ui.sound;
            match field {
                0 if ch == 3 => current.rate = s.rate,
                0 => {
                    // Moving to A1 can constrain Fine; cancelling that note
                    // change restores its dependent tuning as well.
                    current.note[ch] = s.note[ch];
                    current.fine[ch] = s.fine[ch];
                }
                1 => {
                    let (min, max) = current.fine_limits(ch);
                    current.fine[ch] = s.fine[ch].clamp(min, max);
                }
                2 => current.wave[ch] = s.wave[ch],
                _ => current.level[ch] = s.level[ch],
            }
        }
    }
    pub(super) fn sound_turn(&mut self, delta: i32) {
        if self.nes_ui.sound_grab.is_some() {
            let (ch, f) = FIELDS[self.nes_ui.sound_focus];
            let value = self.sound_value(ch, f) + delta;
            self.sound_set(ch, f, value);
        } else {
            self.nes_ui.sound_focus =
                (self.nes_ui.sound_focus as i32 + delta).rem_euclid(FIELDS.len() as i32) as usize;
        }
    }
    fn sound_choose(&mut self, ch: usize) {
        self.nes_ui.sound_grab = None;
        self.nes_ui.sound_channel = ch;
        self.nes_ui.sound_focus = FIELDS.iter().position(|(c, _)| *c == ch).unwrap();
    }
    pub(super) fn sound_frame(&mut self) {
        let input = self.assignment_input().game.clone();
        let buttons = input.sound_buttons.swap(0, AcqRel);
        for ch in 0..4 {
            if buttons & (1 << ch) != 0 {
                self.sound_choose(ch);
            }
        }
        let ch = self.nes_ui.sound_channel;
        for wave in 0..4 {
            if buttons & (1 << (wave + 4)) != 0 && ch != 2 && (ch != 3 || wave < 2) {
                self.sound_set(ch, 2, wave);
            }
        }
        for f in 0..7 {
            let raw = input.sound_faders[f].swap(-1, AcqRel);
            if raw < 0 {
                continue;
            }
            let fraction = crate::panel::native_fader_fraction(raw);
            match f {
                0..=3 => self.sound_set(
                    f,
                    3,
                    (fraction * if f == 2 { 1. } else { 15. }).round() as i32,
                ),
                4 => self.sound_set(
                    ch,
                    0,
                    if ch == 3 {
                        (fraction * 15.).round() as i32
                    } else {
                        33 + (fraction * 63.).round() as i32
                    },
                ),
                5 if ch != 3 => self.sound_set(ch, 1, (fraction * 100.).round() as i32 - 50),
                _ => {}
            }
        }
        if self.nes_ui.sound_sent != Some(self.nes_ui.sound)
            && self.nes_send(Command::Sound(self.nes_ui.sound))
        {
            self.nes_ui.sound_sent = Some(self.nes_ui.sound);
        }
    }
    fn sound_pad(&mut self, button: Button) -> bool {
        match button {
            Button::DPadLeft | Button::DPadRight => {
                self.nes_ui.sound_grab = None;
                self.sound_turn(if button == Button::DPadLeft { -1 } else { 1 });
            }
            Button::DPadUp | Button::DPadDown => {
                if self.nes_ui.sound_grab.is_none() {
                    self.sound_select();
                }
                self.sound_turn(if button == Button::DPadUp { 1 } else { -1 });
            }
            Button::A => self.sound_select(),
            Button::B => self.nes_command(nes::BACK),
            _ => return false,
        }
        true
    }
    pub(super) fn sound_event(&mut self, event: &Event) -> bool {
        // SDL emits both controller and raw joystick events for mapped pads.
        // The existing pad handle selects the sole owner of each input stream.
        match *event {
            Event::JoyButtonDown { which, .. }
            | Event::JoyButtonUp { which, .. }
            | Event::JoyHatMotion { which, .. }
            | Event::JoyAxisMotion { which, .. }
                if !self
                    .nes_ui
                    .pads
                    .get(&which)
                    .is_some_and(|p| p._controller.is_none()) =>
            {
                return true
            }
            Event::ControllerButtonDown { which, .. } | Event::ControllerButtonUp { which, .. }
                if !self.nes_ui.pads.contains_key(&which) =>
            {
                return true
            }
            _ => {}
        }
        match *event {
            Event::ControllerButtonDown { button, .. } => self.sound_pad(button),
            Event::ControllerButtonUp { button, .. }
                if matches!(
                    button,
                    Button::DPadLeft
                        | Button::DPadRight
                        | Button::DPadUp
                        | Button::DPadDown
                        | Button::A
                        | Button::B
                ) =>
            {
                true
            }
            Event::JoyButtonDown { button_idx, .. } if button_idx <= 1 => {
                self.sound_pad(if button_idx == 0 {
                    Button::A
                } else {
                    Button::B
                })
            }
            Event::JoyHatMotion { state, .. } => match state {
                HatState::Left => self.sound_pad(Button::DPadLeft),
                HatState::Right => self.sound_pad(Button::DPadRight),
                HatState::Up => self.sound_pad(Button::DPadUp),
                HatState::Down => self.sound_pad(Button::DPadDown),
                _ => true,
            },
            Event::KeyDown {
                keycode: Some(key),
                repeat,
                ..
            } => {
                let button = match key {
                    Keycode::Left => Some(Button::DPadLeft),
                    Keycode::Right => Some(Button::DPadRight),
                    Keycode::Up => Some(Button::DPadUp),
                    Keycode::Down => Some(Button::DPadDown),
                    Keycode::Return | Keycode::X if !repeat => Some(Button::A),
                    Keycode::Z if !repeat => Some(Button::B),
                    _ => None,
                };
                if let Some(button) = button {
                    return self.sound_pad(button);
                }
                let preset = match key {
                    Keycode::Num1 => Some(0),
                    Keycode::Num2 => Some(1),
                    Keycode::Num3 => Some(2),
                    Keycode::Num4 => Some(3),
                    Keycode::Num5 => Some(4),
                    Keycode::Num6 => Some(5),
                    Keycode::Num7 => Some(6),
                    Keycode::Num8 => Some(7),
                    _ => None,
                };
                if let Some(n) = preset {
                    self.assignment_input()
                        .game
                        .sound_buttons
                        .fetch_or(1 << n, Release);
                    return true;
                }
                false
            }
            Event::KeyUp {
                keycode:
                    Some(
                        Keycode::Left
                        | Keycode::Right
                        | Keycode::Up
                        | Keycode::Down
                        | Keycode::Return
                        | Keycode::X
                        | Keycode::Z,
                    ),
                ..
            } => true,
            _ => false,
        }
    }
    pub(super) fn draw_sound_tool(&self, p: &mut Painter) {
        let u = &self.nes_ui;
        let s = &u.sound;
        let v = &u.view;
        p.text_in(Face::Condensed, 20, 15, 13, "NES", CONTROL_LABEL);
        p.text_in(Face::Bold, 60, 10, 24, "Sound tool", INK);
        p.text_right(
            Face::Bold,
            780,
            15,
            16,
            &if v.saving {
                "Saving take...".into()
            } else if v.pending {
                "Save needs retry".into()
            } else if v.recording {
                format!(
                    "REC {:.1}s",
                    v.samples as f32 / crate::nes_audio::RATE as f32
                )
            } else if v.paused {
                "Paused".into()
            } else if !v.running {
                "Loading…".into()
            } else {
                if self.device.is_some() {
                    "Playing · Monitor on"
                } else {
                    "Silent desktop preview"
                }
                .into()
            },
            if v.recording { RED } else { INK2 },
        );
        p.round_rect(Rect(16, 48, 768, 90), 4, WELL);
        p.text_in(
            Face::Condensed,
            26,
            53,
            13,
            "Output · auto scale",
            CONTROL_LABEL,
        );
        let scale = v.level.max(0.001);
        let pts = v
            .scope
            .iter()
            .enumerate()
            .map(|(i, x)| {
                (
                    26. + i as f32 * 732. / 255.,
                    94. - (x / scale).clamp(-1., 1.) * 28.,
                )
            })
            .collect::<Vec<_>>();
        p.stroke_aa(&pts, 1.5, BLUE);
        p.rect(Rect(770, 60, 5, 64), TRACK);
        p.rect(
            Rect(
                770,
                124 - (v.level.min(1.) * 64.) as i32,
                5,
                (v.level.min(1.) * 64.) as i32,
            ),
            AMBER,
        );
        if let Some(path) = v
            .saved
            .as_ref()
            .filter(|_| !v.recording && !v.pending && !v.saving)
        {
            p.fit_in(
                Face::Condensed,
                22,
                142,
                13,
                500,
                &format!(
                    "{} saved  ·  Sample: Use take",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
                BLUE,
            );
        }
        if let Some(m) = &u.monitor {
            if self.device.is_some() {
                let gaps = m.underruns.load(Relaxed).wrapping_sub(u.audio_baseline.0);
                let dropped = m.dropped.load(Relaxed).wrapping_sub(u.audio_baseline.1);
                p.text_right(
                    Face::Condensed,
                    778,
                    143,
                    13,
                    &if !m.available.load(Acquire) {
                        "Monitor unavailable".into()
                    } else if u.muted {
                        "Monitor muted".into()
                    } else {
                        format!("Gaps {gaps} / dropped {dropped}")
                    },
                    if gaps > 0 || dropped > 0 || !m.available.load(Acquire) {
                        AMBER
                    } else {
                        INK3
                    },
                );
            }
        }
        for ch in 0..4 {
            let x = 16 + ch as i32 * 194;
            let r = Rect(x, 166, 186, 202);
            let selected = u.sound_channel == ch;
            p.round_rect(r, 4, if selected { BLUE_WASH } else { WELL });
            p.outline(r, 1, if selected { BLUE } else { CAP_EDGE });
            p.text_in(
                Face::Condensed,
                x + 8,
                174,
                13,
                &(ch + 1).to_string(),
                CONTROL_LABEL,
            );
            p.text_in(
                Face::Bold,
                x + 25,
                172,
                18,
                ["Pulse 1", "Pulse 2", "Triangle", "Noise"][ch],
                INK,
            );
            p.text_right(
                Face::Condensed,
                x + 176,
                176,
                13,
                if s.level[ch] > 0 { "On" } else { "Off" },
                if s.level[ch] > 0 { BLUE } else { INK3 },
            );
            let mut glyph = vec![];
            for i in 0..140 {
                let phase = (i as f32 / 70.).fract();
                let value = match ch {
                    0 | 1 => {
                        if phase < [0.125, 0.25, 0.5, 0.75][s.wave[ch] as usize] {
                            1.
                        } else {
                            -1.
                        }
                    }
                    2 => 1. - 4. * (phase - 0.5).abs(),
                    _ => (((i * 37 + i * i * 11) % 53) as f32 / 26. - 1.) * 0.8,
                };
                glyph.push(((x + 12 + i) as f32, 218. - value * 14.));
            }
            p.stroke_aa(&glyph, 1.4, if selected { BLUE } else { INK3 });
            for (field, y) in [(0, 242), (1, 268), (2, 294), (3, 326)] {
                if ch == 3 && field == 1 || ch == 2 && field == 2 {
                    continue;
                }
                let label = match field {
                    0 => {
                        if ch == 3 {
                            "Rate"
                        } else {
                            "Pitch"
                        }
                    }
                    1 => "Fine",
                    2 => "Wave",
                    _ => {
                        if ch == 2 {
                            "Gate"
                        } else {
                            "Level"
                        }
                    }
                };
                let value = match field {
                    0 => {
                        if ch == 3 {
                            format!("{} / 15", s.rate)
                        } else {
                            format!("{}  {:.1} Hz", s.note_name(ch), s.hz(ch))
                        }
                    }
                    1 => format!("{:+} c", s.fine[ch]),
                    2 => {
                        if ch == 3 {
                            ["White", "Metallic"][s.wave[ch] as usize].into()
                        } else {
                            format!("Pulse {}%", ["12.5", "25", "50", "75"][s.wave[ch] as usize])
                        }
                    }
                    _ => {
                        if ch == 2 {
                            if s.level[ch] > 0 { "On" } else { "Off" }.into()
                        } else {
                            s.level[ch].to_string()
                        }
                    }
                };
                let focus = FIELDS[u.sound_focus] == (ch, field);
                p.text_in(Face::Condensed, x + 8, y, 13, label, CONTROL_LABEL);
                p.text_right(
                    Face::Bold,
                    x + 176,
                    y,
                    16,
                    &value,
                    if focus { VALUE_FOCUS } else { INK },
                );
                if focus {
                    super::super::rack::brackets(p, Rect(x + 5, y - 2, 176, 23), VALUE_FOCUS);
                }
            }
            let amount = if ch == 2 {
                s.level[ch] as f32
            } else {
                s.level[ch] as f32 / 15.
            };
            p.rect(Rect(x + 8, 357, 170, 3), TRACK);
            p.rect(Rect(x + 8, 357, (170. * amount) as i32, 3), BLUE);
        }
        let ch = u.sound_channel;
        p.fit_in(
            Face::Condensed,
            22,
            378,
            13,
            758,
            &if ch == 2 {
                "Triangle · fixed waveform".into()
            } else if ch == 3 {
                "Noise wave    5 White     6 Metallic".into()
            } else {
                format!(
                    "Pulse {} wave    5 12.5%     6 25%     7 50%     8 75%",
                    ch + 1
                )
            },
            INK2,
        );
        p.text_in(
            Face::Condensed,
            22,
            402,
            13,
            &if ch == 3 {
                "Sides Rate    Tilt unused    Curve unused".into()
            } else {
                let (min, max) = s.fine_limits(ch);
                format!("Sides Pitch    Tilt Fine {min:+} to {max:+} c    Curve unused    Hz shows actual pitch")
            },
            CONTROL_LABEL,
        );
        p.text_in(
            Face::Condensed,
            22,
            424,
            13,
            "A Pulse 1 level    D Pulse 2 level    S Triangle gate    R Noise level",
            CONTROL_LABEL,
        );
        p.fit_in(Face::Condensed,22,450,16,758,if u.sound_grab.is_some(){"Turn: change   Select: Keep   Esc: Cancel"}else{"1–4 Channel   Select: Edit   Save: Capture   Sample: Use take   Play: Pause   Load: Games   Esc: Synth"},INK2);
    }
}
