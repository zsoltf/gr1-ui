//! Macro graphics: stable source identities, manual anchors and applied output.
use super::components::{draw_field, Field, FieldState};
use super::macros_ui::View;
use super::*;
use crate::macros::{Macro, Target, RANDOM_SHAPE, SHAPES};

fn curve_window(control: &Macro, seconds: f64) -> (f64, f64) {
    let rate = control.lfo.rate as f64;
    let cycle = (seconds * rate).floor();
    (cycle / rate, 1. / rate)
}

fn output_curve(
    p: &mut Painter,
    r: Rect,
    control: &Macro,
    seconds: f64,
    color: Color,
    source: usize,
) {
    let (start, span) = curve_window(control, seconds);
    let mut previous = None;
    for x in 0..r.2 {
        let time = start + x as f64 / (r.2 - 1).max(1) as f64 * span;
        let output = control.output(time, source);
        let point = (
            r.0 + x,
            r.1 + r.3 - 1 - ((r.3 - 2) as f32 * control.fraction(output)).round() as i32,
        );
        if let Some((px, py)) = previous {
            p.line(px, py, point.0, point.1, color);
            p.line(px, py + 1, point.0, point.1 + 1, color);
        }
        previous = Some(point);
    }
    if control.lfo.enabled {
        let phase = ((seconds - start) / span).clamp(0., 1.) as f32;
        let x = r.0 + (phase * (r.2 - 7) as f32).round() as i32 + 3;
        let y = r.1 + r.3
            - 1
            - ((r.3 - 2) as f32 * control.fraction(control.output(seconds, source))).round() as i32;
        p.disc(x as f32, y.clamp(r.1 + 3, r.1 + r.3 - 3) as f32, 3., INK);
    }
}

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
    fn macro_field(
        &mut self,
        p: &mut Painter,
        index: usize,
        r: Rect,
        label: &str,
        value: String,
        dim: bool,
    ) {
        let mut f = Field::plain(label, value);
        f.state = self.macro_field_state(index);
        f.dim = dim;
        draw_field(p, r, &f);
        self.macro_hit(index, r);
    }
    fn macro_button(&mut self, p: &mut Painter, index: usize, r: Rect, label: &str) {
        let focused = !self.patch_ui.on_strip
            && !self.assignment_input().held()
            && self.macros_ui.focus == index;
        p.round_rect(r, 3, if focused { BLUE_WASH } else { WELL });
        p.outline(
            r,
            if focused { 2 } else { 1 },
            if focused { BLUE } else { OUTLINE },
        );
        p.fit_in(Face::Bold, r.0 + 10, r.1 + 11, 18, r.2 - 16, label, INK);
        self.macro_hit(index, r);
    }
    fn macro_heading(&self, p: &mut Painter, index: Option<usize>, section: &str) {
        if let Some(m) = index {
            p.text_in(Face::Bold, 16, 54, 22, &format!("Macro {}", m + 1), INK);
            p.text_in(Face::Condensed, 164, 57, 20, section, INK2);
        } else {
            p.text_in(
                Face::Bold,
                16,
                54,
                24,
                if self.assignment_source().is_some() {
                    "Mapping macros"
                } else {
                    "Performance macros"
                },
                INK,
            );
            p.text_right(
                Face::Condensed,
                784,
                58,
                18,
                if self.assignment_source().is_some() {
                    "Select \u{b1}    Patch to keep"
                } else {
                    "Patch to map"
                },
                INK2,
            );
        }
    }
    fn draw_macro_overview(&mut self, p: &mut Painter) {
        self.macro_heading(p, None, "");
        let bank = self.patch().macros.clone();
        let seconds = self.macro_seconds();
        for (m, control) in bank.0.iter().enumerate() {
            let x = 16 + m as i32 * 196;
            let color = MACRO_COLORS[m];
            let index = m * 3;
            let state = self.macro_field_state(index);
            let mapping = self.assignment_source() == Some(m);
            let card = Rect(x, 92, 180, 262);
            p.round_rect(
                card,
                4,
                if state == FieldState::Grabbed || mapping {
                    AMBER_WASH
                } else {
                    WELL
                },
            );
            p.outline(
                card,
                if state == FieldState::Normal && !mapping {
                    1
                } else {
                    2
                },
                if mapping {
                    AMBER
                } else {
                    match state {
                        FieldState::Normal => OUTLINE,
                        FieldState::Focused => BLUE,
                        FieldState::Grabbed => AMBER,
                    }
                },
            );
            p.rect(Rect(x + 1, 93, 178, 3), color);
            p.text_in(
                Face::Bold,
                x + 12,
                103,
                20,
                &format!("Macro {}", m + 1),
                INK,
            );
            p.text_right(
                Face::Bold,
                x + 168,
                106,
                18,
                if control.bipolar {
                    "\u{b1}"
                } else {
                    "\u{2192}"
                },
                color,
            );
            let value = if state == FieldState::Grabbed {
                format!("<{}>", control.percent(control.value))
            } else {
                control.percent(control.value)
            };
            p.fit_in(
                Face::Bold,
                x + 12,
                131,
                28,
                156,
                &value,
                if state == FieldState::Grabbed {
                    AMBER
                } else {
                    INK
                },
            );
            p.text_in(Face::Condensed, x + 12, 163, 16, "Manual", INK2);
            let output = control.output(seconds, self.parts[self.part] * 4 + m);
            p.text_right(
                Face::Condensed,
                x + 168,
                163,
                16,
                &format!("Live {}", control.percent(output)),
                INK2,
            );
            let meter = Rect(x + 12, 184, 156, 4);
            if control.bipolar {
                super::components::draw_bipolar(p, meter, output / 100., color);
            } else {
                p.rect(meter, OUTLINE);
                p.rect(
                    Rect(
                        meter.0,
                        meter.1,
                        (output / 100. * meter.2 as f32).round() as i32,
                        meter.3,
                    ),
                    color,
                );
            }
            let manual_x =
                meter.0 + (control.fraction(control.value) * (meter.2 - 1) as f32).round() as i32;
            p.rect(Rect(manual_x - 1, meter.1 - 3, 2, 10), INK);
            let targets: Vec<_> = control.routes.iter().filter_map(|r| r.target).collect();
            if targets.is_empty() {
                p.text_in(Face::Condensed, x + 12, 198, 20, "No targets", INK2);
            } else {
                for (row, target) in targets.iter().enumerate() {
                    let y = 198 + row as i32 * 25;
                    p.round_rect(Rect(x + 10, y, 160, 24), 2, RAISED);
                    p.rect(Rect(x + 10, y + 4, 3, 16), color);
                    p.fit_in(Face::Bold, x + 20, y, 21, 144, target.name(), INK);
                }
            }
            let graph_y = 198 + targets.len().max(1) as i32 * 25 + 7;
            let graph = Rect(x + 12, graph_y, 156, 330 - graph_y);
            p.round_rect(graph, 2, BACKGROUND);
            let zero = if control.bipolar {
                graph.1 + graph.3 / 2
            } else {
                graph.1 + graph.3 - 1
            };
            p.line(graph.0, zero, graph.0 + graph.2 - 1, zero, RULE);
            output_curve(
                p,
                graph,
                control,
                seconds,
                color,
                self.parts[self.part] * 4 + m,
            );
            p.fit_in(
                Face::Condensed,
                x + 12,
                335,
                14,
                94,
                if control.lfo.enabled {
                    SHAPES[control.lfo.shape]
                } else {
                    "LFO off"
                },
                INK2,
            );
            if control.lfo.enabled {
                p.text_right(
                    Face::Condensed,
                    x + 168,
                    335,
                    14,
                    &format!("{:.2} Hz", control.lfo.rate),
                    INK2,
                );
            }
            self.macro_hit(index, card);
            self.macro_button(p, index + 1, Rect(x, 362, 104, 38), "Routes");
            self.macro_button(p, index + 2, Rect(x + 112, 362, 68, 38), "LFO");
        }
    }
    fn draw_macro_routes(&mut self, p: &mut Painter, m: usize) {
        self.macro_heading(p, Some(m), "Routes");
        p.text_right(
            Face::Condensed,
            770,
            58,
            18,
            if self.macro_shown(8) > 0. {
                "Offset at +100%"
            } else {
                "Offset at 100%"
            },
            INK2,
        );
        let bank = self.patch().macros.clone();
        let offsets = bank.offsets(self.macro_seconds(), self.parts[self.part]);
        for row in 0..4 {
            let f = row * 2;
            let y = 94 + row as i32 * 59;
            let target = match self.macro_shown(f) as usize {
                0 => None,
                n => Some(Target(n - 1)),
            };
            self.macro_field(
                p,
                f,
                Rect(16, y, 376, 38),
                &format!("Target {}", row + 1),
                target.map_or("None", Target::name).into(),
                false,
            );
            let route = bank.0[m].routes[row];
            let text = route
                .target
                .map(|t| {
                    format!(
                        "{}{}",
                        if route.amount >= 0. { "+" } else { "" },
                        t.text(route.amount)
                    )
                })
                .unwrap_or_else(|| "--".into());
            self.macro_field(
                p,
                f + 1,
                Rect(408, y, 376, 38),
                "Offset",
                text,
                route.target.is_none(),
            );
            if let Some(t) = route.target {
                let (lo, hi, _) = t.range();
                super::components::draw_bipolar(
                    p,
                    Rect(422, y + 32, 348, 3),
                    route.amount / (hi - lo),
                    MACRO_COLORS[m],
                );
                let base = self.macro_base(t);
                let (lo, hi, _) = t.range();
                let effective = if offsets[t.0] == 0. {
                    base
                } else {
                    (base + offsets[t.0]).clamp(lo, hi)
                };
                p.fit_in(
                    Face::Condensed,
                    28,
                    y + 39,
                    17,
                    352,
                    &format!("Base {}  \u{2192}  {}", t.text(base), t.text(effective)),
                    INK2,
                );
                let rail = Rect(422, y + 46, 348, 4);
                p.rect(rail, OUTLINE);
                let at = |value: f32| {
                    rail.0
                        + (if lo > 0. && hi / lo >= 1000. {
                            (value.clamp(lo, hi) / lo).ln() / (hi / lo).ln()
                        } else {
                            ((value - lo) / (hi - lo)).clamp(0., 1.)
                        } * (rail.2 - 4) as f32)
                            .round() as i32
                        + 2
                };
                let (a, b) = (at(base), at(effective));
                p.rect(
                    Rect(a.min(b), rail.1, (a - b).abs().max(2), 4),
                    MACRO_COLORS[m],
                );
                p.rect(Rect(a - 1, rail.1 - 3, 2, 10), INK);
                p.disc(b as f32, (rail.1 + 2) as f32, 3., MACRO_COLORS[m]);
            }
        }
        let l = bank.0[m].lfo;
        self.macro_field(
            p,
            8,
            Rect(16, 350, 244, 42),
            "Polarity",
            if self.macro_shown(8) > 0. {
                "Bipolar"
            } else {
                "Unipolar"
            }
            .into(),
            false,
        );
        self.macro_field(
            p,
            9,
            Rect(268, 350, 244, 42),
            "LFO",
            if l.enabled {
                format!("{} / {:.2} Hz", SHAPES[l.shape], l.rate)
            } else {
                "Off".into()
            },
            false,
        );
        self.macro_field(
            p,
            10,
            Rect(528, 350, 256, 42),
            "Back",
            "Macros".into(),
            false,
        );
    }
    fn draw_macro_lfo(&mut self, p: &mut Painter, m: usize) {
        self.macro_heading(p, Some(m), "LFO");
        let control = self.patch().macros.0[m].clone();
        let seconds = self.macro_seconds();
        let enabled = self.macro_shown(0) > 0.;
        let shape = self.macro_shown(1) as usize;
        let fields = [
            ("LFO", if enabled { "On".into() } else { "Off".into() }),
            ("Shape", SHAPES[shape].into()),
            ("Rate", format!("{:.2} Hz", control.lfo.rate)),
            ("Depth", format!("{:.0}%", control.lfo.depth)),
        ];
        for (f, (label, value)) in fields.into_iter().enumerate() {
            self.macro_field(
                p,
                f,
                Rect(16, 94 + f as i32 * 60, 324, 42),
                label,
                value,
                false,
            );
        }
        if shape == RANDOM_SHAPE {
            self.macro_button(p, 4, Rect(16, 334, 156, 42), "Regenerate");
            self.macro_field(
                p,
                5,
                Rect(184, 334, 156, 42),
                "Back",
                self.macro_lfo_back_label().into(),
                false,
            );
        } else {
            self.macro_field(
                p,
                4,
                Rect(16, 334, 324, 42),
                "Back",
                self.macro_lfo_back_label().into(),
                false,
            );
        }
        let color = MACRO_COLORS[m];
        p.text_in(Face::Bold, 370, 96, 22, SHAPES[shape], INK);
        let preview = enabled != control.lfo.enabled || shape != control.lfo.shape;
        p.text_right(
            Face::Condensed,
            770,
            100,
            18,
            if preview {
                "Preview"
            } else if enabled {
                "Running"
            } else {
                "Off"
            },
            INK2,
        );
        let plot = Rect(370, 144, 400, 164);
        p.round_rect(plot, 3, WELL);
        let labels = if control.bipolar {
            ["+100", "0", "-100"]
        } else {
            ["100", "50", "0"]
        };
        for (value, label) in [(0., labels[0]), (0.5, labels[1]), (1., labels[2])] {
            let y = plot.1 + 2 + (value * (plot.3 - 5) as f32) as i32;
            p.line(plot.0 + 30, y, plot.0 + plot.2 - 8, y, RULE);
            p.text_in(Face::Condensed, plot.0 + 5, y - 7, 14, label, INK2);
        }
        let graph = Rect(408, 151, 350, 148);
        // A muted shape preview remains visible even while the LFO is off;
        // the colored curve is the macro's clamped output, including its base.
        let candidate = Macro {
            lfo: crate::macros::Lfo {
                enabled,
                shape,
                ..control.lfo
            },
            ..control.clone()
        };
        let (start, span) = curve_window(&candidate, seconds);
        let mut previous = None;
        for x in 0..graph.2 {
            let time = start + x as f64 / (graph.2 - 1) as f64 * span;
            let y = graph.1
                + ((1. - candidate.lfo.wave(time, self.parts[self.part] * 4 + m))
                    * 0.5
                    * (graph.3 - 2) as f32)
                    .round() as i32;
            if let Some((px, py)) = previous {
                p.line(px, py, graph.0 + x, y, INK3);
            }
            previous = Some((graph.0 + x, y));
        }
        let baseline = graph.1 + graph.3
            - 1
            - ((graph.3 - 2) as f32 * control.fraction(control.value)).round() as i32;
        for x in (graph.0..graph.0 + graph.2).step_by(12) {
            p.rect(Rect(x, baseline, 5, 1), INK2);
        }
        output_curve(
            p,
            graph,
            &candidate,
            seconds,
            if preview { AMBER } else { color },
            self.parts[self.part] * 4 + m,
        );
        p.text_in(Face::Condensed, 370, 319, 17, "Shape", INK2);
        p.rect(Rect(429, 327, 22, 2), INK3);
        p.text_in(Face::Condensed, 477, 319, 17, "Output", INK);
        p.rect(Rect(547, 327, 24, 3), color);
        p.text_in(
            Face::Bold,
            370,
            354,
            28,
            &format!(
                "Live {}",
                control.percent(control.output(seconds, self.parts[self.part] * 4 + m))
            ),
            INK,
        );
        p.text_right(
            Face::Condensed,
            770,
            361,
            18,
            &format!("Manual {}", control.percent(control.value)),
            INK2,
        );
    }
    pub(super) fn draw_macros(&mut self, p: &mut Painter) {
        self.macro_context_check();
        match self.macros_ui.view {
            View::Overview => {
                self.draw_macro_overview(p);
                self.draw_assignment(p);
            }
            View::Routes(m) => self.draw_macro_routes(p, m),
            View::Lfo(m) => self.draw_macro_lfo(p, m),
        }
    }
}
