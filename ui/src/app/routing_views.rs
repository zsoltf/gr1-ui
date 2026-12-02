//! Routing's physical-navigation views. Graph remains the sole audio-state owner.
use super::audio_canvas::OUTPUT;
use super::patch_root::*;
use super::rack::*;
use super::*;
use crate::audio_graph::{Graph, PairShape};
fn routing_wire(p: &mut Painter, points: &[(f32, f32)], dashed: bool, width: f32, color: Color) {
    if dashed {
        routing_dashes(p, points, width, color);
    } else {
        p.stroke_aa(points, width, color);
    }
    let end = points[points.len() - 1];
    let before = points[points.len() - 2];
    let length = (end.0 - before.0).hypot(end.1 - before.1).max(0.001);
    let (x, y) = ((end.0 - before.0) / length, (end.1 - before.1) / length);
    p.stroke_aa(
        &[
            (end.0 - 4. * x + 3. * y, end.1 - 4. * y - 3. * x),
            end,
            (end.0 - 4. * x - 3. * y, end.1 - 4. * y + 3. * x),
        ],
        1.,
        color,
    );
}
pub(super) fn routing_dashes(p: &mut Painter, points: &[(f32, f32)], width: f32, color: Color) {
    let mut phase = 0.0_f32;
    for span in points.windows(2) {
        let (dx, dy) = (span[1].0 - span[0].0, span[1].1 - span[0].1);
        let length = dx.hypot(dy);
        if length == 0. {
            continue;
        }
        let mut at = 0.;
        while at < length {
            let ink = phase < 5.;
            let remaining = if ink { 5. - phase } else { 9. - phase };
            let step = remaining.min(length - at);
            let end = at + step;
            if ink {
                p.stroke_aa(
                    &[
                        (span[0].0 + dx * at / length, span[0].1 + dy * at / length),
                        (span[0].0 + dx * end / length, span[0].1 + dy * end / length),
                    ],
                    width,
                    color,
                );
            }
            phase = (phase + step) % 9.;
            at = end;
        }
    }
}
impl App {
    pub(super) fn route_name(&self, id: u32) -> String {
        if id == 0 {
            return "Grains".into();
        }
        if id == OUTPUT {
            return "Out".into();
        }
        self.audio_graph()
            .nodes()
            .into_iter()
            .find(|n| n.0 == id)
            .map_or_else(|| "Module".into(), |n| n.2)
    }
    pub(super) fn route_on(&self, id: u32) -> bool {
        let g = self.audio_graph();
        match id {
            0 | OUTPUT => true,
            2 => g.second.get("rings_enabled").unwrap_or(0.) > 0.,
            n if n >= 9 => {
                g.numberz
                    .iter()
                    .find(|n| n.id == id)
                    .and_then(|n| n.bank.get("post_numberz_enabled"))
                    .unwrap_or(0.)
                    > 0.
            }
            _ => {
                self.chain_primary_value(match id {
                    1 => "rings_enabled",
                    3 => "post_streams_enabled",
                    4 => "post_bands_enabled",
                    5 => "post_drive_enabled",
                    6 => "post_numberz_enabled",
                    7 => "post_delay_enabled",
                    _ => "post_reverb_enabled",
                }) > 0.
            }
        }
    }
    fn routing_button(&mut self, p: &mut Painter, r: Rect, item: Item, text: &str) {
        let focus = !self.patch_ui.on_strip && self.patch_active() == item;
        if item == Item::Chain(0) {
            // The chain chooser is a field: its name at the left.
            p.round_rect(r, 3, CAP_EDGE);
            p.round_rect(Rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2), 2, CAP);
            p.fit_in(
                Face::Condensed,
                r.0 + 12,
                r.1 + (r.3 - 20) / 2,
                16,
                r.2 - 24,
                text,
                if focus { VALUE_FOCUS } else { INK },
            );
        } else {
            super::components::action_button(p, r, text, focus);
        }
        if focus {
            super::rack::brackets(p, r, VALUE_FOCUS);
        }
        self.rack_hit(r, item);
    }
    pub(super) fn draw_routing_band(&mut self, p: &mut Painter) {
        if self.audio_ui.chain.choices.is_some() {
            let name = self
                .audio_ui
                .chain
                .preview
                .as_ref()
                .map(|s| s.chain.name.as_str())
                .unwrap_or("");
            p.text(24, 62, 16, "Preview", INK2);
            p.fit_in(Face::Bold, 104, 61, 18, 640, name, INK);
        } else {
            // Buttons from the right; the chain name takes the rest.
            let mut buttons = vec![
                (Item::AudioAdd, "+ Add".to_string(), 84),
                (Item::Chain(5), "Connect existing".to_string(), 168),
                (Item::Chain(2), "Save as...".to_string(), 112),
            ];
            if self.chain_changed() {
                // Revert names the chain it returns to.
                let target = self.revert_target().unwrap_or_default();
                let mut text = format!("Revert to {target}");
                let room = 200;
                let mut w = p.width_in(Face::Condensed, &text, 16).ceil() as i32 + 28;
                if w > room {
                    text = "Revert".into();
                    w = 88;
                }
                buttons.push((Item::Chain(4), text, w.max(88)));
            }
            let mut x = 784;
            let mut rects = vec![];
            for (item, text, w) in buttons.into_iter().rev() {
                x -= w;
                rects.push((Rect(x, 55, w, 28), item, text));
                x -= 8;
            }
            let name = format!("Chain: {}", self.chain_name());
            self.routing_button(p, Rect(16, 55, x - 16, 28), Item::Chain(0), &name);
            for (r, item, text) in rects.into_iter().rev() {
                self.routing_button(p, r, item, &text);
            }
        }
    }
    fn route_pair_label(&self, g: &Graph, s: u32, d: u32) -> String {
        let routes = g.pair_routes(s, d);
        let level = crate::audio_graph::pair_level(&routes) * 100.;
        let kind = match crate::audio_graph::pair_shape(s, &routes) {
            PairShape::Stereo => "",
            PairShape::OutAux if !self.route_on(s) => "Out/Aux silent · ",
            PairShape::OutAux => "Out/Aux ",
            PairShape::Custom => "Custom ",
        };
        format!("{kind}{level:.0}%")
    }
    fn route_local_picture(&self, p: &mut Painter, selected: Option<(u32, u32, bool)>) {
        let g = self.audio_graph();
        let center = self.audio_ui.module.unwrap();
        p.round_rect(Rect(368, 102, 416, 300), 4, WELL);
        p.text_in(
            Face::Condensed,
            384,
            112,
            13,
            if selected.is_some_and(|v| v.2) {
                "RESULT PREVIEW"
            } else {
                "CONNECTIONS"
            },
            CONTROL_LABEL,
        );
        let destination = if center == OUTPUT { 0 } else { center };
        let order = super::audio_canvas::order(&g);
        let feedback = |s: u32, d: u32| {
            if d == 0 || order.iter().position(|n| *n == s) < order.iter().position(|n| *n == d) {
                return false;
            }
            // A disconnected earlier node is not upstream. The candidate must
            // close a real path from its destination back to its source.
            let mut pending = vec![d];
            let mut seen = Vec::new();
            while let Some(node) = pending.pop() {
                if node == s {
                    return true;
                }
                if seen.contains(&node) {
                    continue;
                }
                seen.push(node);
                pending.extend(
                    g.routes
                        .iter()
                        .filter(|r| r.source.node == node && r.destination.node != 0)
                        .map(|r| r.destination.node),
                );
            }
            false
        };
        let mut pairs = Vec::new();
        for r in &g.routes {
            let pair = (r.source.node, r.destination.node);
            if ((center != 0 && pair.1 == destination) || (center != OUTPUT && pair.0 == center))
                && !pairs.contains(&pair)
            {
                pairs.push(pair);
            }
        }
        if let Some((s, d, true)) = selected {
            if !pairs.contains(&(s, d)) {
                pairs.push((s, d));
            }
        }
        p.clip(Some(Rect(374, 136, 404, 218)));
        let mut boxes = Vec::new();
        // Feedback neighbours are upstream: outgoing returns belong on the
        // left; incoming returns come from the right. A neighbour with both
        // directions shares one box, with the return below the forward wire.
        for left in [true, false] {
            let links = pairs
                .iter()
                .copied()
                .filter(|(s, d)| {
                    let incoming = *d == destination && *s != center;
                    (incoming != feedback(*s, *d)) == left
                })
                .collect::<Vec<_>>();
            let neighbour = |s: u32, d: u32| {
                if d == destination && s != center {
                    s
                } else if d == 0 {
                    OUTPUT
                } else {
                    d
                }
            };
            let mut nodes = Vec::new();
            for &(s, d) in &links {
                let id = neighbour(s, d);
                if !nodes.contains(&id) {
                    nodes.push(id);
                }
            }
            let selected_node = selected.map(|(s, d, _)| neighbour(s, d));
            let at = selected_node
                .and_then(|n| nodes.iter().position(|id| *id == n))
                .unwrap_or(0);
            let first = at.saturating_sub(2).min(nodes.len().saturating_sub(5));
            for (row, id) in nodes.iter().skip(first).take(5).enumerate() {
                let y = 148 + row as i32 * 40;
                let r = Rect(if left { 380 } else { 662 }, y, 108, 32);
                let mut box_focus = false;
                for &(s, d) in links.iter().filter(|(s, d)| neighbour(*s, *d) == *id) {
                    let incoming = d == destination && s != center;
                    let focus = selected.is_some_and(|(a, b, _)| (a, b) == (s, d));
                    box_focus |= focus;
                    let preview =
                        focus && selected.is_some_and(|v| v.2) && g.pair_routes(s, d).is_empty();
                    let returning = feedback(s, d);
                    let aux = crate::audio_graph::pair_shape(s, &g.pair_routes(s, d))
                        == PairShape::OutAux;
                    let cy = if aux { 274. } else { 250. };
                    let points = if returning && incoming {
                        vec![
                            (770., (y + 16) as f32),
                            (776., (y + 16) as f32),
                            (776., 344.),
                            (494., 344.),
                            (494., 244.),
                            (500., 244.),
                        ]
                    } else if returning {
                        vec![
                            (642., cy),
                            (650., cy),
                            (650., 336.),
                            (494., 336.),
                            (494., (y + 16) as f32),
                            (488., (y + 16) as f32),
                        ]
                    } else if incoming {
                        vec![(488., (y + 16) as f32), (500., 244.)]
                    } else {
                        vec![(642., cy), (662., (y + 16) as f32)]
                    };
                    let color = if preview {
                        VALUE_FOCUS
                    } else if focus {
                        INK
                    } else {
                        BLUE
                    };
                    routing_wire(
                        p,
                        &points,
                        preview || returning,
                        if focus { 2. } else { 1.2 },
                        color,
                    );
                }
                boxes.push((r, *id, box_focus));
            }
            if nodes.len() > 5 {
                p.text_in(
                    Face::Condensed,
                    if left { 380 } else { 662 },
                    340,
                    11,
                    &format!(
                        "{}–{} / {}",
                        first + 1,
                        (first + 5).min(nodes.len()),
                        nodes.len()
                    ),
                    CONTROL_LABEL,
                );
            }
        }
        for (r, id, focus) in boxes {
            p.disc_aa(
                if r.0 < 500 {
                    (r.0 + r.2) as f32
                } else {
                    r.0 as f32
                },
                (r.1 + 16) as f32,
                3.,
                if focus { VALUE_FOCUS } else { BLUE },
            );
            p.fit_in(
                Face::Condensed,
                r.0 + 5,
                r.1 + 8,
                13,
                r.2 - 10,
                &self.route_name(id),
                if focus { VALUE_FOCUS } else { INK },
            );
        }
        for (x, y) in [(500., 244.), (642., 250.)] {
            p.disc_aa(x, y, 3., BLUE);
        }
        p.fit_in(Face::Bold, 510, 218, 16, 122, &self.route_name(center), INK);
        p.fit_in(
            Face::Condensed,
            510,
            242,
            13,
            122,
            &self.node_subtitle(&g, center),
            CONTROL_LABEL,
        );
        if matches!(center, 1 | 2) {
            p.text_right(Face::Condensed, 637, 260, 11, "Mix", CONTROL_LABEL);
            p.text_right(Face::Condensed, 637, 276, 11, "Out/Aux", CONTROL_LABEL);
        }
        p.clip(None);
        if let Some((s, d, preview)) = selected {
            let label = if preview && g.pair_routes(s, d).is_empty() {
                "New 100%".into()
            } else {
                self.route_pair_label(&g, s, d)
            };
            p.fit_in(
                Face::Condensed,
                384,
                370,
                13,
                384,
                &format!(
                    "{} → {}  {label}",
                    self.route_name(s),
                    self.route_name(if d == 0 { OUTPUT } else { d })
                ),
                if preview { VALUE_FOCUS } else { INK2 },
            );
            {
                if feedback(s, d) {
                    p.text_in(
                        Face::Condensed,
                        384,
                        388,
                        11,
                        "Feedback loop · one sample delay",
                        AMBER,
                    );
                }
            }
        }
    }
    /// The focused station under the diagram, the same in the plain and the
    /// edited chain: name and program, its On/Off state, its connections and
    /// what Select does. State is a lamp and a word, never a button.
    pub(super) fn draw_station_panel(&mut self, p: &mut Painter, id: u32, links: &str) {
        let g = self.audio_graph();
        let sub = self.node_subtitle(&g, id);
        let end = p.text_in(Face::Bold, 32, 350, 18, &self.route_name(id), INK);
        if !sub.is_empty() && id != 0 {
            p.text_in(Face::Condensed, end + 10, 353, 16, &sub, CONTROL_LABEL);
        }
        if id != 0 && id != OUTPUT {
            let on = self.route_on(id);
            led(p, 700., 361., f32::from(on), BLUE, 4.);
            p.text_in(
                Face::Condensed,
                712,
                352,
                16,
                if on { "On" } else { "Off" },
                if on { INK } else { CONTROL_LABEL },
            );
        }
        p.fit_in(Face::Condensed, 32, 376, 13, 560, links, CONTROL_LABEL);
        p.text_right(Face::Condensed, 776, 397, 13, self.station_hint(id), INK2);
    }
    /// What Select does on a Chain station.
    pub(super) fn station_hint(&self, id: u32) -> &'static str {
        let stop =
            super::patch_menu::Plug::of_node(id).is_some_and(|plug| self.plugins().contains(&plug));
        if stop {
            "Select: Controls  ·  Shift+Select: On/Off  ·  Routing › adds or takes out"
        } else {
            "Select: Add, connect"
        }
    }
    /// Chain's Modulation line under the diagram: Drift, Scatter and
    /// Envelope with their On/Off state; Select opens the module.
    pub(super) fn draw_modulation_row(&mut self, p: &mut Painter) {
        let items = self.audio_items();
        if !items.iter().any(|i| matches!(i, Item::ChainModulation(_))) {
            return;
        }
        let active = (!self.patch_ui.on_strip).then(|| self.patch_active());
        let y = 306;
        let end = p.text_in(Face::Condensed, 24, y + 5, 13, "Modulation", CONTROL_LABEL);
        let mut x = end + 16;
        for plug in super::audio_matrix::MODULATION {
            let id = match plug {
                super::patch_menu::Plug::Drift => "motion_tides_enabled",
                super::patch_menu::Plug::Scatter => "motion_marbles_enabled",
                _ => "envelope_enabled",
            };
            let on = self.get(id) > 0.;
            let item = Item::ChainModulation(plug);
            let focused = active == Some(item);
            let name = plug.name();
            let state = if on { "On" } else { "Off" };
            let name_w = p.width_in(Face::Condensed, &name, 16).ceil() as i32;
            let state_w = p.width_in(Face::Condensed, state, 13).ceil() as i32;
            let r = Rect(x, y, 30 + name_w + 8 + state_w + 12, 26);
            p.round_rect(r, 3, CAP_EDGE);
            p.round_rect(Rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2), 2, CAP);
            let (cx, cy) = ((x + 15) as f32, (y + 13) as f32);
            if on {
                p.disc_aa(cx, cy, 4.5, BLUE);
            } else {
                p.circle(cx, cy, 4.5, 1.4, CONTROL_LABEL);
            }
            p.text_in(
                Face::Condensed,
                x + 28,
                y + 3,
                16,
                &name,
                if focused {
                    VALUE_FOCUS
                } else if on {
                    INK
                } else {
                    INK2
                },
            );
            p.text_in(
                Face::Condensed,
                x + 28 + name_w + 8,
                y + 6,
                13,
                state,
                if on { BLUE } else { CONTROL_LABEL },
            );
            if focused {
                brackets(p, r, VALUE_FOCUS);
            }
            self.rack_hit(r, item);
            x = r.0 + r.2 + 10;
        }
    }
    pub(super) fn draw_routing_view(&mut self, p: &mut Painter) -> bool {
        if self.audio_ui.chain.existing {
            self.draw_chain_inventory(p);
            return true;
        }
        let g = self.audio_graph();
        if self.audio_ui.channels {
            return false;
        }
        if self.audio_ui.module.is_none() && (g.enabled || self.audio_ui.draft) {
            return false;
        }
        self.draw_routing_band(p);
        if self.audio_ui.module.is_none() {
            let ids = [0, 1, 3, 4, 5, 6, 7, 8, OUTPUT];
            // The fixed chain, centred in the page: names above the signal
            // line, quiet names and hollow nodes for modules that are off.
            // The same line height as the chain's edit and preview views,
            // so entering Edit or a preview never moves the diagram.
            const LINE: i32 = 187;
            let widths: Vec<i32> = ids
                .iter()
                .map(|id| {
                    (p.width_in(Face::Condensed, &self.route_name(*id), 16)
                        .ceil() as i32
                        + 12)
                        .max(64)
                })
                .collect();
            let extra = (760 - widths.iter().sum::<i32>()) / 9;
            // Each station's name, program, node and Off share its centre;
            // the signal runs from the Grains node to the Out node.
            let centre = |x: i32, width: i32| x - 6 + (width + 2) / 2;
            let first = centre(20, widths[0] + extra);
            let last = centre(
                20 + widths[..8].iter().sum::<i32>() + 8 * extra,
                widths[8] + extra,
            );
            p.line(first, LINE, last, LINE, BLUE);
            let mut x = 20;
            for (id, base_width) in ids.into_iter().zip(widths) {
                let width = base_width + extra;
                let f = !self.patch_ui.on_strip && self.patch_active() == Item::AudioNode(id);
                let on = self.route_on(id);
                let r = Rect(x - 6, LINE - 48, width + 2, 82);
                self.rack_hit(r, Item::AudioNode(id));
                let cx = centre(x, width);
                p.fit_centered(
                    Face::Condensed,
                    cx,
                    LINE - 41,
                    16,
                    width - 4,
                    &self.route_name(id),
                    if f {
                        VALUE_FOCUS
                    } else if on {
                        INK
                    } else {
                        INK2
                    },
                );
                p.fit_centered(
                    Face::Condensed,
                    cx,
                    LINE - 24,
                    13,
                    width - 4,
                    &self.node_subtitle(&g, id),
                    CONTROL_LABEL,
                );
                if on {
                    p.disc_aa(cx as f32, LINE as f32, 5., BLUE);
                } else {
                    p.disc_aa(cx as f32, LINE as f32, 5., BACKGROUND);
                    p.circle(cx as f32, LINE as f32, 5., 1.4, CONTROL_LABEL);
                    p.fit_centered(
                        Face::Condensed,
                        cx,
                        LINE + 12,
                        13,
                        width - 4,
                        "Off",
                        CONTROL_LABEL,
                    );
                }
                if f {
                    brackets(p, r, VALUE_FOCUS);
                }
                x += width;
            }
            if let (false, Item::AudioNode(id)) = (self.patch_ui.on_strip, self.patch_active()) {
                // The fixed chain feeds each station from the one before it.
                let at = ids.iter().position(|i| *i == id).unwrap_or(0);
                let from = at.checked_sub(1).map(|i| self.route_name(ids[i]));
                let to = ids.get(at + 1).map(|i| self.route_name(*i));
                let links = format!(
                    "From {}     To {}",
                    from.unwrap_or_else(|| "—".into()),
                    to.unwrap_or_else(|| "—".into())
                );
                self.draw_station_panel(p, id, &links);
            }
            self.draw_modulation_row(p);
            self.draw_chain_preview_footer(p);
            return true;
        }
        let id = self.audio_ui.module.unwrap();
        let active = self.patch_active();
        let picking = self.audio_ui.armed.is_some() || self.audio_ui.incoming.is_some();
        let title = if self.audio_ui.pair.is_some() {
            let (s, d) = self.audio_ui.pair.unwrap();
            format!(
                "{} → {}",
                self.route_name(s),
                self.route_name(if d == 0 { OUTPUT } else { d })
            )
        } else if picking {
            format!(
                "{} {}",
                if self.audio_ui.incoming.is_some() {
                    "Input to"
                } else {
                    "Send from"
                },
                self.route_name(id)
            )
        } else {
            self.route_name(id)
        };
        p.fit_in(Face::Bold, 24, 100, 20, 332, &title, INK);
        let items = self.audio_items();
        let at = items.iter().position(|i| *i == active).unwrap_or(0);
        let first = at.saturating_sub(6);
        let mut picture = None;
        for (row, item) in items.iter().skip(first).take(8).enumerate() {
            let y = 140 + row as i32 * 29;
            let r = Rect(22, y, 326, 27);
            let focus = *item == active;
            let (label, value) = match *item {
                Item::AudioDetail(4) => ("Controls ›".into(), String::new()),
                Item::AudioDetail(6) if id == OUTPUT => ("Add before Out…".into(), String::new()),
                Item::AudioDetail(6) => ("Add after…".into(), String::new()),
                Item::AudioDetail(7) => ("Add beside…".into(), String::new()),
                Item::AudioDetail(8) => ("Take out of chain".into(), String::new()),
                Item::AudioDetail(5) => ("+ Input from…".into(), String::new()),
                Item::AudioOut(..) => ("+ Send to…".into(), String::new()),
                Item::AudioRemove(n) => (format!("Delete {}", self.route_name(n)), String::new()),
                Item::AudioConn(s, d) => {
                    if focus {
                        picture = Some((s, d, false));
                    }
                    (
                        format!(
                            "{} {}",
                            if s == id { "To" } else { "From" },
                            self.route_name(if s == id {
                                if d == 0 {
                                    OUTPUT
                                } else {
                                    d
                                }
                            } else {
                                s
                            })
                        ),
                        self.route_pair_label(&g, s, d),
                    )
                }
                Item::AudioNode(n) | Item::AudioShelf(n) => {
                    let (s, d) = if let Some(dest) = self.audio_ui.incoming {
                        (n, if dest == OUTPUT { 0 } else { dest })
                    } else {
                        (id, if n == OUTPUT { 0 } else { n })
                    };
                    if focus {
                        picture = Some((s, d, true));
                    }
                    (
                        self.route_name(n),
                        if g.pair_routes(s, d).is_empty() {
                            String::new()
                        } else {
                            self.route_pair_label(&g, s, d)
                        },
                    )
                }
                Item::AudioDetail(0) => (
                    "Level  A".into(),
                    format!("{:.0}%", self.audio_gain() * 100.),
                ),
                Item::AudioDetail(1) => {
                    let (s, d) = self.audio_ui.pair.unwrap();
                    (
                        "Tap".into(),
                        match crate::audio_graph::pair_shape(s, &g.pair_routes(s, d)) {
                            PairShape::Stereo => "Mix",
                            PairShape::OutAux => "Out/Aux",
                            PairShape::Custom => "Custom",
                        }
                        .into(),
                    )
                }
                Item::AudioDetail(2) => ("Channels ›".into(), String::new()),
                Item::AudioDetail(3) => ("Remove".into(), String::new()),
                _ => (String::new(), String::new()),
            };
            if focus {
                p.round_rect(r, 3, AMBER_WASH);
                brackets(p, r, VALUE_FOCUS);
            }
            p.fit_in(
                Face::Condensed,
                r.0 + 8,
                y + 5,
                16,
                188,
                &label,
                if focus { VALUE_FOCUS } else { INK2 },
            );
            p.text_right(
                Face::Bold,
                r.0 + r.2 - 8,
                y + 5,
                16,
                &value,
                if focus { VALUE_FOCUS } else { INK },
            );
            self.rack_hit(r, *item);
        }
        if let Some((s, d)) = self.audio_ui.pair {
            picture = Some((s, d, false));
        }
        self.route_local_picture(p, picture);
        if self.audio_ui.pair.is_some() {
            let v = self.audio_gain().clamp(-1., 1.);
            p.line(32, 285, 332, 285, TRACK);
            p.line(182, 280, 182, 290, INK3);
            p.line(182, 285, 182 + (v * 150.) as i32, 285, VALUE_FOCUS);
            p.rect(Rect(179 + (v * 150.) as i32, 279, 6, 12), INK);
            p.text_in(
                Face::Condensed,
                32,
                304,
                13,
                "A fader: −100 to +100% · Turn: no limit",
                CONTROL_LABEL,
            );
        }
        if items.len() > 8 {
            p.text_in(
                Face::Condensed,
                28,
                378,
                13,
                &format!("{} / {}", at + 1, items.len()),
                CONTROL_LABEL,
            );
        }
        p.fit_in(
            Face::Condensed,
            24,
            402,
            13,
            750,
            if self.audio_ui.grab.is_some() {
                "Turn: level   Select: Keep   Esc: Cancel"
            } else if picking {
                "Turn: Preview   Select: Connect   Esc: Back"
            } else {
                "Select: Open / Edit   Esc: Back"
            },
            INK2,
        );
        true
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::panel_tests::Panel;
    use super::*;
    /// Navigate the new Routing levels for older domain-specific journeys.
    /// Uses only the actual dispatcher; never inserts controls or writes state.
    pub(in crate::app) fn prepare_focus(p: &mut Panel, item: Item) {
        if p.app.patch_ui.page != AUDIO_MATRIX {
            // On a module's face, its actions are behind its Chain button.
            let button = p
                .app
                .module_body()
                .into_iter()
                .find(|i| matches!(i, Item::ChainButton(_)));
            let action = matches!(
                item,
                Item::AudioDetail(_)
                    | Item::AudioConn(..)
                    | Item::AudioOut(..)
                    | Item::AudioRemove(_)
            );
            let chain = matches!(
                item,
                Item::AudioNode(_)
                    | Item::AudioShelf(_)
                    | Item::AudioAdd
                    | Item::Chain(_)
                    | Item::ChainModulation(_)
            );
            match button {
                Some(button) if action => {
                    turn_to(p, button);
                    p.events(&[(7, 0)]);
                }
                _ if chain && p.app.patch_ui.module_nav => {
                    // Chain's own controls: back to its stop and in.
                    super::super::patch_menu::tests::to_bar(p);
                    super::super::patch_menu::tests::focus(p, Item::ChainTab);
                    p.events(&[(7, 0)]);
                }
                _ => return,
            }
        }
        if matches!(
            item,
            Item::Setting(_) | Item::MotionTrigger | Item::FxGesture(_)
        ) && p.app.audio_ui.module.is_some()
        {
            turn_to(p, Item::AudioDetail(4));
            p.events(&[(7, 0)]);
            return;
        }
        if p.app.page_items(AUDIO_MATRIX).contains(&item) {
            return;
        }
        if matches!(item, Item::AudioDetail(0..=3))
            && matches!(p.app.patch_active(), Item::AudioConn(..))
        {
            p.events(&[(7, 0), (7, 0)]);
            return;
        }
        let node = match item {
            Item::AudioOut(n, _) | Item::AudioRemove(n) | Item::AudioConn(n, _) => Some(n),
            _ => None,
        };
        for _ in 0..5 {
            if p.app.audio_ui.module.is_none() {
                break;
            }
            p.events(&[(14, 0)]);
        }
        if p.app.patch_ui.page != AUDIO_MATRIX {
            // Escape from a module's actions returned to its face.
            super::super::patch_menu::tests::to_bar(p);
            super::super::patch_menu::tests::focus(p, Item::ChainTab);
            p.events(&[(7, 0)]);
        }
        if p.app.audio_ui.chain.existing {
            p.events(&[(14, 0)]);
        }
        if matches!(item, Item::AudioShelf(_)) {
            turn_to(p, Item::Chain(5));
            p.events(&[(7, 0)]);
        }
        if let Some(id) = node {
            if !p.app.audio_items().contains(&Item::AudioNode(id)) {
                turn_to(p, Item::Chain(5));
                p.events(&[(7, 0)]);
            }
            let tile = if p.app.audio_items().contains(&Item::AudioNode(id)) {
                Item::AudioNode(id)
            } else {
                Item::AudioShelf(id)
            };
            turn_to(p, tile);
            p.events(&[(7, 0)]);
            if p.app.patch_ui.page != AUDIO_MATRIX {
                // A playing module's station opens its face; its Chain
                // button opens its actions and connections.
                turn_to(p, Item::ChainButton(id));
                p.events(&[(7, 0)]);
            }
        }
    }
    fn turn_to(p: &mut Panel, item: Item) {
        let items = p.app.page_items(p.app.patch_ui.page);
        let a = items
            .iter()
            .position(|i| *i == p.app.patch_active())
            .unwrap();
        let b = items
            .iter()
            .position(|i| *i == item)
            .unwrap_or_else(|| panic!("{item:?} missing in {items:?}"));
        p.events(&[(5, (b as i32 - a as i32) as i8 as u8)]);
        assert_eq!(p.app.patch_active(), item);
    }
    fn shot(p: &mut Panel, name: &str) {
        p.app.render(&mut p.painter);
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.painter
                .png(&std::path::PathBuf::from(dir).join(format!("routing-{name}.png")))
                .unwrap();
        }
    }
    /// A station's actions: a playing module's station opens its face,
    /// whose Chain button opens them; Add after is focused.
    fn actions(p: &mut Panel, node: u32) {
        super::super::patch_menu::tests::focus(p, Item::AudioNode(node));
        p.events(&[(7, 0)]);
        if p.app.patch_ui.page != AUDIO_MATRIX {
            turn_to(p, Item::ChainButton(node));
            p.events(&[(7, 0)]);
        }
    }
    #[test]
    fn routing_dispatcher_fixed_draft_connections_and_exact_cancel() {
        let mut p = super::super::patch_menu::tests::modules();
        super::super::patch_menu::tests::open(&mut p, 11);
        let before = p.app.shared.clone();
        shot(&mut p, "fixed");
        turn_to(&mut p, Item::AudioNode(1));
        p.events(&[(7, 0)]);
        assert_eq!(
            p.app.current_plug(),
            Some(super::super::patch_menu::Plug::Resonate(1)),
            "the station opens its stop"
        );
        turn_to(&mut p, Item::ChainButton(1));
        p.events(&[(7, 0)]);
        assert_eq!(p.app.patch_active(), Item::AudioDetail(6));
        shot(&mut p, "connections");
        let old = p.painter.pixels.clone();
        let mut fresh = Painter::new().unwrap();
        p.app.render(&mut fresh);
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            fresh
                .png(&std::path::PathBuf::from(dir).join("routing-connections-fresh.png"))
                .unwrap();
        }
        assert_eq!(
            &old[55 * 800 * 4..418 * 800 * 4],
            &fresh.pixels[55 * 800 * 4..418 * 800 * 4],
            "retained connection pixels"
        );
        // Controls leads back to the face, at its Chain button.
        turn_to(&mut p, Item::AudioDetail(4));
        p.events(&[(7, 0)]);
        assert_eq!(p.app.patch_active(), Item::ChainButton(1));
        p.events(&[(7, 0)]);
        assert!(p.app.module_actions_open());
        turn_to(&mut p, Item::AudioOut(1, false));
        p.events(&[(7, 0)]);
        turn_to(&mut p, Item::AudioNode(8));
        shot(&mut p, "destination");
        assert_eq!(p.app.shared, before);
        p.events(&[(7, 0)]);
        assert!(p.app.audio_ui.grab.is_some());
        p.events(&[(5, 35)]);
        shot(&mut p, "level");
        assert!((p.app.audio_gain() - 1.35).abs() < 0.001);
        p.events(&[(14, 0)]);
        assert_eq!(p.app.shared, before);
        assert_eq!(p.app.patch_active(), Item::AudioOut(1, false));
        turn_to(&mut p, Item::AudioDetail(5));
        p.events(&[(7, 0)]);
        turn_to(&mut p, Item::AudioNode(5));
        shot(&mut p, "source");
        p.events(&[(14, 0)]);
        assert_eq!(p.app.patch_active(), Item::AudioDetail(5));
        p.events(&[(14, 0)]);
        assert_eq!(
            p.app.patch_active(),
            Item::ChainButton(1),
            "back on the face"
        );
        p.events(&[(7, 0)]);
        turn_to(&mut p, Item::AudioConn(1, 3));
        p.events(&[(7, 0), (5, 1), (5, 255), (7, 0), (14, 0), (14, 0)]);
        shot(&mut p, "matrix");
        assert!(p.app.audio_graph().enabled);
        actions(&mut p, 1);
        turn_to(&mut p, Item::AudioConn(1, 3));
        p.events(&[(7, 0), (7, 0)]);
        turn_to(&mut p, Item::AudioDetail(2));
        p.events(&[(7, 0)]);
        shot(&mut p, "channels");
        p.events(&[(7, 0), (5, 20), (14, 0)]);
        assert_eq!(
            p.app.audio_graph().gain(
                crate::audio_graph::Port {
                    node: 1,
                    channel: 0
                },
                crate::audio_graph::Port {
                    node: 3,
                    channel: 0
                }
            ),
            1.
        );
        p.events(&[(14, 0)]);
        assert_eq!(p.app.patch_active(), Item::AudioDetail(2));
        p.events(&[(14, 0)]);
        assert_eq!(p.app.patch_active(), Item::AudioConn(1, 3));
    }
    #[test]
    fn incoming_zero_returns_to_input_and_feedback_previews_cancel_exactly() {
        let mut p = super::super::patch_menu::tests::modules();
        super::super::patch_menu::tests::open(&mut p, 11);
        let mut shared = p.app.shared.clone();
        shared
            .graph
            .get_or_insert_with(Default::default)
            .replace_pair(1, 3, &[(0, 0, 1.35), (1, 1, 1.35), (0, 1, 0.25)]);
        p.app
            .write_shared(crate::device::tests::matrix_disk_roundtrip(&shared));
        let original = p.app.shared.clone();
        actions(&mut p, 3);
        turn_to(&mut p, Item::AudioConn(1, 3));
        p.events(&[(7, 0), (5, 156), (5, 221)]); // -100%, then -35%.
        assert_eq!(p.app.audio_gain(), 0.);
        shot(&mut p, "incoming-custom-zero-grab");
        p.events(&[(14, 0)]);
        assert_eq!(p.app.shared, original, "cancel restores exact custom gains");
        p.events(&[(7, 0), (5, 156), (5, 221), (7, 0)]);
        assert!(p.app.audio_graph().pair_routes(1, 3).is_empty());
        assert_eq!(p.app.audio_ui.module, Some(3));
        assert_eq!(p.app.patch_active(), Item::AudioDetail(5));
        shot(&mut p, "incoming-zero");
        p.events(&[(7, 0)]);
        turn_to(&mut p, Item::AudioNode(1));
        p.events(&[(7, 0), (7, 0)]);
        turn_to(&mut p, Item::AudioDetail(2));
        p.events(&[(7, 0)]);
        for (sc, dc) in [(0, 0), (1, 1)] {
            turn_to(&mut p, Item::AudioChannel(sc, dc));
            p.events(&[(7, 0), (5, 156), (7, 0)]);
        }
        assert_eq!(p.app.audio_ui.module, Some(3));
        assert_eq!(p.app.patch_active(), Item::AudioDetail(5));
        assert!(!p.app.audio_ui.channels);
        assert!(p.app.audio_ui.pair.is_none());
        // Restore the forward path through the same production input picker.
        p.events(&[(7, 0)]);
        turn_to(&mut p, Item::AudioNode(1));
        p.events(&[(7, 0), (7, 0), (14, 0)]);
        turn_to(&mut p, Item::AudioOut(3, false));
        let before = p.app.shared.clone();
        p.events(&[(7, 0)]);
        turn_to(&mut p, Item::AudioNode(1));
        shot(&mut p, "feedback-preview");
        assert_eq!(p.app.shared, before);
        p.events(&[(7, 0), (5, 25), (14, 0)]);
        assert_eq!(
            p.app.shared, before,
            "cancel new feedback restores Shared exactly"
        );
        p.events(&[(7, 0)]);
        turn_to(&mut p, Item::AudioNode(1));
        p.events(&[(7, 0), (7, 0), (14, 0)]);
        assert_eq!(p.app.patch_active(), Item::AudioConn(3, 1));
        shot(&mut p, "feedback-return-lane");
        let kept = p.app.shared.clone();
        p.events(&[(7, 0), (5, 25), (14, 0)]);
        assert_eq!(
            p.app.shared, kept,
            "cancel existing feedback restores Shared exactly"
        );
    }
}
