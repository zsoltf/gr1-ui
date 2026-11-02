//! Patch toggles offset assignment. This transaction writes the existing Bank;
//! the input gate owns only physical capture and pickup, never patch values.
#[path = "lfo_assign.rs"]
mod lfo;
#[path = "macro_perform.rs"]
mod perform;
use super::*;
use crate::{
    macros::{Bank, Mapping, Target},
    panel::{Control, Input, Pickup, Report, ESCAPE, LFO1, LFO2, PATCH, PERF, POTS, SELECT},
};
#[derive(Clone, Copy, PartialEq, Eq)]
struct Context {
    performance: usize,
    multi: usize,
    part: usize,
    slot: usize,
    source: usize,
}
struct Session {
    gesture: u32,
    context: Context,
    original: Original,
    expected_lfo: Option<lfo::LfoState>,
    changed_lfo: bool,
    lfo_turns: [Option<(i32, i32, f32)>; POTS],
}
#[derive(Clone)]
enum Original {
    Macros(Bank),
    Lfo(lfo::LfoState),
}
pub(super) struct Assignment {
    input: Box<Input>,
    context: Option<Context>,
    lfo_context: Option<Context>,
    lfo_token: u32,
    performance: perform::Performance,
    pending_lfos: [Option<lfo::LfoState>; 2],
    expected_lfos: [Option<lfo::LfoState>; 2],
    pending_mode: Option<bool>,
    demo_key: Option<(Keycode, i32)>,
    token: u32,
    session: Option<Session>,
    pending: Option<Bank>,
    batching: bool,
    message: String,
    until: Instant,
    consume_escape: usize,
    demo_control: Control,
    demo_seeded: bool,
    pickup_seen: u32,
    pickup_at: Option<Instant>,
    demo_raw: [i32; POTS],
}
impl Default for Assignment {
    fn default() -> Self {
        Self {
            input: Box::default(),
            context: None,
            lfo_context: None,
            lfo_token: 1,
            performance: Default::default(),
            pending_lfos: [None, None],
            expected_lfos: [None, None],
            pending_mode: None,
            demo_key: None,
            token: 1,
            session: None,
            pending: None,
            batching: false,
            message: String::new(),
            until: Instant::now(),
            consume_escape: 0,
            demo_control: Control(1),
            demo_seeded: false,
            pickup_seen: 0,
            pickup_at: None,
            demo_raw: [506; POTS],
        }
    }
}
impl App {
    pub(super) fn assignment_input(&self) -> &Input {
        self.device
            .as_ref()
            .map_or(&self.macros_ui.assignment.input, |d| d.panel_input())
    }
    pub(super) fn assignment_context(&mut self) {
        self.performance_context();
        if self.nes_active() {
            self.assignment_input().arm(0);
            self.assignment_input().arm_lfos(0);
            return;
        }
        let source = match self.macros_ui.view {
            macros_ui::View::Overview => self.macros_ui.focus / 3,
            _ => 4,
        };
        let context = (self.in_patch_root()
            && self.patch_ui.page == patch_root::MACROS
            && !self.patch_ui.on_strip
            && source < 4
            && self.enabled[self.part])
            .then_some(Context {
                performance: self.performance_slot,
                multi: self.snapshot,
                part: self.part,
                slot: self.parts[self.part],
                source,
            });
        if self.macros_ui.assignment.context != context {
            if self
                .macros_ui
                .assignment
                .session
                .as_ref()
                .is_some_and(|s| s.context.source < 4)
            {
                self.macros_ui.assignment.session = None; // panel verbs keep live edits
            }
            self.macros_ui.assignment.context = context;
            self.macros_ui.assignment.token =
                self.macros_ui.assignment.token.wrapping_add(1).max(1);
        }
        let token = if context.is_some() {
            self.macros_ui.assignment.token
        } else {
            0
        };
        self.assignment_input().arm(token);
        self.update_lfo_assignment_context();
        if self.device.is_none()
            && (context.is_some() || self.macros_ui.assignment.lfo_context.is_some())
            && !self.macros_ui.assignment.demo_seeded
        {
            self.seed_assignment_demo();
        }
        for n in 0..Control::COUNT {
            let t = Control(n);
            let mut base = self.control_base(t);
            if n == 4 {
                base = Target::scan_pickup_base(
                    base,
                    self.device.as_ref().is_some_and(|d| d.scan_live_input()),
                );
            }
            self.assignment_input().goal(n, t.pickup_raw(base));
        }
    }
    pub(super) fn assignment_invalidate(&mut self) {
        self.performance_invalidate();
        self.assignment_input().cancel();
        self.assignment_input().arm(0);
        self.assignment_input().arm_lfos(0);
        self.macros_ui.assignment.lfo_context = None;
        self.macros_ui.assignment.lfo_token =
            self.macros_ui.assignment.lfo_token.wrapping_add(1).max(1);
        self.macros_ui.assignment.context = None;
        self.macros_ui.assignment.session = None;
        self.macros_ui.assignment.token = self.macros_ui.assignment.token.wrapping_add(1).max(1);
    }
    fn assignment_bank(&self) -> &Bank {
        self.macros_ui
            .assignment
            .pending
            .as_ref()
            .unwrap_or(&self.patch().macros)
    }
    fn assignment_write(&mut self, bank: Bank) {
        if self.macros_ui.assignment.batching {
            self.macros_ui.assignment.pending = Some(bank);
        } else {
            self.write_macro_bank(bank);
        }
    }
    fn finish_assignment_batch(&mut self) {
        self.macros_ui.assignment.batching = false;
        if let Some(bank) = self.macros_ui.assignment.pending.take() {
            if bank != self.patch().macros {
                self.write_macro_bank(bank);
            }
        }
        self.finish_lfo_assignment_batch();
    }
    fn assignment_message(&mut self, text: String) {
        self.macros_ui.assignment.message = text;
        self.macros_ui.assignment.until = Instant::now() + Duration::from_secs(2);
    }
    fn assignment_restore(&mut self) {
        self.check_lfo_assignment_conflict();
        let gesture = self
            .macros_ui
            .assignment
            .session
            .as_ref()
            .map(|s| s.gesture);
        if let Some(session) = self.macros_ui.assignment.session.take() {
            if Some(session.context) == self.assignment_current_context(session.context.source) {
                match session.original {
                    Original::Macros(bank) => self.assignment_write(bank),
                    Original::Lfo(state) if session.changed_lfo => {
                        self.queue_lfo_state(session.context.source - 4, state)
                    }
                    Original::Lfo(_) => {}
                }
            }
        }
        if let Some(gesture) = gesture {
            self.assignment_input().cancel_gesture(gesture);
        } else {
            self.assignment_input().cancel();
        }
        self.assignment_message("Mapping canceled".into());
    }
    pub(super) fn consume_assignment_escape(&mut self) -> bool {
        if self.macros_ui.assignment.consume_escape == 0 {
            return false;
        }
        self.macros_ui.assignment.consume_escape -= 1;
        true
    }
    pub(super) fn assignment_escape(&mut self) -> bool {
        if self.assignment_input().held() && self.assignment_input().held_button() == PERF {
            self.assignment_input().cancel();
            self.macros_ui.assignment.performance.session = None;
            return true;
        }
        if self.assignment_input().held() || self.macros_ui.assignment.session.is_some() {
            self.assignment_restore();
            return true;
        }
        false
    }
    pub(super) fn poll_assignment(&mut self) {
        let activity = self.assignment_input().pickup_activity();
        if activity != self.macros_ui.assignment.pickup_seen {
            self.macros_ui.assignment.pickup_seen = activity;
            self.macros_ui.assignment.pickup_at = Some(Instant::now());
        }
        self.assignment_context();
        self.check_lfo_assignment_conflict();
        self.macros_ui.assignment.batching = true;
        if let Some(gesture) = self.assignment_input().take_overflow() {
            // The producer may have released the UI's older session and begun
            // a different hold before overflow. Only roll back this gesture.
            if self
                .macros_ui
                .assignment
                .session
                .as_ref()
                .is_some_and(|s| s.gesture == gesture)
            {
                self.assignment_restore();
            } else {
                self.macros_ui.assignment.session = None;
            }
            self.macros_ui.assignment.performance.session = None;
            while self.assignment_input().pop().is_some() {}
            self.assignment_input().cancel_gesture(gesture);
            self.assignment_message("Mapping stopped: input queue full".into());
            self.finish_assignment_batch();
            return;
        }
        while let Some(report) = self.assignment_input().pop() {
            if report.button == PERF {
                self.performance_report(report);
                continue;
            }
            let Some(context) = self.assignment_report_context(report) else {
                continue;
            };
            self.assignment_report(report, context);
        }
        self.finish_assignment_batch();
    }
    fn assignment_report(&mut self, r: Report, context: Context) {
        match r.kind {
            1 => {
                if self.in_patch_root() {
                    self.patch_keep();
                } else {
                    self.live = None;
                }
                let original = if context.source < 4 {
                    Original::Macros(self.assignment_bank().clone())
                } else {
                    Original::Lfo(self.lfo_state(context.source - 4))
                };
                let expected_lfo =
                    (context.source >= 4).then(|| self.live_lfo_state(context.source - 4));
                self.macros_ui.assignment.session = Some(Session {
                    gesture: r.gesture,
                    context,
                    original,
                    expected_lfo,
                    changed_lfo: false,
                    lfo_turns: [None; POTS],
                });
                self.macros_ui.assignment.message.clear();
                self.macros_ui.assignment.until = Instant::now();
            }
            2 if !self.assignment_input().canceled(r.gesture) => self.assign_turn(r),
            5 if !self.assignment_input().canceled(r.gesture)
                && context.source < 4
                && self
                    .macros_ui
                    .assignment
                    .session
                    .as_ref()
                    .is_some_and(|s| s.gesture == r.gesture) =>
            {
                let mut bank = self.assignment_bank().clone();
                let control = &mut bank.0[context.source];
                control.toggle_polarity();
                let mode = if control.bipolar {
                    "Bipolar"
                } else {
                    "Unipolar"
                };
                self.assignment_write(bank);
                self.assignment_message(mode.into());
            }
            3 => {
                self.macros_ui.assignment.session = None;
            }
            4 if r.pot == ESCAPE => {
                self.assignment_restore();
                self.macros_ui.assignment.consume_escape += 1;
            }
            4 => {
                self.macros_ui.assignment.session = None;
            }
            _ => {}
        }
    }
    fn assign_turn(&mut self, r: Report) {
        let Some(session) = &self.macros_ui.assignment.session else {
            return;
        };
        if session.gesture != r.gesture {
            return;
        }
        let m = session.context.source;
        if m >= 4 {
            self.assign_lfo_turn(r);
            return;
        }
        let Some(t) = Target::from_pot(r.virtual_pot) else {
            return;
        };
        let Original::Macros(original_bank) = &session.original else {
            return;
        };
        let original = original_bank.0[m]
            .routes
            .iter()
            .find(|route| route.target == Some(t))
            .copied();
        let (lo, hi, step) = t.range();
        let delta = (r.raw - r.origin) as f32 / 1000. * (hi - lo);
        let mut bank = self.assignment_bank().clone();
        let routes = &mut bank.0[m].routes;
        let existing = routes.iter().position(|route| route.target == Some(t));
        if delta.abs() < step * 0.5 && original.is_none() {
            if let Some(row) = existing {
                routes[row] = Mapping::default();
                self.assignment_write(bank);
            }
            self.assignment_message(format!("{}  unmapped", t.name()));
            return;
        }
        let row = existing.or_else(|| routes.iter().position(|route| route.target.is_none()));
        let Some(row) = row else {
            self.assignment_message(format!("Macro {} is full (4 targets)", m + 1));
            return;
        };
        let amount = (((original.map_or(0., |r| r.amount) + delta) / step).round() * step)
            .clamp(lo - hi, hi - lo);
        routes[row] = Mapping {
            target: Some(t),
            amount,
        };
        self.assignment_write(bank);
        self.assignment_message(format!(
            "{}  {}{}",
            t.name(),
            if amount >= 0. { "+" } else { "" },
            t.text(amount)
        ));
    }
    pub(super) fn assignment_source(&self) -> Option<usize> {
        self.macros_ui
            .assignment
            .session
            .as_ref()
            .filter(|s| self.assignment_input().held() && s.context.source < 4)
            .map(|s| s.context.source)
    }
    pub(super) fn pickup_readout(&self) -> Option<(String, String, Pickup)> {
        if self.assignment_input().held() || self.toast_error && self.toast_visible() {
            return None;
        }
        if self.in_patch_root() && self.patch_ui.page == patch_root::MACROS {
            return None;
        }
        let at = self.macros_ui.assignment.pickup_at?;
        if at.elapsed() > Duration::from_secs(2) || self.touch.last.is_some_and(|(_, t)| t > at) {
            return None;
        }
        let pickup = self.assignment_input().active_pickup()?;
        let t = Control::from_pot(pickup.virtual_pot);
        let name = t.map_or_else(
            || {
                crate::panel::macro_fader(pickup.pot as i32)
                    .map(|m| format!("{} slider", ["Attack", "Decay", "Sustain", "Release"][m]))
                    .unwrap_or_else(|| format!("knob {}", pickup.pot + 1))
            },
            |t| t.name().into(),
        );
        let base = t.map_or_else(
            || "previous position".into(),
            |t| t.text(self.control_base(t)),
        );
        Some((format!("Pickup {name}"), base, pickup))
    }
    pub(super) fn draw_assignment(&self, p: &mut Painter) {
        if self.fader_pickups().is_some() {
            return; // The footer shows physical up/down guidance for all ADSR faders.
        }
        if self.assignment_input().held() && self.assignment_input().held_button() == PERF {
            return; // Native return pickup is dormant while macro faders are active.
        }
        if self.assignment_input().held() && self.assignment_input().held_button() == PATCH {
            p.fit_in(
                Face::Bold,
                16,
                402,
                18,
                768,
                &self.macros_ui.assignment.message,
                AMBER,
            );
        } else if let Some(pickup) = self.assignment_input().pickup() {
            let target = Control::from_pot(pickup.virtual_pot);
            let label = target.map_or_else(
                || {
                    crate::panel::macro_fader(pickup.pot as i32)
                        .map(|m| format!("{} slider", ["Attack", "Decay", "Sustain", "Release"][m]))
                        .unwrap_or_else(|| format!("knob {}", pickup.pot + 1))
                },
                |t| t.name().into(),
            );
            super::pickup::draw_direction(p, pickup, Rect(16, 400, 22, 22));
            p.fit_in(
                Face::Bold,
                46,
                402,
                18,
                216,
                &format!("Pickup {label}"),
                AMBER,
            );
            if let Some(t) = target {
                p.text_in(
                    Face::Condensed,
                    270,
                    402,
                    18,
                    &format!("Base {}", t.text(self.control_base(t))),
                    INK2,
                );
            }
            let x =
                |raw: i32| 532 + (((raw - 6) as f32 / 1000.).clamp(0., 1.) * 248.).round() as i32;
            p.rect(Rect(532, 411, 248, 3), OUTLINE);
            p.rect(Rect(x(pickup.goal) - 1, 406, 2, 12), INK);
            p.disc(x(pickup.raw) as f32, 412., 3., AMBER);
        } else if Instant::now() < self.macros_ui.assignment.until {
            p.fit_in(
                Face::Bold,
                16,
                402,
                18,
                768,
                &self.macros_ui.assignment.message,
                INK2,
            );
        } else {
            p.text_in(
                Face::Condensed,
                16,
                402,
                18,
                "Patch: toggle mapping    Perf: toggle macro sliders",
                INK2,
            );
        }
    }
    pub(super) fn draw_lfo_assignment(&self, p: &mut Painter) {
        self.draw_lfo_assignment_overlay(p);
    }
    /// Desktop-only physical-input substitute. Hold P (or Alt) plus 1..9 to choose/turn
    /// a knob; P+Left/Right turns it further. Shift+Left/Right exercises pickup.
    pub(super) fn assignment_key(
        &mut self,
        key: Keycode,
        down: bool,
        repeat: bool,
        mods: Mod,
    ) -> bool {
        if self.device.is_some() {
            return false;
        }
        if self.overlay_active() && !self.assignment_input().held() {
            return false;
        }
        self.assignment_context();
        if self.performance_key(key, down, repeat) {
            return true;
        }
        if key == Keycode::P {
            if !down || repeat {
                return true;
            }
            if self.macros_ui.assignment.demo_key.is_none()
                && self.assignment_input().button(PATCH, true, self.shift)
            {
                self.poll_assignment();
                return true;
            }
            return false;
        }
        if key == Keycode::Return
            && self.assignment_input().held()
            && self.assignment_input().held_button() == PATCH
        {
            if !down || repeat {
                return true;
            }
            if self.assignment_input().button(SELECT, true, self.shift) {
                self.poll_assignment();
                return true;
            }
        }
        let shortcut = match key {
            Keycode::LAlt | Keycode::RAlt if self.macros_ui.assignment.context.is_some() => {
                Some(PATCH)
            }
            Keycode::LAlt | Keycode::Z => Some(LFO1),
            Keycode::RAlt | Keycode::LCtrl | Keycode::RCtrl | Keycode::X => Some(LFO2),
            _ => None,
        };
        if !down {
            if let Some((held_key, button)) = self.macros_ui.assignment.demo_key {
                if held_key == key {
                    // Alt remains a desktop momentary convenience. It sends
                    // a second press for Patch, matching the physical toggle.
                    if button != PATCH
                        || self.assignment_input().held()
                            && self.assignment_input().held_button() == PATCH
                    {
                        self.assignment_input()
                            .button(button, button == PATCH, false);
                    }
                    self.macros_ui.assignment.demo_key = None;
                    if let Some(tap) = self.assignment_input().take_tap() {
                        self.demo_lfo_tap((tap - LFO1) as usize);
                    }
                    self.poll_assignment();
                    return true;
                }
            }
            return false;
        }
        if let Some(button) = shortcut {
            if !repeat
                && self.macros_ui.assignment.demo_key.is_none()
                && self.assignment_input().button(button, true, self.shift)
            {
                self.macros_ui.assignment.demo_key = Some((key, button));
                self.poll_assignment();
                return true;
            }
            return self
                .macros_ui
                .assignment
                .demo_key
                .is_some_and(|(k, _)| k == key);
        }
        let held = self.assignment_input().held();
        let lfo = held && self.assignment_input().held_button() != PATCH;
        let pickup = mods.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD);
        let chosen = match key {
            Keycode::Num1 => Some(0),
            Keycode::Num2 => Some(1),
            Keycode::Num3 => Some(2),
            Keycode::Num4 => Some(3),
            Keycode::Num5 => Some(4),
            Keycode::Num6 => Some(5),
            Keycode::Num7 => Some(6),
            Keycode::Num8 => Some(7),
            Keycode::Num9 => Some(8),
            Keycode::Num0 if lfo => Some(9),
            Keycode::Minus if lfo => Some(10),
            _ => None,
        };
        if held && key == Keycode::Escape {
            self.assignment_restore();
            return true;
        }
        let step = if held && chosen.is_some() {
            25
        } else {
            match key {
                Keycode::Left if held || pickup => -10,
                Keycode::Right if held || pickup => 10,
                _ => return held && matches!(key, Keycode::Return | Keycode::KpEnter),
            }
        };
        if let Some(n) = chosen {
            self.macros_ui.assignment.demo_control = if lfo {
                Control::from_destination(n)
            } else {
                Control(n)
            };
        }
        let control = self.macros_ui.assignment.demo_control;
        let physical = control.physical();
        let raw = &mut self.macros_ui.assignment.demo_raw[physical];
        *raw = (*raw
            + if control.0 >= 9 && control.0 < 12 {
                -step
            } else {
                step
            })
        .clamp(6, 1006);
        let raw = *raw;
        if let Some(raw) = self
            .assignment_input()
            .pot(physical as i32, control.pot(), raw)
        {
            let value = control.knob_value(raw);
            if control.0 < 6 {
                self.patch_mut().params[control.0] = value;
                self.patch_mut().dirty = true;
            } else if control.0 == 12 {
                self.system.insert(control.id().into(), value);
            } else {
                self.set(self.setting_index(control.id()), value);
            }
        }
        self.poll_assignment();
        true
    }
    pub(super) fn seed_assignment_demo(&mut self) {
        self.macros_ui.assignment.demo_seeded = true;
        for n in 0..Control::COUNT {
            if n == 13 {
                continue;
            } // Shift+FX2 shares the ordinary Resonance knob.
            let control = Control(n);
            let raw = control.pickup_raw(self.control_base(control));
            self.macros_ui.assignment.demo_raw[control.physical()] = raw;
            self.assignment_input()
                .pot(control.physical() as i32, control.pot(), raw);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::panel_tests::Panel;
    use super::*;
    fn app() -> Panel {
        let mut p = Panel::new();
        p.app.open_patch_page(patch_root::MACROS, None);
        p.app.seed_assignment_demo();
        p.events(&[]);
        p
    }
    fn begin(p: &mut Panel) {
        p.app.assignment_context();
        assert!(p.app.assignment_input().button(PATCH, true, false));
    }
    fn turn(p: &mut Panel, target: Target, raw: i32) {
        let physical = match target.0 {
            0 => 21,
            6 => 12,
            7 => 14,
            _ => target.pot() as usize,
        };
        assert_eq!(
            p.app
                .assignment_input()
                .pot(physical as i32, target.pot(), raw),
            None
        );
    }
    fn end(p: &mut Panel) {
        if p.app.assignment_input().held() {
            assert!(p.app.assignment_input().button(PATCH, true, false));
        }
        p.app.poll_assignment();
        p.events(&[]);
    }
    #[test]
    fn select_switches_the_whole_macro_without_ending_mapping_and_escape_restores_it() {
        let mut p = app();
        p.app.show_macro_preview();
        p.app.assignment_context();
        let original = p.app.patch().macros.clone();
        let bases = p.app.patch().params;
        assert!(!p.app.assignment_input().button(SELECT, true, false));
        begin(&mut p);
        assert!(p.app.assignment_input().button(SELECT, true, false));
        p.app.poll_assignment();
        let changed = &p.app.patch().macros;
        assert!(changed.0[0].bipolar);
        assert_eq!(changed.0[0].routes, original.0[0].routes);
        assert_eq!(changed.0[0].lfo, original.0[0].lfo);
        assert_eq!(changed.0[0].value, original.0[0].value);
        assert_eq!(&changed.0[1..], &original.0[1..]);
        assert_eq!(p.app.patch().params, bases);
        assert!(p.app.assignment_input().held());
        assert!(p.app.assignment_input().button(SELECT, true, false));
        p.app.poll_assignment();
        assert_eq!(p.app.patch().macros, original);
        assert!(p.app.assignment_input().button(SELECT, true, false));
        p.app.poll_assignment();
        p.app.assignment_escape();
        assert_eq!(p.app.patch().macros, original);
        assert!(!p.app.assignment_input().held());
        assert!(!p.app.assignment_input().button(SELECT, true, false));
        p.app.assignment_input().button(LFO1, true, false);
        assert!(
            !p.app.assignment_input().button(SELECT, true, false),
            "native LFO Select retains its existing handler"
        );
        p.app.assignment_input().button(LFO1, false, false);
    }

    #[test]
    fn press_only_patch_toggles_maps_silently_and_escape_allows_reentry() {
        let mut p = app();
        let original = p.app.patch().macros.clone();
        begin(&mut p);
        p.app.poll_assignment();
        assert!(p.app.assignment_input().held());
        p.app.assignment_input().pot(0, 0, 500);
        p.app.poll_assignment();
        assert!(p.app.macros_ui.assignment.message.is_empty());
        assert_eq!(p.app.patch().macros, original);
        let t = Target(1);
        let raw = t.pickup_raw(p.app.macro_base(t));
        turn(&mut p, t, raw + 100);
        end(&mut p);
        assert!(!p.app.assignment_input().held());
        let kept = p.app.patch().macros.clone();
        assert_ne!(kept, original);
        begin(&mut p);
        turn(&mut p, t, raw + 200);
        p.app.poll_assignment();
        p.app.assignment_input().button(ESCAPE, true, false);
        p.app.poll_assignment();
        assert_eq!(p.app.patch().macros, kept);
        assert!(!p.app.assignment_input().held());
        p.events(&[(14, 0)]); // First native Escape cancels only mapping.
        assert!(!p.app.patch_ui.on_strip);
        for _ in 0..2 {
            assert!(!p.app.assignment_input().button(ESCAPE, true, false));
            p.events(&[(14, 0)]);
        }
        assert_eq!(p.app.tab, 0, "later Escape presses reach the waveform");
        p.events(&[(13, 0)]);
        begin(&mut p);
        p.app.poll_assignment();
        assert!(p.app.assignment_input().held());
        end(&mut p);
        assert_eq!(p.app.patch().macros, kept);
    }
    #[test]
    fn quick_hold_turn_release_maps_at_zero_then_pickup_preserves_the_base() {
        let mut p = app();
        let t = Target(1);
        let base = p.app.patch().params;
        let origin = t.pickup_raw(base[1]);
        begin(&mut p);
        turn(&mut p, t, origin + 100);
        end(&mut p);
        let route = p.app.patch().macros.0[0].routes[0];
        assert_eq!(route.target, Some(t));
        assert_eq!(route.amount, 500.);
        assert_eq!(p.app.patch().macros.0[0].value, 0.);
        assert_eq!(p.app.patch().params, base);
        assert_eq!(p.app.assignment_input().pot(9, 9, origin + 80), None);
        assert_eq!(p.app.assignment_input().pot(9, 9, origin - 1), None);
        assert_eq!(
            p.app.patch().params,
            base,
            "crossing pickup changes no base"
        );
        assert_eq!(
            p.app.assignment_input().pot(9, 9, origin - 2),
            Some(origin - 2)
        );
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.app.render(&mut p.painter);
            p.painter
                .png(&std::path::PathBuf::from(dir).join("assignment-released.png"))
                .unwrap();
        }
    }
    #[test]
    fn both_directions_existing_routes_zero_return_full_bank_and_cancel() {
        let mut p = app();
        let base = p.app.patch().params;
        let size = Target(1);
        let origin = size.pickup_raw(base[1]);
        begin(&mut p);
        turn(&mut p, size, origin + 100);
        p.app.poll_assignment();
        turn(&mut p, size, origin);
        p.app.poll_assignment();
        assert!(p.app.patch().macros.0[0]
            .routes
            .iter()
            .all(|r| r.target.is_none()));
        turn(&mut p, size, origin - 50);
        p.app.poll_assignment();
        assert_eq!(p.app.patch().macros.0[0].routes[0].amount, -250.);
        for n in [2, 3, 5] {
            let t = Target(n);
            let raw = t.pickup_raw(p.app.macro_base(t));
            turn(&mut p, t, raw + 100);
        }
        p.app.poll_assignment();
        let four = p.app.patch().macros.clone();
        assert_eq!(
            four.0[0]
                .routes
                .iter()
                .filter(|r| r.target.is_some())
                .count(),
            4
        );
        turn(&mut p, Target(0), Target(0).pickup_raw(base[0]) + 100);
        p.app.poll_assignment();
        assert_eq!(
            p.app.patch().macros,
            four,
            "a fifth target must not replace a route"
        );
        end(&mut p);
        // Next hold adds to the existing offset, without duplicate routes.
        begin(&mut p);
        turn(&mut p, size, origin);
        end(&mut p);
        assert_eq!(p.app.patch().macros.0[0].routes[0].amount, 0.);
        let before = p.app.patch().macros.clone();
        begin(&mut p);
        turn(&mut p, size, origin + 80);
        p.app.poll_assignment();
        assert_ne!(p.app.patch().macros, before);
        p.app.assignment_input().button(ESCAPE, true, false);
        p.app.poll_assignment();
        p.events(&[(14, 0)]); // the ordinary GUI Escape emitted by stock
        assert_eq!(p.app.patch().macros, before);
        assert!(!p.app.patch_ui.on_strip, "Escape cancels only mapping");
        assert_eq!(p.app.patch().params, base);
        end(&mut p);
    }
    #[test]
    fn selected_macro_context_and_overflow_never_apply_stale_turns() {
        let mut p = app();
        p.app.macros_ui.focus = 6;
        p.app.assignment_context();
        let t = Target(2);
        let raw = t.pickup_raw(p.app.macro_base(t));
        begin(&mut p);
        turn(&mut p, t, raw + 100);
        end(&mut p);
        assert_eq!(p.app.patch().macros.0[2].routes[0].amount, 10.);
        assert!(p.app.patch().macros.0[0].routes[0].target.is_none());
        begin(&mut p);
        turn(&mut p, t, raw + 200);
        p.app.macros_ui.focus = 9;
        p.app.poll_assignment();
        end(&mut p);
        assert!(p.app.patch().macros.0[3].routes[0].target.is_none());
        p.app.macros_ui.focus = 6;
        p.app.assignment_context();
        let before = p.app.patch().macros.clone();
        begin(&mut p);
        turn(&mut p, t, raw + 250);
        p.app.poll_assignment();
        for n in 0..600 {
            p.app
                .assignment_input()
                .pot(t.pot(), t.pot(), raw + n % 100);
        }
        p.app.poll_assignment();
        assert_eq!(
            p.app.patch().macros,
            before,
            "overflow restores the gesture, not a partial map"
        );
        end(&mut p);
        assert_eq!(p.app.patch().macros, before);
    }
    #[test]
    fn holding_patch_from_a_grabbed_manual_position_keeps_it_and_assigns() {
        let mut p = app();
        p.events(&[(7, 0), (5, 30)]);
        assert!(p.app.macros_ui.grab.is_some());
        let t = Target(2);
        let raw = t.pickup_raw(p.app.macro_base(t));
        let base = p.app.patch().params;
        begin(&mut p);
        turn(&mut p, t, raw + 50);
        end(&mut p);
        assert!(p.app.macros_ui.grab.is_none());
        assert_eq!(p.app.patch().macros.0[0].value, 30.);
        assert_eq!(p.app.patch().macros.0[0].routes[0].amount, 5.);
        assert_eq!(p.app.patch().params, base);
    }
    #[test]
    fn canceling_an_older_queued_gesture_does_not_cancel_the_next_one() {
        let mut p = app();
        let spray = Target(2);
        let size = Target(1);
        let s = spray.pickup_raw(p.app.macro_base(spray));
        let g = size.pickup_raw(p.app.macro_base(size));
        begin(&mut p);
        turn(&mut p, spray, s + 100);
        p.app.assignment_input().button(ESCAPE, true, false);
        p.app.assignment_input().button(PATCH, true, false);
        turn(&mut p, size, g + 100);
        end(&mut p);
        let routes = p.app.patch().macros.0[0].routes;
        assert!(routes.iter().all(|r| r.target != Some(spray)));
        assert!(routes
            .iter()
            .any(|r| r.target == Some(size) && r.amount == 500.));
        p.events(&[(14, 0)]);
        assert!(!p.app.patch_ui.on_strip);
        for _ in 0..2 {
            begin(&mut p);
            turn(&mut p, size, g + 150);
            p.app.assignment_input().button(ESCAPE, true, false);
        }
        p.app.poll_assignment();
        p.events(&[(14, 0), (14, 0)]);
        assert!(
            !p.app.patch_ui.on_strip,
            "each physical Escape is consumed once"
        );
    }
    #[test]
    fn native_input_substitute_uses_the_ui_keys_and_draws_mapping_and_pickup() {
        let mut p = app();
        let base = p.app.patch().params;
        let key =
            |p: &mut Panel, k, down, mods| assert!(p.app.assignment_key(k, down, false, mods));
        key(&mut p, Keycode::LAlt, true, Mod::NOMOD);
        key(&mut p, Keycode::Num3, true, Mod::LALTMOD);
        p.app.render(&mut p.painter);
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.painter
                .png(&std::path::PathBuf::from(dir).join("assignment-held.png"))
                .unwrap();
        }
        key(&mut p, Keycode::LAlt, false, Mod::NOMOD);
        assert_eq!(p.app.patch().params, base);
        assert!(p.app.assignment_input().pickup().is_some());
        p.app.render(&mut p.painter);
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.painter
                .png(&std::path::PathBuf::from(dir).join("assignment-pickup.png"))
                .unwrap();
        }
        p.app.action(Action::Nav(0));
        key(&mut p, Keycode::Left, true, Mod::LSHIFTMOD);
        assert!(p.app.pickup_readout().unwrap().0.contains("Spray"));
        p.app.render(&mut p.painter);
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.painter
                .png(&std::path::PathBuf::from(dir).join("assignment-pickup-main.png"))
                .unwrap();
        }
        for _ in 0..2 {
            key(&mut p, Keycode::Left, true, Mod::LSHIFTMOD);
        }
        assert_eq!(p.app.patch().params, base);
        assert!(p.app.assignment_input().pickup().is_none());
        key(&mut p, Keycode::Left, true, Mod::LSHIFTMOD);
        assert_ne!(p.app.patch().params[2], base[2]);
    }
}
