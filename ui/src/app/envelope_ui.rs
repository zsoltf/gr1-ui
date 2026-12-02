//! Envelope face and tap choice; sound and routes remain in Shared/Motion Bank.
use super::{patch_root::Item, rack::*, *};
use crate::follower::{Tap, SOURCE};
#[derive(Default)]
pub(super) struct Ui {
    pub choice: Option<Tap>,
    pub live: Option<(f32, f32, u32)>,
    history: std::collections::VecDeque<(f32, f32)>,
    sampled: Option<Instant>,
}
impl App {
    pub(super) fn envelope_frame(&mut self) {
        self.envelope_ui.live = crate::resonator::envelope_live();
        if self
            .envelope_ui
            .sampled
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(33))
        {
            self.envelope_ui.sampled = Some(Instant::now());
            if let Some((input, value, _)) = self.envelope_ui.live {
                self.envelope_ui.history.push_back((input, value));
                if self.envelope_ui.history.len() > 160 {
                    self.envelope_ui.history.pop_front();
                }
            } else {
                self.envelope_ui.history.clear();
            }
        }
    }
    pub(super) fn envelope_value(&self) -> f32 {
        if self.shared.motion.envelope.enabled {
            self.envelope_ui.live.map_or(0., |v| v.1)
        } else {
            0.
        }
    }
    pub(super) fn envelope_taps(&self) -> Vec<Tap> {
        let mut taps = vec![
            Tap::Granular,
            Tap::Output,
            Tap::ResonateMix,
            Tap::ResonateOut,
            Tap::ResonateAux,
        ];
        if let Some(g) = &self.shared.graph {
            for (node, kind, _) in g.nodes() {
                taps.push(Tap::Node { node, output: 0 });
                if kind == 1 {
                    taps.push(Tap::Node { node, output: 1 });
                    taps.push(Tap::Node { node, output: 2 });
                }
            }
        }
        let saved = self.shared.motion.envelope.tap;
        if !taps.contains(&saved) {
            taps.push(saved);
        }
        taps
    }
    pub(super) fn envelope_tap_name(&self, tap: Tap) -> String {
        match tap {
            Tap::Granular => "Granular".into(),
            Tap::Output => "Output".into(),
            Tap::ResonateMix => "Resonate 1 Mix".into(),
            Tap::ResonateOut => "Resonate 1 Out".into(),
            Tap::ResonateAux => "Resonate 1 Aux".into(),
            Tap::Node { node, output } => {
                let name = self
                    .shared
                    .graph
                    .as_ref()
                    .and_then(|g| g.nodes().into_iter().find(|n| n.0 == node))
                    .map(|n| n.2);
                name.map_or_else(
                    || format!("Missing node {node}"),
                    |name| {
                        format!(
                            "{name} {}{}",
                            ["Mix", "Out", "Aux"][output as usize],
                            if self.shared.graph.as_ref().is_some_and(|g| g.enabled) {
                                ""
                            } else {
                                " / Unavailable"
                            }
                        )
                    },
                )
            }
        }
    }
    pub(super) fn envelope_items(&self) -> Vec<Item> {
        let mut out = vec![
            Item::Setting(self.setting_index("envelope_enabled")),
            Item::EnvelopeTap,
        ];
        out.extend(
            crate::follower::IDS[1..]
                .iter()
                .map(|id| Item::Setting(self.setting_index(id))),
        );
        out.push(Item::MotionSource(SOURCE));
        out.extend(self.envelope_links().into_iter().map(|r| r.0));
        out
    }
    pub(super) fn envelope_links(&self) -> Vec<(Item, String, f32)> {
        let mut out: Vec<_> = self
            .shared
            .motion
            .envelope
            .routes
            .iter()
            .map(|r| {
                (
                    if r.node == 0 {
                        Item::MotionConnection(SOURCE, r.target)
                    } else {
                        Item::InstanceConnection(SOURCE, r.node, r.target)
                    },
                    self.motion_name((r.node != 0).then_some(r.node), r.target),
                    r.amount,
                )
            })
            .collect();
        if let Some(g) = self
            .motion_ui
            .route_grab
            .as_ref()
            .filter(|g| g.source == SOURCE)
        {
            let item = g
                .node
                .map_or(Item::MotionConnection(SOURCE, g.target), |n| {
                    Item::InstanceConnection(SOURCE, n, g.target)
                });
            if !out.iter().any(|r| r.0 == item) {
                out.push((item, self.motion_name(g.node, g.target), 0.));
            }
        }
        out
    }
    pub(super) fn envelope_turn(&mut self, delta: i32) -> bool {
        let Some(tap) = self.envelope_ui.choice else {
            return false;
        };
        let taps = self.envelope_taps();
        let index = taps.iter().position(|t| *t == tap).unwrap_or(0) as i32;
        self.envelope_ui.choice =
            Some(taps[(index + delta).clamp(0, taps.len() as i32 - 1) as usize]);
        true
    }
    pub(super) fn envelope_keep(&mut self) {
        if let Some(tap) = self.envelope_ui.choice.take() {
            let mut s = self.shared.clone();
            s.motion.envelope.tap = tap;
            self.write_shared(s);
        }
    }
    pub(super) fn draw_envelope_follower(&mut self, p: &mut Painter) {
        // The same glyph as its Rack plate and Select name.
        super::rack_more::plate_glyph(p, 24., 59., super::patch_menu::Plug::Envelope, INK2);
        p.text_in(Face::Bold, 50, 55, 20, "Envelope", INK);
        // The same On switch, right after the title, as every module face.
        let x = 50 + p.width_in(Face::Bold, "Envelope", 20).ceil() as i32 + 22;
        self.rack_header_switch(p, x, 61, "envelope_enabled", "On");
        let r = Rect(24, 100, 752, 38);
        p.round_rect(r, 3, CAP);
        p.text_in(Face::Condensed, 36, 109, 16, "Source", INK3);
        let tap = self
            .envelope_ui
            .choice
            .unwrap_or(self.shared.motion.envelope.tap);
        p.fit_in(
            Face::Bold,
            120,
            106,
            20,
            620,
            &self.envelope_tap_name(tap),
            if self.envelope_ui.choice.is_some() || self.patch_active() == Item::EnvelopeTap {
                VALUE_FOCUS
            } else {
                INK
            },
        );
        p.text_in(Face::Bold, 754, 107, 20, ">", INK2);
        self.rack_hit(r, Item::EnvelopeTap);
        if self.patch_active() == Item::EnvelopeTap {
            brackets(p, r, VALUE_FOCUS);
        }
        for (n, (id, label, legend)) in [
            ("envelope_attack", "Attack", "Sides"),
            ("envelope_release", "Release", "Tilt"),
            ("envelope_sensitivity", "Sensitivity", "Curve"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 140. + 260. * n as f32;
            self.rack_knob(p, id, x, 216., 35., "", "");
            let focused = !self.patch_ui.on_strip
                && self.patch_active() == Item::Setting(self.setting_index(id));
            control_caption(
                p,
                x,
                150.,
                16,
                label,
                Some(legend),
                if focused {
                    VALUE_FOCUS
                } else {
                    crate::draw::CONTROL_LABEL
                },
            );
        }
        let links = self.envelope_links();
        let selected = links.iter().position(|r| r.0 == self.patch_active());
        if let Some(n) = selected {
            p.fit_in(
                Face::Condensed,
                24,
                270,
                16,
                670,
                &format!("Envelope > {}", links[n].1),
                INK2,
            );
            p.text_right(
                Face::Bold,
                776,
                269,
                16,
                &format!("{:+.1}", links[n].2),
                VALUE_FOCUS,
            );
        }
        p.round_rect(Rect(24, 300, 492, 106), 3, WELL);
        p.text_in(Face::Condensed, 32, 304, 13, "Input / Envelope", INK3);
        p.live(|p| {
            if self.envelope_ui.live.is_none() {
                p.text_in(Face::Condensed, 32, 347, 16, "No audio consumer", INK3);
            }
            for lane in 0..2 {
                let points: Vec<_> = self
                    .envelope_ui
                    .history
                    .iter()
                    .enumerate()
                    .map(|(n, v)| {
                        (
                            32. + n as f32 * 476. / 159.,
                            396. - 72. * if lane == 0 { v.0.clamp(0., 1.) } else { v.1 },
                        )
                    })
                    .collect();
                if points.len() > 1 {
                    p.stroke_aa(
                        &points,
                        if lane == 0 { 1. } else { 2. },
                        if lane == 0 { INK3 } else { BLUE },
                    );
                }
            }
            let status = match self.envelope_ui.live.map(|v| v.2) {
                Some(0) => "Off",
                Some(1) => "",
                Some(2) => "Missing",
                Some(3) => "Unavailable",
                _ => "",
            };
            let meter = self.envelope_ui.live.map_or_else(
                || status.to_string(),
                |(input, value, _)| {
                    if status.is_empty() {
                        format!("{:.0}% / {:.0}%", input * 100., value * 100.)
                    } else {
                        status.into()
                    }
                },
            );
            p.text_right(Face::Condensed, 504, 304, 13, &meter, INK2);
            let r = Rect(536, 300, 240, 32);
            p.round_rect(r, 3, CAP);
            socket(p, 552., 316., Some(BLUE));
            p.text_in(Face::Bold, 570, 306, 16, "Envelope", BLUE);
            p.text_right(
                Face::Condensed,
                764,
                307,
                16,
                &format!("{:.0}%", self.envelope_value() * 100.),
                INK2,
            );
            let item = Item::MotionSource(SOURCE);
            self.rack_hit(r, item);
            if self.patch_active() == item {
                brackets(p, r, VALUE_FOCUS);
            }
            let start = selected
                .map_or(0, |n| n.saturating_sub(1))
                .min(links.len().saturating_sub(2));
            for (row, (item, name, depth)) in links.iter().skip(start).take(2).enumerate() {
                let r = Rect(536, 340 + 30 * row as i32, 240, 25);
                p.fit_in(Face::Condensed, 544, r.1 + 3, 16, 175, name, INK2);
                p.text_right(Face::Bold, 770, r.1 + 2, 16, &format!("{depth:+.0}"), BLUE);
                self.rack_hit(r, *item);
                if self.patch_active() == *item {
                    brackets(p, r, VALUE_FOCUS);
                }
            }
            if links.len() > 2 {
                p.text_right(
                    Face::Condensed,
                    776,
                    401,
                    13,
                    &format!(
                        "{}-{}/{}",
                        start + 1,
                        (start + 2).min(links.len()),
                        links.len()
                    ),
                    INK3,
                );
            }
        });
    }
}
