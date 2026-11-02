//! The MCU thread produces reports; the UI thread consumes them and owns mappings.
//! No allocation, locks, UI work or parameter writes run in this input gate.
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::*};

pub const POTS: usize = 32;
const CAPACITY: u32 = 256;
pub const PATCH: i32 = 9;
pub const PERF: i32 = 10;
// Physical A/D/S/R order confirmed on Player's GR-1; A/D differ from
// the published MCU source's channel labels.
pub const MACRO_FADERS: [i32; 4] = [2, 1, 0, 3];
pub fn macro_fader(pot: i32) -> Option<usize> {
    MACRO_FADERS.iter().position(|p| *p == pot)
}
pub fn macro_value(raw: i32) -> f32 {
    ((1006 - raw) as f32 / 10.).clamp(0., 100.)
}
pub const LFO1: i32 = 21;
pub const LFO2: i32 = 22;
pub const ESCAPE: i32 = 23;
pub const SELECT: i32 = 18;
const UNKNOWN: i32 = -10000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub kind: u32, // 1 begin, 2 turn, 3 release, 4 other button, 5 polarity
    pub button: i32,
    pub token: u32,
    pub gesture: u32,
    pub pot: i32,
    pub virtual_pot: i32,
    pub raw: i32,
    pub origin: i32,
}
struct Slot([AtomicU32; 8]);
impl Default for Slot {
    fn default() -> Self {
        Self(std::array::from_fn(|_| AtomicU32::new(0)))
    }
}
impl Slot {
    fn store(&self, r: Report) {
        for (a, v) in self.0.iter().zip([
            r.kind,
            r.token,
            r.gesture,
            r.pot as u32,
            r.virtual_pot as u32,
            r.raw as u32,
            r.origin as u32,
            r.button as u32,
        ]) {
            a.store(v, Relaxed);
        }
    }
    fn load(&self) -> Report {
        let a: [u32; 8] = std::array::from_fn(|i| self.0[i].load(Relaxed));
        Report {
            kind: a[0],
            button: a[7] as i32,
            token: a[1],
            gesture: a[2],
            pot: a[3] as i32,
            virtual_pot: a[4] as i32,
            raw: a[5] as i32,
            origin: a[6] as i32,
        }
    }
}
struct Pot {
    raw: AtomicI32,
    learn_origin: AtomicI32,
    gesture: AtomicU32,
    origin: AtomicI32,
    pickup: AtomicI32, // virtual id + 2; zero means no pickup
    fallback: AtomicI32,
    previous_goal: AtomicI32,
    displaced: AtomicBool,
    // Pickup completion belongs to a virtual function, not just its shared knob.
    // Pinned native roles are -1..71; three words include their sentinel.
    ready: [AtomicU32; 3],
    game_generation: AtomicU32,
}
impl Default for Pot {
    fn default() -> Self {
        Self {
            raw: AtomicI32::new(UNKNOWN),
            learn_origin: AtomicI32::new(UNKNOWN),
            gesture: AtomicU32::new(0),
            origin: AtomicI32::new(UNKNOWN),
            pickup: AtomicI32::new(0),
            fallback: AtomicI32::new(UNKNOWN),
            previous_goal: AtomicI32::new(UNKNOWN),
            displaced: AtomicBool::new(false),
            ready: std::array::from_fn(|_| AtomicU32::new(0)),
            game_generation: AtomicU32::new(0),
        }
    }
}
impl Pot {
    fn role(virtual_pot: i32) -> Option<(usize, u32)> {
        let role = usize::try_from(virtual_pot + 1).ok().filter(|n| *n < 96)?;
        Some((role / 32, 1 << (role % 32)))
    }
    fn ready(&self, virtual_pot: i32) -> bool {
        Self::role(virtual_pot).is_some_and(|(word, bit)| self.ready[word].load(Relaxed) & bit != 0)
    }
    fn picked_up(&self, virtual_pot: i32) {
        if let Some((word, bit)) = Self::role(virtual_pot) {
            self.ready[word].fetch_or(bit, Relaxed);
        }
    }
}
/// A physical base control. Macro targets retain their nine stable saved IDs;
/// the extra controls are pickup identities, not new saved macro destinations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Control(pub usize);
impl Control {
    pub const COUNT: usize = crate::macros::Target::COUNT + 5;
    pub fn from_pot(pot: i32) -> Option<Self> {
        crate::macros::Target::from_pot(pot)
            .map(|t| Self(t.0))
            .or_else(|| {
                [4, 5, 6, 7, 37]
                    .iter()
                    .position(|p| *p == pot)
                    .map(|n| Self(n + 9))
            })
    }
    pub fn from_destination(dest: usize) -> Self {
        Self([8, 0, 2, 1, 3, 12, 5, 6, 10, 11, 9][dest])
    }
    pub fn destination(self) -> Option<usize> {
        if self.0 == 13 {
            return Some(5);
        }
        (0..11).find(|d| Self::from_destination(*d) == self)
    }
    pub fn pot(self) -> i32 {
        if self.0 < 9 {
            crate::macros::Target(self.0).pot()
        } else {
            [4, 5, 6, 7, 37][self.0 - 9]
        }
    }
    pub fn physical(self) -> usize {
        match self.0 {
            6 => 12,
            7 => 14,
            13 => 14,
            _ => self.pot() as usize,
        }
    }
    pub fn id(self) -> &'static str {
        if self.0 < 9 {
            crate::macros::Target(self.0).id()
        } else {
            ["curve", "sides", "tilt", "master_volume", "patch_volume"][self.0 - 9]
        }
    }
    pub fn name(self) -> &'static str {
        if self.0 < 9 {
            crate::macros::Target(self.0).name()
        } else {
            ["Curve", "Sides", "Tilt", "Master volume", "Patch volume"][self.0 - 9]
        }
    }
    pub fn text(self, value: f32) -> String {
        if self.0 < 9 {
            crate::macros::Target(self.0).text(value)
        } else {
            format!("{value:.0}%")
        }
    }
    pub fn pickup_raw(self, value: f32) -> i32 {
        if self.0 < 9 {
            return crate::macros::Target(self.0).pickup_raw(value);
        }
        let x = if self.0 < 12 {
            1. - value / 100.
        } else {
            (value.max(0.) / if self.0 == 13 { 1000. } else { 100. }).cbrt()
        };
        (6. + 1000. * x.clamp(0., 1.)).round() as i32
    }
    pub fn knob_value(self, raw: i32) -> f32 {
        if self.0 < 9 {
            return crate::macros::Target(self.0).knob_value(raw);
        }
        let x = (((raw - 6) as f32 * 1023. / 1000.).round()).clamp(0., 1023.) / 1023.;
        if self.0 < 12 {
            100. * (1. - x)
        } else {
            (if self.0 == 13 { 1000. } else { 100. }) * x.powi(3)
        }
    }
}
/// Exactly one producer: the native handle_mcu_proto dispatch (or desktop keys).
/// Exactly one consumer: the UI loop. Arm and pickup goals are UI-owned atomics;
/// all pot history and queue writes belong only to the producer.
pub struct Input {
    pub game: std::sync::Arc<crate::nes::Controls>,
    game_buttons: AtomicU32,
    armed: AtomicU32,
    lfo_armed: AtomicU32,
    perf_armed: AtomicU32,
    held_button: AtomicI32,
    moved: AtomicBool,
    tap: AtomicI32,
    held: AtomicBool,
    token: AtomicU32,
    gesture: AtomicU32,
    canceled: AtomicU32,
    ui_canceled: AtomicU32,
    overflow: AtomicU32,
    head: AtomicU32,
    tail: AtomicU32,
    queue: [Slot; CAPACITY as usize],
    pots: [Pot; POTS],
    goals: [AtomicI32; Control::COUNT],
    pickup_activity: AtomicU32,
    last_pickup: AtomicI32,
}
impl Default for Input {
    fn default() -> Self {
        Self {
            game: std::sync::Arc::default(),
            game_buttons: AtomicU32::new(0),
            armed: AtomicU32::new(0),
            lfo_armed: AtomicU32::new(0),
            perf_armed: AtomicU32::new(0),
            held_button: AtomicI32::new(PATCH),
            moved: AtomicBool::new(false),
            tap: AtomicI32::new(0),
            held: AtomicBool::new(false),
            token: AtomicU32::new(0),
            gesture: AtomicU32::new(0),
            canceled: AtomicU32::new(0),
            ui_canceled: AtomicU32::new(0),
            overflow: AtomicU32::new(0),
            head: AtomicU32::new(0),
            tail: AtomicU32::new(0),
            queue: std::array::from_fn(|_| Slot::default()),
            pots: std::array::from_fn(|_| Pot::default()),
            goals: std::array::from_fn(|_| AtomicI32::new(UNKNOWN)),
            pickup_activity: AtomicU32::new(0),
            last_pickup: AtomicI32::new(-1),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Pickup {
    pub pot: usize,
    pub virtual_pot: i32,
    pub raw: i32,
    pub goal: i32,
}
impl Input {
    pub fn arm(&self, token: u32) {
        self.armed.store(token, Release);
    }
    pub fn arm_lfos(&self, token: u32) {
        self.lfo_armed.store(token, Release);
    }
    pub fn arm_performance(&self, token: u32) {
        self.perf_armed.store(token, Release);
    }
    pub fn held_button(&self) -> i32 {
        self.held_button.load(Relaxed)
    }
    pub fn take_tap(&self) -> Option<i32> {
        let id = self.tap.swap(0, Relaxed);
        (id != 0).then_some(id)
    }
    fn armed_for(&self, button: i32) -> u32 {
        if button == PATCH {
            self.armed.load(Acquire)
        } else if button == PERF {
            self.perf_armed.load(Acquire)
        } else {
            self.lfo_armed.load(Acquire)
        }
    }
    pub fn held(&self) -> bool {
        self.held.load(Acquire)
            && (!matches!(self.held_button(), PATCH | PERF)
                || (!self.canceled(self.gesture.load(Acquire))
                    && self.token.load(Relaxed) == self.armed_for(self.held_button())))
    }
    // Only the MCU producer clears capture. The UI can invalidate a Perf
    // session without waiting for a release edge (which this button lacks).
    fn finish_stale_toggle(&self) {
        if self.held.load(Relaxed) && matches!(self.held_button(), PATCH | PERF) && !self.held() {
            self.push(self.report(3));
            self.held.store(false, Release);
        }
    }
    pub fn cancel(&self) {
        self.cancel_gesture(self.gesture.load(Acquire));
    }
    pub fn cancel_gesture(&self, gesture: u32) {
        self.ui_canceled.store(gesture, Release);
    }
    fn cancel_producer(&self) {
        self.canceled.store(self.gesture.load(Relaxed), Release);
    }
    pub fn canceled(&self, gesture: u32) -> bool {
        gesture != 0
            && (self.canceled.load(Acquire) == gesture || self.ui_canceled.load(Acquire) == gesture)
    }
    pub fn take_overflow(&self) -> Option<u32> {
        let gesture = self.overflow.swap(0, AcqRel);
        (gesture != 0).then_some(gesture)
    }
    pub fn goal(&self, target: usize, raw: i32) {
        self.goals[target].store(raw, Release);
    }
    fn push(&self, r: Report) {
        let head = self.head.load(Relaxed);
        if head.wrapping_sub(self.tail.load(Acquire)) >= CAPACITY {
            self.cancel_producer();
            self.overflow.store(r.gesture, Release);
            return;
        }
        self.queue[(head % CAPACITY) as usize].store(r);
        self.head.store(head.wrapping_add(1), Release);
    }
    pub fn pop(&self) -> Option<Report> {
        let tail = self.tail.load(Relaxed);
        if tail == self.head.load(Acquire) {
            return None;
        }
        let r = self.queue[(tail % CAPACITY) as usize].load();
        self.tail.store(tail.wrapping_add(1), Release);
        Some(r)
    }
    fn report(&self, kind: u32) -> Report {
        Report {
            kind,
            button: self.held_button.load(Relaxed),
            token: self.token.load(Relaxed),
            gesture: self.gesture.load(Relaxed),
            ..Report::default()
        }
    }
    /// True consumes the button. Patch/Perf toggle on presses; LFO buttons
    /// retain their paired hold/release capture.
    pub fn button(&self, id: i32, down: bool, shift: bool) -> bool {
        self.finish_stale_toggle();
        if id == 11 && !down {
            self.game.entry_eligible.store(false, Release);
        }
        if id == ESCAPE && !down && self.game.entry.swap(false, AcqRel) {
            self.game.entry_eligible.store(false, Release);
            if !self.game.entry_used.swap(false, AcqRel) {
                self.tap.store(ESCAPE, Relaxed);
            }
            return true;
        }
        let bit = u32::try_from(id)
            .ok()
            .filter(|id| *id < 32)
            .map_or(0, |id| 1 << id);
        if !down && self.game_buttons.fetch_and(!bit, AcqRel) & bit != 0 {
            self.game.physical_button(id, false);
            return true;
        }
        if self.game.active.load(Acquire) {
            if down && id != 11 {
                self.game_buttons.fetch_or(bit, Release);
            }
            self.game.physical_button(id, down);
            return id != 11; // Shift still receives its matching native release.
        }
        if id == ESCAPE && down && shift && !self.held() {
            self.game.entry_used.store(false, Relaxed);
            self.game.entry_eligible.store(true, Release);
            self.game.entry.store(true, Release);
            return true;
        }
        let owner = self.held_button.load(Relaxed);
        if self.held.load(Relaxed) {
            if owner == PATCH && id == SELECT && !shift && self.held() {
                if down {
                    self.push(self.report(5));
                }
                return true;
            }
            if id == owner {
                // PATCH/PERF/SAMPLE emit presses only in the stock MCU.
                // Patch/Perf toggle; LFO buttons retain real hold/release.
                let toggle = matches!(owner, PATCH | PERF);
                if (toggle && down) || (!toggle && !down) {
                    self.push(self.report(3));
                    self.held.store(false, Release);
                    if matches!(owner, LFO1 | LFO2)
                        && !self.moved.load(Relaxed)
                        && !self.canceled(self.gesture.load(Relaxed))
                        && self.token.load(Relaxed) == self.armed_for(owner)
                    {
                        self.tap.store(owner, Relaxed);
                    }
                }
                return true;
            }
            // Shift can select alternate physical functions during LFO learn.
            if down && !(id == 11 && matches!(owner, LFO1 | LFO2)) {
                let mut r = self.report(4);
                r.pot = id;
                self.push(r);
                self.cancel_producer();
                if matches!(owner, PATCH | PERF) {
                    self.held.store(false, Release);
                }
            }
            return false;
        }
        if matches!(id, PATCH | PERF | LFO1 | LFO2) {
            let token = self.armed_for(id);
            if down
                && token != 0
                && !shift
                && self.overflow.load(Acquire) == 0
                && self
                    .head
                    .load(Relaxed)
                    .wrapping_sub(self.tail.load(Acquire))
                    < CAPACITY
            {
                self.token.store(token, Relaxed);
                self.held_button.store(id, Relaxed);
                self.moved.store(false, Relaxed);
                let next = self.gesture.load(Relaxed).wrapping_add(1).max(1);
                self.gesture.store(next, Release);
                self.held.store(true, Release);
                if matches!(id, LFO1 | LFO2) {
                    for pot in &self.pots {
                        pot.learn_origin.store(pot.raw.load(Relaxed), Relaxed);
                    }
                }
                self.push(self.report(1));
                if id == PERF {
                    // Keep stock Perf data-type selection on entry.
                    self.tap.store(PERF, Relaxed);
                }
                return true;
            }
        }
        false
    }
    pub fn assignment_pot(&self, physical: i32, virtual_pot: i32) -> i32 {
        // The Position fader normally serves the menu slider on screen 4.
        // While explicitly assigning, it names Position instead.
        if self.held() && self.held_button() != PERF && physical == 21 && virtual_pot == 62 {
            21
        } else {
            virtual_pot
        }
    }
    pub fn needs_map(&self, id: i32) -> bool {
        self.game.active.load(Acquire)
            || self.held()
            || usize::try_from(id)
                .ok()
                .and_then(|i| self.pots.get(i))
                .is_some_and(|p| p.displaced.load(Relaxed))
    }
    /// Some(raw) continues to stock. None consumes a mapping/pickup report.
    pub fn pot(&self, id: i32, virtual_pot: i32, raw: i32) -> Option<i32> {
        self.finish_stale_toggle();
        // MCU channels 24 and 32 are CV inputs, never hand-moved controls.
        // Keep their native updates out of mapping and return pickup.
        if matches!(id, 24 | 32) {
            return Some(raw);
        }
        let Some(p) = usize::try_from(id).ok().and_then(|i| self.pots.get(i)) else {
            return if self.held() { None } else { Some(raw) };
        };
        let previous = p.raw.swap(raw, Relaxed);
        if self.game.active.load(Acquire) && !(id == 7 && virtual_pot == 7) {
            if id == 21 {
                self.game.slider(raw);
            }
            if raw != previous {
                let generation = self.game.generation.load(Acquire);
                if p.game_generation.swap(generation, Relaxed) != generation {
                    for word in &p.ready {
                        word.store(0, Relaxed);
                    }
                    p.displaced.store(true, Relaxed);
                    if p.pickup.load(Relaxed) == 0 {
                        p.fallback
                            .store(if previous == UNKNOWN { raw } else { previous }, Relaxed);
                    }
                }
                let role = if id == 21 { 21 } else { virtual_pot };
                p.pickup.store(role + 2, Release);
                p.previous_goal.store(self.pickup_goal(p, role), Relaxed);
            }
            return None;
        }
        if self.held.load(Relaxed) && (self.held_button() != PERF || macro_fader(id).is_some()) {
            if raw == previous {
                return None;
            }
            let gesture = self.gesture.load(Relaxed);
            let first = p.gesture.load(Relaxed) != gesture;
            let learning_lfo = matches!(self.held_button(), LFO1 | LFO2);
            if learning_lfo && first {
                let origin = p.learn_origin.load(Relaxed);
                if origin == UNKNOWN {
                    p.learn_origin.store(raw, Relaxed);
                    return None;
                }
                // Accumulate travel from button-down, not adjacent reports:
                // small ADC fluctuations must not turn a tap into mapping.
                if (raw - origin).abs() < 4 {
                    return None;
                }
            }
            if !learning_lfo
                || Control::from_pot(virtual_pot)
                    .and_then(Control::destination)
                    .is_some()
            {
                self.moved.store(true, Relaxed);
            }
            if first {
                p.gesture.store(gesture, Relaxed);
                for word in &p.ready {
                    word.store(0, Relaxed);
                }
                p.displaced.store(true, Relaxed);
                // Unknown functions use the physical position from before this
                // hold. Known functions always use their canonical UI base.
                if p.pickup.load(Relaxed) == 0 {
                    p.fallback
                        .store(if previous == UNKNOWN { raw } else { previous }, Relaxed);
                }
            }
            if first || p.pickup.load(Relaxed) != virtual_pot + 2 {
                let origin = if first && learning_lfo {
                    p.learn_origin.load(Relaxed)
                } else if previous == UNKNOWN {
                    raw
                } else {
                    previous
                };
                p.origin.store(origin, Relaxed);
                p.previous_goal.store(UNKNOWN, Relaxed);
                p.pickup.store(virtual_pot + 2, Release);
            }
            p.previous_goal
                .store(self.pickup_goal(p, virtual_pot), Relaxed);
            let token = self.token.load(Relaxed);
            if token == self.armed_for(self.held_button.load(Relaxed)) && !self.canceled(gesture) {
                self.push(Report {
                    kind: 2,
                    button: self.held_button.load(Relaxed),
                    token,
                    gesture,
                    pot: id,
                    virtual_pot,
                    raw,
                    origin: p.origin.load(Relaxed),
                });
            }
            return None;
        }
        if p.displaced.load(Relaxed) && !p.ready(virtual_pot) {
            if p.pickup.swap(virtual_pot + 2, Release) != virtual_pot + 2 {
                p.previous_goal.store(UNKNOWN, Relaxed);
            }
            if raw != previous {
                self.last_pickup.store(id, Relaxed);
                self.pickup_activity
                    .store(self.pickup_activity.load(Relaxed).wrapping_add(1), Release);
            }
            let goal = self.pickup_goal(p, virtual_pot);
            let old_goal = p.previous_goal.swap(goal, Relaxed);
            let near = (raw - goal).abs() <= 2;
            let crossed = previous != UNKNOWN
                && old_goal == goal
                && (previous - goal).signum() != (raw - goal).signum();
            if goal != UNKNOWN && (near || crossed) {
                p.picked_up(virtual_pot);
                p.pickup.store(0, Release);
                // Crossing enables subsequent reports. Never quantize/write a
                // new base at the moment pickup completes.
            }
            return None;
        }
        p.pickup.store(0, Release);
        Some(raw)
    }
    fn pickup_goal(&self, p: &Pot, virtual_pot: i32) -> i32 {
        Control::from_pot(virtual_pot)
            .map(|t| self.goals[t.0].load(Acquire))
            .filter(|v| *v != UNKNOWN)
            .unwrap_or_else(|| p.fallback.load(Relaxed))
    }
    pub fn active_pickup(&self) -> Option<Pickup> {
        let pot = usize::try_from(self.last_pickup.load(Relaxed))
            .ok()
            .filter(|n| *n < POTS)?;
        self.pickup_for(pot)
    }
    pub fn pickup_for(&self, pot: usize) -> Option<Pickup> {
        let p = self.pots.get(pot)?;
        let v = p.pickup.load(Acquire);
        (v != 0).then(|| Pickup {
            pot,
            virtual_pot: v - 2,
            raw: p.raw.load(Relaxed),
            goal: self.pickup_goal(p, v - 2),
        })
    }
    pub fn pickup_activity(&self) -> u32 {
        self.pickup_activity.load(Acquire)
    }
    pub fn pickup(&self) -> Option<Pickup> {
        if let Some(pot) = usize::try_from(self.last_pickup.load(Relaxed))
            .ok()
            .filter(|n| *n < POTS)
        {
            if let Some(pickup) = self.pickup_for(pot) {
                return Some(pickup);
            }
        }
        (0..POTS).find_map(|pot| self.pickup_for(pot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cv_reports_never_enter_game_return_pickup() {
        let input = Input::default();
        input.game.active.store(true, Release);
        for raw in [400, 420, 390] {
            for id in [24, 32] {
                assert_eq!(input.pot(id, id, raw), Some(raw), "CV remains native");
            }
        }
        input.game.active.store(false, Release);
        assert!(input.pickup().is_none(), "CV is not a displaced knob");
        assert_eq!(input.pot(24, 24, 421), Some(421));
    }
    #[test]
    fn game_direction_buttons_override_the_slider_without_losing_jump() {
        use crate::nes::{A, LEFT, RIGHT};
        let input = Input::default();
        input.game.active.store(true, Release);
        assert_eq!(input.pot(21, 62, 800), None);
        assert_eq!(input.game.mask(), RIGHT);
        assert!(input.button(21, true, false)); // LFO 1 DEST Left.
        assert_eq!(input.game.mask(), LEFT);
        assert!(input.button(26, true, false)); // Bank 4: held A.
        assert_eq!(input.game.mask(), LEFT | A);
        assert_eq!(input.game.mask(), LEFT | A);
        assert!(input.button(21, false, false));
        assert_eq!(input.game.mask(), RIGHT | A); // Slider resumes after release.
        assert_eq!(input.pot(21, 62, 200), None);
        assert!(input.button(22, true, false)); // LFO 2 DEST against Left slider.
        assert_eq!(input.game.mask(), RIGHT | A);
        assert!(input.button(22, false, false));
        assert!(input.button(26, false, false));
        assert_eq!(input.game.mask(), LEFT);
    }
    #[test]
    fn lfo_learn_accumulates_slow_travel_but_jitter_keeps_the_native_tap() {
        for button in [LFO1, LFO2] {
            let input = Input::default();
            input.arm_lfos(1);
            input.pot(8, 8, 500);
            input.button(button, true, false);
            assert_eq!(input.pop().unwrap().kind, 1);
            for raw in [501, 499, 502, 500, 503] {
                assert_eq!(input.pot(8, 8, raw), None);
                assert!(input.pop().is_none());
            }
            input.button(button, false, false);
            assert_eq!(input.take_tap(), Some(button));
            input.pop();
            input.button(button, true, false);
            input.pop();
            for raw in [504, 505, 506] {
                input.pot(8, 8, raw);
            }
            assert!(input.pop().is_none());
            input.pot(8, 8, 507);
            let turn = input.pop().unwrap();
            assert_eq!((turn.kind, turn.origin, turn.raw), (2, 503, 507));
            input.button(button, false, false);
            assert_eq!(
                input.take_tap(),
                None,
                "a genuine learned turn suppresses cycling"
            );
            for shape in [20, 27] {
                assert!(!input.button(shape, true, false));
                assert!(!input.button(shape, false, false));
            }
        }
    }
    #[test]
    fn performance_faders_gate_each_native_role_and_leave_other_knobs_live() {
        for roles in [
            [0, 1, 2, 3],
            [60, 59, 58, 61],
            [70, 69, 68, 71],
            [35, 34, 33, 36],
        ] {
            let input = Input::default();
            input.arm_performance(3);
            for id in 0..4 {
                assert_eq!(input.pot(id, roles[id as usize], 900), Some(900));
            }
            assert!(input.button(PERF, true, false));
            assert_eq!(input.take_tap(), Some(PERF));
            for id in 0..4 {
                assert_eq!(input.pot(id, roles[id as usize], 200), None);
            }
            assert_eq!(input.pot(8, 8, 650), Some(650), "base knobs stay live");
            assert_eq!(
                input.assignment_pot(21, 62),
                62,
                "menu Position retains its role"
            );
            assert!(input.button(PERF, true, false));
            assert_eq!(input.take_tap(), None);
            for id in 0..4 {
                let role = roles[id as usize];
                assert_eq!(input.pot(id, role, 800), None);
                assert_eq!(input.pot(id, role, 900), None);
                assert_eq!(input.pot(id, role, 899), Some(899));
                // A role not picked up yet still cannot jump.
                assert_eq!(input.pot(id, if role == 35 { 36 } else { 35 }, 200), None);
            }
        }
    }
    #[test]
    fn game_input_defers_short_entry_preserves_bases_and_consumes_releases_after_exit() {
        let input = Input::default();
        assert!(input.button(ESCAPE, true, true));
        assert!(input.game.entry.load(Acquire));
        assert!(input.button(ESCAPE, false, true));
        assert_eq!(input.take_tap(), Some(ESCAPE));
        input.goal(0, 400);
        assert_eq!(input.pot(21, 21, 400), Some(400));
        input.game.active.store(true, Release);
        assert_eq!(input.pot(7, 7, 400), Some(400));
        assert_eq!(input.pot(7, 39, 500), None);
        assert_eq!(input.pot(21, 62, 700), None);
        assert_eq!(input.game.mask(), crate::nes::RIGHT);
        assert!(input.button(14, true, false));
        assert_ne!(input.game.commands.load(Acquire) & crate::nes::PAUSE, 0);
        input.game.active.store(false, Release);
        assert!(
            input.button(14, false, false),
            "a captured Play release must not stop native synth playback"
        );
        assert_eq!(input.pot(21, 21, 650), None);
        assert_eq!(input.pot(21, 21, 399), None);
        assert_eq!(input.pot(21, 21, 398), Some(398));
    }
    #[test]
    fn patch_volume_pickup_matches_the_pinned_native_formula_not_master_gain() {
        // Independently recovered: role37 calls cubic(10, calibrated_ADC)*10;
        // bindings expose the gain as percent. This is not Control::knob_value.
        let native = |raw: i32| {
            let adc = (((raw - 6) as f32 * 1023. / 1000.).round()).clamp(0., 1023.);
            1000. * (adc / 1023.).powi(3)
        };
        for base in [1., 12.5, 80., 200., 400.] {
            let control = Control(13);
            let goal = control.pickup_raw(base);
            assert!((native(goal) - base).abs() < 1.5, "{base}% at raw {goal}");
            assert!((control.knob_value(goal) - native(goal)).abs() < 0.0001);
            let input = Input::default();
            input.goal(13, goal);
            input.arm_lfos(4);
            input.pot(14, 37, goal);
            input.button(LFO1, true, false);
            input.pot(14, 37, goal + 30);
            input.button(LFO1, false, true);
            assert_eq!(input.pot(14, 37, goal + 10), None);
            assert_eq!(input.pot(14, 37, goal - 1), None, "crossing writes nothing");
            assert_eq!(input.pot(14, 37, goal - 2), Some(goal - 2));
            assert!((native(goal - 2) - base).abs() < 4.5);
        }
        assert!((Control(13).pickup_raw(80.) - 437).abs() <= 1);
    }
    #[test]
    fn shifted_knob_roles_each_need_pickup_after_release_or_cancel() {
        for canceled in [false, true] {
            let input = Input::default();
            input.arm_lfos(3);
            input.goal(7, 500); // Resonance: FX2 without Shift
            input.goal(13, 400); // Patch volume: same FX2 with Shift
            input.pot(14, 39, 500);
            input.button(LFO1, true, false);
            input.pot(14, 39, 650);
            assert!(!input.button(11, true, false));
            input.pot(14, 37, 700);
            if canceled {
                input.button(ESCAPE, true, true);
            }
            input.button(LFO1, false, true);
            assert_eq!(input.pot(14, 37, 699), None);
            assert_eq!(input.pickup().unwrap().virtual_pot, 37);
            assert_eq!(input.pot(14, 37, 399), None);
            assert_eq!(input.pot(14, 37, 398), Some(398));
            input.button(11, false, true);
            assert_eq!(
                input.pot(14, 39, 397),
                None,
                "Shift release must not bypass Resonance pickup"
            );
            assert_eq!(input.pickup().unwrap().goal, 500);
            assert_eq!(input.pot(14, 39, 501), None);
            assert_eq!(input.pot(14, 39, 502), Some(502));
            assert_eq!(
                input.pot(14, 37, 503),
                Some(503),
                "each role remembers completed pickup"
            );
        }
    }
    #[test]
    fn window_and_volume_pickup_uses_each_native_base_and_does_not_write_at_crossing() {
        for control in [
            Control(9),
            Control(10),
            Control(11),
            Control(12),
            Control(13),
        ] {
            let input = Input::default();
            input.arm_lfos(3);
            let base = if control.0 < 12 { 50. } else { 12.5 };
            let goal = control.pickup_raw(base);
            assert!((control.knob_value(goal) - base).abs() < 0.2);
            input.goal(control.0, goal);
            let physical = control.physical() as i32;
            assert_eq!(input.pot(physical, control.pot(), goal), Some(goal));
            assert!(input.button(LFO2, true, false));
            assert_eq!(input.pot(physical, control.pot(), goal + 80), None);
            assert!(input.button(LFO2, false, false));
            assert_eq!(input.pickup().unwrap().goal, goal);
            assert_eq!(input.pot(physical, control.pot(), goal + 20), None);
            assert_eq!(input.pot(physical, control.pot(), goal - 1), None);
            assert!(input.pickup().is_none());
            assert_eq!(input.pot(physical, control.pot(), goal - 2), Some(goal - 2));
        }
    }
    #[test]
    fn held_turns_and_release_wait_for_the_current_base_without_a_write_at_pickup() {
        let input = Input::default();
        input.arm(7);
        input.goal(2, 400);
        assert_eq!(input.pot(8, 8, 400), Some(400));
        assert!(input.button(PATCH, true, false));
        assert_eq!(input.pot(8, 8, 650), None);
        assert!(input.button(PATCH, true, false));
        let reports: Vec<_> = std::iter::from_fn(|| input.pop()).collect();
        assert_eq!(
            reports.iter().map(|r| r.kind).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert_eq!(
            (reports[1].token, reports[1].origin, reports[1].raw),
            (7, 400, 650)
        );
        assert_eq!(input.pot(8, 8, 640), None);
        input.goal(2, 700); // a MIDI/Select base edit while pickup is pending
        assert_eq!(
            input.pot(8, 8, 645),
            None,
            "moving goal must not count as crossing"
        );
        assert_eq!(
            input.pot(8, 8, 710),
            None,
            "pickup crossing never writes a quantized base"
        );
        assert!(input.pickup().is_none());
        assert_eq!(input.pot(8, 8, 711), Some(711));
    }
    #[test]
    fn shift_navigation_context_cancel_and_unsupported_knob_pickup_are_preserved() {
        let input = Input::default();
        input.arm(11);
        assert!(!input.button(PATCH, true, true));
        assert!(!input.button(PATCH, false, true));
        assert!(!input.held());
        input.pot(4, 4, 300);
        assert!(input.button(PATCH, true, false));
        input.pot(4, 4, 700);
        input.arm(12); // a different macro/preset is now selected
        input.pot(4, 4, 750);
        assert!(!input.button(PATCH, false, true));
        assert!(!input.held(), "context invalidation ends the toggle");
        let reports: Vec<_> = std::iter::from_fn(|| input.pop()).collect();
        assert_eq!(reports.iter().filter(|r| r.kind == 2).count(), 1);
        assert_eq!(input.pot(4, 4, 650), None);
        assert_eq!(input.pot(4, 4, 250), None);
        assert_eq!(input.pot(4, 4, 249), Some(249));
    }
    #[test]
    fn overflow_cancels_the_toggle_and_keeps_return_pickup() {
        let input = Input::default();
        input.arm(1);
        input.button(PATCH, true, false);
        for raw in 0..600 {
            assert_eq!(input.pot(8, 8, raw), None);
        }
        assert!(input.take_overflow().is_some());
        assert!(input.canceled(1));
        assert_eq!(
            input.head.load(Relaxed) - input.tail.load(Relaxed),
            CAPACITY
        );
        assert!(!input.button(PATCH, true, false));
        assert!(!input.held());
        assert!(input.pickup().is_some());
    }
    #[test]
    fn queue_keeps_order_across_threads_and_counter_wrap() {
        let input = std::sync::Arc::new(Input::default());
        input.head.store(u32::MAX - 100, Relaxed);
        input.tail.store(u32::MAX - 100, Relaxed);
        let producer = input.clone();
        let writer = std::thread::spawn(move || {
            for n in 1..=20000 {
                while producer
                    .head
                    .load(Relaxed)
                    .wrapping_sub(producer.tail.load(Acquire))
                    == CAPACITY
                {
                    std::thread::yield_now();
                }
                producer.push(Report {
                    kind: 2,
                    token: n,
                    raw: -(n as i32),
                    ..Report::default()
                });
            }
        });
        for n in 1..=20000 {
            let r = loop {
                if let Some(r) = input.pop() {
                    break r;
                }
                std::thread::yield_now();
            };
            assert_eq!((r.token, r.raw), (n, -(n as i32)));
        }
        writer.join().unwrap();
        assert!(input.take_overflow().is_none());
    }
}
