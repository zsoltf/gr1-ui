//! Station names, neighbour summaries and module glyphs shared by the faces
//! and the overview plates. Navigation only.
use super::patch_menu::Plug;
use super::rack::glyph;
use super::*;
use crate::audio_graph::Graph;

const OUTPUT: u32 = super::audio_canvas::OUTPUT;

pub(super) fn node_name(id: u32) -> String {
    match id {
        0 => "Grains".into(),
        OUTPUT => "Output".into(),
        1 => "Resonate 1".into(),
        2 => "Resonate 2".into(),
        3 => "Breathe".into(),
        4 => "Bands".into(),
        5 => "Grime".into(),
        7 => "Delay".into(),
        8 => "Reverb".into(),
        n => crate::audio_graph::fv1_name(n),
    }
}
/// Neighbours of a set of nodes in the given routes, by player-facing name.
pub(super) fn links(g: &Graph, nodes: &[u32]) -> (Vec<String>, Vec<String>) {
    let mut from = vec![];
    let mut to = vec![];
    for r in &g.routes {
        let s = r.source.node;
        let d = if r.destination.node == 0 {
            OUTPUT
        } else {
            r.destination.node
        };
        if nodes.contains(&d) && !nodes.contains(&s) && !from.contains(&node_name(s)) {
            from.push(node_name(s));
        }
        if nodes.contains(&s) && !nodes.contains(&d) && !to.contains(&node_name(d)) {
            to.push(node_name(d));
        }
    }
    (from, to)
}
pub(super) fn summary(names: &[String]) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        n => format!("{} +{}", names[0], n - 1),
    }
}
pub(super) fn plate_glyph(p: &mut Painter, x: f32, y: f32, plug: Plug, color: Color) {
    match plug {
        Plug::Resonate(_) => glyph(p, x, y, 2, color),
        Plug::Space => {
            for (n, r) in [3.2f32, 2.5, 1.8].iter().enumerate() {
                p.disc_aa(
                    x + 3. + 7. * n as f32,
                    y + 10.,
                    *r,
                    color.mix(1. - 0.25 * n as f32),
                );
            }
        }
        Plug::Envelope => p.stroke_aa(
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
        _ => {
            // An FV-1: a DSP chip with its pins.
            p.round_rect(Rect(x as i32 + 4, y as i32 + 2, 11, 16), 2, color.mix(0.25));
            p.outline(Rect(x as i32 + 4, y as i32 + 2, 11, 16), 1, color);
            for k in 0..3 {
                let yy = y + 5.5 + 4.5 * k as f32;
                p.stroke_aa(&[(x, yy), (x + 3.5, yy)], 1.4, color);
                p.stroke_aa(&[(x + 15.5, yy), (x + 19., yy)], 1.4, color);
            }
        }
    }
}

/// In/Out captions over a plate's two jack pairs. "In ..." starts at its
/// pair; "Out ..." ends at its pair's right edge, so neither leaves the plate.
/// Each keeps to its half between the pairs, shortening only if it must.
pub(super) fn jack_captions(p: &mut Painter, x_in: f32, x_out: f32, input: &str, output: &str) {
    let left = x_in as i32 - 9;
    let right = x_out as i32 + 39;
    let middle = ((x_in + 30. + x_out) / 2.) as i32;
    p.fit_in(
        Face::Condensed,
        left,
        342,
        13,
        middle - 4 - left,
        input,
        INK3,
    );
    let room = right - (middle + 4);
    let width = (p.width_in(Face::Condensed, output, 13).ceil() as i32).min(room);
    p.fit_in(Face::Condensed, right - width, 342, 13, width, output, INK3);
}
