//! Shared instrument furniture. These primitives have no product state.
use super::*;
use crate::appearance::DialStyle;
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Ui {
    pub last_panel_forward: Option<(i32, i32, Option<i32>)>,
    pub preview_wave: Option<(String, Option<Vec<(f32, f32)>>)>,
    pub input: super::rack_input::Context,
    pub mapping_target: Option<crate::macros::Target>,
    pub macros: VecDeque<[f32; 4]>,
    pub rings: VecDeque<[f32; 7]>,
    pub sampled: Option<Instant>,
    pub beads: VecDeque<f32>,
    pub beads_revision: u64,
    pub last_beads: [Option<f32>; 3],
    pub beads_at: Option<Instant>,
    #[cfg(test)]
    pub frame_time: Option<Instant>,
    pub picture: Option<RingsPicture>,
    pub character: super::motion_draw::Character,
    pub picture_key: [f32; 10],
}
#[derive(Clone, Copy)]
pub(super) struct RingsPicture {
    pub values: [f32; 4],
    pub shade: f32,
}
impl App {
    pub(super) fn prepare_rings_picture(&mut self) {
        // Configured diagram, never an instantaneous sound/output depiction.
        let key = [
            "rings_structure",
            "rings_brightness",
            "rings_damping",
            "rings_position",
            "rings_note",
            "rings_mix",
            "rings_width",
            "rings_enabled",
            "rings_bypass",
            "rings_model",
        ]
        .map(|id| self.get(id));
        if self.rack_ui.picture.is_none() || self.rack_ui.picture_key != key {
            self.rack_ui.picture = Some(RingsPicture {
                values: [key[0] / 100., key[1] / 100., key[2] / 100., key[3] / 100.],
                shade: if key[7] > 0. && key[8] == 0. { 0.5 } else { 0. },
            });
            self.rack_ui.picture_key = key;
        }
    }
    pub(super) fn slider_legend(&self, p: &mut Painter, x: f32, y: f32, name: &str) {
        let position = ["A", "D", "S", "R", "Sides", "Tilt", "Curve"]
            .iter()
            .position(|s| *s == name)
            .and_then(|n| {
                self.assignment_input()
                    .raw(super::rack_input::SLIDERS[n] as usize)
            })
            .map(crate::panel::native_fader_fraction);
        context_legend(p, x, y, name, position);
    }
    pub(super) fn rack_effective(&self, id: &str) -> f32 {
        if let Some(v) = self.instance_value(id) {
            if let Some(t) = crate::motion::target_index(id) {
                let node = self.audio_ui.instance.unwrap();
                let offset = self.envelope_value() * self.shared.motion.envelope.depth(node, t)
                    + (0..8)
                        .map(|s| {
                            self.motion_ui.cv[s] * self.shared.motion.instance_depth(node, t, s)
                        })
                        .sum::<f32>();
                let (lo, hi, _) = crate::motion::target_range(t);
                return (v + offset).clamp(lo, hi);
            }
            return v;
        }
        #[cfg(test)]
        let _scope = crate::draw::tests::measure_profile(&self.render_profile, 22);

        if let Some(v) = self.motion_effective(id) {
            return v;
        }
        let base = self.get(id);
        let Some(t) = (0..crate::macros::Target::COUNT)
            .map(crate::macros::Target)
            .find(|t| t.id() == id)
        else {
            return base;
        };
        let offsets = if t.0 < crate::macros::Target::NATIVE_COUNT {
            if self.macro_active() {
                self.patch()
                    .macros
                    .offsets(self.macro_seconds(), self.parts[self.part])
            } else {
                [0.; crate::macros::Target::COUNT]
            }
        } else {
            self.shared_macro_offsets()
        };
        let (lo, hi, _) = t.range();
        (base + offsets[t.0]).clamp(lo, hi)
    }
    pub(super) fn macro_active(&self) -> bool {
        self.parts
            .iter()
            .zip(self.enabled)
            .any(|(slot, on)| on && *slot == self.parts[self.part])
    }
    pub(super) fn macro_output(&self, m: usize) -> f32 {
        if self.macro_active() {
            self.patch().macros.0[m].output(self.macro_seconds(), self.parts[self.part] * 4 + m)
        } else {
            0.
        }
    }
    pub(super) fn rack_frame(&mut self) {
        let now = self
            .demo_clock
            .map(|t| self.demo_started + Duration::from_secs_f32(t))
            .unwrap_or_else(Instant::now);
        #[cfg(test)]
        let now = self.rack_ui.frame_time.unwrap_or(now);
        let cv = self.motion_ui.cv;
        // ABI3 has CV only, not emitted clocks or the DejaVu sequence head.
        // This is a timed history of observed values, never a DSP-step counter.
        if self.get("rings_enabled") > 0.
            && self.get("motion_marbles_enabled") > 0.
            && self
                .rack_ui
                .beads_at
                .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(125))
        {
            self.rack_ui.beads_at = Some(now);
            for n in 0..3 {
                let value = cv[n + 4];
                if self.rack_ui.last_beads[n].is_none_or(|last| (value - last).abs() >= 2. / 128.) {
                    self.rack_ui.last_beads[n] = Some(value);
                    self.rack_ui.beads.push_back(value);
                    self.rack_ui.beads_revision = self.rack_ui.beads_revision.wrapping_add(1);
                }
            }
            while self.rack_ui.beads.len() > 360 {
                self.rack_ui.beads.pop_front();
            }
        }
        if self
            .rack_ui
            .sampled
            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(33))
        {
            self.rack_ui.sampled = Some(now);
            let outputs = std::array::from_fn(|m| self.macro_output(m));
            self.rack_ui.macros.push_back(outputs);
            self.rack_ui
                .rings
                .push_back(self.motion_ui.effective.unwrap_or([0.; 7]));
            while self.rack_ui.macros.len() > 800 {
                self.rack_ui.macros.pop_front();
            }
            while self.rack_ui.rings.len() > 800 {
                self.rack_ui.rings.pop_front();
            }
        }
    }
    pub(super) fn context_physical(&self, b: super::rack_input::Binding) -> Option<f32> {
        let n = self
            .rack_ui
            .input
            .bindings
            .iter()
            .position(|item| *item == Some(b))?;
        if self.rack_ui.input.ready[n] {
            None
        } else {
            self.assignment_input()
                .raw(super::rack_input::SLIDERS[n] as usize)
                .map(crate::panel::native_fader_fraction)
        }
    }
    pub(super) fn draw_rack_glance(&self, p: &mut Painter) {
        glyph(p, 268., 440., 2, INK2);
        let model = self.field_text(self.setting_index("rings_model"), self.get("rings_model"));
        p.fit_in(Face::Condensed, 294, 434, 16, 110, &model, INK2);
        if self.get("rings_enabled") == 0. {
            p.text(294, 453, 13, "Off", INK3);
        }
        for (bank, x) in [(0, 414.), (1, 510.)] {
            glyph(p, x, 440., bank, source_color(bank * 4));
            for n in 0..4 {
                led(
                    p,
                    x + 28. + 13. * n as f32,
                    450.,
                    (self.motion_ui.cv[bank * 4 + n] + 1.) / 2.,
                    source_color(bank * 4),
                    3.,
                );
            }
        }
        for m in 0..4 {
            let x = 620. + 34. * m as f32;
            let c = &self.patch().macros.0[m];
            let y = 431.;
            p.stroke_aa(&[(x, y), (x, y + 34.)], 3., GROOVE);
            let manual = y + 34. * (1. - c.fraction(c.value));
            p.round_rect(Rect(x as i32 - 7, manual as i32 - 2, 14, 5), 2, CAP);
            p.outline(Rect(x as i32 - 7, manual as i32 - 2, 14, 5), 1, INK2);
            let live = y + 34. * (1. - c.fraction(self.macro_output(m)));
            p.disc_aa(x, live, 3.4, MACRO_COLORS[m]);
        }
        p.text_right(Face::Condensed, 784, 459, 13, "Macros 1-4", INK2);
    }
}
pub(super) fn center(p: &mut Painter, x: f32, y: f32, size: u16, text: &str, color: Color) {
    let w = p.width_in(Face::Bold, text, size);
    p.text_in(
        Face::Bold,
        (x - w * 0.5).round() as i32,
        y.round() as i32,
        size,
        text,
        color,
    );
}
/// Focus: orange corner brackets. While the encoder edits that value the
/// brackets close into a frame; other colors (a red destructive confirm)
/// keep their corners.
pub(super) fn brackets(p: &mut Painter, r: Rect, color: Color) {
    if p.hide_focus && color == VALUE_FOCUS {
        return;
    }
    p.live(|p| {
        let (x, y, w, h) = (r.0 as f32, r.1 as f32, r.2 as f32, r.3 as f32);
        if p.editing && color == VALUE_FOCUS {
            if p.audit.is_some() {
                p.audit_item("frame", r, r.3.max(0) as u16, "");
            }
            p.stroke_aa(
                &[(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)],
                2.,
                color,
            );
            return;
        }
        if p.audit.is_some() && color == VALUE_FOCUS {
            p.audit_item("focus", r, r.3.max(0) as u16, "");
        }
        corner_brackets(p, r, color);
    });
}
/// Open corners only, even while editing: for a container whose inner
/// field carries the edit frame.
pub(super) fn corner_brackets(p: &mut Painter, r: Rect, color: Color) {
    p.live(|p| {
        let (x, y, w, h) = (r.0 as f32, r.1 as f32, r.2 as f32, r.3 as f32);
        let a = 9_f32.min(w / 3.).min(h / 3.);
        for (px, py, sx, sy) in [
            (x, y, 1., 1.),
            (x + w, y, -1., 1.),
            (x, y + h, 1., -1.),
            (x + w, y + h, -1., -1.),
        ] {
            p.stroke_aa(&[(px, py + sy * a), (px, py), (px + sx * a, py)], 2., color);
        }
    });
}
pub(super) fn plate(p: &mut Painter, r: Rect, title: &str, family: Option<usize>) {
    use crate::appearance::PlateStyle;
    let style = p.interface.plate;
    p.layer(&format!("plate:{title}:{family:?}:{style:?}"), r, |p| {
        match style {
            PlateStyle::Classic => {
                p.round_rect(r, 6, PLATE_EDGE);
                p.round_rect(Rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2), 5, PLATE);
                p.circle(
                    (r.0 + r.2 - 9) as f32,
                    (r.1 + r.3 - 9) as f32,
                    2.4,
                    1.,
                    SCREW,
                );
            }
            PlateStyle::Module => {
                // An aluminium module: square corners, a heavy edge and a
                // slotted screw in each corner.
                p.rect(r, PLATE_EDGE);
                p.rect(Rect(r.0 + 2, r.1 + 2, r.2 - 4, r.3 - 4), PLATE);
                for (x, y) in [
                    (r.0 + 9, r.1 + 9),
                    (r.0 + r.2 - 9, r.1 + 9),
                    (r.0 + 9, r.1 + r.3 - 9),
                    (r.0 + r.2 - 9, r.1 + r.3 - 9),
                ] {
                    let (x, y) = (x as f32, y as f32);
                    p.disc_aa(x, y, 3.4, SCREW.mix(0.5));
                    p.circle(x, y, 3.4, 1., SCREW);
                    p.stroke_aa(&[(x - 2.2, y + 1.4), (x + 2.2, y - 1.4)], 1., SCREW);
                }
            }
            PlateStyle::Soft => p.round_rect(r, 12, PLATE),
            PlateStyle::Drawing => {
                // A drawing frame: a thin outline with heavier corner marks
                // and a rule under the title.
                p.outline(r, 1, PLATE_EDGE);
                for (x, y, dx, dy) in [
                    (r.0, r.1, 1, 1),
                    (r.0 + r.2 - 1, r.1, -1, 1),
                    (r.0, r.1 + r.3 - 1, 1, -1),
                    (r.0 + r.2 - 1, r.1 + r.3 - 1, -1, -1),
                ] {
                    let h = Rect(x.min(x + dx * 11), y.min(y + dy), 12, 2);
                    let v = Rect(x.min(x + dx), y.min(y + dy * 11), 2, 12);
                    p.rect(h, INK2);
                    p.rect(v, INK2);
                }
                p.rect(Rect(r.0 + 12, r.1 + 32, r.2 - 24, 1), PLATE_EDGE);
            }
            PlateStyle::Neon => {
                p.round_rect(r, 10, BLUE.mix(0.55));
                p.round_rect(Rect(r.0 + 2, r.1 + 2, r.2 - 4, r.3 - 4), 8, PLATE);
            }
        }
        if let Some(f) = family {
            glyph(
                p,
                (r.0 + 18) as f32,
                (r.1 + 12) as f32,
                f,
                source_color(f * 4),
            );
        }
        p.text_in(
            Face::Bold,
            r.0 + if family.is_some() { 44 } else { 20 },
            r.1 + 9,
            16,
            title,
            INK,
        );
    });
}
pub(super) fn glyph(p: &mut Painter, x: f32, y: f32, family: usize, color: Color) {
    match family {
        0 => p.stroke_aa(
            &[
                (x, y + 15.),
                (x + 5., y + 3.),
                (x + 8., y + 1.),
                (x + 13., y + 15.),
                (x + 18., y + 8.),
            ],
            1.8,
            color,
        ),
        1 => {
            p.circle(x + 3., y + 13., 3., 1.6, color);
            p.circle(x + 10., y + 9., 3.6, 1.6, color);
            p.disc_aa(x + 16., y + 3., 2.4, color);
        }
        _ => {
            p.circle(x + 9., y + 9., 8., 1.6, color);
            p.circle(x + 9., y + 9., 4.5, 1.4, color);
            p.disc_aa(x + 9., y + 9., 1.6, color);
        }
    }
}
pub(super) fn model_icon(p: &mut Painter, x: f32, y: f32, model: usize, color: Color) {
    match model {
        0 => glyph(p, x, y, 2, color),
        1 => {
            for n in 0..4 {
                let xx = x + n as f32 * 5.;
                p.stroke_aa(&[(xx, y), (xx, y + 18.)], 1.5, color);
            }
        }
        _ => {
            let pts = (0..24)
                .map(|n| {
                    let t = n as f32 / 23.;
                    (
                        x + t * 19.,
                        y + 9.
                            + (t * std::f32::consts::TAU * 2.).sin()
                                * 6.
                                * (std::f32::consts::PI * t).sin(),
                    )
                })
                .collect::<Vec<_>>();
            p.stroke_aa(&pts, 1.7, color);
        }
    }
}
pub(super) fn source_color(s: usize) -> Color {
    if s == crate::follower::SOURCE {
        return BLUE;
    }
    if s < 4 {
        TIDES
    } else if s < 8 || (12..15).contains(&s) {
        MARBLES
    } else {
        MACRO_COLORS[(s - 8) % 4]
    }
}
/// Inline name and quiet hardware hint, centred together on the control.
/// Native grain-knob names retain their separate keycaps.
/// The width `control_caption` draws for a name and its slider caption.
pub(super) fn caption_width(p: &Painter, size: u16, label: &str, binding: Option<&str>) -> f32 {
    let (size, hint_size) = if size >= 15 { (16, 13) } else { (13, 11) };
    p.width_in(Face::Condensed, label, size)
        + binding.map_or(0., |h| 3. + p.width_in(Face::Condensed, h, hint_size))
}
pub(super) fn control_caption(
    p: &mut Painter,
    x: f32,
    y: f32,
    size: u16,
    label: &str,
    binding: Option<&str>,
    color: Color,
) {
    // Control names use the label step, physical-control captions the
    // caption step; compact rack controls step both down once.
    let (size, hint_size) = if size >= 15 { (16, 13) } else { (13, 11) };
    let width = p.width_in(Face::Condensed, label, size);
    let hint = binding.map(str::to_owned);
    let group_width = caption_width(p, size, label, binding);
    let left = (x - group_width / 2.).round() as i32;
    p.text_in(Face::Condensed, left, y as i32, size, label, color);
    if let Some(hint) = hint {
        p.text_in(
            Face::Condensed,
            left + width.round() as i32 + 3,
            y as i32 + size as i32 - hint_size as i32,
            hint_size,
            &hint,
            crate::draw::CONTROL_LEGEND,
        );
    }
}
pub(super) fn context_legend(p: &mut Painter, x: f32, y: f32, name: &str, position: Option<f32>) {
    let text_width = p.width_in(Face::Condensed, name, 13);
    let left = x - text_width / 2. - 17.;
    p.stroke_aa(&[(left + 5., y), (left + 5., y + 16.)], 2.5, GROOVE);
    p.live(|p| {
        if let Some(position) = position {
            p.round_rect(
                Rect(
                    left as i32,
                    (y + 16. * (1. - position.clamp(0., 1.)) - 2.5) as i32,
                    10,
                    5,
                ),
                1,
                INK3,
            );
        }
    });
    p.text_in(
        Face::Condensed,
        (left + 17.) as i32,
        y as i32 - 1,
        13,
        name,
        crate::draw::CONTROL_LEGEND,
    );
}

pub(super) fn legend(p: &mut Painter, x: i32, y: i32, text: &str) -> i32 {
    let w = p.width_in(Face::Bold, text, 13).ceil() as i32 + 12;
    p.round_rect(Rect(x, y, w, 20), 3, OUTLINE);
    p.round_rect(Rect(x + 1, y + 1, w - 2, 18), 2, CAP);
    p.text_in(Face::Bold, x + 6, y + 1, 13, text, INK2);
    w
}
/// A physical-control caption as quiet text, at the position a keycap of
/// the same name would take; returns its width plus the keycap's padding.
pub(super) fn caption_text(p: &mut Painter, x: i32, y: i32, text: &str) -> i32 {
    p.text_in(
        Face::Condensed,
        x,
        y + 3,
        13,
        text,
        crate::draw::CONTROL_LEGEND,
    ) - x
        + 6
}
pub(super) fn led(p: &mut Painter, x: f32, y: f32, level: f32, color: Color, r: f32) {
    p.live(|p| {
        let v = level.clamp(0., 1.);
        p.disc_aa(x, y, r + 3.5, color.fade(0.16 * v));
        p.disc_aa(x, y, r, color.fade(0.16 + 0.84 * v));
        p.circle(x, y, r, 1., color.fade(0.45));
    });
}
pub(super) fn jack(p: &mut Painter, x: f32, y: f32, s: usize, armed: bool, focused: bool) {
    p.disc_aa(x, y, 8.5, CAP);
    p.circle(x, y, 8.5, 1.6, JACK);
    p.disc_aa(x, y, 3.6, BACKGROUND);
    p.live(|p| {
        if armed {
            p.circle(x, y, 13., 2., source_color(s));
        }
    });
    if focused {
        brackets(p, Rect(x as i32 - 16, y as i32 - 16, 32, 32), VALUE_FOCUS);
    }
}
pub(super) fn socket(p: &mut Painter, x: f32, y: f32, color: Option<Color>) {
    p.live(|p| {
        p.disc_aa(x, y, if color.is_some() { 5.5 } else { 4. }, BACKGROUND);
        p.circle(
            x,
            y,
            if color.is_some() { 5.5 } else { 4. },
            if color.is_some() { 1.8 } else { 1.3 },
            color.unwrap_or(SCREW),
        );
    });
}
/// Lowest point a hanging cable may reach: just above the plates' bottom edge.
const CABLE_FLOOR: f32 = 415.;
/// Rack cable looks (System > Display > Wires); Classic is the shipped tube.
use crate::appearance::Wires;
fn cubic(p: [(f32, f32); 4], t: f32) -> (f32, f32) {
    let u = 1. - t;
    let (a, b, c, d) = (u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t);
    (
        a * p[0].0 + b * p[1].0 + c * p[2].0 + d * p[3].0,
        a * p[0].1 + b * p[1].1 + c * p[2].1 + d * p[3].1,
    )
}
/// A patch cable hanging under its own weight: it falls from the output to just
/// below the jack rows, then droops into the input; the longer the span, the deeper
/// the droop, never below the plates.
fn hanging(style: Wires, a: (f32, f32), b: (f32, f32)) -> Vec<(f32, f32)> {
    match style {
        Wires::Patch => return drooping(a, b),
        Wires::Taut => {
            let dx = b.0 - a.0;
            let ctl = [
                a,
                (a.0 + 0.25 * dx, a.1 + 14.),
                (b.0 - 0.25 * dx, b.1 + 14.),
                b,
            ];
            return (0..=24).map(|k| cubic(ctl, k as f32 / 24.)).collect();
        }
        Wires::Schematic => return lane(a, b),
        _ => {}
    }
    let top = (a.0, a.1.max(b.1 + 10.));
    let dx = b.0 - top.0;
    let low = top.1.max(b.1) + 30. * (1. - (-dx.abs() / 200.).exp()) + 3.;
    let mut c = (low - 0.125 * (top.1 + b.1)) / 0.75;
    let ctl = |c: f32| [top, (top.0 + 0.03 * dx, c), (b.0 - 0.22 * dx, c), b];
    for _ in 0..3 {
        let deepest = (0..=24)
            .map(|k| cubic(ctl(c), k as f32 / 24.).1)
            .fold(f32::MIN, f32::max);
        if deepest <= CABLE_FLOOR {
            break;
        }
        c -= (deepest - CABLE_FLOOR) / 0.75;
    }
    let mut pts = vec![a];
    pts.extend((0..=28).map(|k| cubic(ctl(c), k as f32 / 28.)));
    pts
}
/// A real patch cable: it leaves both jacks straight down and hangs in a U
/// whose depth grows with the span, as far as the plates allow.
fn drooping(a: (f32, f32), b: (f32, f32)) -> Vec<(f32, f32)> {
    let dx = b.0 - a.0;
    let low = (a.1.max(b.1) + 12. + 0.12 * dx.abs()).min(CABLE_FLOOR - 4.);
    // A cubic with level control points dips three quarters of the way to them.
    let c = a.1.max(b.1) + (low - a.1.max(b.1)) / 0.75;
    let ctl = [a, (a.0 + 0.08 * dx, c), (b.0 - 0.08 * dx, c), b];
    (0..=32).map(|k| cubic(ctl, k as f32 / 32.)).collect()
}
/// A schematic route: down from the output into its own lane under the
/// jacks, across, and up into the input, with rounded corners.
fn lane(a: (f32, f32), b: (f32, f32)) -> Vec<(f32, f32)> {
    let index = ((a.0 * 7. + b.0 * 13.) as i32 / 10).rem_euclid(4) as f32;
    let y = (a.1.max(b.1) + 14. + 5. * index).min(CABLE_FLOOR);
    let r = 6f32.min((b.0 - a.0).abs() / 2.);
    let dir = if b.0 >= a.0 { 1. } else { -1. };
    let mut pts = vec![a, (a.0, y - r)];
    for k in 1..=4 {
        let t = k as f32 / 4. * std::f32::consts::FRAC_PI_2;
        pts.push((a.0 + dir * r * (1. - t.cos()), y - r + r * t.sin()));
    }
    pts.push((b.0 - dir * r, y));
    for k in 1..=4 {
        let t = k as f32 / 4. * std::f32::consts::FRAC_PI_2;
        pts.push((b.0 - dir * r + dir * r * t.sin(), y - r * (1. - t.cos())));
    }
    pts.push(b);
    pts
}
pub(super) fn plug(p: &mut Painter, at: (f32, f32), color: Color) {
    match p.interface.wires {
        Wires::Patch => {
            // A molded plug seen from above: dark sleeve, coloured boot ring,
            // metal tip.
            p.disc_aa(at.0, at.1 + 1.5, 9., BACKGROUND);
            p.disc_aa(at.0, at.1, 8.2, color.mix(0.32));
            p.circle(at.0, at.1, 8.2, 2.2, color.mix(0.9));
            p.circle(at.0, at.1, 4.8, 1.1, color.mix(0.6));
            p.disc_aa(at.0, at.1, 2.3, INK2);
            p.disc_aa(at.0 - 2.6, at.1 - 3., 1.4, color.lift(0.6));
            return;
        }
        Wires::Taut | Wires::Schematic => {
            p.circle(at.0, at.1, 6.5, 1.3, color.mix(0.7));
            p.disc_aa(at.0, at.1, 3.8, color);
            return;
        }
        Wires::Glow => {
            p.disc_aa(at.0, at.1, 9., color.mix(0.22));
            p.disc_aa(at.0, at.1, 5.5, color.mix(0.6));
            p.disc_aa(at.0, at.1, 3., color.lift(0.5));
            return;
        }
        Wires::Classic => {}
    }
    p.disc_aa(at.0, at.1, 7., color.mix(0.42));
    p.circle(at.0, at.1, 7., 1.6, color);
    p.disc_aa(at.0, at.1, 3.4, color.mix(0.85));
    p.disc_aa(at.0 - 1.6, at.1 - 1.8, 1.3, color.lift(0.6));
}
fn tube_layers(pts: &[(f32, f32)], lifted: bool) -> ([f32; 3], Vec<(f32, f32)>) {
    let w = if lifted { 4.4 } else { 3.6 };
    let sheen = pts
        .iter()
        .map(|(x, y)| (*x - w * 0.12, *y - w * 0.18))
        .collect::<Vec<_>>();
    ([w + 2.4, w, w * 0.34], sheen)
}
fn tube(p: &mut Painter, pts: &[(f32, f32)], color: Color, lifted: bool) {
    let lift = if lifted { 1.2 } else { 1. };
    match p.interface.wires {
        Wires::Patch => {
            let w = 5.2 * lift;
            let sheen = pts
                .iter()
                .map(|(x, y)| (*x - 0.7, *y - 1.3))
                .collect::<Vec<_>>();
            p.cached_stroke_aa(pts, w + 2.6, BACKGROUND);
            p.cached_stroke_aa(pts, w, color.mix(0.5));
            p.cached_stroke_aa(pts, w * 0.66, color.mix(0.88));
            p.cached_stroke_aa(&sheen, w * 0.24, color.lift(0.45));
            return;
        }
        Wires::Taut => {
            p.cached_stroke_aa(pts, 4.4 * lift, BACKGROUND);
            p.cached_stroke_aa(pts, 2.2 * lift, color);
            return;
        }
        Wires::Schematic => {
            p.cached_stroke_aa(pts, 4. * lift, BACKGROUND);
            p.cached_stroke_aa(pts, 2. * lift, color);
            return;
        }
        Wires::Glow => {
            p.cached_stroke_aa(pts, 9. * lift, color.mix(0.16));
            p.cached_stroke_aa(pts, 5. * lift, color.mix(0.42));
            p.cached_stroke_aa(pts, 2. * lift, color.lift(0.4));
            return;
        }
        Wires::Classic => {}
    }
    let (widths, sheen) = tube_layers(pts, lifted);
    p.cached_stroke_aa(pts, widths[0], BACKGROUND);
    p.cached_stroke_aa(pts, widths[1], color.mix(0.82));
    p.cached_stroke_aa(&sheen, widths[2], color.lift(0.35));
}
pub(super) fn prepare_cable_geometry(p: &mut Painter, a: (f32, f32), b: (f32, f32), lifted: bool) {
    let pts = hanging(p.interface.wires, a, b);
    let (widths, sheen) = tube_layers(&pts, lifted);
    p.prepare_stroke_aa(&pts, widths[0]);
    p.prepare_stroke_aa(&pts, widths[1]);
    p.prepare_stroke_aa(&sheen, widths[2]);
}
pub(super) fn hang_cable(
    p: &mut Painter,
    a: (f32, f32),
    b: (f32, f32),
    color: Color,
    lifted: bool,
) {
    p.live(|p| {
        #[cfg(test)]
        let _profile = crate::draw::tests::measure(p, 11);
        p.aa_layer(
            &format!("hang:{a:?}:{b:?}"),
            &format!("{color:?}:{lifted}:{:?}", p.interface.wires),
            |p| {
                tube(p, &hanging(p.interface.wires, a, b), color, lifted);
            },
        );
    });
}
fn cable_drawing_key(
    p: &Painter,
    a: (f32, f32),
    b: (f32, f32),
    color: Color,
    lifted: bool,
) -> Vec<u32> {
    let inks = [color.mix(0.82), color.lift(0.35)].map(|c| {
        let rgb = c.rgb(p.theme, p.brightness);
        u32::from_ne_bytes([rgb[0], rgb[1], rgb[2], 255])
    });
    vec![
        a.0.to_bits(),
        a.1.to_bits(),
        b.0.to_bits(),
        b.1.to_bits(),
        u32::from(lifted),
        inks[0],
        inks[1],
        p.interface.wires as u32,
    ]
}
/// The live path only reuses leaves. A new colour uses the original parent composition.
pub(super) fn cached_hang_cable(
    p: &mut Painter,
    a: (f32, f32),
    b: (f32, f32),
    color: Color,
    lifted: bool,
) {
    if !p.reuse_stroke_bundle("rack-wire", cable_drawing_key(p, a, b, color, lifted)) {
        hang_cable(p, a, b, color, lifted);
    }
}
pub(super) fn prepare_cable_drawing(
    p: &mut Painter,
    a: (f32, f32),
    b: (f32, f32),
    color: Color,
    lifted: bool,
) {
    p.keyed_stroke_bundle(
        "rack-wire",
        cable_drawing_key(p, a, b, color, lifted),
        |p| hang_cable(p, a, b, color, lifted),
    );
}
/// Plug heads go on after every cable, so each connection stays visible.
pub(super) fn plugs(p: &mut Painter, a: (f32, f32), b: (f32, f32), color: Color) {
    p.live(|p| {
        #[cfg(test)]
        let _profile = crate::draw::tests::measure(p, 11);
        p.aa_layer(
            &format!("plugs:{a:?}:{b:?}"),
            &format!("{color:?}:{:?}", p.interface.wires),
            |p| {
                plug(p, a, color);
                plug(p, b, color);
            },
        );
    });
}
/// A cable picked up at its output: the free end hangs just below the jack.
pub(super) fn dangling_cable(p: &mut Painter, a: (f32, f32), color: Color) {
    p.live(|p| {
        let end = (a.0 - 20., (a.1 + 34.).min(CABLE_FLOOR - 4.));
        let ctl = [a, (a.0, a.1 + 22.), (end.0 + 2., end.1 + 6.), end];
        let pts = (0..=16)
            .map(|k| cubic(ctl, k as f32 / 16.))
            .collect::<Vec<_>>();
        tube(p, &pts, color, true);
        plug(p, a, color);
        p.disc_aa(end.0, end.1, 4.2, color.mix(0.7));
        p.circle(end.0, end.1, 4.2, 1.2, color);
    });
}
pub(super) struct Knob<'a> {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub base: f32,
    pub live: Option<f32>,
    pub zero: Option<f32>,
    pub label: &'a str,
    pub value: &'a str,
    pub unit: &'a str,
    pub value_color: Color,
    pub arcs: Vec<(f32, Color, bool)>,
    pub focus: Option<Color>,
    /// Width of a name and slider caption the page draws above the dial;
    /// the focus bounds widen to hold it.
    pub caption_width: f32,
    pub legend: &'a str,
}
/// Formatting stays with the setting; dials separate only known unit suffixes.
pub(super) fn dial_value<'a>(value: &'a str, fallback: &'a str, radius: f32) -> (&'a str, &'a str) {
    if radius < 21. {
        return (value, "");
    }
    for (suffix, unit) in [
        ("kHz", "kHz"),
        ("Hz", "Hz"),
        ("ms", "ms"),
        ("dB", "dB"),
        ("st", "st"),
        ("%", "%"),
        ("/s", "/s"),
        (" s", "s"),
        ("k", "kHz"),
    ] {
        if let Some(number) = value.strip_suffix(suffix) {
            if number.trim().replace('−', "-").parse::<f32>().is_ok() {
                return (number.trim_end(), unit);
            }
        }
    }
    let numeric = value.replace('−', "-").parse::<f32>().is_ok();
    (value, if numeric { fallback } else { "" })
}
pub(super) fn compact_knob_focus(x: f32, y: f32, r: f32) -> Rect {
    let margin = r + 5.;
    Rect(
        (x - margin) as i32,
        (y - margin) as i32,
        (2. * margin) as i32,
        (2. * margin) as i32,
    )
}
/// Standard dial (page controls) and large dial (a module's main face).
pub(super) const DIAL: f32 = 26.;
pub(super) const DIAL_LARGE: f32 = 36.;
/// Page dials use two sizes. Layouts that ask for a near-standard radius get
/// the standard one; compact rack dials and Main's Resonate panel, which
/// mirrors the original module's large and small knobs, keep their own.
pub(super) fn dial_radius(r: f32) -> f32 {
    match r {
        r if (23.5..28.5).contains(&r) => DIAL,
        r if (31.5..60.).contains(&r) => DIAL_LARGE,
        r => r,
    }
}
pub(super) fn knob(p: &mut Painter, k: Knob<'_>) {
    #[cfg(test)]
    let _profile = crate::draw::tests::measure(p, 8);
    let angle = |v: f32| 135. + 270. * v.clamp(0., 1.);
    let r = dial_radius(k.r);
    if p.audit.is_some() {
        p.audit_item(
            "knob",
            Rect(k.x as i32, k.y as i32, (2. * r) as i32, (2. * r) as i32),
            r.round() as u16,
            k.label,
        );
    }
    // Keep every configured route inside one bounded band. A dense set of
    // sources must not grow over a neighboring dial or the waveform.
    let arc_spacing = 5.0f32.min(7.5 / k.arcs.len().saturating_sub(1).max(1) as f32);
    // The dial's own name counts like a page-drawn caption.
    let caption_width = if k.label.is_empty() {
        k.caption_width
    } else {
        k.caption_width
            .max(p.width_in(Face::Condensed, k.label, 16))
    };
    let unit_shown =
        r >= 21. && !k.value.is_empty() && !dial_value(k.value, k.unit, r).1.is_empty();
    // One bracket geometry for every page dial: clear of the caption above
    // (drawn here or by the page about 31 px over the ring) and of the unit
    // and caption below, with the same side margin everywhere.
    let bounds = if r <= 13. && k.label.is_empty() {
        compact_knob_focus(k.x, k.y, r)
    } else {
        let top = k.y - r - 36.;
        let bottom = k.y
            + r
            + match (k.legend.is_empty(), unit_shown) {
                (true, true) => 24.,
                (true, false) => 10.,
                (false, true) => 40.,
                (false, false) => 26.,
            };
        // Wide enough for a name and its physical caption ("Feedback Tilt").
        // With its caption measured, the bounds hold exactly that; otherwise
        // the 108 px minimum holds any name and slider caption.
        let half = if caption_width > 0. {
            (r + 22.).max(caption_width / 2. + 6.)
        } else {
            (r + 22.).max(54.)
        };
        Rect(
            (k.x - half) as i32,
            top as i32,
            (2. * half) as i32,
            (bottom - top) as i32,
        )
    };
    let furniture = Rect(
        (k.x - r - 2.) as i32,
        (k.y - r - 2.) as i32,
        (2. * r + 4.) as i32,
        (2. * r + 4.) as i32,
    );
    // Tracks and legends are stable; cap, indicators, arcs and values are live.
    let pixel = ((furniture.1.max(0) as usize * 800 + furniture.0.max(0) as usize) * 4)
        .min(p.pixels.len() - 4);
    let backdrop: [u8; 4] = p.pixels[pixel..pixel + 4].try_into().unwrap();
    p.furniture(|p| {
        let dial = p.interface.dial;
        p.layer(
            &format!("knob:{}:{}:{}:{backdrop:?}:{dial:?}", k.label, k.legend, r),
            furniture,
            |p| match dial {
                DialStyle::Ring => p.arc(k.x, k.y, r, 135., 405., 5., TRACK),
                DialStyle::Ticks => {
                    // A scale of eleven ticks, longer at the ends and middle.
                    // Small dials keep only the ends and middle.
                    for n in (0..=10).filter(|n| r >= 20. || n % 5 == 0) {
                        let a = (135. + 27. * n as f32).to_radians();
                        let long = n % 5 == 0;
                        let (lo, hi) = (r - 1., r + if long { 2. } else { 0.5 });
                        p.stroke_aa(
                            &[
                                (k.x + lo * a.cos(), k.y + lo * a.sin()),
                                (k.x + hi * a.cos(), k.y + hi * a.sin()),
                            ],
                            if long { 1.6 } else { 1. },
                            INK3,
                        );
                    }
                }
                _ => p.arc(k.x, k.y, r, 135., 405., 2., TRACK),
            },
        );
        if !k.legend.is_empty() {
            // The physical-control caption in its one style: quiet text,
            // below the unit when the dial shows one.
            let below = if unit_shown { 26. } else { 14. };
            p.text_centered(
                Face::Condensed,
                k.x,
                k.y + r + below,
                13,
                k.legend,
                crate::draw::CONTROL_LEGEND,
            );
        }
    });
    p.live(|p| {
        if !k.label.is_empty() {
            let w = p.width_in(Face::Condensed, k.label, 16);
            p.pixel_patch(
                &format!("knob-label:{}:{}:{}", k.x, k.y, r),
                &format!("{}:{}", k.label, k.focus.is_some()),
                Rect(
                    (k.x - w / 2. - 2.) as i32,
                    (k.y - r - 32.) as i32,
                    w.ceil() as i32 + 4,
                    24,
                ),
                |p| {
                    p.text_in(
                        Face::Condensed,
                        (k.x - w / 2.) as i32,
                        (k.y - r - 31.) as i32,
                        16,
                        k.label,
                        if k.focus.is_some() {
                            VALUE_FOCUS
                        } else {
                            crate::draw::CONTROL_LABEL
                        },
                    );
                },
            );
        }
    });
    p.live(|p| {
        let extent = (r + 3.)
            // A numbered dial's handle: radius 3.6 on the ring, plus its edge.
            .max(if k.value.is_empty() { 0. } else { r + 5. })
            .max(if k.zero.is_some() { r + 9. } else { 0. })
            .max(if k.arcs.is_empty() {
                0.
            } else {
                r + 8.5 + arc_spacing * (k.arcs.len() - 1) as f32
            });
        p.pixel_patch(
            &format!("knob:{}:{}:{}", k.x, k.y, r),
            &format!(
                "{}:{:?}:{:?}:{}:{:?}",
                k.base, k.zero, k.arcs, k.value, k.value_color
            ),
            Rect(
                (k.x - extent).floor() as i32,
                (k.y - extent).floor() as i32,
                (extent * 2.).ceil() as i32 + 1,
                (extent * 2.).ceil() as i32 + 1,
            ),
            |p| {
                let (from, to) = (angle(k.zero.unwrap_or(0.)), angle(k.base));
                match p.interface.dial {
                    DialStyle::Ring => p.arc(k.x, k.y, r, from, to, 5., KNOB_BASE),
                    DialStyle::Cap => p.arc(k.x, k.y, r, from, to, 2.4, KNOB_BASE),
                    DialStyle::Ticks => p.arc(k.x, k.y, r - 3.5, from, to, 1.8, KNOB_BASE),
                    DialStyle::Glow => {
                        p.arc(k.x, k.y, r, from, to, 6., KNOB_BASE.mix(0.3));
                        p.arc(k.x, k.y, r, from, to, 2.4, KNOB_BASE.lift(0.35));
                    }
                    DialStyle::Classic => p.arc(k.x, k.y, r, from, to, 3.2, KNOB_BASE),
                }
                if let Some(z) = k.zero {
                    let a = angle(z).to_radians();
                    p.stroke_aa(
                        &[
                            (k.x + (r + 1.) * a.cos(), k.y + (r + 1.) * a.sin()),
                            (k.x + (r + 7.) * a.cos(), k.y + (r + 7.) * a.sin()),
                        ],
                        1.5,
                        INK3,
                    );
                }
                let rings = |p: &mut Painter| {
                    for (i, (depth, color, edited)) in k.arcs.iter().enumerate() {
                        let rr = r + 5.5 + arc_spacing * i as f32;
                        let a = angle(k.base + depth);
                        p.arc(
                            k.x,
                            k.y,
                            rr,
                            angle(k.base),
                            a,
                            if *edited {
                                4.2
                            } else {
                                2.6f32.min(arc_spacing * 0.85)
                            },
                            *color,
                        );
                        p.disc_aa(
                            k.x + rr * a.to_radians().cos(),
                            k.y + rr * a.to_radians().sin(),
                            if *edited {
                                2.4
                            } else {
                                1.8f32.min((arc_spacing * 0.6).max(0.8))
                            },
                            *color,
                        );
                    }
                    match p.interface.dial {
                        // The value ring alone: no cap.
                        DialStyle::Ring => {}
                        DialStyle::Cap => {
                            // A module knob cap filling the dial.
                            p.disc_aa(k.x, k.y + 1.2, r - 3., CAP_EDGE);
                            p.disc_aa(k.x, k.y, r - 3.5, CAP);
                            p.circle(k.x, k.y, r - 3.5, 1., CAP_EDGE);
                        }
                        DialStyle::Ticks => {
                            p.disc_aa(k.x, k.y, r - 6.5, BACKGROUND);
                            p.circle(k.x, k.y, r - 6.5, 1., INK3);
                        }
                        _ => {
                            p.disc_aa(k.x, k.y, r - 6.5, CAP);
                            p.circle(k.x, k.y, r - 6.5, 1., CAP_EDGE);
                        }
                    }
                };
                if k.arcs.is_empty() || r > 13. {
                    rings(p);
                } else {
                    // Compact route rings depend on authored settings, not live CV.
                    // Large faces cost more to compose than their ordinary raster.
                    // Reuse their exact ordered composition over the current underlay.
                    let mut ring_key = vec![
                        p.interface.dial as u32,
                        k.x.to_bits(),
                        k.y.to_bits(),
                        r.to_bits(),
                        k.base.to_bits(),
                        arc_spacing.to_bits(),
                    ];
                    for (depth, color, edited) in &k.arcs {
                        let rgb = color.rgb(p.theme, p.brightness);
                        ring_key.extend([
                            depth.to_bits(),
                            u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 0]),
                            u32::from(*edited),
                        ]);
                    }
                    p.keyed_stroke_bundle("knob-rings-cap", ring_key, rings);
                }
                let a = angle(k.base).to_radians();
                if k.value.is_empty() && p.interface.dial == DialStyle::Ring {
                    // A ring dial marks its position with a dot on the ring.
                    p.disc_aa(k.x + r * a.cos(), k.y + r * a.sin(), 3.4, INK);
                } else if k.value.is_empty() {
                    let (lo, hi) = if p.interface.dial == DialStyle::Cap {
                        (0.3 * (r - 3.5), r - 5.)
                    } else {
                        (0.25 * (r - 6.5), r - 8.)
                    };
                    p.stroke_aa(
                        &[
                            (k.x + lo * a.cos(), k.y + lo * a.sin()),
                            (k.x + hi * a.cos(), k.y + hi * a.sin()),
                        ],
                        2.4,
                        INK,
                    );
                } else {
                    // A numbered dial marks its position with a round handle
                    // on the value arc: a radial dash level with a number
                    // read as a minus sign ("-300" at 9 o'clock).
                    p.disc_aa(k.x + r * a.cos(), k.y + r * a.sin(), 3.6, INK);
                }
                if !k.value.is_empty() {
                    let (number, _) = dial_value(k.value, k.unit, r);
                    // One value size per dial class; long values step down
                    // the scale rather than shrinking pixel by pixel.
                    // Value sizes per dial class, each clear of the ring and
                    // its position dot; only four-digit values take the last.
                    let steps: &[(u16, f32)] = if r >= 35. {
                        &[(24, 8.), (20, 7.), (16, 6.)]
                    } else if r >= 21. {
                        &[(18, 8.), (16, 7.), (13, 6.)]
                    } else {
                        &[(13, 4.), (11, 3.)]
                    };
                    let size = steps
                        .iter()
                        .find(|(s, inset)| p.width_in(Face::Bold, number, *s) <= (r - inset) * 2.)
                        .map_or(steps[steps.len() - 1].0, |(s, _)| *s);
                    p.text_centered(Face::Bold, k.x, k.y, size, number, k.value_color);
                }
            },
        );
        let (_, unit) = dial_value(k.value, k.unit, r);
        if r >= 21. && !k.value.is_empty() {
            p.pixel_patch(
                &format!("knob-unit:{}:{}:{}", k.x, k.y, r),
                unit,
                Rect(
                    (k.x - r - 8.) as i32,
                    (k.y + r + 1.) as i32,
                    (2. * r + 16.) as i32,
                    19,
                ),
                |p| {
                    p.text_centered(
                        Face::Condensed,
                        k.x,
                        k.y + r + 10.,
                        13,
                        unit,
                        crate::draw::CONTROL_LEGEND,
                    );
                },
            );
        }
        if let Some(live) = k.live {
            let a = angle(live).to_radians();
            let (x, y) = (k.x + r * a.cos(), k.y + r * a.sin());
            p.disc_aa(x, y, 4.8, BACKGROUND);
            p.disc_aa(x, y, 3.6, BLUE);
        }
        if let Some(c) = k.focus {
            brackets(p, bounds, c);
        }
    });
}
/// A fader track with nothing to set: its scale and name, no cap or value.
pub(super) fn idle_fader(p: &mut Painter, x: f32, y: f32, h: f32, label: &str) {
    fader_track(p, x, y, h);
    p.text_centered(
        Face::Condensed,
        x,
        y - 22.,
        16,
        label,
        crate::draw::CONTROL_LABEL,
    );
    center(p, x, y + h + 12., 16, "—", INK3);
}
fn fader_track(p: &mut Painter, x: f32, y: f32, h: f32) {
    p.round_rect(Rect(x as i32 - 2, y as i32, 5, h as i32), 2, GROOVE);
    for n in 0..=10 {
        let yy = y + h * n as f32 / 10.;
        p.stroke_aa(
            &[(x - if n % 5 == 0 { 12. } else { 9. }, yy), (x - 6., yy)],
            1.,
            SCREW,
        );
    }
}
pub(super) fn fader(
    p: &mut Painter,
    x: f32,
    y: f32,
    h: f32,
    value: f32,
    live: Option<f32>,
    physical: Option<f32>,
    label: &str,
    text: &str,
    color: Color,
    value_color: Color,
) {
    fader_track(p, x, y, h);
    let yy = y + h * (1. - value.clamp(0., 1.));
    p.stroke_aa(&[(x, yy), (x, y + h)], 2.5, color.mix(0.35));
    p.round_rect(Rect(x as i32 - 15, yy as i32 - 8, 30, 16), 3, INK);
    p.round_rect(Rect(x as i32 - 13, yy as i32 - 6, 26, 12), 2, CAP);
    p.stroke_aa(&[(x - 10., yy), (x + 10., yy)], 1., INK);
    if let Some(v) = physical {
        let py = y + h * (1. - v.clamp(0., 1.));
        p.stroke_aa(&[(x - 18., py), (x + 18., py)], 2., INK3);
    }
    if let Some(v) = live {
        p.disc_aa(x, y + h * (1. - v.clamp(0., 1.)), 3.6, color);
    }
    if !label.is_empty() {
        p.text_centered(
            Face::Condensed,
            x,
            y - 22.,
            16,
            label,
            crate::draw::CONTROL_LABEL,
        );
    }
    center(p, x, y + h + 12., 16, text, value_color);
}
pub(super) fn drift_glyph(p: &mut Painter, x: f32, y: f32, color: Color) {
    p.stroke_aa(
        &[
            (x, y + 10.),
            (x + 4., y),
            (x + 6., y + 11.),
            (x + 12., y + 3.),
        ],
        1.3,
        color,
    );
}
pub(super) fn signal_chip(
    p: &mut Painter,
    x: i32,
    y: i32,
    source: usize,
    value: &str,
    value_color: Color,
) -> i32 {
    if source >= 4 {
        let label = if source == crate::follower::SOURCE {
            "Env".into()
        } else if source < 8 {
            ["X1", "X2", "X3", "Y"][source - 4].to_string()
        } else {
            format!("M{}", source - 7)
        };
        return chip(p, x, y, &label, value, source_color(source), value_color);
    }
    let color = source_color(source);
    let label = format!("{}", source + 1);
    let w = p.width_in(Face::Bold, &label, 13) as i32
        + p.width_in(Face::Condensed, value, 13) as i32
        + 42;
    p.round_rect(Rect(x, y, w, 21), 3, color.mix(0.5));
    p.round_rect(Rect(x + 1, y + 1, w - 2, 19), 2, color.mix(0.08));
    drift_glyph(p, (x + 6) as f32, (y + 4) as f32, color);
    p.text_in(Face::Bold, x + 23, y + 1, 13, &label, color);
    p.text_right(Face::Condensed, x + w - 7, y + 1, 13, value, value_color);
    w
}
pub(super) fn chip(
    p: &mut Painter,
    x: i32,
    y: i32,
    label: &str,
    value: &str,
    color: Color,
    value_color: Color,
) -> i32 {
    let w = (p.width_in(Face::Bold, label, 13) + p.width_in(Face::Regular, value, 13)) as i32 + 24;
    p.round_rect(Rect(x, y, w, 21), 3, color.mix(0.5));
    p.round_rect(Rect(x + 1, y + 1, w - 2, 19), 2, color.mix(0.12));
    p.text_in(Face::Bold, x + 6, y + 1, 13, label, color);
    p.text_right(Face::Regular, x + w - 6, y + 1, 13, value, value_color);
    w
}

#[cfg(test)]
mod motion_history_tests {
    use super::*;
    #[test]
    fn cached_wire_keys_follow_both_layer_inks_at_dim_brightness() {
        let mut p = Painter::new().unwrap();
        let mut q = Painter::new().unwrap();
        q.bypass_aa_cache = true;
        for theme in [
            crate::appearance::Theme::Dark,
            crate::appearance::Theme::White,
        ] {
            for brightness in [1, 5, 50, 100] {
                for source in [0, 4] {
                    for factor in [0.30, 0.36, 1.] {
                        for lifted in [false, true] {
                            p.theme = theme;
                            p.brightness = brightness;
                            q.theme = theme;
                            q.brightness = brightness;
                            let color = source_color(source).mix(factor);
                            p.begin_frame(true);
                            prepare_cable_drawing(&mut p, (25., 40.), (185., 110.), color, lifted);
                            p.begin_frame(true);
                            p.clear();
                            cached_hang_cable(&mut p, (25., 40.), (185., 110.), color, lifted);
                            p.finish_frame();
                            q.begin_frame(false);
                            q.clear();
                            hang_cable(&mut q, (25., 40.), (185., 110.), color, lifted);
                            assert_eq!(
                                p.pixels, q.pixels,
                                "{theme:?} {brightness} source{source} {factor} {lifted}"
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn same_presentation_time_controls_and_cv_reuse_configured_diagrams() {
        let mut app = App::new();
        for id in [
            "rings_enabled",
            "motion_tides_enabled",
            "motion_marbles_enabled",
        ] {
            let i = app.setting_index(id);
            app.set(i, 1.);
        }
        app.demo_clock = Some(0.);
        app.open_patch_page(patch_root::RESONATOR, None);
        let mut p = Painter::new().unwrap();
        for view in [0, 3] {
            app.motion_ui.view = view;
            app.rack_frame();
            app.render(&mut p);
            let first = p.save(Rect(0, 50, 800, 374));
            app.rack_ui.beads_at = None;
            app.rack_frame();
            app.render(&mut p);
            assert_eq!(
                first,
                p.save(Rect(0, 50, 800, 374)),
                "configured view {view} moved with unchanged CV/controls"
            );
        }
    }
    #[test]
    fn marbles_observations_are_125ms_samples_and_stop_with_the_source_or_master() {
        let mut app = App::new();
        for id in ["rings_enabled", "motion_marbles_enabled"] {
            let i = app.setting_index(id);
            app.set(i, 1.);
        }
        app.rack_ui.beads_at = Some(Instant::now());
        for n in 0..50 {
            app.motion_ui.cv[4] = n as f32 / 50.;
            app.rack_frame();
        }
        assert!(
            app.rack_ui.beads.is_empty(),
            "interpolated changes are not emitted steps"
        );
        app.rack_ui.beads_at = Some(Instant::now() - Duration::from_millis(126));
        app.rack_frame();
        assert_eq!(app.rack_ui.beads.len(), 3);
        assert_eq!(app.rack_ui.beads[0], 0.98);
        app.rack_ui.beads_at = Some(Instant::now() - Duration::from_millis(126));
        app.rack_frame();
        assert_eq!(app.rack_ui.beads.len(), 3, "held samples do not pile up");
        app.motion_ui.cv[4] = 0.99;
        app.rack_ui.beads_at = Some(Instant::now() - Duration::from_millis(126));
        app.rack_frame();
        assert_eq!(
            app.rack_ui.beads.len(),
            3,
            "less than1/128 of full range does not add a bead"
        );
        app.motion_ui.cv[4] = 1.;
        app.rack_ui.beads_at = Some(Instant::now() - Duration::from_millis(126));
        app.rack_frame();
        assert_eq!(app.rack_ui.beads.len(), 4);
        for id in ["rings_enabled", "motion_marbles_enabled"] {
            let i = app.setting_index(id);
            app.set(i, 0.);
            let before = app.rack_ui.beads.clone();
            app.rack_ui.beads_at = Some(Instant::now() - Duration::from_millis(126));
            app.motion_ui.cv[4] = -0.7;
            app.rack_frame();
            assert_eq!(
                app.rack_ui.beads, before,
                "{id} off freezes observed-value history"
            );
            app.set(i, 1.);
        }
    }
}
