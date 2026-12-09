//! Contextual controls share the existing MCU gate and serialized App setters.
use super::patch_root::*;
use super::*;
use crate::panel::{Report, MACRO_FADERS, RESONATOR_POTS};
pub(super) const SLIDERS: [i32; 7] = crate::panel::RESONATE_FADERS;
const RESONATE_SETTINGS: [&str; 7] = [
    "rings_structure",
    "rings_brightness",
    "rings_damping",
    "rings_position",
    "rings_note",
    "rings_mix",
    "rings_width",
];
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Binding {
    AudioLevel(u32, u32),
    AudioGain(crate::audio_graph::Port, crate::audio_graph::Port),
    Brightness,
    Envelope(usize),
    Setting(usize),
    Macro(usize),
    Depth(usize, usize),
    MacroLfo(usize, usize),
    Part(usize),
}
#[derive(Default)]
pub(super) struct Context {
    key: String,
    pub token: u32,
    pub bindings: [Option<Binding>; 7],
    pub ready: [bool; 7],
    pub previous: [Option<i32>; 7],
}
impl App {
    fn immediate_section_sliders(&self) -> bool {
        self.resonate_performance_active()
            || (self.in_patch_root()
                && (self.patch_ui.page == FILTERS
                    || self.patch_ui.page == AUDIO_MATRIX
                    || (self.patch_ui.page == RESONATOR && matches!(self.motion_ui.view, 0 | 3))))
    }
    fn numeric_setting(&self, id: &str) -> Option<Binding> {
        let i = self.catalog.iter().position(|s| s.id == id)?;
        matches!(self.catalog[i].kind, Kind::Number { .. }).then_some(Binding::Setting(i))
    }
    pub(super) fn menu_bindings(&self) -> [Option<Binding>; 7] {
        let mut out = [None; 7];
        if self.overlay_active() || self.modal.is_some() || self.nes_active() {
            return out;
        }
        let ids: Vec<&str>;
        // Main's Patch cycle binds the faders as the module's own face does.
        if self.in_patch_root() || self.resonate_performance_active() {
            match self.patch_ui.page {
                RESONATOR => {
                    ids = match self.motion_ui.view {
                        4 => vec![],
                        5 => vec![
                            "",
                            "",
                            "",
                            "",
                            "envelope_attack",
                            "envelope_release",
                            "envelope_sensitivity",
                        ],
                        1 => vec![
                            "motion_tides_rate",
                            "motion_tides_slope",
                            "motion_tides_shape",
                            "motion_tides_smooth",
                            "motion_tides_shift",
                        ],
                        2 => vec![
                            "motion_marbles_rate",
                            "motion_marbles_bias",
                            "motion_marbles_spread",
                            "motion_marbles_steps",
                            "motion_marbles_loop",
                            "motion_marbles_length",
                            "motion_marbles_jitter",
                        ],
                        _ => RESONATE_SETTINGS.to_vec(),
                    };
                }
                AUDIO_MATRIX => {
                    if let Some((source, destination)) = self.audio_cell() {
                        out[0] = Some(Binding::AudioGain(source, destination));
                    } else if let Some((source, destination)) = self.audio_pair() {
                        out[0] = Some(Binding::AudioLevel(source, destination));
                    }
                    return out;
                }
                FILTERS => {
                    ids = self.fx_bindings();
                }
                MACROS => {
                    match self.macros_ui.view {
                        macros_ui::View::Overview => {
                            for m in 0..4 {
                                out[m] = Some(Binding::Macro(m));
                            }
                        }
                        macros_ui::View::Routes(m) => {
                            out[4] = Some(Binding::MacroLfo(m, 2));
                            out[5] = Some(Binding::MacroLfo(m, 3));
                            for row in 0..4 {
                                if self.patch().macros.0[m].routes[row].target.is_some() {
                                    out[row] = Some(Binding::Depth(m, row));
                                }
                            }
                        }
                        macros_ui::View::Lfo(m) => {
                            out[4] = Some(Binding::MacroLfo(m, 2));
                            out[5] = Some(Binding::MacroLfo(m, 3));
                        }
                    }
                    return out;
                }
                SHAPE => {
                    for (n, b) in out.iter_mut().take(4).enumerate() {
                        *b = Some(Binding::Envelope(n));
                    }
                    return out;
                }
                PLAY => ids = vec!["pitch", "patch_volume", "tape_slew", "stealing"],
                TIMING => ids = vec!["grain_mul", "grain_div", "scan_mul", "scan_div"],
                FX => {
                    let mut bindings = self
                        .effect_settings()
                        .into_iter()
                        .skip(1)
                        .map(Binding::Setting)
                        .collect::<Vec<_>>();
                    bindings.extend(
                        ["cutoff", "resonance", "sub_freq", "sub_amp", "sub_balance"]
                            .iter()
                            .filter_map(|id| self.numeric_setting(id)),
                    );
                    for (i, b) in bindings.into_iter().take(7).enumerate() {
                        out[i] = Some(b);
                    }
                    return out;
                }
                VOICES => {
                    // A stopped voice has no level: its fader binds nothing.
                    let level = |n: usize| {
                        if self.voice_level_active(n) {
                            [
                                "voice1_volume",
                                "voice2_volume",
                                "voice3_volume",
                                "voice4_volume",
                            ][n]
                        } else {
                            ""
                        }
                    };
                    ids = vec![level(0), level(1), level(2), level(3), "root", "range"];
                }
                KEYS => {
                    ids = vec![
                        "tuning",
                        "split1",
                        "split2",
                        "zone0_offset",
                        "zone0_scale",
                        "zone1_offset",
                        "zone1_scale",
                    ]
                }
                MATRIX => ids = vec!["cv1_amount", "cv2_amount"],
                _ => {
                    let n = self.patch_ui.page - LFO1 + 1;
                    let names = [
                        format!("lfo{n}_rate"),
                        format!("lfo{n}_amount"),
                        if n == 1 {
                            "crossmod".into()
                        } else {
                            "lfo_delay".into()
                        },
                        format!("lfo{n}_quant"),
                        format!("lfo{n}_max"),
                        format!("lfo{n}_mul"),
                        format!("lfo{n}_div"),
                    ];
                    for (i, id) in names.iter().enumerate() {
                        out[i] = self.numeric_setting(id);
                    }
                    return out;
                }
            }
        } else if self.sample_root_active() && !self.sample_ui.strip {
            ids = if self.sample_ui.page == sample_root::Page::Record {
                vec!["rec_level", "monitor", "sample_size"]
            } else {
                vec!["pitch", "tuning"]
            };
        } else if self.tab == 4 && !self.perf.strip && self.perf.layers.is_empty() {
            if self.perf.page == perf_root::SYSTEM {
                out[0] = Some(Binding::Brightness);
                out[1] = self.numeric_setting("bend");
                out[2] = self.numeric_setting("leds");
            }
            if self.perf.page == perf_root::PARTS && self.get("adsr_mode") == 2. {
                for n in 0..4 {
                    out[n] = Some(Binding::Part(n));
                }
            }
            return out;
        } else {
            return out;
        }
        for (n, id) in ids.iter().enumerate().take(7) {
            out[n] = self.numeric_setting(id);
        }
        out
    }
    pub(super) fn rack_input_context(&mut self) {
        let bindings = self.menu_bindings();
        let motion = self.motion_ui.context.is_some()
            && ((self.patch_ui.page == RESONATOR && self.motion_ui.view != 4)
                || (self.patch_ui.page == super::patch_root::FILTERS
                    && self.motion_ui.armed.is_some()));
        let key = format!(
            "{}:{}:{}:{}:{:?}:{:?}:{:?}:{:?}:{:?}",
            self.performance_slot,
            self.snapshot,
            self.part,
            self.parts[self.part],
            (
                self.assignment_input().held(),
                self.assignment_input().held_button()
            ),
            bindings,
            self.audio_ui.instance,
            (
                self.audio_ui.pair,
                self.audio_ui.armed,
                self.audio_ui.channels,
                self.audio_ui.grab.is_some(),
                self.audio_ui.epoch
            ),
            if motion {
                Some((self.motion_ui.view, self.motion_ui.armed))
            } else {
                None
            }
        );
        if self.rack_ui.input.key != key {
            self.rack_ui.input.key = key;
            self.rack_ui.input.token = self.rack_ui.input.token.wrapping_add(1).max(1);
            self.rack_ui.input.bindings = bindings;
            self.rack_ui.input.ready = [self.immediate_section_sliders(); 7];
            self.rack_ui.input.previous = [None; 7];
        }
        if self.resonate_performance_active() {
            // The performance gesture captures its seven ADCs atomically.
            // Keep these host bindings without a second producer capture mask.
            self.assignment_input().configure_section(0, 0, false, 0);
            return;
        }
        let mut mask = 0_u32;
        for (n, b) in bindings.iter().enumerate() {
            if b.is_some() {
                mask |= 1
                    << if n < 4 {
                        MACRO_FADERS[n]
                    } else {
                        [5, 6, 4][n - 4]
                    };
            }
        }
        if motion {
            for id in RESONATOR_POTS {
                mask |= 1 << id;
            }
        }
        self.assignment_input().configure_section(
            if mask == 0 {
                0
            } else {
                self.rack_ui.input.token
            },
            mask,
            motion,
            if self.immediate_section_sliders() {
                SLIDERS.iter().fold(0, |mask, id| mask | (1 << id))
            } else {
                0
            },
        );
    }
    fn binding_range(&self, b: Binding) -> (f32, f32, f32, f32) {
        match b {
            Binding::AudioLevel(_, _) => (-1., 1., 0.01, self.audio_gain()),
            Binding::AudioGain(source, destination) => {
                (-1., 1., 0.01, self.audio_graph().gain(source, destination))
            }
            Binding::Envelope(n) => (
                0.,
                1.,
                1. / 1023.,
                self.device.as_ref().map_or_else(
                    || self.envelope_fractions()[n],
                    |d| d.native_envelope_fraction(n),
                ),
            ),
            Binding::Brightness => (10., 100., 1., self.appearance.brightness as f32),
            Binding::Setting(i) => {
                let Kind::Number { min, max, step, .. } = self.catalog[i].kind else {
                    unreachable!()
                };
                (min, max, step, self.get(&self.catalog[i].id))
            }
            Binding::Macro(m) => {
                let c = &self.patch().macros.0[m];
                (c.minimum(), 100., 1., c.value)
            }
            Binding::Depth(m, row) => {
                let r = self.patch().macros.0[m].routes[row];
                let Some(target) = r.target else {
                    return (-1., 1., 1., r.amount);
                };
                let (lo, hi, step) = target.range();
                (lo - hi, hi - lo, step, r.amount)
            }
            Binding::MacroLfo(m, f) => {
                let l = self.patch().macros.0[m].lfo;
                if f == 2 {
                    (0.01, 5., 0.01, l.rate)
                } else {
                    (0., 100., 1., l.depth)
                }
            }
            Binding::Part(n) => (0., 100., 1., self.volumes[n]),
        }
    }
    fn binding_fraction(&self, b: Binding, v: f32) -> f32 {
        let (lo, hi, _, _) = self.binding_range(b);
        if lo > 0. && hi / lo >= 999. {
            (v.max(lo) / lo).ln() / (hi / lo).ln()
        } else {
            (v - lo) / (hi - lo)
        }
    }
    pub(super) fn binding_legend(&self, i: usize) -> Option<&'static str> {
        self.rack_ui
            .input
            .bindings
            .iter()
            .position(|b| *b == Some(Binding::Setting(i)))
            .map(|n| ["A", "D", "S", "R", "Sides", "Tilt", "Curve"][n])
    }
    pub(super) fn contextual_report(&mut self, r: Report) {
        let outer = [
            self.performance_slot,
            self.snapshot,
            self.part,
            self.parts[self.part],
        ];
        let held = self.motion_ui.context.is_some()
            && self
                .motion_ui
                .held_capture
                .is_some_and(|(gesture, context)| {
                    r.gesture != 0 && r.gesture == gesture && context == outer
                });
        if r.token != self.rack_ui.input.token && !held {
            return;
        }
        if r.kind == 7 || RESONATOR_POTS.contains(&r.pot) {
            if self.motion_ui.context.is_some() {
                if r.kind == 7
                    && r.raw != 0
                    && matches!(r.pot, crate::panel::LFO1 | crate::panel::LFO2)
                {
                    self.motion_ui.held_capture = Some((r.gesture, outer));
                }
                let mut r = r;
                r.token = self.motion_ui.token;
                self.motion_report(r);
            }
            return;
        }
        if r.kind != 6 {
            return;
        }
        if self.motion_ui.actions.is_some() || self.motion_ui.learn.is_some() {
            return;
        }
        let Some(n) = SLIDERS.iter().position(|id| *id == r.pot) else {
            return;
        };
        let Some(b) = self.rack_ui.input.bindings[n] else {
            return;
        };
        let (lo, hi, step, base) = self.binding_range(b);
        let goal = crate::panel::native_fader_raw(self.binding_fraction(b, base));
        let prev = self.rack_ui.input.previous[n]
            .replace(r.raw)
            .unwrap_or(r.origin);
        if !self.rack_ui.input.ready[n] {
            let near = (r.raw - goal).abs() <= 3;
            let crossed = (prev - goal).signum() != (r.raw - goal).signum();
            if near || crossed {
                self.rack_ui.input.ready[n] = true;
            }
            return; // The crossing report never edits the destination.
        }
        let f = crate::panel::native_fader_fraction(r.raw);
        let next = if lo > 0. && hi / lo >= 999. {
            lo * (hi / lo).powf(f)
        } else {
            lo + (hi - lo) * f
        };
        let value = ((next / step).round() * step).clamp(lo, hi);
        if (value - base).abs() < step * 0.25 {
            return;
        }
        match b {
            Binding::AudioLevel(source, destination) => {
                if self.audio_pair() == Some((source, destination)) {
                    self.audio_set_gain(value);
                }
            }
            Binding::AudioGain(source, destination) => {
                if self.audio_cell() == Some((source, destination)) {
                    self.audio_set_gain(value);
                }
            }
            Binding::Envelope(n) => {
                let value = self.device.as_ref().map_or_else(
                    || {
                        if n == 2 {
                            100. * value
                        } else {
                            10. * value * value
                        }
                    },
                    |d| d.native_envelope_value(n, value),
                );
                let i = self.setting_index(["attack", "decay", "sustain", "release"][n]);
                self.set(i, value);
                self.touched(LiveTarget::Setting(i));
            }
            Binding::Brightness => self.action(Action::Brightness(value as u8)),
            Binding::Setting(i) => {
                if self.sample_root_active() && self.catalog[i].id == "sample_size" {
                    if self.sample_ui.grab.is_none_or(|g| g.index != i) {
                        self.sample_act(sample_root::Field::Setting("sample_size"));
                    }
                    if let Some(g) = &mut self.sample_ui.grab {
                        g.draft = value;
                    }
                } else {
                    self.set(i, value);
                    self.touched(LiveTarget::Setting(i));
                }
            }
            Binding::Macro(m) => {
                let mut bank = self.patch().macros.clone();
                bank.0[m].value = value;
                self.write_macro_bank(bank);
            }
            Binding::Depth(m, row) => {
                let mut bank = self.patch().macros.clone();
                bank.0[m].routes[row].amount = value;
                self.write_macro_bank(bank);
            }
            Binding::MacroLfo(m, f) => {
                let mut bank = self.patch().macros.clone();
                if f == 2 {
                    bank.0[m].lfo.rate = value
                } else {
                    bank.0[m].lfo.depth = value
                };
                self.write_macro_bank(bank);
            }
            Binding::Part(n) => {
                self.perf_field_apply(perf_root::Field::PartLevel(n), value);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::panel_tests::Panel;
    use super::*;
    fn knob(p: &mut Panel, id: i32, raw: i32) {
        p.app.assignment_context();
        assert_eq!(p.app.assignment_input().pot(id, id, raw), None);
        p.app.poll_assignment();
        p.app.render(&mut p.painter);
    }
    #[test]
    fn held_dest_burst_keeps_all_turns_and_release_but_drops_an_outer_contexts_queue() {
        let mut p = Panel::new();
        p.app.open_patch_page(RESONATOR, None);
        p.app.render(&mut p.painter);
        let input = p.app.assignment_input();
        let a = input.raw(11).unwrap();
        let b = input.raw(9).unwrap();
        assert!(input.button(crate::panel::LFO1, true, false));
        assert_eq!(input.pot(11, 11, a + 50), None);
        assert_eq!(input.pot(9, 9, b + 100), None);
        assert!(input.button(crate::panel::LFO1, false, false));
        p.app.poll_assignment();
        assert_eq!(p.app.motion_depth(0, 1), 10.);
        assert_eq!(p.app.motion_depth(0, 2), 20.);
        assert!(
            p.app.motion_ui.armed.is_none()
                && p.app.motion_ui.held.is_none()
                && p.app.motion_ui.route_grab.is_none()
        );
        let before = p.app.shared.clone();
        let input = p.app.assignment_input();
        input.button(crate::panel::LFO2, true, false);
        input.pot(11, 11, 606);
        input.button(crate::panel::LFO2, false, false);
        p.app.action(Action::Nav(0));
        p.app.poll_assignment();
        assert_eq!(
            p.app.shared, before,
            "reports from a departed page cannot land on another context"
        );
        p.app.open_patch_page(RESONATOR, None);
        p.app.render(&mut p.painter);
        p.app
            .assignment_input()
            .button(crate::panel::LFO1, true, false);
        p.app.poll_assignment();
        p.app.assignment_input().pot(11, 11, 656);
        p.app
            .assignment_input()
            .button(crate::panel::LFO1, false, false);
        p.app.action(Action::PartEnable(1));
        p.app.action(Action::Part(1));
        p.app.poll_assignment();
        assert_eq!(
            p.app.shared, before,
            "queued held turns cannot follow a genuine part change"
        );
        assert!(p.app.motion_ui.held.is_none());
    }
    #[test]
    fn cold_resonate_absolute_reports_apply_but_relative_routing_still_needs_a_reference() {
        for view in [0, 3] {
            let mut p = Panel::cold();
            p.app.open_patch_page(RESONATOR, None);
            if view == 3 {
                p.app.enter_motion_view(3);
            }
            p.app.render(&mut p.painter);
            let initial = p.app.shared.clone();
            assert_eq!(p.app.assignment_input().raw(2), None);
            p.app.assignment_context();
            p.app.poll_assignment();
            assert_eq!(
                p.app.shared, initial,
                "configuration/entry performs no setter"
            );
            knob(&mut p, 2, 6);
            assert_eq!(
                p.app.get("rings_structure"),
                100.,
                "unknown-origin first absolute report is a direct edit"
            );
            assert_eq!(
                p.app.get("attack"),
                0.3,
                "captured absolute report never also reaches native ADSR"
            );
        }
        let input = crate::panel::Input::default();
        input.configure_section(1, (1 << 2) | (1 << 11), true, 1 << 2);
        assert!(input.pop().is_none());
        assert_eq!(input.pot(11, 11, 600), None);
        assert!(
            input.pop().is_none(),
            "cold relative knob report stays reference-only"
        );
        input.pot(11, 11, 610);
        let report = input.pop().unwrap();
        assert_eq!((report.kind, report.origin, report.raw), (6, 600, 610));
    }
    #[test]
    fn contextual_faders_pick_up_each_page_and_perf_has_direct_priority() {
        let mut p = Panel::new();
        let native = p.app.get("attack");
        p.app.assignment_input().pot(2, 2, 906); // physical positions before page entry
        p.app.assignment_input().pot(5, 5, 900);
        p.app.open_patch_page(RESONATOR, None);
        p.app.action(Action::PatchItem(Item::MotionView(0)));
        p.app.render(&mut p.painter);
        let base = p.app.get("rings_structure");
        assert_eq!(base, 35., "entry alone does not write");
        knob(&mut p, 2, 106);
        assert_eq!(
            p.app.get("rings_structure"),
            90.,
            "displaced first report takes over immediately"
        );
        knob(&mut p, 2, 706);
        assert_eq!(p.app.get("rings_structure"), 31.);
        assert_eq!(p.app.get("attack"), native);
        let before = p.app.get("sides");
        knob(&mut p, 5, 513);
        assert_eq!(p.app.get("rings_note"), 60.);
        assert_eq!(p.app.get("sides"), before);
        p.app.assignment_key(Keycode::G, true, false, Mod::NOMOD);
        knob(&mut p, 2, 6);
        assert_eq!(p.app.patch().macros.0[0].value, 100.);
        assert_eq!(p.app.get("rings_structure"), 31.);
        p.app.assignment_key(Keycode::G, true, false, Mod::NOMOD);
        knob(&mut p, 2, 806);
        assert_eq!(
            p.app.get("rings_structure"),
            21.,
            "return to Resonate retains direct slider takeover"
        );
        p.app.action(Action::Nav(0));
        p.app.assignment_context();
        let pickup = p.app.assignment_input().pickup_for(2).unwrap();
        assert_ne!(
            pickup.goal, 900,
            "return uses the native base, not the pre-menu position"
        );
        assert_eq!(p.app.assignment_input().pot(2, 2, pickup.goal), None);
        assert_eq!(
            p.app.assignment_input().pot(2, 2, pickup.goal + 1),
            Some(pickup.goal + 1)
        );
    }
    #[test]
    fn shape_envelope_faders_do_not_change_the_saved_voice_slider_mode() {
        let mut p = Panel::new();
        let i = p.app.setting_index("adsr_mode");
        p.app.set(i, 1.);
        let volume = p.app.get("voice1_volume");
        p.app.open_patch_page(SHAPE, None);
        p.app.render(&mut p.painter);
        let before = p.app.get("attack");
        knob(&mut p, 2, 506);
        knob(&mut p, 2, 1006);
        knob(&mut p, 2, 6);
        knob(&mut p, 2, 512);
        assert_ne!(p.app.get("attack"), before);
        assert_eq!(p.app.get("voice1_volume"), volume);
        assert_eq!(p.app.get("adsr_mode"), 1.);
        assert_eq!(
            p.app
                .target_zero(LiveTarget::Setting(p.app.setting_index("tilt"))),
            Some(0.5)
        );
    }
    #[test]
    fn each_rack_focus_item_has_a_drawn_target_and_back_returns_to_rack() {
        let mut p = Panel::new();
        p.app.open_patch_page(RESONATOR, None);
        for view in [3, 0, 1, 2] {
            if p.app.motion_ui.view != 3 {
                p.app.action(Action::PatchItem(Item::MotionView(3)));
            }
            if view != 3 {
                p.app.action(Action::PatchItem(Item::MotionView(view)));
            }
            let items: Vec<_> = p
                .app
                .page_items(RESONATOR)
                .into_iter()
                .filter(|item| !App::bar_item(*item))
                .collect();
            p.app.set_page_focus(items[0]);
            for item in items {
                assert_eq!(p.app.patch_active(), item);
                p.app.render(&mut p.painter);
                assert!(
                    p.app.hits.iter().any(|h| h.a == Action::PatchItem(item)
                        && h.r.2 > 0
                        && h.r.3 > 0
                        && h.r.1 < 424),
                    "missing target for {view}:{item:?}"
                );
                p.app.patch_turn(1);
            }
        }
        p.app.action(Action::PatchItem(Item::MotionView(3)));
        assert_eq!(p.app.motion_ui.view, 3);
        assert!(p.app.motion_ui.armed.is_none());
    }
    #[test]
    fn native_adc_examples_and_virtual_fader_pickup_are_independent() {
        use crate::panel::{native_fader_fraction, native_fader_raw, Control, Input};
        assert_eq!(native_fader_fraction(6), 1.);
        assert_eq!(native_fader_fraction(1019), 0.);
        assert_eq!(
            native_fader_fraction(513),
            511. * f32::from_bits(0x3a802008)
        );
        assert!(native_fader_fraction(1006) > 0.01);
        assert_eq!(native_fader_raw(0.5), 513);
        for n in 9..12 {
            assert_eq!(Control(n).pickup_raw(50.), 513);
        }
        let input = Input::default();
        input.goal(14, 513);
        input.goal(18, 800);
        input.configure_section(1, 1 << 2, false, 0);
        input.pot(2, 2, 900);
        input.pot(2, 2, 700);
        input.configure_section(0, 0, false, 0);
        assert_eq!(input.pot(2, 2, 513), None);
        assert_eq!(input.pot(2, 2, 512), Some(512));
        assert_eq!(
            input.pot(2, 33, 600),
            None,
            "native envelope pickup cannot release Shift's pitch function"
        );
        assert_eq!(input.pot(2, 33, 800), None);
        assert_eq!(input.pot(2, 33, 801), Some(801));
        assert_eq!(input.pot(2, 2, 514), Some(514));
    }
    #[test]
    fn native_lfo_ratios_use_absolute_tilt_curve_pickup_without_touching_native_sliders() {
        let mut p = Panel::new();
        for page in [LFO1, LFO1 + 1] {
            p.app.open_patch_page(page, None);
            p.app.render(&mut p.painter);
            let n = page - LFO1 + 1;
            for (physical, suffix) in [(6, "mul"), (4, "div")] {
                let id = format!("lfo{n}_{suffix}");
                let index = p.app.setting_index(&id);
                assert_eq!(
                    p.app.rack_ui.input.bindings[if physical == 6 { 5 } else { 6 }],
                    Some(Binding::Setting(index))
                );
                let before = p.app.get(&id);
                let native = [p.app.get("tilt"), p.app.get("curve")];
                for raw in [506, 700, 1019] {
                    knob(&mut p, physical, raw);
                    assert_eq!(p.app.get(&id), before);
                }
                knob(&mut p, physical, 513);
                assert_eq!(p.app.get(&id), 8., "native q511/1023 gives round(1+15q)=8");
                assert_eq!([p.app.get("tilt"), p.app.get("curve")], native);
            }
            assert_eq!(
                p.app.rack_ui.input.bindings[2].is_some(),
                page == LFO1,
                "LFO2 Delay sync is a choice: its S fader stays native"
            );
            p.app.action(Action::Nav(0));
            p.app.render(&mut p.painter);
            assert!(p.app.rack_ui.input.bindings.iter().all(Option::is_none));
        }
    }
    #[test]
    fn all_three_additional_sliders_pick_up_absolute_values_and_preserve_native_return() {
        for (physical, id, before, expected) in [
            (5, "rings_note", 48., 60.),
            (6, "rings_mix", 35., 50.),
            (4, "rings_width", 0., 50.),
        ] {
            let mut p = Panel::new();
            p.app.assignment_input().pot(physical, physical, 100);
            p.app.open_patch_page(RESONATOR, None);
            p.app.action(Action::PatchItem(Item::MotionView(0)));
            p.app.render(&mut p.painter);
            assert_eq!(p.app.get(id), before);
            knob(&mut p, physical, 513);
            // Independent pinned ADC example: raw513 -> q511/1023.
            // Pitch: round((24+72*q)*10)/10=60; percentage: round(100*q)=50.
            assert_eq!(p.app.get(id), expected);
            assert_eq!(
                [p.app.get("sides"), p.app.get("tilt"), p.app.get("curve")],
                [50.; 3]
            );
            p.app.action(Action::Nav(0));
            p.app.assignment_context();
            let pickup = p
                .app
                .assignment_input()
                .pickup_for(physical as usize)
                .unwrap();
            assert_eq!(pickup.goal, 513, "native50% uses the physical ADC law");
            assert_eq!(p.app.assignment_input().pot(physical, physical, 513), None);
            assert_eq!(
                p.app.assignment_input().pot(physical, physical, 512),
                Some(512)
            );
        }
    }
}
