//! Filters rack and faces. Shared owns sound; this Ui owns navigation only.
use super::patch_root::*;
use super::rack::*;
use super::*;
#[derive(Default)]
pub(super) struct Ui {
    pub view: usize,
}
#[derive(Clone, Copy, PartialEq)]
enum Stop {
    Header(usize),
    On(usize),
    Mode(usize, usize),
    NoiseMode(usize),
    Excite(usize, usize),
    Program,
    Gesture(usize),
    Utility(usize),
    Knob(usize, usize),
}
struct Snapshot {
    view: usize,
    owner: usize,
    focus: Option<Stop>,
    touched: Option<(usize, usize)>,
    on: [bool; 3],
    mode: [usize; 2],
    linked: bool,
    excite_db: f32,
    excite_masks: [u32; 2],
    gates: u32,
    dynamics: [[f32; 4]; 2],
    meter: [(f32, f32); 2],
    meter_live: bool,
    bands: [[f32; 3]; 3],
    mix: f32,
    grime: [f32; 4],
    noise_mode: usize,
    space: [f32; 6],
    space_on: [bool; 2],
}
const ENABLED: [&str; 6] = [
    "post_streams_enabled",
    "post_bands_enabled",
    "post_drive_enabled",
    "post_delay_enabled",
    "post_reverb_enabled",
    "post_numberz_enabled",
];
const BREATHE_UTILITIES: [&str; 2] = ["post_streams_link", "post_streams_excite"];
const MODES_IDS: [&str; 2] = ["post_streams_l_mode", "post_streams_r_mode"];
const DYNAMICS: [&str; 8] = [
    "post_streams_l_shape",
    "post_streams_l_amount",
    "post_streams_l_curve",
    "post_streams_l_level",
    "post_streams_r_shape",
    "post_streams_r_amount",
    "post_streams_r_curve",
    "post_streams_r_level",
];
const BANDS: [&str; 10] = [
    "post_band1_frequency",
    "post_band1_resonance",
    "post_band1_level",
    "post_band2_frequency",
    "post_band2_resonance",
    "post_band2_level",
    "post_band3_frequency",
    "post_band3_resonance",
    "post_band3_level",
    "post_bands_mix",
];
const GRIME: [&str; 4] = [
    "post_drive",
    "post_noise",
    "post_drive_mix",
    "post_noise_tone",
];
const SPACE: [&str; 6] = [
    "post_delay_time",
    "post_delay_feedback",
    "post_delay_mix",
    "post_reverb_time",
    "post_reverb_damping",
    "post_reverb_mix",
];
fn controls(module: usize) -> &'static [&'static str] {
    match module {
        0 => &DYNAMICS,
        1 => &BANDS,
        2 => &GRIME,
        3 => &SPACE,
        _ => &crate::numberz::CONTROLS,
    }
}
fn control_id(module: usize, control: usize) -> &'static str {
    controls(module)[control]
}
impl App {
    fn breathe_excitation_active(&self) -> bool {
        MODES_IDS.iter().any(|id| self.get(id) != 0.)
    }
    pub(super) fn fx_toggle_excite(&mut self, channel: usize, lane: usize) {
        if channel >= 2 || lane >= 3 {
            return;
        }
        let mut shared = self.shared.clone();
        let enabled = shared.motion.excite_masks[channel] & (1 << lane) == 0;
        if shared
            .motion
            .set_excite_trigger(channel, lane, enabled)
            .is_ok()
        {
            self.write_shared(shared);
        }
    }
    pub(super) fn fx_set_mode(&mut self, channel: usize, mode: usize) {
        if let Some(id) = MODES_IDS.get(channel).filter(|_| mode < 3) {
            let index = self.setting_index(id);
            self.set(index, mode as f32);
        }
    }
    pub(super) fn fx_set_noise_mode(&mut self, mode: usize) {
        if mode < 2 {
            let index = self.setting_index("post_noise_filter");
            self.set(index, mode as f32);
        }
    }
    fn fx_item(&self, stop: Stop) -> Item {
        match stop {
            Stop::Header(m) => Item::FxView(m + 1),
            Stop::On(m) => Item::Setting(self.setting_index(ENABLED[m])),
            Stop::Mode(c, mode) => Item::FxMode(c, mode),
            Stop::NoiseMode(mode) => Item::FxNoiseMode(mode),
            Stop::Excite(channel, lane) => Item::FxExcite(channel, lane),
            Stop::Program => Item::Setting(self.setting_index(crate::numberz::PROGRAM)),
            Stop::Gesture(n) => Item::FxGesture(n),
            Stop::Utility(n) => Item::Setting(self.setting_index(BREATHE_UTILITIES[n])),
            Stop::Knob(m, c) => Item::Setting(self.setting_index(control_id(m, c))),
        }
    }
    fn fx_stop(&self, item: Item) -> Option<Stop> {
        if item == Item::Setting(self.setting_index(crate::numberz::PROGRAM)) {
            return Some(Stop::Program);
        }
        if let Item::FxGesture(n) = item {
            return Some(Stop::Gesture(n));
        }
        if let Item::FxExcite(channel, lane) = item {
            return Some(Stop::Excite(channel, lane));
        }
        if let Item::FxNoiseMode(mode) = item {
            return Some(Stop::NoiseMode(mode));
        }
        for n in 0..2 {
            if item == self.fx_item(Stop::Utility(n)) {
                return Some(Stop::Utility(n));
            }
        }
        for m in 0..5 {
            if item == Item::FxView(m + 1) {
                return Some(Stop::Header(m));
            }
        }
        for m in 0..6 {
            if item == self.fx_item(Stop::On(m)) {
                return Some(Stop::On(m));
            }
        }
        if let Item::FxMode(channel, mode) = item {
            return Some(Stop::Mode(channel, mode));
        }
        for m in 0..5 {
            for c in 0..controls(m).len() {
                if item == self.fx_item(Stop::Knob(m, c)) {
                    return Some(Stop::Knob(m, c));
                }
            }
        }
        None
    }
    pub(super) fn fx_owner(&self) -> usize {
        if self.fx_ui.view > 0 {
            return self.fx_ui.view - 1;
        }
        match self.fx_stop(self.patch_active()) {
            Some(Stop::Header(m) | Stop::On(m) | Stop::Knob(m, _)) => m.min(4),
            _ => 0,
        }
    }
    pub(super) fn fx_bindings(&self) -> Vec<&'static str> {
        if self.fx_ui.view == 0 && self.fx_owner() == 3 {
            return vec![];
        }
        match self.fx_owner() {
            0 => {
                let mut ids = [0, 1, 4, 5, 3, 7].map(|n| DYNAMICS[n]).to_vec();
                if self.fx_ui.view == 1 && self.breathe_excitation_active() {
                    ids.push(BREATHE_UTILITIES[1]);
                }
                ids
            }
            1 => [0, 3, 6, 9, 1, 4, 7].map(|n| BANDS[n]).to_vec(),
            2 => GRIME.to_vec(),
            4 => vec![
                crate::numberz::CONTROLS[3],
                "",
                "",
                "",
                crate::numberz::CONTROLS[0],
                crate::numberz::CONTROLS[1],
                crate::numberz::CONTROLS[2],
            ],
            _ => vec![
                SPACE[3], SPACE[4], SPACE[5], "", SPACE[0], SPACE[1], SPACE[2],
            ],
        }
    }
    pub(super) fn fx_items(&self) -> Vec<Item> {
        let mut out = vec![];
        if self.fx_ui.view == 0 {
            for m in 0..3 {
                out.push(Item::FxView(m + 1));
                out.push(self.fx_item(Stop::On(m)));
                let order: &[usize] = match m {
                    0 => &[0, 1, 2, 3, 4, 5, 6, 7],
                    1 => &[0, 3, 6, 9, 1, 4, 7],
                    _ => &[0, 1, 2, 3],
                };
                for c in order {
                    out.push(self.fx_item(Stop::Knob(m, *c)));
                }
            }
        } else {
            let m = self.fx_ui.view - 1;
            if m == 4 {
                out.push(self.fx_item(Stop::On(5)));
                out.extend(Self::chain_button_items(super::patch_menu::Plug::Fv1(
                    self.audio_ui.instance.filter(|n| *n >= 9).unwrap_or(6),
                )));
                out.push(self.fx_item(Stop::Program));
                out.extend((0..4).map(|n| self.fx_item(Stop::Knob(4, n))));
                if let Some(gesture) =
                    &crate::numberz::program(self.get(crate::numberz::PROGRAM) as usize).gesture
                {
                    out.extend((0..gesture.choices.len()).map(Item::FxGesture));
                }
            } else if m == 3 {
                for half in 0..2 {
                    out.push(self.fx_item(Stop::On(3 + half)));
                    out.push(Item::ChainButton(7 + half as u32));
                    for c in half * 3..half * 3 + 3 {
                        out.push(self.fx_item(Stop::Knob(3, c)));
                    }
                }
            } else {
                out.push(self.fx_item(Stop::On(m)));
                out.push(Item::ChainButton(3 + m as u32));
                if m == 0 {
                    out.push(self.fx_item(Stop::Utility(0)));
                    if self.breathe_excitation_active() {
                        out.push(self.fx_item(Stop::Utility(1)));
                    }
                }
                if m == 2 {
                    out.extend((0..2).map(Item::FxNoiseMode));
                }
                for c in 0..controls(m).len() {
                    if m == 0 && c % 4 == 0 {
                        for mode in 0..3 {
                            out.push(self.fx_item(Stop::Mode(c / 4, mode)));
                        }
                    }
                    out.push(self.fx_item(Stop::Knob(m, c)));
                    if m == 0 && c % 4 == 3 {
                        out.extend((0..3).map(|lane| Item::FxExcite(c / 4, lane)));
                    }
                }
            }
        }
        out
    }
    pub(super) fn open_fx_view(&mut self, view: usize) {
        self.patch_keep();
        if view > 0 {
            self.remember_patch_visit();
        }
        if view == 0
            && matches!(
                self.page_return.last(),
                Some(Visit::Patch { page: FILTERS, .. })
            )
        {
            self.patch_previous();
            return;
        }
        self.fx_ui.view = view.min(5);
        self.patch_ui.entered = None;
        self.patch_ui.on_strip = false;
        self.set_page_focus(self.fx_items()[0]);
        self.navigation_dirty = true;
        self.device_context();
    }
    fn fx_snapshot(&self) -> Snapshot {
        let fraction = |id: &str| self.rack_effective(id) * 0.01;
        let focus = if self.patch_ui.on_strip {
            None
        } else {
            self.fx_stop(self.patch_active())
        };
        let touched = self.touch.last.and_then(|t| match t.0 {
            LiveTarget::Setting(i) => match self.fx_stop(Item::Setting(i)) {
                Some(Stop::Knob(m, c)) => Some((m, c)),
                _ => None,
            },
            _ => None,
        });
        let meter = crate::resonator::post_live().filter(|_| self.device.is_some());
        Snapshot {
            view: self.fx_ui.view,
            owner: self.fx_owner(),
            focus,
            touched,
            on: std::array::from_fn(|n| self.get(ENABLED[n]) > 0.),
            mode: MODES_IDS
                .map(|id| self.choice_shown(self.setting_index(id)).0)
                .map(|name| {
                    ["Comp", "Vactrol", "Follow"]
                        .iter()
                        .position(|s| *s == name)
                        .unwrap_or(0)
                }),
            linked: self.get(BREATHE_UTILITIES[0]) > 0.,
            excite_db: self.get(BREATHE_UTILITIES[1]),
            excite_masks: self.shared.motion.excite_masks,
            gates: self.motion_ui.triggers[0],
            dynamics: std::array::from_fn(|c| {
                std::array::from_fn(|n| fraction(DYNAMICS[c * 4 + n]))
            }),
            meter: std::array::from_fn(|c| {
                let v = meter.unwrap_or([1., 0., 1., 0.]);
                (20. * v[c * 2].max(1e-6).log10(), v[c * 2 + 1])
            }),
            meter_live: meter.is_some(),
            bands: std::array::from_fn(|b| std::array::from_fn(|n| fraction(BANDS[b * 3 + n]))),
            mix: fraction("post_bands_mix"),
            grime: GRIME.map(fraction),
            noise_mode: self.get("post_noise_filter") as usize,
            space: std::array::from_fn(|n| {
                if n == 0 {
                    (self.get(SPACE[n]) - 10.) / 1990.
                } else {
                    fraction(SPACE[n])
                }
            }),
            space_on: [self.get(ENABLED[3]) > 0., self.get(ENABLED[4]) > 0.],
        }
    }
}
const MODES: [&str; 3] = ["Comp", "Vactrol", "Follow"];
const AUDIO: Color = crate::draw::AUDIO_CABLE;
/// Slider legends per module: (control index, legend).
/// Breathe controls: L Shape 0, L Amount 1, L Level 3, R Shape 4, R Amount 5, R Level 7.
const DYN_SLIDERS: [(usize, &str); 6] = [
    (0, "A"),
    (1, "D"),
    (4, "S"),
    (5, "R"),
    (3, "Sides"),
    (7, "Tilt"),
];
/// Bands controls: Freq n*3, Reso n*3+1, Level n*3+2, Mix 9.
const BAND_SLIDERS: [(usize, &str); 7] = [
    (0, "A"),
    (3, "D"),
    (6, "S"),
    (9, "R"),
    (1, "Sides"),
    (4, "Tilt"),
    (7, "Curve"),
];
const GRIME_SLIDERS: [(usize, &str); 4] = [(0, "A"), (1, "D"), (2, "S"), (3, "R")];
/// Delay/Reverb (module 3): Time, Feedback, Mix, Reverb Time, Damping, Mix.
const SPACE_SLIDERS: [(usize, &str); 6] = [
    (0, "Sides"),
    (1, "Tilt"),
    (2, "Curve"),
    (3, "A"),
    (4, "D"),
    (5, "S"),
];

fn fx_caption(
    p: &mut Painter,
    x: f32,
    y: f32,
    size: u16,
    label: &str,
    binding: Option<&str>,
    color: Color,
) {
    control_caption(p, x, y, size, label, binding, color);
}

fn slider_of(module: usize, control: usize) -> Option<&'static str> {
    let table: &[(usize, &str)] = match module {
        0 => &DYN_SLIDERS,
        1 => &BAND_SLIDERS,
        2 => &GRIME_SLIDERS,
        4 => &[(0, "Sides"), (1, "Tilt"), (2, "Curve"), (3, "A")],
        _ => &SPACE_SLIDERS,
    };
    table.iter().find(|(c, _)| *c == control).map(|(_, l)| *l)
}

fn shape_name(mode: usize, linked: bool, channel: usize) -> &'static str {
    if linked {
        if channel == 0 {
            "Attack"
        } else {
            "Release"
        }
    } else {
        ["Thresh", "Shape", "Speed"][mode]
    }
}
fn amount_name(mode: usize, linked: bool, channel: usize) -> &'static str {
    if linked && mode == 0 && channel == 0 {
        "Thresh"
    } else {
        ["Ratio", "Amount", "Amount"][mode]
    }
}
/// A Breathe, Bands or Grime control's caption, as its Rack overview
/// (`compact`) or its face shows it. Breathe's depend on mode and linking.
fn fx_label(m: &Snapshot, module: usize, control: usize, compact: bool) -> &'static str {
    match module {
        0 => {
            let ch = (control / 4).min(1);
            match control % 4 {
                0 => shape_name(m.mode[ch], m.linked, ch),
                1 => amount_name(m.mode[ch], m.linked, ch),
                2 if compact => "Resp",
                2 => "Response",
                _ => "Level",
            }
        }
        1 if control == 9 => "Mix",
        1 => ["Freq", "Reso", "Level"][control % 3],
        2 => [
            "Drive",
            "Noise",
            "Mix",
            // Mode-neutral: the noise filter can be low- or band-pass.
            "Noise freq",
        ][control.min(3)],
        _ => "",
    }
}
fn num(f: f32) -> String {
    format!("{:.0}", f * 100.)
}

/// Module glyphs: a compressor knee, three peaks, a clipped wave, three
/// echoes, and the FV-1's DSP chip.
pub(super) fn fx_glyph(p: &mut Painter, x: f32, y: f32, module: usize, color: Color) {
    match module {
        4 => {
            p.round_rect(Rect(x as i32 + 4, y as i32 + 2, 11, 16), 2, color.mix(0.25));
            p.outline(Rect(x as i32 + 4, y as i32 + 2, 11, 16), 1, color);
            for k in 0..3 {
                let yy = y + 5.5 + 4.5 * k as f32;
                p.stroke_aa(&[(x, yy), (x + 3.5, yy)], 1.4, color);
                p.stroke_aa(&[(x + 15.5, yy), (x + 19., yy)], 1.4, color);
            }
        }
        0 => {
            p.stroke_aa(
                &[(x, y + 16.), (x + 9., y + 7.), (x + 18., y + 4.)],
                1.8,
                color,
            );
            p.stroke_aa(&[(x, y + 18.), (x + 18., y + 18.)], 1.2, color.mix(0.6));
        }
        1 => {
            let pts: Vec<(f32, f32)> = (0..=36)
                .map(|n| {
                    let t = n as f32 / 36.;
                    let peak = |c: f32| (-(t - c).powi(2) / 0.004).exp();
                    (
                        x + t * 20.,
                        y + 17. - 13. * (peak(0.18) * 0.8 + peak(0.5) + peak(0.82) * 0.7),
                    )
                })
                .collect();
            p.stroke_aa(&pts, 1.7, color);
        }
        3 => {
            for (n, r) in [3.2f32, 2.5, 1.8].iter().enumerate() {
                p.disc_aa(
                    x + 3. + 7. * n as f32,
                    y + 10.,
                    *r,
                    color.mix(1. - 0.25 * n as f32),
                );
            }
        }
        _ => {
            let pts: Vec<(f32, f32)> = (0..=30)
                .map(|n| {
                    let t = n as f32 / 30.;
                    let s = (t * std::f32::consts::TAU).sin() * 3.;
                    (x + t * 20., y + 9. - 8. * s / (1. + s.abs()))
                })
                .collect();
            p.stroke_aa(&pts, 1.8, color);
        }
    }
}

impl App {
    pub(super) fn draw_filters(&mut self, p: &mut Painter) {
        let m = self.fx_snapshot();
        match m.view {
            0 => self.filters_rack(p, &m),
            1 => self.dynamics_face(p, &m),
            2 => self.bands_face(p, &m),
            3 => self.grime_face(p, &m),
            4 => self.space_face(p, &m),
            _ => self.numberz_face(p, &m),
        }
        self.draw_chain_buttons(p);
        if self.motion_ui.actions.is_some() || self.motion_ui.learn.is_some() {
            self.draw_motion_actions(p);
        }
    }

    fn fx_compact(
        &mut self,
        p: &mut Painter,
        m: &Snapshot,
        module: usize,
        control: usize,
        x: f32,
        y: f32,
        label: &str,
    ) {
        let id = control_id(module, control);
        let index = self.setting_index(id);
        let item = Item::Setting(index);
        let value = self.range_fraction(LiveTarget::Setting(index), self.get(id));
        let hot = m.touched == Some((module, control));
        knob(
            p,
            Knob {
                caption_width: 0.,
                unit: "",
                x,
                y,
                r: 13.,
                base: value,
                live: (!self.modulation_arcs(id).is_empty()).then(|| {
                    self.range_fraction(LiveTarget::Setting(index), self.rack_effective(id))
                }),
                zero: None,
                label: "",
                value: "",
                value_color: INK,
                arcs: self.modulation_arcs(id),
                focus: None,
                legend: "",
            },
        );
        let focused = m.focus == Some(Stop::Knob(module, control));
        self.rack_hit(compact_knob_focus(x, y, 13.), item);
        fx_caption(
            p,
            x,
            y + 16.,
            14,
            label,
            (m.owner == module)
                .then(|| slider_of(module, control))
                .flatten(),
            if hot || focused {
                VALUE_FOCUS
            } else {
                crate::draw::CONTROL_LABEL
            },
        );
        if focused {
            brackets(p, compact_knob_focus(x, y, 13.), VALUE_FOCUS);
        }
    }

    fn fx_big(
        &mut self,
        p: &mut Painter,
        m: &Snapshot,
        module: usize,
        control: usize,
        x: f32,
        y: f32,
        r: f32,
        label: &str,
    ) {
        // Lay out around the dial actually drawn (page dials snap to the scale).
        let r = super::rack::dial_radius(r);
        let id = control_id(module, control);
        let index = self.setting_index(id);
        let item = Item::Setting(index);
        let value = self.range_fraction(LiveTarget::Setting(index), self.get(id));
        let hot = m.touched == Some((module, control));
        let focused = m.focus == Some(Stop::Knob(module, control));
        self.rack_hit(
            Rect(
                (x - r - 14.) as i32,
                (y - r - 32.) as i32,
                (2. * r + 28.) as i32,
                (2. * r + 68.) as i32,
            ),
            item,
        );
        let binding = slider_of(module, control).map(str::to_owned);
        let caption_size = 16;
        fx_caption(
            p,
            x,
            y - r - 31.,
            caption_size,
            label,
            binding.as_deref(),
            if hot || focused {
                VALUE_FOCUS
            } else {
                crate::draw::CONTROL_LABEL
            },
        );
        knob(
            p,
            Knob {
                caption_width: 0.,
                unit: self.dial_unit(index),
                x,
                y,
                r,
                base: value,
                live: (!self.modulation_arcs(id).is_empty()).then(|| {
                    self.range_fraction(LiveTarget::Setting(index), self.rack_effective(id))
                }),
                zero: None,
                label: "",
                value: &self.field_text(index, self.get(id)),
                value_color: if hot || focused { VALUE_FOCUS } else { INK },
                arcs: self.modulation_arcs(id),
                focus: None,
                legend: "",
            },
        );
        if focused {
            // Narrow for close dials, wide enough for its own caption, and
            // ending above the trigger chips so an edit frame crosses no text.
            let half =
                (r + 14.).max(caption_width(p, caption_size, label, binding.as_deref()) / 2. + 6.);
            brackets(
                p,
                Rect(
                    (x - half) as i32,
                    (y - r - 32.) as i32,
                    (2. * half) as i32,
                    (2. * r + 54.) as i32,
                ),
                VALUE_FOCUS,
            );
        }
    }

    /// Plate header: the openable module button (outlined, chevron), an LED
    /// and a short state on the right, exactly as the Rack's Drift/Scatter.
    fn fx_header(
        &mut self,
        p: &mut Painter,
        m: &Snapshot,
        module: usize,
        plate_r: Rect,
        reading: Option<&str>,
    ) {
        let name = ["Breathe", "Bands", "Grime"][module];
        // The switch names its own state; Breathe's mode and Bands' mix stay
        // beside it as readings.
        let state = if m.on[module] { "On" } else { "Off" };
        plate(p, plate_r, "", None);
        let width = p.width_in(Face::Bold, name, 16).ceil() as i32;
        let r = Rect(plate_r.0 + 6, 54, width + 52, 32);
        self.rack_hit(r, Item::FxView(module + 1));
        p.outline(r, 1, CAP_EDGE);
        fx_glyph(p, (plate_r.0 + 16) as f32, 59., module, INK2);
        p.text_in(Face::Bold, plate_r.0 + 42, 59, 16, name, INK);
        let arrow = (plate_r.0 + 48 + width) as f32;
        p.stroke_aa(&[(arrow, 65.), (arrow + 4., 69.), (arrow, 73.)], 1.4, INK2);
        if m.focus == Some(Stop::Header(module)) {
            brackets(p, r, VALUE_FOCUS);
        }
        let right = plate_r.0 + plate_r.2 - 14;
        let sw = p.width_in(Face::Condensed, state, 13).ceil() as i32;
        led(
            p,
            (right - sw - 10) as f32,
            70.,
            if m.on[module] { 1. } else { 0. },
            BLUE,
            3.5,
        );
        p.text_right(
            Face::Condensed,
            right,
            61,
            13,
            state,
            if m.on[module] { INK2 } else { INK3 },
        );
        self.rack_setting_hit(Rect(right - sw - 20, 56, sw + 26, 28), ENABLED[module]);
        if m.focus == Some(Stop::On(module)) {
            brackets(p, Rect(right - sw - 20, 56, sw + 26, 28), VALUE_FOCUS);
        }
        if let Some(reading) = reading {
            p.text_right(
                Face::Condensed,
                right - sw - 26,
                61,
                13,
                reading,
                crate::draw::CONTROL_LABEL,
            );
        }
    }

    /// The audio row: fixed In/Out jack pairs; plugs, not patch points.
    fn audio_jacks(&self, p: &mut Painter, x_in: f32, x_out: f32, y: f32, names: [&str; 2]) {
        // "To FV-1 #1" ends at its jacks instead of running off the plate.
        super::rack_more::jack_captions(p, x_in, x_out, names[0], names[1]);
        for x in [x_in, x_out] {
            for (n, side) in ["L", "R"].iter().enumerate() {
                let xx = x + 30. * n as f32;
                let w = p.width_in(Face::Condensed, side, 13);
                p.text_in(
                    Face::Condensed,
                    (xx - w / 2.) as i32,
                    358,
                    13,
                    side,
                    crate::draw::CONTROL_LABEL,
                );
                p.disc_aa(xx, y, 8.5, CAP);
                p.circle(xx, y, 8.5, 1.6, JACK);
                p.disc_aa(xx, y, 3.6, BACKGROUND);
            }
        }
    }

    fn filters_rack(&mut self, p: &mut Painter, m: &Snapshot) {
        let plates = [
            Rect(16, 50, 300, 368),
            Rect(324, 50, 268, 368),
            Rect(600, 50, 184, 368),
        ];
        let mode = if m.mode[0] == m.mode[1] {
            MODES[m.mode[0]].to_string()
        } else {
            format!("{} · {}", MODES[m.mode[0]], MODES[m.mode[1]])
        };
        self.fx_header(p, m, 0, plates[0], Some(&mode));
        self.fx_header(p, m, 1, plates[1], Some(&format!("Mix {}", num(m.mix))));
        self.fx_header(p, m, 2, plates[2], None);
        // Breathe: two channel pictures, then each channel's 2x2 controls.
        for ch in 0..2 {
            let x0 = 28 + ch as i32 * 146;
            self.dynamics_picture(p, m, ch, Rect(x0, 96, 130, 78), false);
            let base = ch * 4;
            let cx = x0 as f32 + 34.;
            for (k, (dx, dy)) in [(0., 0.), (62., 0.), (0., 72.), (62., 0. + 72.)]
                .into_iter()
                .enumerate()
            {
                let control = base + [0, 1, 2, 3][k];
                let label = fx_label(m, 0, control, true);
                self.fx_compact(p, m, 0, control, cx + dx, 210. + dy, label);
            }
        }
        // Bands: the configured response, then Freq/Reso per band and Mix.
        self.bands_picture(p, m, Rect(336, 96, 244, 78), false);
        for b in 0..3 {
            let x = 362. + 62. * b as f32;
            p.circle(x, 187., 7., 1.2, INK3);
            center(p, x, 180., 11, &format!("{}", b + 1), INK2);
            self.fx_compact(p, m, 1, b * 3, x, 210., fx_label(m, 1, b * 3, true));
            let reso = b * 3 + 1;
            self.fx_compact(p, m, 1, reso, x, 282., fx_label(m, 1, reso, true));
        }
        self.fx_compact(p, m, 1, 9, 548., 210., fx_label(m, 1, 9, true));
        // Grime: the transfer curve, then Drive, Noise, Mix.
        self.grime_picture(p, m, Rect(612, 96, 160, 56), false);
        for k in 0..4 {
            let label = fx_label(m, 2, k, true);
            self.fx_compact(
                p,
                m,
                2,
                k,
                652. + 80. * (k % 2) as f32,
                182. + 72. * (k / 2) as f32,
                label,
            );
        }
        // The playing stereo path: Matrix routes, or the fixed chain Resonate
        // -> Breathe -> Bands -> Grime -> FV-1 #1. Adjacent plates share a
        // cable only when that connection plays; other neighbours are named
        // at the jack. FV-1 and Space have their own Rack page and Select.
        let matrix = self.shared.graph.as_ref().is_some_and(|g| g.enabled);
        let playing = if matrix {
            self.shared.graph.clone().unwrap_or_default()
        } else {
            crate::audio_graph::Graph::default()
        };
        let jacks = [(40., 256.), (348., 532.), (624., 730.)];
        let nodes = [3u32, 4, 5];
        let names = ["Breathe", "Bands", "Grime"];
        let cabled: [bool; 2] =
            std::array::from_fn(|hop| !playing.pair_routes(nodes[hop], nodes[hop + 1]).is_empty());
        for (n, (x_in, x_out)) in jacks.into_iter().enumerate() {
            let (from, to) = super::rack_more::links(&playing, &[nodes[n]]);
            let from: Vec<String> = from
                .into_iter()
                .filter(|f| !(n > 0 && cabled[n - 1] && f == names[n - 1]))
                .collect();
            let to: Vec<String> = to
                .into_iter()
                .filter(|t| !(n < 2 && cabled[n] && t == names[n + 1]))
                .collect();
            let in_label = if from.is_empty() {
                "In".to_string()
            } else {
                format!("From {}", super::rack_more::summary(&from))
            };
            let out_label = if to.is_empty() {
                "Out".to_string()
            } else {
                format!("To {}", super::rack_more::summary(&to))
            };
            self.audio_jacks(p, x_in, x_out, 384., [&in_label, &out_label]);
            let plugged_in = !from.is_empty() || (n > 0 && cabled[n - 1]);
            let plugged_out = !to.is_empty() || (n < 2 && cabled[n]);
            for side in 0..2 {
                let dx = 30. * side as f32;
                if !from.is_empty() {
                    plug(p, (x_in + dx, 384.), AUDIO);
                }
                if !to.is_empty() {
                    plug(p, (x_out + dx, 384.), AUDIO);
                }
            }
            if !plugged_in && !plugged_out {
                let plate_x = [16, 324, 600][n];
                let plate_w = [300, 268, 184][n];
                let w = p.width_in(Face::Condensed, "Not connected", 13) as i32;
                p.text_in(
                    Face::Condensed,
                    plate_x + (plate_w - w) / 2,
                    396,
                    13,
                    "Not connected",
                    INK3,
                );
            }
        }
        for hop in (0..2).filter(|hop| cabled[*hop]) {
            for side in 0..2 {
                let a = (jacks[hop].1 + 30. * side as f32, 384.);
                let b = (jacks[hop + 1].0 + 30. * side as f32, 384.);
                hang_cable(p, a, b, AUDIO, false);
            }
        }
        for hop in (0..2).filter(|hop| cabled[*hop]) {
            for side in 0..2 {
                let a = (jacks[hop].1 + 30. * side as f32, 384.);
                let b = (jacks[hop + 1].0 + 30. * side as f32, 384.);
                plugs(p, a, b, AUDIO);
            }
        }
    }

    fn dynamics_picture(&self, p: &mut Painter, m: &Snapshot, ch: usize, r: Rect, big: bool) {
        p.layer_version(
            &format!("fx:dynamics:{ch}:{r:?}"),
            &format!("{:?}:{:?}:{}:{}", m.dynamics, m.mode, m.linked, m.excite_db),
            r,
            |p| self.dynamics_picture_base(p, m, ch, r, big),
        );
        if m.meter_live && m.on[0] {
            let gain = m.meter[ch].0;
            let height = ((-gain / 24.).clamp(0., 1.) * (r.3 - 12) as f32).round() as i32;
            p.rect(Rect(r.0 + r.2 - 12, r.1 + 6, 5, height), BLUE);
            if m.mode[ch] > 0 {
                let hz = m.meter[ch].1;
                let text = if hz >= 1000. {
                    format!("{:.1}k", hz / 1000.)
                } else {
                    format!("{hz:.0}Hz")
                };
                p.text_right(Face::Condensed, r.0 + r.2 - 20, r.1 + 3, 13, &text, BLUE);
            }
        }
    }
    fn dynamics_picture_base(&self, p: &mut Painter, m: &Snapshot, ch: usize, r: Rect, big: bool) {
        p.round_rect(r, 3, WELL);
        let mut s = m.dynamics[ch];
        if m.linked && m.mode[ch] == 0 {
            s[0] = m.dynamics[0][1];
            s[1] = m.dynamics[1][1];
        }
        // The plot starts below its "L Comp" label so the curve never
        // crosses the text.
        let label_h = if big { 22. } else { 17. };
        let (l, t, w, h) = (
            r.0 as f32 + 6.,
            r.1 as f32 + label_h,
            r.2 as f32 - 24.,
            r.3 as f32 - label_h - if big && m.linked { 40. } else { 6. },
        );
        // Input/output transfer for Comp; gate opening for Vactrol/Follow.
        let pts: Vec<(f32, f32)> = (0..=40)
            .map(|n| {
                let x = n as f32 / 40.;
                let y = if m.mode[ch] == 0 {
                    // Configured static indication; real detector gain is the meter.
                    let th = 2f32.powf(-5. + 5. * s[0]);
                    let reciprocal = 1. / (1. + 24. * (1. - 2. * s[1].min(0.5)).powi(2));
                    let gain = if x <= th {
                        1.
                    } else {
                        (th / x).powf(1. - reciprocal)
                    };
                    let exp_gain = gain * (1. + s[1].mul_add(2., -1.).max(0.) * 3.);
                    x * (1. + (exp_gain - 1.) * s[2]) * s[3]
                } else {
                    let open = (x * (1. + 6. * s[1])).min(1.);
                    open.powf(0.4 + 1.6 * (1. - s[2]))
                };
                (l + x * w, t + h - y * h)
            })
            .collect();
        p.stroke_aa(&[(l, t + h), (l + w, t)], 1., RULE);
        p.stroke_aa(&pts, if big { 2.2 } else { 1.8 }, crate::draw::MAIN_CURVE);
        // In linked control mode the Shape knobs become shared attack/release.
        // The transfer curve alone cannot show those edits. This configured
        // timing sketch follows them; the gain meter remains actual channel DSP.
        if big && m.linked {
            let attack = 0.04 + 0.40 * m.dynamics[0][0];
            let release = 0.04 + 0.40 * m.dynamics[1][0];
            let top = (r.1 + r.3 - 29) as f32;
            let timing: Vec<_> = (0..=80)
                .map(|n| {
                    let x = n as f32 / 80.;
                    let v = if x < attack {
                        x / attack
                    } else if x < 0.52 {
                        1.
                    } else {
                        (1. - (x - 0.52) / release).max(0.)
                    };
                    (l + x * w, top + 19. * (1. - v))
                })
                .collect();
            p.stroke_aa(&timing, 1.4, INK3);
            p.text_in(
                Face::Condensed,
                r.0 + 8,
                r.1 + r.3 - 47,
                13,
                "Shared timing",
                crate::draw::CONTROL_LEGEND,
            );
        }
        p.rect(Rect(r.0 + r.2 - 12, r.1 + 6, 5, r.3 - 12), BACKGROUND);
        let label = format!("{}  {}", if ch == 0 { "L" } else { "R" }, MODES[m.mode[ch]]);
        p.text_in(
            Face::Condensed,
            r.0 + 6,
            r.1 + 3,
            if big { 16 } else { 13 },
            &label,
            INK3,
        );
    }

    fn bands_picture(&self, p: &mut Painter, m: &Snapshot, r: Rect, big: bool) {
        p.layer_version(
            &format!("fx:bands:{r:?}"),
            &format!("{:?}:{}", m.bands, m.mix),
            r,
            |p| self.bands_picture_base(p, m, r, big),
        );
    }
    fn bands_picture_base(&self, p: &mut Painter, m: &Snapshot, r: Rect, big: bool) {
        p.round_rect(r, 3, WELL);
        // Big pictures keep a strip under the plot for the frequency marks.
        let (l, t, w, h) = (
            r.0 as f32 + 6.,
            r.1 as f32 + 8.,
            r.2 as f32 - 12.,
            r.3 as f32 - if big { 30. } else { 14. },
        );
        for g in [0.25f32, 0.5, 0.75] {
            p.rect(Rect((l + g * w) as i32, r.1 + 4, 1, r.3 - 8), RULE);
        }
        let response = |x: f32| {
            let hz = crate::post_fx::frequency_hz(x * 100.);
            let omega = (std::f32::consts::PI * hz / 44100.).tan();
            let mut re = 1. - m.mix;
            let mut im = 0.;
            for [f, q, level] in m.bands {
                let center = crate::post_fx::frequency_hz(f * 100.);
                let u = omega / (std::f32::consts::PI * center / 44100.).tan();
                let a = 1. - u * u;
                let b = u / (0.5 * 60f32.powf(q));
                let den = a * a + b * b;
                re += m.mix * level / 3. * b * b / den;
                im += m.mix * level / 3. * a * b / den;
            }
            (re * re + im * im).sqrt().clamp(0., 1.)
        };
        let mut points = (0..=120).map(|n| n as f32 / 120.).collect::<Vec<_>>();
        points.extend(m.bands.map(|b| b[0]));
        points.sort_by(f32::total_cmp);
        let sum: Vec<_> = points
            .into_iter()
            .map(|x| (l + x * w, t + h - response(x) * h))
            .collect();
        for pair in sum.windows(2) {
            let (x0, y0) = pair[0];
            let x1 = pair[1].0;
            p.rect(
                Rect(
                    x0.round() as i32,
                    y0.round() as i32,
                    (x1 - x0).ceil() as i32,
                    (t + h - y0).round() as i32,
                ),
                crate::draw::MAIN_CURVE_FILL,
            );
        }
        p.stroke_aa(&sum, if big { 2.2 } else { 1.8 }, crate::draw::MAIN_CURVE);
        for b in 0..3 {
            let [f, ..] = m.bands[b];
            let x = l + f * w;
            let y = t + h - response(f) * h;
            let rr = if big { 8. } else { 6.5 };
            p.disc_aa(x, y - rr - 2., rr, BACKGROUND);
            p.circle(x, y - rr - 2., rr, 1.3, INK2);
            center(
                p,
                x,
                y - rr - 2. - if big { 8. } else { 7. },
                if big { 13 } else { 11 },
                &format!("{}", b + 1),
                INK2,
            );
        }
        if big {
            for (g, text) in [(0.25f32, "167"), (0.5, "693"), (0.75, "2.9k")] {
                p.text_in(
                    Face::Condensed,
                    (l + g * w) as i32 + 4,
                    r.1 + r.3 - 18,
                    13,
                    text,
                    INK3,
                );
            }
        }
    }

    fn grime_picture(&self, p: &mut Painter, m: &Snapshot, r: Rect, big: bool) {
        p.layer_version(
            &format!("fx:grime:{r:?}"),
            &format!("{:?}", m.grime),
            r,
            |p| self.grime_picture_base(p, m, r, big),
        );
    }
    fn grime_picture_base(&self, p: &mut Painter, m: &Snapshot, r: Rect, big: bool) {
        p.round_rect(r, 3, WELL);
        let (l, t, w, h) = (
            r.0 as f32 + 8.,
            r.1 as f32 + 6.,
            r.2 as f32 - 16.,
            r.3 as f32 - 12.,
        );
        p.rect(Rect(r.0 + 4, (t + h / 2.) as i32, r.2 - 8, 1), RULE);
        let gain = 1. + 31. * m.grime[0] * m.grime[0];
        let mix = m.grime[2];
        let noise = m.grime[1] * 0.05 * 6.;
        // Noise as a band around the curve whose height follows Noise.
        let curve: Vec<(f32, f32)> = (0..=60)
            .map(|n| {
                let x = n as f32 / 60. * 2. - 1.;
                let d = x * gain;
                let y = mix * d / (1. + d.abs()) + (1. - mix) * x;
                (l + (x + 1.) / 2. * w, t + h / 2. - y * h / 2.)
            })
            .collect();
        if noise > 0. {
            let band = (noise * h / 2.).max(1.);
            for pair in curve.windows(2) {
                let (x0, y0) = pair[0];
                p.rect(
                    Rect(
                        x0 as i32,
                        (y0 - band) as i32,
                        (pair[1].0 - x0).ceil() as i32,
                        (2. * band) as i32,
                    ),
                    crate::draw::MAIN_CURVE_FILL,
                );
            }
        }
        p.stroke_aa(&curve, if big { 2.2 } else { 1.8 }, crate::draw::MAIN_CURVE);
    }

    fn fx_face_header(&mut self, p: &mut Painter, m: &Snapshot, module: usize) {
        fx_glyph(p, 24., 60., module, INK);
        let name = ["Breathe", "Bands", "Grime"][module];
        p.text_in(Face::Bold, 50, 55, 20, name, INK);
        let x = 50 + p.width_in(Face::Bold, name, 20).ceil() as i32 + 26;
        led(
            p,
            x as f32,
            70.,
            if m.on[module] { 1. } else { 0. },
            BLUE,
            4.,
        );
        p.text_in(
            if m.on[module] {
                Face::Bold
            } else {
                Face::Regular
            },
            x + 12,
            61,
            16,
            if m.on[module] { "On" } else { "Off" },
            if m.focus == Some(Stop::On(module)) {
                VALUE_FOCUS
            } else {
                INK
            },
        );
        self.rack_setting_hit(Rect(x - 8, 55, 52, 30), ENABLED[module]);
        if m.focus == Some(Stop::On(module)) {
            brackets(p, Rect(x - 8, 55, 52, 30), VALUE_FOCUS);
        }
    }

    pub(super) fn fx_set_gesture(&mut self, choice: usize) {
        let program = crate::numberz::program(self.get(crate::numberz::PROGRAM) as usize);
        if let Some((pot, value)) = program
            .gesture
            .as_ref()
            .and_then(|g| g.choices.get(choice).map(|c| (g.pot, c.value)))
        {
            let index = self.setting_index(crate::numberz::CONTROLS[pot]);
            self.set(index, value * 100.);
        }
    }
    fn numberz_face(&mut self, p: &mut Painter, m: &Snapshot) {
        // The open program picker holds the only selection on the face.
        p.hide_focus = self.patch_ui.program_bank.is_some();
        let program_index = self.setting_index(crate::numberz::PROGRAM);
        let shown =
            self.patch_ui
                .choice
                .filter(|(i, _)| *i == program_index)
                .map_or(self.get(crate::numberz::PROGRAM), |(_, value)| value) as usize;
        let program = crate::numberz::program(shown);
        fx_glyph(p, 24., 60., 4, INK);
        p.text_in(Face::Bold, 50, 55, 20, &self.numberz_instance_name(), INK);
        let on = self.get("post_numberz_enabled") > 0.;
        let power = Rect(220, 55, 64, 30);
        led(p, 234., 70., if on { 1. } else { 0. }, BLUE, 4.);
        p.text_in(
            Face::Regular,
            246,
            61,
            16,
            if on { "On" } else { "Off" },
            if m.focus == Some(Stop::On(5)) {
                VALUE_FOCUS
            } else {
                INK2
            },
        );
        self.rack_setting_hit(power, "post_numberz_enabled");
        if m.focus == Some(Stop::On(5)) {
            brackets(p, power, VALUE_FOCUS);
        }
        let select = Rect(24, 100, 752, 40);
        p.round_rect(select, 3, CAP);
        p.outline(select, 1, CAP_EDGE);
        p.text_in(Face::Bold, 38, 108, 20, &program.name, INK);
        p.text_right(
            Face::Condensed,
            746,
            111,
            16,
            &format!(
                "{}  {:02}/{}",
                program.bank,
                shown + 1,
                crate::numberz::PROGRAM_COUNT
            ),
            INK3,
        );
        p.stroke_aa(&[(758., 114.), (764., 120.), (758., 126.)], 1.5, INK2);
        self.rack_setting_hit(select, crate::numberz::PROGRAM);
        if m.focus == Some(Stop::Program) {
            brackets(p, select, VALUE_FOCUS);
        }
        for n in 0..3 {
            let label = program.labels[n]
                .split(" (")
                .next()
                .unwrap_or(&program.labels[n]);
            self.fx_big(p, m, 4, n, 112. + n as f32 * 180., 270., 56., label);
        }
        self.fx_big(p, m, 4, 3, 688., 270., 56., "Mix");
        p.stroke_aa(&[(584.5, 183.), (584.5, 395.)], 1., RULE);
        if let Some(gesture) = &program.gesture {
            let value = self.get(crate::numberz::CONTROLS[gesture.pot]) * 0.01;
            let labels: Vec<_> = gesture
                .choices
                .iter()
                .map(|choice| {
                    let name = choice.label.to_ascii_lowercase();
                    if name.contains("live") {
                        "Live".to_owned()
                    } else if name.contains("hold") {
                        "Hold".to_owned()
                    } else {
                        choice.label.clone()
                    }
                })
                .collect();
            let widths: Vec<_> = labels
                .iter()
                .map(|label| p.width_in(Face::Condensed, label, 13).ceil() as i32 + 20)
                .collect();
            let total = widths.iter().sum::<i32>() + 5 * (widths.len() as i32 - 1);
            let mut left = 112 + gesture.pot as i32 * 180 - total / 2;
            for (n, choice) in gesture.choices.iter().enumerate() {
                let rect = Rect(left, 361, widths[n], 29);
                left += widths[n] + 5;
                let chosen = (value - choice.value).abs() < 0.001;
                p.round_rect(rect, 3, if chosen { BLUE_WASH } else { CAP });
                p.outline(rect, 1, if chosen { INK2 } else { CAP_EDGE });
                p.fit_in(
                    Face::Condensed,
                    rect.0 + 9,
                    rect.1 + 6,
                    13,
                    rect.2 - 18,
                    &labels[n],
                    if chosen { INK } else { INK3 },
                );
                self.rack_hit(rect, Item::FxGesture(n));
                if m.focus == Some(Stop::Gesture(n)) {
                    brackets(p, rect, VALUE_FOCUS);
                }
            }
        }
        p.fit_in(
            Face::Condensed,
            24,
            153,
            13,
            752,
            &program.description,
            INK3,
        );
        p.hide_focus = false;
        if let Some((bank, inside)) = self.patch_ui.program_bank {
            self.program_picker(p, bank, inside, shown);
        }
    }

    /// The program picker over the FX face: banks, the open bank's programs,
    /// and the highlighted program's description.
    fn program_picker(&mut self, p: &mut Painter, bank: usize, inside: bool, shown: usize) {
        let panel = Rect(16, 146, 768, 272);
        p.round_rect(
            Rect(panel.0 - 1, panel.1 - 1, panel.2 + 2, panel.3 + 2),
            7,
            OUTLINE,
        );
        p.round_rect(panel, 6, PLATE);
        let in_use = self.get(crate::numberz::PROGRAM) as usize;
        let banks = crate::numberz::banks();
        // Banks.
        for (n, (name, range)) in banks.iter().enumerate() {
            let r = Rect(28, 156 + n as i32 * 36, 212, 32);
            let open = n == bank;
            if open {
                p.round_rect(r, 3, if inside { BLUE_WASH } else { CAP });
            }
            p.text_in(
                Face::Regular,
                r.0 + 10,
                r.1 + 7,
                16,
                name,
                if open && !inside {
                    VALUE_FOCUS
                } else if open {
                    INK
                } else {
                    INK2
                },
            );
            if range.contains(&in_use) {
                p.disc_aa((r.0 + r.2 - 36) as f32, (r.1 + 16) as f32, 3., BLUE);
            }
            p.text_right(
                Face::Condensed,
                r.0 + r.2 - 10,
                r.1 + 8,
                13,
                &format!("{}", range.len()),
                INK3,
            );
            if open && !inside {
                brackets(p, r, VALUE_FOCUS);
            }
        }
        p.rect(Rect(250, 156, 1, 250), RULE);
        // The open bank's programs.
        let range = banks[bank].1.clone();
        for (row, index) in range.clone().enumerate() {
            let r = Rect(262, 156 + row as i32 * 31, 250, 28);
            let staged = inside && index == shown;
            p.fit_in(
                Face::Regular,
                r.0 + 22,
                r.1 + 5,
                16,
                r.2 - 30,
                &crate::numberz::program(index).name,
                if staged {
                    VALUE_FOCUS
                } else if inside {
                    INK
                } else {
                    INK2
                },
            );
            if index == in_use {
                p.disc_aa((r.0 + 9) as f32, (r.1 + 14) as f32, 3., BLUE);
            }
            if staged {
                brackets(p, r, VALUE_FOCUS);
            }
        }
        p.rect(Rect(524, 156, 1, 250), RULE);
        // The highlighted program, or how to continue.
        let (x, width) = (538, 234);
        if inside {
            let program = crate::numberz::program(shown);
            p.fit_in(Face::Bold, x, 158, 18, width, &program.name, INK);
            for (n, line) in super::components::wrap(p, &program.description, width)
                .iter()
                .take(5)
                .enumerate()
            {
                p.text_in(Face::Condensed, x, 188 + n as i32 * 20, 16, line, INK2);
            }
            let controls = program
                .labels
                .iter()
                .map(|l| l.split(" (").next().unwrap_or(l))
                .collect::<Vec<_>>()
                .join(" / ");
            p.fit_in(Face::Condensed, x, 300, 13, width, &controls, INK3);
            p.text_in(
                Face::Condensed,
                x,
                380,
                13,
                "Select keeps  /  Esc back",
                INK3,
            );
        } else {
            p.fit_in(Face::Bold, x, 158, 18, width, &banks[bank].0, INK);
            p.text_in(
                Face::Condensed,
                x,
                188,
                16,
                &format!("{} programs", range.len()),
                INK2,
            );
            p.text_in(
                Face::Condensed,
                x,
                380,
                13,
                "Select opens  /  Esc closes",
                INK3,
            );
        }
    }

    fn dynamics_face(&mut self, p: &mut Painter, m: &Snapshot) {
        self.fx_face_header(p, m, 0);
        let link = Rect(408, 55, 154, 30);
        let excite = Rect(578, 55, 206, 30);
        for (n, r) in [link, excite].into_iter().enumerate() {
            if n == 1 && !m.mode.iter().any(|mode| *mode > 0) {
                continue;
            }
            p.round_rect(r, 3, CAP);
            p.outline(r, 1, CAP_EDGE);
            self.rack_hit(r, self.fx_item(Stop::Utility(n)));
            if m.focus == Some(Stop::Utility(n)) {
                brackets(p, r, VALUE_FOCUS);
            }
        }
        p.text_in(
            Face::Condensed,
            link.0 + 10,
            61,
            16,
            if m.linked {
                "Link controls  On"
            } else {
                "Link controls  Off"
            },
            if m.focus == Some(Stop::Utility(0)) {
                VALUE_FOCUS
            } else {
                INK2
            },
        );
        if m.mode.iter().any(|mode| *mode > 0) {
            fx_caption(
                p,
                644.,
                61.,
                16,
                "Excite",
                Some("Curve"),
                crate::draw::CONTROL_LABEL,
            );
            p.text_right(
                Face::Condensed,
                776,
                61,
                16,
                &format!("+{:.0}dB", m.excite_db),
                if m.focus == Some(Stop::Utility(1)) {
                    VALUE_FOCUS
                } else {
                    INK
                },
            );
        }
        p.stroke_aa(&[(400.5, 100.), (400.5, 410.)], 1., RULE);
        for ch in 0..2 {
            let x0 = 16 + ch as i32 * 392;
            // Mode selector, as Resonate's model boxes.
            for n in 0..3 {
                let r = Rect(x0 + 40 + n * 82, 98, 76, 28);
                let on = m.mode[ch] == n as usize;
                p.round_rect(r, 3, if on { BLUE_WASH } else { CAP });
                p.outline(r, 1, if on { INK2 } else { TRACK });
                let w = p.width_in(Face::Condensed, MODES[n as usize], 16);
                p.text_in(
                    Face::Condensed,
                    r.0 + (r.2 - w as i32) / 2,
                    r.1 + 5,
                    16,
                    MODES[n as usize],
                    if on { INK } else { INK3 },
                );
                self.rack_hit(r, Item::FxMode(ch, n as usize));
                if m.focus == Some(Stop::Mode(ch, n as usize)) {
                    brackets(p, r, VALUE_FOCUS);
                }
            }
            center(
                p,
                (x0 + 18) as f32,
                101.,
                16,
                if ch == 0 { "L" } else { "R" },
                INK2,
            );
            for k in 0..4 {
                let label = fx_label(m, 0, ch * 4 + k, false);
                let x = x0 as f32 + 52. + 92. * k as f32;
                self.fx_big(p, m, 0, ch * 4 + k, x, 206., 27., label);
            }
            let mask = m.excite_masks[ch];
            socket(
                p,
                (x0 + 20) as f32,
                266.,
                (mask != 0).then(|| source_color(12)),
            );
            p.text_in(
                Face::Condensed,
                x0 + 34,
                252,
                13,
                "Excite",
                crate::draw::CONTROL_LABEL,
            );
            if mask == 0 {
                p.text_in(Face::Condensed, x0 + 34, 268, 11, "Audio", INK3);
            }
            for lane in 0..3 {
                let r = Rect(x0 + 105 + lane as i32 * 72, 253, 62, 26);
                let connected = mask & (1 << lane) != 0;
                let color = source_color(12 + lane);
                p.round_rect(r, 3, if connected { BLUE_WASH } else { CAP });
                p.outline(r, 1, if connected { color } else { CAP_EDGE });
                led(
                    p,
                    (r.0 + 12) as f32,
                    266.,
                    if m.gates & (1 << lane) != 0 { 1. } else { 0. },
                    color,
                    2.5,
                );
                p.text_in(
                    Face::Condensed,
                    r.0 + 24,
                    r.1 + 4,
                    13,
                    &["T1", "T2", "T3"][lane],
                    if connected { INK } else { INK3 },
                );
                self.rack_hit(r, Item::FxExcite(ch, lane));
                if m.focus == Some(Stop::Excite(ch, lane)) {
                    brackets(p, r, VALUE_FOCUS);
                }
            }
            self.dynamics_picture(p, m, ch, Rect(x0 + 8, 284, 368, 124), true);
        }
    }

    fn bands_face(&mut self, p: &mut Painter, m: &Snapshot) {
        self.fx_face_header(p, m, 1);
        self.bands_picture(p, m, Rect(16, 96, 768, 116), true);
        for b in 0..3 {
            let x0 = 16. + 216. * b as f32;
            center(p, x0 + 24., 236., 16, &format!("{}", b + 1), INK2);
            p.circle(x0 + 24., 247., 11., 1.3, INK3);
            self.fx_big(
                p,
                m,
                1,
                b * 3,
                x0 + 82.,
                300.,
                25.,
                fx_label(m, 1, b * 3, false),
            );
            let reso = b * 3 + 1;
            self.fx_big(
                p,
                m,
                1,
                reso,
                x0 + 162.,
                300.,
                25.,
                fx_label(m, 1, reso, false),
            );
            // Band level: encoder-only, a compact knob under its badge.
            let level = b * 3 + 2;
            self.fx_compact(p, m, 1, level, x0 + 24., 300., fx_label(m, 1, level, false));
            if b < 2 {
                let x = x0 as f32 + 208.5;
                p.stroke_aa(&[(x, 236.), (x, 400.)], 1., RULE);
            }
        }
        self.fx_big(p, m, 1, 9, 722., 300., 25., fx_label(m, 1, 9, false));
    }

    /// Delay and Reverb, the two stages after Grime, on one face: each half
    /// has its switch, a picture drawn from its settings and three dials.
    fn space_face(&mut self, p: &mut Painter, m: &Snapshot) {
        fx_glyph(p, 24., 60., 3, INK);
        // The plugin's name, as Select and Rack give it; its halves name
        // Delay and Reverb.
        p.text_in(Face::Bold, 50, 55, 20, "Delay/Reverb", INK);
        p.stroke_aa(&[(400.5, 100.), (400.5, 410.)], 1., RULE);
        for half in 0..2 {
            let x0 = 16 + half as i32 * 392;
            let on = m.space_on[half];
            led(
                p,
                (x0 + 14) as f32,
                112.,
                if on { 1. } else { 0. },
                BLUE,
                4.,
            );
            p.text_in(
                if on { Face::Bold } else { Face::Regular },
                x0 + 26,
                103,
                16,
                ["Delay", "Reverb"][half],
                if m.focus == Some(Stop::On(3 + half)) {
                    VALUE_FOCUS
                } else if on {
                    INK
                } else {
                    INK2
                },
            );
            self.rack_setting_hit(Rect(x0 + 4, 97, 96, 30), ENABLED[3 + half]);
            if m.focus == Some(Stop::On(3 + half)) {
                brackets(p, Rect(x0 + 4, 97, 96, 30), VALUE_FOCUS);
            }
            let pic = Rect(x0 + 8, 132, 368, 92);
            p.round_rect(pic, 3, WELL);
            let (l, t, w, h) = (
                pic.0 as f32 + 10.,
                pic.1 as f32 + 8.,
                pic.2 as f32 - 20.,
                pic.3 as f32 - 16.,
            );
            if half == 0 {
                // Echo taps at multiples of Time, each Feedback quieter.
                let step = (0.06 + 0.9 * m.space[0]).max(0.06);
                let mut level = 0.85;
                let mut x = 0.;
                p.rect(
                    Rect(l as i32, (t + 2.) as i32, 3, (h - 2.) as i32),
                    crate::draw::MAIN_CURVE,
                );
                while x + step <= 1. && level > 0.03 {
                    x += step;
                    let bh = (h * level).max(2.);
                    p.rect(
                        Rect((l + x * w) as i32, (t + h - bh) as i32, 3, bh as i32),
                        crate::draw::MAIN_CURVE,
                    );
                    level *= m.space[1];
                }
            } else {
                // Decay over Time; Damping darkens the tail.
                let tau = 0.08 + 0.6 * m.space[3];
                let pts: Vec<(f32, f32)> = (0..=60)
                    .map(|n| {
                        let x = n as f32 / 60.;
                        (l + x * w, t + h - h * (-x / tau).exp())
                    })
                    .collect();
                for pair in pts.windows(2) {
                    let (x0, y0) = pair[0];
                    let shade = 1. - m.space[4] * (x0 - l) / w;
                    p.rect(
                        Rect(
                            x0 as i32,
                            y0 as i32,
                            (pair[1].0 - x0).ceil() as i32,
                            (t + h - y0) as i32,
                        ),
                        crate::draw::MAIN_CURVE_FILL
                            .lift(0.0)
                            .mix(0.6 + 0.4 * shade),
                    );
                }
                p.stroke_aa(&pts, 2.2, crate::draw::MAIN_CURVE);
            }
            let labels = if half == 0 {
                ["Time", "Feedback", "Mix"]
            } else {
                ["Time", "Damping", "Mix"]
            };
            for k in 0..3 {
                let c = half * 3 + k;
                let x = x0 as f32 + 72. + 120. * k as f32;
                self.fx_big(p, m, 3, c, x, 316., 28., labels[k]);
            }
        }
    }

    fn noise_picture(&self, p: &mut Painter, m: &Snapshot, r: Rect) {
        p.layer_version(
            &format!("fx:noise:{r:?}"),
            &format!("{}:{}:{}", m.grime[1], m.grime[3], m.noise_mode),
            r,
            |p| {
                p.round_rect(r, 3, WELL);
                let (l, t, w, h) = (
                    r.0 as f32 + 8.,
                    r.1 as f32 + 18.,
                    r.2 as f32 - 16.,
                    r.3 as f32 - 26.,
                );
                p.text_in(
                    Face::Condensed,
                    r.0 + 8,
                    r.1 + 3,
                    13,
                    if m.noise_mode == 0 {
                        if m.grime[1] == 0. {
                            "Noise Low-pass"
                        } else {
                            "Noise Low-pass"
                        }
                    } else {
                        if m.grime[1] == 0. {
                            "Noise Band-pass"
                        } else {
                            "Noise Band-pass"
                        }
                    },
                    INK3,
                );
                let cutoff = crate::post_fx::frequency_hz(m.grime[3] * 100.);
                let a = 1. - (-std::f32::consts::TAU * cutoff / 44100.).exp();
                let b = 1. - a;
                let reference = m.grime[1] == 0.;
                let level = if reference { 0.55 } else { m.grime[1].sqrt() };
                let pts: Vec<(f32, f32)> = (0..=80)
                    .map(|n| {
                        let x = n as f32 / 80.;
                        let hz = crate::post_fx::frequency_hz(x * 100.);
                        let denominator =
                            1. + b * b - 2. * b * (std::f32::consts::TAU * hz / 44100.).cos();
                        let magnitude = if m.noise_mode == 0 {
                            a * a / denominator
                        } else {
                            let ratio = (std::f32::consts::PI * hz / 44100.).tan()
                                / (std::f32::consts::PI * cutoff / 44100.).tan();
                            ratio / ((1. - ratio * ratio).powi(2) + ratio * ratio).sqrt()
                        };
                        (l + x * w, t + h - h * level * magnitude)
                    })
                    .collect();
                for pair in pts.windows(2).filter(|_| !reference) {
                    let (x, y) = pair[0];
                    p.rect(
                        Rect(
                            x as i32,
                            y as i32,
                            (pair[1].0 - x).ceil() as i32,
                            (t + h - y) as i32,
                        ),
                        crate::draw::MAIN_CURVE_FILL,
                    );
                }
                p.stroke_aa(
                    &pts,
                    if reference { 1. } else { 2. },
                    if reference {
                        INK3
                    } else {
                        crate::draw::MAIN_CURVE
                    },
                );
                let cx = l + m.grime[3] * w;
                p.stroke_aa(&[(cx, t - 2.), (cx, t + h)], 1., INK3);
                let label =
                    self.field_text(self.setting_index("post_noise_tone"), m.grime[3] * 100.);
                let x = (cx + 4.).min(l + w - p.width_in(Face::Condensed, &label, 13));
                p.text_in(Face::Condensed, x as i32, r.1 + 3, 13, &label, INK3);
            },
        );
    }

    fn grime_face(&mut self, p: &mut Painter, m: &Snapshot) {
        self.fx_face_header(p, m, 2);
        p.text_in(Face::Condensed, 432, 62, 16, "Noise filter", INK3);
        for (mode, label) in ["Low-pass", "Band-pass"].into_iter().enumerate() {
            let r = Rect(532 + mode as i32 * 128, 55, 124, 28);
            let active = m.noise_mode == mode;
            p.round_rect(r, 3, if active { BLUE_WASH } else { CAP });
            p.outline(r, 1, if active { INK2 } else { TRACK });
            let width = p.width_in(Face::Condensed, label, 16);
            p.text_in(
                Face::Condensed,
                r.0 + (r.2 - width as i32) / 2,
                61,
                16,
                label,
                if active { INK } else { INK3 },
            );
            self.rack_hit(r, Item::FxNoiseMode(mode));
            if m.focus == Some(Stop::NoiseMode(mode)) {
                brackets(p, r, VALUE_FOCUS);
            }
        }
        self.grime_picture(p, m, Rect(16, 98, 400, 196), true);
        self.noise_picture(p, m, Rect(16, 302, 400, 106));
        for k in 0..4 {
            let x = 520. + 160. * (k % 2) as f32;
            let y = 170. + 140. * (k / 2) as f32;
            self.fx_big(p, m, 2, k, x, y, 32., fx_label(m, 2, k, false));
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::panel_tests::Panel;
    use super::*;
    fn enter(view: usize) -> Panel {
        let mut p = Panel::new();
        for (n, physical) in crate::panel::RESONATE_FADERS.into_iter().enumerate() {
            let role = if n < 4 { 33 + n as i32 } else { physical };
            p.app.assignment_input().pot(physical, role, 100);
        }
        p.events(&[(13, 0), (5, 1), (7, 0)]);
        // Each face is a stop on the Modules bar; one press enters it.
        super::super::patch_menu::tests::focus(&mut p, caller(view));
        p.events(&[(7, 0)]);
        assert_eq!(p.app.fx_ui.view, view);
        p
    }
    fn caller(view: usize) -> Item {
        use super::super::patch_menu::Plug;
        Item::PluginTab(match view {
            1 => Plug::Breathe,
            2 => Plug::Bands,
            3 => Plug::Grime,
            4 => Plug::Space,
            _ => Plug::Fv1(6),
        })
    }
    #[test]
    fn numberz_programs_controls_gestures_and_return_preserve_the_instrument() {
        fn focus(p: &mut Panel, item: Item) {
            let items = p.app.page_items(FILTERS);
            let from = items
                .iter()
                .position(|i| *i == p.app.patch_active())
                .unwrap();
            let to = items.iter().position(|i| *i == item).unwrap();
            p.events(&[(5, (to as i32 - from as i32) as i8 as u8)]);
            assert_eq!(p.app.patch_active(), item);
        }
        let mut p = enter(5);
        p.app.appearance.brightness = 100;
        assert_eq!(p.app.get("post_numberz_enabled"), 0.);
        p.events(&[(7, 0)]);
        assert_eq!(p.app.get("post_numberz_enabled"), 1.);
        let native = p.app.patch().clone();
        p.app.shared.motion.set_depth(0, 0, 17.).unwrap();
        p.app.shared.motion.trigger_mask = 5;
        p.app.shared.motion.excite_masks = [3, 4];
        let motion = p.app.shared.motion.clone();
        let program_item = Item::Setting(p.app.setting_index(crate::numberz::PROGRAM));
        for n in 0..crate::numberz::PROGRAM_COUNT {
            focus(&mut p, program_item);
            let previous = p.app.get(crate::numberz::PROGRAM) as usize;
            // The picker: Select opens the banks on the current one; turn to
            // the program's bank, Select opens it, turn to the program.
            let (from, to) = (
                crate::numberz::bank_of(previous) as i32,
                crate::numberz::bank_of(n) as i32,
            );
            p.events(&[(7, 0), (5, (to - from) as i8 as u8), (7, 0)]);
            let range = crate::numberz::banks()[to as usize].1.clone();
            let start = if range.contains(&previous) {
                previous
            } else {
                range.start
            };
            p.events(&[(5, (n as i32 - start as i32) as i8 as u8)]);
            assert_eq!(
                p.app.get(crate::numberz::PROGRAM) as usize,
                previous,
                "browsing is silent"
            );
            assert_eq!(
                p.app
                    .choice_shown(p.app.setting_index(crate::numberz::PROGRAM))
                    .0,
                crate::numberz::program(n).name
            );
            p.events(&[(7, 0)]);
            assert_eq!(p.app.get(crate::numberz::PROGRAM) as usize, n);
            for (i, id) in crate::numberz::CONTROLS.into_iter().enumerate() {
                if i < 3 {
                    assert!(
                        (p.app.get(id) - crate::numberz::program(n).defaults[i] * 100.).abs()
                            < 0.0001
                    );
                }
                let item = Item::Setting(p.app.setting_index(id));
                focus(&mut p, item);
                let original = p.app.shared.clone();
                let delta = if p.app.get(id) > 90. { 249 } else { 7 };
                p.events(&[(7, 0), (5, delta)]);
                assert_ne!(p.app.shared, original, "{id} edits");
                p.events(&[(14, 0)]);
                assert_eq!(p.app.shared, original, "{id} cancels");
            }
            if let Some(gesture) = &crate::numberz::program(n).gesture {
                for (choice, value) in gesture.choices.iter().enumerate() {
                    focus(&mut p, Item::FxGesture(choice));
                    p.events(&[(7, 0)]);
                    assert_eq!(
                        p.app.get(crate::numberz::CONTROLS[gesture.pot]),
                        value.value * 100.
                    );
                }
            }
            assert_eq!(
                crate::resonator::Shared::recall(&p.app.shared.encode(), &Default::default())
                    .unwrap(),
                p.app.shared
            );
            assert_eq!(p.app.shared.motion, motion);
            assert_eq!(p.app.patch().values, native.values);
            let mut immediate = Painter::new().unwrap();
            immediate.bypass_aa_cache = true;
            p.app.render(&mut immediate);
            assert!(
                p.painter.save(Rect(0, 45, 800, 379)) == immediate.save(Rect(0, 45, 800, 379)),
                "NumberZ program {n}: cached labels and controls match a fresh frame"
            );
            if matches!(n, 0 | 34 | 39 | 40 | 47 | 48 | 49 | 52) {
                if let Some(root) = std::env::var_os("GR1_UI_TEST_NUMBERZ_DIR") {
                    p.painter
                        .png(&std::path::PathBuf::from(root).join(format!("numberz-{n:02}.png")))
                        .unwrap();
                }
            }
        }
        let saved = p.app.shared.clone();
        p.events(&[(14, 0)]);
        assert_eq!(
            p.app.patch_active(),
            caller(5),
            "Escape returns to its stop"
        );
        assert_eq!(p.app.shared, saved);
        if let Some(root) = std::env::var_os("GR1_UI_TEST_NUMBERZ_DIR") {
            p.painter
                .png(&std::path::PathBuf::from(root).join("numberz-rack.png"))
                .unwrap();
        }
        p.app.exit_to_waveform();
        p.events(&[]);
        assert_eq!(p.app.tab, 0);
        // Leaving Modules may name the changed chain; nothing that sounds moves.
        assert_eq!(p.app.shared.post, saved.post);
        assert_eq!(p.app.shared.graph, saved.graph);
        assert_eq!(p.app.shared.motion, saved.motion);
    }
    #[test]
    fn excite_buttons_edit_and_recall_each_channel_without_changing_other_routes() {
        fn focus(p: &mut Panel, item: Item) {
            let items = p.app.page_items(FILTERS);
            let from = items
                .iter()
                .position(|i| *i == p.app.patch_active())
                .unwrap();
            let to = items.iter().position(|i| *i == item).unwrap();
            p.events(&[(5, (to as i32 - from as i32) as i8 as u8)]);
            assert_eq!(p.app.patch_active(), item);
        }
        let mut p = enter(1);
        p.app.shared.motion.trigger_mask = 5;
        p.app.shared.motion.set_depth(0, 0, 12.).unwrap();
        let original = p.app.shared.clone();
        for channel in 0..2 {
            for lane in 0..3 {
                let item = Item::FxExcite(channel, lane);
                focus(&mut p, item);
                assert!(p.app.hits.iter().any(|h| h.a == Action::PatchItem(item)));
                p.events(&[(7, 0)]);
                assert_eq!(p.app.shared.motion.excite_masks[channel], 1 << lane);
                if channel == 0 && lane == 0 {
                    if let Some(path) = std::env::var_os("GR1_UI_TEST_EXCITE_PNG") {
                        p.painter.png(std::path::Path::new(&path)).unwrap();
                    }
                }

                assert_eq!(p.app.shared.motion.excite_masks[1 - channel], 0);
                assert_eq!(p.app.shared.motion.routes, original.motion.routes);
                assert_eq!(
                    p.app.shared.motion.trigger_mask,
                    original.motion.trigger_mask
                );
                assert_eq!(p.app.shared.post, original.post);
                assert_eq!(
                    crate::resonator::Shared::recall(&p.app.shared.encode(), &Default::default())
                        .unwrap(),
                    p.app.shared
                );
                p.events(&[(7, 0)]);
                assert_eq!(p.app.shared, original);
            }
        }
        focus(&mut p, Item::FxExcite(0, 2));
        p.events(&[(7, 0), (14, 0)]);
        assert_eq!(p.app.fx_ui.view, 1, "Escape returns to Breathe's stop");
        assert_eq!(
            p.app.patch_active(),
            Item::PluginTab(super::super::patch_menu::Plug::Breathe)
        );
        assert_eq!(p.app.shared.motion.excite_masks, [4, 0]);
        p.app.exit_to_waveform();
        p.events(&[]);
        assert_eq!(p.app.tab, 0);
        assert_eq!(p.app.shared.motion.excite_masks, [4, 0]);
    }
    #[test]
    fn panel_source_selection_crosses_tabs_and_patches_every_filter_without_base_changes() {
        use super::super::patch_menu::tests::{focus, modules, open};
        use super::super::patch_menu::Plug;
        let mut p = modules();
        open(&mut p, 5);
        focus(&mut p, Item::FxMode(0, 1));
        p.events(&[(7, 0), (14, 0)]);
        assert_eq!(p.app.patch_active(), Item::PluginTab(Plug::Breathe));
        open(&mut p, 3);
        focus(&mut p, Item::MotionSource(0));
        p.events(&[(7, 0), (14, 0)]);
        assert_eq!(p.app.motion_ui.armed, Some(0));
        assert_eq!(p.app.patch_active(), Item::PluginTab(Plug::Resonate(1)));
        // The armed source crosses the bar to every filter face.
        assert_eq!(p.app.motion_ui.armed, Some(0));
        let bases = p.app.shared.post.clone();
        let mut current = Plug::Breathe;
        for (n, id) in crate::post_fx::MOD_IDS.into_iter().enumerate() {
            let plug = if n >= 29 {
                Plug::Fv1(6)
            } else if n < 8 || n == 28 {
                Plug::Breathe
            } else if (17..27).contains(&n) {
                Plug::Bands
            } else if n < 11 || n == 27 {
                Plug::Grime
            } else {
                Plug::Space
            };
            focus(&mut p, Item::PluginTab(plug));
            p.events(&[(7, 0)]);
            let index = p.app.setting_index(id);
            focus(&mut p, Item::Setting(index));
            let original = p.app.shared.clone();
            p.events(&[(7, 0), (5, 3)]);
            let target = crate::motion::target_index(id).unwrap();
            assert_eq!(p.app.motion_depth(0, target), 3., "{id} depth changes");
            assert_eq!(p.app.shared.post, bases, "{id} base does not move");
            p.events(&[(14, 0)]);
            assert_eq!(p.app.shared, original, "{id} cancels exactly");
            p.events(&[(7, 0), (5, 2), (7, 0), (14, 0)]);
            assert_eq!(p.app.motion_depth(0, target), 2.);
            assert_eq!(p.app.patch_active(), Item::PluginTab(plug));
            assert_eq!(p.app.motion_ui.armed, Some(0));
            current = plug;
        }
        assert_eq!(
            p.app
                .shared
                .motion
                .routes
                .iter()
                .filter(|r| r.amount != 0.)
                .count(),
            crate::post_fx::MOD_IDS.len()
        );
        assert_eq!(
            crate::resonator::Shared::recall(&p.app.shared.encode(), &Default::default()).unwrap(),
            p.app.shared
        );
        assert_eq!(p.app.patch_active(), Item::PluginTab(current));
        p.events(&[(14, 0)]);
        assert_eq!(p.app.motion_ui.armed, None, "Escape on the bar clears it");
        assert_eq!(
            p.app.current_plug(),
            Some(Plug::Drift),
            "and returns to the output it was armed from"
        );
        p.events(&[(14, 0), (14, 0)]);
        assert!(p.app.patch_ui.on_strip);
        assert_eq!(p.app.shared.post, bases);
    }

    #[test]
    fn full_source_bank_edits_across_every_module_and_recalls_without_touching_bases() {
        use crate::app::panel_tests::Panel;
        let mut p = Panel::new();
        p.events(&[(13, 0), (5, 1), (7, 0)]);
        // Sources are armed on a module face.
        p.app.open_module_page(2);
        p.events(&[]);
        p.app.shared.post.set("post_streams_l_mode", 1.).unwrap();
        let sound = p.app.shared.sound;
        let post = p.app.shared.post.clone();
        let macros = p.app.patch().macros.clone();
        for source in 0..8 {
            p.app.motion_arm(source);
            for target in 0..crate::motion::TARGET_COUNT {
                let id = crate::motion::target_id(target).unwrap();
                let module = if target < 7 {
                    2
                } else {
                    let n = target - 7;
                    if n >= 29 {
                        8
                    } else if n < 8 || n == 28 {
                        5
                    } else if (17..27).contains(&n) {
                        6
                    } else if n < 11 || n == 27 {
                        7
                    } else {
                        9
                    }
                };
                p.app.open_module_page(module);
                p.events(&[]);
                let item = Item::Setting(p.app.setting_index(id));
                let items = p.app.page_items(p.app.patch_ui.page);
                let from = items
                    .iter()
                    .position(|i| *i == p.app.patch_active())
                    .unwrap();
                let to = items.iter().position(|i| *i == item).unwrap();
                p.events(&[
                    (5, (to as i32 - from as i32) as i8 as u8),
                    (7, 0),
                    (5, 1),
                    (7, 0),
                ]);
                assert_eq!(p.app.motion_depth(source, target), 1., "{source} -> {id}");
                assert_eq!(p.app.shared.sound, sound);
                assert_eq!(p.app.shared.post, post);
                assert_eq!(p.app.patch().macros, macros);
            }
        }
        assert_eq!(
            p.app
                .shared
                .motion
                .routes
                .iter()
                .filter(|r| r.amount != 0.)
                .count(),
            320
        );
        // Cancel the final full-bank edit while MIDI updates another pair.
        let target = 25 + 7 * 8;
        let mut shared = p.app.shared.clone();
        shared.midi.push(crate::midi::Binding {
            channel: 2,
            cc: 20,
            target,
        });
        p.app.write_shared(shared);
        p.events(&[(7, 0), (5, 2)]);
        assert_eq!(p.app.motion_depth(7, 39), 3.);
        assert!(p.app.midi_input().capture(2, 20, 127));
        p.app.poll_resonator_midi();
        p.events(&[(14, 0)]);
        assert_eq!(p.app.motion_depth(7, 39), 1.);
        assert_eq!(p.app.shared.value(target), crate::midi::scaled(target, 127));
        assert_eq!(p.app.shared.sound, sound);
        assert_eq!(p.app.shared.post, post);
        p.app.shift = true;
        p.events(&[(14, 0)]);
        p.app.shift = false;
        assert_eq!(p.app.tab, 0);
        // Leaving Modules names the changed chain; what is saved is that.
        let expected = crate::device::tests::matrix_disk_roundtrip(&p.app.shared);
        assert!(p.app.motion_ui.armed.is_none());
        p.events(&[(35, 0), (2, 1), (2, 1)]);
        assert_eq!(p.app.performance_shared[0], expected);
        p.app.write_shared(Default::default());
        p.events(&[(1, 2), (1, 2), (1, 2)]);
        assert_eq!(p.app.tab, 0);
        assert!(!p.app.overlay_active());
        assert_eq!(p.app.shared, expected);
        assert_eq!(p.app.patch().macros, macros);
    }
    #[test]
    fn all_filter_destinations_patch_through_visible_controls_and_cancel_without_base_edits() {
        use crate::app::panel_tests::Panel;
        let mut p = Panel::new();
        p.events(&[(13, 0), (5, 129), (5, 1), (7, 0)]);
        // Sources are armed on a module face.
        p.app.open_module_page(2);
        p.events(&[]);
        p.app.shared.post.set("post_streams_l_mode", 1.).unwrap();
        p.app.shared.motion.trigger_mask = 5;
        p.app.motion_arm(0);
        for (n, id) in crate::post_fx::MOD_IDS.into_iter().enumerate() {
            let module = if n >= 29 {
                8
            } else if n < 8 || n == 28 {
                5
            } else if (17..27).contains(&n) {
                6
            } else if n < 11 || n == 27 {
                7
            } else {
                9
            };
            p.app.open_module_page(module);
            p.events(&[]);
            assert_eq!(p.app.motion_ui.armed, Some(0));
            let items = p.app.page_items(FILTERS);
            let item = Item::Setting(p.app.setting_index(id));
            let from = items
                .iter()
                .position(|i| *i == p.app.patch_active())
                .unwrap();
            let to = items.iter().position(|i| *i == item).unwrap();
            p.events(&[(5, (to as i32 - from as i32) as i8 as u8)]);
            assert_eq!(p.app.patch_active(), item);
            let original = p.app.shared.clone();
            p.events(&[(7, 0), (5, 3)]);
            let target = crate::motion::target_index(id).unwrap();
            assert_eq!(p.app.motion_depth(0, target), 3.);
            assert_eq!(p.app.shared.post, original.post, "{id} base must not move");
            assert!(
                p.app.modulation_arcs(id).iter().any(|r| r.2),
                "{id} exposes edited depth"
            );
            p.events(&[(14, 0)]);
            assert_eq!(p.app.shared, original, "{id} Escape restores the pair");
            p.events(&[(7, 0), (5, 2), (7, 0)]);
            assert_eq!(p.app.motion_depth(0, target), 2.);
            assert_eq!(p.app.shared.post, original.post);
            assert_eq!(p.app.shared.motion.trigger_mask, 5);
        }
        assert_eq!(
            p.app
                .shared
                .motion
                .routes
                .iter()
                .filter(|r| r.amount != 0.)
                .count(),
            crate::post_fx::MOD_IDS.len()
        );
        let encoded = p.app.shared.encode();
        assert_eq!(
            crate::resonator::Shared::recall(&encoded, &Default::default()).unwrap(),
            p.app.shared
        );
    }
    #[test]
    fn faces_open_on_power_and_escape_returns_to_their_actual_rack_caller() {
        for view in 1..=5 {
            let mut p = enter(view);
            let shared = p.app.shared.clone();
            assert_eq!(p.app.patch_active(), p.app.fx_items()[0]);
            p.events(&[(14, 0)]);
            assert_eq!(
                p.app.patch_active(),
                caller(view),
                "Escape returns to its stop"
            );
            p.events(&[(7, 0)]);
            assert_eq!(p.app.fx_ui.view, view);
            assert_eq!(p.app.shared, shared);
            p.app.exit_to_waveform();
            p.events(&[]);
            assert_eq!(p.app.tab, 0);
            assert!(p.app.rack_ui.input.bindings.iter().all(Option::is_none));
        }
    }
    #[test]
    fn mode_buttons_commit_on_one_select_in_visible_order() {
        let mut p = enter(1);
        let original = p.app.shared.clone();
        // On, Chain and Link precede the left modes.
        for (turn, channel, mode) in [(4, 0, 1), (1, 0, 2), (10, 1, 2), (255, 1, 1), (255, 1, 0)] {
            p.events(&[(5, turn)]);
            assert_eq!(p.app.patch_active(), Item::FxMode(channel, mode));
            p.events(&[(7, 0)]);
            assert_eq!(p.app.get(MODES_IDS[channel]), mode as f32);
            assert!(p.app.patch_ui.choice.is_none());
        }
        let mut expected = original;
        expected.post.set(MODES_IDS[0], 2.).unwrap();
        assert_eq!(p.app.shared, expected);
        p.events(&[(14, 0)]);
        assert_eq!(p.app.fx_ui.view, 1, "Escape returns to Breathe's stop");
        assert_eq!(p.app.shared, expected, "direct choices are kept on return");
    }
    #[test]
    fn grime_filter_buttons_follow_power_and_keep_mode_on_escape() {
        let mut p = enter(3);
        let original = p.app.shared.clone();
        // On, Chain, then the two filter buttons.
        p.events(&[(5, 3)]);
        assert_eq!(p.app.patch_active(), Item::FxNoiseMode(1));
        assert_eq!(
            p.app.shared, original,
            "browsing does not change the filter"
        );
        p.events(&[(7, 0)]);
        let mut expected = original;
        expected.post.set("post_noise_filter", 1.).unwrap();
        assert_eq!(p.app.shared, expected);
        assert!(
            p.app.patch_ui.choice.is_none(),
            "one press chooses the mode"
        );
        p.events(&[(5, 1)]);
        assert_eq!(
            p.app.patch_active(),
            Item::Setting(p.app.setting_index("post_drive"))
        );
        p.events(&[(5, 255), (5, 255), (7, 0)]);
        assert_eq!(p.app.get("post_noise_filter"), 0.);
        p.events(&[(5, 1), (7, 0), (14, 0)]);
        assert_eq!(p.app.fx_ui.view, 3, "Escape returns to Grime's stop");
        assert_eq!(p.app.shared, expected);
        assert_eq!(
            crate::resonator::Shared::recall(&expected.encode(), &Default::default()).unwrap(),
            expected
        );
    }
    #[test]
    fn linked_mode_buttons_keep_separate_timing_controls_and_sensitivity_cancels() {
        let mut p = enter(1);
        let native = p.app.patch().clone();
        let gain = Item::Setting(p.app.setting_index("post_streams_excite"));
        assert!(!p.app.page_items(FILTERS).contains(&gain));
        assert_eq!(
            p.app.fx_bindings().len(),
            6,
            "Comp has no unused Curve control"
        );
        p.events(&[(5, 2), (7, 0)]);
        assert_eq!(p.app.get("post_streams_link"), 1.);
        for (steps, mode) in [(2, 1.), (11, 2.)] {
            p.events(&[(5, steps), (7, 0)]);
            assert_eq!(p.app.get("post_streams_l_mode"), mode);
            assert_eq!(p.app.get("post_streams_r_mode"), mode);
            assert!(p.app.patch_ui.choice.is_none());
        }
        // Right Shape is Release in linked mode; changing it leaves the
        // separate left Attack and all native granular controls untouched.
        let left = p.painter.save(Rect(24, 284, 368, 124));
        let right = p.painter.save(Rect(416, 284, 368, 124));
        p.events(&[(5, 1), (7, 0), (5, 13), (7, 0)]);
        assert_ne!(
            p.painter.save(Rect(24, 284, 368, 124)),
            left,
            "shared release updates L timing graphic"
        );
        assert_ne!(
            p.painter.save(Rect(416, 284, 368, 124)),
            right,
            "shared release updates R timing graphic"
        );
        assert_eq!(p.app.get("post_streams_l_shape"), 50.);
        assert_eq!(p.app.get("post_streams_r_shape"), 63.);
        let items = p.app.page_items(FILTERS);
        let from = items
            .iter()
            .position(|i| *i == p.app.patch_active())
            .unwrap();
        let target = Item::Setting(p.app.setting_index("post_streams_excite"));
        let to = items.iter().position(|i| *i == target).unwrap();
        p.events(&[(5, (to as i32 - from as i32) as i8 as u8), (7, 0), (5, 6)]);
        assert_eq!(p.app.get("post_streams_excite"), 30.);
        p.events(&[(14, 0)]);
        assert_eq!(p.app.get("post_streams_excite"), 24.);
        assert_eq!(p.app.fx_bindings().len(), 7);
        let curve = crate::panel::RESONATE_FADERS[6];
        assert_eq!(
            p.app
                .assignment_input()
                .pot(curve, curve, crate::panel::native_fader_raw(1.)),
            None
        );
        p.app.poll_assignment();
        p.events(&[]);
        assert_eq!(
            p.app.get("post_streams_excite"),
            36.,
            "first Curve movement takes over"
        );
        assert_eq!(p.app.patch().values, native.values);
        assert_eq!(p.app.patch().params, native.params);
    }
    #[test]
    fn encoder_reaches_and_edits_grimes_noise_cutoff_last() {
        let mut p = enter(3);
        p.events(&[(5, 30)]);
        let i = p.app.setting_index("post_noise_tone");
        assert_eq!(p.app.patch_active(), Item::Setting(i));
        let original = p.app.shared.clone();
        p.events(&[(7, 0), (5, 3)]);
        assert_eq!(p.app.get("post_noise_tone"), 83.);
        p.events(&[(14, 0)]);
        assert_eq!(p.app.shared, original);
        p.events(&[(7, 0), (5, 3), (7, 0), (5, 1)]);
        assert_eq!(p.app.get("post_noise_tone"), 83.);
        assert_eq!(
            p.app.patch_active(),
            Item::Setting(i),
            "Grime's cutoff ends its face"
        );
    }
    #[test]
    fn every_face_slider_takes_over_on_first_movement_and_preserves_native_controls() {
        use crate::panel::{native_fader_raw, RESONATE_FADERS};
        for view in 1..=5 {
            let mut p = enter(view);
            let native = p.app.patch().values.clone();
            let params = p.app.patch().params;
            let bindings = p.app.fx_bindings();
            for (n, id) in bindings.into_iter().enumerate() {
                if id.is_empty() {
                    continue;
                }
                let original = p.app.shared.clone();
                let i = p.app.setting_index(id);
                let Kind::Number { min, max, .. } = p.app.catalog[i].kind else {
                    panic!("slider must be numeric")
                };
                let value = p.app.get(id);
                let goal = native_fader_raw((value - min) / (max - min));
                let physical = RESONATE_FADERS[n];
                let role = if n < 4 { 33 + n as i32 } else { physical };
                let next = if goal > 512 { 200 } else { 800 };
                assert_eq!(p.app.assignment_input().pot(physical, role, next), None);
                p.app.poll_assignment();
                p.events(&[]);
                assert_ne!(p.app.get(id), value, "edit {id}");
                let mut expected = original;
                expected.post.set(id, p.app.get(id)).unwrap();
                assert_eq!(p.app.shared, expected, "only {id}");
                assert_eq!(p.app.patch().values, native);
                assert_eq!(p.app.patch().params, params);
            }
            let saved = p.app.shared.encode();
            let recalled = crate::resonator::Shared::recall(&saved, &Default::default()).unwrap();
            assert_eq!(recalled, p.app.shared, "face{view} saved bank");
            p.app.exit_to_waveform();
            p.events(&[]);
            assert!(p.app.rack_ui.input.bindings.iter().all(Option::is_none));
        }
    }
    #[test]
    fn space_uses_the_physical_three_slider_group_for_delay_and_ads_for_reverb() {
        let mut p = enter(4);
        for (physical, role, id) in [
            (5, 5, "post_delay_time"),
            (6, 6, "post_delay_feedback"),
            (4, 4, "post_delay_mix"),
            (2, 33, "post_reverb_time"),
            (1, 34, "post_reverb_damping"),
            (0, 35, "post_reverb_mix"),
        ] {
            let before = p.app.shared.clone();
            let index = p.app.setting_index(id);
            let Kind::Number { max, .. } = p.app.catalog[index].kind else {
                unreachable!()
            };
            assert_eq!(p.app.assignment_input().pot(physical, role, 6), None);
            p.app.poll_assignment();
            p.events(&[]);
            let mut expected = before;
            expected.post.set(id, max).unwrap();
            assert_eq!(
                p.app.shared, expected,
                "physical slider {physical} edits only {id}"
            );
        }
        assert!(
            p.app.rack_ui.input.bindings[3].is_none(),
            "R has no effect binding"
        );
    }

    #[test]
    #[ignore = "requires the current public DSP library; run compiled tests serially"]
    fn compiled_excite_only_preview_keeps_scatter_live_without_resonate_or_cv_routes() {
        let library = std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap();
        let mut p = enter(1);
        p.app.shared.sound.set("rings_enabled", 0.).unwrap();
        p.app
            .shared
            .motion
            .set("motion_marbles_enabled", 1.)
            .unwrap();
        p.app.motion_ui.preview = Some(crate::motion::Preview::load(Path::new(&library)).unwrap());
        for connected in [false, true, false] {
            p.app
                .shared
                .motion
                .set_excite_trigger(0, 1, connected)
                .unwrap();
            std::thread::sleep(Duration::from_millis(2));
            p.app.motion_frame();
            assert_eq!(p.app.motion_ui.triggers[0] & 2 != 0, connected);
            p.events(&[]);
        }
        assert_eq!(p.app.shared.motion.excite_masks, [0; 2]);
    }
    #[test]
    #[ignore = "requires the current public DSP library; run compiled tests serially"]
    fn compiled_panel_effect_edits_change_actual_stereo_audio() {
        let path = std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap();
        let render = |shared: &crate::resonator::Shared| {
            let dsp = crate::resonator::Processor::load(Path::new(&path)).unwrap();
            crate::resonator::publish_shared(
                shared.sound,
                [0.; 7],
                shared.motion.raw([0.; 12]),
                shared.post.raw(),
            );
            let mut out = Vec::with_capacity(44100 * 6);
            let mut input = [0f32; 256];
            for block in 0..1040 {
                for n in 0..128 {
                    let t = (block * 128 + n) as f32;
                    input[n * 2] = 12000. * (t * 0.071).sin();
                    input[n * 2 + 1] = 7000. * (t * 0.113).sin();
                }
                let ptr = unsafe { dsp.input(128, input.as_ptr()) };
                let pair = unsafe { std::slice::from_raw_parts(ptr, 256) };
                assert!(pair.iter().all(|v| v.is_finite()));
                if block > 300 {
                    out.extend_from_slice(pair);
                }
            }
            out
        };
        for mode in [1., 2.] {
            let mut shared = crate::resonator::Shared::default();
            shared.post.set("post_streams_enabled", 1.).unwrap();
            shared.post.set("post_streams_l_mode", mode).unwrap();
            shared.post.set("post_streams_r_mode", mode).unwrap();
            let audio = render(&shared);
            for side in 0..2 {
                let power = audio
                    .chunks_exact(2)
                    .map(|p| (p[side] / 32768.).powi(2) as f64)
                    .sum::<f64>()
                    / (audio.len() / 2) as f64;
                assert!(
                    power.sqrt() > 0.002,
                    "mode{mode} side{side} must pass audible self-excited audio"
                );
            }
        }
        let mut count = 0;
        for view in 1..=5 {
            for id in controls(view - 1) {
                let mut p = enter(view);
                for enabled in if view == 5 {
                    &ENABLED[5..6]
                } else if view == 4 {
                    &ENABLED[3..5]
                } else {
                    &ENABLED[view - 1..view]
                } {
                    let i = p.app.setting_index(enabled);
                    p.app.set(i, 1.);
                }
                let i = p.app.setting_index(id);
                let items = p.app.page_items(FILTERS);
                let from = items
                    .iter()
                    .position(|v| *v == p.app.patch_active())
                    .unwrap();
                let to = items.iter().position(|v| *v == Item::Setting(i)).unwrap();
                p.events(&[(5, (to as i8 - from as i8) as u8)]);
                if *id == "post_noise_tone" {
                    let noise = p.app.setting_index("post_noise");
                    p.app.set(noise, 60.);
                }
                let before = p.app.shared.clone();
                let value = p.app.get(id);
                let (_, max, step) = crate::post_fx::range(
                    crate::post_fx::IDS.iter().position(|v| v == id).unwrap(),
                );
                p.events(&[
                    (7, 0),
                    (5, if value + 10. * step <= max { 10 } else { 246 }),
                    (7, 0),
                ]);
                assert_ne!(p.app.get(id), value, "panel edit {id}");
                let a = render(&before);
                let b = render(&p.app.shared);
                assert!(
                    a.iter().zip(&b).any(|(a, b)| (a - b).abs() > 0.01),
                    "{id} changes actual effect audio"
                );
                count += 1;
            }
        }
        assert_eq!(count, 32);
        crate::resonator::publish(Default::default(), [0.; 7]);
    }

    /// Choose a program through the picker from the focused program row:
    /// Select, turn to its bank, Select, turn to it, Select.
    pub(in crate::app) fn pick_program(p: &mut Panel, program: usize) {
        let previous = p.app.get(crate::numberz::PROGRAM) as usize;
        let (from, to) = (
            crate::numberz::bank_of(previous) as i32,
            crate::numberz::bank_of(program) as i32,
        );
        p.events(&[(7, 0), (5, (to - from) as i8 as u8), (7, 0)]);
        let range = crate::numberz::banks()[to as usize].1.clone();
        let start = if range.contains(&previous) {
            previous
        } else {
            range.start
        };
        p.events(&[(5, (program as i32 - start as i32) as i8 as u8), (7, 0)]);
    }
    #[test]
    fn program_picker_filters_by_bank_and_escape_steps_back_then_restores() {
        let mut p = enter(5);
        p.events(&[(7, 0)]);
        let program = p.app.setting_index(crate::numberz::PROGRAM);
        let items = p.app.page_items(FILTERS);
        let from = items
            .iter()
            .position(|i| *i == p.app.patch_active())
            .unwrap();
        let to = items
            .iter()
            .position(|i| *i == Item::Setting(program))
            .unwrap();
        p.events(&[(5, (to as i32 - from as i32) as i8 as u8)]);
        let original = p.app.get(crate::numberz::PROGRAM) as usize;
        let banks = crate::numberz::banks();
        assert_eq!(banks.len(), 7, "seven banks");
        p.events(&[(7, 0)]);
        assert_eq!(
            p.app.patch_ui.program_bank,
            Some((crate::numberz::bank_of(original), false)),
            "Select opens the banks on the current one"
        );
        let shot = |p: &mut Panel, name: &str| {
            if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
                for theme in [
                    crate::appearance::Theme::Dark,
                    crate::appearance::Theme::SlateMono,
                    crate::appearance::Theme::Panel,
                ] {
                    p.app.appearance.theme = theme;
                    p.app.render(&mut p.painter);
                    p.painter
                        .png(
                            &std::path::PathBuf::from(&dir)
                                .join(format!("{name}-{}.png", theme.name())),
                        )
                        .unwrap();
                }
                p.app.appearance.theme = crate::appearance::Theme::Dark;
                p.app.render(&mut p.painter);
            }
        };
        shot(&mut p, "picker-banks");
        // Turning moves between banks only; the staged program is unchanged.
        p.events(&[(5, 2)]);
        let bank = crate::numberz::bank_of(original) + 2;
        assert_eq!(p.app.patch_ui.program_bank, Some((bank, false)));
        assert_eq!(p.app.patch_ui.choice, Some((program, original as f32)));
        // Select opens the bank on its first program; turning stays inside.
        p.events(&[(7, 0)]);
        let range = banks[bank].1.clone();
        assert_eq!(p.app.patch_ui.choice, Some((program, range.start as f32)));
        p.events(&[(5, 3)]);
        shot(&mut p, "picker-programs");
        p.events(&[(5, 100)]);
        assert_eq!(
            p.app.patch_ui.choice,
            Some((program, (range.end - 1) as f32)),
            "turning stops at the bank's last program"
        );
        assert_eq!(
            p.app.get(crate::numberz::PROGRAM) as usize,
            original,
            "silent"
        );
        // Escape returns to the banks, then closes and restores.
        p.events(&[(14, 0)]);
        assert_eq!(p.app.patch_ui.program_bank, Some((bank, false)));
        p.events(&[(14, 0)]);
        assert_eq!(p.app.patch_ui.program_bank, None);
        assert!(p.app.patch_ui.choice.is_none());
        assert_eq!(p.app.get(crate::numberz::PROGRAM) as usize, original);
        // Select, bank, Select, program, Select keeps it.
        p.events(&[(7, 0), (5, 2), (7, 0), (5, 1), (7, 0)]);
        assert_eq!(p.app.get(crate::numberz::PROGRAM) as usize, range.start + 1);
        assert_eq!(p.app.patch_ui.program_bank, None);
    }
}
