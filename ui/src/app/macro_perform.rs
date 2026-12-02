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
                self.touch.fader_at = None;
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
                self.touch.fader_at = None;
                self.macros_ui.assignment.performance.session = None;
                if r.kind == 4 && r.pot == ESCAPE {
                    self.macros_ui.assignment.consume_escape += 1;
                }
            }
            _ => {}
        }
    }
    /// Perf is performing the macros with the A/D/S/R faders.
    pub(in crate::app) fn macro_performance_shown(&self) -> bool {
        self.macros_ui.assignment.performance.session.is_some()
            && self.assignment_input().held()
            && self.assignment_input().held_button() == PERF
    }
    /// Main's right column while Perf performs the macros, in place of the
    /// envelope, grain and LFO blocks as the Resonate column does; the CV rows
    /// and the ordinary status bar stay. Each macro: its fader, number,
    /// polarity, manual value, a rail with the manual position and live
    /// output, and every target by name.
    pub(in crate::app) fn main_macro_column(&self, p: &mut Painter, several: bool) {
        p.text_in(Face::Condensed, 552, 0, 16, "Macros", INK2);
        if several || self.part != 0 {
            p.text_right(
                Face::Condensed,
                792,
                0,
                16,
                &format!("Part {}", self.part + 1),
                INK2,
            );
        }
        for m in 0..4 {
            let y = 24 + m as i32 * 77;
            let c = &self.patch().macros.0[m];
            let color = MACRO_COLORS[m];
            let w = super::super::rack::caption_text(p, 552, y + 1, ["A", "D", "S", "R"][m]);
            let end = p.text_in(
                Face::Bold,
                552 + w + 8,
                y,
                18,
                &format!("Macro {}", m + 1),
                color,
            );
            let badge = if c.bipolar { "+/-" } else { "↑" };
            p.text_in(Face::Bold, end + 8, y + 2, 16, badge, color);
            p.text_right(Face::Bold, 792, y - 1, 18, &c.percent(c.value), INK);
            // The rail, filled in the macro's colour from its origin (the
            // left end, or the centre at 0% when bipolar) to the manual
            // value; the solid bright handle is the manual value and a ring
            // the live output when it differs.
            let (left, right, rail) = (560., 784., (y + 27) as f32);
            let at = |value: f32| left + (right - left) * c.fraction(value);
            let (origin, manual) = (if c.bipolar { at(0.) } else { left }, at(c.value));
            p.stroke_aa(&[(left, rail), (right, rail)], 4., GROOVE);
            if (manual - origin).abs() >= 1. {
                p.stroke_aa(&[(origin, rail), (manual, rail)], 4., color);
            }
            if c.bipolar {
                p.stroke_aa(&[(origin, rail - 7.), (origin, rail + 7.)], 1., INK3);
            }
            let live = at(self.macro_output(m));
            if (live - manual).abs() > 3. {
                p.disc_aa(live, rail, 5., BACKGROUND);
                p.circle(live, rail, 4., 2., color);
            }
            let handle = Rect(manual as i32 - 5, rail as i32 - 8, 10, 16);
            p.round_rect(handle, 2, BACKGROUND);
            p.round_rect(Rect(handle.0 + 1, handle.1 + 1, 8, 14), 2, INK);
            let targets = macro_target_items(c);
            if targets.is_empty() {
                p.text_in(Face::Condensed, 552, y + 35, 16, "No targets", INK3);
                continue;
            }
            let (size, step, lines) = target_lines(p, &targets);
            for (n, line) in lines.iter().enumerate() {
                p.text_in(
                    Face::Condensed,
                    552,
                    y + 35 + n as i32 * step,
                    size,
                    line,
                    INK,
                );
            }
        }
    }
    /// Replaces the status bar so every part remains visible above y=424.
    /// Main shows the macros in its right column instead.
    pub(in crate::app) fn draw_performance_strip(&self, p: &mut Painter) -> bool {
        if !self.macro_performance_shown() {
            return false;
        }
        p.rect(Rect(0, 424, 800, 56), BACKGROUND);
        p.rect(Rect(0, 424, 800, 1), RULE);
        for m in 0..4 {
            let x = 8 + m as i32 * 198;
            let c = &self.patch().macros.0[m];
            let color = MACRO_COLORS[m];
            super::super::rack::caption_text(p, x, 441, ["A", "D", "S", "R"][m]);
            let targets = c.routes.iter().filter_map(|r| r.target).collect::<Vec<_>>();
            if targets.is_empty() {
                p.text(x + 32, 440, 16, "No targets", INK2);
            } else {
                for (n, t) in targets.iter().take(4).enumerate() {
                    p.fit_in(
                        Face::Condensed,
                        x + 32 + (n % 2) as i32 * 72,
                        428 + (n / 2) as i32 * 21,
                        16,
                        70,
                        t.name(),
                        INK,
                    );
                }
            }
            let xx = x + 184;
            p.stroke_aa(&[(xx as f32, 430.), (xx as f32, 474.)], 3., GROOVE);
            let y = 430. + 44. * (1. - c.fraction(c.value));
            p.round_rect(Rect(xx - 9, y as i32 - 4, 18, 8), 2, CAP);
            p.outline(Rect(xx - 9, y as i32 - 4, 18, 8), 1, INK);
            let live = 430. + 44. * (1. - c.fraction(self.macro_output(m)));
            p.disc_aa(xx as f32, live, 3.6, color);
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

/// A macro's targets, each module named once with its targets in route
/// order ("Resonate Brightness, Damping"), modules in order of first use.
pub(super) fn macro_target_items(c: &crate::macros::Macro) -> Vec<String> {
    const MODULES: [&str; 7] = [
        "Resonate ",
        "Drift ",
        "Scatter ",
        "Breathe ",
        "Grime ",
        "Delay ",
        "Reverb ",
    ];
    let mut items: Vec<(Option<&str>, Vec<&str>)> = vec![];
    for t in c.routes.iter().filter_map(|r| r.target) {
        let name = t.name();
        let (module, rest) = MODULES
            .iter()
            .find_map(|m| name.strip_prefix(m).map(|rest| (Some(*m), rest)))
            .unwrap_or((None, name));
        match items
            .iter_mut()
            .find(|(m, _)| module.is_some() && *m == module)
        {
            Some((_, rests)) => rests.push(rest),
            None => items.push((module, vec![rest])),
        }
    }
    items
        .iter()
        .map(|(module, rests)| format!("{}{}", module.unwrap_or(""), rests.join(", ")))
        .collect()
}
/// The targets as lines of the column (240 wide): two at 15 px, else three
/// at 13 px; lines break between targets, a target alone too wide by words.
/// With each module named once, four distinct targets need at most three
/// lines at 13 px (all orders of the 24 longest names, with every Resonate
/// target, were checked).
fn target_lines(p: &Painter, items: &[String]) -> (u16, i32, Vec<String>) {
    let lines = wrap_items(p, items, 240, 15);
    if lines.len() <= 2 {
        (15, 17, lines)
    } else {
        (13, 13, wrap_items(p, items, 240, 13))
    }
}
fn wrap_items(p: &Painter, items: &[String], width: i32, size: u16) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    for item in items {
        match lines.last_mut() {
            Some(line)
                if p.width_in(Face::Condensed, &format!("{line} · {item}"), size)
                    <= width as f32 =>
            {
                line.push_str(" · ");
                line.push_str(item);
            }
            _ => lines.extend(wrap_at(p, item, width, size)),
        }
    }
    lines
}
/// Word-wrap `text` in the condensed face at `size` within `width`.
fn wrap_at(p: &Painter, text: &str, width: i32, size: u16) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    for word in text.split(' ') {
        match lines.last_mut() {
            Some(line)
                if p.width_in(Face::Condensed, &format!("{line} {word}"), size) <= width as f32 =>
            {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.into()),
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::super::super::panel_tests::Panel;
    use super::*;
    fn app() -> Panel {
        let mut p = Panel::new();
        for id in MACRO_FADERS {
            assert_eq!(p.app.assignment_input().pot(id, id, 900), Some(900));
        }
        p.app.show_macro_preview();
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
    fn four_parts_stay_visible_and_perf_takes_mains_right_column() {
        let capture = |p: &Panel, name: &str| {
            if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
                p.painter
                    .png(&std::path::PathBuf::from(dir).join(name))
                    .unwrap();
            }
        };
        let mut p = app();
        let on = p.app.setting_index("rings_enabled");
        p.app.set(on, 1.);
        p.app.action(Action::Nav(0));
        p.app.demo_clock = Some(100.);
        for control in &mut p.app.patch_mut().macros.0 {
            control.lfo.enabled = false;
        }
        p.app.enabled = [true; 4];
        p.app.parts_overview = true;
        p.app.render(&mut p.painter);
        assert_eq!(p.app.main_rows(), [0, 1, 2, 3]);
        let before = p.painter.pixels.clone();
        let column = Rect(552, 0, 248, 333);
        let region = |p: &Panel, r: Rect| p.painter.save(r);
        let (waves, status, sources) = (
            region(&p, Rect(0, 0, 548, 480)),
            region(&p, Rect(0, 424, 800, 56)),
            region(&p, Rect(552, 334, 248, 90)),
        );
        let normal = region(&p, column);
        begin(&mut p);
        p.app.render(&mut p.painter);
        capture(&p, "four-parts-macros.png");
        assert!(p.app.macro_performance_shown());
        assert!(region(&p, Rect(0, 0, 548, 480)) == waves, "parts stay");
        assert!(region(&p, Rect(0, 424, 800, 56)) == status, "status stays");
        assert!(
            region(&p, Rect(552, 334, 248, 90)) == sources,
            "CV rows stay"
        );
        assert!(region(&p, column) != normal, "the column shows the macros");
        // Each macro's row carries its colour.
        for m in 0..4 {
            let row = region(&p, Rect(552, 24 + m as i32 * 77, 240, 70));
            let theme = p.app.appearance.theme;
            let color = MACRO_COLORS[m].rgb(theme, p.app.appearance.brightness);
            assert!(
                row.chunks(4).any(|c| c[..3] == color[..]),
                "macro {} has no row",
                m + 1
            );
        }
        // Patch switches the faders to Resonate: its column replaces this
        // one; Perf brings the macros back.
        assert!(p.app.assignment_input().button(PATCH, true, false));
        p.app.poll_assignment();
        p.app.render(&mut p.painter);
        assert!(p.app.resonate_performance_active() && !p.app.macro_performance_shown());
        begin(&mut p);
        p.app.render(&mut p.painter);
        assert!(p.app.macro_performance_shown() && !p.app.resonate_performance_active());
        end(&mut p);
        p.app.render(&mut p.painter);
        assert!(
            p.painter.pixels == before,
            "closing restores the normal column"
        );
    }
    /// The column's hardest contents: both bipolar ends and unipolar ends,
    /// no targets, the longest target lists (three lines at 13 px, and two
    /// long-named modules interleaved), on part 2 alone.
    #[test]
    fn the_macro_column_keeps_values_badges_and_long_targets_apart() {
        use crate::macros::{Mapping, Target};
        let post = |n: usize| Some(Target(Target::MOTION_END + n));
        let id = |id: &str| Target::from_id(id);
        let mut p = app();
        p.app.action(Action::Nav(0));
        p.app.demo_clock = Some(100.);
        p.app.enabled = [false, true, false, false];
        p.app.part = 1;
        p.app.assignment_context();
        let routes = |targets: [Option<Target>; 4]| {
            targets.map(|target| Mapping {
                target,
                amount: if target.is_some() { 10. } else { 0. },
            })
        };
        let cases = [
            (
                true,
                -100.,
                routes([
                    id("rings_note"),
                    post(0),
                    id("motion_marbles_spread"),
                    post(1),
                ]),
            ),
            (
                true,
                100.,
                routes([
                    id("rings_brightness"),
                    post(6),
                    id("rings_structure"),
                    post(2),
                ]),
            ),
            (false, 100., routes([None; 4])),
            (
                false,
                0.,
                routes([
                    id("motion_tides_smooth"),
                    id("motion_marbles_jitter"),
                    post(25),
                    post(27),
                ]),
            ),
        ];
        for (m, (bipolar, value, routes)) in cases.into_iter().enumerate() {
            let c = &mut p.app.patch_mut().macros.0[m];
            c.bipolar = bipolar;
            c.value = value;
            c.routes = routes;
            c.lfo.enabled = false;
        }
        assert_eq!(
            macro_target_items(&p.app.patch().macros.0[1]),
            [
                "Resonate Brightness, Structure",
                "Breathe R Response, L Response"
            ]
        );
        assert_eq!(
            target_lines(&p.painter, &macro_target_items(&p.app.patch().macros.0[0])).2,
            [
                "Resonate Pitch",
                "Breathe L Shape, L Amount",
                "Scatter Spread"
            ]
        );
        begin(&mut p);
        p.app.render(&mut p.painter);
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.painter
                .png(&std::path::PathBuf::from(dir).join("macro-column-ends.png"))
                .unwrap();
        }
        assert!(p.app.macro_performance_shown());
        // The rail fills in the macro's colour from its origin to the manual
        // value (from the centre when bipolar), under a solid bright handle.
        let theme = p.app.appearance.theme;
        let brightness = p.app.appearance.brightness;
        let pixel = |p: &Panel, x: i32, y: i32| p.painter.save(Rect(x, y, 1, 1))[..3].to_vec();
        for (m, filled, empty, handle) in [
            (0, 616, 728, 560),
            (1, 728, 616, 784),
            (2, 672, 0, 784),
            (3, 0, 672, 560),
        ] {
            let rail = 24 + m as i32 * 77 + 27;
            let color = MACRO_COLORS[m].rgb(theme, brightness).to_vec();
            if filled > 0 {
                assert_eq!(pixel(&p, filled, rail), color, "macro {} fill", m + 1);
            }
            if empty > 0 {
                assert_ne!(pixel(&p, empty, rail), color, "macro {} past", m + 1);
            }
            assert_eq!(
                pixel(&p, handle, rail - 4),
                INK.rgb(theme, brightness).to_vec(),
                "macro {} handle",
                m + 1
            );
        }
        let column = Rect(552, 0, 248, 333);
        let full = p.painter.save(column);
        for m in 0..4 {
            let c = p.app.patch().macros.0[m].clone();
            // Header: fader legend, "Macro N" and badge end before the value.
            let painter = &p.painter;
            let legend = painter.width_in(Face::Bold, "A", 13).ceil() + 12.;
            let name = painter.width_in(Face::Bold, &format!("Macro {}", m + 1), 18);
            let badge = painter.width_in(Face::Bold, if c.bipolar { "+/-" } else { "↑" }, 16);
            let header_end = 552. + legend + 8. + name + 8. + badge;
            let value = 792. - painter.width_in(Face::Bold, &c.percent(c.value), 18);
            assert!(
                value - header_end >= 8.,
                "macro {} header {header_end} value {value}",
                m + 1
            );
            // Every target whole, in lines that break between targets and fit.
            let items = macro_target_items(&c);
            let (size, _, lines) = target_lines(painter, &items);
            assert_eq!(lines.join(" · "), items.join(" · "));
            assert!(lines.len() <= if size == 15 { 2 } else { 3 }, "{lines:?}");
            for line in &lines {
                assert!(painter.width_in(Face::Condensed, line, size) <= 240.);
            }
            // The targets' ink stays inside the macro's own row: without
            // them, only rows y+35..y+76 of this row change.
            let mut cleared = c.clone();
            cleared.routes = Default::default();
            p.app.patch_mut().macros.0[m] = cleared;
            p.app.render(&mut p.painter);
            let without = p.painter.save(column);
            p.app.patch_mut().macros.0[m] = c;
            p.app.render(&mut p.painter);
            let changed: Vec<i32> = (0..333)
                .filter(|y| {
                    let row = |px: &[u8]| px[y * 248 * 4..(y + 1) * 248 * 4].to_vec();
                    row(&full) != row(&without)
                })
                .map(|y| y as i32)
                .collect();
            if items.is_empty() {
                assert!(changed.is_empty());
                continue;
            }
            let top = 24 + m as i32 * 77;
            let (first, last) = (changed[0], *changed.last().unwrap());
            assert!(
                first >= top + 35 && last < top + 77,
                "macro {} targets span y {first}..{last}, row {top}..{}",
                m + 1,
                top + 77
            );
        }
        end(&mut p);
    }
    /// The bound docs/performance-macros.md states: with each module named
    /// once, any four distinct targets fit in two lines at 15 px or three at
    /// 13 px. Checked over every order of four distinct targets drawn from
    /// the 24 widest names at 13 px together with every Resonate target.
    #[test]
    fn four_distinct_targets_fit_three_lines() {
        use crate::macros::{Macro, Mapping, Target};
        let p = Painter::new().unwrap();
        let mut widths: Vec<(f32, usize)> = (0..Target::COUNT)
            .map(|t| (p.width_in(Face::Condensed, Target(t).name(), 13), t))
            .collect();
        widths.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut pool: Vec<usize> = widths.iter().take(24).map(|w| w.1).collect();
        for t in 0..Target::COUNT {
            if Target(t).name().starts_with("Resonate ") && !pool.contains(&t) {
                pool.push(t);
            }
        }
        let (mut lists, mut three) = (0, 0);
        for &a in &pool {
            for &b in &pool {
                for &c in &pool {
                    for &d in &pool {
                        let set = [a, b, c, d];
                        if (0..4).any(|i| (i + 1..4).any(|j| set[i] == set[j])) {
                            continue;
                        }
                        lists += 1;
                        let mut m = Macro::default();
                        m.routes = set.map(|t| Mapping {
                            target: Some(Target(t)),
                            amount: 1.,
                        });
                        let (size, _, lines) = target_lines(&p, &macro_target_items(&m));
                        assert!(lines.len() <= if size == 15 { 2 } else { 3 }, "{lines:?}");
                        three += usize::from(lines.len() == 3);
                    }
                }
            }
        }
        println!("four distinct targets: {lists} orders, {three} need three 13 px lines");
        assert!(lists > 200_000 && three > 0);
    }
    /// Elsewhere (the Macros page here) Perf keeps the compact strip in
    /// place of the status bar: those pages have no right column.
    #[test]
    fn other_screens_keep_the_compact_perf_strip() {
        let mut p = app();
        p.app.demo_clock = Some(100.);
        for control in &mut p.app.patch_mut().macros.0 {
            control.lfo.enabled = false;
        }
        assert_ne!(p.app.tab, 0);
        p.app.render(&mut p.painter);
        let before = p.painter.pixels.clone();
        begin(&mut p);
        p.app.render(&mut p.painter);
        let status_start = 424 * 800 * 4;
        assert_eq!(p.painter.pixels[..status_start], before[..status_start]);
        assert!(p.painter.pixels[status_start..] != before[status_start..]);
        assert!(!p.app.hits.iter().any(|h| h.r.1 >= 424));
        end(&mut p);
        p.app.render(&mut p.painter);
        assert!(p.painter.pixels == before);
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
        p.app.action(Action::Nav(0));
        p.app.assignment_context();
        for id in MACRO_FADERS {
            let goal = p
                .app
                .assignment_input()
                .pickup_for(id as usize)
                .unwrap()
                .goal;
            assert_eq!(
                p.app.assignment_input().pot(id, id, goal),
                None,
                "pickup never writes the native base"
            );
            assert_eq!(
                p.app.assignment_input().pot(id, id, goal + 1),
                Some(goal + 1)
            );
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
