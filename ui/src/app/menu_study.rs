//! Opt-in design storyboard. Production Painter, components and module faces
//! over disposable App/Graph state; no device, audio, preferences or
//! saved-performance writes. Values come from that state; pictures are
//! configured illustrations of settings, never live signal.
use super::rack::{
    brackets, center, compact_knob_focus, control_caption, glyph, knob, led, legend, model_icon,
    plate, plug, Knob,
};
use super::{patch_root::Item, *};
use crate::audio_graph::Graph;

const OUTPUT: u32 = 1000;
const NONE: u32 = u32::MAX;
/// Physical fader order on the panel: Sides, Tilt, Curve, then A, D, S, R.
const FADER_X: [i32; 7] = [0, 10, 20, 36, 46, 56, 66];
/// Program labels carry range notes for the face, e.g. "Feedback (max 0.75)".
fn short(label: &str) -> &str {
    label.split(" (").next().unwrap_or(label)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Resonate,
    Drift,
    Scatter,
    Breathe,
    Bands,
    Grime,
    Fv1,
    Space,
    Envelope,
}
/// Every detail destination, in Rack reading order: name, kind, graph node
/// and the Rack page that carries its overview.
const PLUGINS: [(&str, Kind, u32, usize); 11] = [
    ("Resonate 1", Kind::Resonate, 1, 0),
    ("Drift", Kind::Drift, NONE, 0),
    ("Scatter", Kind::Scatter, NONE, 0),
    ("Breathe", Kind::Breathe, 3, 1),
    ("Bands", Kind::Bands, 4, 1),
    ("Grime", Kind::Grime, 5, 1),
    ("FX 1", Kind::Fv1, 6, 2),
    ("FX 2", Kind::Fv1, 9, 2),
    ("Space", Kind::Space, 7, 2),
    ("Resonate 2", Kind::Resonate, 2, 3),
    ("Envelope", Kind::Envelope, NONE, 3),
];
const PAGES: usize = 4;

fn node_name(id: u32) -> String {
    match id {
        0 => "Grains".into(),
        OUTPUT => "Output".into(),
        1 => "Resonate 1".into(),
        2 => "Resonate 2".into(),
        3 => "Breathe".into(),
        4 => "Bands".into(),
        5 => "Grime".into(),
        6 => "FX 1".into(),
        7 => "Delay".into(),
        8 => "Reverb".into(),
        n => format!("FX {}", n - 7),
    }
}
/// Connected neighbours of a node set, from the saved routes the Rack reads.
fn links(g: &Graph, nodes: &[u32]) -> (Vec<String>, Vec<String>) {
    let mut from = vec![];
    let mut to = vec![];
    for r in &g.routes {
        let (s, d) = (
            r.source.node,
            if r.destination.node == 0 {
                OUTPUT
            } else {
                r.destination.node
            },
        );
        if nodes.contains(&d) && !nodes.contains(&s) && !from.contains(&node_name(s)) {
            from.push(node_name(s));
        }
        if nodes.contains(&s) && !nodes.contains(&d) && !to.contains(&node_name(d)) {
            to.push(node_name(d));
        }
    }
    (from, to)
}
fn summary(names: &[String]) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        n => format!("{} +{}", names[0], n - 1),
    }
}

fn plugin_glyph(p: &mut Painter, x: f32, y: f32, kind: Kind, color: Color) {
    match kind {
        Kind::Resonate => glyph(p, x, y, 2, color),
        Kind::Drift => glyph(p, x, y, 0, color),
        Kind::Scatter => glyph(p, x, y, 1, color),
        Kind::Breathe => {
            p.stroke_aa(
                &[(x, y + 16.), (x + 9., y + 7.), (x + 18., y + 4.)],
                1.8,
                color,
            );
            p.stroke_aa(&[(x, y + 18.), (x + 18., y + 18.)], 1.2, color.mix(0.6));
        }
        Kind::Bands => {
            let pts: Vec<_> = (0..=36)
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
        Kind::Grime => {
            let pts: Vec<_> = (0..=30)
                .map(|n| {
                    let t = n as f32 / 30.;
                    let s = (t * std::f32::consts::TAU).sin() * 3.;
                    (x + t * 20., y + 9. - 8. * s / (1. + s.abs()))
                })
                .collect();
            p.stroke_aa(&pts, 1.8, color);
        }
        Kind::Space => {
            for (n, r) in [3.2f32, 2.5, 1.8].iter().enumerate() {
                p.disc_aa(
                    x + 3. + 7. * n as f32,
                    y + 10.,
                    *r,
                    color.mix(1. - 0.25 * n as f32),
                );
            }
        }
        Kind::Fv1 => {
            // A DSP chip: body and pins.
            p.round_rect(Rect(x as i32 + 4, y as i32 + 2, 11, 16), 2, color.mix(0.25));
            p.outline(Rect(x as i32 + 4, y as i32 + 2, 11, 16), 1, color);
            for k in 0..3 {
                let yy = y + 5.5 + 4.5 * k as f32;
                p.stroke_aa(&[(x, yy), (x + 3.5, yy)], 1.4, color);
                p.stroke_aa(&[(x + 15.5, yy), (x + 19., yy)], 1.4, color);
            }
        }
        Kind::Envelope => p.stroke_aa(
            &[
                (x, y + 17.),
                (x + 4., y + 3.),
                (x + 9., y + 10.),
                (x + 14., y + 14.),
                (x + 19., y + 16.),
            ],
            1.8,
            color,
        ),
    }
}
// ---------------------------------------------------------------- top bar

struct Bar {
    /// Routing 0, Rack 1, Select 2, Capture 3.
    active: Option<usize>,
    /// The caller a detail face returns to; drawn as a quiet underline.
    origin: Option<usize>,
    page: usize,
    /// Fader owner on Rack pages: its name and assigned physical faders.
    owner: Option<(&'static str, [bool; 7])>,
}
fn nav(p: &mut Painter, bar: Bar) {
    p.rect(Rect(0, 0, 800, 46), BACKGROUND);
    legend(p, 16, 12, "Menu");
    let mut x = 96;
    for (i, name) in ["Routing", "Rack", "Select"].into_iter().enumerate() {
        let w = p.width_in(Face::Bold, name, 18).ceil() as i32;
        let on = bar.active == Some(i);
        let back = bar.origin == Some(i);
        p.text_in(
            Face::Bold,
            x,
            11,
            18,
            name,
            if on {
                INK
            } else if back {
                INK2
            } else {
                INK3
            },
        );
        let mut span = w;
        if i == 1 {
            // One pip per Rack page; turning on the bar steps through them.
            for n in 0..PAGES {
                let cx = (x + w + 12 + n as i32 * 11) as f32;
                if n == bar.page {
                    p.disc_aa(cx, 22., 3.2, if on { INK } else { INK2 });
                } else {
                    p.circle(cx, 22., 3., 1.2, OUTLINE);
                }
            }
            span = w + 12 + PAGES as i32 * 11 - 4;
        }
        if on || back {
            p.rect(Rect(x, 39, span, 3), if on { BLUE } else { OUTLINE });
        }
        x += span + 34;
    }
    let capture = p.width_in(Face::Bold, "Capture", 18).ceil() as i32;
    p.text_right(
        Face::Bold,
        784,
        11,
        18,
        "Capture",
        if bar.active == Some(3) { INK } else { INK3 },
    );
    if bar.active == Some(3) {
        p.rect(Rect(784 - capture, 39, capture, 3), BLUE);
    }
    if let Some((name, assigned)) = bar.owner {
        // Fader mirror: the panel's 3 + 4 groups, lit where this plugin owns
        // the fader. Captions on its plate name each assignment.
        let right = 784 - capture - 30;
        let w = p.width_in(Face::Condensed, name, 16).ceil() as i32;
        p.text_right(Face::Condensed, right, 13, 16, name, INK2);
        let left = right - w - 12 - FADER_X[6];
        for (n, dx) in FADER_X.into_iter().enumerate() {
            let fx = (left + dx) as f32;
            if assigned[n] {
                p.stroke_aa(&[(fx, 12.), (fx, 32.)], 2., CONTROL_LABEL);
                p.round_rect(Rect(left + dx - 3, 19, 7, 5), 1, INK2);
            } else {
                p.stroke_aa(&[(fx, 12.), (fx, 32.)], 2., GROOVE);
            }
        }
    }
    p.rect(Rect(0, 45, 800, 1), RULE);
}
fn blank(p: &mut Painter, a: &mut App) {
    // Reuse the actual waveform/status footer; the proposed page is drawn above.
    a.open_module_page(11);
    a.render(p);
    p.rect(Rect(0, 0, 800, 422), BACKGROUND);
}

// ------------------------------------------------------------ Rack plates

fn setting_fraction(a: &App, id: &str, value: f32) -> f32 {
    a.range_fraction(LiveTarget::Setting(a.setting_index(id)), value)
}
fn plate_header(
    p: &mut Painter,
    r: Rect,
    name: &str,
    kind: Kind,
    state: &str,
    on: bool,
    focused: bool,
) {
    plate(p, r, "", None);
    let w = p.width_in(Face::Bold, name, 17).ceil() as i32;
    let b = Rect(r.0 + 6, 54, w + 52, 32);
    p.outline(b, 1, CAP_EDGE);
    plugin_glyph(p, (r.0 + 16) as f32, 59., kind, INK2);
    p.text_in(Face::Bold, r.0 + 42, 59, 17, name, INK);
    let arrow = (r.0 + 48 + w) as f32;
    p.stroke_aa(&[(arrow, 65.), (arrow + 4., 69.), (arrow, 73.)], 1.4, INK2);
    if focused {
        brackets(p, b, VALUE_FOCUS);
    }
    let right = r.0 + r.2 - 14;
    let sw = p.width_in(Face::Condensed, state, 14).ceil() as i32;
    led(
        p,
        (right - sw - 10) as f32,
        70.,
        if on { 1. } else { 0. },
        BLUE,
        3.5,
    );
    p.text_right(
        Face::Condensed,
        right,
        61,
        14,
        state,
        if on { INK2 } else { INK3 },
    );
}
fn compact(
    p: &mut Painter,
    x: f32,
    y: f32,
    fraction: f32,
    label: &str,
    hint: Option<&str>,
    focused: bool,
) {
    knob(
        p,
        Knob {
            caption_width: 0.,
            x,
            y,
            r: 13.,
            base: fraction,
            live: None,
            zero: None,
            label: "",
            value: "",
            unit: "",
            value_color: INK,
            arcs: vec![],
            focus: None,
            legend: "",
        },
    );
    control_caption(
        p,
        x,
        y + 16.,
        14,
        label,
        hint,
        if focused { VALUE_FOCUS } else { CONTROL_LABEL },
    );
    if focused {
        brackets(p, compact_knob_focus(x, y, 13.), VALUE_FOCUS);
    }
}
/// The production overview's audio row: In/Out jack pairs. Plugs and the
/// named neighbour show the saved route; an empty row says so.
fn jack_row(p: &mut Painter, r: Rect, from: &[String], to: &[String]) {
    let x_in = (r.0 + 26) as f32;
    let x_out = (r.0 + r.2 - 56) as f32;
    let in_label = if from.is_empty() {
        "In".to_string()
    } else {
        format!("From {}", summary(from))
    };
    let out_label = if to.is_empty() {
        "Out".to_string()
    } else {
        format!("To {}", summary(to))
    };
    p.text_in(Face::Condensed, x_in as i32 - 9, 342, 13, &in_label, INK3);
    p.text_right(
        Face::Condensed,
        x_out as i32 + 39,
        342,
        13,
        &out_label,
        INK3,
    );
    for (x, connected) in [(x_in, !from.is_empty()), (x_out, !to.is_empty())] {
        for (n, side) in ["L", "R"].iter().enumerate() {
            let xx = x + 30. * n as f32;
            let w = p.width_in(Face::Condensed, side, 13);
            p.text_in(
                Face::Condensed,
                (xx - w / 2.) as i32,
                358,
                13,
                side,
                CONTROL_LABEL,
            );
            p.disc_aa(xx, 384., 8.5, CAP);
            p.circle(xx, 384., 8.5, 1.6, JACK);
            p.disc_aa(xx, 384., 3.6, BACKGROUND);
            if connected {
                plug(p, (xx, 384.), AUDIO_CABLE);
            }
        }
    }
    if from.is_empty() && to.is_empty() {
        let w = p.width_in(Face::Condensed, "Not connected", 14);
        p.text_in(
            Face::Condensed,
            r.0 + (r.2 - w as i32) / 2,
            396,
            14,
            "Not connected",
            INK3,
        );
    }
}
fn well(p: &mut Painter, r: Rect) {
    p.round_rect(r, 4, DEEP);
}
fn fv1_plate(p: &mut Painter, a: &App, r: Rect, node: u32, owner: bool, focus: Option<usize>) {
    let g = a.shared.graph.as_ref().unwrap();
    let bank = if node == 6 {
        &a.shared.post
    } else {
        &g.numberz.iter().find(|n| n.id == node).unwrap().bank
    };
    let index = bank.get(crate::numberz::PROGRAM).unwrap_or(0.) as usize;
    let program = crate::numberz::program(index);
    let on = bank.get("post_numberz_enabled").unwrap_or(0.) > 0.;
    plate_header(
        p,
        r,
        &node_name(node),
        Kind::Fv1,
        if on { "On" } else { "Off" },
        on,
        false,
    );
    // Program: the identity that distinguishes two instances.
    let w = Rect(r.0 + 12, 96, r.2 - 24, 62);
    well(p, w);
    p.fit_in(
        Face::Bold,
        w.0 + 12,
        w.1 + 8,
        18,
        w.2 - 24,
        &program.name,
        INK,
    );
    p.text_in(Face::Condensed, w.0 + 12, w.1 + 36, 14, &program.bank, BLUE);
    p.text_right(
        Face::Condensed,
        w.0 + w.2 - 12,
        w.1 + 36,
        14,
        &format!("{:02} / {}", index + 1, crate::numberz::PROGRAM_COUNT),
        INK3,
    );
    let labels = [
        short(&program.labels[0]),
        short(&program.labels[1]),
        short(&program.labels[2]),
        "Mix",
    ];
    for (k, label) in labels.into_iter().enumerate() {
        let id = crate::numberz::CONTROLS[k];
        let x = r.0 as f32 + r.2 as f32 * if k % 2 == 0 { 0.28 } else { 0.72 };
        let y = 206. + 72. * (k / 2) as f32;
        compact(
            p,
            x,
            y,
            setting_fraction(a, id, bank.get(id).unwrap_or(0.)),
            label,
            owner.then_some(["Sides", "Tilt", "Curve", "A"][k]),
            focus == Some(k),
        );
    }
    let (from, to) = links(g, &[node]);
    jack_row(p, r, &from, &to);
}
fn taps(p: &mut Painter, r: Rect, time: f32, feedback: f32, on: bool) {
    well(p, r);
    let color = if on { MAIN_CURVE } else { MODULE_OFF };
    let spacing = 9. + time.clamp(0., 1.) * (r.2 as f32 - 30.) / 3.;
    let mut x = r.0 as f32 + 12.;
    let mut level = 1.;
    while x < (r.0 + r.2 - 8) as f32 && level > 0.05 {
        let top = r.1 as f32 + 5. + (1. - level) * (r.3 as f32 - 10.);
        p.stroke_aa(&[(x, (r.1 + r.3 - 5) as f32), (x, top)], 2.2, color);
        x += spacing;
        level *= feedback.clamp(0.05, 0.95);
    }
}
fn decay(p: &mut Painter, r: Rect, length: f32, on: bool) {
    well(p, r);
    let k = 1.2 + (1. - length.clamp(0., 1.)) * 7.;
    let pts: Vec<_> = (0..=48)
        .map(|n| {
            let t = n as f32 / 48.;
            (
                r.0 as f32 + 8. + t * (r.2 as f32 - 16.),
                r.1 as f32 + 5. + (1. - (-t * k).exp()) * (r.3 as f32 - 10.),
            )
        })
        .collect();
    p.stroke_aa(&pts, 1.7, if on { MAIN_CURVE } else { MODULE_OFF });
}
fn space_plate(p: &mut Painter, a: &App, r: Rect) {
    let delay_on = a.get("post_delay_enabled") > 0.;
    let reverb_on = a.get("post_reverb_enabled") > 0.;
    let any = delay_on || reverb_on;
    plate_header(
        p,
        r,
        "Space",
        Kind::Space,
        if any { "On" } else { "Off" },
        any,
        false,
    );
    let f = |id: &str| setting_fraction(a, id, a.get(id));
    for (n, (title, on, ids, labels)) in [
        (
            "Delay",
            delay_on,
            ["post_delay_time", "post_delay_feedback", "post_delay_mix"],
            ["Time", "Feedback", "Mix"],
        ),
        (
            "Reverb",
            reverb_on,
            ["post_reverb_time", "post_reverb_damping", "post_reverb_mix"],
            ["Time", "Damping", "Mix"],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 94 + n as i32 * 116;
        led(
            p,
            (r.0 + 20) as f32,
            (y + 9) as f32,
            if on { 1. } else { 0. },
            BLUE,
            3.,
        );
        p.text_in(
            Face::Condensed,
            r.0 + 30,
            y,
            15,
            title,
            if on { INK2 } else { INK3 },
        );
        let pic = Rect(r.0 + 12, y + 20, r.2 - 24, 32);
        if n == 0 {
            taps(p, pic, f(ids[0]), f(ids[1]), on);
        } else {
            decay(p, pic, f(ids[0]), on);
        }
        for k in 0..3 {
            compact(
                p,
                r.0 as f32 + r.2 as f32 * (0.2 + 0.3 * k as f32),
                (y + 78) as f32,
                f(ids[k]),
                labels[k],
                None,
                false,
            );
        }
    }
    let g = a.shared.graph.as_ref().unwrap();
    let (from, to) = links(g, &[7, 8]);
    jack_row(p, r, &from, &to);
}
fn resonate2_plate(p: &mut Painter, a: &App, r: Rect) {
    let g = a.shared.graph.as_ref().unwrap();
    let s = &g.second;
    let v = |id: &str| s.get(id).unwrap_or(0.);
    let on = v("rings_enabled") > 0.;
    let state = if !on {
        "Off"
    } else if v("rings_bypass") > 0. {
        "Bypass"
    } else {
        "On"
    };
    plate_header(p, r, "Resonate 2", Kind::Resonate, state, on, false);
    // Strings at rest: nothing excites an unconnected resonator.
    let pic = Rect(r.0 + 12, 96, 300, 70);
    well(p, pic);
    for n in 0..15 {
        let x = (pic.0 + 14 + n * 20) as f32;
        p.stroke_aa(
            &[(x, (pic.1 + 8) as f32), (x, (pic.1 + pic.3 - 8) as f32)],
            1.2,
            if on { TRACK } else { GROOVE },
        );
    }
    p.stroke_aa(
        &[
            ((pic.0 + 8) as f32, (pic.1 + pic.3 / 2) as f32),
            ((pic.0 + pic.2 - 8) as f32, (pic.1 + pic.3 / 2) as f32),
        ],
        1.,
        GROOVE,
    );
    let model = (v("rings_model") as usize).min(2);
    let voices = (v("rings_voices") as usize).min(2);
    for m in 0..3 {
        let c = Rect(pic.0 + pic.2 + 14 + m as i32 * 34, 98, 30, 24);
        p.round_rect(c, 3, if m == model { RAISED } else { CAP });
        p.outline(c, 1, if m == model { INK2 } else { CAP_EDGE });
        model_icon(
            p,
            (c.0 + 6) as f32,
            (c.1 + 3) as f32,
            m,
            if m == model { INK } else { INK3 },
        );
    }
    p.text_in(
        Face::Condensed,
        pic.0 + pic.2 + 14,
        126,
        13,
        ["Modal", "Sympathetic", "String"][model],
        CONTROL_LABEL,
    );
    for (m, n) in ["1", "2", "4"].into_iter().enumerate() {
        let c = Rect(pic.0 + pic.2 + 14 + m as i32 * 26, 146, 22, 18);
        p.round_rect(c, 2, if m == voices { RAISED } else { CAP });
        p.outline(c, 1, if m == voices { INK2 } else { CAP_EDGE });
        center(
            p,
            (c.0 + 11) as f32,
            (c.1 + 1) as f32,
            13,
            n,
            if m == voices { INK } else { INK3 },
        );
    }
    let f = |id: &str| setting_fraction(a, id, v(id));
    for (k, (id, label)) in [
        ("rings_note", "Pitch"),
        ("rings_mix", "Mix"),
        ("rings_width", "Width"),
    ]
    .into_iter()
    .enumerate()
    {
        compact(
            p,
            (r.0 + 120 + k as i32 * 106) as f32,
            206.,
            f(id),
            label,
            None,
            false,
        );
    }
    for (k, (id, label)) in [
        ("rings_structure", "Structure"),
        ("rings_brightness", "Brightness"),
        ("rings_damping", "Damping"),
        ("rings_position", "Position"),
    ]
    .into_iter()
    .enumerate()
    {
        compact(
            p,
            (r.0 + 67 + k as i32 * 106) as f32,
            278.,
            f(id),
            label,
            None,
            false,
        );
    }
    let (from, to) = links(g, &[2]);
    jack_row(p, r, &from, &to);
}
fn log_fraction(v: f32, lo: f32, hi: f32) -> f32 {
    ((v.max(lo) / lo).ln() / (hi / lo).ln()).clamp(0., 1.)
}
fn envelope_plate(p: &mut Painter, a: &App, r: Rect, owner: bool, focus: Option<usize>) {
    let e = &a.shared.motion.envelope;
    let on = e.enabled;
    plate_header(
        p,
        r,
        "Envelope",
        Kind::Envelope,
        if on { "On" } else { "Off" },
        on,
        false,
    );
    p.text_in(Face::Condensed, r.0 + 16, 96, 14, "Source", CONTROL_LABEL);
    p.fit_in(
        Face::Condensed,
        r.0 + 70,
        94,
        16,
        r.2 - 86,
        &a.envelope_tap_name(e.tap),
        INK2,
    );
    // Configured attack/release shape; not a level reading.
    let attack = log_fraction(e.attack, 0.1, 500.);
    let release = log_fraction(e.release, 1., 5000.);
    let pic = Rect(r.0 + 12, 120, r.2 - 24, 64);
    well(p, pic);
    let (x0, y0, w, h) = (
        pic.0 as f32 + 10.,
        (pic.1 + pic.3 - 8) as f32,
        pic.2 as f32 - 20.,
        pic.3 as f32 - 16.,
    );
    let peak = x0 + w * (0.04 + 0.3 * attack);
    let mut pts = vec![(x0, y0), (peak, y0 - h)];
    let tail = w - (peak - x0);
    for n in 1..=32 {
        let t = n as f32 / 32.;
        pts.push((
            peak + t * tail,
            y0 - h * (-t * (1.5 + 6. * (1. - release))).exp(),
        ));
    }
    p.stroke_aa(&pts, 1.7, if on { BLUE } else { MODULE_OFF });
    for (k, (label, fraction)) in [
        ("Attack", attack),
        ("Release", release),
        ("Sensitivity", (e.sensitivity + 36.) / 72.),
    ]
    .into_iter()
    .enumerate()
    {
        compact(
            p,
            r.0 as f32 + r.2 as f32 * (0.19 + 0.31 * k as f32),
            222.,
            fraction,
            label,
            owner.then_some(["Sides", "Tilt", "Curve"][k]),
            focus == Some(k),
        );
    }
    p.text_in(
        Face::Condensed,
        r.0 + 16,
        280,
        14,
        "Modulates",
        CONTROL_LABEL,
    );
    p.text_in(Face::Condensed, r.0 + 16, 300, 16, "No destinations", INK3);
}

// ----------------------------------------------------------- Rack pages

fn overview(p: &mut Painter, a: &mut App, page: usize, owner_fv: usize) {
    if page < 2 {
        a.open_module_page(page);
        if page == 1 {
            a.set_page_focus(Item::FxView(2));
        }
        a.render(p);
        if page == 1 {
            filters_matrix_overlay(p, a);
        }
        nav(
            p,
            Bar {
                active: Some(1),
                origin: None,
                page,
                owner: Some((if page == 0 { "Resonate 1" } else { "Bands" }, [true; 7])),
            },
        );
        return;
    }
    blank(p, a);
    if page == 2 {
        let owner = [6, 9][owner_fv];
        fv1_plate(
            p,
            a,
            Rect(16, 50, 252, 368),
            6,
            owner == 6,
            (owner == 6).then_some(0),
        );
        fv1_plate(
            p,
            a,
            Rect(276, 50, 252, 368),
            9,
            owner == 9,
            (owner == 9).then_some(0),
        );
        space_plate(p, a, Rect(536, 50, 248, 368));
        nav(
            p,
            Bar {
                active: Some(1),
                origin: None,
                page,
                owner: Some((
                    PLUGINS[6 + owner_fv].0,
                    [true, true, true, true, false, false, false],
                )),
            },
        );
    } else {
        resonate2_plate(p, a, Rect(16, 50, 452, 368));
        envelope_plate(p, a, Rect(476, 50, 308, 368), true, Some(0));
        nav(
            p,
            Bar {
                active: Some(1),
                origin: None,
                page,
                owner: Some(("Envelope", [true, true, true, false, false, false, false])),
            },
        );
    }
}
/// The retained Filters overview draws the fixed chain. While Matrix plays and
/// these modules are unconnected, show the saved state instead: empty jacks,
/// and no duplicate FV-1/Space launchers (Select and Rack 3 own those).
fn filters_matrix_overlay(p: &mut Painter, a: &App) {
    let plates = [
        Rect(16, 50, 300, 368),
        Rect(324, 50, 268, 368),
        Rect(600, 50, 184, 368),
    ];
    // The retained headers show mode/mix beside a dark LED. Make Off
    // explicit like the other plates; mode and mix remain in the controls.
    for (r, index) in plates.into_iter().zip([3, 4, 5]).take(2) {
        let (state, on) = plugin_state(a, index);
        let right = r.0 + r.2 - 14;
        p.rect(Rect(right - 70, 57, 78, 25), PLATE);
        let sw = p.width_in(Face::Condensed, state, 14).ceil() as i32;
        led(
            p,
            (right - sw - 10) as f32,
            70.,
            if on { 1. } else { 0. },
            BLUE,
            3.5,
        );
        p.text_right(
            Face::Condensed,
            right,
            61,
            14,
            state,
            if on { INK2 } else { INK3 },
        );
    }
    p.rect(Rect(604, 286, 176, 56), PLATE);
    p.clip(Some(Rect(0, 338, 800, 82)));
    p.rect(Rect(0, 338, 800, 82), BACKGROUND);
    for r in plates {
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
    p.clip(None);
    let g = a.shared.graph.as_ref().unwrap();
    for (r, node) in plates.into_iter().zip([3, 4, 5]) {
        let (from, to) = links(g, &[node]);
        jack_row(p, r, &from, &to);
    }
}

// ------------------------------------------------------------------ Select

fn plugin_state(a: &App, index: usize) -> (&'static str, bool) {
    let g = a.shared.graph.as_ref().unwrap();
    let flag = |id: &str| a.get(id) > 0.;
    let resonate = |enabled: bool, bypass: bool| {
        if !enabled {
            ("Off", false)
        } else if bypass {
            ("Bypass", true)
        } else {
            ("On", true)
        }
    };
    let on_off = |on: bool| (if on { "On" } else { "Off" }, on);
    match index {
        0 => resonate(flag("rings_enabled"), flag("rings_bypass")),
        1 => on_off(flag("motion_tides_enabled")),
        2 => on_off(flag("motion_marbles_enabled")),
        3 => on_off(flag("post_streams_enabled")),
        4 => on_off(flag("post_bands_enabled")),
        5 => on_off(flag("post_drive_enabled")),
        6 => on_off(flag("post_numberz_enabled")),
        7 => on_off(g.numberz[0].bank.get("post_numberz_enabled").unwrap_or(0.) > 0.),
        8 => on_off(flag("post_delay_enabled") || flag("post_reverb_enabled")),
        9 => resonate(
            g.second.get("rings_enabled").unwrap_or(0.) > 0.,
            g.second.get("rings_bypass").unwrap_or(0.) > 0.,
        ),
        _ => on_off(a.shared.motion.envelope.enabled),
    }
}
fn plugin_subtitle(a: &App, index: usize) -> String {
    let g = a.shared.graph.as_ref().unwrap();
    let models = ["Modal", "Sympathetic", "String"];
    let program = |v: f32| crate::numberz::program(v as usize).name.clone();
    match index {
        0 => format!(
            "{} resonator",
            models[(a.get("rings_model") as usize).min(2)]
        ),
        1 => "Cyclic modulation".into(),
        2 => "Random CV and triggers".into(),
        3 => format!(
            "Dynamics · {}",
            ["Comp", "Vactrol", "Follow"][(a.get("post_streams_l_mode") as usize).min(2)]
        ),
        4 => "Three resonant bands".into(),
        5 => "Drive and noise".into(),
        6 => program(a.get(crate::numberz::PROGRAM)),
        7 => program(g.numberz[0].bank.get(crate::numberz::PROGRAM).unwrap_or(0.)),
        8 => "Delay · Reverb".into(),
        9 => format!(
            "{} resonator",
            models[(g.second.get("rings_model").unwrap_or(0.) as usize).min(2)]
        ),
        _ => format!(
            "Follows {}",
            a.envelope_tap_name(a.shared.motion.envelope.tap)
        ),
    }
}
// The same scrolling name-strip grammar as the installed module bar. These
// widths also define the storyboard's matching hit regions in index.html.
const TAB_WIDTHS: [i32; 11] = [108, 68, 80, 88, 74, 76, 92, 92, 76, 108, 96];
fn plugin_bar(p: &mut Painter, index: usize, editing: bool) {
    p.rect(Rect(0, 0, 800, 46), BACKGROUND);
    legend(p, 16, 12, "Menu");
    let mut first = 0;
    while TAB_WIDTHS[first..=index].iter().sum::<i32>() > 660 {
        first += 1;
    }
    if first > 0 {
        p.text_in(Face::Condensed, 78, 12, 17, "<", INK3);
    }
    let mut x = 94;
    for i in first..PLUGINS.len() {
        if x + TAB_WIDTHS[i] > 778 {
            p.text_in(Face::Condensed, 784, 12, 17, ">", INK3);
            break;
        }
        if i > first {
            p.rect(Rect(x - 7, 15, 1, 14), RULE);
        }
        let width = p.width_in(Face::Condensed, PLUGINS[i].0, 17).ceil() as i32;
        let focused = i == index && !editing;
        p.text_in(
            Face::Condensed,
            x,
            12,
            17,
            PLUGINS[i].0,
            if focused {
                VALUE_FOCUS
            } else if i == index {
                INK
            } else {
                INK2
            },
        );
        if i == index {
            p.rect(Rect(x, 39, width, 3), BLUE);
        }
        if focused {
            p.outline(Rect(x - 4, 6, width + 8, 31), 1, VALUE_FOCUS);
        }
        x += TAB_WIDTHS[i];
    }
    p.rect(Rect(0, 44, 800, 1), RULE);
}
fn plugin_select(p: &mut Painter, a: &mut App, index: usize, editing: bool) {
    open_plugin(a, index);
    if !editing {
        // Focus remains on a tab while the actual plugin face is previewed.
        // No parameter control is selected or written by browsing.
        if let Some(plug) = a.current_plug() {
            a.set_page_focus(Item::PluginTab(plug));
        }
    }
    a.render(p);
    plugin_bar(p, index, editing);
    plugin_title(p, index);
}

// ------------------------------------------------------------ Detail faces

fn open_plugin(a: &mut App, index: usize) {
    let node = PLUGINS[index].2;
    match index {
        7 => {
            a.open_module_page(11);
            a.action(Action::PatchItem(Item::AudioNode(node)));
        }
        9 => {
            a.open_module_page(11);
            a.action(Action::PatchItem(Item::AudioShelf(node)));
        }
        _ => a.open_module_page([2, 3, 4, 5, 6, 7, 8, 8, 9, 2, 12][index]),
    }
}
fn plugin_title(p: &mut Painter, index: usize) {
    if matches!(index, 6 | 7) {
        p.rect(Rect(18, 51, 198, 37), BACKGROUND);
        p.text_in(Face::Bold, 24, 60, 23, PLUGINS[index].0, INK);
    }
}
fn plugin_face(p: &mut Painter, a: &mut App, index: usize, origin: usize) {
    open_plugin(a, index);
    a.render(p);
    nav(
        p,
        Bar {
            active: None,
            origin: Some(origin),
            page: PLUGINS[index].3,
            owner: None,
        },
    );
    plugin_title(p, index);
}

// ----------------------------------------------------------------- Routing

/// The production stereo canvas, re-headed for the Routing view and showing
/// player-facing FV-1 names. `dim` lists tiles outside the selected path.
fn routing(p: &mut Painter, a: &mut App, focus: Item, dim: &[u32], strip: Strip) {
    a.open_module_page(11);
    if let Item::AudioConn(s, d) = focus {
        a.audio_ui.pair = Some((s, d));
        a.set_page_focus(Item::AudioDetail(0));
    } else {
        a.set_page_focus(focus);
    }
    a.render(p);
    let matrix_on = a.shared.graph.as_ref().is_some_and(|g| g.enabled);
    routing_header(p, matrix_on, focus);
    routing_names(p, a, focus, dim);
    routing_strip(p, a, strip);
    nav(
        p,
        Bar {
            active: Some(0),
            origin: None,
            page: 2,
            owner: None,
        },
    );
}
/// Header: explicit mode and Add FX; the tab names the view.
fn routing_header(p: &mut Painter, matrix_on: bool, focus: Item) {
    p.rect(Rect(0, 46, 800, 44), BACKGROUND);
    p.text_in(Face::Condensed, 24, 61, 14, "Plays", CONTROL_LABEL);
    for (n, label) in ["Fixed chain", "Matrix"].into_iter().enumerate() {
        let r = Rect(66 + n as i32 * 112, 55, 106, 28);
        let on = matrix_on == (n == 1);
        p.round_rect(r, 3, if on { BLUE_WASH } else { CAP });
        p.outline(r, 1, if on { INK2 } else { TRACK });
        let w = p.width_in(Face::Condensed, label, 15) as i32;
        let focused = focus == Item::AudioMode(n);
        p.text_in(
            Face::Condensed,
            r.0 + (r.2 - w) / 2,
            r.1 + 5,
            15,
            label,
            if focused {
                VALUE_FOCUS
            } else if on {
                INK
            } else {
                INK3
            },
        );
        if focused {
            brackets(p, r, VALUE_FOCUS);
        }
    }
    let add = Rect(660, 55, 124, 28);
    p.outline(add, 1, CAP_EDGE);
    let w = p.width_in(Face::Condensed, "Add FX", 15) as i32;
    p.text_in(
        Face::Condensed,
        add.0 + (add.2 - w) / 2,
        add.1 + 5,
        15,
        "Add FX",
        INK2,
    );
}
/// Player-facing FV-1 names on the production canvas tiles and shelf.
fn routing_names(p: &mut Painter, a: &App, focus: Item, dim: &[u32]) {
    let hits: Vec<(Rect, Item)> = a
        .hits
        .iter()
        .filter_map(|h| match h.a {
            Action::PatchItem(item @ (Item::AudioNode(_) | Item::AudioShelf(_))) => {
                Some((h.r, item))
            }
            _ => None,
        })
        .collect();
    for (r, item) in hits {
        match item {
            Item::AudioNode(id) if id == 6 || (9..OUTPUT).contains(&id) => {
                let focused = focus == Item::AudioNode(id);
                let narrow = r.2 < 100 || (id >= 9 && r.2 < 132);
                let pad = if narrow { 6 } else { 8 };
                let y = r.1 + if r.3 < 40 { (r.3 - 17) / 2 } else { 5 };
                let width = r.2 - 2 * pad - if id >= 9 { 18 } else { 0 };
                p.rect(
                    Rect(r.0 + pad - 1, y - 1, width + 2, 20),
                    if focused { RAISED } else { CAP },
                );
                p.fit_in(
                    if narrow { Face::Condensed } else { Face::Bold },
                    r.0 + pad,
                    y,
                    if r.3 >= 40 && !narrow { 15 } else { 14 },
                    width,
                    &node_name(id),
                    if focused {
                        VALUE_FOCUS
                    } else if dim.contains(&id) {
                        INK3
                    } else {
                        INK
                    },
                );
            }
            Item::AudioShelf(id) if id == 6 || id >= 9 => {
                p.rect(Rect(r.0 + 4, r.1 + 2, r.2 - 34, 18), CAP);
                p.text_in(Face::Condensed, r.0 + 9, r.1 + 3, 14, &node_name(id), INK2);
            }
            _ => {}
        }
    }
}
fn routing_strip(p: &mut Painter, a: &App, strip: Strip) {
    let g = a.shared.graph.clone().unwrap();
    match strip {
        Strip::Tile(id) => {
            p.round_rect(Rect(16, 342, 768, 76), 4, WELL);
            let end = p.text_in(Face::Bold, 32, 350, 18, &node_name(id), INK);
            let sub = plugin_subtitle(a, PLUGINS.iter().position(|x| x.2 == id).unwrap());
            p.text_in(Face::Condensed, end + 10, 353, 16, &sub, CONTROL_LABEL);
            let (from, to) = links(&g, &[id]);
            p.text_in(
                Face::Condensed,
                32,
                376,
                14,
                &format!("From {}     To {}", from.join(", "), to.join(", ")),
                CONTROL_LABEL,
            );
        }
        Strip::Conn(s, d) => {
            p.rect(Rect(28, 346, 420, 26), WELL);
            p.text_in(
                Face::Bold,
                32,
                350,
                18,
                &format!("{} → {}", node_name(s), node_name(d)),
                INK,
            );
        }
    }
}
enum Strip {
    Tile(u32),
    Conn(u32, u32),
}
fn canvas_tile(p: &mut Painter, r: Rect, name: &str, sub: &str, on: bool) {
    p.round_rect(r, 4, CAP);
    p.outline(r, 1, if on { CAP_EDGE } else { TRACK });
    p.text_in(
        Face::Bold,
        r.0 + 8,
        r.1 + 5,
        15,
        name,
        if on { INK } else { INK2 },
    );
    p.fit_in(
        Face::Condensed,
        r.0 + 8,
        r.1 + 24,
        14,
        r.2 - 16,
        sub,
        if on { CONTROL_LABEL } else { CONTROL_LEGEND },
    );
    let cy = (r.1 + r.3 / 2) as f32;
    for (x, show) in [(r.0, name != "Grains"), (r.0 + r.2, name != "Output")] {
        if show {
            p.disc_aa(x as f32, cy, 5., BACKGROUND);
            p.circle(x as f32, cy, 5., 1.5, JACK);
        }
    }
}
/// Fixed chain playing: Routing draws the audible fixed path, left to right in
/// two rows, with stages that are off passed through and marked. The canvas's
/// own six-per-row wrap would pack these nine stages until the jacks touch.
fn routing_fixed(p: &mut Painter, a: &mut App, saved: usize) {
    blank(p, a);
    let on = |id: &str| a.get(id) > 0.;
    let stages: [(&str, String, bool); 8] = [
        ("Grains", "All active parts".into(), true),
        (
            "Resonate 1",
            plugin_subtitle(a, 0).replace(" resonator", ""),
            on("rings_enabled"),
        ),
        ("Breathe", "Dynamics".into(), on("post_streams_enabled")),
        ("Bands", "Three bands".into(), on("post_bands_enabled")),
        ("Grime", "Drive and noise".into(), on("post_drive_enabled")),
        ("FX 1", plugin_subtitle(a, 6), on("post_numberz_enabled")),
        (
            "Space",
            "Delay · Reverb".into(),
            on("post_delay_enabled") || on("post_reverb_enabled"),
        ),
        ("Output", "Stereo".into(), true),
    ];
    let rect = |i: usize| {
        Rect(
            40 + (i % 4) as i32 * 186,
            108 + (i / 4) as i32 * 104,
            160,
            46,
        )
    };
    for i in 0..7 {
        let (a0, b0) = (rect(i), rect(i + 1));
        let from = ((a0.0 + a0.2) as f32, (a0.1 + 23) as f32);
        let to = (b0.0 as f32, (b0.1 + 23) as f32);
        let pts = if i == 3 {
            // The wrap runs in the gutter between the rows.
            vec![
                from,
                (from.0 + 10., from.1),
                (from.0 + 14., from.1 + 4.),
                (from.0 + 14., 177.),
                (from.0 + 10., 181.),
                (28., 181.),
                (24., 185.),
                (24., to.1 - 4.),
                (28., to.1),
                to,
            ]
        } else {
            vec![from, to]
        };
        p.stroke_aa(&pts, 5.2, BACKGROUND);
        p.stroke_aa(&pts, 2.8, AUDIO_CABLE);
    }
    for (i, (name, sub, on)) in stages.iter().enumerate() {
        canvas_tile(
            p,
            rect(i),
            name,
            if *on { sub } else { "Off · passes through" },
            *on,
        );
    }
    p.text_in(Face::Condensed, 24, 310, 13, "Not in use", CONTROL_LABEL);
    for (n, name) in ["Resonate 2", "FX 2"].into_iter().enumerate() {
        let r = Rect(112 + n as i32 * 128, 306, 120, 24);
        p.round_rect(r, 3, CAP);
        p.outline(r, 1, TRACK);
        p.text_in(Face::Condensed, r.0 + 9, r.1 + 3, 14, name, INK2);
    }
    p.round_rect(Rect(16, 342, 768, 76), 4, WELL);
    p.text_in(Face::Condensed, 32, 352, 16, "Fixed chain is playing", INK2);
    p.text_in(
        Face::Condensed,
        32,
        378,
        14,
        &format!("Matrix keeps its {saved} saved connections; Resonate 2 and FX 2 play only there"),
        CONTROL_LABEL,
    );
    routing_header(p, false, Item::AudioMode(0));
    nav(
        p,
        Bar {
            active: Some(0),
            origin: None,
            page: 2,
            owner: None,
        },
    );
}

// ------------------------------------------------------------ Add and Place

fn add_header(p: &mut Painter, step: usize) {
    p.text_in(Face::Bold, 24, 56, 22, "Add FX", INK);
    let mut x = 784;
    for (n, s) in ["Place", "›", "Program"].into_iter().enumerate() {
        let color = match (n, step) {
            (1, _) => INK3,
            (0, 1) | (2, 0) => INK,
            _ => INK3,
        };
        let w = p.width_in(Face::Condensed, s, 16).ceil() as i32;
        p.text_in(Face::Condensed, x - w, 60, 16, s, color);
        x -= w + 10;
    }
}
fn add(p: &mut Painter, a: &mut App) {
    blank(p, a);
    add_header(p, 0);
    let focus = 1;
    const ROWS: usize = 8;
    let programs = crate::numberz::programs();
    for row in 0..ROWS {
        let i = row;
        let y = 96 + row as i32 * 40;
        let r = Rect(16, y, 320, 36);
        let f = i == focus;
        if f {
            p.round_rect(r, 3, RAISED);
        }
        p.text_in(
            Face::Condensed,
            28,
            y + 8,
            15,
            &format!("{:02}", i + 1),
            INK3,
        );
        p.fit_in(
            Face::Condensed,
            60,
            y + 6,
            18,
            190,
            &programs[i].name,
            if f { VALUE_FOCUS } else { INK2 },
        );
        p.text_right(Face::Condensed, 326, y + 9, 13, &programs[i].bank, INK3);
        if f {
            brackets(p, r, VALUE_FOCUS);
        }
    }
    let track = Rect(344, 96, 3, ROWS as i32 * 40 - 4);
    p.round_rect(track, 1, GROOVE);
    p.round_rect(
        Rect(343, 96, 5, track.3 * ROWS as i32 / programs.len() as i32),
        2,
        INK3,
    );
    let program = &programs[focus];
    p.text_in(Face::Bold, 372, 96, 24, &program.name, INK);
    p.text_in(Face::Condensed, 372, 132, 15, &program.bank, BLUE);
    p.text_right(
        Face::Condensed,
        784,
        132,
        15,
        &format!("{:02} / {}", focus + 1, programs.len()),
        INK3,
    );
    let mut y = 162;
    let mut line = String::new();
    for word in program.description.split_whitespace() {
        let next = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if p.width_in(Face::Condensed, &next, 17) > 404. {
            p.text_in(Face::Condensed, 372, y, 17, &line, INK2);
            y += 24;
            line = word.to_string();
        } else {
            line = next;
        }
    }
    p.text_in(Face::Condensed, 372, y, 17, &line, INK2);
    // The new instance's controls at the program's defaults, with the faders
    // they will take: 3 + gap + Mix, as on its face.
    p.rect(Rect(372, 286, 412, 1), RULE);
    p.text_in(Face::Condensed, 372, 296, 13, "Starts at", CONTROL_LABEL);
    let mix = crate::post_fx::Bank::default()
        .get(crate::numberz::CONTROLS[3])
        .unwrap_or(0.);
    for k in 0..4 {
        let x = 412. + 86. * k as f32 + if k == 3 { 26. } else { 0. };
        let value = if k < 3 { program.defaults[k] } else { mix };
        compact(
            p,
            x,
            352.,
            setting_fraction(a, crate::numberz::CONTROLS[k], value),
            if k < 3 {
                short(&program.labels[k])
            } else {
                "Mix"
            },
            Some(["Sides", "Tilt", "Curve", "A"][k]),
            false,
        );
    }
    nav(
        p,
        Bar {
            active: Some(0),
            origin: None,
            page: 2,
            owner: None,
        },
    );
}
fn mini_tile(p: &mut Painter, r: Rect, name: &str, sub: &str, new: bool) {
    p.round_rect(r, 4, if new { RAISED } else { CAP });
    p.outline(r, 1, if new { BLUE } else { CAP_EDGE });
    p.text_in(Face::Bold, r.0 + 8, r.1 + 4, 14, name, INK);
    p.fit_in(
        Face::Condensed,
        r.0 + 8,
        r.1 + 22,
        13,
        r.2 - 16,
        sub,
        CONTROL_LABEL,
    );
    let cy = (r.1 + r.3 / 2) as f32;
    for x in [r.0, r.0 + r.2] {
        p.disc_aa(x as f32, cy, 4., BACKGROUND);
        p.circle(x as f32, cy, 4., 1.3, if new { BLUE } else { JACK });
    }
}
fn mini_cable(p: &mut Painter, a: (f32, f32), b: (f32, f32), new: bool) {
    let dx = (b.0 - a.0) * 0.5;
    let pts: Vec<_> = (0..=20)
        .map(|n| {
            let t = n as f32 / 20.;
            let u = 1. - t;
            (
                u * u * u * a.0
                    + 3. * u * u * t * (a.0 + dx)
                    + 3. * u * t * t * (b.0 - dx)
                    + t * t * t * b.0,
                u * u * u * a.1 + 3. * u * u * t * a.1 + 3. * u * t * t * b.1 + t * t * t * b.1,
            )
        })
        .collect();
    p.stroke_aa(
        &pts,
        if new { 3.2 } else { 2.6 },
        if new { BLUE } else { AUDIO_CABLE },
    );
}
fn chip(p: &mut Painter, x: i32, y: i32, text: &str, new: bool) {
    let w = p.width_in(Face::Condensed, text, 13).ceil() as i32 + 12;
    let r = Rect(x - w / 2, y - 9, w, 18);
    p.round_rect(r, 9, BACKGROUND);
    p.outline(r, 1, if new { BLUE } else { RULE });
    p.text_in(
        Face::Condensed,
        r.0 + 6,
        r.1 + 1,
        13,
        text,
        if new { INK } else { INK2 },
    );
}
fn place(p: &mut Painter, a: &mut App, choice: usize) {
    blank(p, a);
    add_header(p, 1);
    let program = &crate::numberz::program(1).name;
    for (n, (title, sub)) in [
        ("Insert after", "FX 2"),
        ("Parallel with", "FX 2"),
        ("Leave unconnected", "Patch it later in Routing"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect(16, 96 + n as i32 * 62, 276, 54);
        let f = n == choice;
        p.round_rect(r, 4, if f { RAISED } else { CAP });
        p.outline(r, 1, if f { CAP_EDGE } else { TRACK });
        p.text_in(
            Face::Bold,
            r.0 + 12,
            r.1 + 6,
            17,
            title,
            if f { VALUE_FOCUS } else { INK },
        );
        p.text_in(Face::Condensed, r.0 + 12, r.1 + 29, 15, sub, CONTROL_LABEL);
        if f {
            brackets(p, r, VALUE_FOCUS);
        }
    }
    // Draft preview of the resulting routes; nothing plays until Select places it.
    let area = Rect(308, 96, 476, 322);
    p.round_rect(area, 4, WELL);
    p.text_in(Face::Condensed, 324, 104, 13, "RESULT", CONTROL_LABEL);
    let res = Rect(324, 206, 100, 42);
    let out = Rect(690, 206, 80, 42);
    mini_tile(p, res, "Resonate 1", "Sympathetic", false);
    mini_tile(p, out, "Output", "Stereo", false);
    let res_out = ((res.0 + res.2) as f32, 227.);
    let out_in = (out.0 as f32, 227.);
    let tile = |x: i32, y: i32| Rect(x, y, 100, 42);
    let in_of = |r: Rect| (r.0 as f32, (r.1 + 21) as f32);
    let out_of = |r: Rect| ((r.0 + r.2) as f32, (r.1 + 21) as f32);
    match choice {
        0 => {
            let one = tile(486, 128);
            let two = tile(458, 278);
            let three = tile(578, 278);
            mini_cable(p, res_out, in_of(one), false);
            mini_cable(p, out_of(one), out_in, false);
            mini_cable(p, res_out, in_of(two), false);
            mini_cable(p, out_of(two), in_of(three), true);
            mini_cable(p, out_of(three), out_in, true);
            mini_tile(p, one, "FX 1", "Stereo Echo", false);
            mini_tile(p, two, "FX 2", program, false);
            mini_tile(p, three, "FX 3", program, true);
            chip(p, 636, 152, "+0.50", false);
            chip(p, 568, 336, "1.00", true);
            chip(p, 690, 336, "+0.50", true);
        }
        1 => {
            let one = tile(486, 122);
            let two = tile(486, 206);
            let three = tile(486, 290);
            for (r, new) in [(one, false), (two, false), (three, true)] {
                mini_cable(p, res_out, in_of(r), new);
                mini_cable(p, out_of(r), out_in, new);
            }
            mini_tile(p, one, "FX 1", "Stereo Echo", false);
            mini_tile(p, two, "FX 2", program, false);
            mini_tile(p, three, "FX 3", program, true);
            chip(p, 630, 150, "+0.50", false);
            chip(p, 630, 206, "+0.50", false);
            chip(p, 630, 326, "1.00", true);
        }
        _ => {
            let one = tile(486, 150);
            let two = tile(486, 250);
            for r in [one, two] {
                mini_cable(p, res_out, in_of(r), false);
                mini_cable(p, out_of(r), out_in, false);
            }
            mini_tile(p, one, "FX 1", "Stereo Echo", false);
            mini_tile(p, two, "FX 2", program, false);
            chip(p, 630, 176, "+0.50", false);
            chip(p, 630, 280, "+0.50", false);
            p.text_in(Face::Condensed, 324, 318, 13, "Not in use", CONTROL_LABEL);
            mini_tile(p, Rect(324, 336, 100, 42), "FX 3", program, true);
        }
    }
    p.text_in(
        Face::Condensed,
        324,
        392,
        14,
        [
            "FX 2 now feeds FX 3; its +0.50 to Output moves after FX 3",
            "New branch from Resonate 1 at 1.00; existing levels unchanged",
            "No new connections; the sound is unchanged",
        ][choice],
        INK2,
    );
    nav(
        p,
        Bar {
            active: Some(0),
            origin: None,
            page: 2,
            owner: None,
        },
    );
}

// ----------------------------------------------------------------- Fixture

fn app() -> Result<App, String> {
    let mut a = App::new();
    a.tab = 1;
    a.panel_mode = true;
    a.demo_clock = Some(0.);
    a.appearance.theme = Theme::Dark;
    a.appearance.brightness = 100;
    a.shared.sound.set("rings_enabled", 1.)?;
    a.shared.post.set("post_numberz_enabled", 1.)?;
    let mut g = Graph::default();
    let n = g.add()?;
    g.numberz[0].bank.set("post_numberz_enabled", 1.)?;
    g.numberz[0].bank.set(crate::numberz::PROGRAM, 1.)?;
    g.routes.clear();
    for (s, d, gain) in [(0, 1, 1.), (1, 6, 1.), (1, n, 1.), (6, 0, 0.5), (n, 0, 0.5)] {
        g.replace_pair(s, d, &[(0, 0, gain), (1, 1, gain)]);
    }
    a.shared.graph = Some(g);
    Ok(a)
}
fn serial() -> Result<App, String> {
    let mut a = app()?;
    let g = a.shared.graph.as_mut().unwrap();
    g.routes.clear();
    for (s, d) in [(0, 1), (1, 6), (6, 9), (9, 0)] {
        g.replace_pair(s, d, &[(0, 0, 1.), (1, 1, 1.)]);
    }
    Ok(a)
}
/// Fixed chain playing; the parallel Matrix routes stay saved, unchanged.
fn fixed() -> Result<App, String> {
    let mut a = app()?;
    a.shared.graph.as_mut().unwrap().enabled = false;
    Ok(a)
}

pub(super) fn render(directory: &Path) -> Result<(), String> {
    std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let save = |p: &Painter, name: &str| p.png(&directory.join(format!("{name}.png")));
    let saved_routes = app()?.shared.graph.as_ref().map_or(0, |g| {
        let mut pairs: Vec<_> = g
            .routes
            .iter()
            .map(|r| (r.source.node, r.destination.node))
            .collect();
        pairs.sort();
        pairs.dedup();
        pairs.len()
    });
    for (name, kind) in [
        ("rack-parallel", 0),
        ("rack-serial", 1),
        ("rack-fixed", 2),
        ("route", 3),
        ("add", 4),
        ("place-insert", 5),
        ("place", 6),
        ("place-leave", 7),
        ("capture", 8),
    ] {
        let mut p = Painter::new()?;
        match kind {
            0 => routing(
                &mut p,
                &mut app()?,
                Item::AudioNode(9),
                &[6],
                Strip::Tile(9),
            ),
            1 => routing(
                &mut p,
                &mut serial()?,
                Item::AudioNode(9),
                &[],
                Strip::Tile(9),
            ),
            2 => routing_fixed(&mut p, &mut fixed()?, saved_routes),
            3 => routing(
                &mut p,
                &mut app()?,
                Item::AudioConn(9, 0),
                &[6],
                Strip::Conn(9, OUTPUT),
            ),
            4 => add(&mut p, &mut app()?),
            5..=7 => place(&mut p, &mut app()?, kind - 5),
            _ => {
                let mut a = app()?;
                a.open_module_page(10);
                a.render(&mut p);
                nav(
                    &mut p,
                    Bar {
                        active: Some(3),
                        origin: None,
                        page: 2,
                        owner: None,
                    },
                );
            }
        }
        save(&p, name)?;
    }
    for page in 0..PAGES {
        let mut p = Painter::new()?;
        overview(&mut p, &mut app()?, page, 1);
        save(&p, &format!("overview-{}", page + 1))?;
    }
    let mut p = Painter::new()?;
    overview(&mut p, &mut app()?, 2, 0);
    save(&p, "overview-fv1")?;
    for index in 0..PLUGINS.len() {
        for (editing, prefix) in [(false, "select"), (true, "select-edit")] {
            let mut p = Painter::new()?;
            let mut a = app()?;
            let before = a.shared.graph.clone();
            plugin_select(&mut p, &mut a, index, editing);
            if a.shared.graph != before {
                return Err(format!(
                    "Previewing {} changed the audio graph",
                    PLUGINS[index].0
                ));
            }
            save(&p, &format!("{prefix}-{index}"))?;
        }
        // The underlined tab is the caller Escape returns to; Select is a
        // chooser, so a face opened from it returns to the view before it.
        for (origin, suffix) in [(1, ""), (0, "-routing"), (3, "-capture")] {
            let mut p = Painter::new()?;
            let mut a = app()?;
            let before = a.shared.graph.clone();
            plugin_face(&mut p, &mut a, index, origin);
            // Opening a face is browsing: it must leave mode and routes alone.
            if a.shared.graph != before {
                return Err(format!(
                    "Opening {} changed the audio graph",
                    PLUGINS[index].0
                ));
            }
            save(&p, &format!("plugin-{index}{suffix}"))?;
        }
    }
    println!(
        "Menu study: {} (design storyboard; no device or audio)",
        directory.display()
    );
    Ok(())
}
