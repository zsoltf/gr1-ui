//! Perf + the A/D/S/R sliders perform the existing four manual macro values.
//! The MCU gate protects native fader roles; macro values follow faders directly.
use super::*;
use crate::panel::{macro_fader, macro_value, MACRO_FADERS};

#[derive(Default)]
pub(super) struct Performance {
    context: Option<Context>,
    token: u32,
    pub(super) session: Option<PerformanceSession>,
    demo_fader: usize,
}
pub(super) struct PerformanceSession {
    gesture: u32,
}
impl App {
    pub(super) fn performance_context(&mut self) {
        let context = (self.enabled[self.part]
            && self.modal.is_none()
            && !self.overlay_active()
            && !self.nes_active())
        .then_some(Context {
            performance: self.performance_slot,
            multi: self.snapshot,
            part: self.part,
            slot: self.parts[self.part],
            source: 0,
        });
        let performance = &mut self.macros_ui.assignment.performance;
        if performance.context != context {
            performance.context = context;
            performance.session = None;
            performance.token = performance.token.wrapping_add(1).max(1);
        }
        self.assignment_input()
            .arm_performance(if context.is_some() {
                self.macros_ui.assignment.performance.token
            } else {
                0
            });
    }
    pub(super) fn performance_invalidate(&mut self) {
        self.assignment_input().arm_performance(0);
        let p = &mut self.macros_ui.assignment.performance;
        p.context = None;
        p.session = None;
        p.token = p.token.wrapping_add(1).max(1);
    }
    pub(super) fn performance_report(&mut self, r: Report) {
        let performance = &self.macros_ui.assignment.performance;
        if performance.context.is_none() || r.token != performance.token {
            return;
        }
        match r.kind {
            1 => {
                // Commit an open manual-value grab before physical control takes over.
                if self.in_patch_root() {
                    self.patch_keep();
                } else {
                    self.live = None;
                }
                self.macros_ui.assignment.performance.session =
                    Some(PerformanceSession { gesture: r.gesture });
            }
            2 if !self.assignment_input().canceled(r.gesture) => {
                let Some(m) = macro_fader(r.pot) else { return };
                let Some(s) = &self.macros_ui.assignment.performance.session else {
                    return;
                };
                if s.gesture != r.gesture {
                    return;
                }
                let next = macro_value(r.raw);
                let mut bank = self.assignment_bank().clone();
                bank.0[m].value = bank.0[m].fader_value(next);
                self.assignment_write(bank);
            }
            3 | 4 => {
                self.macros_ui.assignment.performance.session = None;
                if r.kind == 4 && r.pot == ESCAPE {
                    self.macros_ui.assignment.consume_escape += 1;
                }
            }
            _ => {}
        }
    }
    /// Replaces the status bar so every part remains visible above y=424.
    pub(in crate::app) fn draw_performance_strip(&self, p: &mut Painter) -> bool {
        let Some(_) = self
            .macros_ui
            .assignment
            .performance
            .session
            .as_ref()
            .filter(|_| {
                self.assignment_input().held() && self.assignment_input().held_button() == PERF
            })
        else {
            return false;
        };
        p.rect(Rect(0, 424, 800, 56), WELL);
        p.rect(Rect(0, 424, 800, 1), AMBER);
        let seconds = self.macro_seconds();
        for m in 0..4 {
            let x = 12 + m as i32 * 200;
            let control = &self.patch().macros.0[m];
            let color = MACRO_COLORS[m];
            let targets: Vec<_> = control.routes.iter().filter_map(|r| r.target).collect();
            if targets.is_empty() {
                p.text_in(Face::Bold, x, 428, 18, "No targets", INK2);
            } else {
                for (i, target) in targets.iter().enumerate() {
                    let columns = targets.len() > 2;
                    let tx = x + if columns { (i % 2) as i32 * 88 } else { 0 };
                    let ty = 427 + if columns { i / 2 } else { i } as i32 * 18;
                    p.fit_in(
                        if columns { Face::Condensed } else { Face::Bold },
                        tx,
                        ty,
                        if columns { 16 } else { 18 },
                        if columns { 84 } else { 174 },
                        target.name(),
                        INK,
                    );
                }
            }
            p.text_in(Face::Bold, x, 461, 14, ["A", "D", "S", "R"][m], color);
            p.text_right(
                Face::Bold,
                x + 174,
                459,
                18,
                &control.percent(control.value),
                INK,
            );
            let rail = Rect(x + 22, 470, 76, 3);
            let output = control.output(seconds, self.parts[self.part] * 4 + m);
            if control.bipolar {
                super::super::components::draw_bipolar(p, rail, output / 100., color);
            } else {
                p.rect(rail, OUTLINE);
                p.rect(
                    Rect(
                        rail.0,
                        rail.1,
                        (rail.2 as f32 * output / 100.).round() as i32,
                        rail.3,
                    ),
                    color,
                );
            }
            p.rect(
                Rect(
                    rail.0 + (rail.2 as f32 * control.fraction(control.value)).round() as i32 - 1,
                    rail.1 - 3,
                    2,
                    9,
                ),
                INK,
            );
        }
        true
    }
    /// Desktop G sends the same press-only Perf reports as the MCU.
    /// 1..4 selects a slider; Up/Down moves it. Shift+Up/Down tests return pickup.
    pub(super) fn performance_key(&mut self, key: Keycode, down: bool, repeat: bool) -> bool {
        if key == Keycode::G {
            if !down || repeat {
                return true;
            }
            if self.macros_ui.assignment.demo_key.is_none()
                && self.assignment_input().button(PERF, true, self.shift)
            {
                if self.assignment_input().take_tap() == Some(PERF) {
                    self.handle_panel_event(&crate::device::native::PanelEvent {
                        action: 35,
                        value: 0,
                        text: None,
                    });
                }
                self.poll_assignment();
                return true;
            }
            return false;
        }
        let held = self.assignment_input().held() && self.assignment_input().held_button() == PERF;
        if !down {
            return false;
        }
        if held && key == Keycode::Escape {
            self.assignment_escape();
            return true;
        }
        if held {
            let m = match key {
                Keycode::Num1 => Some(0),
                Keycode::Num2 => Some(1),
                Keycode::Num3 => Some(2),
                Keycode::Num4 => Some(3),
                _ => None,
            };
            if let Some(m) = m {
                self.macros_ui.assignment.performance.demo_fader = m;
                return true;
            }
        }
        if (held || self.shift) && matches!(key, Keycode::Up | Keycode::Down) {
            let m = self.macros_ui.assignment.performance.demo_fader;
            let physical = MACRO_FADERS[m] as usize;
            let raw = (self.macros_ui.assignment.demo_raw[physical]
                + if key == Keycode::Up { -25 } else { 25 })
            .clamp(6, 1006);
            self.macros_ui.assignment.demo_raw[physical] = raw;
            // Ordinary handler is deliberately only a desktop substitute.
            self.assignment_input()
                .pot(physical as i32, physical as i32, raw);
            self.poll_assignment();
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::panel_tests::Panel;
    use super::*;
    fn app() -> Panel {
        let mut p = Panel::new();
        p.app.show_macro_preview();
        for id in MACRO_FADERS {
            assert_eq!(p.app.assignment_input().pot(id, id, 900), Some(900));
        }
        p.app.assignment_context();
        p
    }
    fn begin(p: &mut Panel) {
        assert!(p.app.assignment_input().button(PERF, true, false));
        if p.app.assignment_input().take_tap() == Some(PERF) {
            p.events(&[(35, 0)]);
        }
        p.app.poll_assignment();
    }
    fn turn(p: &mut Panel, m: usize, raw: i32) {
        let id = MACRO_FADERS[m];
        assert_eq!(p.app.assignment_input().pot(id, id, raw), None);
        p.app.poll_assignment();
    }
    fn end(p: &mut Panel) {
        assert!(p.app.assignment_input().button(PERF, true, false));
        p.app.poll_assignment();
    }
    #[test]
    fn bipolar_faders_have_a_neutral_center_and_keep_native_bases() {
        let mut p = app();
        p.app.patch_mut().macros.0[0].bipolar = true;
        let bases = p.app.patch().params;
        let original = p.app.patch().macros.clone();
        begin(&mut p);
        for (raw, expected) in [(506, 0.), (6, 100.), (1006, -100.)] {
            turn(&mut p, 0, raw);
            assert_eq!(p.app.patch().macros.0[0].value, expected);
            assert_eq!(p.app.patch().params, bases);
            assert_eq!(&p.app.patch().macros.0[1..], &original.0[1..]);
            assert_eq!(p.app.patch().macros.0[0].routes, original.0[0].routes);
        }
        p.app.assignment_input().button(PERF, true, false);
        p.app.poll_assignment();
        assert!(!p.app.assignment_input().held());
        assert!(p.app.assignment_input().pickup_for(2).is_some());
    }

    #[test]
    fn mcu_press_only_perf_sequence_closes_cancels_and_reopens() {
        let mut p = app();
        // MCU PATCH/PERF/SAMPLE send presses only, unlike LFO DEST.
        begin(&mut p);
        assert!(p.app.macros_ui.assignment.performance.session.is_some());
        begin(&mut p);
        assert!(p.app.macros_ui.assignment.performance.session.is_none());
        assert!(!p.app.assignment_input().held());
        begin(&mut p);
        assert!(p.app.macros_ui.assignment.performance.session.is_some());
        p.app.assignment_input().button(11, true, false);
        p.app.poll_assignment();
        assert!(p.app.macros_ui.assignment.performance.session.is_none());
        assert!(!p.app.assignment_input().held());
        assert!(!p.app.assignment_input().button(PERF, true, true));
        p.events(&[(12, 0)]); // Shift+Perf still opens Performance.
        assert!(p.app.perf_active());
        p.app.assignment_input().button(11, false, true);
        begin(&mut p);
        assert!(p.app.macros_ui.assignment.performance.session.is_some());
        p.app.assignment_input().button(ESCAPE, true, false);
        p.app.poll_assignment();
        assert!(p.app.consume_assignment_escape());
        assert!(p.app.macros_ui.assignment.performance.session.is_none());
        assert!(!p.app.assignment_input().held());
        begin(&mut p);
        assert!(p.app.macros_ui.assignment.performance.session.is_some());
    }
    #[test]
    fn four_parts_stay_visible_and_perf_only_replaces_the_status_strip() {
        let mut p = app();
        p.app.action(Action::Nav(0));
        p.app.demo_clock = Some(100.);
        p.app.enabled = [true; 4];
        p.app.parts_overview = true;
        p.app.render(&mut p.painter);
        assert_eq!(p.app.main_rows(), [0, 1, 2, 3]);
        let before = p.painter.pixels.clone();
        begin(&mut p);
        p.app.render(&mut p.painter);
        let status_start = 424 * 800 * 4;
        assert_eq!(p.painter.pixels[..status_start], before[..status_start]);
        assert_ne!(p.painter.pixels[status_start..], before[status_start..]);
        assert!(!p.app.hits.iter().any(|h| h.r.1 >= 424));
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.painter
                .png(&std::path::PathBuf::from(dir).join("four-parts-macros.png"))
                .unwrap();
        }
        end(&mut p);
        p.app.render(&mut p.painter);
        assert_eq!(
            p.painter.pixels, before,
            "closing restores the normal status bar"
        );
    }
    #[test]
    fn the_next_movement_takes_over_an_external_manual_edit_immediately() {
        let mut p = app();
        begin(&mut p);
        turn(&mut p, 0, 706);
        assert_eq!(p.app.patch().macros.0[0].value, 30.);
        p.app.patch_mut().macros.0[0].value = 90.;
        turn(&mut p, 0, 696);
        assert_eq!(p.app.patch().macros.0[0].value, 31.);
        turn(&mut p, 0, 716);
        assert_eq!(p.app.patch().macros.0[0].value, 29.);
    }
    #[test]
    fn overflow_of_a_later_perf_hold_cannot_restore_a_released_mapping() {
        let mut p = app();
        let t = Target(2);
        let origin = t.pickup_raw(p.app.macro_base(t));
        assert!(p.app.assignment_input().button(PATCH, true, false));
        p.app.assignment_input().pot(8, 8, origin + 100);
        p.app.poll_assignment();
        let mapped = p.app.patch().macros.clone();
        assert_eq!(mapped.0[0].routes[2].target, None);
        assert!(mapped.0[0].routes.iter().any(|r| r.target == Some(t)));
        // Release and next begin are still queued while the UI retains the
        // older mapping session. Overflow belongs to the producer's new hold.
        p.app.assignment_input().button(PATCH, true, false);
        assert!(p.app.assignment_input().button(PERF, true, false));
        for n in 0..600 {
            p.app.assignment_input().pot(1, 1, 400 + n % 30);
        }
        p.app.poll_assignment();
        assert_eq!(p.app.patch().macros, mapped);
        end(&mut p);
        assert_eq!(p.app.patch().macros, mapped);
    }
    #[test]
    fn all_dialog_kinds_leave_perf_native_and_type_taps_match_the_dispatcher() {
        let mut p = app();
        let index = p.app.setting_index("fx_type");
        p.app.action(Action::Edit(index));
        assert!(matches!(p.app.modal, Some(Modal::Edit { .. })));
        for modal in [
            p.app.modal.clone().unwrap(),
            Modal::Confirm("init_perf"),
            Modal::Slots {
                operation: "copy_patch",
                bank: 0,
            },
        ] {
            p.app.modal = Some(modal);
            p.app.assignment_context();
            assert!(!p.app.assignment_input().button(PERF, true, false));
            assert!(!p.app.assignment_input().button(PERF, false, false));
        }
        p.app.modal = None;
        p.events(&[(1, 0)]); // ordinary Load browser overlay
        assert!(p.app.overlay_active());
        p.app.assignment_context();
        assert!(!p.app.assignment_input().button(PERF, true, false));
        assert!(!p.app.assignment_input().button(PERF, false, false));
        for _ in 0..8 {
            if !p.app.overlay_active() {
                break;
            }
            p.events(&[(14, 0)]);
        }
        assert!(!p.app.overlay_active());
        let tab = p.app.tab;
        p.events(&[(35, 0)]); // native unshifted Perf type event
        assert_eq!(p.app.tab, tab);
        assert_eq!(p.app.files_ui.lit, overlay::DataKind::Perf);
        p.app.files_ui.lit = overlay::DataKind::Patch;
        for _ in 0..2 {
            assert!(p.app.assignment_key(Keycode::G, true, false, Mod::NOMOD));
        }
        assert_eq!(p.app.tab, tab, "desktop tap must not open the Perf root");
        assert_eq!(p.app.files_ui.lit, overlay::DataKind::Perf);
        p.events(&[(12, 0)]); // native Shift+Perf menu event
        assert!(p.app.perf_active());
        assert!(!p.app.assignment_input().button(PERF, true, true));
    }
    #[test]
    fn hardware_adsr_order_jumps_on_first_movement_preserves_lfos_and_returns_safely() {
        let mut p = app();
        let original = p.app.patch().macros.clone();
        let bases = p.app.patch().params;
        begin(&mut p);
        assert_eq!(
            p.app.patch().macros,
            original,
            "entering alone changes no value"
        );
        // Actual unit's A/D/S/R channels, independent of the production map.
        for (m, (id, raw, expected)) in [(2, 206, 80.), (1, 406, 60.), (0, 606, 40.), (3, 806, 20.)]
            .into_iter()
            .enumerate()
        {
            let before = p.app.patch().macros.clone();
            assert_eq!(p.app.assignment_input().pot(id, id, raw), None);
            p.app.poll_assignment();
            assert_eq!(
                p.app.patch().macros.0[m].value,
                expected,
                "first movement follows fader"
            );
            for other in 0..4 {
                if other != m {
                    assert_eq!(p.app.patch().macros.0[other], before.0[other]);
                }
            }
            assert_eq!(p.app.patch().macros.0[m].lfo, original.0[m].lfo);
            assert_eq!(p.app.patch().macros.0[m].routes, original.0[m].routes);
        }
        p.app.render(&mut p.painter);
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.painter
                .png(&std::path::PathBuf::from(dir).join("four-faders.png"))
                .unwrap();
        }
        assert_eq!(p.app.patch().params, bases);
        let kept = p.app.patch().macros.clone();
        end(&mut p);
        assert_eq!(p.app.patch().macros, kept);
        assert_eq!(p.app.assignment_input().take_tap(), None);
        for id in MACRO_FADERS {
            assert_eq!(p.app.assignment_input().pot(id, id, 850), None);
            assert_eq!(p.app.assignment_input().pot(id, id, 900), None);
            assert_eq!(p.app.assignment_input().pot(id, id, 899), Some(899));
        }
    }
    #[test]
    fn taps_shift_context_changes_and_reentry_preserve_the_native_workflow() {
        let mut p = app();
        assert!(!p.app.assignment_input().button(PERF, true, true));
        assert!(!p.app.assignment_input().button(PERF, false, true));
        begin(&mut p);
        end(&mut p);
        assert_eq!(p.app.assignment_input().take_tap(), None);
        begin(&mut p);
        turn(&mut p, 0, 706);
        end(&mut p);
        let kept = p.app.patch().macros.clone();
        // Re-entry retains values until the first actual movement.
        begin(&mut p);
        assert_eq!(p.app.patch().macros, kept);
        turn(&mut p, 0, 806);
        assert_eq!(p.app.patch().macros.0[0].value, 20.);
        turn(&mut p, 0, 400);
        // Change preset after producer reports, before the UI consumes them.
        let id = MACRO_FADERS[0];
        p.app.assignment_input().pot(id, id, 300);
        p.app.parts[p.app.part] = (p.app.parts[p.app.part] + 1) % 32;
        let next = p.app.patch().macros.clone();
        p.app.poll_assignment();
        assert_eq!(p.app.patch().macros, next);
        assert!(!p.app.assignment_input().held());
        assert_eq!(p.app.assignment_input().take_tap(), None);
        begin(&mut p); // Next press enters the new context immediately.
        end(&mut p);
    }
    #[test]
    fn cancellation_and_overflow_keep_performed_values() {
        let mut p = app();
        begin(&mut p);
        turn(&mut p, 0, 156);
        assert_eq!(p.app.patch().macros.0[0].value, 85.);
        p.app.assignment_input().button(ESCAPE, true, false);
        p.app.poll_assignment();
        assert!(p.app.consume_assignment_escape());
        p.app
            .assignment_input()
            .pot(MACRO_FADERS[0], MACRO_FADERS[0], 106);
        p.app.poll_assignment();
        assert_eq!(p.app.patch().macros.0[0].value, 85.);
        assert!(!p.app.assignment_input().held());
        // Overflow also retains the last committed values, not a partial batch.
        begin(&mut p);
        let id = MACRO_FADERS[0];
        for n in 0..600 {
            p.app.assignment_input().pot(id, id, 600 + n % 30);
        }
        p.app.poll_assignment();
        assert_eq!(p.app.patch().macros.0[0].value, 85.);
        end(&mut p);
    }
}
