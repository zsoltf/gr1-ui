//! Main's Patch steps through the enabled modules that play: each press
//! shows the next one's face with its seven fader bindings, and the press
//! after the last returns to Main. It uses the same capture owner as Perf;
//! Shared remains the only sound owner.
use super::patch_menu::Plug;
use super::*;
use crate::panel::{Report, RESONATE_PERFORMANCE};

#[derive(Default)]
pub(super) struct Ui {
    eligible: bool,
    token: u32,
    gesture: Option<u32>,
    /// The module whose face Main shows while Patch has the faders.
    pub module: Option<Plug>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::panel_tests::Panel;
    use crate::panel::{PATCH, PERF, RESONATE_FADERS};

    /// Main with Resonate playing: Patch opens its panel only then.
    fn start() -> Panel {
        let mut p = Panel::new();
        let on = p.app.setting_index("rings_enabled");
        p.app.set(on, 1.);
        // As saved in the working performance.
        let slot = p.app.performance_slot;
        p.app.performance_shared[slot] = p.app.shared.clone();
        p.app.action(Action::Nav(0));
        p.app.assignment_context();
        p
    }
    #[test]
    fn patch_keeps_its_stock_role_while_resonate_does_not_play() {
        let mut p = Panel::new();
        p.app.action(Action::Nav(0));
        p.app.assignment_context();
        assert!(p.app.main_cycle_modules().is_empty(), "no module plays");
        assert!(
            !p.app.assignment_input().button(PATCH, true, false),
            "Patch is not captured: no empty Resonate panel"
        );
        p.app.poll_assignment();
        assert!(!p.app.resonate_performance_active());
        // Original: the stock path, every Phoenix module off.
        let mut p = start();
        let shared = p.app.shared.clone();
        let original = crate::effect_chain::factories(&shared)
            .into_iter()
            .find(|e| e.id == "factory-original")
            .unwrap();
        p.app.write_shared(original.apply(&shared).unwrap());
        p.app.assignment_context();
        assert!(!p.app.assignment_input().button(PATCH, true, false));
        assert!(!p.app.resonate_performance_active());
    }
    fn patch(p: &mut Panel) {
        assert!(p.app.assignment_input().button(PATCH, true, false));
        p.app.poll_assignment();
    }
    #[test]
    fn patch_steps_through_every_enabled_module_then_returns_to_main() {
        let mut p = start();
        for id in ["motion_tides_enabled", "post_reverb_enabled"] {
            let i = p.app.setting_index(id);
            p.app.set(i, 1.);
        }
        p.app.assignment_context();
        let list = p.app.main_cycle_modules();
        assert_eq!(list, vec![Plug::Resonate(1), Plug::Drift, Plug::Space]);
        let shared = p.app.shared.clone();
        for plug in &list {
            patch(&mut p);
            assert!(p.app.resonate_performance_active(), "{plug:?}");
            assert_eq!(p.app.main_face.resonate.module, Some(*plug));
            assert_eq!(p.app.current_plug(), Some(*plug), "its face's bindings");
            assert_eq!(p.app.tab, 0, "still Main");
        }
        assert_eq!(p.app.shared, shared, "stepping alone changes no sound");
        patch(&mut p);
        assert!(!p.app.resonate_performance_active(), "after the last: Main");
        assert_eq!(p.app.main_face.resonate.module, None);
    }
    #[test]
    fn main_cycle_binds_each_face_and_its_own_instance() {
        let mut p = start();
        let drift = p.app.setting_index("motion_tides_enabled");
        p.app.set(drift, 1.);
        p.app.assignment_context();
        patch(&mut p);
        patch(&mut p);
        assert_eq!(p.app.main_face.resonate.module, Some(Plug::Drift));
        let rate = p.app.setting_index("motion_tides_rate");
        assert_eq!(
            p.app.rack_ui.input.bindings[0],
            Some(super::super::rack_input::Binding::Setting(rate))
        );
    }
    #[test]
    fn patch_owns_all_seven_first_movements_and_keeps_native_sound_on_return() {
        let mut p = start();
        let original = p.app.shared.clone();
        let native = p.app.patch().values.clone();
        let params = p.app.patch().params;
        patch(&mut p);
        assert!(p.app.resonate_performance_active());
        assert_eq!(p.app.shared, original, "entry alone changes no sound");
        let ids = [
            "rings_structure",
            "rings_brightness",
            "rings_damping",
            "rings_position",
            "rings_note",
            "rings_mix",
            "rings_width",
        ];
        for (n, physical) in RESONATE_FADERS.into_iter().enumerate() {
            let before = ids.map(|id| p.app.get(id));
            let role = if n < 4 { 33 + n as i32 } else { physical };
            assert_eq!(
                p.app
                    .assignment_input()
                    .pot(physical, role, 700 - n as i32 * 40),
                None
            );
            p.app.poll_assignment();
            let after = ids.map(|id| p.app.get(id));
            assert_ne!(after[n], before[n], "first movement of {}", ids[n]);
            for i in 0..7 {
                if i != n {
                    assert_eq!(after[i], before[i]);
                }
            }
        }
        assert_eq!(p.app.patch().values, native);
        assert_eq!(p.app.patch().params, params);
        patch(&mut p);
        assert!(!p.app.resonate_performance_active());
        assert_eq!(
            p.app.assignment_input().pot(2, 33, 700),
            None,
            "displaced A waits for native pickup"
        );
        let goal = p.app.assignment_input().pickup().unwrap().goal;
        assert_ne!(goal, 700);
        assert_eq!(p.app.assignment_input().pot(2, 33, goal), None);
        assert_eq!(
            p.app.assignment_input().pot(2, 33, goal + 1),
            Some(goal + 1)
        );
    }
    #[test]
    fn patch_and_perf_switch_capture_before_the_next_adc_and_never_share_faders() {
        let mut p = start();
        assert!(p.app.assignment_input().button(PATCH, true, false));
        assert_eq!(p.app.assignment_input().held_button(), RESONATE_PERFORMANCE);
        assert_eq!(p.app.assignment_input().pot(2, 33, 700), None);
        p.app.poll_assignment();
        let rings = p.app.shared.sound;
        assert!(p.app.assignment_input().button(PERF, true, false));
        assert_eq!(p.app.assignment_input().held_button(), PERF);
        assert_eq!(p.app.assignment_input().pot(2, 33, 500), None);
        assert_eq!(
            p.app.assignment_input().pot(5, 5, 600),
            Some(600),
            "Perf leaves an untouched non-macro slider native"
        );
        p.app.poll_assignment();
        assert!(!p.app.resonate_performance_active());
        assert_eq!(p.app.shared.sound, rings);
        assert!(p.app.assignment_input().button(PATCH, true, false));
        assert_eq!(p.app.assignment_input().held_button(), RESONATE_PERFORMANCE);
        assert_eq!(p.app.assignment_input().pot(1, 34, 600), None);
        p.app.poll_assignment();
        assert!(p.app.resonate_performance_active());
    }
    #[test]
    fn main_waveforms_stay_visible_and_each_exit_stops_resonate_capture() {
        for theme in [Theme::Dark, Theme::White] {
            for brightness in [50, 100] {
                let mut p = start();
                p.app.appearance.theme = theme;
                p.app.appearance.brightness = brightness;
                p.app.enabled = [true; 4];
                p.events(&[]);
                let waves = p.painter.save(Rect(0, 0, 544, 424));
                let before = p.painter.save(Rect(550, 0, 244, 330));
                let header = p.painter.save(Rect(550, 0, 244, 20));
                patch(&mut p);
                p.events(&[]);
                assert_eq!(
                    waves,
                    p.painter.save(Rect(0, 0, 544, 424)),
                    "entry keeps all four waves"
                );
                assert_ne!(
                    before,
                    p.painter.save(Rect(550, 0, 244, 330)),
                    "right column shows Rings"
                );
                assert_eq!(
                    p.app
                        .hits
                        .iter()
                        .filter(|h| h.a == Action::Op("resonate"))
                        .count(),
                    7
                );
                for id in [14, 15] {
                    // raw Play/Stop stay native without ending mode
                    assert!(!p.app.assignment_input().button(id, true, false));
                    p.app.poll_assignment();
                    assert!(p.app.resonate_performance_active());
                }
                assert_eq!(
                    p.app.assignment_input().pot(8, 8, 600),
                    Some(600),
                    "ordinary native knob is live"
                );
                assert!(p.app.assignment_escape());
                assert!(
                    !p.app.assignment_input().held(),
                    "UI cancellation also releases raw capture"
                );
                p.app.poll_assignment();
                assert_eq!(
                    p.app.assignment_input().pot(5, 5, 600),
                    Some(600),
                    "untouched native slider stays live"
                );
                p.events(&[]);
                assert_eq!(
                    header,
                    p.painter.save(Rect(550, 0, 244, 20)),
                    "normal panel header restores"
                );
                assert!(!p.app.hits.iter().any(|h| h.a == Action::Op("resonate")));
                assert!(p.app.hits.iter().any(|h| h.a == Action::Op("grain_window")));
            }
        }
        for exit in 0..3 {
            let mut p = start();
            patch(&mut p);
            match exit {
                0 => p.app.open_browser(overlay::DataKind::Patch),
                1 => {
                    let i = p.app.setting_index("sampling");
                    p.app.set(i, 1.);
                }
                _ => p.app.recording = Some(p.app.parts[p.app.part]),
            }
            p.app.assignment_context();
            assert!(!p.app.resonate_performance_active());
            assert!(
                !p.app.assignment_input().held(),
                "overlay/recording invalidates raw owner"
            );
            let sound = p.app.shared.sound;
            p.app.assignment_input().pot(2, 33, 700);
            p.app.poll_assignment();
            assert_eq!(
                p.app.shared.sound, sound,
                "stale movement cannot edit Rings"
            );
        }
    }
    #[test]
    fn dense_resonate_routes_stay_inside_the_main_control_column() {
        let mut p = start();
        p.app.enabled = [true; 4];
        p.app.demo_clock = Some(0.);
        for source in 0..8 {
            p.app.shared.motion.set_depth(2, source, -100.).unwrap();
        }
        p.events(&[]);
        let waves = p.painter.save(Rect(0, 0, 544, 424));
        patch(&mut p);
        p.events(&[]);
        assert!(
            waves == p.painter.save(Rect(0, 0, 544, 424)),
            "eight depth arcs must not paint over the waveform"
        );
    }
    #[test]
    fn main_patch_mode_preserves_the_lit_load_save_type() {
        for kind in [
            overlay::DataKind::Sample,
            overlay::DataKind::Patch,
            overlay::DataKind::Perf,
        ] {
            let value = match kind {
                overlay::DataKind::Sample => 0,
                overlay::DataKind::Patch => 1,
                overlay::DataKind::Perf => 2,
            };
            for event in [(1, value), (2, 1)] {
                let mut p = start();
                p.app.files_ui.lit = kind;
                patch(&mut p);
                assert_eq!(
                    p.app.files_ui.lit, kind,
                    "consumed mode button leaves the native type LED alone"
                );
                p.events(&[event]);
                match p.app.files_ui.layers.last() {
                    Some(overlay::Layer::Browser(b)) => assert_eq!(b.kind, kind),
                    Some(overlay::Layer::Save(s)) => assert_eq!(s.kind, kind),
                    _ => panic!("Load/Save opens the existing overlay"),
                }
                assert!(!p.app.resonate_performance_active());
                assert!(!p.app.assignment_input().held());
            }
        }
    }
    #[test]
    fn part_changes_keep_shared_control_and_escape_or_menu_restores_main_roles() {
        let mut p = start();
        patch(&mut p);
        let shared = p.app.shared.clone();
        p.app.action(Action::Part(1));
        assert!(p.app.resonate_performance_active());
        assert_eq!(p.app.shared, shared);
        assert!(!p
            .app
            .assignment_input()
            .button(crate::panel::ESCAPE, true, false));
        p.app.poll_assignment();
        p.events(&[(14, 0)]);
        assert_eq!(p.app.tab, 0);
        assert!(!p.app.resonate_performance_active());
        patch(&mut p);
        p.app.shift = true;
        assert!(!p.app.assignment_input().button(PATCH, true, true));
        p.app.poll_assignment();
        p.events(&[(13, 0)]);
        assert!(p.app.in_patch_root() && p.app.patch_ui.on_strip);
        assert!(!p.app.resonate_performance_active());
        assert_eq!(p.app.shared, shared);
    }
}
impl App {
    /// The modules Patch on Main steps through: every enabled module the
    /// routing plays, in the Modules bar's order.
    pub(super) fn main_cycle_modules(&self) -> Vec<Plug> {
        self.plugins()
            .into_iter()
            .filter(|plug| self.plug_enabled(*plug))
            .collect()
    }
    fn plug_enabled(&self, plug: Plug) -> bool {
        match plug {
            Plug::Drift => self.get("motion_tides_enabled") > 0.,
            Plug::Scatter => self.get("motion_marbles_enabled") > 0.,
            Plug::Envelope => self.shared.motion.envelope.enabled,
            _ => plug.nodes().iter().any(|n| self.node_plays(*n)),
        }
    }
    /// The module after the one shown, if Patch should advance to it.
    fn main_cycle_next(&self) -> Option<Plug> {
        let list = self.main_cycle_modules();
        match self.main_face.resonate.module {
            Some(m) => list
                .iter()
                .position(|q| *q == m)
                .and_then(|i| list.get(i + 1).copied()),
            None => list.first().copied(),
        }
    }
    fn main_cycle_show(&mut self, plug: Plug) {
        self.main_face.resonate.module = Some(plug);
        self.show_face(plug);
        let more = self.main_cycle_next().is_some();
        self.assignment_input().set_resonate_cycle(more);
        self.navigation_dirty = true;
        self.rack_input_context();
    }
    pub(super) fn resonate_performance_context(&mut self) {
        // Patch opens the module cycle only while a module plays; otherwise
        // it keeps its stock role.
        let eligible = self.tab == 0
            && self.modal.is_none()
            && !self.overlay_active()
            && !self.nes_active()
            && self.recording.is_none()
            && self.get("sampling") == 0.
            && !self.main_cycle_modules().is_empty();
        let ui = &mut self.main_face.resonate;
        if ui.eligible != eligible {
            ui.eligible = eligible;
            ui.token = ui.token.wrapping_add(1).max(1);
            ui.gesture = None;
            ui.module = None;
        }
        let token = if eligible { ui.token } else { 0 };
        self.assignment_input().arm_resonate_performance(token);
        let more = eligible
            && self.main_face.resonate.gesture.is_some()
            && self.main_cycle_next().is_some();
        self.assignment_input().set_resonate_cycle(more);
    }
    pub(super) fn resonate_performance_active(&self) -> bool {
        self.main_face.resonate.eligible
            && self.main_face.resonate.gesture.is_some()
            && self.assignment_input().held()
            && self.assignment_input().held_button() == RESONATE_PERFORMANCE
    }
    pub(super) fn cancel_resonate_performance(&mut self) -> bool {
        if !self.resonate_performance_active() {
            return false;
        }
        self.assignment_input().cancel();
        self.main_face.resonate.gesture = None;
        self.rack_input_context();
        true
    }
    pub(super) fn resonate_performance_report(&mut self, r: Report) {
        let ui = &self.main_face.resonate;
        if !ui.eligible || r.token != ui.token {
            return;
        }
        match r.kind {
            1 => {
                self.live = None;
                self.main_face.resonate.gesture = Some(r.gesture);
                self.main_face.resonate.module = None;
                match self.main_cycle_next() {
                    Some(first) => self.main_cycle_show(first),
                    None => {
                        self.cancel_resonate_performance();
                    }
                }
            }
            8 if self.main_face.resonate.gesture == Some(r.gesture) => match self.main_cycle_next()
            {
                Some(next) => self.main_cycle_show(next),
                None => {
                    self.cancel_resonate_performance();
                    self.main_face.resonate.module = None;
                }
            },
            2 if self.main_face.resonate.gesture == Some(r.gesture)
                && !self.assignment_input().canceled(r.gesture) =>
            {
                let mut slider = r;
                slider.kind = 6;
                slider.button = crate::panel::RESONATOR;
                slider.token = self.rack_ui.input.token;
                self.contextual_report(slider);
            }
            3 | 4 => {
                self.main_face.resonate.gesture = None;
                self.main_face.resonate.module = None;
                self.assignment_input().set_resonate_cycle(false);
                self.navigation_dirty = true;
                if r.kind == 4 && r.pot == crate::panel::ESCAPE {
                    self.expect_assignment_escape();
                }
            }
            _ => {}
        }
    }
}
