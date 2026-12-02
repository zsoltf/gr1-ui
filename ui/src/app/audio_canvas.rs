use super::patch_root::*;
use super::rack::*;
use super::*;
use crate::audio_graph::Graph;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Focus {
    Mode(usize),
    Add,
    Tile(u32),
    Remove(u32),
    Out(u32, bool),
    Conn(u32, u32),
    Shelf(u32),
}

#[derive(Clone, Default)]
pub(super) struct View {
    pub focus: Option<Focus>,
    /// Source module armed for patching, and the destination now focused.
    pub armed: Option<u32>,
    pub candidate: Option<u32>,
    /// Connection detail open: inner stop 0 Level, 1 Tap, 2 Channels, 3 Remove.
    pub detail: Option<usize>,
    pub grabbed: bool,
    /// Channel detail open, with the focused (source channel, destination channel).
    pub channels: Option<(u32, u32)>,
}

pub(super) const OUTPUT: u32 = u32::MAX;
const CANVAS: Rect = Rect(16, 92, 768, 206);

/// One module pair: every channel route between them.
#[derive(Clone)]
struct Edge {
    from: u32,
    to: u32,
    routes: Vec<(u32, u32, f32)>,
}
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Stereo(f32),
    OutAux(f32),
    Custom(f32),
}
impl Edge {
    fn shape(&self) -> Shape {
        let level = crate::audio_graph::pair_level(&self.routes);
        match crate::audio_graph::pair_shape(self.from, &self.routes) {
            crate::audio_graph::PairShape::Stereo => Shape::Stereo(level),
            crate::audio_graph::PairShape::OutAux => Shape::OutAux(level),
            crate::audio_graph::PairShape::Custom => Shape::Custom(level),
        }
    }
    fn level_text(&self) -> String {
        match self.shape() {
            Shape::Stereo(g) => format!("{:.0}%", g * 100.),
            Shape::OutAux(g) => format!("{:.0}%", g * 100.),
            Shape::Custom(_) => "Custom".into(),
        }
    }
}

#[derive(Clone)]
struct Chip {
    r: Rect,
    text: String,
    rank: u8,
    custom: bool,
    key: (u32, u32),
}
#[derive(Clone)]
struct Layout {
    order: Vec<u32>,
    chips: Vec<Chip>,
    tiles: BTreeMap<u32, Rect>,
    shelf: Vec<(u32, Rect)>,
    edges: Vec<Edge>,
    names: BTreeMap<u32, String>,
    markers: Vec<(i32, i32, String)>,
    paths: BTreeMap<(u32, u32), Vec<(f32, f32)>>,
    preview: Option<Vec<(f32, f32)>>,
    highlight: (BTreeSet<u32>, BTreeSet<u32>),
    /// Names may use their column's whole width, not only the tile.
    label_widths: BTreeMap<u32, i32>,
}

/// Mix follows the station dot; Resonate Out/Aux keeps a distinct lower send.
fn out_jack_y(node: u32, r: Rect, out_aux: bool) -> f32 {
    if matches!(node, 1 | 2) && out_aux {
        r.1 as f32 + r.3 as f32 * 0.76
    } else {
        (r.1 + r.3 / 2) as f32
    }
}
// Names and program labels sit above the station wire, outside its old hit
// box, at the plain Routing view's heights so entering Edit keeps them still.
fn station_label_y(r: Rect) -> i32 {
    r.1 + r.3 / 2 - if r.3 >= 40 { 41 } else { 26 }
}
fn station_bounds(r: Rect) -> Rect {
    let y = station_label_y(r);
    Rect(r.0, y, r.2, r.1 + r.3 - y)
}
fn channel_name(node: u32, ch: u32) -> &'static str {
    let _ = node;
    ["L", "R", "Out", "Aux"][ch.min(3) as usize]
}

pub(super) struct Cache {
    routes: Vec<crate::audio_graph::Route>,
    ids: Vec<u32>,
    focus: String,
    layout: Rc<Layout>,
}
impl Cache {
    pub(super) fn navigation(&self, g: &Graph) -> Option<Vec<u32>> {
        let same_nodes = self
            .ids
            .iter()
            .copied()
            .filter(|id| *id >= 9)
            .eq(g.numberz.iter().map(|n| n.id));
        let same_routes = self.routes.len() == g.routes.len()
            && self.routes.iter().zip(&g.routes).all(|(a, b)| {
                a.source.node == b.source.node && a.destination.node == b.destination.node
            });
        (same_nodes && same_routes).then(|| self.layout.order.clone())
    }
}
#[cfg(test)]
impl Cache {
    pub(super) fn identity(&self) -> usize {
        Rc::as_ptr(&self.layout) as usize
    }
    pub(super) fn station_labels_clear(&self) -> bool {
        self.layout.tiles.values().all(|r| {
            let label = Rect(
                r.0,
                station_label_y(*r),
                r.2,
                if r.3 >= 40 { 36 } else { 18 },
            );
            self.layout.chips.iter().all(|c| {
                let overlap = c.r.intersection(label);
                overlap.2 == 0 || overlap.3 == 0
            }) && self.layout.paths.values().flatten().all(|&(x, y)| {
                x < label.0 as f32
                    || x >= (label.0 + label.2) as f32
                    || y < label.1 as f32
                    || y >= (label.1 + label.3) as f32
            })
        })
    }
    pub(super) fn cables_within_canvas(&self) -> bool {
        self.layout
            .paths
            .values()
            .chain(self.layout.preview.iter())
            .flatten()
            .all(|&(x, y)| {
                x.is_finite()
                    && y.is_finite()
                    && (20. ..=780.).contains(&x)
                    && (96. ..=294.).contains(&y)
            })
    }
}
fn topology(g: &Graph) -> (BTreeMap<u32, i32>, Vec<Edge>, BTreeMap<u32, String>) {
    let mut names: BTreeMap<_, _> = g
        .nodes()
        .into_iter()
        .map(|(id, _, name)| (id, name))
        .collect();
    names.insert(0, "Grains".into());
    names.insert(OUTPUT, "Out".into());
    let mut pairs: BTreeMap<(u32, u32), Vec<(u32, u32, f32)>> = BTreeMap::new();
    for r in &g.routes {
        pairs
            .entry((
                r.source.node,
                if r.destination.node == 0 {
                    OUTPUT
                } else {
                    r.destination.node
                },
            ))
            .or_default()
            .push((r.source.channel, r.destination.channel, r.gain));
    }
    let edges: Vec<_> = pairs
        .into_iter()
        .map(|((from, to), routes)| Edge { from, to, routes })
        .collect();
    let mut used: BTreeSet<_> = edges.iter().flat_map(|e| [e.from, e.to]).collect();
    used.insert(0);
    used.insert(OUTPUT);
    let mut state = BTreeMap::new();
    let mut order = vec![];
    let mut back = BTreeSet::new();
    fn visit(
        n: u32,
        edges: &[Edge],
        state: &mut BTreeMap<u32, u8>,
        order: &mut Vec<u32>,
        back: &mut BTreeSet<(u32, u32)>,
    ) {
        state.insert(n, 1);
        for e in edges.iter().filter(|e| e.from == n) {
            match state.get(&e.to).copied().unwrap_or(0) {
                0 => visit(e.to, edges, state, order, back),
                1 => {
                    back.insert((n, e.to));
                }
                _ => {}
            }
        }
        state.insert(n, 2);
        order.push(n);
    }
    for id in &used {
        if !state.contains_key(id) {
            visit(*id, &edges, &mut state, &mut order, &mut back);
        }
    }
    let mut depth = BTreeMap::from([(0, 0)]);
    for id in order.into_iter().rev() {
        let d = *depth.entry(id).or_insert(if id == 0 { 0 } else { 1 });
        for e in edges
            .iter()
            .filter(|e| e.from == id && !back.contains(&(e.from, e.to)))
        {
            let next = depth.entry(e.to).or_insert(0);
            *next = (*next).max(d + 1);
        }
    }
    let max = depth
        .iter()
        .filter(|(id, _)| **id != OUTPUT)
        .map(|(_, d)| *d)
        .max()
        .unwrap_or(0);
    depth.insert(OUTPUT, max + 1);
    (depth, edges, names)
}
pub(super) fn order(g: &Graph) -> Vec<u32> {
    let (depth, _, _) = topology(g);
    ordered(&depth, g)
}
fn ordered(depth: &BTreeMap<u32, i32>, g: &Graph) -> Vec<u32> {
    let mut nodes: Vec<_> = depth.iter().map(|(&id, &d)| (id, d)).collect();
    nodes.sort_by_key(|&(id, d)| (d, id));
    let mut ordered: Vec<_> = nodes.into_iter().map(|(id, _)| id).collect();
    ordered.extend(
        g.nodes()
            .into_iter()
            .map(|n| n.0)
            .filter(|id| !ordered.contains(id))
            .collect::<Vec<_>>(),
    );
    ordered
}

fn path_points(
    depth: &BTreeMap<u32, i32>,
    a: Rect,
    b: Rect,
    from: u32,
    to: u32,
    out_aux: bool,
    lane: f32,
) -> Vec<(f32, f32)> {
    // Offscreen endpoints continue at the canvas edge, including shelf previews.
    // Keep room for the widest cable/halo; the draw clip also confines AA pixels.
    let bound = |(x, y): (f32, f32)| (x.clamp(20., 780.), y.clamp(96., 294.));
    let p0 = bound(((a.0 + a.2) as f32 + 4., out_jack_y(from, a, out_aux)));
    let p1 = bound((b.0 as f32 - 4., (b.1 + b.3 / 2) as f32));
    let back = depth[&to] <= depth[&from];
    let wrap = !back && p1.0 <= p0.0;
    let skip = !back && !wrap && depth[&to] > depth[&from] + 1;
    if skip {
        // A forward skip (a dry path) bends under the stations it passes with
        // the same rounded bends as a parallel branch.
        let y = lane.max(p0.1.max(p1.1) + 20.);
        let dx = 28f32.min((p1.0 - p0.0) / 4.);
        let bend = |a: (f32, f32), b: (f32, f32)| {
            (0..=12).map(move |k| {
                let t = k as f32 / 12.;
                let u = 1. - t;
                let mx = (a.0 + b.0) / 2.;
                (
                    u * u * u * a.0 + 3. * u * u * t * mx + 3. * u * t * t * mx + t * t * t * b.0,
                    u * u * u * a.1 + 3. * u * u * t * a.1 + 3. * u * t * t * b.1 + t * t * t * b.1,
                )
            })
        };
        return bend(p0, (p0.0 + dx, y))
            .chain(bend((p1.0 - dx, y), p1))
            .map(bound)
            .collect();
    }
    if back || wrap {
        let y = if back {
            (CANVAS.1 + CANVAS.3 - 10) as f32
        } else {
            ((a.1 + a.3).max(b.1 - 14) as f32 + 7.).min(b.1 as f32 - 7.)
        };
        return vec![
            p0,
            (p0.0 + 2., p0.1),
            (p0.0 + 2., y),
            (p1.0 - 2., y),
            (p1.0 - 2., p1.1),
            p1,
        ]
        .into_iter()
        .map(bound)
        .collect();
    }
    let dx = ((p1.0 - p0.0) * 0.5).max(0.);
    (0..=24)
        .map(|k| {
            let t = k as f32 / 24.;
            let u = 1. - t;
            (
                u * u * u * p0.0
                    + 3. * u * u * t * (p0.0 + dx)
                    + 3. * u * t * t * (p1.0 - dx)
                    + t * t * t * p1.0,
                u * u * u * p0.1 + 3. * u * u * t * p0.1 + 3. * u * t * t * p1.1 + t * t * t * p1.1,
            )
        })
        .collect()
}
fn prepare_chips(
    p: &mut Painter,
    tiles: &BTreeMap<u32, Rect>,
    edges: &[Edge],
    paths: &BTreeMap<(u32, u32), Vec<(f32, f32)>>,
    depth: &BTreeMap<u32, i32>,
    m: &View,
    highlight: &(BTreeSet<u32>, BTreeSet<u32>),
    silent_sources: &BTreeSet<u32>,
) -> Vec<Chip> {
    let mut chips = vec![];
    let mut result = vec![];
    for e in edges {
        let Some(pts) = paths.get(&(e.from, e.to)) else {
            continue;
        };
        if !tiles.contains_key(&e.from) || !tiles.contains_key(&e.to) {
            continue;
        }
        let selected = m.focus == Some(Focus::Conn(e.from, e.to));
        let rank = if selected {
            2
        } else if (highlight.0.contains(&e.from) && highlight.0.contains(&e.to))
            || (highlight.1.contains(&e.from) && highlight.1.contains(&e.to))
        {
            1
        } else {
            0
        };
        let shape = e.shape();
        if !selected && matches!(shape,Shape::Stereo(g) if g==1.) {
            continue;
        }
        let p0 = pts[0];
        let p1 = *pts.last().unwrap();
        let fan_in = edges.iter().filter(|x| x.to == e.to).count();
        let fan_out = edges.iter().filter(|x| x.from == e.from).count();
        let mid = if depth[&e.to] <= depth[&e.from] || p1.0 <= p0.0 {
            ((pts[2].0 + pts[3].0) / 2., pts[2].1)
        } else if fan_in > 1 && fan_in >= fan_out {
            (f32::NAN, p0.1)
        } else {
            (f32::INFINITY, p1.1)
        };
        let text = if selected && m.grabbed {
            format!("{:.0}%", crate::audio_graph::pair_level(&e.routes) * 100.)
        } else {
            let label = e.level_text();
            if matches!(shape, Shape::OutAux(_)) && silent_sources.contains(&e.from) {
                format!("{label} · silent")
            } else {
                label
            }
        };
        chips.push((
            mid,
            text,
            rank,
            matches!(shape, Shape::Custom(_)),
            (e.from, e.to),
        ));
    }
    let mut placed: Vec<Rect> = vec![];
    let blockers: Vec<Rect> = tiles.values().copied().map(station_bounds).collect();
    chips.sort_by_key(|c| c.2 == 2);
    for (mid, text, rank, custom, key) in chips {
        let w = p.width_in(Face::Condensed, &text, 13).ceil() as i32 + 12;
        let x = if mid.0.is_nan() {
            tiles.get(&key.0).map_or(0, |a| a.0 + a.2 + 9)
        } else if mid.0.is_infinite() {
            tiles.get(&key.1).map_or(0, |b| b.0 - 9 - w)
        } else {
            mid.0 as i32 - w / 2
        };
        let mut r = Rect(x, mid.1 as i32 - 10, w, 20);
        let hit = |r: Rect, others: &[Rect]| {
            others
                .iter()
                .any(|o| r.0 < o.0 + o.2 && o.0 < r.0 + r.2 && r.1 < o.1 + o.3 && o.1 < r.1 + r.3)
        };
        // Chips may move along the canvas, but never cover a module name/jack.
        let clear = |r: Rect| !hit(r, &placed) && !hit(r, &blockers);
        if !clear(r) || r.0 < 20 || r.0 + r.2 > 780 || r.1 < 94 || r.1 + r.3 > 296 {
            let anchor = r;
            let mut candidates = vec![];
            for y in (94..=276).step_by(22) {
                for x in (20..=780 - r.2).step_by(8) {
                    let c = Rect(x, y, r.2, r.3);
                    if clear(c) {
                        candidates.push(c);
                    }
                }
            }
            if let Some(c) = candidates
                .into_iter()
                .min_by_key(|c| (c.0 - anchor.0).abs() + (c.1 - anchor.1).abs())
            {
                r = c;
            } else if rank != 2 {
                continue;
            }
        }
        if rank == 2 {
            r.0 = r.0.clamp(20, 780 - r.2);
            r.1 = r.1.clamp(94, 276);
        } else if r.1 > 278 {
            continue;
        }
        placed.push(r);
        result.push(Chip {
            r,
            text,
            rank,
            custom,
            key,
        });
    }
    result
}

impl App {
    pub(super) fn node_subtitle(&self, g: &Graph, id: u32) -> String {
        let models = ["Modal", "Sympathetic", "String"];
        match id {
            0 => "Grains".into(),
            OUTPUT => "".into(),
            1 => models[(self.chain_primary_value("rings_model") as usize).min(2)].into(),
            2 => models[(g.second.get("rings_model").unwrap_or(0.) as usize).min(2)].into(),
            3 => ["Comp", "Vactrol", "Follow"]
                [(self.chain_primary_value("post_streams_l_mode") as usize).min(2)]
            .into(),
            6 => crate::numberz::program(self.chain_primary_value("post_numberz_program") as usize)
                .name
                .clone(),
            id if id >= 9 => g
                .numberz
                .iter()
                .find(|n| n.id == id)
                .and_then(|n| n.bank.get("post_numberz_program"))
                .map(|v| crate::numberz::program(v as usize).name.clone())
                .unwrap_or_default(),
            _ => "".into(),
        }
    }

    fn canvas_layout(&self, p: &mut Painter, g: &Graph, m: &View) -> Layout {
        let (depth, edges, names) = topology(g);
        let cached_order = {
            let cache = self.audio_ui.canvas.borrow();
            cache.as_ref().and_then(|c| c.navigation(g))
        };
        let order = cached_order.unwrap_or_else(|| ordered(&depth, g));
        let focus = match m.focus {
            Some(Focus::Tile(id) | Focus::Shelf(id) | Focus::Out(id, _) | Focus::Remove(id)) => {
                Some(id)
            }
            Some(Focus::Conn(s, _)) => Some(s),
            _ => None,
        };
        let focus = m.candidate.or(focus);
        let total_cols = depth.values().max().copied().unwrap_or(1) + 1;
        let per_row = total_cols.min(if focus.is_none() { 10 } else { 6 }).max(1);
        let total_rows = 1;
        let focus_col = focus.and_then(|id| depth.get(&id).copied()).unwrap_or(0);
        let first_col = (focus_col - per_row / 2)
            .max(0)
            .min((total_cols - per_row).max(0));
        let shown_rows = total_rows.min(2);
        let margin = if total_rows > 1 { 24. } else { 0. };
        let pitch = (CANVAS.2 as f32 - margin) / per_row as f32;
        let w = (pitch - 12.).clamp(60., 132.) as i32;
        let band = (CANVAS.3 - 14) / shown_rows;
        let mut columns: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
        for (id, d) in &depth {
            columns.entry(*d).or_default().push(*id);
        }
        // Columns sized by their names when they fit, as the plain Routing
        // view sizes the chain, so names are whole and entering Edit keeps
        // each name where it was; otherwise an even pitch.
        let sized: Vec<f32> = (first_col..first_col + per_row)
            .map(|d| {
                columns
                    .get(&d)
                    .into_iter()
                    .flatten()
                    .map(|id| {
                        let name = names.get(id).map(String::as_str).unwrap_or("");
                        (p.width_in(Face::Condensed, name, 16).ceil() + 12.).max(64.)
                    })
                    .fold(0., f32::max)
            })
            .collect();
        let room = CANVAS.2 as f32 - margin - 8.;
        let fits_names = total_rows == 1 && sized.iter().sum::<f32>() <= room;
        // Whole pixels per column, as the plain view divides its spare room.
        let extra = ((room - sized.iter().sum::<f32>()) / per_row as f32).floor();
        // (left edge, width) of each shown column's tiles and names.
        let column = |d: i32| -> (f32, f32) {
            let i = (d - first_col) as usize;
            if fits_names {
                let start = CANVAS.0 as f32 + margin + 4.;
                let left = start + sized[..i].iter().map(|w| w + extra).sum::<f32>();
                (left, sized[i] + extra)
            } else {
                let centre = CANVAS.0 as f32 + margin + pitch * (i as f32 + 0.5);
                (centre - w as f32 / 2., pitch)
            }
        };
        let mut tiles = BTreeMap::new();
        let mut label_widths = BTreeMap::new();
        let mut markers = vec![];
        if first_col > 0 {
            markers.push((
                18,
                92,
                format!(
                    "‹ {}",
                    depth.iter().filter(|(_, d)| **d < first_col).count()
                ),
            ));
        }
        if first_col + per_row < total_cols {
            markers.push((
                742,
                96,
                format!(
                    "{} ›",
                    depth
                        .iter()
                        .filter(|(_, d)| **d >= first_col + per_row)
                        .count()
                ),
            ));
        }
        for (d, nodes) in &columns {
            let row = 0;
            if *d < first_col || *d >= first_col + per_row {
                continue;
            }
            let count = nodes.len() as i32;
            let fit = |h, gap| count * h + (count - 1) * gap <= band - 8;
            let fits = [(46, 16), (40, 8), (30, 6)]
                .into_iter()
                .find(|(h, gap)| fit(*h, *gap));
            let (h, gap) = fits.unwrap_or((30, 6));
            // Every tile shows when they fit; only an overfull column keeps
            // room for its "+n" markers and scrolls to the focus.
            let capacity = if fits.is_some() {
                nodes.len()
            } else {
                ((band - 20 + gap) / (h + gap)).max(1) as usize
            };
            let destination = if let Some(Focus::Conn(_, d)) = m.focus {
                Some(d)
            } else {
                None
            };
            let at = destination
                .and_then(|id| nodes.iter().position(|n| *n == id))
                .or_else(|| focus.and_then(|id| nodes.iter().position(|n| *n == id)))
                .unwrap_or(0);
            let first = at
                .saturating_sub(capacity / 2)
                .min(nodes.len().saturating_sub(capacity));
            let shown = nodes.len().min(capacity);
            let total = shown as i32 * h + (shown as i32 - 1) * gap;
            let (left, width) = column(*d);
            let x = left as i32;
            let w = if fits_names {
                ((width - 12.) as i32).clamp(52, 132)
            } else {
                w
            };
            let mut y = CANVAS.1 + row * band + (band - total) / 2;
            if first > 0 {
                markers.push((x, y - 13, format!("+{first}")));
            }
            for id in nodes.iter().skip(first).take(capacity) {
                tiles.insert(*id, Rect(x, y, w, h));
                label_widths.insert(*id, (width - 6.) as i32);
                y += h + gap;
            }
            if first + shown < nodes.len() {
                markers.push((x, y - 3, format!("+{}", nodes.len() - first - shown)));
            }
        }
        let unused: Vec<_> = g
            .nodes()
            .into_iter()
            .filter(|(id, _, _)| self.audio_ui.chain.existing && !depth.contains_key(id))
            .collect();
        let widths: Vec<_> = unused
            .iter()
            .map(|(_, _, name)| p.width_in(Face::Condensed, name, 13).ceil() as i32 + 48)
            .collect();
        let at = focus
            .and_then(|id| unused.iter().position(|n| n.0 == id))
            .unwrap_or(0);
        let mut first = 0;
        while first < at && widths[first..=at].iter().sum::<i32>() + (at - first) as i32 * 8 > 640 {
            first += 1;
        }
        let mut shelf = vec![];
        let mut x = 125;
        for (i, (id, _, _)) in unused.iter().enumerate().skip(first) {
            let wd = widths[i];
            if x + wd > 768 {
                break;
            }
            shelf.push((*id, Rect(x, 306, wd, 24)));
            x += wd + 8;
        }
        if first > 0 {
            markers.push((24, 328, format!("‹ {first} earlier")));
        }
        if first + shelf.len() < unused.len() {
            markers.push((
                740,
                328,
                format!("{} ›", unused.len() - first - shelf.len()),
            ));
        }
        let ghost = |id: u32| {
            let d = depth[&id];
            let row = 0;
            if d < first_col {
                Rect(20, 94, 1, 1)
            } else if d >= first_col + per_row {
                Rect(776, 286, 1, 1)
            } else {
                let (left, width) = column(d);
                let x = (left + width / 2.) as i32;
                Rect(x, CANVAS.1 + row * band + band - 10, 1, 1)
            }
        };
        let mut paths = BTreeMap::new();
        let mut hidden_left = BTreeSet::new();
        let mut hidden_right = BTreeSet::new();
        for e in &edges {
            if !tiles.contains_key(&e.from) && !tiles.contains_key(&e.to) {
                continue;
            }
            let a = tiles.get(&e.from).copied().unwrap_or_else(|| ghost(e.from));
            let b = tiles.get(&e.to).copied().unwrap_or_else(|| ghost(e.to));
            let points = if !tiles.contains_key(&e.to)
                && depth[&e.to] >= first_col + per_row
                && depth[&e.to] > depth[&e.from]
            {
                let y = out_jack_y(e.from, a, matches!(e.shape(), Shape::OutAux(_)));
                hidden_right.insert(e.to);
                vec![((a.0 + a.2) as f32, y), (780., y)]
            } else if !tiles.contains_key(&e.from)
                && depth[&e.from] < first_col
                && depth[&e.from] < depth[&e.to]
            {
                let y = (b.1 + b.3 / 2) as f32;
                hidden_left.insert(e.from);
                vec![(20., y), (b.0 as f32, y)]
            } else {
                // A skip runs just below the stations it passes, clear of
                // their names and focus marks.
                let (lo, hi) = (depth[&e.from], depth[&e.to]);
                let lane = tiles
                    .iter()
                    .filter(|(id, _)| depth.get(id).is_some_and(|d| *d > lo && *d < hi))
                    .map(|(_, r)| r.1 + r.3 + 10)
                    .max()
                    .unwrap_or(CANVAS.1 + CANVAS.3 - 12)
                    .min(CANVAS.1 + CANVAS.3 - 12);
                path_points(
                    &depth,
                    a,
                    b,
                    e.from,
                    e.to,
                    matches!(e.shape(), Shape::OutAux(_)),
                    lane as f32,
                )
            };
            paths.insert((e.from, e.to), points);
        }
        // Name each hidden endpoint once. Several parallel wires can leave for
        // the same destination; repeated labels used to overlap one another.
        for (right, hidden) in [(false, hidden_left), (true, hidden_right)] {
            for (row, id) in hidden.iter().take(2).enumerate() {
                let label = if right {
                    format!("{} ›", names[id])
                } else {
                    format!("‹ {}", names[id])
                };
                let width = p.width_in(Face::Condensed, &label, 11).ceil() as i32;
                markers.push((
                    if right { 778 - width } else { 22 },
                    268 + row as i32 * 14,
                    label,
                ));
            }
            if hidden.len() > 2 {
                let label = format!("+{} endpoints", hidden.len() - 2);
                let width = p.width_in(Face::Condensed, &label, 11).ceil() as i32;
                markers.push((if right { 778 - width } else { 22 }, 296, label));
            }
        }
        let pair = if let Some(Focus::Conn(s, d)) = m.focus {
            Some((s, d))
        } else {
            None
        };
        let highlight = self.path_sets(&edges, pair, focus);
        let preview = m.armed.map(|source| {
            let a = tiles
                .get(&source)
                .copied()
                .or_else(|| shelf.iter().find(|n| n.0 == source).map(|n| n.1))
                .unwrap_or(Rect(16, 108, 1, 1));
            let b = m
                .candidate
                .and_then(|id| {
                    tiles
                        .get(&id)
                        .copied()
                        .or_else(|| shelf.iter().find(|n| n.0 == id).map(|n| n.1))
                })
                .unwrap_or(Rect(770, 108, 1, 1));
            let mut d = depth.clone();
            d.entry(source).or_insert(0);
            let target = m.candidate.unwrap_or(OUTPUT);
            d.entry(target).or_insert(1);
            path_points(
                &d,
                a,
                b,
                source,
                target,
                self.audio_ui.armed.is_some_and(|(_, tap)| tap),
                CANVAS.1 as f32 + 2.,
            )
        });
        let silent = [1, 2]
            .into_iter()
            .filter(|id| !self.route_on(*id))
            .collect();
        let chips = prepare_chips(p, &tiles, &edges, &paths, &depth, m, &highlight, &silent);
        Layout {
            order,
            chips,
            tiles,
            shelf,
            edges,
            names,
            markers,
            paths,
            preview,
            highlight,
            label_widths,
        }
    }
    fn canvas_view(&self) -> View {
        let active = if self.patch_ui.on_strip {
            Item::ChainTab
        } else {
            self.patch_active()
        };
        let pair = self.audio_ui.pair;
        let preview_focus = self
            .audio_ui
            .chain
            .choices
            .as_ref()
            .and(self.audio_ui.chain.pan)
            .and_then(|at| {
                let g = self.audio_graph();
                order(&g)
                    .into_iter()
                    .filter(|id| {
                        *id == 0
                            || *id == OUTPUT
                            || g.routes
                                .iter()
                                .any(|r| r.source.node == *id || r.destination.node == *id)
                    })
                    .nth(at)
            });
        let focus = if let Some(id) = preview_focus {
            Some(Focus::Tile(id))
        } else if let Some((s, d)) = pair {
            Some(Focus::Conn(s, if d == 0 { OUTPUT } else { d }))
        } else {
            match active {
                Item::AudioMode(mode) => Some(Focus::Mode(mode)),
                Item::AudioAdd => Some(Focus::Add),
                Item::AudioNode(id) => Some(Focus::Tile(id)),
                Item::AudioShelf(id) => Some(Focus::Shelf(id)),
                Item::AudioRemove(id) => Some(Focus::Remove(id)),
                Item::AudioOut(id, tap) => Some(Focus::Out(id, tap)),
                Item::AudioConn(s, d) => Some(Focus::Conn(s, if d == 0 { OUTPUT } else { d })),
                _ => None,
            }
        };
        View {
            focus,
            armed: self.audio_ui.armed.map(|x| x.0),
            candidate: if self.audio_ui.armed.is_some() {
                if let Item::AudioNode(id) | Item::AudioShelf(id) = active {
                    Some(id)
                } else {
                    None
                }
            } else {
                None
            },
            detail: if pair.is_some() {
                Some(if let Item::AudioDetail(k) = active {
                    k
                } else {
                    2
                })
            } else {
                None
            },
            grabbed: self.audio_ui.grab.is_some(),
            channels: if let Item::AudioChannel(s, d) = active {
                Some((s, d))
            } else {
                None
            },
        }
    }
    pub(super) fn draw_audio_canvas(&mut self, p: &mut Painter) {
        if self.draw_routing_view(p) {
            return;
        }
        let m = self.canvas_view();
        let g = self.audio_graph();
        let matrix_on = true;
        let ids: Vec<_> = g.nodes().iter().map(|n| n.0).collect();
        let key = format!(
            "{:?}:{:?}:{:?}:{}:{:?}",
            m.focus,
            self.audio_ui.armed,
            m.candidate,
            m.grabbed,
            (self.route_on(1), self.route_on(2))
        );
        let cached = self
            .audio_ui
            .canvas
            .borrow()
            .as_ref()
            .filter(|c| c.routes == g.routes && c.ids == ids && c.focus == key)
            .map(|c| Rc::clone(&c.layout));
        let lay = if let Some(layout) = cached {
            layout
        } else {
            let layout = Rc::new(self.canvas_layout(p, &g, &m));
            *self.audio_ui.canvas.borrow_mut() = Some(Cache {
                routes: g.routes.clone(),
                ids,
                focus: key,
                layout: Rc::clone(&layout),
            });
            layout
        };
        self.draw_routing_band(p);

        // Which cables belong to the selected path.
        let sel_edge = match (m.focus, m.armed) {
            (Some(Focus::Conn(a, b)), _) => Some((a, b)),
            _ => None,
        };
        let sel_node = match m.focus {
            Some(Focus::Tile(n)) | Some(Focus::Out(n, _)) | Some(Focus::Remove(n)) => Some(n),
            _ => m.armed,
        };
        let (up, down) = (&lay.highlight.0, &lay.highlight.1);
        let on_path = |e: &Edge| {
            if sel_edge == Some((e.from, e.to)) {
                return 2;
            }
            if (up.contains(&e.from) && up.contains(&e.to))
                || (down.contains(&e.from) && down.contains(&e.to))
            {
                1
            } else {
                0
            }
        };
        let any_sel = sel_edge.is_some() || sel_node.is_some();

        // Cables first, then tiles over their ends.
        p.clip(Some(CANVAS));
        let depths = topology(&g).0;
        for e in &lay.edges {
            let Some(pts) = lay.paths.get(&(e.from, e.to)) else {
                continue;
            };
            let rank = on_path(e);
            let zeroed = rank == 2 && m.grabbed && crate::audio_graph::pair_level(&e.routes) == 0.;
            let silent = matches!(e.shape(), Shape::OutAux(_)) && !self.route_on(e.from);
            let (width, color) = match rank {
                _ if silent => (1.5, INK3),
                2 if zeroed => (2.4, INK3),
                2 => (4.2, INK),
                1 => (3.2, BLUE),
                _ if any_sel => (2.4, BLUE.mix(0.65)),
                _ => (2.8, BLUE),
            };
            let feedback = depths[&e.to] <= depths[&e.from];
            if !matrix_on || feedback {
                super::routing_views::routing_dashes(
                    p,
                    pts,
                    1.5,
                    if matrix_on { BLUE } else { INK3 },
                );
            } else if m.grabbed {
                p.stroke_aa(&pts, width + 2.4, BACKGROUND);
                p.stroke_aa(&pts, width, color);
            } else {
                p.cached_stroke_aa(&pts, width + 2.4, BACKGROUND);
                p.cached_stroke_aa(&pts, width, color);
            }
        }
        for e in &lay.edges {
            if let Some(pts) = lay.paths.get(&(e.from, e.to)) {
                if let Some(&(x, y)) = pts.last() {
                    p.stroke_aa(
                        &[(x - 4., y - 3.), (x, y), (x - 4., y + 3.)],
                        1.2,
                        if matrix_on { BLUE } else { INK3 },
                    );
                }
            }
        }
        if let Some(points) = &lay.preview {
            p.cached_stroke_aa(points, 6.4, BACKGROUND);
            p.cached_stroke_aa(points, 4., VALUE_FOCUS);
        }

        p.clip(None);
        if lay
            .edges
            .iter()
            .any(|e| depths[&e.to] <= depths[&e.from] && lay.paths.contains_key(&(e.from, e.to)))
        {
            // The return lane also carries endpoint names and level chips.
            // Give its label a clear, backed space without moving any hit target.
            let width = p.width_in(Face::Condensed, "Feedback", 11).ceil() as i32 + 12;
            let mut occupied: Vec<_> = lay.tiles.values().copied().map(station_bounds).collect();
            occupied.extend(lay.chips.iter().map(|chip| chip.r));
            occupied.extend(lay.markers.iter().map(|(x, y, text)| {
                Rect(
                    *x - 3,
                    *y - 2,
                    p.width_in(Face::Condensed, text, 11).ceil() as i32 + 6,
                    17,
                )
            }));
            if let Some(r) = (20..=780 - width)
                .step_by(4)
                .map(|x| Rect(x, 278, width, 18))
                .find(|r| {
                    occupied.iter().all(|o| {
                        r.0 + r.2 <= o.0 || o.0 + o.2 <= r.0 || r.1 + r.3 <= o.1 || o.1 + o.3 <= r.1
                    })
                })
            {
                p.round_rect(r, 3, BACKGROUND);
                p.outline(r, 1, RULE);
                p.text_in(
                    Face::Condensed,
                    r.0 + 6,
                    r.1 + 2,
                    11,
                    "Feedback",
                    CONTROL_LABEL,
                );
            }
        }
        for (id, r) in &lay.tiles {
            self.rack_hit(*r, Item::AudioNode(*id));
            let focused = m.focus == Some(Focus::Tile(*id));
            let related = sel_node == Some(*id) || up.contains(id) || down.contains(id);
            let candidate = m.armed.is_some() && m.candidate == Some(*id);
            let color = if focused || candidate {
                VALUE_FOCUS
            } else {
                BLUE
            };
            let cy = (r.1 + r.3 / 2) as f32;
            // Like the plain Routing view, the node sits under the centre of
            // its name. Grains has no input stub and Out no output stub.
            let dot = (r.0 + r.2 / 2) as f32;
            let on = self.route_on(*id);
            let mut wire = vec![];
            if *id != 0 {
                wire.push((r.0 as f32, cy));
            }
            wire.push((dot, cy));
            if *id != OUTPUT {
                wire.push(((r.0 + r.2) as f32, out_jack_y(*id, *r, false)));
            }
            if wire.len() > 1 {
                p.stroke_aa(&wire, 1., BLUE);
            }
            if matches!(*id, 1 | 2)
                && lay
                    .edges
                    .iter()
                    .any(|e| e.from == *id && matches!(e.shape(), Shape::OutAux(_)))
            {
                p.stroke_aa(
                    &[(dot, cy), ((r.0 + r.2) as f32, out_jack_y(*id, *r, true))],
                    1.,
                    BLUE,
                );
            }
            if on {
                p.disc_aa(dot, cy, 4., color);
            } else {
                p.circle(dot, cy, 4., 1.3, color);
            }
            let name = lay.names.get(id).cloned().unwrap_or_default();
            let sub = self.node_subtitle(&g, *id);
            let dim = any_sel && !related && !focused;
            let label_y = station_label_y(*r);
            let label_width = r.2.max(lay.label_widths.get(id).copied().unwrap_or(0));
            p.fit_centered(
                Face::Condensed,
                dot as i32,
                label_y,
                16,
                label_width,
                &name,
                if focused || candidate {
                    VALUE_FOCUS
                } else if dim {
                    INK3
                } else {
                    INK
                },
            );
            if focused {
                let text = p.width_in(Face::Condensed, &name, 16).ceil() as i32;
                let bw = text.min(label_width).max(48) + 20;
                let top = label_y - 7;
                brackets(
                    p,
                    Rect(dot as i32 - bw / 2, top, bw, cy as i32 + 10 - top),
                    VALUE_FOCUS,
                );
            }
            if !sub.is_empty() && r.3 >= 40 && *id != 0 {
                p.fit_centered(
                    Face::Condensed,
                    dot as i32,
                    label_y + 17,
                    13,
                    label_width,
                    &sub,
                    CONTROL_LABEL,
                );
            }
        }

        for chip in &lay.chips {
            let Chip {
                r,
                text,
                rank,
                custom,
                key,
            } = chip;
            let (r, rank, custom, key) = (*r, *rank, *custom, *key);
            let item = Item::AudioConn(key.0, if key.1 == OUTPUT { 0 } else { key.1 });
            self.rack_hit(r, item);
            let focused = m.focus == Some(Focus::Conn(key.0, key.1));
            p.round_rect(r, 9, BACKGROUND);
            p.outline(
                r,
                1,
                if focused {
                    VALUE_FOCUS
                } else if custom {
                    AMBER
                } else if rank > 0 {
                    BLUE
                } else {
                    RULE
                },
            );
            p.text_in(
                Face::Condensed,
                r.0 + 6,
                r.1 + 2,
                13,
                &text,
                if focused {
                    VALUE_FOCUS
                } else if custom {
                    AMBER
                } else {
                    INK2
                },
            );
        }
        // Shelf: modules without connections, still openable and patchable.
        if !lay.shelf.is_empty() {
            p.text_in(Face::Condensed, 24, 310, 13, "Not connected", CONTROL_LABEL);
            for (id, r) in &lay.shelf {
                self.rack_hit(*r, Item::AudioShelf(*id));
                let f = matches!(m.focus,Some(Focus::Shelf(n)|Focus::Out(n,_)|Focus::Remove(n)) if n==*id)
                    || (m.armed.is_some() && m.candidate == Some(*id));
                p.round_rect(*r, 3, CAP);
                p.outline(*r, 1, if f { VALUE_FOCUS } else { TRACK });
                p.text_in(
                    Face::Condensed,
                    r.0 + 9,
                    r.1 + 3,
                    13,
                    lay.names.get(id).map(|s| s.as_str()).unwrap_or(""),
                    if f { VALUE_FOCUS } else { INK2 },
                );
                if f {
                    brackets(p, *r, VALUE_FOCUS);
                }
                if m.armed.is_some() {
                    self.rack_hit(*r, Item::AudioNode(*id));
                }
            }
        }
        for (x, y, text) in &lay.markers {
            let width = p.width_in(Face::Condensed, text, 11).ceil() as i32;
            p.round_rect(Rect(*x - 3, *y - 2, width + 6, 17), 2, BACKGROUND);
            p.text_in(Face::Condensed, *x, *y, 11, text, CONTROL_LABEL);
        }
        self.draw_canvas_detail(p, &m, &g, &lay, matrix_on);
        if lay.shelf.is_empty() {
            self.draw_modulation_row(p);
        }
        self.draw_chain_preview_footer(p);
        let items = self.audio_items();
        self.hits.retain(|h| match h.a {
            Action::PatchItem(item)
                if matches!(
                    item,
                    Item::AudioOut(..) | Item::AudioConn(..) | Item::AudioRemove(..)
                ) =>
            {
                items.contains(&item)
            }
            _ => true,
        });
    }

    fn path_sets(
        &self,
        edges: &[Edge],
        sel_edge: Option<(u32, u32)>,
        sel_node: Option<u32>,
    ) -> (BTreeSet<u32>, BTreeSet<u32>) {
        let (start_up, start_down) = match (sel_edge, sel_node) {
            (Some((a, b)), _) => (a, b),
            (None, Some(n)) => (n, n),
            _ => return (BTreeSet::new(), BTreeSet::new()),
        };
        let mut up = BTreeSet::from([start_up]);
        loop {
            let before = up.len();
            for e in edges {
                if up.contains(&e.to) && e.to != 0 {
                    up.insert(e.from);
                }
            }
            if up.len() == before {
                break;
            }
        }
        let mut down = BTreeSet::from([start_down]);
        loop {
            let before = down.len();
            for e in edges {
                if down.contains(&e.from) && e.from != OUTPUT {
                    down.insert(e.to);
                }
            }
            if down.len() == before {
                break;
            }
        }
        (up, down)
    }

    fn draw_canvas_detail(
        &mut self,
        p: &mut Painter,
        m: &View,
        g: &Graph,
        lay: &Layout,
        _matrix_on: bool,
    ) {
        let name = |id: u32| lay.names.get(&id).cloned().unwrap_or_default();
        // Channel detail replaces the strip and the shelf with the exact routes of one pair.
        if let Some((a, b)) = match m.focus {
            Some(Focus::Conn(a, b)) if m.channels.is_some() => Some((a, b)),
            _ => None,
        } {
            let e = lay
                .edges
                .iter()
                .find(|e| e.from == a && e.to == b)
                .cloned()
                .unwrap_or(Edge {
                    from: a,
                    to: b,
                    routes: vec![],
                });
            let panel = Rect(16, 232, 768, 186);
            // Covered canvas controls no longer own pointer input. Keep only
            // the visible upper part of any tile/jack that crosses the panel.
            self.hits.retain_mut(|hit| {
                let overlap = hit.r.intersection(panel);
                if overlap.2 > 0 && overlap.3 > 0 {
                    hit.r.3 = (panel.1 - hit.r.1).clamp(0, hit.r.3);
                }
                hit.r.3 > 0
            });
            p.round_rect(panel, 4, WELL);
            p.outline(panel, 1, CAP_EDGE);
            p.text_in(
                Face::Bold,
                32,
                240,
                16,
                &format!("{} → {}", name(a), name(b)),
                INK,
            );
            p.text_in(Face::Condensed, 32, 262, 13, "Channels", CONTROL_LABEL);
            let rows: u32 = if a == 1 || a == 2 { 4 } else { 2 };
            let (fs, fd) = m.channels.unwrap();
            for d in 0..2u32 {
                let x = 120 + d as i32 * 132;
                p.text_in(
                    Face::Condensed,
                    x + 10,
                    262,
                    13,
                    &format!("to {}", ["L", "R"][d as usize]),
                    CONTROL_LABEL,
                );
            }
            for s in 0..rows {
                let y = 284 + s as i32 * 32;
                p.text_in(
                    Face::Condensed,
                    40,
                    y + 4,
                    16,
                    &format!("From {}", channel_name(a, s)),
                    INK2,
                );
                for d in 0..2u32 {
                    let x = 120 + d as i32 * 132;
                    let r = Rect(x, y, 120, 28);
                    let gain = e
                        .routes
                        .iter()
                        .find(|r| r.0 == s && r.1 == d)
                        .map(|r| r.2)
                        .unwrap_or(0.);
                    self.rack_hit(r, Item::AudioChannel(s, d));
                    let f = (fs, fd) == (s, d);
                    p.round_rect(
                        r,
                        3,
                        if f {
                            AMBER_WASH
                        } else if gain != 0. {
                            BLUE_WASH
                        } else {
                            CAP
                        },
                    );
                    p.outline(
                        r,
                        if f { 2 } else { 1 },
                        if f {
                            VALUE_FOCUS
                        } else if gain != 0. {
                            BLUE
                        } else {
                            TRACK
                        },
                    );
                    if gain != 0. || f {
                        p.text_in(
                            Face::Bold,
                            x + 12,
                            y + 5,
                            16,
                            &format!("{:+.0}%", gain * 100.),
                            if f { VALUE_FOCUS } else { INK },
                        );
                    }
                }
            }
            let f = e
                .routes
                .iter()
                .find(|r| (r.0, r.1) == (fs, fd))
                .map(|r| r.2)
                .unwrap_or(0.);
            p.text_in(Face::Regular, 440, 284, 13, "LEVEL (A)", CONTROL_LABEL);
            p.text_in(
                Face::Bold,
                440,
                298,
                24,
                &format!("{:+.0}%", f * 100.),
                VALUE_FOCUS,
            );
            p.text_in(
                Face::Condensed,
                440,
                334,
                16,
                &format!(
                    "{} {} → {} {}",
                    name(a),
                    channel_name(a, fs),
                    name(b),
                    ["L", "R"][fd as usize]
                ),
                INK2,
            );
            return;
        }
        if let Some(src) = m.armed {
            // Same grammar as the Rack's modulation patching.
            p.text_in(Face::Bold, 32, 352, 18, &name(src), INK);
            let end = 32 + p.width_in(Face::Bold, &name(src), 18).ceil() as i32;
            p.text_in(Face::Regular, end + 10, 352, 18, "→", CONTROL_LABEL);
            if let Some(c) = m.candidate {
                p.text_in(Face::Bold, end + 34, 352, 18, &name(c), VALUE_FOCUS);
                p.text_in(
                    Face::Condensed,
                    32,
                    384,
                    13,
                    if !g
                        .pair_routes(src, if c == OUTPUT { 0 } else { c })
                        .is_empty()
                    {
                        "Existing connection - Select edits exact routes"
                    } else if self.audio_ui.armed.is_some_and(|(_, tap)| tap) {
                        "New Out/Aux connection at 1.00 (Out→L, Aux→R)"
                    } else {
                        "New stereo connection at 1.00 (L→L, R→R)"
                    },
                    CONTROL_LABEL,
                );
            }
            let e = legend(p, 504, 390, "Select");
            p.text(510 + e, 392, 16, "Connect", INK2);
            let e = legend(p, 652, 390, "Esc");
            p.text(658 + e, 392, 16, "Cancel", INK2);
            return;
        }
        match m.focus {
            Some(Focus::Conn(a, b)) => {
                let e = lay
                    .edges
                    .iter()
                    .find(|e| e.from == a && e.to == b)
                    .cloned()
                    .unwrap_or(Edge {
                        from: a,
                        to: b,
                        routes: vec![],
                    });
                p.text_in(
                    Face::Bold,
                    32,
                    350,
                    18,
                    &format!("{} → {}", name(a), name(b)),
                    INK,
                );
                let snapshot_shape = e.shape();
                let desc = match snapshot_shape {
                    Shape::Stereo(_) => "Stereo  L→L  R→R".to_string(),
                    Shape::OutAux(_) => "Resonate Out→L  Aux→R".to_string(),
                    Shape::Custom(_) => {
                        let mut parts: Vec<String> = e
                            .routes
                            .iter()
                            .map(|r| {
                                format!(
                                    "{}→{} {:+.2}",
                                    channel_name(a, r.0),
                                    ["L", "R"][r.1.min(1) as usize],
                                    r.2
                                )
                            })
                            .collect();
                        parts.insert(0, "Custom".into());
                        parts.join("   ")
                    }
                };
                let custom = matches!(snapshot_shape, Shape::Custom(_));
                if custom {
                    for (line, routes) in e.routes.chunks(4).enumerate() {
                        let text = routes
                            .iter()
                            .map(|r| {
                                format!(
                                    "{}→{} {:+.2}",
                                    channel_name(a, r.0),
                                    channel_name(b, r.1),
                                    r.2
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("   ");
                        p.fit_in(
                            Face::Condensed,
                            32,
                            370 + line as i32 * 12,
                            11,
                            510,
                            &text,
                            AMBER,
                        );
                    }
                } else if m.detail.is_none() {
                    p.fit_in(Face::Condensed, 32, 376, 13, 470, &desc, CONTROL_LABEL);
                }
                // Shown level: the common signed gain, or for Custom the signed
                // largest route, both computed from the (scaled) routes.
                let lead = crate::audio_graph::pair_level(&e.routes);
                let level = if matches!(snapshot_shape, Shape::Stereo(_) | Shape::OutAux(_)) {
                    format!("{:+.2}", e.routes.first().map_or(0., |r| r.2))
                } else {
                    format!("{lead:+.2}")
                };
                if let Some(inner) = m.detail {
                    // Connection detail: Level, Tap (Resonate sources), Channels, Remove.
                    let stops: Vec<(&str, String)> = {
                        let mut v = vec![("Level", level.clone())];
                        if a == 1 || a == 2 {
                            v.push((
                                "Tap",
                                match e.shape() {
                                    Shape::OutAux(_) => "Out/Aux".into(),
                                    Shape::Stereo(_) => "Stereo".into(),
                                    Shape::Custom(_) => "Custom".into(),
                                },
                            ));
                        }
                        v.push(("Channels ›", "".into()));
                        v.push(("Remove", "".into()));
                        v
                    };
                    let mut x = 32;
                    for (k, (label, value)) in stops.iter().enumerate() {
                        let stop = if k == 0 {
                            0
                        } else if matches!(a, 1 | 2) {
                            k
                        } else {
                            k + 1
                        };
                        let f = inner == stop;
                        let w = if k == 0 { 150 } else { 110 };
                        let row_y = if custom { 396 } else { 384 };
                        let r = Rect(x, row_y, w, if custom { 18 } else { 22 });
                        self.rack_hit(
                            r,
                            Item::AudioDetail(if k == 0 {
                                0
                            } else if a == 1 || a == 2 {
                                k
                            } else {
                                k + 1
                            }),
                        );
                        let hint = if k == 0 { Some("A") } else { None };
                        let end = p.text_in(
                            Face::Condensed,
                            x + 4,
                            row_y + 2,
                            13,
                            label,
                            if f { VALUE_FOCUS } else { CONTROL_LABEL },
                        );
                        if let Some(h) = hint {
                            p.text_in(Face::Condensed, end + 3, row_y + 5, 13, h, CONTROL_LEGEND);
                        }
                        p.text_right(
                            Face::Bold,
                            x + w - 6,
                            row_y + 1,
                            13,
                            value,
                            if f && m.grabbed { VALUE_FOCUS } else { INK },
                        );
                        if f {
                            brackets(p, Rect(r.0 - 2, r.1 - 4, r.2 + 4, r.3 + 6), VALUE_FOCUS);
                        }
                        x += w + 14;
                    }
                }
                p.text_right(
                    Face::Regular,
                    760,
                    350,
                    13,
                    match (custom, m.grabbed) {
                        (true, true) => "EDIT LARGEST ROUTE (A)",
                        (true, false) => "LARGEST ROUTE (A)",
                        (false, true) => "EDIT LEVEL (A)",
                        _ => "LEVEL (A)",
                    },
                    CONTROL_LABEL,
                );
                p.text_right(
                    Face::Bold,
                    760,
                    362,
                    24,
                    &level,
                    if m.grabbed { VALUE_FOCUS } else { INK },
                );
                p.fit_in(
                    Face::Condensed,
                    620,
                    400,
                    11,
                    140,
                    if m.grabbed {
                        "Select Keep / Esc Cancel"
                    } else {
                        "Select Edit / Esc Back"
                    },
                    CONTROL_LABEL,
                );
            }
            Some(Focus::Tile(id))
            | Some(Focus::Out(id, _))
            | Some(Focus::Remove(id))
            | Some(Focus::Shelf(id)) => {
                let ins: Vec<String> = lay
                    .edges
                    .iter()
                    .filter(|e| e.to == id)
                    .map(|e| format!("{} {}", name(e.from), e.level_text()))
                    .collect();
                let outs: Vec<String> = lay
                    .edges
                    .iter()
                    .filter(|e| e.from == id)
                    .map(|e| format!("{} {}", name(e.to), e.level_text()))
                    .collect();
                let line = format!(
                    "From {}     To {}",
                    if ins.is_empty() {
                        "—".into()
                    } else {
                        ins.join(", ")
                    },
                    if outs.is_empty() {
                        "—".into()
                    } else {
                        outs.join(", ")
                    }
                );
                let _ = g;
                self.draw_station_panel(p, id, &line);
                if let Some(Focus::Remove(_)) = m.focus {
                    let cables = lay
                        .edges
                        .iter()
                        .filter(|e| e.from == id || e.to == id)
                        .count();
                    p.text_in(
                        Face::Condensed,
                        32,
                        396,
                        13,
                        &format!("Remove {} and its {cables} cables", name(id)),
                        RED,
                    );
                }
            }
            _ => {}
        }
    }
}
