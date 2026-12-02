//! Rack, module faces and source-first patching on the existing shared state.
use super::motion_ui::{destination_name, TRIGGER_TARGET};
use super::patch_root::Item;
use super::rack::*;
use super::*;

const RACK_SOUND_KNOBS: [(usize, f32, f32, &str); 7] = [
    (0, 114., 202., "Sides"),
    (5, 200., 202., "Tilt"),
    (6, 286., 202., "Curve"),
    (1, 71., 276., "A"),
    (2, 157., 276., "D"),
    (3, 243., 276., "S"),
    (4, 329., 276., "R"),
];

// Presentation driven by shared controls, never audio or a simulated DSP meter.
const REST: f32 = 0.5;
const STILL: f32 = 0.75;
#[derive(Clone, Debug, PartialEq)]
struct CharacterStroke {
    points: Vec<(f32, f32)>,
    width: f32,
    color: Color,
}
impl CharacterStroke {
    fn draw(&self, p: &mut Painter) {
        p.stroke_aa(&self.points, self.width, self.color);
    }
}
#[derive(Clone, Debug, PartialEq)]
struct CharacterTail {
    radius: f32,
    color: Color,
}
struct CharacterMode {
    at: f32,
    amp: f32,
    power: f32,
    rest: f32,
    fixed: Vec<CharacterTail>,
}
struct CharacterPose {
    line: Option<CharacterStroke>,
    lens: Vec<(std::rc::Rc<ColumnPicture>, Color)>,
}
#[derive(Default)]
struct CharacterGeometry {
    strings: Vec<CharacterMode>,
    rings: Vec<CharacterMode>,
    string_poses: Vec<CharacterPose>,
    ring_poses: Vec<CharacterPose>,
    values: [f32; 5],
    base_values: [f32; 5],
    enabled: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CharacterKind {
    Strings,
    Rack,
}
pub(super) struct Character {
    pub(super) hz: u32,
    at: Option<f64>,
    observed: [f32; 5],
    energy: f32,
    phase: f32,
    pose_tick: i64,
    kind: Option<CharacterKind>,
    pub(super) pose_energy: f32,
    geometry: CharacterGeometry,
}
impl Default for Character {
    fn default() -> Self {
        let hz = if std::env::var("GR1_UI_TRACE").as_deref() == Ok("1") {
            match std::env::var("GR1_UI_TRACE_RINGS_HZ").as_deref() {
                Ok("0") => 0,
                Ok("60") => 60,
                _ => 30,
            }
        } else {
            30
        };
        if std::env::var("GR1_UI_TRACE").as_deref() == Ok("1") {
            eprintln!("[gr1-rings-character] hz={hz} control-driven, no audio readback");
        }
        Self {
            hz,
            at: None,
            observed: [0.; 5],
            energy: 0.,
            phase: 0.,
            pose_tick: -1,
            kind: None,
            pose_energy: 0.,
            geometry: Default::default(),
        }
    }
}
fn character_ratio(k: f32, structure: f32) -> f32 {
    k * (1. - structure)
        + structure * k.powf(1. + 0.9 * structure) * (1. + 0.04 * structure * (2.1 * k).sin())
}
fn character_weight(amp: f32, power: f32, energy: f32) -> f32 {
    amp * (0.30 + 0.70 * energy.powf(power))
}
fn character_ink(weight: f32) -> Color {
    RINGS_INK.mix(0.12 + 0.82 * weight)
}
fn character_line(points: Vec<(f32, f32)>, weight: f32) -> CharacterStroke {
    CharacterStroke {
        points,
        width: 1. + 1.5 * weight,
        color: character_ink(weight),
    }
}
fn string_modes() -> &'static [[f32; 25]; 12] {
    static MODES: std::sync::OnceLock<[[f32; 25]; 12]> = std::sync::OnceLock::new();
    MODES.get_or_init(|| {
        std::array::from_fn(|k| {
            std::array::from_fn(|j| ((k + 1) as f32 * std::f32::consts::PI * j as f32 / 24.).sin())
        })
    })
}
fn character_ring_mode(k: usize, values: [f32; 5], on: bool) -> CharacterMode {
    let [s, b, d, pos, _] = values;
    let k = k as f32;
    let amp = ((std::f32::consts::PI * k * pos).sin().abs() * (-(k - 1.) * (1. - b) * 0.55).exp())
        .max(0.04);
    let power = 1. + 0.35 * (k - 1.) * (1.15 - d);
    CharacterMode {
        at: 12. + 33. * (character_ratio(k, s) - 1.) / (character_ratio(10., s) - 1.),
        amp,
        power,
        rest: character_weight(amp, power, if on { REST } else { 0. }),
        fixed: vec![],
    }
}
impl Character {
    fn update(
        &mut self,
        now: f64,
        values: [f32; 5],
        base_values: [f32; 5],
        enabled: bool,
        base_changed: bool,
        kind: CharacterKind,
    ) {
        let dt = self.at.map_or(0., |at| (now - at).max(0.) as f32);
        let continuous = self.at.is_some() && dt <= 0.25;
        self.at = Some(now);
        let on = enabled;
        if !on {
            self.energy = 0.;
        } else if !self.geometry.enabled {
            self.energy = REST;
        } else {
            self.energy = REST + (self.energy - REST) * (-dt / (0.25 + 2. * values[2])).exp();
            self.energy = (self.energy
                + 0.5
                    * values
                        .iter()
                        .zip(self.observed)
                        .map(|(a, b)| (*a - b).abs())
                        .sum::<f32>())
            .min(1.);
        }
        self.observed = values;
        if on && continuous && self.hz != 0 {
            self.phase = (self.phase + dt).rem_euclid(8.);
        }
        let base_changed = base_changed
            || self.geometry.rings.is_empty()
            || self.geometry.base_values != base_values
            || self.geometry.enabled != on;
        let view_changed = self.kind != Some(kind);
        let changed = self.geometry.values != values || self.geometry.enabled != on;
        // Both views now draw the string character, in their own boxes.
        let ready = !self.geometry.strings.is_empty();
        let tick = if on && self.hz > 0 {
            (now * self.hz as f64).floor() as i64
        } else {
            0
        };
        // Effective CV can change at60Hz without rebuilding the character at
        // that rate. Canonical edits and On/Off still redraw immediately.
        if !base_changed
            && !view_changed
            && self.geometry.enabled == on
            && ready
            && self.pose_tick == tick
        {
            return;
        }
        self.geometry.values = values;
        self.geometry.enabled = on;
        if changed || view_changed || !ready {
            self.prepare_string_modes(values, on);
        }
        if base_changed {
            self.geometry.base_values = base_values;
            self.geometry.rings.clear();
            for k in 1..=10 {
                let mut mode = character_ring_mode(k, base_values, on);
                mode.fixed = (1..=1 + ((1. - base_values[2]) * 6.) as usize)
                    .map(|tail| CharacterTail {
                        radius: mode.at + tail as f32 * 2.4,
                        color: RINGS_INK.mix(0.10 * mode.rest / tail as f32),
                    })
                    .collect();
                self.geometry.rings.push(mode);
            }
        }
        if !changed && !base_changed && !view_changed && ready && self.pose_tick == tick {
            return;
        }
        self.pose_tick = tick;
        self.pose_energy = if self.hz == 0 && on {
            REST
        } else {
            self.energy
        };
        // Hidden pictures consume no pose/stencil work. A kind change above
        // forces preparation even when navigation occurs within the same tick.
        self.kind = Some(kind);
        match kind {
            CharacterKind::Strings => {
                self.geometry.ring_poses.clear();
                self.prepare_string_poses(on, FACE_STRINGS);
            }
            CharacterKind::Rack => {
                self.geometry.ring_poses.clear();
                self.prepare_string_poses(on, RACK_STRINGS);
            }
        }
    }
    fn prepare_string_modes(&mut self, values: [f32; 5], on: bool) {
        self.geometry.strings.clear();
        let [s, b, d, pos, _] = values;
        let rest_energy = if on { REST } else { 0. };
        for k in 1..=12 {
            let kf = k as f32;
            let amp = ((std::f32::consts::PI * kf * pos).sin().abs()
                * (-(kf - 1.) * (1. - b) * 0.55).exp())
            .max(0.04);
            let power = 1. + 0.35 * (kf - 1.) * (1.15 - d);
            let rest = character_weight(amp, power, rest_energy);
            let at = 364. * (character_ratio(kf, s) - 1.) / (character_ratio(12., s) - 1.);
            self.geometry.strings.push(CharacterMode {
                at,
                amp,
                power,
                rest,
                fixed: vec![],
            });
        }
    }
    fn prepare_string_poses(&mut self, on: bool, b: StringBox) {
        self.geometry.string_poses.clear();
        let spread = b.half / 364.;
        for (n, m) in self.geometry.strings.iter().enumerate() {
            let k = (n + 1) as f32;
            let ek = self.pose_energy.powf(m.power);
            let reach = 9. * m.amp * ek * spread.max(0.7);
            let weight = m.amp * (0.30 + 0.70 * ek);
            let lens_color = RINGS_INK.mix(0.10 * weight);
            let moving = on && self.hz > 0 && reach >= STILL;
            let swing =
                reach * (std::f32::consts::TAU * (0.5 + 0.25 * k) * self.phase + 1.7 * k).cos();
            for side in if n == 0 { &[1.][..] } else { &[-1., 1.][..] } {
                let x = b.cx + *side * m.at * spread;
                let line = moving.then(|| {
                    character_line(
                        string_modes()[n]
                            .iter()
                            .enumerate()
                            .map(|(j, v)| (x + side * swing * v, b.top + b.h * j as f32 / 24.))
                            .collect(),
                        weight,
                    )
                });
                let mut lens = vec![];
                // One narrow cached stencil per lobe, rather than a row of tiny AA strokes.
                if moving && reach > 2. {
                    let left = (x - reach).floor() as i32;
                    let width = (2. * reach).ceil() as i32 + 1;
                    for lobe in 0..n + 1 {
                        let y0 = b.top + b.h * lobe as f32 / k;
                        let h = b.h / k;
                        let bounds = Rect(left, y0.floor() as i32, width, h.ceil() as i32 + 1);
                        let samples = (0..width)
                            .map(|xx| {
                                let distance = ((left + xx) as f32 + 0.5 - x).abs() / reach;
                                if distance >= 1. {
                                    (f32::NAN, f32::NAN)
                                } else {
                                    let edge = distance.asin() / std::f32::consts::PI;
                                    let top = (y0 + h * edge - bounds.1 as f32) / bounds.3 as f32;
                                    let bottom =
                                        (y0 + h * (1. - edge) - bounds.1 as f32) / bounds.3 as f32;
                                    (1. - bottom, 1. - top)
                                }
                            })
                            .collect::<Vec<_>>();
                        lens.push((ColumnPicture::new(bounds, &samples, 0.5), lens_color));
                    }
                }
                self.geometry
                    .string_poses
                    .push(CharacterPose { line, lens });
            }
        }
    }
}

/// Rack 0's captions for Drift's and Scatter's controls (motion IDS 1..6 and
/// 7..14), shared by the plate and its edit readout.
const DRIFT_CAPTIONS: [&str; 5] = ["Rate", "Slope", "Shape", "Smooth", "Shift"];
const SCATTER_CAPTIONS: [&str; 7] = [
    "Rate", "Bias", "Spread", "Steps", "Loop", "Length", "Jitter",
];

impl App {
    pub(super) fn draw_motion(&mut self, p: &mut Painter) {
        if self.motion_ui.view == 5 {
            self.draw_envelope_follower(p);
            return;
        }
        #[cfg(test)]
        let _scope = crate::draw::tests::measure(p, 16);

        let previous_key = self.rack_ui.picture_key;
        self.prepare_rings_picture();
        let base_changed = previous_key != self.rack_ui.picture_key;
        let configured = self.rack_ui.picture.expect("configured shared controls");
        let enabled = configured.shade > 0.;
        let values = [
            "rings_structure",
            "rings_brightness",
            "rings_damping",
            "rings_position",
            "rings_note",
        ]
        .map(|id| self.rack_effective(id));
        let values = [
            values[0] / 100.,
            values[1] / 100.,
            values[2] / 100.,
            values[3] / 100.,
            (values[4] - 24.) / 72.,
        ]
        .map(|v| if v.is_finite() { v.clamp(0., 1.) } else { 0. });
        let values = if enabled {
            values
        } else {
            [
                configured.values[0],
                configured.values[1],
                configured.values[2],
                configured.values[3],
                values[4],
            ]
        };
        let key = self.rack_ui.picture_key;
        let base_values = [
            key[0] / 100.,
            key[1] / 100.,
            key[2] / 100.,
            key[3] / 100.,
            (key[4] - 24.) / 72.,
        ];
        if matches!(self.motion_ui.view, 0 | 3) {
            self.rack_ui.character.update(
                self.macro_seconds(),
                values,
                base_values,
                enabled,
                base_changed,
                if self.motion_ui.view == 0 {
                    CharacterKind::Strings
                } else {
                    CharacterKind::Rack
                },
            );
        } else {
            self.rack_ui.character.at = None;
        }
        if self.motion_ui.view <= 3 {
            let hits = self.hits.len();
            p.scene(
                &format!("rack:{}", self.motion_ui.view),
                if self.patch_ui.module_nav {
                    "module-tabs"
                } else {
                    "configured-layout"
                },
                Rect(0, 50, 800, 374),
                |p, furniture| {
                    match self.motion_ui.view {
                        0 => self.draw_rings_face(p),
                        1 | 2 => self.draw_source_face(p),
                        _ => self.draw_rack_home(p),
                    }
                    if furniture {
                        self.hits.truncate(hits);
                    }
                },
            );
        } else {
            self.draw_source_face(p);
        }
        self.draw_chain_buttons(p);
        // The rack readout is drawn after the status bar (patch_draw), so a
        // connection readout in the footer slot is not painted over.
        if self.motion_ui.actions.is_some() || self.motion_ui.learn.is_some() {
            self.draw_motion_actions(p);
        }
    }
    pub(super) fn rack_hit(&mut self, r: Rect, item: Item) {
        self.hits.push(Hit {
            r,
            a: Action::PatchItem(item),
        });
    }
    pub(super) fn rack_setting_hit(&mut self, r: Rect, id: &str) {
        let item = Item::Setting(self.setting_index(id));
        if self.patch_ui.page != patch_root::PLAY
            || (id != "pitch" || self.get("sample_mode") != 2.)
                && (id != "tape_slew" || self.get("sample_mode") == 2.)
        {
            self.rack_hit(r, item);
        }
    }
    pub(super) fn rack_value_color(&self, item: Item) -> Color {
        if self.rack_focus(item).is_some()
            || matches!(item, Item::Setting(i) if self.readout_target() == Some(LiveTarget::Setting(i)))
        {
            VALUE_FOCUS
        } else {
            INK
        }
    }
    fn rack_focus(&self, item: Item) -> Option<Color> {
        if self.motion_ui.route_grab.as_ref().is_some_and(|g| {
            crate::motion::target_id(g.target)
                .is_some_and(|id| item == Item::Setting(self.setting_index(id)))
        }) || self.patch_ui.drawn.1 == Some(item)
        {
            Some(VALUE_FOCUS)
        } else if !self.patch_ui.on_strip && self.patch_ui.drawn.0 == Some(item) {
            Some(VALUE_FOCUS)
        } else {
            None
        }
    }
    pub(super) fn modulation_arcs(&self, id: &str) -> Vec<(f32, Color, bool)> {
        if self.instance_value(id).is_some() {
            return self.instance_arcs(id, self.audio_ui.instance.unwrap());
        }
        self.global_arcs(id)
    }
    /// Arcs of the shared (non-instance) control, whatever face is open.
    pub(super) fn global_arcs(&self, id: &str) -> Vec<(f32, Color, bool)> {
        self.modulation_arcs_for(
            id,
            self.motion_ui.armed,
            self.motion_ui
                .route_grab
                .as_ref()
                .map(|g| (g.source, g.target)),
        )
    }
    /// Arcs of one added instance's control, by its node.
    pub(super) fn instance_arcs(&self, id: &str, node: u32) -> Vec<(f32, Color, bool)> {
        {
            let Some(t) = crate::motion::target_index(id) else {
                return vec![];
            };
            return (0..8)
                .chain(std::iter::once(crate::follower::SOURCE))
                .filter_map(|source| {
                    let depth = if source == crate::follower::SOURCE {
                        self.shared.motion.envelope.depth(node, t)
                    } else {
                        self.shared.motion.instance_depth(node, t, source)
                    };
                    let grabbed = self.motion_ui.route_grab.as_ref().is_some_and(|g| {
                        g.node == Some(node) && g.source == source && g.target == t
                    });
                    (depth != 0. || grabbed).then_some((
                        depth / crate::motion::depth_limit(t),
                        source_color(source),
                        grabbed,
                    ))
                })
                .collect();
        }
    }
    fn modulation_arcs_for(
        &self,
        id: &str,
        armed: Option<usize>,
        grabbed: Option<(usize, usize)>,
    ) -> Vec<(f32, Color, bool)> {
        let rings = crate::motion::target_index(id);
        let mt = (0..crate::macros::Target::COUNT)
            .map(crate::macros::Target)
            .find(|t| t.id() == id);
        let mut arcs = vec![];
        if let Some(t) = rings {
            let depth = self.shared.motion.envelope.depth(0, t);
            if depth != 0. || grabbed == Some((crate::follower::SOURCE, t)) {
                arcs.push((
                    depth / crate::motion::depth_limit(t),
                    BLUE,
                    grabbed == Some((crate::follower::SOURCE, t)),
                ));
            }
            for (s, depth) in self.shared.motion.depths(t).into_iter().enumerate() {
                if depth != 0. {
                    arcs.push((
                        depth / crate::motion::depth_limit(t),
                        source_color(s).mix(if armed.is_some_and(|a| a != s) {
                            0.55
                        } else {
                            1.
                        }),
                        grabbed == Some((s, t)),
                    ));
                }
            }
        }
        if let Some(t) = mt {
            for m in 0..4 {
                for route in self.patch().macros.0[m].routes {
                    if route.target == Some(t) && route.amount != 0. {
                        let (lo, hi, _) = t.range();
                        arcs.push((route.amount / (hi - lo), MACRO_COLORS[m], false));
                    }
                }
            }
        }
        arcs
    }
    pub(super) fn rack_knob(
        &mut self,
        p: &mut Painter,
        id: &str,
        x: f32,
        y: f32,
        r: f32,
        label: &str,
        physical: &str,
    ) {
        // Lay out around the dial actually drawn (page dials snap to the scale).
        let r = super::rack::dial_radius(r);
        let i = self.setting_index(id);
        // Compare this control independently when focus adds/removes brackets.
        p.group(0x524b43540000 + i as u64, |p| {
            let base = self.get(id);
            let target = LiveTarget::Setting(i);
            let fraction = self.range_fraction(target, base);
            let arcs = self.modulation_arcs(id);
            let live = if arcs.is_empty() {
                None
            } else {
                Some(self.range_fraction(target, self.rack_effective(id)))
            };
            let fixed = self.binding_legend(i);
            let context = if physical.is_empty() {
                None
            } else {
                fixed.or_else(|| {
                    ["A", "D", "S", "R", "Sides", "Tilt", "Curve"]
                        .into_iter()
                        .find(|name| *name == physical)
                })
            };
            let value = if r <= 20. {
                String::new()
            } else {
                self.field_text(i, base)
            };
            let caption = context
                .filter(|_| r > 13.)
                .map_or(0., |c| super::rack::caption_width(p, 16, label, Some(c)));
            knob(
                p,
                Knob {
                    caption_width: caption,
                    unit: self.dial_unit(i),
                    x,
                    y,
                    r,
                    base: fraction,
                    live,
                    zero: self.target_zero(target),
                    label: if r <= 13. || context.is_some() {
                        ""
                    } else {
                        label
                    },
                    value: &value,
                    value_color: self.rack_value_color(Item::Setting(i)),
                    arcs,
                    focus: if self.motion_ui.view == 0
                        && self.in_patch_root()
                        && self.patch_ui.page == patch_root::RESONATOR
                    {
                        None
                    } else {
                        self.rack_focus(Item::Setting(i))
                    },
                    legend: "",
                },
            );
            if let Some(control) = context {
                if r > 13. {
                    control_caption(
                        p,
                        x,
                        y - r - 31.,
                        16,
                        label,
                        Some(control),
                        if self.rack_focus(Item::Setting(i)).is_some() {
                            VALUE_FOCUS
                        } else {
                            crate::draw::CONTROL_LABEL
                        },
                    );
                }
            }
            if r <= 13. {
                control_caption(
                    p,
                    x,
                    y + 16.,
                    14,
                    label,
                    context,
                    if self.rack_focus(Item::Setting(i)).is_some() {
                        VALUE_FOCUS
                    } else {
                        crate::draw::CONTROL_LABEL
                    },
                );
            }

            self.rack_setting_hit(
                if r <= 13. {
                    let width = (p.width_in(Face::Condensed, label, 13).ceil() as i32 + 8).max(40);
                    Rect(
                        x as i32 - width / 2,
                        (y - r - 7.) as i32,
                        width,
                        (r + 41.) as i32,
                    )
                } else {
                    Rect(
                        (x - r - 14.) as i32,
                        (y - r - 32.) as i32,
                        (2. * r + 28.) as i32,
                        (2. * r + 68.) as i32,
                    )
                },
                id,
            );
        });
    }
    pub(super) fn rack_header_switch(
        &mut self,
        p: &mut Painter,
        x: i32,
        y: i32,
        id: &str,
        label: &str,
    ) {
        let i = self.setting_index(id);
        let labels = if label == "On" {
            &["On", "Off"][..]
        } else {
            &[label][..]
        };
        let width = labels
            .iter()
            .flat_map(|label| [Face::Regular, Face::Bold].map(|face| p.width_in(face, label, 16)))
            .fold(0f32, f32::max)
            .ceil() as i32;
        let r = Rect(x - 4, y - 6, width + 20, 30);
        p.live(|p| {
            led(p, x as f32, y as f32 + 9., self.get(id), BLUE, 4.);
            p.text_in(
                if self.get(id) > 0. {
                    Face::Bold
                } else {
                    Face::Regular
                },
                x + 12,
                y,
                16,
                if label == "On" && self.get(id) == 0. {
                    "Off"
                } else {
                    label
                },
                if self.rack_focus(Item::Setting(i)).is_some() {
                    VALUE_FOCUS
                } else if self.get(id) > 0. {
                    INK
                } else {
                    INK2
                },
            );
            if let Some(c) = self.rack_focus(Item::Setting(i)) {
                brackets(p, r, c);
            }
        });
        self.rack_setting_hit(r, id);
    }
    fn draw_source_header_rate(&self, p: &mut Painter, bank: usize, right: i32) {
        let enabled = self.get(if bank == 0 {
            "motion_tides_enabled"
        } else {
            "motion_marbles_enabled"
        }) > 0.;
        // The rack plate's state: its LED shows activity, so only Off is
        // spelled out. The rate is on the Rate dial.
        if enabled {
            return;
        }
        let text = "Off";
        p.live(|p| {
            p.text_right(Face::Condensed, right, 60, 13, text, INK3);
        });
    }
    fn draw_rack_home(&mut self, p: &mut Painter) {
        if p.interface.rack == crate::appearance::RackLayout::Dials {
            return self.draw_rack_dials(p);
        }
        self.draw_rack_plates(p);
        for (n, id) in crate::motion::IDS[1..6].iter().enumerate() {
            let (x, y) = [
                (424., 202.),
                (482., 202.),
                (540., 202.),
                (453., 258.),
                (511., 258.),
            ][n];
            self.rack_knob(p, id, x, y, 13., DRIFT_CAPTIONS[n], "");
        }
        for (n, id) in crate::motion::IDS[7..14].iter().enumerate() {
            let (x, y) = [
                (608., 202.),
                (657., 202.),
                (706., 202.),
                (755., 202.),
                (623., 258.),
                (682., 258.),
                (741., 258.),
            ][n];
            self.rack_knob(p, id, x, y, 13., SCATTER_CAPTIONS[n], "");
        }
        for b in 0..2 {
            p.round_rect(
                Rect(
                    if b == 0 { 400 } else { 588 },
                    304,
                    if b == 0 { 164 } else { 188 },
                    if b == 0 { 92 } else { 110 },
                ),
                5,
                TAB,
            );
            for n in 0..4 {
                let s = b * 4 + n;
                p.group(0x524b53430000 + s as u64, |p| {
                    let x = Self::rack_jack_x(s);
                    let item = Item::MotionSource(s);
                    let sy = if b == 0 { 372. } else { 346. };
                    led(
                        p,
                        x,
                        if b == 0 { 320. } else { 310. },
                        (self.motion_ui.cv[s] + 1.) / 2.,
                        source_color(s),
                        4.,
                    );
                    center(
                        p,
                        x,
                        if b == 0 { 331. } else { 320. },
                        16,
                        if b == 0 {
                            ["1", "2", "3", "4"][n]
                        } else {
                            ["X1", "X2", "X3", "Y"][n]
                        },
                        INK2,
                    );
                    jack(
                        p,
                        x,
                        sy,
                        s,
                        self.motion_ui.armed == Some(s),
                        !self.patch_ui.on_strip && self.patch_active() == item,
                    );
                    self.rack_hit(Rect(x as i32 - 18, sy as i32 - 14, 36, 28), item);
                });
            }
        }
        self.draw_rack_resonate_header(p);
        for (target, x, y, physical) in RACK_SOUND_KNOBS {
            self.rack_knob(
                p,
                crate::resonator::MOD_IDS[target],
                x,
                y,
                13.,
                destination_name(target),
                physical,
            );
        }
        self.draw_input_row(p);
        self.draw_trigger_outputs(p, false);
        let focus = (!self.patch_ui.on_strip).then(|| self.patch_active());
        self.draw_rack_cables(
            p,
            focus,
            self.motion_ui.armed,
            self.motion_ui
                .route_grab
                .as_ref()
                .map(|g| (g.source, g.target)),
        );
        // Keep the source label available for arming; its connected plug
        // reopens that trigger route, like the route badges on the faces.
        for source in 12..15 {
            if self.motion_depth(source, TRIGGER_TARGET) != 0. {
                let (x, y) = Self::rack_source_point(source);
                self.rack_hit(
                    Rect(x as i32 - 11, y as i32 - 11, 22, 22),
                    Item::MotionConnection(source, TRIGGER_TARGET),
                );
            }
        }
        if let Some(s) = self.motion_ui.armed.filter(|s| *s < 8) {
            if self.motion_ui.route_grab.is_none() {
                // The free plug follows the encoder across the input row.
                let target = match focus {
                    Some(Item::Setting(i)) => crate::resonator::MOD_IDS
                        .iter()
                        .position(|id| self.setting_index(id) == i),
                    _ => None,
                };
                let a = Self::rack_source_point(s);
                match target {
                    Some(t) => {
                        hang_cable(p, a, Self::rack_socket(t), source_color(s), true);
                        plugs(p, a, Self::rack_socket(t), source_color(s));
                    }
                    None => dangling_cable(p, a, source_color(s)),
                }
            }
        }
    }
    /// Plates, titles, switches and pictures, shared by the shipped Rack and
    /// the large-dial experiment.
    fn draw_rack_plates(&mut self, p: &mut Painter) {
        plate(p, Rect(392, 50, 180, 368), "Drift", Some(0));
        plate(p, Rect(580, 50, 204, 368), "Scatter", Some(1));
        // The primary instance by its stable name, as the bar, Select and
        // Routing name it beside Resonate 2.
        plate(p, Rect(16, 50, 368, 368), "Resonate 1", Some(2));
        // Each title opens its plugin's face, which returns to this title.
        for (view, name, x) in [
            (0, "Resonate 1", 16),
            (1, "Drift", 392),
            (2, "Scatter", 580),
        ] {
            let width = p.width_in(Face::Bold, name, 16).ceil() as i32;
            let r = Rect(x + 6, 54, width + 52, 32);
            p.outline(r, 1, CAP_EDGE);
            let arrow = (x + 48 + width) as f32;
            p.stroke_aa(&[(arrow, 65.), (arrow + 4., 69.), (arrow, 73.)], 1.4, INK2);
            self.rack_hit(r, Item::MotionView(view));
            if !self.patch_ui.on_strip && self.patch_active() == Item::MotionView(view) {
                brackets(p, r, VALUE_FOCUS);
            }
        }
        for (b, x) in [(0, 506.), (1, 720.)] {
            let id = if b == 0 {
                "motion_tides_enabled"
            } else {
                "motion_marbles_enabled"
            };
            led(p, x, 71., self.get(id), source_color(b * 4), 3.5);
            self.draw_source_header_rate(p, b, if b == 0 { 558 } else { 770 });
        }
        self.draw_tides_picture(p, Rect(404, 98, 156, 76), false);
        self.draw_marbles_picture(p, Rect(592, 98, 116, 76), false);
        self.draw_deja(p, 744., 132., 25.);
    }
    fn draw_rack_resonate_header(&mut self, p: &mut Painter) {
        // Resonate's header and compact selectors leave the input row clear.
        self.draw_strings_in(p, RACK_STRINGS);
        self.rack_header_switch(p, 238, 59, "rings_enabled", "On");
        // Bypass is a separate setting, not the alternative to On.
        p.rect(Rect(288, 58, 1, 22), RULE);
        self.rack_header_switch(p, 296, 59, "rings_bypass", "Bypass");
        p.live(|p| {
            let mi = self.setting_index("rings_model");
            for n in 0..3 {
                let r = Rect(302 + n * 26, 98, 24, 20);
                let on = self.get("rings_model") as i32 == n;
                p.round_rect(r, 3, if on { BLUE_WASH } else { CAP });
                p.outline(r, 1, if on { OUTLINE } else { TRACK });
                model_icon(
                    p,
                    (r.0 + 2) as f32,
                    99.,
                    n as usize,
                    if on { INK2 } else { INK3 },
                );
                if self
                    .patch_ui
                    .choice
                    .is_some_and(|(i, v)| self.catalog[i].id == "rings_model" && v as i32 == n)
                {
                    brackets(p, r, VALUE_FOCUS);
                }
            }
            let (name, editing) = self.choice_shown(mi);
            let value_color = self.rack_value_color(Item::Setting(mi));
            p.fit_in(
                Face::Condensed,
                302,
                120,
                13,
                80,
                &if editing { format!("< {name} >") } else { name },
                if value_color == INK {
                    crate::draw::CONTROL_LABEL
                } else {
                    value_color
                },
            );
            let bounds = Rect(298, 94, 84, 42);
            self.rack_setting_hit(bounds, "rings_model");
            if let Some(c) = self.rack_focus(Item::Setting(mi)) {
                brackets(p, bounds, c);
            }
            let vi = self.setting_index("rings_voices");
            for n in 0..3 {
                let r = Rect(302 + n * 26, 142, 24, 16);
                let on = self.get("rings_voices") as i32 == n;
                p.round_rect(r, 3, if on { BLUE_WASH } else { CAP });
                p.outline(r, 1, if on { OUTLINE } else { TRACK });
                center(
                    p,
                    (r.0 + 12) as f32,
                    143.,
                    11,
                    ["1", "2", "4"][n as usize],
                    if on { INK2 } else { INK3 },
                );
                if self
                    .patch_ui
                    .choice
                    .is_some_and(|(i, v)| self.catalog[i].id == "rings_voices" && v as i32 == n)
                {
                    brackets(p, r, VALUE_FOCUS);
                }
            }
            let voices_color = self.rack_value_color(Item::Setting(vi));
            p.text_in(
                Face::Condensed,
                302,
                158,
                13,
                "Voices",
                if voices_color == INK {
                    crate::draw::CONTROL_LABEL
                } else {
                    voices_color
                },
            );
            let vb = Rect(298, 138, 84, 36);
            self.rack_setting_hit(vb, "rings_voices");
            if let Some(c) = self.rack_focus(Item::Setting(vi)) {
                brackets(p, vb, c);
            }
        });
    }
    fn draw_rack_cables(
        &self,
        p: &mut Painter,
        focus: Option<Item>,
        armed: Option<usize>,
        grabbed: Option<(usize, usize)>,
    ) {
        let destination_indices: [usize; 7] =
            std::array::from_fn(|t| self.setting_index(crate::resonator::MOD_IDS[t]));
        let dest_of = |i: usize| destination_indices.iter().position(|at| *at == i);
        let mut drawn = self
            .motion_connections()
            .into_iter()
            .filter(|(s, _)| *s < 8 || (12..15).contains(s))
            .map(|(s, t)| {
                let related = match focus {
                    Some(Item::MotionSource(f)) => Some(f == s),
                    Some(Item::Setting(i)) => dest_of(i).map(|d| d == t),
                    Some(Item::MotionTrigger) => Some(t == TRIGGER_TARGET),
                    Some(Item::MotionConnection(fs, ft)) => Some(fs == s && ft == t),
                    _ => None,
                };
                let grabbed = grabbed == Some((s, t));
                let off = self.get(if s < 4 {
                    "motion_tides_enabled"
                } else {
                    "motion_marbles_enabled"
                }) == 0.;
                let quiet = armed.is_some_and(|a| a != s) || related == Some(false);
                let level = if off {
                    0.30
                } else if quiet {
                    0.36
                } else {
                    1.
                };
                let (a, b) = (
                    Self::rack_source_point(s),
                    Self::rack_socket(if t == TRIGGER_TARGET { 7 } else { t }),
                );
                (
                    related == Some(true) || grabbed,
                    a,
                    b,
                    source_color(s).mix(level),
                )
            })
            .collect::<Vec<_>>();
        // Long cables hang behind short ones; the selected path is drawn last.
        drawn.sort_by(|x, y| {
            x.0.cmp(&y.0)
                .then((y.2 .0 - y.1 .0).abs().total_cmp(&(x.2 .0 - x.1 .0).abs()))
        });
        let cable_version = |cables: &[(bool, (f32, f32), (f32, f32), Color)], p: &Painter| {
            std::iter::once(p.interface.wires as u32)
                .chain(cables.iter().flat_map(|(lift, a, b, color)| {
                    let rgb = color.rgb(p.theme, p.brightness);
                    [
                        u32::from(*lift),
                        a.0.to_bits(),
                        a.1.to_bits(),
                        b.0.to_bits(),
                        b.1.to_bits(),
                        u32::from_ne_bytes([rgb[0], rgb[1], rgb[2], 255]),
                    ]
                }))
                .collect()
        };
        // A shared socket has one visible plug: the last cable reaching it
        // supplies its colour. Keep that frontmost plug instead of painting
        // the same jack once for every connection (112 heads for 15 jacks in
        // the fully connected continuous bank).
        let mut jack_plugs = Vec::new();
        for (_, a, b, color) in drawn.iter().rev() {
            for at in [*b, *a] {
                if !jack_plugs.iter().any(|(point, _)| *point == at) {
                    jack_plugs.push((at, *color));
                }
            }
        }
        let tides_off = self.get("motion_tides_enabled") == 0.;
        let scatter_off = self.get("motion_marbles_enabled") == 0.;
        p.group(0x5241434b4341424c, |p| {
            if drawn.iter().any(|cable| cable.0) {
                // Focus changes only the foreground. The quiet, thin cables
                // retain one composition across all source/destination stops.
                let mut base = drawn.clone();
                for (lift, a, _, color) in &mut base {
                    *lift = false;
                    let source = (0..8)
                        .chain(12..15)
                        .find(|s| Self::rack_source_point(*s) == *a)
                        .expect("rack cable source");
                    let off = if source < 4 { tides_off } else { scatter_off };
                    *color = source_color(source).mix(if off { 0.30 } else { 0.36 });
                }
                base.sort_by(|x, y| {
                    (y.2 .0 - y.1 .0)
                        .abs()
                        .total_cmp(&(x.2 .0 - x.1 .0).abs())
                        .then(x.1 .0.total_cmp(&y.1 .0))
                        .then(x.2 .0.total_cmp(&y.2 .0))
                });
                p.keyed_stroke_bundle("rack-cables-base", cable_version(&base, p), |p| {
                    for (_, a, b, color) in &base {
                        cached_hang_cable(p, *a, *b, *color, false);
                    }
                });
                let focused = drawn
                    .iter()
                    .copied()
                    .filter(|cable| cable.0)
                    .collect::<Vec<_>>();
                p.keyed_stroke_bundle("rack-cables-focus", cable_version(&focused, p), |p| {
                    for (lift, a, b, color) in &focused {
                        cached_hang_cable(p, *a, *b, *color, *lift);
                    }
                });
                let plugs_version = std::iter::once(p.interface.wires as u32)
                    .chain(jack_plugs.iter().flat_map(|(at, color)| {
                        let rgb = color.rgb(p.theme, p.brightness);
                        [
                            at.0.to_bits(),
                            at.1.to_bits(),
                            u32::from_ne_bytes([rgb[0], rgb[1], rgb[2], 255]),
                        ]
                    }))
                    .collect();
                p.keyed_stroke_bundle("rack-cables-plugs", plugs_version, |p| {
                    for (at, color) in jack_plugs.iter().rev() {
                        plug(p, *at, *color);
                    }
                });
            } else {
                p.keyed_stroke_bundle("rack-cables", cable_version(&drawn, p), |p| {
                    for (lift, a, b, color) in &drawn {
                        cached_hang_cable(p, *a, *b, *color, *lift);
                    }
                    for (at, color) in jack_plugs.iter().rev() {
                        plug(p, *at, *color);
                    }
                });
            }
        });
    }

    /// Prepare only presentation data from the loaded shared bank. No
    /// navigation, parameter, input-capture or native-engine state is changed.
    pub(super) fn prepare_rack_cable_focus(&self, p: &mut Painter) {
        p.theme = self.appearance.theme;
        p.brightness = self.appearance.brightness;
        p.clip(None);
        // Individual wires are built only here, before audio starts.
        for lifted in [true, false] {
            p.begin_frame(true);
            for (source, target) in self.motion_connections() {
                if source >= 8 && !(12..15).contains(&source) {
                    continue;
                }
                let off = self.get(if source < 4 {
                    "motion_tides_enabled"
                } else {
                    "motion_marbles_enabled"
                }) == 0.;
                let level = if off {
                    0.30
                } else if lifted {
                    1.
                } else {
                    0.36
                };
                prepare_cable_drawing(
                    p,
                    Self::rack_source_point(source),
                    Self::rack_socket(if target == TRIGGER_TARGET { 7 } else { target }),
                    source_color(source).mix(level),
                    lifted,
                );
            }
        }
        let mut states = Vec::new();
        for target in 0..7 {
            let focus = Some(Item::Setting(
                self.setting_index(crate::resonator::MOD_IDS[target]),
            ));
            for source in 0..8 {
                states.push((focus, Some(source)));
            }
        }
        // Keep ordinary navigation most recent if the byte budget evicts a
        // less common armed-source variant during preparation.
        for source in 0..8 {
            states.push((Some(Item::MotionSource(source)), Some(source)));
        }
        for target in 0..7 {
            states.push((
                Some(Item::Setting(
                    self.setting_index(crate::resonator::MOD_IDS[target]),
                )),
                None,
            ));
        }
        states.push((None, None));
        for (focus, armed) in states {
            p.begin_frame(true);
            self.draw_rack_cables(p, focus, armed, None);
        }
        for armed in std::iter::once(None).chain((0..8).map(Some)) {
            p.begin_frame(true);
            for (target, x, y, _) in RACK_SOUND_KNOBS {
                let id = crate::resonator::MOD_IDS[target];
                let index = self.setting_index(id);
                let control = LiveTarget::Setting(index);
                knob(
                    p,
                    Knob {
                        caption_width: 0.,
                        unit: "",
                        x,
                        y,
                        r: 13.,
                        base: self.range_fraction(control, self.get(id)),
                        live: None,
                        zero: self.target_zero(control),
                        label: "",
                        value: "",
                        value_color: INK,
                        arcs: self.modulation_arcs_for(id, armed, None),
                        focus: None,
                        legend: "",
                    },
                );
            }
        }
        // Leave the quiet base wires recent for the first topology edit.
        p.begin_frame(true);
        for (source, target) in self.motion_connections() {
            if source >= 8 && !(12..15).contains(&source) {
                continue;
            }
            let off = self.get(if source < 4 {
                "motion_tides_enabled"
            } else {
                "motion_marbles_enabled"
            }) == 0.;
            prepare_cable_drawing(
                p,
                Self::rack_source_point(source),
                Self::rack_socket(if target == TRIGGER_TARGET { 7 } else { target }),
                source_color(source).mix(if off { 0.30 } else { 0.36 }),
                false,
            );
        }
        // Recorded preparation is never replayed or presented.
        p.begin_frame(false);
    }

    fn draw_input_row(&mut self, p: &mut Painter) {
        let armed = self.motion_ui.armed;
        for (t, name, x) in INPUT_ROW {
            let item = if t == 7 {
                Item::MotionTrigger
            } else {
                Item::Setting(self.setting_index(crate::resonator::MOD_IDS[t]))
            };
            let patched = if t == 7 {
                self.shared.motion.trigger_mask != 0
            } else {
                (0..12).any(|s| self.motion_depth(s, t) != 0.)
            };
            let focused = !self.patch_ui.on_strip
                && (self.patch_active() == item
                    || (t == 7
                        && matches!(
                            self.patch_active(),
                            Item::MotionConnection(_, TRIGGER_TARGET)
                        )));
            let y = INPUT_Y;
            let w = p.width_in(Face::Condensed, name, 13);
            p.text_in(
                Face::Condensed,
                (x - w / 2.).round() as i32,
                344,
                13,
                name,
                if focused {
                    VALUE_FOCUS
                } else if patched {
                    INK2
                } else {
                    INK3
                },
            );
            p.disc_aa(x, y, 8.5, CAP);
            p.circle(x, y, 8.5, 1.6, JACK);
            p.disc_aa(x, y, 3.6, BACKGROUND);
            p.live(|p| {
                let candidate = match armed {
                    Some(s) if (12..15).contains(&s) => t == 7,
                    Some(s) if crate::follower::continuous(s) => t != 7,
                    _ => false,
                };
                if candidate {
                    p.circle(x, y, 12., 1.6, source_color(armed.unwrap()).mix(0.7));
                }
                if t == 7 && self.motion_ui.triggers[0] & self.shared.motion.trigger_mask != 0 {
                    p.circle(x, y, 11.5, 2., MARBLES);
                }
            });
            let r = Rect(x as i32 - 21, 340, 42, 46);
            self.rack_hit(r, item);
            if t == 7 && focused {
                brackets(p, r, VALUE_FOCUS);
            }
        }
    }
    pub(super) fn prepare_rack_geometry(p: &mut Painter) {
        // These are the same continuous and trigger endpoints as the Rack.
        // Only Painter geometry is populated; no Bank or route state is read.
        let pairs = (0..8)
            .flat_map(|s| (0..7).map(move |t| (s, t)))
            .chain((12..15).map(|s| (s, 7)));
        for (source, target) in pairs {
            for lifted in [false, true] {
                prepare_cable_geometry(
                    p,
                    Self::rack_source_point(source),
                    Self::rack_socket(target),
                    lifted,
                );
            }
        }
    }
    fn rack_source_point(s: usize) -> (f32, f32) {
        if (12..15).contains(&s) {
            ([635., 682., 728.][s - 12], 381.)
        } else {
            (Self::rack_jack_x(s), if s < 4 { 372. } else { 346. })
        }
    }
    fn rack_jack_x(s: usize) -> f32 {
        [420., 461., 503., 544., 612., 659., 705., 752.][s]
    }
    fn rack_socket(t: usize) -> (f32, f32) {
        (
            INPUT_ROW.iter().find(|r| r.0 == t).map_or(42., |r| r.2),
            INPUT_Y,
        )
    }
    fn draw_motion_header(
        &mut self,
        p: &mut Painter,
        name: &str,
        family: usize,
        color: Color,
    ) -> i32 {
        // The family colour belongs to the glyph; every module title is ink.
        glyph(p, 24., 60., family, color);
        p.text_in(Face::Bold, 50, 55, 20, name, INK);
        50 + p.width_in(Face::Bold, name, 20).ceil() as i32 + 22
    }
    pub(super) fn choice_shown(&self, index: usize) -> (String, bool) {
        let draft = self.patch_ui.choice.filter(|(i, _)| *i == index);
        let value = draft.map_or_else(|| self.get(&self.catalog[index].id), |(_, value)| value);
        (self.field_text(index, value), draft.is_some())
    }
    fn draw_trigger_destination(&mut self, p: &mut Painter) {
        p.live(|p| {
            let mask = if self.audio_ui.instance == Some(2) {
                self.shared.motion.second_trigger_mask
            } else {
                self.shared.motion.trigger_mask
            };
            let r = Rect(20, 386, 200, 30);
            p.round_rect(r, 3, CAP);
            let incoming = self.motion_ui.triggers[0] & mask;
            led(p, 122., 401., f32::from(incoming != 0), MARBLES, 4.);
            socket(
                p,
                34.,
                401.,
                self.motion_ui
                    .armed
                    .filter(|s| (12..15).contains(s))
                    .map(source_color),
            );
            p.text(50, 391, 16, "Trigger", INK2);
            self.rack_hit(r, Item::MotionTrigger);
            let armed = self.motion_ui.armed.filter(|s| (12..15).contains(s));
            if mask == 0 && armed.is_none() {
                p.text_right(Face::Condensed, 212, 391, 13, "Unused", INK3);
            }
            for lane in 0..3 {
                let source = 12 + lane;
                let connected = mask & (1 << lane) != 0;
                if !connected && armed != Some(source) {
                    continue;
                }
                let item = Item::MotionConnection(source, TRIGGER_TARGET);
                let badge = Rect(136 + 24 * lane as i32, 389, 24, 22);
                let focused = !self.patch_ui.on_strip && self.patch_active() == item;
                let text = if armed == Some(source) {
                    if connected {
                        "On".into()
                    } else {
                        "Off".into()
                    }
                } else {
                    format!("T{}", lane + 1)
                };
                center(
                    p,
                    (badge.0 + 12) as f32,
                    391.,
                    13,
                    &text,
                    if focused || armed == Some(source) {
                        VALUE_FOCUS
                    } else {
                        MARBLES
                    },
                );
                if connected && armed != Some(source) {
                    self.rack_hit(badge, item);
                }
                if focused {
                    brackets(p, badge, VALUE_FOCUS);
                }
            }
            if !self.patch_ui.on_strip && self.patch_active() == Item::MotionTrigger {
                brackets(p, r, VALUE_FOCUS);
            }
        });
    }
    fn draw_trigger_outputs(&mut self, p: &mut Painter, face: bool) {
        p.live(|p| {
            for lane in 0..3 {
                let source = 12 + lane;
                let x = if face {
                    84. + 110. * lane as f32
                } else {
                    [635., 682., 728.][lane]
                };
                let label_y = if face { 365. } else { 357. };
                let jack_y = if face { 392. } else { 381. };
                let color = source_color(source);
                let fired = self.motion_ui.triggers[0] & (1 << lane) != 0;
                if face {
                    led(p, x - 19., label_y + 8., f32::from(fired), color, 3.);
                }
                center(
                    p,
                    if face { x + 3. } else { x },
                    label_y,
                    13,
                    &format!("T{}", lane + 1),
                    if fired && !face { color } else { INK2 },
                );
                jack(
                    p,
                    x,
                    jack_y,
                    source,
                    self.motion_ui.armed == Some(source),
                    false,
                );
                let r = if face {
                    Rect(x as i32 - 28, label_y as i32 - 3, 56, 44)
                } else {
                    Rect(x as i32 - 18, label_y as i32 - 3, 36, 37)
                };
                self.rack_hit(r, Item::MotionSource(source));
                if !self.patch_ui.on_strip && self.patch_active() == Item::MotionSource(source) {
                    brackets(p, r, VALUE_FOCUS);
                }
                if face {
                    for (node, mask, label, offset) in [
                        (None, self.shared.motion.trigger_mask, "R1", -39),
                        (Some(2), self.shared.motion.second_trigger_mask, "R2", 5),
                    ] {
                        let item = node
                            .map_or(Item::MotionConnection(source, TRIGGER_TARGET), |n| {
                                Item::InstanceConnection(source, n, TRIGGER_TARGET)
                            });
                        let selected = !self.patch_ui.on_strip && self.patch_active() == item;
                        let grabbed = self.motion_ui.route_grab.as_ref().is_some_and(|g| {
                            g.node == node && g.source == source && g.target == TRIGGER_TARGET
                        });
                        if mask & (1 << lane) != 0 || grabbed {
                            let r = Rect(x as i32 + offset, 406, 34, 16);
                            center(
                                p,
                                (r.0 + 17) as f32,
                                406.,
                                13,
                                label,
                                if selected { VALUE_FOCUS } else { color },
                            );
                            self.rack_hit(r, item);
                            if selected {
                                brackets(p, r, VALUE_FOCUS);
                            }
                        }
                    }
                }
            }
        });
    }
    fn draw_rings_face(&mut self, p: &mut Painter) {
        let on = self.draw_motion_header(
            p,
            if self.audio_ui.instance == Some(2) {
                "Resonate 2"
            } else {
                "Resonate"
            },
            2,
            INK,
        );
        self.rack_header_switch(p, on, 61, "rings_enabled", "On");
        self.rack_header_switch(p, on + 60, 61, "rings_bypass", "Bypass");
        p.stroke_aa(&[(16., 92.5), (784., 92.5)], 1., RULE);
        self.draw_rings_strings(p);
        p.stroke_aa(&[(454.5, 190.), (454.5, 412.)], 1., RULE);
        for (n, t) in [1, 2, 3, 4, 0, 5, 6].into_iter().enumerate() {
            let x = 72. + 109. * n as f32;
            let id = crate::resonator::MOD_IDS[t];
            self.rack_knob(
                p,
                id,
                x,
                238.,
                36.,
                destination_name(t),
                ["A", "D", "S", "R", "Sides", "Tilt", "Curve"][n],
            );
            socket(
                p,
                x,
                311.,
                self.motion_ui
                    .armed
                    .filter(|s| crate::follower::continuous(*s))
                    .map(source_color),
            );
            let bounds = Rect(x as i32 - 52, 170, 104, 166);
            if let Some(c) = self.rack_focus(Item::Setting(self.setting_index(id))) {
                brackets(p, bounds, c);
            }
            self.rack_setting_hit(bounds, id);
            self.draw_rack_chips(p, t, x as i32, 337);
        }
        p.live(|p| {
            for n in 0..3 {
                let r = Rect(440 + n * 40, 389, 32, 28);
                p.round_rect(
                    r,
                    3,
                    if self.get("rings_model") as i32 == n {
                        BLUE_WASH
                    } else {
                        CAP
                    },
                );
                p.outline(
                    r,
                    1,
                    if self.get("rings_model") as i32 == n {
                        INK2
                    } else {
                        TRACK
                    },
                );
                model_icon(
                    p,
                    (r.0 + 7) as f32,
                    394.,
                    n as usize,
                    if self.get("rings_model") as i32 == n {
                        INK
                    } else {
                        INK3
                    },
                );
                if self
                    .patch_ui
                    .choice
                    .is_some_and(|(i, v)| self.catalog[i].id == "rings_model" && v as i32 == n)
                {
                    // The candidate inside the field's edit frame: a plain
                    // outline, so the frame stays the only focus mark.
                    p.outline(r, 1, VALUE_FOCUS);
                }
                self.rack_setting_hit(r, "rings_model");
            }
            let mi = self.setting_index("rings_model");
            p.fit_in(
                Face::Condensed,
                562,
                393,
                16,
                122,
                &{
                    let (name, editing) = self.choice_shown(mi);
                    if editing {
                        format!("< {name} >")
                    } else {
                        name
                    }
                },
                self.rack_value_color(Item::Setting(mi)),
            );
            self.rack_setting_hit(Rect(436, 385, 246, 36), "rings_model");
            if let Some(c) = self.rack_focus(Item::Setting(mi)) {
                brackets(p, Rect(436, 385, 246, 36), c);
            }
            p.text_in(Face::Condensed, 688, 393, 13, "Voices", INK2);
            let vi = self.setting_index("rings_voices");
            let (voice, editing) = self.choice_shown(vi);
            let value = if editing {
                format!("< {voice} >")
            } else {
                voice
            };
            p.text_right(
                Face::Bold,
                778,
                393,
                16,
                &value,
                self.rack_value_color(Item::Setting(vi)),
            );
            self.rack_setting_hit(Rect(686, 387, 98, 34), "rings_voices");
            if let Some(c) = self.rack_focus(Item::Setting(vi)) {
                brackets(p, Rect(686, 387, 98, 34), c);
            }
        });
        self.draw_trigger_destination(p);
        p.live(|p| self.draw_capture(p));
    }
    #[cfg(test)]
    pub(super) fn diagnose_strings(&self, p: &mut Painter) {
        p.diagnose_aa_component(|p| self.draw_rings_strings(p));
    }
    fn draw_rings_strings(&self, p: &mut Painter) {
        self.draw_strings_in(p, FACE_STRINGS);
    }
    /// The Resonate string character in its box: the face's full width, or
    /// the Rack plate's picture band (the same 102..164 height as Drift/Scatter).
    fn draw_strings_in(&self, p: &mut Painter, b: StringBox) {
        p.live(|p| {
            #[cfg(test)]
            let _profile = crate::draw::tests::measure(p, 7);
            let character = &self.rack_ui.character;
            let geometry = &character.geometry;
            let spread = b.half / 364.;
            p.round_rect(b.well, 3, DEEP);
            let (top, bottom) = (b.top, b.top + b.h);
            let mut pose = 0;
            for (n, m) in geometry.strings.iter().enumerate() {
                for side in if n == 0 { &[1.][..] } else { &[-1., 1.][..] } {
                    let x = b.cx + *side * m.at * spread;
                    // Keep every mode group present when it enters/leaves rest.
                    // A visibility change must damage that mode, never the frame.
                    p.group(0x53540000 + pose as u64, |p| {
                        p.stroke_aa(&[(x - 3., top), (x + 3., top)], 1.5, OUTLINE);
                        p.stroke_aa(&[(x - 3., bottom), (x + 3., bottom)], 1.5, OUTLINE);
                        let animated = &geometry.string_poses[pose];
                        if let Some(line) = &animated.line {
                            for (lens, color) in &animated.lens {
                                p.columns(lens, *color);
                            }
                            line.draw(p);
                        } else {
                            p.stroke_aa(
                                &[(x, top), (x, bottom)],
                                1. + 1.5 * m.rest,
                                character_ink(m.rest),
                            );
                        }
                    });
                    pose += 1;
                }
            }
            let y = top + b.h * self.rack_effective("rings_position") / 100.;
            p.dashes_aa(
                ((b.well.0 + 8) as f32, y),
                (b.well.0 + b.well.2 - 8) as f32,
                false,
                SCREW,
            );
            p.disc_aa(b.cx, y, 3.5 + 2.5 * character.pose_energy, BACKGROUND);
            p.circle(b.cx, y, 3.5 + 2.5 * character.pose_energy, 1.8, INK);
        });
    }
    fn draw_rack_chips(&mut self, p: &mut Painter, t: usize, x: i32, y: i32) {
        p.live(|p| {
            let routes = (0..12)
                .chain(std::iter::once(crate::follower::SOURCE))
                .filter(|s| self.motion_depth(*s, t) != 0.)
                .collect::<Vec<_>>();
            let start = routes
                .iter()
                .position(|s| self.patch_active() == Item::MotionConnection(*s, t))
                .map_or(0, |n| n.saturating_sub(1));
            for (row, s) in routes.into_iter().skip(start).take(2).enumerate() {
                let label = if s < 4 {
                    format!("{}", s + 1)
                } else if s < 8 {
                    ["X1", "X2", "X3", "Y"][s - 4].into()
                } else if s == crate::follower::SOURCE {
                    "Env".into()
                } else {
                    format!("M{}", s - 7)
                };
                let value = format!("{:+.0}", self.motion_depth(s, t));
                let width = p.width_in(Face::Bold, &label, 13) as i32
                    + p.width_in(Face::Condensed, &value, 13) as i32
                    + 26
                    + if s < 4 { 16 } else { 0 };
                let px = x - width / 2;
                let yy = y + row as i32 * 27;
                let selected =
                    !self.patch_ui.on_strip && self.patch_active() == Item::MotionConnection(s, t);
                let w = signal_chip(
                    p,
                    px,
                    yy,
                    s,
                    &value,
                    if selected { VALUE_FOCUS } else { INK2 },
                );
                self.rack_hit(Rect(px, yy, w, 21), Item::MotionConnection(s, t));
                if !self.patch_ui.on_strip && self.patch_active() == Item::MotionConnection(s, t) {
                    brackets(p, Rect(px, yy, w, 21), VALUE_FOCUS);
                }
            }
        });
    }

    fn draw_source_face(&mut self, p: &mut Painter) {
        let bank = self.motion_ui.view - 1;
        let color = source_color(bank * 4);
        let on =
            self.draw_motion_header(p, if bank == 0 { "Drift" } else { "Scatter" }, bank, color);
        self.rack_header_switch(
            p,
            on,
            61,
            if bank == 0 {
                "motion_tides_enabled"
            } else {
                "motion_marbles_enabled"
            },
            "On",
        );
        // The detail page's own toggle shows On/Off; no second readout.
        let connection = match self.patch_active() {
            Item::MotionConnection(s, t) => Some((s, None, t)),
            Item::InstanceConnection(s, node, t) => Some((s, Some(node), t)),
            _ => None,
        };
        if let Some((source, node, target)) = connection {
            if source < 8 || (12..15).contains(&source) {
                p.text_in(
                    Face::Condensed,
                    24,
                    232,
                    13,
                    &format!(
                        "{} > {} depth  {}",
                        if source < 8 {
                            crate::motion::SOURCE_LABELS[source].to_string()
                        } else {
                            format!("Scatter T{}", source - 11)
                        },
                        self.motion_name(node, target),
                        if self.motion_ui.route_grab.is_some() {
                            "Select: keep  Esc: restore"
                        } else {
                            "Select: edit"
                        }
                    ),
                    INK2,
                );
                p.text_right(
                    Face::Condensed,
                    776,
                    232,
                    13,
                    &if source >= 12 {
                        let mask = if node == Some(2) {
                            self.shared.motion.second_trigger_mask
                        } else {
                            self.shared.motion.trigger_mask
                        };
                        if mask & (1 << (source - 12)) != 0 {
                            "On".into()
                        } else {
                            "Off".into()
                        }
                    } else {
                        format!(
                            "{:+.0} {}",
                            node.map_or_else(
                                || self.shared.motion.depth(target, source),
                                |n| self.shared.motion.instance_depth(n, target, source)
                            ),
                            crate::motion::target_unit(target)
                        )
                    },
                    VALUE_FOCUS,
                );
            }
        }
        if bank == 0 {
            self.draw_tides_picture(p, Rect(24, 266, 496, 148), true);
        } else {
            // Seed and Regenerate share one row above the picture, clear of
            // the distribution curve and the steps ring.
            p.live(|p| {
                p.text_in(
                    Face::Condensed,
                    24,
                    266,
                    16,
                    &format!(
                        "Seed {:04X} {:04X}",
                        self.shared.motion.seed >> 16,
                        self.shared.motion.seed & 65535
                    ),
                    INK2,
                );
                let button = Rect(224, 262, 120, 26);
                p.round_rect(button, 3, CAP_EDGE);
                p.round_rect(
                    Rect(button.0 + 1, button.1 + 1, button.2 - 2, button.3 - 2),
                    2,
                    CAP,
                );
                let focused =
                    !self.patch_ui.on_strip && self.patch_active() == Item::MotionRegenerate;
                let width = p.width_in(Face::Condensed, "Regenerate", 16);
                p.text_in(
                    Face::Condensed,
                    (button.0 as f32 + (button.2 as f32 - width) / 2.) as i32,
                    button.1 + 4,
                    16,
                    "Regenerate",
                    if focused { VALUE_FOCUS } else { INK2 },
                );
                self.rack_hit(button, Item::MotionRegenerate);
                if focused {
                    brackets(p, button, VALUE_FOCUS);
                }
            });
            self.draw_marbles_picture(p, Rect(24, 300, 320, 74), true);
            self.draw_deja(p, 444., 336., 40.);
        }
        p.round_rect(Rect(540, 260, 244, 158), 5, TAB);
        p.live(|p| {
            for n in 0..4 {
                let s = bank * 4 + n;
                let y = 280. + 38. * n as f32;
                led(p, 556., y, (self.motion_ui.cv[s] + 1.) / 2., color, 4.);
                p.text_in(
                    Face::Bold,
                    570,
                    y as i32 - 10,
                    18,
                    if bank == 0 {
                        ["1", "2", "3", "4"][n]
                    } else {
                        ["X1", "X2", "X3", "Y"][n]
                    },
                    INK2,
                );
                jack(
                    p,
                    618.,
                    y,
                    s,
                    self.motion_ui.armed == Some(s),
                    !self.patch_ui.on_strip && self.patch_active() == Item::MotionSource(s),
                );
                self.rack_hit(Rect(548, y as i32 - 17, 85, 34), Item::MotionSource(s));
                let routes = self.source_links(s);
                if routes.is_empty() {
                    p.text_right(Face::Regular, 776, y as i32 - 9, 16, "free", INK3);
                }
                let selected = routes.iter().position(|r| r.0 == self.patch_active());
                let start = selected
                    .map_or(0, |n| n.saturating_sub(1))
                    .min(routes.len().saturating_sub(2));
                if routes.len() > 2 {
                    p.text_in(
                        Face::Condensed,
                        570,
                        y as i32 + 9,
                        11,
                        &format!(
                            "{}-{}/{}",
                            start + 1,
                            (start + 2).min(routes.len()),
                            routes.len()
                        ),
                        INK3,
                    );
                }
                for (i, (item, name, depth)) in routes.into_iter().skip(start).take(2).enumerate() {
                    let yy = y - 7. + i as f32 * 17.;
                    p.stroke_aa(&[(628., y), (644., yy + 8.)], 1.5, color);
                    let value = format!("{depth:+.0}");
                    let available =
                        776 - 650 - p.width_in(Face::Bold, &value, 16).ceil() as i32 - 6;
                    p.fit_in(
                        Face::Condensed,
                        650,
                        yy as i32 + 1,
                        13,
                        available,
                        &name,
                        INK2,
                    );
                    let r = Rect(644, yy as i32 + 1, 134, 18);
                    self.rack_hit(r, item);
                    if !self.patch_ui.on_strip && self.patch_active() == item {
                        brackets(p, r, VALUE_FOCUS);
                    }
                    p.text_right(
                        Face::Bold,
                        776,
                        yy as i32,
                        16,
                        &value,
                        if !self.patch_ui.on_strip && self.patch_active() == item {
                            VALUE_FOCUS
                        } else {
                            color
                        },
                    );
                }
            }
        });
        p.stroke_aa(&[(24., 254.5), (784., 254.5)], 1., RULE);
        let ids = if bank == 0 {
            &crate::motion::IDS[1..6]
        } else {
            &crate::motion::IDS[7..14]
        };
        for (n, id) in ids.iter().enumerate() {
            let x = if bank == 0 {
                84. + 128. * n as f32
            } else {
                70. + 110. * n as f32
            };
            let label = crate::motion::LABELS[if bank == 0 { 1 + n } else { 7 + n }];
            let physical = ["A", "D", "S", "R", "Sides", "Tilt", "Curve"][n];
            self.rack_knob(
                p,
                id,
                x,
                170.,
                if bank == 0 { 28. } else { 26. },
                label,
                physical,
            );
        }
        if bank == 1 {
            self.draw_trigger_outputs(p, true);
        }
    }
    /// The grabbed depth's destination: its base and effective value, both
    /// from the owner being edited. An added instance reads its own base and
    /// routes, never the primary's.
    pub(super) fn armed_readout(&self) -> Option<(String, String)> {
        let g = self.motion_ui.route_grab.as_ref()?;
        let id = crate::motion::target_id(g.target)?;
        let index = self.setting_index(id);
        Some((
            self.field_text(index, self.get(id)),
            self.field_text(index, self.rack_effective(id)),
        ))
    }
    pub(super) fn draw_rack_readout(&mut self, p: &mut Painter) {
        if matches!(self.motion_ui.view, 1 | 2 | 5)
            && self.patch_ui.page == super::patch_root::RESONATOR
        {
            // Source faces already name the selected connection above their
            // graphics. The rack's armed-source popup would cover the last
            // output rows and can name a different, independently armed source.
            return;
        }
        // A number being edited reads out even while a source stays armed;
        // only a depth being edited keeps the armed source's readout.
        let editing = match self.live {
            Some(LiveEdit {
                target: LiveTarget::Setting(i),
                ..
            }) if self.motion_ui.route_grab.is_none() => Some(i),
            _ => None,
        };
        if editing.is_none() && self.motion_ui.armed.is_some_and(|s| (12..15).contains(&s)) {
            // The binary value is on its socket. Keep both ends of the cable
            // visible rather than covering Scatter's trigger jacks with a box.
            return;
        }
        if let Some(s) = self.motion_ui.armed.filter(|_| editing.is_none()) {
            let edited = self.motion_ui.route_grab.as_ref();
            let color = if self.toast_error && self.toast_visible() {
                RED
            } else if edited.is_some() {
                VALUE_FOCUS
            } else {
                source_color(s)
            };
            // The connection being made reads out in the footer's strip
            // slot on every page, never over the jacks it connects.
            let r = Rect(244, 429, 356, 46);
            let (x, y) = (r.0, r.1);
            p.round_rect(r, 5, color);
            p.round_rect(Rect(x + 2, y + 2, 352, 42), 4, BACKGROUND);
            if s < 4 {
                drift_glyph(p, (x + 11) as f32, (y + 6) as f32, source_color(s));
            } else {
                p.disc_aa((x + 18) as f32, (y + 13) as f32, 7., source_color(s));
            }
            let name = if s < 4 {
                format!("{}", s + 1)
            } else if s < 8 {
                ["X1", "X2", "X3", "Y"][s - 4].into()
            } else if s == crate::follower::SOURCE {
                "Env".into()
            } else {
                format!("M{}", s - 7)
            };
            p.text_in(Face::Bold, x + 32, y + 3, 16, &name, source_color(s));
            if let Some(g) = edited {
                p.fit_in(
                    Face::Condensed,
                    x + 62,
                    y + 3,
                    16,
                    190,
                    &format!("-> {}", self.motion_name(g.node, g.target)),
                    INK,
                );
                p.text_right(
                    Face::Bold,
                    x + 342,
                    y - 1,
                    20,
                    &format!(
                        "{:+.1}{}",
                        self.motion_depth(s, g.target),
                        crate::motion::target_unit(g.target)
                    ),
                    color,
                );
                let (base, effective) = self.armed_readout().unwrap_or_default();
                p.text(x + 16, y + 25, 13, &format!("{base} -> {effective}"), INK2);
                let end = legend(p, x + 132, y + 21, "Patch");
                p.text(x + 138 + end, y + 23, 16, "Done", INK2);
                let end = legend(p, x + 240, y + 21, "Esc");
                p.text(x + 246 + end, y + 23, 16, "Restore", INK2);
            } else {
                p.text(x + 62, y + 3, 16, "->", INK);
                let end = legend(p, x + 132, y + 21, "Patch");
                p.text(x + 138 + end, y + 23, 16, "Done", INK2);
                // On a face, Escape first lifts to the bar to reach another
                // module; on the bar it cancels back to the output.
                let to_bar = self.patch_ui.module_nav
                    && !self.patch_ui.on_strip
                    && !Self::bar_item(self.patch_active());
                let end = legend(p, x + 240, y + 21, "Esc");
                p.text(
                    x + 246 + end,
                    y + 23,
                    16,
                    if to_bar { "Modules" } else { "Cancel" },
                    INK2,
                );
            }
        } else if let Some(LiveTarget::Setting(i)) = self.readout_target() {
            // A grabbed Resonate number reads out here: its name and the
            // exact value being edited.
            if crate::resonator::supports(&self.catalog[i].id) {
                let name = self.catalog[i].label.clone();
                let x = 420;
                // A neutral readout: the edited value is orange, the frame
                // is not a second focus marker.
                let r = Rect(x, 82, 356, 68);
                p.round_rect(r, 5, OUTLINE);
                p.round_rect(Rect(x + 1, 83, 354, 66), 4, RAISED);
                p.fit_in(Face::Regular, x + 16, 91, 20, 324, &name, INK);
                p.text_right(
                    Face::Bold,
                    x + 342,
                    110,
                    28,
                    &self.rack_readout_value(i),
                    VALUE_FOCUS,
                );
            }
        }
    }
    /// The grabbed value with its unit, as its dial shows number and unit:
    /// "35 %", "0.20 Hz", "300 ms"; a pitch stays a note name.
    pub(super) fn rack_readout_value(&self, i: usize) -> String {
        let text = self.field_text(i, self.target_value(LiveTarget::Setting(i)));
        let (number, unit) = super::rack::dial_value(&text, self.dial_unit(i), 25.);
        if unit.is_empty() {
            number.to_string()
        } else {
            format!("{number} {unit}")
        }
    }

    fn draw_tides_picture(&self, p: &mut Painter, r: Rect, face: bool) {
        p.live(|p| {
            #[cfg(test)]
            let _profile = crate::draw::tests::measure(p, 9);
            let slope = (self.get("motion_tides_slope") / 100.).clamp(0.02, 0.98);
            let shape = self.get("motion_tides_shape") / 100.;
            let bottom = (r.1 + r.3) as f32;
            let smooth = self.get("motion_tides_smooth");
            p.resident_picture(
                &format!("drift-terrain:{face}"),
                &format!("{r:?}:{slope}:{shape}:{smooth}"),
                Rect(r.0 - 3, r.1 - 3, r.2 + 6, r.3 + 6),
                |p| {
                    let cycles = if face { 2. } else { 1.6 };
                    let samples = if face { 120 } else { 56 };
                    let mut positions = (0..=samples)
                        .map(|n| n as f32 / samples as f32)
                        .collect::<Vec<_>>();
                    for cycle in 0..=2 {
                        for phase in [cycle as f32, cycle as f32 + slope] {
                            let x = phase / cycles;
                            if (0.0..=1.0).contains(&x) {
                                positions.push(x);
                            }
                        }
                    }
                    positions.sort_by(f32::total_cmp);
                    positions.dedup();
                    let points = positions
                        .into_iter()
                        .map(|x| {
                            let ph = (x * cycles).fract();
                            let u = if ph < slope {
                                ph / slope
                            } else {
                                1. - (ph - slope) / (1. - slope)
                            };
                            let v = u.powf(1. + 2.4 * (shape - 0.5));
                            (
                                r.0 as f32 + x * r.2 as f32,
                                bottom - 6. - v * (r.3 - 12) as f32,
                            )
                        })
                        .collect::<Vec<_>>();
                    for pt in points.iter().step_by(3) {
                        p.stroke_aa(&[*pt, (pt.0, bottom)], 1., TIDES.mix(0.16));
                    }
                    p.stroke_aa(
                        &[(r.0 as f32, bottom), (r.0 as f32 + r.2 as f32, bottom)],
                        1.,
                        TIDES.mix(0.35),
                    );
                    p.stroke_aa(&points, 2.2, TIDES);
                },
            );
            for n in 0..4 {
                let x = r.0 as f32 + (n as f32 + 0.5) * r.2 as f32 / 4.;
                let y = bottom
                    - 6.
                    - ((self.motion_ui.cv[n] + 1.) / 2.).clamp(0., 1.) * (r.3 - 12) as f32;

                let rad = if face { 8. } else { 6. };
                p.disc_aa(x, y, rad, BACKGROUND);
                p.circle(x, y, rad, 2., TIDES);
                center(p, x, y - 7., 13, &format!("{}", n + 1), TIDES);
            }
        });
    }
    fn draw_marbles_picture(&self, p: &mut Painter, r: Rect, face: bool) {
        p.live(|p| {
            p.group(0x53434154544552, |p| {
                #[cfg(test)]
                let _profile = crate::draw::tests::measure(p, 10);
                let bias = self.get("motion_marbles_bias") / 100.;
                let sigma = 0.08 + 0.25 * self.get("motion_marbles_spread") / 100.;
                let bottom = (r.1 + r.3) as f32;
                p.resident_picture(
                    &format!("scatter-distribution:{face}"),
                    &format!(
                        "{r:?}:{bias}:{sigma}:{}:{}",
                        self.rack_ui.beads_revision,
                        self.rack_ui.beads.len()
                    ),
                    Rect(r.0 - 3, r.1 - 3, r.2 + 6, r.3 + 6),
                    |p| {
                        let samples = if face { 120 } else { 56 };
                        let mut positions = (0..=samples)
                            .map(|n| n as f32 / samples as f32)
                            .collect::<Vec<_>>();
                        positions.push(bias);
                        positions.sort_by(f32::total_cmp);
                        positions.dedup();
                        let points = positions
                            .into_iter()
                            .map(|x| {
                                let z = (x - bias) / sigma;
                                (
                                    r.0 as f32 + x * r.2 as f32,
                                    bottom - 6. - (-0.5 * z * z).exp() * (r.3 - 14) as f32,
                                )
                            })
                            .collect::<Vec<_>>();
                        p.stroke_aa(&points, 2., MARBLES);
                        p.stroke_aa(
                            &[(r.0 as f32, bottom), ((r.0 + r.2) as f32, bottom)],
                            1.,
                            MARBLES.mix(0.35),
                        );
                        let rad = if face { 3.4 } else { 2.4 };
                        let cols = (r.2 as f32 / (2.4 * rad)).floor().max(1.) as usize;
                        let mut counts = vec![0; cols];
                        for (index, v) in self.rack_ui.beads.iter().rev().take(cols * 3).enumerate()
                        {
                            let col = (((v + 1.) / 2.) * cols as f32).clamp(0., (cols - 1) as f32)
                                as usize;
                            let y = bottom - rad - 2. - counts[col] as f32 * rad * 2.2;
                            if y > r.1 as f32 {
                                p.disc_aa(
                                    r.0 as f32 + (col as f32 + 0.5) * 2.4 * rad,
                                    y,
                                    rad,
                                    MARBLES.mix(if index < 3 { 0.8 } else { 0.28 }),
                                );
                            }
                            counts[col] += 1;
                        }
                    },
                );
            });
        });
    }
    fn draw_deja(&self, p: &mut Painter, x: f32, y: f32, r: f32) {
        p.live(|p| {
            let len = self.get("motion_marbles_length").max(1.) as usize;
            let loopv = self.get("motion_marbles_loop") / 100.;
            let face = r > 30.;
            let padding = if face { 6. } else { 4. };
            p.resident_picture(
                &format!("deja:{x}:{y}:{r}"),
                &format!("{len}:{loopv}:{face}"),
                Rect(
                    (x - r - padding).floor() as i32,
                    (y - r - padding).floor() as i32,
                    (2. * r + 2. * padding).ceil() as i32,
                    (2. * r + 2. * padding + if face { 36. } else { 0. }).ceil() as i32,
                ),
                |p| {
                    p.circle(x, y, r, 1.5, TRACK);
                    p.arc(x, y, r, -90., -90. + 360. * loopv, 3., MARBLES);
                    // Length/Loop are configuration. ABI3 supplies neither the sequence
                    // buffer nor its head, so every dot is uniform with no current mark.
                    for n in 0..len {
                        let a = (-90. + 360. * n as f32 / len as f32).to_radians();
                        p.disc_aa(
                            x + r * a.cos(),
                            y + r * a.sin(),
                            if face { 4.5 } else { 2.6 },
                            MARBLES.mix(0.4),
                        );
                    }
                    center(
                        p,
                        x,
                        y - if face { 17. } else { 13. },
                        if face { 24 } else { 16 },
                        &format!("{len}"),
                        INK,
                    );
                    center(
                        p,
                        x,
                        y + if face { 8. } else { 3. },
                        if face { 13 } else { 11 },
                        "steps",
                        INK2,
                    );
                    if face {
                        center(
                            p,
                            x,
                            y + r + 17.,
                            16,
                            &format!("Loop {:.0}%", loopv * 100.),
                            MARBLES,
                        );
                    }
                },
            );
        });
    }
    pub(super) fn draw_motion_actions(&mut self, p: &mut Painter) {
        let r = Rect(156, 142, 488, 224);
        p.rect(r, RAISED);
        p.outline(r, 2, BLUE);
        if let Some(target) = self.motion_ui.learn {
            p.text_in(Face::Bold, 180, 162, 20, "MIDI Learn", INK);
            p.fit_in(
                Face::Condensed,
                180,
                202,
                18,
                440,
                &self.motion_parameter_name(target),
                BLUE,
            );
            p.text_in(
                Face::Condensed,
                180,
                224,
                13,
                &format!("Current {:.2}", self.shared.value(target)),
                INK2,
            );
            p.text_in(
                Face::Condensed,
                180,
                246,
                18,
                "Move a MIDI CC controller",
                INK,
            );
            p.text_in(
                Face::Condensed,
                180,
                294,
                13,
                "Esc cancels · Notes, pedals and NRPN stay native",
                INK2,
            );
        } else if let Some((target, focus)) = self.motion_ui.actions {
            p.fit_in(
                Face::Bold,
                180,
                158,
                18,
                440,
                &self.motion_parameter_name(target),
                INK,
            );
            for (i, (label, _)) in self.motion_action_choices(target).iter().enumerate() {
                let row = Rect(176, 194 + i as i32 * 46, 448, 40);
                if focus == i {
                    p.rect(row, BLUE_WASH);
                }
                p.text_in(
                    Face::Condensed,
                    row.0 + 12,
                    row.1 + 8,
                    18,
                    label,
                    if focus == i { BLUE } else { INK2 },
                );
            }
        }
    }
    fn motion_parameter_name(&self, target: usize) -> String {
        let label = if target < 25 || target >= crate::midi::DEPTH_END {
            format!(
                "{} {}",
                if target >= crate::midi::DEPTH_END {
                    ""
                } else if target < 11 {
                    "Resonate"
                } else if target < 17 {
                    "Drift"
                } else {
                    "Scatter"
                },
                self.catalog[self.setting_index(&crate::midi::target_id(target))].label
            )
        } else {
            format!(
                "{} > {} depth",
                crate::motion::SOURCE_LABELS[(target - 25) % 8],
                destination_name((target - 25) / 8)
            )
        };
        self.shared
            .midi
            .iter()
            .find(|b| b.target == target)
            .map_or(label.clone(), |b| {
                format!("{label} · Ch {} CC {}", b.channel + 1, b.cc)
            })
    }
}

/// Main's right column while Resonate performance owns the seven sliders.
/// Same controls, values, modulation arcs and legends as the Resonate page;
/// A/D/S/R sit where Amplitude was, Sides/Tilt/Curve where Grain window was.
impl App {
    /// Main's Resonate performance column: large dials laid out like the
    /// Rings panel. Pitch and Structure large, Brightness/Damping/Position
    /// medium, Mix/Width smaller, each with its value and slider legend.
    /// Fills y0..330 (replacing LFOs, as accepted); CV/readouts and rails stay.
    /// Main's right column while Patch steps through the modules: the module
    /// shown, what the next press shows, and its fader-bound controls as
    /// dials placed like the faders (Sides and A, then D S R, then Tilt and
    /// Curve). The waveforms keep the rest of Main.
    pub(super) fn main_module_column(&mut self, p: &mut Painter, touched: Option<LiveTarget>) {
        let Some(plug) = self.main_face.resonate.module else {
            return;
        };
        let list = self.main_cycle_modules();
        let at = list.iter().position(|q| *q == plug).unwrap_or(0);
        plug_glyph(p, 558., 6., plug, INK2);
        let name = plug.name();
        let next = list.get(at + 1).map_or("Main".into(), |q| q.name());
        p.fit_in(Face::Bold, 584, 1, 16, 792 - 584, &name, INK);
        // Where it is in the cycle, and what the next Patch press shows.
        p.text_in(
            Face::Condensed,
            584,
            23,
            13,
            &format!("{} of {}", at + 1, list.len()),
            INK3,
        );
        let x = p.text_right(Face::Condensed, 792, 24, 13, &next, INK2);
        let key = p.width_in(Face::Bold, "Patch", 13).ceil() as i32 + 12;
        legend(p, x - key - 6, 21, "Patch");
        // (fader slot, legend, x, y, radius)
        const DIALS: [(usize, &str, f32, f32, f32); 7] = [
            (4, "Sides", 612., 98., 26.),
            (0, "A", 732., 98., 26.),
            (1, "D", 592., 198., 22.),
            (2, "S", 672., 198., 22.),
            (3, "R", 752., 198., 22.),
            (5, "Tilt", 612., 290., 22.),
            (6, "Curve", 732., 290., 22.),
        ];
        let bindings = self.rack_ui.input.bindings;
        for (slot, legend_text, x, y, r) in DIALS {
            let Some(super::rack_input::Binding::Setting(i)) = bindings[slot] else {
                continue;
            };
            let id = self.catalog[i].id.clone();
            let hot = touched == Some(LiveTarget::Setting(i));
            let size = if r >= 25. { 16 } else { 13 };
            // A name wider than its dial's room drops its first word
            // ("Reverb damping" reads "Damping" under Delay/Reverb).
            let mut label = self.catalog[i].label.clone();
            // The outer rows have two dials 120 apart; the middle row three.
            let room = if y < 150. || y > 250. { 116 } else { 78 };
            let caption = |p: &Painter, t: &str| {
                p.width_in(Face::Condensed, t, size).ceil() as i32
                    + p.width_in(Face::Condensed, legend_text, 11).ceil() as i32
                    + 4
            };
            if caption(p, &label) > room {
                if let Some((_, rest)) = label.split_once(' ') {
                    let mut c = rest.chars();
                    label = c
                        .next()
                        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                        .unwrap_or_default();
                }
            }
            control_caption(
                p,
                x,
                y - r - 26.,
                size,
                &label,
                Some(legend_text),
                if hot {
                    VALUE_FOCUS
                } else {
                    crate::draw::CONTROL_LABEL
                },
            );
            let value = self.field_text(i, self.get(&id));
            self.main_reso_knob(p, &id, x, y, r, &value, hot);
            if plug == super::patch_menu::Plug::Resonate(1) {
                self.hits.push(Hit {
                    r: Rect(
                        (x - r - 12.) as i32,
                        (y - r - 26.) as i32,
                        (2. * r + 24.) as i32,
                        (2. * r + 52.) as i32,
                    ),
                    a: Action::Op("resonate"),
                });
            }
        }
    }
    fn main_reso_knob(
        &self,
        p: &mut Painter,
        id: &str,
        x: f32,
        y: f32,
        r: f32,
        value: &str,
        hot: bool,
    ) {
        let i = self.setting_index(id);
        let base = self.get(id);
        let target = LiveTarget::Setting(i);
        let mut arcs = vec![];
        if let Some(t) = crate::motion::target_index(id) {
            for s in 0..8 {
                let depth = self.motion_depth(s, t);
                if depth != 0. {
                    arcs.push((
                        depth / if t == 0 { 72. } else { 100. },
                        source_color(s),
                        false,
                    ));
                }
            }
        }
        if let Some(t) = (0..crate::macros::Target::COUNT)
            .map(crate::macros::Target)
            .find(|t| t.id() == id)
        {
            for m in 0..4 {
                for route in self.patch().macros.0[m].routes {
                    if route.target == Some(t) && route.amount != 0. {
                        let (lo, hi, _) = t.range();
                        arcs.push((route.amount / (hi - lo), MACRO_COLORS[m], false));
                    }
                }
            }
        }
        let live = if arcs.is_empty() {
            None
        } else {
            Some(self.range_fraction(target, self.rack_effective(id)))
        };
        knob(
            p,
            Knob {
                caption_width: 0.,
                unit: self.dial_unit(i),
                x,
                y,
                r,
                base: self.range_fraction(target, base),
                live,
                zero: self.target_zero(target),
                label: "",
                value,
                value_color: if hot { VALUE_FOCUS } else { INK },
                arcs,
                focus: None,
                legend: "",
            },
        );
    }
}

/// Each module's own glyph, as its face draws it beside its title.
pub(super) fn plug_glyph(
    p: &mut Painter,
    x: f32,
    y: f32,
    plug: super::patch_menu::Plug,
    color: Color,
) {
    use super::patch_menu::Plug as P;
    match plug {
        P::Resonate(_) => glyph(p, x, y, 2, color),
        P::Drift => glyph(p, x, y, 0, color),
        P::Scatter => glyph(p, x, y, 1, color),
        P::Breathe => super::filters::fx_glyph(p, x, y, 0, color),
        P::Bands => super::filters::fx_glyph(p, x, y, 1, color),
        P::Grime => super::filters::fx_glyph(p, x, y, 2, color),
        _ => super::rack_more::plate_glyph(p, x, y, plug, color),
    }
}

#[cfg(test)]
mod character_tests {
    use super::*;
    #[test]
    fn prepared_cable_focus_leaves_state_pixels_and_first_navigation_unchanged() {
        let mut app = App::new();
        app.panel_mode = true;
        app.shared.motion.set("motion_tides_enabled", 1.).unwrap();
        app.shared.motion.set("motion_marbles_enabled", 1.).unwrap();
        for target in 0..7 {
            for source in 0..8 {
                app.shared.motion.set_depth(target, source, 3.).unwrap();
            }
        }
        app.open_patch_page(super::super::patch_root::RESONATOR, None);
        app.enter_motion_view(3);
        let shared = app.shared.clone();
        let focus = app.patch_active();
        let mut p = Painter::new().unwrap();
        p.pixels.fill(37);
        App::prepare_rack_geometry(&mut p);
        app.prepare_rack_cable_focus(&mut p);
        eprintln!("[rack-focus-cache] prepared={:?}", p.bundle_cache_usage());
        assert!(p.pixels.iter().all(|pixel| *pixel == 37));
        assert_eq!(app.shared, shared);
        assert_eq!(app.patch_active(), focus);
        assert!(app.motion_ui.armed.is_none());
        for source in 0..8 {
            app.motion_arm(source);
            let profile = crate::draw::tests::Profile::new();
            p.profile = Some(profile.clone());
            app.render(&mut p);
            assert_eq!(profile.calls(31), 0, "first source {source} rebuilt cables");
            assert_eq!(
                profile.calls(26),
                0,
                "first source {source} rebuilt knob rings"
            );
        }
        app.motion_ui.armed = None;
        for id in crate::resonator::MOD_IDS {
            app.set_page_focus(Item::Setting(app.setting_index(id)));
            let profile = crate::draw::tests::Profile::new();
            p.profile = Some(profile.clone());
            app.render(&mut p);
            assert_eq!(
                profile.calls(31),
                0,
                "first destination {id} rebuilt cables"
            );
            assert_eq!(
                profile.calls(26),
                0,
                "first destination {id} rebuilt knob rings"
            );
        }
        for source in 0..8 {
            app.motion_arm(source);
            for id in crate::resonator::MOD_IDS {
                app.set_page_focus(Item::Setting(app.setting_index(id)));
                let profile = crate::draw::tests::Profile::new();
                p.profile = Some(profile.clone());
                app.render(&mut p);
                assert_eq!(
                    profile.calls(31),
                    0,
                    "source {source} destination {id} rebuilt cables; cache {:?}",
                    p.bundle_cache_usage()
                );
            }
        }
    }
    #[test]
    fn full_route_rack_retained_matches_immediate_pixels_across_focus_and_live_inputs() {
        fn fixture(theme: Theme, brightness: u8) -> App {
            let mut app = App::new();
            app.panel_mode = true;
            app.appearance.theme = theme;
            app.appearance.brightness = brightness;
            app.shared.sound.set("rings_enabled", 1.).unwrap();
            app.shared.motion.set("motion_tides_enabled", 1.).unwrap();
            app.shared.motion.set("motion_marbles_enabled", 1.).unwrap();
            for target in 0..7 {
                for source in 0..8 {
                    app.shared.motion.set_depth(target, source, 3.).unwrap();
                }
            }
            app.open_patch_page(super::super::patch_root::RESONATOR, None);
            app.enter_motion_view(3);
            app
        }
        for theme in [Theme::Dark, Theme::White] {
            for brightness in [50, 100] {
                let mut cached = fixture(theme, brightness);
                let mut direct = fixture(theme, brightness);
                let mut p = Painter::new().unwrap();
                let mut q = Painter::new().unwrap();
                let start = crate::draw::tests::cpu_seconds();
                if std::env::var_os("GR1_UI_TEST_SKIP_PREPARE").is_none() {
                    App::prepare_rack_geometry(&mut p);
                }
                if std::env::var_os("GR1_UI_TEST_PREPARE_FOCUS").is_some() {
                    cached.prepare_rack_cable_focus(&mut p);
                }
                eprintln!(
                    "[all56-prepare] theme={theme:?} brightness={brightness} cpu_ms={:.3}",
                    (crate::draw::tests::cpu_seconds() - start) * 1000.
                );
                q.bypass_aa_cache = true;
                let origin = Instant::now();
                for frame in 0..20 {
                    let now = origin + Duration::from_millis(frame * 50);
                    for app in [&mut cached, &mut direct] {
                        app.rack_ui.frame_time = Some(now);
                        app.demo_clock = Some(frame as f32 * 0.05);
                        app.motion_ui.cv = [frame as f32 * 0.1; 8];
                        app.motion_ui.triggers[0] = if frame % 2 == 0 { 7 } else { 0 };
                        match frame {
                            // Arming from a face now opens Resonate 1; the
                            // overview's own armed state is set directly.
                            1 => app.motion_ui.armed = Some(7),
                            2 => app.set_page_focus(Item::Setting(app.setting_index("rings_note"))),
                            3 => app.shared.motion.set_depth(1, 0, 0.).unwrap(),
                            4 => app.shared.motion.set("motion_marbles_enabled", 0.).unwrap(),
                            5 => app.action(Action::PatchItem(Item::MotionView(0))),
                            6 => app.action(Action::PatchItem(Item::MotionView(3))),
                            8 => app.shared.sound.set("rings_structure", 53.).unwrap(),
                            9 => app.shared.motion.set_depth(1, 0, -7.).unwrap(),
                            10 => app.shared.sound.set("rings_width", 70.).unwrap(),
                            11 => app.shared.motion.set("motion_tides_slope", 72.).unwrap(),
                            13 => app.shared.motion.set("motion_marbles_bias", 80.).unwrap(),
                            15 => app.action(Action::PatchItem(Item::MotionView(1))),
                            16 => app.shared.motion.set("motion_tides_slope", 30.).unwrap(),
                            17 => app.action(Action::PatchItem(Item::MotionView(2))),
                            18 => app.shared.motion.set("motion_marbles_bias", 40.).unwrap(),
                            19 => app.action(Action::PatchItem(Item::MotionView(3))),
                            _ => {}
                        }
                    }
                    if std::env::var_os("GR1_UI_TEST_RENDER_PROFILE").is_some() {
                        p.profile = Some(crate::draw::tests::Profile::new());
                    }
                    let start = crate::draw::tests::cpu_seconds();
                    cached.render(&mut p);
                    let elapsed = crate::draw::tests::cpu_seconds() - start;
                    if frame == 1 {
                        // Arming a source changes route rings and its jack, not
                        // the unrelated Drift/Scatter parameter knobs.
                        assert!(
                            p.repaint_regions().iter().all(|r| {
                                let overlap = r.intersection(Rect(400, 192, 384, 80));
                                overlap.2 == 0 || overlap.3 == 0
                            }),
                            "source focus repainted unrelated controls"
                        );
                    }
                    if let Some(profile) = p.profile.take() {
                        eprintln!("[all56-profile] theme={theme:?} brightness={brightness} frame={frame} {}", profile.report());
                    }
                    if std::env::var_os("GR1_UI_TEST_RENDER_PROFILE").is_some() {
                        let pixels: i32 = p.repaint_regions().iter().map(|r| r.2 * r.3).sum();
                        eprintln!("[all56-damage] theme={theme:?} brightness={brightness} frame={frame} pixels={pixels} regions={:?}", p.repaint_regions());
                    }
                    direct.render(&mut q);
                    let differences = p
                        .pixels
                        .iter()
                        .zip(&q.pixels)
                        .filter(|(a, b)| a != b)
                        .count();
                    if differences > 0 {
                        let mut bounds = (800, 480, 0, 0);
                        for (i, (a, b)) in p
                            .pixels
                            .chunks_exact(4)
                            .zip(q.pixels.chunks_exact(4))
                            .enumerate()
                        {
                            if a != b {
                                let (x, y) = (i % 800, i / 800);
                                bounds = (
                                    bounds.0.min(x),
                                    bounds.1.min(y),
                                    bounds.2.max(x),
                                    bounds.3.max(y),
                                );
                            }
                        }
                        eprintln!("[all56-difference] bounds={bounds:?}");
                        if let Some(dir) = std::env::var_os("GR1_UI_TEST_DIFF_DIR") {
                            let dir = Path::new(&dir);
                            std::fs::write(dir.join("cached.rgba"), &p.pixels).unwrap();
                            std::fs::write(dir.join("immediate.rgba"), &q.pixels).unwrap();
                        }
                    }
                    assert_eq!(
                        differences, 0,
                        "{theme:?} brightness{brightness} frame{frame}"
                    );
                    assert_eq!(
                        cached
                            .hits
                            .iter()
                            .map(|h| (h.r, h.a.clone()))
                            .collect::<Vec<_>>(),
                        direct
                            .hits
                            .iter()
                            .map(|h| (h.r, h.a.clone()))
                            .collect::<Vec<_>>(),
                        "all hit regions/actions {theme:?} brightness{brightness} frame{frame}"
                    );
                    eprintln!("[all56-render] theme={theme:?} brightness={brightness} frame={frame} cpu_ms={:.3}", elapsed * 1000.);
                }
            }
        }
    }

    #[test]
    fn dense_rack_cache_keeps_both_widths_of_every_connected_cable() {
        let mut app = App::new();
        app.panel_mode = true;
        app.shared.sound.set("rings_enabled", 1.).unwrap();
        for target in 0..7 {
            for source in 0..8 {
                app.shared.motion.set_depth(target, source, 3.).unwrap();
            }
        }
        app.open_patch_page(super::super::patch_root::RESONATOR, None);
        app.enter_motion_view(3);
        let mut p = Painter::new().unwrap();
        for (i, byte) in p.pixels.iter_mut().enumerate() {
            *byte = (i % 251) as u8;
        }
        let untouched = p.pixels.clone();
        App::prepare_rack_geometry(&mut p);
        let prepared = p.stroke_mask_usage();
        assert_eq!(prepared.0, (56 + 3) * 3 * 2);
        assert_eq!(prepared.2, 0);
        assert_eq!(p.pixels, untouched, "preparation must not paint");
        let origin = Instant::now();
        app.motion_arm(0);
        for target in 0..7 {
            app.rack_ui.frame_time = Some(origin + Duration::from_millis(target * 50));
            app.set_page_focus(Item::Setting(
                app.setting_index(crate::resonator::MOD_IDS[target as usize]),
            ));
            app.render(&mut p);
        }
        let (keys, bytes, resets) = p.stroke_mask_usage();
        assert_eq!(keys, prepared.0, "focus must reuse prepared geometry");
        assert_eq!(
            resets, 0,
            "normal destination focus must not evict cable geometry"
        );
        assert!(keys >= 56 * 3 * 2 && keys <= 384, "{keys} keys");
        assert!(bytes <= 12 * 1024 * 1024, "{bytes} bytes");
        eprintln!("[all56-cache] keys={keys} bytes={bytes} resets={resets}");
    }

    #[test]
    fn compact_rack_focus_follows_the_knob_and_keeps_voices_clickable() {
        let mut app = scene(3, 0);
        let mut p = Painter::new().unwrap();
        app.render(&mut p);
        let upper = Rect(88, 154, 66, 28);
        let before = p.save(upper);
        let pitch = app.setting_index("rings_note");
        let items = app.motion_items();
        let from = items.iter().position(|i| *i == app.patch_active()).unwrap();
        let to = items
            .iter()
            .position(|i| *i == Item::Setting(pitch))
            .unwrap();
        app.patch_turn(to as i32 - from as i32);
        app.render(&mut p);
        assert_eq!(
            before,
            p.save(upper),
            "focus does not reach into Voices or empty space above the knob"
        );
        let orange = VALUE_FOCUS.rgb(p.theme, p.brightness);
        for area in [Rect(94, 182, 40, 38), Rect(90, 218, 50, 19)] {
            assert!(
                p.save(area).chunks_exact(4).any(|px| px[..3] == orange),
                "the knob and its name identify the selected value"
            );
        }
        let hit = app
            .hits
            .iter()
            .find(|h| h.a == Action::PatchItem(Item::Setting(pitch)))
            .unwrap()
            .r;
        assert!(hit.contains(114, 202) && hit.contains(114, 225));
        assert!(!hit.contains(320, 150));
        app.pointer(320, 150, true);
        app.release_pointer(320, 150);
        assert_eq!(
            app.patch_active(),
            Item::Setting(app.setting_index("rings_voices"))
        );
    }
    fn scene(view: usize, hz: u32) -> App {
        let mut app = App::new();
        app.panel_mode = true;
        app.demo_clock = Some(0.);
        app.appearance.theme = Theme::Dark;
        app.appearance.brightness = 100;
        assert!(app.device.is_none() && app.motion_ui.preview.is_none());
        app.shared.sound.set("rings_enabled", 1.).unwrap();
        app.shared.motion.set("motion_tides_enabled", 1.).unwrap();
        app.shared.motion.set("motion_marbles_enabled", 1.).unwrap();
        for (source, target, depth) in [(0, 1, 20.), (5, 2, 15.), (4, 4, 20.)] {
            app.shared.motion.set_depth(target, source, depth).unwrap();
        }
        app.open_patch_page(patch_root::RESONATOR, None);
        if view == 3 {
            app.enter_motion_view(3);
        }
        app.rack_ui.character.hz = hz;
        app.fixture_strip_columns = Some(
            (0..300)
                .map(|n| {
                    let a = (n as f32 * 0.07).sin().abs() * 0.35;
                    (0.5 - a, 0.5 + a)
                })
                .collect(),
        );
        app
    }
    fn snapshot(app: &mut App, frame: usize, dense: bool, edit: bool) {
        app.demo_clock = Some(frame as f32 / 60.);
        app.rack_ui.frame_time =
            Some(app.demo_started + Duration::from_secs_f64(frame as f64 / 60.));
        app.motion_ui.cv = if dense {
            std::array::from_fn(|n| ((frame as f32 * 1.7 + n as f32) * 1.9).sin())
        } else {
            [0.; 8]
        };
        if dense {
            for (id, v) in [
                ("rings_brightness", 100.),
                ("rings_damping", 100.),
                ("rings_position", 37.),
            ] {
                app.shared.sound.set(id, v).unwrap();
            }
            app.rack_ui.character.energy = 1.; // explicit worst-case presentation fixture, not audio readback
        }
        if edit {
            app.shared
                .sound
                .set("rings_structure", 40. + frame as f32)
                .unwrap();
        }
    }
    #[test]
    fn character_controls_drive_bounded_poses_and_disabled_sources_stop() {
        let values = [0.35, 0.65, 0.7, 0.3, 0.5];
        let mut c = Character::default();
        c.hz = 30;
        c.update(0., values, values, true, false, CharacterKind::Strings);
        let before = c.geometry.string_poses[0]
            .line
            .as_ref()
            .unwrap()
            .points
            .clone();
        let tails = c
            .geometry
            .rings
            .iter()
            .flat_map(|m| m.fixed.clone())
            .collect::<Vec<_>>();
        c.update(
            1. / 60.,
            values,
            values,
            true,
            false,
            CharacterKind::Strings,
        );
        assert_eq!(
            c.geometry.string_poses[0].line.as_ref().unwrap().points,
            before,
            "non-picture control frame reuses its pose"
        );
        c.update(
            1. / 30.,
            values,
            values,
            true,
            false,
            CharacterKind::Strings,
        );
        assert_ne!(
            c.geometry.string_poses[0].line.as_ref().unwrap().points,
            before
        );
        assert_eq!(
            c.geometry
                .rings
                .iter()
                .flat_map(|m| m.fixed.clone())
                .collect::<Vec<_>>(),
            tails,
            "tails have rest weights and no rotating phase"
        );
        let mut moved = values;
        moved[0] += 0.2;
        moved[4] += 0.1;
        c.update(1. / 30., moved, moved, true, true, CharacterKind::Strings);
        assert!(
            (c.energy - 0.65).abs() < 1e-5,
            "normalized control deltas excite the picture"
        );
        c.update(
            1. / 30. + 0.25,
            moved,
            moved,
            true,
            false,
            CharacterKind::Strings,
        );
        let expected = 0.5 + 0.15 * (-0.25f32 / 1.65).exp();
        assert!((c.energy - expected).abs() < 1e-5);
        c.update(
            0.5,
            [0.5, 1., 1., 0.37, 0.5],
            [0.5, 1., 1., 0.37, 0.5],
            true,
            true,
            CharacterKind::Rack,
        );
        assert_eq!(c.geometry.string_poses.len(), 23);
        assert!(c.geometry.ring_poses.is_empty());
        for pose in &c.geometry.string_poses {
            if let Some(line) = &pose.line {
                assert_eq!(line.points.len(), 25);
                assert!(line
                    .points
                    .iter()
                    .all(|(x, y)| *x >= RACK_STRINGS.well.0 as f32
                        && *x <= (RACK_STRINGS.well.0 + RACK_STRINGS.well.2) as f32
                        && *y >= RACK_STRINGS.top
                        && *y <= RACK_STRINGS.top + RACK_STRINGS.h));
            }
        }
        c.update(1., moved, moved, false, false, CharacterKind::Rack);
        assert_eq!(c.pose_energy, 0.);
        assert!(c
            .geometry
            .string_poses
            .iter()
            .chain(&c.geometry.ring_poses)
            .all(|p| p.line.is_none()));
        let phase = c.phase;
        c.update(2., moved, moved, false, false, CharacterKind::Rack);
        assert_eq!(c.phase, phase);
        assert!(c.geometry.string_poses.len() <= 23 && c.geometry.ring_poses.len() <= 10);
        assert!(string_modes().iter().all(|p| p.len() == 25));
        assert!(
            c.geometry
                .ring_poses
                .iter()
                .filter(|p| p.line.is_some())
                .count()
                <= 3
        );
    }
    #[test]
    fn caller_pose_preparation_on_deterministic_live_cv_ticks() {
        let base = [0.35, 0.65, 0.7, 0.3, 0.5];
        let mut c = Character::default();
        c.hz = 30;
        let mut total = 0.;
        let mut strings = 0.;
        let mut rings = 0.;
        let mut lenses = 0;
        for tick in 0..64 {
            let t = tick as f32 / 30.;
            let values = [
                0.35 + 0.2 * t.sin(),
                0.65 + 0.15 * (t * 1.9).sin(),
                0.7,
                0.3 + 0.2 * (t * 0.7).sin(),
                0.5,
            ];
            let start = crate::draw::tests::cpu_seconds();
            c.update(t as f64, values, base, true, false, CharacterKind::Rack);
            total += crate::draw::tests::cpu_seconds() - start;
            assert_eq!(c.geometry.string_poses.len(), 23);
            assert!(
                c.geometry.ring_poses.is_empty(),
                "Rack prepares only its visible string picture"
            );
            let mut face = Character::default();
            face.pose_energy = c.pose_energy;
            face.phase = c.phase;
            face.prepare_string_modes(values, true);
            let start = crate::draw::tests::cpu_seconds();
            face.prepare_string_poses(true, FACE_STRINGS);
            strings += crate::draw::tests::cpu_seconds() - start;
            lenses += c
                .geometry
                .string_poses
                .iter()
                .map(|p| p.lens.len())
                .sum::<usize>();
            let start = crate::draw::tests::cpu_seconds();
            c.prepare_string_poses(true, RACK_STRINGS);
            rings += crate::draw::tests::cpu_seconds() - start;
            assert_eq!(face.geometry.string_poses.len(), 23);
        }
        eprintln!("[character-caller-prep] live_cv_ticks=64 update_mean_us={:.3} string_pose_mean_us={:.3} rack_pose_mean_us={:.3} total_lens_stencils={lenses}; caller-only CPU, no Painter/raster/Device/audio", total * 1e6 / 64., strings * 1e6 / 64., rings * 1e6 / 64.);
    }
    #[test]
    fn effective_modulation_and_canonical_edits_refresh_visible_strings() {
        let base = [0.35, 0.65, 0.7, 0.3, 0.5];
        let mut c = Character::default();
        c.hz = 30;
        c.update(0., base, base, true, false, CharacterKind::Rack);
        let first = c.geometry.string_poses[0].line.clone();
        let effective = [0.6, 0.9, 0.85, 0.37, 0.7];
        c.update(1. / 30., effective, base, true, false, CharacterKind::Rack);
        assert_ne!(
            c.geometry.string_poses[0].line, first,
            "actual effective values move the visible strings"
        );
        assert!(c.geometry.ring_poses.is_empty());
        let mut edited = base;
        edited[0] = 0.7;
        c.update(1. / 30., effective, edited, true, true, CharacterKind::Rack);
        assert_eq!(
            c.geometry.base_values, edited,
            "canonical edits refresh within the same pose tick"
        );
        c.update(
            1. / 30.,
            effective,
            edited,
            false,
            true,
            CharacterKind::Rack,
        );
        assert!(c
            .geometry
            .string_poses
            .iter()
            .all(|pose| pose.line.is_none()));
        let phase = c.phase;
        c.update(1., base, edited, false, false, CharacterKind::Rack);
        assert_eq!(c.phase, phase);
        assert!(c
            .geometry
            .string_poses
            .iter()
            .all(|pose| pose.line.is_none()));
        assert_eq!(c.pose_energy, 0.);
    }
    #[test]
    fn module_switches_show_off_on_off_with_disjoint_power_and_bypass_hits() {
        for (view, id, title) in [
            (0, "rings_enabled", "Resonate"),
            (1, "motion_tides_enabled", "Drift"),
            (2, "motion_marbles_enabled", "Scatter"),
            (3, "rings_enabled", "Resonate"),
        ] {
            let mut app = scene(0, 0);
            app.enter_motion_view(view);
            let i = app.setting_index(id);
            app.set(i, 0.);
            let mut p = Painter::new().unwrap();
            let mut expected = Painter::new().unwrap();
            for on in [false, true, false] {
                app.render(&mut p);
                let (x, y) = if view == 3 {
                    (238, 59)
                } else {
                    (
                        50 + p.width_in(Face::Bold, title, 20).ceil() as i32 + 22,
                        61,
                    )
                };
                expected.theme = p.theme;
                expected.brightness = p.brightness;
                expected.clear();
                let backdrop = if view == 3 { PLATE } else { BACKGROUND };
                expected.rect(Rect(x + 12, y, 30, 19), backdrop);
                expected.text_in(
                    if on { Face::Bold } else { Face::Regular },
                    x + 12,
                    y,
                    16,
                    if on { "On" } else { "Off" },
                    if !app.patch_ui.on_strip && app.patch_active() == Item::Setting(i) {
                        VALUE_FOCUS
                    } else if on {
                        INK
                    } else {
                        INK2
                    },
                );
                let area = Rect(x + 12, y, 30, 19);
                let background = backdrop.rgb(p.theme, p.brightness);
                let mut ink = 0;
                for (a, b) in p
                    .save(area)
                    .chunks_exact(4)
                    .zip(expected.save(area).chunks_exact(4))
                {
                    if b[..3] != background {
                        assert_eq!(a, b, "{title} view{view} actual state word");
                        ink += 1;
                    }
                }
                assert!(ink > 15);
                let hit = app
                    .hits
                    .iter()
                    .find(|h| h.a == Action::PatchItem(Item::Setting(i)))
                    .unwrap()
                    .r;
                for other in &app.hits {
                    if other.a == Action::PatchItem(Item::MotionView(3))
                        || other.a
                            == Action::PatchItem(Item::Setting(app.setting_index("rings_bypass")))
                    {
                        assert_eq!(
                            hit.intersection(other.r).2,
                            0,
                            "power hit never overlaps another action"
                        );
                    }
                }
                app.action(Action::PatchItem(Item::Setting(i)));
            }
        }
    }
    #[test]
    fn live_bead_boundaries_preserve_pixels_hits_and_bounded_damage() {
        for hz in [0, 30] {
            let mut app = scene(3, hz);
            let mut p = Painter::new().unwrap();
            let mut reference = Painter::new().unwrap();
            reference.bypass_aa_cache = true;
            let origin = Instant::now();
            let mut texture = vec![0; 800 * 480 * 4];
            let mut scratch = Vec::new();
            for (frame, millis) in [0, 124, 125, 250, 375, 500].into_iter().enumerate() {
                app.rack_ui.frame_time = Some(origin + Duration::from_millis(millis));
                app.demo_clock = Some(millis as f32 / 1000.);
                if frame >= 1 {
                    app.motion_ui.cv[4] = 0.5;
                }
                if frame >= 4 {
                    app.motion_ui.cv = [0.6, -0.3, 0.4, -0.2, -0.5, 0.7, -0.4, 0.3];
                }
                if frame == 5 {
                    app.shared.sound.set("rings_structure", 62.).unwrap();
                }
                let started = crate::draw::tests::cpu_seconds();
                app.render(&mut p);
                let cpu_ms = (crate::draw::tests::cpu_seconds() - started) * 1000.;
                assert_eq!(app.rack_ui.beads.len(), [3, 3, 4, 4, 7, 7][frame]);
                let regions = p.repaint_regions().to_vec();
                let pixels: i32 = regions.iter().map(|r| r.2 * r.3).sum();
                eprintln!("[live-bead-boundary] hz={hz} frame={frame} ms={millis} beads={} cpu_ms={cpu_ms:.3} repaint_pixels={pixels} upload_bytes={} regions={regions:?}", app.rack_ui.beads.len(), p.pending_uploads().bytes());
                if frame == 2 {
                    let pile_tiles = Rect(592, 96, 128, 80);
                    assert!(!regions.is_empty());
                    assert!(
                        regions.iter().all(|r| r.intersection(pile_tiles) == *r),
                        "one new bead cannot invalidate downstream controls/cables: {regions:?}"
                    );
                }
                if frame == 3 && hz == 0 {
                    assert!(
                        regions.is_empty(),
                        "held source values add no repeated beads/damage"
                    );
                }
                if frame == 4 {
                    assert!(
                        pixels < 60_000,
                        "actual CV changes stay local, not ordinal-shift damage"
                    );
                }
                let hits = app
                    .hits
                    .iter()
                    .map(|h| (h.r, h.a.clone()))
                    .collect::<Vec<_>>();
                app.render(&mut reference);
                assert!(
                    p.pixels == reference.pixels,
                    "independent immediate RGBA frame{frame}"
                );
                assert_eq!(
                    hits,
                    app.hits
                        .iter()
                        .map(|h| (h.r, h.a.clone()))
                        .collect::<Vec<_>>()
                );
                for &Rect(x, y, w, h) in p.pending_uploads().regions() {
                    let (data, pitch) = p.upload_data(Rect(x, y, w, h), &mut scratch);
                    assert_eq!(pitch, w as usize * 4);
                    for row in 0..h as usize {
                        let dest = ((y as usize + row) * 800 + x as usize) * 4;
                        texture[dest..dest + pitch]
                            .copy_from_slice(&data[row * pitch..(row + 1) * pitch]);
                    }
                }
                assert!(
                    texture == p.pixels,
                    "independent upload reconstruction frame{frame}"
                );
                p.uploaded();
            }
        }
    }
    #[test]
    fn same_tick_character_page_changes_match_both_preparation_and_immediate_pixels() {
        let mut app = scene(3, 30);
        let mut p = Painter::new().unwrap();
        let mut reference = Painter::new().unwrap();
        reference.bypass_aa_cache = true;
        let origin = Instant::now();
        let mut texture = vec![0; 800 * 480 * 4];
        let mut scratch = Vec::new();
        for (frame, (millis, view)) in [
            (0, 3),
            (0, 0),
            (0, 3),
            (125, 3),
            (125, 0),
            (125, 3),
            (375, 0),
            (375, 3),
        ]
        .into_iter()
        .enumerate()
        {
            app.demo_clock = Some(millis as f32 / 1000.);
            app.rack_ui.frame_time = Some(origin + Duration::from_millis(millis));
            if millis >= 125 {
                app.motion_ui.cv = [0.6, -0.3, 0.4, -0.2, -0.5, 0.7, -0.4, 0.3];
            }
            if millis >= 375 {
                app.shared.sound.set("rings_structure", 62.).unwrap();
            }
            app.enter_motion_view(view);
            app.render(&mut p);
            let c = &app.rack_ui.character;
            // Face and Rack both own the string character, each in its box.
            assert_eq!(c.geometry.string_poses.len(), 23);
            assert_eq!(c.geometry.ring_poses.len(), 0);
            let state = (c.energy, c.phase, c.pose_tick);
            let hits = app
                .hits
                .iter()
                .map(|h| (h.r, h.a.clone()))
                .collect::<Vec<_>>();
            // Reference the prior both-kinds preparation at the exact captured
            // controls/phase, then raster independently without retained caches.
            let c = &mut app.rack_ui.character;
            let values = c.geometry.values;
            c.prepare_string_modes(values, true);
            c.prepare_string_poses(
                true,
                if view == 0 {
                    FACE_STRINGS
                } else {
                    RACK_STRINGS
                },
            );
            app.render(&mut reference);
            assert!(
                p.pixels == reference.pixels,
                "matching-time both-kind/immediate frame{frame} view{view}"
            );
            assert_eq!(
                state,
                (
                    app.rack_ui.character.energy,
                    app.rack_ui.character.phase,
                    app.rack_ui.character.pose_tick
                )
            );
            assert_eq!(
                hits,
                app.hits
                    .iter()
                    .map(|h| (h.r, h.a.clone()))
                    .collect::<Vec<_>>()
            );
            for &Rect(x, y, w, h) in p.pending_uploads().regions() {
                let (data, pitch) = p.upload_data(Rect(x, y, w, h), &mut scratch);
                for row in 0..h as usize {
                    let dest = ((y as usize + row) * 800 + x as usize) * 4;
                    texture[dest..dest + pitch]
                        .copy_from_slice(&data[row * pitch..(row + 1) * pitch]);
                }
            }
            assert!(
                texture == p.pixels,
                "independent upload reconstruction frame{frame}"
            );
            p.uploaded();
        }
    }
    #[test]
    fn empty_pile_gains_its_first_bead_without_reordering_other_groups() {
        for view in [2, 3] {
            let mut app = scene(3, 0);
            app.enter_motion_view(view);
            app.rack_ui.last_beads = [Some(0.); 3];
            let origin = Instant::now();
            app.rack_ui.frame_time = Some(origin);
            let mut p = Painter::new().unwrap();
            let mut reference = Painter::new().unwrap();
            reference.bypass_aa_cache = true;
            app.render(&mut p);
            assert!(app.rack_ui.beads.is_empty());
            p.uploaded();
            app.motion_ui.cv[4] = 0.5;
            app.rack_ui.frame_time = Some(origin + Duration::from_millis(124));
            app.render(&mut p);
            assert!(app.rack_ui.beads.is_empty());
            p.uploaded();
            app.rack_ui.frame_time = Some(origin + Duration::from_millis(125));
            app.render(&mut p);
            assert_eq!(app.rack_ui.beads.len(), 1);
            let area = if view == 3 {
                Rect(592, 96, 128, 80)
            } else {
                Rect(16, 256, 336, 160)
            };
            assert!(p
                .repaint_regions()
                .iter()
                .all(|r| r.intersection(area) == *r));
            let hits = app
                .hits
                .iter()
                .map(|h| (h.r, h.a.clone()))
                .collect::<Vec<_>>();
            app.render(&mut reference);
            assert!(
                p.pixels == reference.pixels,
                "empty-to-first bead view{view}"
            );
            assert_eq!(
                hits,
                app.hits
                    .iter()
                    .map(|h| (h.r, h.a.clone()))
                    .collect::<Vec<_>>()
            );
        }
    }
    #[test]
    fn string_replay_cost_probe() {
        for view in [0, 3] {
            let mut app = scene(view, 30);
            let mut p = Painter::new().unwrap();
            snapshot(&mut app, 7, true, true);
            app.render(&mut p);
            p.begin_frame(false);
            eprintln!("[strings-probe] view={view}");
            p.diagnose_aa_component(|p| {
                app.draw_strings_in(
                    p,
                    if view == 0 {
                        FACE_STRINGS
                    } else {
                        RACK_STRINGS
                    },
                );
            });
        }
    }
    // Timing-only target lane: one App/Painter, no immediate-reference replay,
    // no frame copies/PNGs/audio/SDL initialization, and a2s wall bound.
    #[test]
    fn bounded_character_timing_only_probe() {
        fn monotonic() -> f64 {
            let mut t = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            assert_eq!(
                unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) },
                0
            );
            t.tv_sec as f64 + t.tv_nsec as f64 * 1e-9
        }
        let started = Instant::now();
        let mut app = scene(0, 0);
        let mut p = Painter::new().unwrap();
        assert!(app.device.is_none() && app.motion_ui.preview.is_none());
        for view in [0, 3] {
            for hz in [0, 30] {
                for (id, value) in [
                    ("rings_structure", 35.),
                    ("rings_brightness", 65.),
                    ("rings_damping", 70.),
                    ("rings_position", 30.),
                ] {
                    app.shared.sound.set(id, value).unwrap();
                }
                app.enter_motion_view(view);
                app.rack_ui.character = Character {
                    hz,
                    ..Default::default()
                };
                for frame in 0..4 {
                    assert!(
                        started.elapsed() < Duration::from_secs(2),
                        "timing lane wall deadline"
                    );
                    if frame > 0 {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    let dense = frame == 3;
                    snapshot(&mut app, frame, dense, dense);
                    let at = monotonic();
                    let cpu = crate::draw::tests::cpu_seconds();
                    app.render(&mut p);
                    let ms = (crate::draw::tests::cpu_seconds() - cpu) * 1000.;
                    eprintln!("[rings-character-timing] monotonic_s={at:.6} end_monotonic_s={:.6} hz={hz} view={view} stage={} cpu_ms={ms:.3} upload_calls={} upload_bytes={}",monotonic(),["entry","steady-control","steady-pose","dense-edit"][frame],p.pending_uploads().regions().len(),p.pending_uploads().bytes());
                    p.uploaded();
                }
            }
        }
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "timing lane wall deadline"
        );
        eprintln!(
            "[rings-character-timing-complete] wall_s={:.6}",
            started.elapsed().as_secs_f64()
        );
    }
    #[test]
    fn bounded_character_app_painter_probe() {
        let mut total_pose_pixels = 0usize;
        for hz in [0, 30, 60] {
            for view in [0, 3] {
                let mut app = scene(view, hz);
                let mut p = Painter::new().unwrap();
                let mut q = Painter::new().unwrap();
                q.bypass_aa_cache = true;
                let mut previous = Vec::new();
                for frame in 0..20 {
                    let dense = frame >= 6;
                    let edit = frame >= 3 && (frame < 7 || frame >= 9);
                    snapshot(&mut app, frame, dense, edit);
                    let start = crate::draw::tests::cpu_seconds();
                    app.render(&mut p);
                    let ms = (crate::draw::tests::cpu_seconds() - start) * 1000.;
                    let picture = if view == 0 {
                        Rect(16, 96, 768, 74)
                    } else {
                        Rect(28, 108, 136, 136)
                    };
                    let inside = p
                        .repaint_regions()
                        .iter()
                        .map(|r| r.intersection(picture))
                        .map(|r| (r.2 * r.3) as usize)
                        .sum::<usize>();
                    total_pose_pixels += inside;
                    eprintln!("[rings-character-probe] hz={hz} view={view} frame={frame} cold={} dense={dense} base_edit={edit} cpu_ms={ms:.3} character_repaint_pixels={inside} upload_calls={} upload_bytes={}",frame==0,p.pending_uploads().regions().len(),p.pending_uploads().bytes());
                    if frame > 0 {
                        assert!(
                            p.pending_uploads().bytes() < 800 * 480 * 4,
                            "mode rest/moving transitions never force a full upload"
                        );
                    }
                    let snapshot = p.save(picture);
                    if frame == 2 && hz > 0 {
                        assert_ne!(
                            snapshot, previous,
                            "enabled character has real pose changes"
                        );
                    }
                    previous = snapshot;
                    let hits = app
                        .hits
                        .iter()
                        .map(|h| (h.r, h.a.clone()))
                        .collect::<Vec<_>>();
                    app.render(&mut q);
                    let differences = p
                        .pixels
                        .iter()
                        .zip(&q.pixels)
                        .filter(|(a, b)| a != b)
                        .count();
                    assert_eq!(
                        differences, 0,
                        "immediate/retained fullRGBA hz{hz} view{view} frame{frame}"
                    );
                    assert_eq!(
                        app.hits
                            .iter()
                            .map(|h| (h.r, h.a.clone()))
                            .collect::<Vec<_>>(),
                        hits
                    );
                    p.uploaded();
                }
                // Off and Bypass must stop the character, regardless of elapsed time.
                for (id, value) in [("rings_bypass", 1.), ("rings_enabled", 0.)] {
                    app.shared.sound.set(id, value).unwrap();
                    snapshot(&mut app, 60, false, false);
                    app.render(&mut p);
                    let region = if view == 0 {
                        Rect(16, 96, 768, 74)
                    } else {
                        Rect(28, 108, 136, 136)
                    };
                    let stopped = p.save(region);
                    snapshot(&mut app, 72, false, false);
                    app.render(&mut p);
                    assert_eq!(stopped, p.save(region), "{id} stops all decorative motion");
                }
                let on = app
                    .hits
                    .iter()
                    .find(|h| {
                        h.a == Action::PatchItem(Item::Setting(app.setting_index("rings_enabled")))
                    })
                    .unwrap();
                let bypass = app
                    .hits
                    .iter()
                    .find(|h| {
                        h.a == Action::PatchItem(Item::Setting(app.setting_index("rings_bypass")))
                    })
                    .unwrap();
                assert_eq!(
                    on.r.intersection(bypass.r).2,
                    0,
                    "On and Bypass have disjoint hit areas"
                );
            }
        }
        assert!(total_pose_pixels > 0);
    }
}

/// Resonate's inputs as one jack row along the plate's bottom edge (target, label, x).
const INPUT_ROW: [(usize, &str, f32); 8] = [
    (7, "Trig", 42.),
    (1, "Struct", 87.),
    (2, "Bright", 132.),
    (3, "Damp", 177.),
    (4, "Pos", 222.),
    (0, "Pitch", 267.),
    (5, "Mix", 312.),
    (6, "Width", 357.),
];
const INPUT_Y: f32 = 372.;

/// The ring picture's centre and scale on the Rack (scale 1 = radius 45).

struct StringBox {
    cx: f32,
    half: f32,
    top: f32,
    h: f32,
    well: Rect,
}
/// The Resonate face's full-width strings, and the Rack plate's picture band
/// beside the compact model/voice utilities.
const FACE_STRINGS: StringBox = StringBox {
    cx: 400.,
    half: 364.,
    top: 102.,
    h: 62.,
    well: Rect(16, 96, 768, 74),
};
const RACK_STRINGS: StringBox = StringBox {
    cx: 162.,
    half: 124.,
    top: 102.,
    h: 62.,
    well: Rect(28, 96, 268, 74),
};

/// Resonate's seven sound dials at twice the shipped size: the panel's
/// A D S R row, then Sides, Tilt and Curve (target, x, y, physical).
const DIAL_KNOBS: [(usize, f32, f32, &str); 7] = [
    (1, 62., 236., "A"),
    (2, 148., 236., "D"),
    (3, 234., 236., "S"),
    (4, 320., 236., "R"),
    (0, 62., 352., "Sides"),
    (5, 148., 352., "Tilt"),
    (6, 234., 352., "Curve"),
];
fn source_label(s: usize) -> String {
    match s {
        0..=3 => format!("{}", s + 1),
        4..=7 => ["X1", "X2", "X3", "Y"][s - 4].into(),
        12..=14 => format!("T{}", s - 11),
        s if s == crate::follower::SOURCE => "Env".into(),
        s => format!("M{}", s - 7),
    }
}
fn target_short(t: usize) -> &'static str {
    INPUT_ROW.iter().find(|r| r.0 == t).map_or("Trig", |r| r.1)
}
impl App {
    /// The Rack with large dials and no jacks: each dial lists the sources
    /// that move it, and each source lists where it goes.
    fn draw_rack_dials(&mut self, p: &mut Painter) {
        self.draw_rack_plates(p);
        self.draw_rack_resonate_header(p);
        for (target, x, y, physical) in DIAL_KNOBS {
            self.rack_knob(
                p,
                crate::resonator::MOD_IDS[target],
                x,
                y,
                22.,
                target_short(target),
                physical,
            );
            self.dial_routes(p, target, x, y + 42.);
        }
        // Trigger: the panel's Trig input becomes a labelled row of its
        // trigger sources, focusable as the jack was.
        let trig = Rect(282, 318, 94, 76);
        let focused = !self.patch_ui.on_strip
            && matches!(
                self.patch_active(),
                Item::MotionTrigger | Item::MotionConnection(_, TRIGGER_TARGET)
            );
        p.text_in(
            Face::Condensed,
            trig.0 + 8,
            trig.1 + 4,
            16,
            "Trigger",
            if focused { VALUE_FOCUS } else { INK2 },
        );
        p.live(|p| {
            let mut x = trig.0 + 8;
            let mut any = false;
            for lane in 0..3 {
                if self.shared.motion.trigger_mask & (1 << lane) == 0 {
                    continue;
                }
                any = true;
                let source = 12 + lane;
                let fired = self.motion_ui.triggers[0] & (1 << lane) != 0;
                led(
                    p,
                    (x + 4) as f32,
                    (trig.1 + 38) as f32,
                    f32::from(fired),
                    source_color(source),
                    3.5,
                );
                x = p.text_in(
                    Face::Bold,
                    x + 11,
                    trig.1 + 30,
                    13,
                    &source_label(source),
                    source_color(source),
                ) + 8;
            }
            if !any {
                p.text_in(Face::Condensed, trig.0 + 8, trig.1 + 30, 13, "None", INK3);
            }
        });
        self.rack_hit(trig, Item::MotionTrigger);
        if focused {
            brackets(p, trig, VALUE_FOCUS);
        }
        // Drift and Scatter controls as shipped; their outputs list below.
        for (n, id) in crate::motion::IDS[1..6].iter().enumerate() {
            let (x, y) = [
                (424., 202.),
                (482., 202.),
                (540., 202.),
                (453., 258.),
                (511., 258.),
            ][n];
            self.rack_knob(p, id, x, y, 13., DRIFT_CAPTIONS[n], "");
        }
        for (n, id) in crate::motion::IDS[7..14].iter().enumerate() {
            let (x, y) = [
                (608., 202.),
                (657., 202.),
                (706., 202.),
                (755., 202.),
                (623., 258.),
                (682., 258.),
                (741., 258.),
            ][n];
            self.rack_knob(p, id, x, y, 13., SCATTER_CAPTIONS[n], "");
        }
        // Outputs as a list: activity, name and destinations.
        for s in 0..4 {
            self.output_line(p, s, Rect(400, 306 + 27 * s as i32, 164, 25));
        }
        for s in 4..8 {
            self.output_line(p, s, Rect(588, 306 + 27 * (s - 4) as i32, 94, 25));
        }
        for s in 12..15 {
            self.output_line(p, s, Rect(686, 306 + 27 * (s - 12) as i32, 94, 25));
        }
    }
    /// The routes into one dial as coloured source names with their depth.
    fn dial_routes(&mut self, p: &mut Painter, t: usize, x: f32, y: f32) {
        // The Resonate face's boxed route chips: the first route, then a count.
        p.live(|p| {
            let routes = (0..12)
                .chain(std::iter::once(crate::follower::SOURCE))
                .filter(|s| self.motion_depth(*s, t) != 0.)
                .collect::<Vec<_>>();
            let Some(&first) = routes
                .iter()
                .find(|s| self.patch_active() == Item::MotionConnection(**s, t))
                .or(routes.first())
            else {
                return;
            };
            let value = format!("{:+.0}", self.motion_depth(first, t));
            let label = source_label(first);
            let more = if routes.len() > 1 {
                format!("+{}", routes.len() - 1)
            } else {
                String::new()
            };
            let width = p.width_in(Face::Bold, &label, 13) as i32
                + p.width_in(Face::Condensed, &value, 13) as i32
                + 26
                + if first < 4 { 16 } else { 0 };
            let extra = p.width_in(Face::Condensed, &more, 13) as i32;
            let left = x as i32 - (width + if more.is_empty() { 0 } else { extra + 4 }) / 2;
            let selected =
                !self.patch_ui.on_strip && self.patch_active() == Item::MotionConnection(first, t);
            let w = signal_chip(
                p,
                left,
                y as i32,
                first,
                &value,
                if selected { VALUE_FOCUS } else { INK2 },
            );
            if !more.is_empty() {
                p.text_in(Face::Condensed, left + w + 4, y as i32 + 2, 13, &more, INK3);
            }
            let r = Rect(left, y as i32, w, 21);
            self.rack_hit(r, Item::MotionConnection(first, t));
            if selected {
                brackets(p, r, VALUE_FOCUS);
            }
        });
    }
    /// One source output: its activity LED, name and where it goes.
    fn output_line(&mut self, p: &mut Painter, s: usize, r: Rect) {
        let item = Item::MotionSource(s);
        let color = source_color(s);
        let focused = !self.patch_ui.on_strip && self.patch_active() == item;
        let targets = if (12..15).contains(&s) {
            if self.shared.motion.trigger_mask & (1 << (s - 12)) != 0 {
                vec!["Trig"]
            } else {
                vec![]
            }
        } else {
            (0..7)
                .filter(|t| self.motion_depth(s, *t) != 0.)
                .map(target_short)
                .collect()
        };
        p.live(|p| {
            let level = if s < 8 {
                (self.motion_ui.cv[s] + 1.) / 2.
            } else {
                f32::from(self.motion_ui.triggers[0] & (1 << (s - 12)) != 0)
            };
            led(p, (r.0 + 8) as f32, (r.1 + 12) as f32, level, color, 4.);
        });
        let end = p.text_in(
            Face::Bold,
            r.0 + 18,
            r.1 + 4,
            13,
            &source_label(s),
            if focused { VALUE_FOCUS } else { INK },
        );
        let to = if targets.is_empty() {
            String::new()
        } else {
            format!("> {}", targets.join(" "))
        };
        p.fit_in(
            Face::Condensed,
            end + 6,
            r.1 + 4,
            13,
            r.0 + r.2 - end - 8,
            &to,
            color,
        );
        if self.motion_ui.armed == Some(s) {
            p.circle((r.0 + 8) as f32, (r.1 + 12) as f32, 8., 1.6, color.mix(0.7));
        }
        self.rack_hit(r, item);
        if focused {
            brackets(p, r, VALUE_FOCUS);
        }
    }
}
