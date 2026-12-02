//! Native LFO row transactions share capture/pickup with macro assignment.
use super::*;
pub(super) type LfoState = crate::device::lfo::Routing;

impl App {
    pub(super) fn update_lfo_assignment_context(&mut self) {
        let context = self.enabled[self.part].then_some(Context {
            performance: self.performance_slot,
            multi: self.snapshot,
            part: self.part,
            slot: self.parts[self.part],
            source: 4,
        });
        if self.macros_ui.assignment.lfo_context != context {
            if self
                .macros_ui
                .assignment
                .session
                .as_ref()
                .is_some_and(|s| s.context.source >= 4)
            {
                self.macros_ui.assignment.session = None;
            }
            self.macros_ui.assignment.lfo_context = context;
            self.macros_ui.assignment.lfo_token =
                self.macros_ui.assignment.lfo_token.wrapping_add(1).max(1);
        }
        self.assignment_input().arm_lfos(if context.is_some() {
            self.macros_ui.assignment.lfo_token
        } else {
            0
        });
    }
    pub(super) fn assignment_current_context(&self, source: usize) -> Option<Context> {
        if source < 4 {
            self.macros_ui
                .assignment
                .context
                .filter(|c| c.source == source)
        } else {
            self.macros_ui.assignment.lfo_context.map(|mut c| {
                c.source = source;
                c
            })
        }
    }
    pub(super) fn assignment_report_context(&self, r: Report) -> Option<Context> {
        let source = match r.button {
            PATCH if r.token == self.macros_ui.assignment.token => {
                self.macros_ui.assignment.context?.source
            }
            LFO1 | LFO2 if r.token == self.macros_ui.assignment.lfo_token => {
                4 + (r.button - LFO1) as usize
            }
            _ => return None,
        };
        self.assignment_current_context(source)
    }
    pub(super) fn control_base(&self, control: Control) -> f32 {
        match control.0 {
            0..=8 => self.macro_base(Target(control.0)),
            26..=29 => self.volumes[control.0 - 26],
            12 => self.device.as_ref().map_or_else(
                || self.system.get(control.id()).copied().unwrap_or(100.),
                |d| d.master_volume(),
            ),
            _ => self.get(control.id()),
        }
    }
    pub(super) fn live_lfo_state(&self, source: usize) -> LfoState {
        self.device.as_ref().map_or_else(
            || LfoState {
                row: self.patch().routes[source],
                dest: self.patch().lfo_destinations[source].unwrap_or(0),
                amount: self.get(&format!("lfo{}_amount", source + 1)) / 100.,
                matrix_mode: self.get("matrix_mode") != 0.,
            },
            |d| d.lfo_routing(source),
        )
    }
    pub(super) fn lfo_state(&self, source: usize) -> LfoState {
        let mut state = self.macros_ui.assignment.pending_lfos[source]
            .unwrap_or_else(|| self.live_lfo_state(source));
        if let Some(mode) = self.macros_ui.assignment.pending_mode {
            state.matrix_mode = mode;
        }
        state
    }
    pub(super) fn queue_lfo_state(&mut self, source: usize, state: LfoState) {
        if self.macros_ui.assignment.pending_lfos[source].is_none() {
            self.macros_ui.assignment.expected_lfos[source] = Some(self.live_lfo_state(source));
        }
        self.macros_ui.assignment.pending_lfos[source] = Some(state);
        self.macros_ui.assignment.pending_mode = Some(state.matrix_mode);
        if !self.macros_ui.assignment.batching {
            self.finish_lfo_assignment_batch();
        }
    }
    pub(super) fn finish_lfo_assignment_batch(&mut self) {
        let desired = std::mem::take(&mut self.macros_ui.assignment.pending_lfos);
        let expected = std::mem::take(&mut self.macros_ui.assignment.expected_lfos);
        let Some(mode) = self.macros_ui.assignment.pending_mode.take() else {
            return;
        };
        let Some(context) = self.macros_ui.assignment.lfo_context else {
            return;
        };
        if let Some(d) = &mut self.device {
            let edits = std::array::from_fn(|i| desired[i].zip(expected[i]));
            let result = d.assign_lfos(
                edits,
                mode,
                (
                    context.performance,
                    context.multi,
                    context.part,
                    context.slot,
                ),
            );
            if self.device_result(result).is_none() {
                self.assignment_input().cancel();
                self.macros_ui.assignment.session = None;
                return;
            }
        } else {
            for (source, state) in desired.into_iter().enumerate() {
                if let Some(state) = state {
                    let patch = self.patch_mut();
                    patch.routes[source] = state.row;
                    patch.lfo_destinations[source] = Some(state.dest);
                    patch
                        .values
                        .insert(format!("lfo{}_amount", source + 1), state.amount * 100.);
                    patch.dirty = true;
                }
            }
            self.system.insert("matrix_mode".into(), f32::from(mode));
        }
        if let Some(source) = self
            .macros_ui
            .assignment
            .session
            .as_ref()
            .filter(|s| s.context.source >= 4)
            .map(|s| s.context.source - 4)
        {
            let state = self.live_lfo_state(source);
            self.macros_ui
                .assignment
                .session
                .as_mut()
                .unwrap()
                .expected_lfo = Some(state);
        }
    }
    pub(super) fn check_lfo_assignment_conflict(&mut self) {
        self.check_lfo_conflict(false);
    }
    fn check_lfo_conflict(&mut self, editing: bool) {
        let Some(s) = self.macros_ui.assignment.session.as_ref().filter(|s| {
            s.context.source >= 4 && (editing || s.changed_lfo || self.assignment_input().held())
        }) else {
            return;
        };
        if s.expected_lfo
            .is_some_and(|expected| !expected.agrees(&self.live_lfo_state(s.context.source - 4)))
        {
            self.assignment_input().cancel_gesture(s.gesture);
            self.macros_ui.assignment.session = None;
            self.assignment_message("LFO changed outside mapping; release DEST and retry".into());
        }
    }
    pub(super) fn assign_lfo_turn(&mut self, r: Report) {
        self.check_lfo_conflict(true);
        let Some(s) = self.macros_ui.assignment.session.as_ref() else {
            return;
        };
        let source = s.context.source - 4;
        let mut state = self.lfo_state(source);
        let Some(dest) = Control::from_pot(r.virtual_pot).and_then(Control::destination) else {
            self.macros_ui
                .assignment
                .session
                .as_mut()
                .unwrap()
                .lfo_turns[r.pot as usize] = None;
            return;
        };
        let entry = &mut self
            .macros_ui
            .assignment
            .session
            .as_mut()
            .unwrap()
            .lfo_turns[r.pot as usize];
        if !entry.is_some_and(|(role, origin, _)| role == r.virtual_pot && origin == r.origin) {
            *entry = Some((r.virtual_pot, r.origin, state.row[dest]));
        }
        let anchor = entry.unwrap().2;
        let sign = if r.pot < 7 { -1. } else { 1. };
        let delta = (r.raw - r.origin) as f32 / 1000. * 2. * sign;
        let amount = ((anchor + delta) * 100.).round().clamp(-100., 100.) / 100.;
        if amount == state.row[dest]
            && !self
                .macros_ui
                .assignment
                .session
                .as_ref()
                .unwrap()
                .changed_lfo
        {
            return;
        }
        state.row[dest] = amount;
        state.dest = dest;
        state.amount = amount;
        state.matrix_mode = true;
        self.macros_ui
            .assignment
            .session
            .as_mut()
            .unwrap()
            .changed_lfo = true;
        self.queue_lfo_state(source, state);
        self.assignment_message(format!(
            "{}  {:+.0}%",
            catalog::DESTINATIONS[dest],
            amount * 100.
        ));
    }
    pub(super) fn demo_lfo_tap(&mut self, source: usize) {
        let mut state = self.lfo_state(source);
        state.dest = (state.dest + 1) % 11;
        if !state.matrix_mode {
            state.row = [0.; 11];
            state.row[state.dest] = state.amount;
        }
        self.queue_lfo_state(source, state);
    }
    pub(super) fn draw_lfo_assignment_overlay(&self, p: &mut Painter) {
        let Some(s) =
            self.macros_ui.assignment.session.as_ref().filter(|s| {
                s.context.source >= 4 && s.changed_lfo && self.assignment_input().held()
            })
        else {
            return;
        };
        let r = Rect(16, 318, 768, 100);
        p.round_rect(r, 5, WELL);
        p.border(r, AMBER);
        p.text_in(
            Face::Bold,
            30,
            328,
            20,
            &format!("LFO {} mapping", s.context.source - 3),
            INK,
        );
        p.text_right(Face::Condensed, 770, 332, 18, "Release DEST to keep", INK2);
        p.fit_in(
            Face::Bold,
            30,
            364,
            28,
            730,
            &self.macros_ui.assignment.message,
            AMBER,
        );
        let state = self.lfo_state(s.context.source - 4);
        super::components::draw_bipolar(p, Rect(30, 406, 740, 4), state.amount, AMBER);
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::panel_tests::Panel;
    use super::*;
    fn app() -> Panel {
        let mut p = Panel::new();
        p.app.seed_assignment_demo();
        p.app.assignment_context();
        p
    }
    fn begin(p: &mut Panel, source: usize) {
        assert!(p
            .app
            .assignment_input()
            .button(LFO1 + source as i32, true, false));
        p.app.poll_assignment();
    }
    fn turn(p: &mut Panel, dest: usize, delta: i32) {
        let control = Control::from_destination(dest);
        let physical = control.physical();
        let origin = p.app.macros_ui.assignment.demo_raw[physical];
        let raw = origin + if physical < 7 { -delta } else { delta };
        assert_eq!(
            p.app
                .assignment_input()
                .pot(physical as i32, control.pot(), raw),
            None
        );
    }
    fn end(p: &mut Panel, source: usize) {
        assert!(p
            .app
            .assignment_input()
            .button(LFO1 + source as i32, false, false));
        p.app.poll_assignment();
    }
    #[test]
    fn plain_taps_and_unsupported_reports_do_not_open_a_mapping_window() {
        for source in 0..2 {
            let mut p = app();
            p.app.demo_clock = Some(100.);
            p.app.assignment_input().pot(0, 0, 500);
            p.app.render(&mut p.painter);
            let before = p.painter.pixels.clone();
            begin(&mut p, source);
            p.app.render(&mut p.painter);
            assert!(
                p.painter.pixels == before,
                "plain press leaves the screen unobstructed"
            );
            p.app.assignment_input().pot(0, 0, 480);
            p.app.poll_assignment();
            p.app.render(&mut p.painter);
            assert!(p.painter.pixels == before, "unsupported reports are silent");
            assert!(p.app.macros_ui.assignment.message.is_empty());
            end(&mut p, source);
            assert_eq!(
                p.app.assignment_input().take_tap(),
                Some(LFO1 + source as i32)
            );
        }
    }
    #[test]
    fn incidental_unsupported_reports_do_not_steal_a_dest_tap() {
        for source in 0..2 {
            let mut p = app();
            p.app.assignment_input().pot(0, 0, 500);
            begin(&mut p, source);
            p.app.assignment_input().pot(0, 0, 499);
            p.app.poll_assignment();
            assert!(!p
                .app
                .macros_ui
                .assignment
                .message
                .contains("not a native LFO target"));
            end(&mut p, source);
            assert_eq!(
                p.app.assignment_input().take_tap(),
                Some(LFO1 + source as i32)
            );
        }
    }
    #[test]
    fn external_edits_before_any_own_turn_survive_turn_and_escape() {
        for source in 0..2 {
            for escape in [false, true] {
                for release_before_poll in [false, true] {
                    let mut p = app();
                    begin(&mut p, source);
                    let mut external = p.app.lfo_state(source);
                    external.row[3] = -0.75;
                    external.dest = 3;
                    external.amount = -0.75;
                    external.matrix_mode = true;
                    // Substitute native MIDI/OSC readback directly, bypassing
                    // the assignment writer and its session expectations.
                    p.app.patch_mut().routes[source] = external.row;
                    p.app.patch_mut().lfo_destinations[source] = Some(external.dest);
                    p.app
                        .patch_mut()
                        .values
                        .insert(format!("lfo{}_amount", source + 1), -75.);
                    p.app.system.insert("matrix_mode".into(), 1.);
                    if escape {
                        p.app.assignment_input().button(ESCAPE, true, false);
                    } else {
                        turn(&mut p, 3, 100);
                    }
                    if release_before_poll {
                        p.app
                            .assignment_input()
                            .button(LFO1 + source as i32, false, false);
                    }
                    p.app.poll_assignment();
                    assert_eq!(p.app.lfo_state(source), external);
                    assert!(p.app.macros_ui.assignment.session.is_none());
                    if !release_before_poll {
                        end(&mut p, source);
                    }
                }
            }
        }
    }
    #[test]
    fn native_deferred_tap_readback_is_not_an_external_edit_conflict() {
        let mut p = app();
        begin(&mut p, 0);
        p.app.assignment_input().button(LFO1, false, false);
        assert_eq!(p.app.assignment_input().take_tap(), Some(LFO1));
        // Stand in for the original callback replay, before the next UI poll.
        p.app.patch_mut().lfo_destinations[0] = Some(2);
        p.app.patch_mut().routes[0] = [0.; 11];
        p.app.patch_mut().routes[0][2] = 0.2;
        p.app.poll_assignment();
        assert_eq!(p.app.patch().lfo_destinations[0], Some(2));
        assert_eq!(p.app.patch().routes[0][2], 0.2);
        assert!(!p
            .app
            .macros_ui
            .assignment
            .message
            .contains("changed outside"));
    }
    #[test]
    fn changing_roles_restarts_relative_turn_at_the_current_route_amount() {
        let mut p = app();
        let raw = Target(6).pickup_raw(p.app.macro_base(Target(6)));
        begin(&mut p, 0);
        p.app.assignment_input().pot(12, 38, raw + 50);
        p.app.poll_assignment();
        assert_eq!(p.app.patch().routes[0][7], 0.1);
        p.app.assignment_input().button(11, true, false);
        p.app.assignment_input().pot(12, 40, raw + 100); // an unsupported FX role
        p.app.poll_assignment();
        p.app.assignment_input().button(11, false, true);
        p.app.assignment_input().pot(12, 38, raw + 150);
        p.app.poll_assignment();
        assert_eq!(p.app.patch().routes[0][7], 0.2);
        p.app.assignment_input().button(ESCAPE, true, false);
        p.app.poll_assignment();
        assert_eq!(p.app.patch().routes[0][7], 0.);
        end(&mut p, 0);
    }
    #[test]
    fn each_lfo_maps_all_native_destinations_without_moving_any_base() {
        for source in 0..2 {
            let mut p = app();
            let before = p.app.patch().clone();
            let bases: Vec<_> = (0..Control::COUNT)
                .map(|n| p.app.control_base(Control(n)))
                .collect();
            begin(&mut p, source);
            for dest in 0..11 {
                turn(&mut p, dest, if dest % 2 == 0 { 100 } else { -100 });
            }
            p.app.poll_assignment();
            let state = p.app.lfo_state(source);
            for dest in 0..11 {
                let expected = before.routes[source][dest] + if dest % 2 == 0 { 0.2 } else { -0.2 };
                assert!(
                    (state.row[dest] - expected).abs() < 0.00001,
                    "source {source} dest {dest}"
                );
            }
            assert!(state.matrix_mode);
            assert_eq!(state.dest, 10);
            assert_eq!(state.amount, 0.2);
            assert_eq!(p.app.patch().params, before.params);
            assert_eq!(
                p.app
                    .patch()
                    .values
                    .iter()
                    .filter(|(id, _)| !id.contains("amount"))
                    .collect::<HashMap<_, _>>(),
                before
                    .values
                    .iter()
                    .filter(|(id, _)| !id.contains("amount"))
                    .collect::<HashMap<_, _>>()
            );
            assert_eq!(
                (0..Control::COUNT)
                    .map(|n| p.app.control_base(Control(n)))
                    .collect::<Vec<_>>(),
                bases
            );
            assert_eq!(p.app.patch().routes[1 - source], before.routes[1 - source]);
            assert!(p.app.assignment_input().pickup().is_some());
            p.app.render(&mut p.painter);
            if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
                p.painter
                    .png(&std::path::PathBuf::from(dir).join(format!("lfo{}-held.png", source + 1)))
                    .unwrap();
            }
            end(&mut p, source);
            assert!(
                p.app.assignment_input().take_tap().is_none(),
                "a hold must never cycle"
            );
        }
    }
    #[test]
    fn escape_restores_routes_destination_amount_and_panel_mode() {
        for source in 0..2 {
            let mut p = app();
            let before = p.app.lfo_state(source);
            begin(&mut p, source);
            turn(&mut p, 7, 130);
            p.app.poll_assignment();
            assert_ne!(p.app.lfo_state(source), before);
            p.app.assignment_input().button(ESCAPE, true, false);
            p.app.poll_assignment();
            assert_eq!(p.app.lfo_state(source), before);
            assert!(p.app.consume_assignment_escape());
            assert!(!p.app.consume_assignment_escape());
            end(&mut p, source);
            assert!(p.app.assignment_input().take_tap().is_none());
        }
    }
    #[test]
    fn existing_routes_return_to_origin_clamp_and_external_changes_are_kept() {
        let mut p = app();
        begin(&mut p, 0);
        turn(&mut p, 1, 200);
        p.app.poll_assignment();
        assert_eq!(p.app.patch().routes[0][1], 0.62);
        turn(&mut p, 1, 0);
        p.app.poll_assignment();
        assert_eq!(p.app.patch().routes[0][1], 0.22);
        turn(&mut p, 1, 1500);
        p.app.poll_assignment();
        assert_eq!(p.app.patch().routes[0][1], 1.);
        // A MIDI/OSC change between polls is authoritative; do not restore over it.
        p.app.patch_mut().routes[0][1] = -0.75;
        turn(&mut p, 1, -100);
        p.app.poll_assignment();
        assert_eq!(p.app.patch().routes[0][1], -0.75);
        assert!(p.app.macros_ui.assignment.session.is_none());
        end(&mut p, 0);
        begin(&mut p, 1);
        turn(&mut p, 3, -1000);
        end(&mut p, 1);
        assert_eq!(p.app.patch().routes[1][3], -1.);
        assert_eq!(p.app.get("lfo2_amount"), -100.);
    }
    #[test]
    fn quick_holds_both_sources_batch_and_context_changes_drop_stale_turns() {
        let mut p = app();
        // Deliberately no UI poll until both complete gestures have arrived.
        p.app.assignment_input().button(LFO1, true, false);
        turn(&mut p, 3, 100);
        p.app.assignment_input().button(LFO1, false, false);
        p.app.assignment_input().button(LFO2, true, false);
        turn(&mut p, 7, -100);
        p.app.assignment_input().button(LFO2, false, false);
        p.app.poll_assignment();
        assert_eq!(p.app.patch().routes[0][3], 0.2);
        assert_eq!(p.app.patch().routes[1][7], -0.2);
        begin(&mut p, 0);
        turn(&mut p, 4, 100);
        p.app.part = 1;
        p.app.poll_assignment();
        end(&mut p, 0);
        assert_eq!(p.app.patch().routes[0][4], 0.);
    }
    #[test]
    fn unsupported_knobs_preserve_taps_and_overflow_never_commits_partial_routes() {
        let mut p = app();
        let before = p.app.lfo_state(1);
        begin(&mut p, 1);
        assert_eq!(p.app.assignment_input().pot(14, 39, 400), None); // Resonance
        end(&mut p, 1);
        assert_eq!(p.app.lfo_state(1), before);
        assert_eq!(p.app.assignment_input().take_tap(), Some(LFO2));
        begin(&mut p, 1);
        turn(&mut p, 7, 100);
        p.app.poll_assignment();
        for n in 0..600 {
            turn(&mut p, 7, n % 100);
        }
        p.app.poll_assignment();
        assert_eq!(p.app.lfo_state(1), before);
        end(&mut p, 1);
    }
    #[test]
    fn desktop_shortcuts_map_both_lfos_and_taps_keep_stock_routing_behavior() {
        let mut p = app();
        for (key, source) in [(Keycode::Z, 0), (Keycode::X, 1)] {
            assert!(p.app.assignment_key(key, true, false, Mod::NOMOD));
            assert!(p.app.assignment_key(Keycode::Num4, true, false, Mod::NOMOD));
            assert!(p.app.assignment_key(key, false, false, Mod::NOMOD));
            assert_eq!(p.app.patch().routes[source][3], 0.05);
        }
        let before = p.app.patch().routes[1];
        p.app.assignment_key(Keycode::X, true, false, Mod::NOMOD);
        p.app.assignment_key(Keycode::X, false, false, Mod::NOMOD);
        assert_eq!(p.app.patch().lfo_destinations[1], Some(4));
        assert_eq!(
            p.app.patch().routes[1],
            before,
            "matrix tap preserves other routes"
        );
        p.app.system.insert("matrix_mode".into(), 0.);
        p.app.patch_mut().values.insert("lfo2_amount".into(), 60.);
        p.app.assignment_key(Keycode::X, true, false, Mod::NOMOD);
        p.app.assignment_key(Keycode::X, false, false, Mod::NOMOD);
        assert_eq!(p.app.patch().routes[1][5], 0.6);
        assert_eq!(
            p.app.patch().routes[1].iter().filter(|v| **v != 0.).count(),
            1
        );
        let before = p.app.patch().routes;
        p.events(&[(2, 1)]); // Save sheet: letter keys belong to its text/editor flow.
        assert!(p.app.overlay_active());
        assert!(!p.app.assignment_key(Keycode::Z, true, false, Mod::NOMOD));
        assert!(!p.app.assignment_input().held());
        assert_eq!(p.app.patch().routes, before);
    }
}
