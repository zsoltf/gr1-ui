//! Four macro channels and their route/LFO detail, on the existing Bank.
use super::components::FieldState;
use super::macros_ui::View;
use super::rack::*;
use super::*;
use crate::macros::{Macro, Target, SHAPES};

impl App {
    fn macro_field_state(&self, index: usize) -> FieldState {
        if !self.patch_ui.on_strip && self.macros_ui.focus == index {
            if self.macros_ui.grab.is_some() {
                FieldState::Grabbed
            } else {
                FieldState::Focused
            }
        } else {
            FieldState::Normal
        }
    }
    fn macro_hit(&mut self, index: usize, r: Rect) {
        self.hits.push(Hit {
            r,
            a: Action::PatchItem(patch_root::Item::MacroField(index)),
        });
    }
    fn macro_focus(&self, p: &mut Painter, index: usize, r: Rect) {
        match self.macro_field_state(index) {
            FieldState::Focused => brackets(p, r, VALUE_FOCUS),
            FieldState::Grabbed => brackets(p, r, VALUE_FOCUS),
            _ => {}
        }
    }
    fn macro_trace(&self, p: &mut Painter, m: usize, r: Rect, control: &Macro) {
        let color = MACRO_COLORS[m];
        p.round_rect(r, 3, DEEP);
        let yof = |v: f32| r.1 as f32 + (1. - control.fraction(v)) * (r.3 - 8) as f32 + 4.;
        if control.bipolar {
            p.stroke_aa(
                &[(r.0 as f32, yof(0.)), ((r.0 + r.2) as f32, yof(0.))],
                1.,
                TRACK,
            );
        }
        let manual = yof(control.value);
        for x in (r.0..r.0 + r.2 + 24).step_by(8) {
            p.stroke_aa(&[(x as f32, manual), ((x + 3) as f32, manual)], 1., INK2);
        }
        let samples = (1. / control.lfo.rate.max(0.01) / 0.033).ceil() as usize;
        if !control.lfo.enabled || !self.macro_active() {
            p.stroke_aa(
                &[(r.0 as f32, manual), ((r.0 + r.2) as f32, manual)],
                2.,
                color,
            );
        }
        let history = self
            .rack_ui
            .macros
            .iter()
            .rev()
            .take(samples.min(800))
            .collect::<Vec<_>>();
        let pts = history
            .iter()
            .rev()
            .enumerate()
            .map(|(i, row)| {
                (
                    (r.0 + r.2) as f32
                        - (history.len() - 1 - i) as f32 * r.2 as f32
                            / samples.min(800).max(1) as f32,
                    yof(row[m]),
                )
            })
            .collect::<Vec<_>>();
        if control.lfo.enabled && self.macro_active() {
            p.stroke_aa(&pts, 2., color);
        }
        if let Some(f) = self.context_physical(super::rack_input::Binding::Macro(m)) {
            let py = r.1 as f32 + (1. - f) * (r.3 - 8) as f32 + 4.;
            p.stroke_aa(
                &[((r.0 + r.2 + 8) as f32, py), ((r.0 + r.2 + 28) as f32, py)],
                2.,
                INK3,
            );
        }
        let output = self.macro_output(m);
        let fy = yof(output);
        let x = (r.0 + r.2 + 18) as f32;
        p.stroke_aa(&[(x, r.1 as f32), (x, (r.1 + r.3) as f32)], 3., GROOVE);
        p.stroke_aa(&[((r.0 + r.2) as f32, fy), (x, fy)], 1.5, color);
        p.disc_aa(x, fy, 4.2, color);
        p.round_rect(Rect(x as i32 - 9, manual as i32 - 4, 18, 8), 2, CAP);
        p.outline(Rect(x as i32 - 9, manual as i32 - 4, 18, 8), 1, INK2);
    }
    fn draw_macro_overview(&mut self, p: &mut Painter) {
        let mapping = self.assignment_source();
        let bank = self.patch().macros.clone();
        if let Some(m) = mapping {
            p.text_in(
                Face::Bold,
                16,
                52,
                16,
                &format!("Mapping macro {}", m + 1),
                AMBER,
            );
            super::components::key_hints(
                p,
                784,
                52,
                &[("Select", "Polarity"), ("Patch", "Keep"), ("Esc", "Cancel")],
            );
        } else {
            super::components::key_hints(p, 784, 52, &[("Patch", "Map"), ("Perf", "Faders")]);
        }
        for (m, c) in bank.0.iter().enumerate() {
            let x = 16 + m as i32 * 196;
            let color = MACRO_COLORS[m];
            let r = Rect(x, 84, 180, 334);
            plate(p, r, "", None);
            p.rect(Rect(x + 1, 85, 178, 3), color);
            p.disc_aa((x + 26) as f32, 115., 15., color);
            center(
                p,
                (x + 26) as f32,
                103.,
                16,
                &format!("{}", m + 1),
                BACKGROUND,
            );
            // The value keeps its sign and percent within the room left of
            // the polarity badge; only its size steps down ("+100%" at 28
            // crossed "+/-" on the device).
            let value = c.percent(c.value);
            let badge = if c.bipolar { "+/-" } else { "↑" };
            let room = 116. - p.width_in(Face::Bold, badge, 18).ceil() - 8.;
            let size = [28, 24, 20, 18]
                .into_iter()
                .find(|s| p.width_in(Face::Bold, &value, *s) <= room)
                .unwrap_or(18);
            p.text_in(
                Face::Bold,
                x + 50,
                98 + (28 - size as i32) / 2,
                size,
                &value,
                if self.macro_field_state(m * 3) != FieldState::Normal {
                    VALUE_FOCUS
                } else {
                    INK
                },
            );
            p.text_right(Face::Bold, x + 166, 101, 18, badge, color);
            self.macro_hit(m * 3, Rect(x, 84, 180, 282));
            for row in 0..4 {
                let y = 144 + row as i32 * 26;
                let route = c.routes[row];
                if let Some(t) = route.target {
                    if t.0 >= 9 {
                        glyph(
                            p,
                            (x + 10) as f32,
                            (y + 2) as f32,
                            if t.0 < 16 {
                                2
                            } else if t.0 < 21 {
                                0
                            } else {
                                1
                            },
                            INK2,
                        );
                    } else {
                        p.disc_aa((x + 16) as f32, (y + 9) as f32, 2.5, INK2);
                    }
                    let name = t.name();
                    let compact = ["Resonate ", "Drift ", "Scatter "]
                        .iter()
                        .find_map(|prefix| name.strip_prefix(prefix))
                        .unwrap_or(name);
                    p.fit_in(Face::Bold, x + 28, y, 16, 108, compact, INK);
                    let (lo, hi, _) = t.range();
                    super::components::draw_bipolar(
                        p,
                        Rect(x + 144, y + 9, 26, 3),
                        route.amount / (hi - lo),
                        color,
                    );
                } else {
                    for xx in (x + 16..x + 164).step_by(7) {
                        p.rect(Rect(xx, y + 10, 2, 1), OUTLINE);
                    }
                }
            }
            self.slider_legend(p, (x + 150) as f32, 232., ["A", "D", "S", "R"][m]);
            // The caption sits above the trace box, which the whole bipolar
            // range of the live trace fills (it crossed the caption at +74%).
            self.macro_trace(p, m, Rect(x + 10, 276, 128, 86), c);
            p.fit_in(
                Face::Condensed,
                x + 16,
                255,
                13,
                120,
                &if c.lfo.enabled {
                    format!("{} · {:.2} Hz", SHAPES[c.lfo.shape], c.lfo.rate)
                } else {
                    "LFO off".to_string()
                },
                INK2,
            );
            p.text(x + 14, 368, 16, "Live", INK2);
            p.text_right(
                Face::Bold,
                x + 166,
                368,
                16,
                &c.percent(self.macro_output(m)),
                color,
            );
            p.rect(Rect(x + 1, 390, 178, 1), RULE);
            p.rect(Rect(x + 90, 391, 1, 26), RULE);
            center(p, (x + 45) as f32, 394., 16, "Routes", INK2);
            center(p, (x + 135) as f32, 394., 16, "LFO", INK2);
            self.macro_hit(m * 3 + 1, Rect(x, 390, 90, 28));
            self.macro_hit(m * 3 + 2, Rect(x + 90, 390, 90, 28));
            self.macro_focus(p, m * 3, Rect(x + 46, 94, 126, 40));
            self.macro_focus(p, m * 3 + 1, Rect(x + 3, 393, 84, 22));
            self.macro_focus(p, m * 3 + 2, Rect(x + 93, 393, 84, 22));
            if mapping.is_some_and(|s| s != m) {
                p.dim(r, 0.4);
            }
            // The focused field's own brackets mark focus; the card is only
            // framed while it is the macro being mapped.
            if mapping == Some(m) {
                brackets(p, r, AMBER);
            }
        }
        if let (Some(m), Some(t)) = (mapping, self.rack_ui.mapping_target) {
            let c = &bank.0[m];
            let amount = c
                .routes
                .iter()
                .find(|r| r.target == Some(t))
                .map_or(0., |r| r.amount);
            let color = MACRO_COLORS[m];
            let r = Rect(212, 250, 572, 108);
            p.round_rect(r, 5, AMBER);
            p.round_rect(Rect(214, 252, 568, 104), 4, BACKGROUND);
            p.text_in(Face::Bold, 230, 260, 20, &format!("Macro {}", m + 1), color);
            p.text(332, 260, 20, &format!("-> {}", t.name()), INK);
            p.text_right(
                Face::Bold,
                764,
                257,
                28,
                &format!("<{}>", t.depth_text(amount)),
                AMBER,
            );
            let (lo, hi, _) = t.range();
            super::components::draw_bipolar(p, Rect(240, 302, 516, 3), amount / (hi - lo), AMBER);
            let base = self.macro_base(t);
            p.text(
                230,
                317,
                16,
                &format!(
                    "{} {} -> {} at full macro",
                    t.name(),
                    t.text(base),
                    t.text((base + amount).clamp(lo, hi))
                ),
                INK2,
            );
        }
    }
    fn macro_detail_header(&mut self, p: &mut Painter, m: usize) {
        p.text_in(
            Face::Bold,
            16,
            55,
            20,
            &format!("Macro {}", m + 1),
            MACRO_COLORS[m],
        );
        let c = &self.patch().macros.0[m];
        p.text(
            170,
            58,
            16,
            if c.bipolar {
                "Bipolar +/-"
            } else {
                "Unipolar ↑"
            },
            INK2,
        );
        p.text_right(
            Face::Bold,
            784,
            55,
            16,
            &format!(
                "Manual {}   Live {}",
                c.percent(c.value),
                c.percent(self.macro_output(m))
            ),
            INK,
        );
    }
    fn draw_macro_routes(&mut self, p: &mut Painter, m: usize) {
        self.macro_detail_header(p, m);
        let c = self.patch().macros.0[m].clone();
        let color = MACRO_COLORS[m];
        for row in 0..4 {
            let y = 126. + 78. * row as f32;
            let route = c.routes[row];
            let target = match self.macro_shown(row * 2) as usize {
                0 => None,
                n => Some(Target(n - 1)),
            };
            let amount = if target != route.target {
                // Committing a new destination starts with zero depth.
                0.
            } else if self.macros_ui.focus == row * 2 + 1 {
                self.macro_shown(row * 2 + 1)
            } else {
                route.amount
            };
            let fraction = target.map_or(0.5, |t| {
                let (lo, hi, _) = t.range();
                0.5 + amount / (hi - lo) * 0.5
            });
            knob(
                p,
                Knob {
                    caption_width: 0.,
                    unit: "",
                    x: 48.,
                    y,
                    r: 24.,
                    base: fraction,
                    live: None,
                    zero: Some(0.5),
                    label: "",
                    value: "",
                    value_color: INK,
                    arcs: vec![],
                    focus: None,
                    legend: ["A", "D", "S", "R"][row],
                },
            );
            if let Some(t) = target {
                p.fit_in(
                    Face::Bold,
                    92,
                    y as i32 - 24,
                    20,
                    226,
                    t.name(),
                    if self.macro_field_state(row * 2) != FieldState::Normal {
                        VALUE_FOCUS
                    } else {
                        INK
                    },
                );
                p.text_right(
                    Face::Bold,
                    392,
                    y as i32 - 23,
                    20,
                    &t.depth_text(amount),
                    if self.macro_field_state(row * 2 + 1) != FieldState::Normal {
                        VALUE_FOCUS
                    } else {
                        color
                    },
                );
                let base = self.macro_base(t);
                let (lo, hi, _) = t.range();
                p.fit_in(
                    Face::Condensed,
                    92,
                    y as i32 + 8,
                    16,
                    290,
                    &format!(
                        "{} -> {}",
                        t.text(base),
                        t.text((base + amount).clamp(lo, hi))
                    ),
                    INK2,
                );
            } else {
                p.text(
                    92,
                    y as i32 - 24,
                    20,
                    "Empty",
                    if self.macro_field_state(row * 2) != FieldState::Normal {
                        VALUE_FOCUS
                    } else {
                        INK3
                    },
                );
            }
            for (f, r) in [
                (row * 2, Rect(86, y as i32 - 30, 230, 34)),
                (row * 2 + 1, Rect(318, y as i32 - 30, 82, 34)),
            ] {
                if f % 2 == 0 || target.is_some() {
                    self.macro_focus(p, f, r);
                    self.macro_hit(f, r);
                }
            }
        }
        p.stroke_aa(&[(408., 92.), (408., 410.)], 1., RULE);
        p.text_in(Face::Bold, 424, 101, 16, "LFO", INK);
        led(p, 472., 112., self.macro_shown(11), BLUE, 4.);
        self.macro_hit(11, Rect(420, 98, 98, 30));
        self.macro_focus(p, 11, Rect(420, 98, 98, 30));
        for n in 0..6 {
            let r = Rect(550 + n * 38, 98, 32, 26);
            self.draw_wave_tile(
                p,
                r,
                n as usize,
                c.lfo.shape == n as usize,
                self.macros_ui.grab.is_some()
                    && self.macros_ui.focus == 12
                    && self.macro_shown(12) as usize == n as usize,
            );
            self.macro_hit(12, r);
        }
        self.macro_trace(p, m, Rect(424, 144, 300, 158), &c);
        self.slider_legend(p, 482., 308., "Sides");
        self.slider_legend(p, 668., 308., "Tilt");
        self.macro_focus(p, 12, Rect(546, 94, 232, 34));
        self.macro_hit(13, Rect(420, 326, 154, 34));
        self.macro_focus(p, 13, Rect(420, 326, 154, 34));
        self.macro_hit(14, Rect(602, 326, 172, 34));
        self.macro_focus(p, 14, Rect(602, 326, 172, 34));
        p.text(424, 333, 16, "Rate", INK2);
        p.text_right(
            Face::Bold,
            566,
            333,
            20,
            &format!("{:.2} Hz", c.lfo.rate),
            if self.macro_field_state(13) != FieldState::Normal {
                VALUE_FOCUS
            } else {
                INK
            },
        );
        p.text(608, 333, 16, "Depth", INK2);
        p.text_right(
            Face::Bold,
            768,
            333,
            20,
            &format!("{:.0}%", c.lfo.depth),
            if self.macro_field_state(14) != FieldState::Normal {
                VALUE_FOCUS
            } else {
                INK
            },
        );
        if c.lfo.shape == crate::macros::RANDOM_SHAPE {
            legend(p, 600, 274, "Regenerate");
            self.macro_hit(15, Rect(598, 272, 170, 26));
            self.macro_focus(p, 15, Rect(598, 272, 170, 26));
        }
        for (f, r, label) in [
            (
                8,
                Rect(424, 377, 106, 30),
                if self.macro_shown(8) > 0. {
                    "Bipolar"
                } else {
                    "Unipolar"
                },
            ),
            (9, Rect(540, 377, 106, 30), "LFO >"),
            (10, Rect(658, 377, 110, 30), "Macros"),
        ] {
            let focused = self.macro_field_state(f) != FieldState::Normal;
            super::components::action_button(p, r, label, focused);
            self.macro_focus(p, f, r);
            self.macro_hit(f, r);
        }
    }
    fn draw_macro_lfo(&mut self, p: &mut Painter, m: usize) {
        self.macro_detail_header(p, m);
        let c = self.patch().macros.0[m].clone();
        let enabled = self.macro_shown(0) > 0.;
        let shape = self.macro_shown(1) as usize;
        plate(p, Rect(16, 92, 768, 326), "LFO", None);
        led(p, 88., 113., f32::from(enabled), BLUE, 4.);
        self.macro_hit(0, Rect(24, 98, 120, 30));
        self.macro_focus(p, 0, Rect(24, 98, 120, 30));
        for n in 0..6 {
            let r = Rect(250 + n * 78, 100, 70, 34);
            self.draw_wave_tile(
                p,
                r,
                n as usize,
                c.lfo.shape == n as usize,
                shape == n as usize && self.macros_ui.grab.is_some(),
            );
            self.macro_hit(1, r);
        }
        self.macro_focus(p, 1, Rect(246, 97, 470, 40));
        self.macro_trace(p, m, Rect(40, 152, 488, 164), &c);
        for (f, id, x, value, base) in [
            (
                2,
                "Rate",
                610.,
                format!("{:.2}", c.lfo.rate),
                (c.lfo.rate / 0.01).ln() / 500_f32.ln(),
            ),
            (
                3,
                "Depth",
                730.,
                format!("{:.0}%", c.lfo.depth),
                c.lfo.depth / 100.,
            ),
        ] {
            knob(
                p,
                Knob {
                    caption_width: 0.,
                    unit: "",
                    x,
                    y: 244.,
                    r: 32.,
                    base,
                    live: None,
                    zero: None,
                    label: id,
                    value: &value,
                    value_color: if self.macro_field_state(f) != FieldState::Normal {
                        VALUE_FOCUS
                    } else {
                        INK
                    },
                    arcs: vec![],
                    focus: match self.macro_field_state(f) {
                        FieldState::Focused => Some(VALUE_FOCUS),
                        FieldState::Grabbed => Some(VALUE_FOCUS),
                        _ => None,
                    },
                    legend: if f == 2 { "Sides" } else { "Tilt" },
                },
            );
            self.macro_hit(f, Rect(x as i32 - 50, 190, 100, 120));
        }
        let random = shape == crate::macros::RANDOM_SHAPE;
        if random {
            legend(p, 40, 365, "Regenerate");
            self.macro_hit(4, Rect(36, 356, 160, 42));
            self.macro_focus(p, 4, Rect(36, 356, 160, 42));
        }
        let back = if random { 5 } else { 4 };
        let back_focused = self.macro_field_state(back) != FieldState::Normal;
        super::components::action_button(
            p,
            Rect(618, 362, 144, 30),
            self.macro_lfo_back_label(),
            back_focused,
        );
        self.macro_hit(back, Rect(610, 356, 160, 42));
        self.macro_focus(p, back, Rect(610, 356, 160, 42));
    }
    pub(super) fn draw_wave_tile(
        &self,
        p: &mut Painter,
        r: Rect,
        wave: usize,
        selected: bool,
        pending: bool,
    ) {
        p.round_rect(
            r,
            3,
            if pending {
                AMBER
            } else if selected {
                INK2
            } else {
                CAP_EDGE
            },
        );
        p.round_rect(
            Rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2),
            2,
            if selected { BLUE_WASH } else { CAP },
        );
        let points = (0..=24)
            .map(|n| {
                let t = n as f32 / 24.;
                let v = match wave {
                    0 => (t * std::f32::consts::TAU).sin(),
                    1 => 1. - 4. * (t - 0.5).abs(),
                    2 => 2. * t - 1.,
                    3 => 1. - 2. * t,
                    4 => {
                        if t < 0.5 {
                            1.
                        } else {
                            -1.
                        }
                    }
                    _ => [0., 0.7, -0.3, 0.9, -0.7, 0.3][(n / 5).min(5)],
                };
                (
                    r.0 as f32 + 5. + t * (r.2 - 10) as f32,
                    r.1 as f32 + r.3 as f32 / 2. - v * (r.3 - 10) as f32 / 2.,
                )
            })
            .collect::<Vec<_>>();
        p.stroke_aa(
            &points,
            1.7,
            if pending {
                AMBER
            } else if selected {
                INK
            } else {
                INK3
            },
        );
    }
    pub(super) fn draw_macros(&mut self, p: &mut Painter) {
        self.macro_context_check();
        match self.macros_ui.view {
            View::Overview => self.draw_macro_overview(p),
            View::Routes(m) => self.draw_macro_routes(p, m),
            View::Lfo(m) => self.draw_macro_lfo(p, m),
        }
    }
}
