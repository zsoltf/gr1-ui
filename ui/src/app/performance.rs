//! The main screen of the redesign : the waveform
//! field, the right column of envelopes, LFOs and CV, and the status bar.
//! Device mode draws engine readback only; desktop values are simulated.
use super::*;
use crate::device::display::{lfo_window, LfoBucket, LFO_COLUMNS};

/// Split a circular spray radius without clipping grains at either end of the sample.
pub(super) fn spray_ranges(position: f32, radius: f32) -> Vec<(f32, f32)> {
    if !position.is_finite() || !radius.is_finite() {
        return vec![];
    }
    if radius >= 0.5 {
        return vec![(0., 1.)];
    }
    let pos = position.rem_euclid(1.);
    let radius = radius.max(0.);
    let (lo, hi) = (pos - radius, pos + radius);
    if lo < 0. {
        vec![(0., hi), (lo + 1., 1.)]
    } else if hi > 1. {
        vec![(lo, 1.), (0., hi - 1.)]
    } else {
        vec![(lo, hi)]
    }
}

/// The desktop preview's simulated oscillator; device mode never uses it.
fn demo_lfo_value(shape: usize, phase: f32) -> f32 {
    match shape {
        0 => (phase * std::f32::consts::TAU).cos(),
        1 => ((phase.floor() * 12.9898).sin() * 43758.547).fract(),
        2 => phase.rem_euclid(1.) * 2. - 1.,
        3 => {
            if phase.rem_euclid(1.) < 0.5 {
                1.
            } else {
                -1.
            }
        }
        _ => 0.,
    }
}

/// The desktop preview's simulated grains; device mode draws engine readback.
/// Simulated voices of overlapping grains, each reborn at a new
/// spray offset and pan every grain length, with its window phase 0..1.
pub(super) fn demo_grains(
    part: usize,
    scan: f32,
    radius: f32,
    seconds: f64,
) -> impl Iterator<Item = (f32, f32, f32)> {
    let voices = [3usize, 2, 2, 1][part % 4];
    let per_voice = [26usize, 14, 20, 12][part % 4];
    let life = [0.36f64, 0.5, 0.28, 0.42][part % 4];
    let hash = |n: u64| {
        let mut x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
        x ^= x >> 29;
        x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x ^= x >> 32;
        (x % 10_000) as f32 / 10_000.
    };
    (0..voices * per_voice).map(move |i| {
        let voice = i / per_voice;
        let k = i % per_voice;
        let offset = (k as f64 + 0.37 * voice as f64) / per_voice as f64 * life;
        let t = seconds + offset + voice as f64 * 0.11;
        let cycle = (t / life).floor() as u64;
        let phase = ((t / life) - cycle as f64) as f32;
        let seed = (part as u64) << 40 | (voice as u64) << 32 | (k as u64) << 20 | cycle;
        let spread = (hash(seed) * 2. - 1.) * (0.35 + 0.65 * hash(seed ^ 0x55));
        let voice_center = scan + (voice as f32 - 0.5) * radius * 0.5;
        let x = (voice_center + spread * radius + phase * 0.012).rem_euclid(1.);
        let pan = 0.5 + (hash(seed ^ 0xAA) - 0.5) * 0.72;
        (x, pan, phase)
    })
}

/// Seconds as the right column prints them.
fn seconds(value: f32) -> String {
    if value < 1. {
        format!("{value:.2} s")
    } else {
        format!("{value:.1} s")
    }
}

/// A signed percentage with a true minus sign.
pub(super) fn signed_percent(value: f32) -> String {
    let percent = (value * 100.).round();
    if percent < 0. {
        format!("\u{2212}{:.0}%", -percent)
    } else {
        format!("+{percent:.0}%")
    }
}

const FIELD: Rect = Rect(0, 0, 544, 424);
/// Inner plot boxes of the right column, from the wireframes.
const PLOT_LEFT: f32 = 558.;
const PLOT_RIGHT: f32 = 786.;
const TRACE_RIGHT: f32 = 678.;
/// The engine is read once per frame.
const DISPLAY_HZ: f32 = 60.;
/// At or above this many readings per period the drawn wave is honest.
const WAVE_SAMPLES: f32 = 12.;
/// At or below this many the trace is only the swept range of each period.
const BAND_SAMPLES: f32 = 8.;
/// From this rate each column's swept range is a wash with thin blue edges
/// rather than a 2-pixel blue bar (dark studio, redesign 5.5).
const SWEPT_HZ: f32 = 2.;

/// Seconds of readings each trace column also spans as a min/max band.
/// Zero at 12 or more readings per period (5 Hz at 60 fps); one whole period
/// at 8 or fewer (7.5 Hz); in between the span grows smoothly from the two
/// readings a line segment already joins to a whole period, so the wave
/// thickens into the band instead of switching. Nothing is interpolated.
pub(super) fn lfo_band_seconds(rate: f32) -> f32 {
    if !(rate > 0.) {
        return 0.;
    }
    let per_period = DISPLAY_HZ / rate;
    let readings = if per_period >= WAVE_SAMPLES {
        return 0.;
    } else if per_period <= BAND_SAMPLES {
        per_period
    } else {
        let t = (WAVE_SAMPLES - per_period) / (WAVE_SAMPLES - BAND_SAMPLES);
        2. + t * t * (per_period - 2.)
    };
    readings / DISPLAY_HZ
}

/// A 1-pixel lane outline with 2-pixel rounded corners, drawn over the
/// waveform field's edge columns (no extra fill, so no repaint cost).
fn lane_frame(p: &mut Painter, r: Rect, color: Color) {
    let (x, y, w, h) = (r.0, r.1, r.2, r.3);
    for m in [
        Rect(x, y, 2, 1),
        Rect(x, y + 1, 1, 1),
        Rect(x + w - 2, y, 2, 1),
        Rect(x + w - 1, y + 1, 1, 1),
        Rect(x, y + h - 1, 2, 1),
        Rect(x, y + h - 2, 1, 1),
        Rect(x + w - 2, y + h - 1, 2, 1),
        Rect(x + w - 1, y + h - 2, 1, 1),
    ] {
        p.rect(m, BACKGROUND);
    }
    for e in [
        Rect(x + 2, y, w - 4, 1),
        Rect(x + 2, y + h - 1, w - 4, 1),
        Rect(x, y + 2, 1, h - 4),
        Rect(x + w - 1, y + 2, 1, h - 4),
        Rect(x + 1, y + 1, 1, 1),
        Rect(x + w - 2, y + 1, 1, 1),
        Rect(x + 1, y + h - 2, 1, 1),
        Rect(x + w - 2, y + h - 2, 1, 1),
    ] {
        p.rect(e, color);
    }
}

/// A header tab in a lane's top corner: background fill with a hairline on
/// its inner side and bottom, rounded where they meet. `right` puts it in
/// the top-right corner.
fn tab(p: &mut Painter, t: Rect, color: Color, right: bool) {
    let (x, y, w, h) = (t.0, t.1, t.2, t.3);
    p.rect(Rect(x + 1, y + 1, w - 2, h - 2), BACKGROUND);
    p.rect(Rect(x + 2, y + h - 1, w - 4, 1), color);
    if right {
        p.rect(Rect(x, y + 1, 1, h - 3), color);
        p.rect(Rect(x + 1, y + h - 2, 1, 1), color);
        p.rect(Rect(x + w - 2, y + h - 1, 1, 1), color);
    } else {
        p.rect(Rect(x + w - 1, y + 1, 1, h - 3), color);
        p.rect(Rect(x + w - 2, y + h - 2, 1, 1), color);
        p.rect(Rect(x + 1, y + h - 1, 1, 1), color);
    }
}

/// Fill below a polyline down to `bottom`, one column at a time.
fn fill_under(p: &mut Painter, points: &[(f32, f32)], bottom: f32, color: Color) {
    for pair in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        let (a, b) = (x0.round() as i32, x1.round() as i32);
        for x in a..b.max(a + 1) {
            let t = if b > a {
                (x - a) as f32 / (b - a) as f32
            } else {
                0.
            };
            let y = (y0 + (y1 - y0) * t).round() as i32;
            p.rect(Rect(x, y, 1, bottom.round() as i32 - y), color);
        }
    }
}

impl App {
    /// Parts drawn as rows: every enabled part plus the focused one.
    pub(super) fn main_rows(&self) -> Vec<usize> {
        (0..4)
            .filter(|i| self.parts_overview || self.enabled[*i] || *i == self.part)
            .collect()
    }

    pub(super) fn performance_screen_main(&mut self, p: &mut Painter) {
        use crate::appearance::MainLayout;
        // A skin's own Main covers the ordinary performance view; macro and
        // Resonate performance and the sliders' alternate roles keep the
        // classic column until they have their own.
        let alternate = !self.resonate_performance_active()
            && !self.macro_performance_shown()
            && self.slider_role() == 0;
        match p.interface.main {
            MainLayout::Studio if alternate => return self.main_studio(p),
            MainLayout::Readout if alternate => return self.main_readout(p),
            MainLayout::Module if alternate => return self.main_module(p),
            _ => {}
        }
        let touched = self.readout_target();
        let rows = self.main_rows();
        if rows.len() > 1 {
            let n = rows.len() as i32;
            let height = (FIELD.3 - 5 * (n - 1)) / n;
            for (i, part) in rows.iter().enumerate() {
                let y = i as i32 * (height + 5);
                let r = Rect(
                    0,
                    y,
                    FIELD.2,
                    if i + 1 == rows.len() {
                        FIELD.3 - y
                    } else {
                        height
                    },
                );
                p.group(100 + *part as u64, |p| {
                    self.part_field(p, *part, r, false, touched)
                });
            }
        } else {
            p.group(100 + self.part as u64, |p| {
                self.part_field(p, self.part, FIELD, true, touched)
            });
        }
        p.group(200, |p| self.main_column(p, rows.len() > 1, touched));
        p.group(300, |p| self.main_status_bar(p, touched));
    }

    /// The waveform field of one part: spotlight, columns, loop, playhead,
    /// grains, touched-control marks and the Position marker.
    fn part_field(
        &mut self,
        p: &mut Painter,
        part: usize,
        r: Rect,
        single: bool,
        touched: Option<LiveTarget>,
    ) {
        let slot = self.parts[part];
        let patch = &self.patches[slot];
        let focused = part == self.part;
        let granular = patch.values.get("sample_mode").copied().unwrap_or(0.) == 0.;
        let params = patch.params;
        let (scan, radius) = match &self.device {
            Some(d) => (d.display.scan[part], d.display.spray[part]),
            None => (params[0] / 100., params[2] / 100.),
        };
        #[cfg(test)]
        let scan = self.fixture_scan.map_or(scan, |v| v[part]);
        let spray = if self.enabled[part] && granular {
            spray_ranges(scan, radius)
        } else {
            vec![]
        };
        let (loop_lo, loop_hi) = (params[6] / 100., params[7] / 100.);
        let x_of = |fraction: f32| r.0 as f32 + fraction * (r.2 - 1) as f32;
        let center = r.1 as f32 + r.3 as f32 / 2.;
        // Columns span 92% of the half-height around the centre line.
        let half = r.3 as f32 * if single { 0.44 } else { 0.36 };
        let y_of = |v: f32| center - (v - 0.5) * 2. * half;
        p.clip(Some(r));
        for (lo, hi) in &spray {
            let x = r.0 + (lo * r.2 as f32) as i32;
            p.rect(
                Rect(x, r.1, ((hi - lo) * r.2 as f32).ceil() as i32, r.3),
                if focused {
                    MAIN_SPRAY_BAND
                } else {
                    MAIN_SPRAY_BAND_DIM
                },
            );
        }
        let (wave, spot) = if focused {
            (MAIN_WAVEFORM, SPOTLIGHT)
        } else {
            (MAIN_WAVEFORM_DIM, SPOTLIGHT_DIM)
        };
        let (picture, notice) = self.main_wave_picture(p, part, r, single);
        // Resolve the final colour once per stencil column. Fixed tint slots
        // let retained damage track only old/new moving intervals.
        let interval = |lo: f32, hi: f32| {
            let start = (lo * r.2 as f32 - 0.5).ceil().clamp(0., r.2 as f32) as i32;
            let end = ((hi * r.2 as f32 - 0.5).floor() as i32 + 1).clamp(0, r.2);
            Rect(r.0 + start, r.1, (end - start).max(0), r.3)
        };
        let mut tints = [crate::draw::ColumnTint {
            start: r.0,
            end: r.0,
            color: spot,
        }; 4];
        for (tint, &(lo, hi)) in tints[..2].iter_mut().zip(&spray) {
            let range = interval(lo.max(loop_lo), hi.min(loop_hi));
            tint.start = range.0;
            tint.end = range.0 + range.2;
        }
        for (tint, range) in tints[2..].iter_mut().zip([
            Rect(r.0, r.1, interval(loop_lo, 1.).0 - r.0, r.3),
            Rect(
                interval(0., loop_hi).0 + interval(0., loop_hi).2,
                r.1,
                r.0 + r.2 - interval(0., loop_hi).0 - interval(0., loop_hi).2,
                r.3,
            ),
        ]) {
            *tint = crate::draw::ColumnTint {
                start: range.0,
                end: range.0 + range.2,
                color: MAIN_OUTSIDE_LOOP,
            };
        }
        p.tinted_columns(&picture, wave, tints);
        p.clip(Some(r));
        {
            for (value, target) in [(loop_lo, 6), (loop_hi, 7)] {
                let x = x_of(value).round() as i32;
                let lit = touched == Some(LiveTarget::Param(target, false));
                p.rect(Rect(x, r.1, 1, r.3), if lit { AMBER } else { OUTLINE });
                // End ticks only while the loop point moves; at rest they
                // read as stray marks in the waveform's corners.
                if lit {
                    let tick = if target == 6 { x } else { x - 6 };
                    for y in [r.1, r.1 + r.3 - 2] {
                        p.rect(Rect(tick, y, 7, 2), AMBER);
                    }
                }
            }
        }
        if scan.is_finite() {
            let x = x_of(scan.rem_euclid(1.)).round() as i32;
            if focused {
                p.rect(Rect(x, r.1, 2, r.3), PLAYHEAD);
            } else {
                p.rect(Rect(x, r.1, 1, r.3), INK3);
            }
        }
        if granular && self.enabled[part] {
            // Each grain is a dot whose size and brightness follow its real
            // window level at its native phase: quiet grains are small and
            // dark, grains at the window's peak are the brightest. Buckets
            // draw quiet first so loud grains stay on top of a cloud.
            let tiers: [(i32, Color); 3] = if focused {
                let big = if single { 6 } else { 5 };
                [(3, GRAIN_LO), (big - 1, GRAIN_MID), (big, GRAIN)]
            } else {
                [(3, GRAIN_DIM_LO), (3, GRAIN_DIM_LO), (4, GRAIN_DIM_HI)]
            };
            let mut buckets: [Vec<(Rect, Color)>; 3] = Default::default();
            let mut dot = |gx: f32, gy: f32, v: f32| {
                let tier = if v >= 0.67 {
                    2
                } else if v >= 0.34 {
                    1
                } else {
                    0
                };
                let (size, color) = tiers[tier];
                let bucket = &mut buckets[tier];
                if single {
                    // One part: small square pixels on a 2-pixel grid, in the
                    // quieter middle tones: a 4x4 block at the window's peak,
                    // 2x2 below it. No sparkle shapes; multipart is unchanged.
                    let sx = (x_of(gx) / 2.).floor() as i32 * 2;
                    let sy = (y_of(gy) / 2.).floor() as i32 * 2;
                    match tier {
                        2 => bucket.push((Rect(sx - 1, sy - 1, 4, 4), GRAIN_MID)),
                        1 => bucket.push((Rect(sx, sy, 2, 2), GRAIN_MID)),
                        _ => bucket.push((Rect(sx, sy, 2, 2), GRAIN_LO)),
                    }
                    let _ = (size, color);
                    return;
                }
                let x = x_of(gx).round() as i32 - size / 2;
                let y = y_of(gy).round() as i32 - size / 2;
                if size <= 3 {
                    bucket.push((Rect(x, y, size, size), color));
                } else {
                    bucket.push((Rect(x, y + 1, size, size - 2), color));
                    bucket.push((Rect(x + 1, y, size - 2, size), color));
                }
            };
            if let Some(d) = &self.device {
                for grain in &d.display.grains[part] {
                    dot(grain.x, grain.y, grain.level);
                }
            } else {
                #[cfg(test)]
                let fixture = self
                    .fixture_part_grains
                    .as_ref()
                    .map(|rows| rows[part].as_slice())
                    .or_else(|| focused.then_some(self.fixture_grains.as_deref()).flatten());
                #[cfg(not(test))]
                let fixture: Option<&[(f32, f32)]> = None;
                if let Some(grains) = fixture {
                    for (x, y) in grains {
                        dot(*x, *y, 1.);
                    }
                } else if self.playing {
                    for (x, y, phase) in demo_grains(part, scan, radius, self.macro_seconds()) {
                        dot(x, y, (phase * std::f32::consts::PI).sin().max(0.));
                    }
                }
            }
            let [low, mid, high] = buckets;
            let mut marks = low;
            marks.extend(mid);
            marks.extend(high);
            p.rect_batch(marks);
        }
        if focused {
            match touched {
                Some(LiveTarget::Param(1, false)) if single => {
                    let length = self.get("sample_size");
                    if length > 0. && scan.is_finite() {
                        // Keep the minimum two-pixel bracket inside the field
                        // when the playhead rounds to its final column.
                        let x = (x_of(scan.rem_euclid(1.)).round() as i32).min(r.0 + r.2 - 2);
                        let width = ((params[1] / 1000. / length) * r.2 as f32).round() as i32;
                        let width = width.clamp(2, r.0 + r.2 - x);
                        let y = center as i32 - 6;
                        p.rect(Rect(x, y - 1, width, 3), AMBER);
                        p.rect(Rect(x, y - 8, 2, 16), AMBER);
                        p.rect(Rect(x + width - 2, y - 8, 2, 16), AMBER);
                    }
                }
                Some(LiveTarget::Param(2, false)) => {
                    for (lo, hi) in &spray {
                        let x = r.0 + (lo * r.2 as f32) as i32;
                        let w = ((hi - lo) * r.2 as f32).ceil() as i32;
                        p.outline(Rect(x, r.1 + 1, w.max(2), r.3 - 2), 2, AMBER);
                    }
                }
                _ => {}
            }
        }
        if focused {
            let lit = touched == Some(LiveTarget::Param(0, false));
            p.triangle_up(
                x_of(params[0] / 100.),
                r.1 + r.3,
                14.,
                10,
                if lit { AMBER } else { BLUE },
            );
        }
        if let Some(recording) = self.recording {
            if recording == slot {
                if let Some(position) = self.record_fraction() {
                    let x = x_of(position.clamp(0., 1.)).round() as i32;
                    p.rect(Rect(x, r.1, 2, r.3), RED);
                    let length = self.sample_length(slot);
                    let label = format!("Rec {:.1} / {:.1} s", position * length, length);
                    let right = r.0 + if single { r.2 - 12 } else { 474 };
                    let width = p.width_in(Face::Condensed, &label, 16).round() as i32;
                    p.rect(Rect(right - width - 4, r.1 + 4, width + 8, 24), BACKGROUND);
                    p.text_right(Face::Condensed, right, r.1 + 6, 16, &label, RED);
                }
            }
        }
        if let Some(text) = notice {
            p.text_in(
                Face::Condensed,
                r.0 + 16,
                center as i32 - 10,
                20,
                text,
                INK2,
            );
        }
        if !single {
            self.part_header(p, part, r);
        } else if !self.enabled[part] {
            p.text_in(
                Face::Condensed,
                r.0 + 14,
                r.1 + 6,
                16,
                &format!("Part {}  off", part + 1),
                INK3,
            );
        }
        p.clip(None);
        self.hits.push(Hit {
            r,
            a: if focused {
                Action::Param(0)
            } else {
                Action::Part(part)
            },
        });
    }

    /// The focused part as the menus' live strip shows it, `width` columns
    /// wide . Without grain readback (`grains` false) it keeps
    /// the waveform, the loop and the last scan position only.
    pub(super) fn strip_view(&self, width: usize, grains: bool) -> components::StripView {
        #[cfg(test)]
        let _scope = crate::draw::tests::measure_profile(&self.render_profile, 20);
        let part = self.part;
        let patch = self.patch();
        let params = patch.params;
        let granular = patch.values.get("sample_mode").copied().unwrap_or(0.) == 0.;
        let (scan, radius) = match &self.device {
            Some(d) => (d.display.scan[part], d.display.spray[part]),
            None => (params[0] / 100., params[2] / 100.),
        };
        #[cfg(test)]
        let scan = self.fixture_scan.map_or(scan, |v| v[part]);
        let columns = match &self.device {
            Some(d) => {
                let w = &d.display.waves[d.display.slots[part]];
                components::strip_columns(&w.columns, width)
            }
            None => {
                #[cfg(test)]
                let fixture = self
                    .fixture_strip_columns
                    .as_ref()
                    .map(|columns| components::strip_columns(columns, width));
                #[cfg(not(test))]
                let fixture: Option<Vec<(f32, f32)>> = None;
                fixture.unwrap_or_else(|| {
                    (0..width)
                        .map(|i| {
                            let a = Self::sample_amplitude(
                                &patch.sample,
                                (i as f32 + 0.5) / width as f32,
                            );
                            (0.5 - a / 2., 0.5 + a / 2.)
                        })
                        .collect()
                })
            }
        };
        let live = grains && granular && self.enabled[part];
        components::StripView {
            columns,
            loop_range: (params[6] / 100., params[7] / 100.),
            spray: if live {
                spray_ranges(scan, radius)
            } else {
                vec![]
            },
            scan: Some(scan),
            grains: match &self.device {
                _ if !live => vec![],
                Some(d) => d.display.grains[part].iter().map(|g| (g.x, g.y)).collect(),
                None if self.playing => {
                    #[cfg(test)]
                    if let Some(rows) = &self.fixture_part_grains {
                        rows[part].clone()
                    } else if let Some(grains) = &self.fixture_grains {
                        grains.clone()
                    } else {
                        demo_grains(part, scan, radius, self.macro_seconds())
                            .map(|(x, y, _)| (x, y))
                            .collect()
                    }
                    #[cfg(not(test))]
                    {
                        demo_grains(part, scan, radius, self.macro_seconds())
                            .map(|(x, y, _)| (x, y))
                            .collect()
                    }
                }
                None => vec![],
            },
            wiper: if self.recording == Some(self.parts[part]) {
                self.record_fraction()
            } else {
                None
            },
        }
    }

    /// A part row's number, preset and level on the background, so they read
    /// over the waveform; the focused row gets a blue bar at the left edge.
    fn part_header(&self, p: &mut Painter, part: usize, r: Rect) {
        let focused = part == self.part;
        let slot = self.parts[part];
        let badge = if focused {
            self.comparison_side()
                .map(|s| format!("{s}: "))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let label = format!("{:02}  {badge}{}", slot + 1, self.patches[slot].name);
        let edge = if focused { BLUE } else { LANE_EDGE };
        lane_frame(p, r, edge);
        // The header is a tab cut into the lane's top-left corner: the part
        // chip repeats the footer's Parts chip (filled blue when focused).
        let text = p.width_in(Face::Condensed, &label, 16).round() as i32;
        // In the parts view the unsaved dot belongs to the row, not the status bar.
        let dirty = self.patches[slot].dirty;
        let dot = if dirty { 14 } else { 0 };
        let tab_w = (34 + text + 10 + dot).min(400);
        tab(p, Rect(r.0, r.1, tab_w, 25), edge, false);
        let chip = Rect(r.0 + 6, r.1 + 4, 20, 17);
        if focused {
            p.round_rect(chip, 3, BLUE);
        } else {
            p.round_rect(chip, 3, OUTLINE);
            p.round_rect(
                Rect(chip.0 + 1, chip.1 + 1, chip.2 - 2, chip.3 - 2),
                2,
                BACKGROUND,
            );
        }
        super::rack::center(
            p,
            (chip.0 + 10) as f32,
            (chip.1 + 1) as f32,
            13,
            &format!("{}", part + 1),
            if focused { BACKGROUND } else { INK2 },
        );
        let end = p.fit_in(
            Face::Condensed,
            r.0 + 33,
            r.1 + 4,
            16,
            tab_w - 33 - 6 - dot,
            &label,
            if focused { INK } else { INK2 },
        );
        if dirty {
            p.disc((end + 9) as f32, (r.1 + 13) as f32, 4., AMBER);
        }
        let level = format!(
            "{:.0}%{}",
            self.volumes[part],
            if self.enabled[part] { "" } else { "  off" }
        );
        let width = p.width_in(Face::Condensed, &level, 13).round() as i32;
        tab(
            p,
            Rect(r.0 + r.2 - width - 16, r.1, width + 16, 22),
            edge,
            true,
        );
        p.text_right(
            Face::Condensed,
            r.0 + r.2 - 8,
            r.1 + 3,
            13,
            &level,
            if focused { INK2 } else { INK3 },
        );
        if focused {
            p.rect(Rect(r.0, r.1 + 25, 3, r.3 - 27), BLUE);
        }
    }

    /// Normalized amplitude envelope stages from native time conversions on the
    /// device, simulated on the desktop.
    pub(super) fn envelope_fractions(&self) -> [f32; 4] {
        let envelope = if let Some(d) = &self.device {
            d.display.envelope
        } else {
            [
                (self.get("attack") / 10.).sqrt(),
                (self.get("decay") / 10.).sqrt(),
                self.get("sustain") / 100.,
                (self.get("release") / 10.).sqrt(),
            ]
        };
        envelope.map(|v| v.clamp(0., 1.))
    }

    fn main_column(&mut self, p: &mut Painter, several: bool, touched: Option<LiveTarget>) {
        let macros = !self.resonate_performance_active() && self.macro_performance_shown();
        if macros {
            self.main_macro_column(p, several);
            self.main_sources(p, touched);
            return;
        }
        if (several || self.part != 0) && self.slider_role() != 0 {
            p.text_right(
                Face::Condensed,
                792,
                2,
                16,
                &format!("Part {}", self.part + 1),
                INK2,
            );
        }
        if self.resonate_performance_active() {
            self.main_module_column(p, touched);
        } else {
            match self.slider_role() {
                0 => self.amplitude(p, touched),
                role => self.slider_levels(p, role),
            }
            self.grain_window(p, touched);
            for lfo in 0..2 {
                self.lfo_block(p, lfo, touched);
            }
        }
        self.main_sources(p, touched);
    }

    /// The amplitude envelope inside a plot box: a dark fill below 2-pixel
    /// blue strokes, the `lit` stage (0 attack to 3 release) in 4-pixel ink.
    /// Returns the stage corners for breakpoint marks.
    pub(super) fn draw_envelope(
        &self,
        p: &mut Painter,
        (left, right, top, bottom): (f32, f32, f32, f32),
        lit: Option<usize>,
        color: Color,
    ) -> [(f32, f32); 3] {
        let [a, d, s, r] = self.envelope_fractions();
        let y = |level: f32| bottom - level * (bottom - top);
        let width = right - left;
        let xa = left + a / 3. * width;
        let xd = left + (a + d) / 3. * width;
        let xr = (right - r / 3. * width).max(xd);
        let fall = |t: f32| ((-4. * t).exp() - (-4f32).exp()) / (1. - (-4f32).exp());
        let curve = |x0: f32, x1: f32, from: f32, to: f32| -> Vec<(f32, f32)> {
            (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.;
                    (x0 + (x1 - x0) * t, y(to + (from - to) * fall(t)))
                })
                .collect()
        };
        let segments = [
            vec![(left, bottom), (xa, top)],
            curve(xa, xd, 1., s),
            vec![(xd, y(s)), (xr, y(s))],
            curve(xr, right, s, 0.),
        ];
        let all: Vec<_> = segments.iter().flatten().copied().collect();
        fill_under(
            p,
            &all,
            bottom,
            if color == MAIN_CURVE {
                MAIN_CURVE_FILL
            } else {
                CURVE_FILL
            },
        );
        for (i, segment) in segments.iter().enumerate() {
            if lit != Some(i) {
                p.stroke(segment, 2, color);
            }
        }
        if let Some(i) = lit {
            p.stroke(&segments[i], 4, INK);
        }
        [(xa, top), (xd, y(s)), (xr, y(s))]
    }

    fn amplitude(&mut self, p: &mut Painter, touched: Option<LiveTarget>) {
        p.text_in(Face::Condensed, 552, 0, 16, "Amplitude", INK2);
        if self.main_rows().len() > 1 || self.part != 0 {
            // The same filled chip as the focused lane and the footer's Parts.
            let chip = Rect(772, 1, 20, 17);
            p.round_rect(chip, 3, BLUE);
            super::rack::center(p, 782., 2., 13, &format!("{}", self.part + 1), BACKGROUND);
        }
        p.round_rect(Rect(552, 21, 240, 50), 3, WELL);
        let lit = ["attack", "decay", "sustain", "release"]
            .iter()
            .position(|id| touched == Some(LiveTarget::Setting(self.setting_index(id))));
        self.draw_envelope(
            p,
            (PLOT_LEFT, PLOT_RIGHT, 27., 67.),
            lit,
            super::main_face::CURVE,
        );
        for (n, (key, id)) in [
            ("A", "attack"),
            ("D", "decay"),
            ("S", "sustain"),
            ("R", "release"),
        ]
        .into_iter()
        .enumerate()
        {
            let value = if id == "sustain" {
                format!("{:.0}%", self.get(id))
            } else {
                seconds(self.get(id))
            };
            let color = if lit == Some(n) { AMBER } else { INK2 };
            let x = 552 + n as i32 * 60;
            p.text_in(
                Face::Condensed,
                x,
                74,
                13,
                key,
                if lit == Some(n) { AMBER } else { INK3 },
            );
            p.fit_in(Face::Condensed, x + 13, 74, 13, 46, &value, color);
        }
        self.hits.push(Hit {
            r: Rect(552, 0, 248, 96),
            a: Action::Op("envelope"),
        });
    }

    /// The ADSR sliders' alternate roles: voice or part levels, or voice pitches.
    fn slider_levels(&mut self, p: &mut Painter, role: usize) {
        let title = ["Amplitude", "Voice level", "Part level", "Voice pitch"][role.min(3)];
        p.text_in(Face::Condensed, 552, 2, 16, title, INK2);
        p.rect(Rect(552, 21, 240, 50), WELL);
        for i in 0..4 {
            let x = 552 + i as i32 * 60;
            let value = self.target_value(self.slider_target(i));
            if role == 3 {
                let note = Self::note(value as usize);
                let w = p.width_in(Face::Regular, &note, 20).round() as i32;
                p.text_in(Face::Regular, x + 29 - w / 2, 37, 20, &note, INK);
            } else {
                let level = (value / 100.).clamp(0., 1.);
                let h = (level * 40.).round() as i32;
                p.rect(Rect(x + 24, 25, 10, 40), OUTLINE);
                p.rect(Rect(x + 24, 65 - h, 10, h), BLUE);
            }
            p.text_in(Face::Condensed, x + 5, 51, 13, &format!("{}", i + 1), INK2);
            if role != 3 {
                let label = format!("{value:.0}%");
                let w = p.width_in(Face::Condensed, &label, 13).round() as i32;
                p.text_in(Face::Condensed, x + 29 - w / 2, 75, 13, &label, INK2);
            }
            self.hits.push(Hit {
                r: Rect(x, 20, 60, 76),
                a: Action::Slider(i),
            });
        }
    }

    fn grain_window(&mut self, p: &mut Painter, touched: Option<LiveTarget>) {
        p.text_in(Face::Condensed, 552, 98, 16, "Grain window", INK2);
        let length = self.param_value(1, self.patch().params[1], false);
        if touched == Some(LiveTarget::Param(1, false)) {
            p.text_right(Face::Bold, 792, 98, 16, &length, AMBER);
        } else {
            p.text_right(Face::Regular, 792, 98, 16, &length, INK);
        }
        p.rect(Rect(552, 119, 240, 50), WELL);
        let (top, bottom) = (125., 165.);
        let points: Vec<(f32, f32)> = self
            .envelope_curve(true)
            .into_iter()
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .map(|(x, y)| {
                (
                    PLOT_LEFT + x.clamp(0., 1.) * (PLOT_RIGHT - PLOT_LEFT),
                    bottom - y.clamp(0., 1.) * (bottom - top),
                )
            })
            .collect();
        fill_under(p, &points, bottom, MAIN_CURVE_FILL);
        let lit = ["sides", "tilt", "curve"]
            .iter()
            .any(|id| touched == Some(LiveTarget::Setting(self.setting_index(id))));
        if lit {
            p.stroke(&points, 4, INK);
        } else {
            p.stroke(&points, 2, super::main_face::CURVE);
        }
        for (n, id) in ["sides", "tilt", "curve"].into_iter().enumerate() {
            let x = 552 + n as i32 * 80;
            let hot = touched == Some(LiveTarget::Setting(self.setting_index(id)));
            let name = ["Sides", "Tilt", "Curve"][n];
            let end = p.text_in(
                Face::Condensed,
                x,
                172,
                13,
                name,
                if hot { AMBER } else { INK3 },
            );
            p.fit_in(
                Face::Condensed,
                end + 4,
                172,
                13,
                552 + (n as i32 + 1) * 80 - end - 5,
                &format!("{:.0}%", self.get(id)),
                if hot { AMBER } else { INK2 },
            );
        }
        self.hits.push(Hit {
            r: Rect(552, 98, 248, 96),
            a: Action::Op("grain_window"),
        });
    }

    /// One LFO: title, wave glyph, engine-reported rate, the rolling output
    /// over the adaptive window, and its routes.
    fn lfo_block(&mut self, p: &mut Painter, lfo: usize, touched: Option<LiveTarget>) {
        let base = 198 + lfo as i32 * 68;
        p.text_in(
            Face::Condensed,
            552,
            base,
            16,
            &format!("LFO {}", lfo + 1),
            INK2,
        );
        let shape = self.get(&format!("lfo{}_wave", lfo + 1)) as usize;
        Self::wave_glyph(
            p,
            shape,
            Rect(608, base + 4, 14, 10),
            1,
            if touched
                == Some(LiveTarget::Setting(
                    self.setting_index(&format!("lfo{}_wave", lfo + 1)),
                ))
            {
                AMBER
            } else {
                INK2
            },
        );
        let rate = self
            .device
            .as_ref()
            .map(|d| d.display.lfo_speeds[lfo])
            .unwrap_or_else(|| self.get(&format!("lfo{}_rate", lfo + 1)));
        let rate_lit = touched
            == Some(LiveTarget::Setting(
                self.setting_index(&format!("lfo{}_rate", lfo + 1)),
            ));
        p.text_right(
            Face::Condensed,
            688,
            base,
            16,
            &format!("{rate:.2} Hz"),
            if rate_lit { AMBER } else { INK2 },
        );
        let well = Rect(552, base + 21, 136, 40);
        self.draw_lfo_trace(p, lfo, rate, well, (TRACE_RIGHT, 122.));
        let selected = self.patch().lfo_destinations[lfo];
        let mut targets = Vec::new();
        if let Some(d) = selected {
            targets.push(d);
        }
        for (d, value) in self.patch().routes[lfo].iter().enumerate() {
            if value.abs() > 0.001 && !targets.contains(&d) {
                targets.push(d);
            }
        }
        for (row, &dest) in targets.iter().take(2).enumerate() {
            let yy = base + 21 + row as i32 * 20;
            let hot = touched == Some(LiveTarget::Route(lfo, dest));
            let value = signed_percent(self.patch().routes[lfo][dest]);
            let value_width = p.width_in(Face::Condensed, &value, 13).ceil() as i32;
            let name = match dest {
                5 => "Amp",
                6 => "PanSpr",
                _ => catalog::DESTINATIONS[dest],
            };
            p.fit_in(
                Face::Condensed,
                698,
                yy,
                13,
                92 - value_width - 3,
                name,
                if hot { AMBER } else { INK },
            );
            p.text_right(
                Face::Condensed,
                792,
                yy,
                13,
                &value,
                if hot { AMBER } else { BLUE },
            );
        }
        if targets.is_empty() {
            p.text_in(Face::Condensed, 698, base + 21, 13, "No route", INK3);
        }
        if targets.len() > 2 {
            p.text_right(
                Face::Condensed,
                792,
                base,
                13,
                &format!("+{}", targets.len() - 2),
                INK2,
            );
        }
        self.hits.push(Hit {
            r: Rect(552, base, 248, 66),
            a: Action::Op(if lfo == 0 { "lfo1" } else { "lfo2" }),
        });
    }

    /// The engine output of one LFO in `well` over the adaptive window: a
    /// zero line, the wave or its swept band, a dot at the current value.
    /// `(right, width)` place the newest column and the window's span.
    pub(super) fn draw_lfo_trace(
        &self,
        p: &mut Painter,
        lfo: usize,
        rate: f32,
        well: Rect,
        (right, width): (f32, f32),
    ) {
        p.rect(well, WELL);
        let middle = (well.1 + well.3 / 2) as f32;
        p.rect(Rect(well.0, middle as i32, well.2, 1), RULE);
        let window = lfo_window(rate);
        let (points, step) = self.lfo_points(lfo, rate, window, (right, width));
        let y = |v: f32| middle - v.clamp(-1., 1.) * (well.3 as f32 / 2. - 4.);
        p.clip(Some(well));
        let band = lfo_band_seconds(rate);
        if band > 0. {
            // Each column spans the readings of the last `band` seconds.
            // Dark studio: a wash fill with thin blue edges, never a bright block.
            let span = (band / step).ceil().max(1.) as usize;
            let mut tops = Vec::with_capacity(points.len());
            let mut bottoms = Vec::with_capacity(points.len());
            for (i, (x, ..)) in points.iter().enumerate() {
                let range = &points[i.saturating_sub(span - 1)..=i];
                let lo = range.iter().map(|b| b.1).fold(f32::INFINITY, f32::min);
                let hi = range.iter().map(|b| b.2).fold(f32::NEG_INFINITY, f32::max);
                let (top, bottom) = (y(hi), y(lo));
                let width = points
                    .get(i + 1)
                    .map_or(2, |next| (next.0 - x).ceil().max(1.) as i32);
                p.rect(
                    Rect(
                        x.round() as i32,
                        top.round() as i32,
                        width,
                        (bottom - top).round() as i32 + 1,
                    ),
                    BLUE_WASH,
                );
                tops.push((*x, top));
                bottoms.push((*x, bottom));
            }
            p.stroke(&tops, 1, BLUE);
            p.stroke(&bottoms, 1, BLUE);
        }
        // The wave is drawn up to 5 Hz; from there the band alone shows it,
        // since a line would only zigzag at that width.
        if band == 0. {
            let line: Vec<(f32, f32)> = points
                .iter()
                .map(|(x, _, _, last)| (*x, y(*last)))
                .collect();
            if rate >= SWEPT_HZ {
                // From 2 Hz each column's swept range is drawn as the band
                // is: a wash with its extremes joined as 1-pixel blue edges,
                // so a wide trace never becomes a bright block.
                let mut tops = Vec::with_capacity(points.len());
                let mut bottoms = Vec::with_capacity(points.len());
                for (i, (x, lo, hi, _)) in points.iter().enumerate() {
                    let (top, bottom) = (y(*hi), y(*lo));
                    let width = points
                        .get(i + 1)
                        .map_or(2, |next| (next.0 - x).ceil().max(1.) as i32);
                    p.rect(
                        Rect(
                            x.round() as i32,
                            top.round() as i32,
                            width,
                            (bottom - top).round() as i32 + 1,
                        ),
                        BLUE_WASH,
                    );
                    tops.push((*x, top));
                    bottoms.push((*x, bottom));
                }
                p.stroke(&tops, 1, BLUE);
                p.stroke(&bottoms, 1, BLUE);
            } else if rate < SWEPT_HZ {
                for (x, lo, hi, _) in &points {
                    let (top, bottom) = (y(*hi), y(*lo));
                    if bottom - top > 2. {
                        p.rect(
                            Rect(
                                x.round() as i32,
                                top.round() as i32,
                                2,
                                (bottom - top).round() as i32,
                            ),
                            BLUE,
                        );
                    }
                }
            }
            p.stroke(&line, 2, BLUE);
        }
        p.clip(None);
        if let Some((x, _, _, last)) = points.last() {
            p.disc(*x, y(*last), if well.3 < 30 { 2. } else { 3.5 }, INK);
        }
    }

    /// Trace columns as (x, min, max, last) from the newest at the right edge,
    /// with the duration one column covers. Device columns are engine readback.
    fn lfo_points(
        &self,
        lfo: usize,
        rate: f32,
        window: f64,
        (right, span): (f32, f32),
    ) -> (Vec<(f32, f32, f32, f32)>, f32) {
        let width = LFO_COLUMNS as f32;
        // Pixels per stored column.
        let scale = span / width;
        if let Some(d) = &self.device {
            let trace = &d.display.lfo_traces[lfo];
            let step = trace.bucket_seconds();
            let visible = (window / step).ceil().clamp(1., LFO_COLUMNS as f64);
            let now = trace.index_at(Instant::now().duration_since(d.display.epoch).as_secs_f64());
            let newest = trace.buckets().back().map(|b| b.index).unwrap_or(now);
            let now = now.max(newest);
            let pixels = span / visible as f32;
            let points = trace
                .buckets()
                .iter()
                .filter(|b| ((now - b.index) as f64) < visible)
                .map(
                    |&LfoBucket {
                         index,
                         min,
                         max,
                         last,
                     }| {
                        (right - (now - index) as f32 * pixels, min, max, last)
                    },
                )
                .collect();
            (points, step as f32)
        } else {
            let elapsed = self.demo_elapsed();
            let shape = self.get(&format!("lfo{}_wave", lfo + 1)) as usize;
            let step = window as f32 / width;
            let points = (0..LFO_COLUMNS)
                .rev()
                .map(|k| {
                    // Sampled once per frame like the engine readback.
                    let t = ((elapsed - k as f32 * step) * DISPLAY_HZ).floor() / DISPLAY_HZ;
                    let v = demo_lfo_value(shape, t * rate);
                    (right - k as f32 * scale, v, v, v)
                })
                .collect();
            (points, step)
        }
    }

    /// Seconds since the desktop demo started, for its simulated LFOs.
    pub(super) fn demo_elapsed(&self) -> f32 {
        if let Some(t) = self.demo_clock {
            return t;
        }
        self.demo_started.elapsed().as_secs_f32()
    }

    pub(super) fn wave_glyph(p: &mut Painter, shape: usize, r: Rect, width: i32, color: Color) {
        let points: Vec<(f32, f32)> = match shape {
            0 => (0..=16)
                .map(|i| {
                    (
                        i as f32,
                        -(i as f32 / 16. * std::f32::consts::TAU).sin() * 5.,
                    )
                })
                .collect(),
            1 => vec![
                (0., 2.),
                (3., 2.),
                (3., -4.),
                (7., -4.),
                (7., 4.),
                (11., 4.),
                (11., -1.),
                (16., -1.),
            ],
            2 => vec![(0., 5.), (8., -5.), (8., 5.), (16., -5.)],
            3 => vec![
                (0., 5.),
                (0., -5.),
                (8., -5.),
                (8., 5.),
                (16., 5.),
                (16., -5.),
            ],
            _ => vec![
                (0., 2.),
                (3., -3.),
                (6., 1.),
                (9., -4.),
                (12., 3.),
                (16., 0.),
            ],
        };
        let points: Vec<_> = points
            .into_iter()
            .map(|(a, b)| {
                (
                    r.0 as f32 + a * r.2 as f32 / 16.,
                    r.1 as f32 + (b + 5.) * r.3 as f32 / 10.,
                )
            })
            .collect();
        p.stroke_aa(&points, width as f32, color);
    }

    pub(super) fn routing_mode_label(&self) -> &'static str {
        if self.get("matrix_mode") > 0. {
            "Panel: Matrix"
        } else {
            "Panel: One-to-one"
        }
    }

    /// A source's routes in the focused patch, as "Spray +40%   Tilt +15%".

    pub(super) fn envelope_curve(&self, grain: bool) -> Vec<(f32, f32)> {
        if grain {
            return if let Some(d) = &self.device {
                d.display
                    .grain_window
                    .chunks_exact(2)
                    .map(|p| (p[0] / 127., p[1]))
                    .collect()
            } else {
                self.envelope_values(true)
                    .into_iter()
                    .enumerate()
                    .map(|(i, v)| (i as f32 / 96., v))
                    .collect()
            };
        }
        let [a, d, s, r] = self.envelope_fractions();
        vec![
            (0., 0.),
            (a / 3., 1.),
            ((a + d) / 3., s),
            (1. - r / 3., s),
            (1., 0.),
        ]
    }
}

/// The Studio Main (Slate, Slate Mono, Synthwave): a full-width waveform, a
/// sources strip, and four cards; a touched control floats over the wave.
const STUDIO_WAVE: Rect = Rect(0, 0, 800, 194);
const STUDIO_CARDS: i32 = 222;
impl App {
    /// The part waveforms in `field`, one row per shown part.
    fn wave_rows(&mut self, p: &mut Painter, field: Rect, touched: Option<LiveTarget>) {
        let rows = self.main_rows();
        if rows.len() > 1 {
            let n = rows.len() as i32;
            let height = (field.3 - 4 * (n - 1)) / n;
            for (i, part) in rows.iter().enumerate() {
                let y = field.1 + i as i32 * (height + 4);
                let h = if i + 1 == rows.len() {
                    field.1 + field.3 - y
                } else {
                    height
                };
                p.group(100 + *part as u64, |p| {
                    self.part_field(p, *part, Rect(field.0, y, field.2, h), false, touched)
                });
            }
        } else {
            p.group(100 + self.part as u64, |p| {
                self.part_field(p, self.part, field, true, touched)
            });
        }
    }
    fn main_studio(&mut self, p: &mut Painter) {
        let touched = self.readout_target();
        self.wave_rows(p, STUDIO_WAVE, touched);
        p.group(200, |p| {
            self.studio_sources(p, Rect(8, 198, 784, 20), touched);
            let w = 190;
            let card = |n: i32| Rect(8 + n * (w + 7), STUDIO_CARDS, w, 196);
            self.studio_amplitude(p, card(0), touched);
            self.studio_window(p, card(1), touched);
            for lfo in 0..2 {
                self.studio_lfo(p, card(2 + lfo as i32), lfo, touched);
            }
            self.floating_readout(p, Rect(548, 10, 240, 66), touched);
        });
        p.group(300, |p| self.main_status_bar(p, touched));
    }
    /// A card in the skin's plate style with its name; returns the content top.
    fn card(&self, p: &mut Painter, r: Rect, title: &str) -> i32 {
        super::rack::plate(p, r, title, None);
        r.1 + 38
    }
    fn studio_amplitude(&mut self, p: &mut Painter, r: Rect, touched: Option<LiveTarget>) {
        let top = self.card(p, r, "Amplitude");
        if self.main_rows().len() > 1 || self.part != 0 {
            let chip = Rect(r.0 + r.2 - 32, r.1 + 9, 20, 17);
            p.round_rect(chip, 3, BLUE);
            super::rack::center(
                p,
                (chip.0 + 10) as f32,
                (chip.1 + 1) as f32,
                13,
                &format!("{}", self.part + 1),
                BACKGROUND,
            );
        }
        let well = Rect(r.0 + 12, top, r.2 - 24, 90);
        p.round_rect(well, 4, WELL);
        let lit = ["attack", "decay", "sustain", "release"]
            .iter()
            .position(|id| touched == Some(LiveTarget::Setting(self.setting_index(id))));
        self.draw_envelope(
            p,
            (
                (well.0 + 5) as f32,
                (well.0 + well.2 - 5) as f32,
                (well.1 + 6) as f32,
                (well.1 + well.3 - 6) as f32,
            ),
            lit,
            super::main_face::CURVE,
        );
        for (n, (key, id)) in [
            ("A", "attack"),
            ("D", "decay"),
            ("S", "sustain"),
            ("R", "release"),
        ]
        .into_iter()
        .enumerate()
        {
            let value = if id == "sustain" {
                format!("{:.0}%", self.get(id))
            } else {
                seconds(self.get(id))
            };
            let hot = lit == Some(n);
            let x = r.0 + 12 + (n as i32 % 2) * 88;
            let y = top + 100 + (n as i32 / 2) * 24;
            p.text_in(
                Face::Condensed,
                x,
                y + 1,
                13,
                key,
                if hot { AMBER } else { INK3 },
            );
            p.fit_in(
                Face::Bold,
                x + 14,
                y,
                16,
                70,
                &value,
                if hot { AMBER } else { INK },
            );
        }
        self.hits.push(Hit {
            r,
            a: Action::Op("envelope"),
        });
    }
    fn studio_window(&mut self, p: &mut Painter, r: Rect, touched: Option<LiveTarget>) {
        let top = self.card(p, r, "Grain");
        let well = Rect(r.0 + 12, top, r.2 - 24, 90);
        p.round_rect(well, 4, WELL);
        let (left, right) = ((well.0 + 5) as f32, (well.0 + well.2 - 5) as f32);
        let (ptop, bottom) = ((well.1 + 6) as f32, (well.1 + well.3 - 6) as f32);
        let points: Vec<(f32, f32)> = self
            .envelope_curve(true)
            .into_iter()
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .map(|(x, y)| {
                (
                    left + x.clamp(0., 1.) * (right - left),
                    bottom - y.clamp(0., 1.) * (bottom - ptop),
                )
            })
            .collect();
        fill_under(p, &points, bottom, MAIN_CURVE_FILL);
        let lit = ["sides", "tilt", "curve"]
            .iter()
            .any(|id| touched == Some(LiveTarget::Setting(self.setting_index(id))));
        p.stroke(
            &points,
            if lit { 4 } else { 2 },
            if lit { INK } else { super::main_face::CURVE },
        );
        // The window length in the title row; Sides, Tilt and Curve as two
        // rows of name and value, values right-aligned so none is cut.
        let length = self.param_value(1, self.patch().params[1], false);
        let hot = touched == Some(LiveTarget::Param(1, false));
        p.text_right(
            Face::Bold,
            r.0 + r.2 - 12,
            r.1 + 9,
            16,
            &length,
            if hot { AMBER } else { INK },
        );
        for (n, id) in ["sides", "tilt", "curve"].into_iter().enumerate() {
            let hot = touched == Some(LiveTarget::Setting(self.setting_index(id)));
            let name = ["Sides", "Tilt", "Curve"][n];
            let y = top + 100 + (n as i32 / 2) * 24;
            let (x, right) = if n % 2 == 0 {
                (r.0 + 12, r.0 + 88)
            } else {
                (r.0 + 100, r.0 + r.2 - 12)
            };
            p.text_in(
                Face::Condensed,
                x,
                y + 1,
                13,
                name,
                if hot { AMBER } else { INK3 },
            );
            p.text_right(
                Face::Bold,
                right,
                y,
                16,
                &format!("{:.0}%", self.get(id)),
                if hot { AMBER } else { INK },
            );
        }
        self.hits.push(Hit {
            r,
            a: Action::Op("grain_window"),
        });
    }
    fn studio_lfo(&mut self, p: &mut Painter, r: Rect, lfo: usize, touched: Option<LiveTarget>) {
        let top = self.card(p, r, &format!("LFO {}", lfo + 1));
        let wave_id = format!("lfo{}_wave", lfo + 1);
        let shape = self.get(&wave_id) as usize;
        let wave_hot = touched == Some(LiveTarget::Setting(self.setting_index(&wave_id)));
        let title_end = r.0
            + 20
            + p.width_in(Face::Bold, &format!("LFO {}", lfo + 1), 16)
                .ceil() as i32;
        Self::wave_glyph(
            p,
            shape,
            Rect(title_end + 8, r.1 + 13, 14, 10),
            1,
            if wave_hot { AMBER } else { INK2 },
        );
        let rate = self
            .device
            .as_ref()
            .map(|d| d.display.lfo_speeds[lfo])
            .unwrap_or_else(|| self.get(&format!("lfo{}_rate", lfo + 1)));
        let rate_hot = touched
            == Some(LiveTarget::Setting(
                self.setting_index(&format!("lfo{}_rate", lfo + 1)),
            ));
        p.text_right(
            Face::Bold,
            r.0 + r.2 - 12,
            r.1 + 9,
            16,
            &format!("{rate:.2} Hz"),
            if rate_hot { AMBER } else { INK },
        );
        let well = Rect(r.0 + 12, top, r.2 - 24, 90);
        self.draw_lfo_trace(
            p,
            lfo,
            rate,
            well,
            ((well.0 + well.2 - 8) as f32, (well.2 - 16) as f32),
        );
        let selected = self.patch().lfo_destinations[lfo];
        let mut targets = Vec::new();
        if let Some(d) = selected {
            targets.push(d);
        }
        for (d, value) in self.patch().routes[lfo].iter().enumerate() {
            if value.abs() > 0.001 && !targets.contains(&d) {
                targets.push(d);
            }
        }
        for (row, &dest) in targets.iter().take(2).enumerate() {
            let y = top + 100 + row as i32 * 24;
            let hot = touched == Some(LiveTarget::Route(lfo, dest));
            let value = signed_percent(self.patch().routes[lfo][dest]);
            let vw = p.width_in(Face::Bold, &value, 16).ceil() as i32;
            let name = match dest {
                5 => "Amp",
                6 => "PanSpr",
                _ => catalog::DESTINATIONS[dest],
            };
            p.fit_in(
                Face::Condensed,
                r.0 + 12,
                y,
                16,
                r.2 - 30 - vw,
                name,
                if hot { AMBER } else { INK },
            );
            p.text_right(
                Face::Bold,
                r.0 + r.2 - 12,
                y,
                16,
                &value,
                if hot { AMBER } else { BLUE },
            );
        }
        if targets.is_empty() {
            p.text_in(Face::Condensed, r.0 + 12, top + 100, 16, "No route", INK3);
        }
        if targets.len() > 2 {
            p.text_right(
                Face::Condensed,
                r.0 + r.2 - 12,
                r.1 + r.3 - 20,
                13,
                &format!("+{} more", targets.len() - 2),
                INK2,
            );
        }
        self.hits.push(Hit {
            r,
            a: Action::Op(if lfo == 0 { "lfo1" } else { "lfo2" }),
        });
    }
    /// CV inputs and macros on one line under the waveform.
    fn studio_sources(&mut self, p: &mut Painter, r: Rect, touched: Option<LiveTarget>) {
        let mut x = r.0 + 4;
        for cv in 0..2 {
            let dest = self.patch().cv_destinations[cv];
            let routed = self.patch().routes[cv + 2].iter().any(|d| *d != 0.);
            let end = p.text_in(Face::Bold, x, r.1 + 2, 13, &format!("CV{}", cv + 1), INK2);
            let label = match (routed, dest) {
                (false, _) => "No routes".to_string(),
                (true, Some(d)) => format!(
                    "{} {}",
                    catalog::DESTINATION_SHORT[d],
                    signed_percent(self.patch().routes[cv + 2][d])
                ),
                (true, None) => "Routed".into(),
            };
            let hot = dest.is_some_and(|d| touched == Some(LiveTarget::Route(cv + 2, d)));
            p.fit_in(
                Face::Condensed,
                end + 6,
                r.1 + 2,
                13,
                130,
                &label,
                if hot {
                    AMBER
                } else if routed {
                    INK
                } else {
                    INK3
                },
            );
            self.hits.push(Hit {
                r: Rect(x, r.1, 180, r.3),
                a: Action::Op(if cv == 0 { "cv1" } else { "cv2" }),
            });
            x += 180;
        }
        for m in 0..4 {
            let mx = r.0 + r.2 - 4 - (4 - m as i32) * 98;
            let color = MACRO_COLORS[m];
            let control = &self.patch().macros.0[m];
            p.text_in(Face::Bold, mx, r.1 + 2, 13, &format!("M{}", m + 1), color);
            let rail = Rect(mx + 28, r.1 + 9, 60, 2);
            p.rect(rail, OUTLINE);
            let manual = rail.0 + (control.fraction(control.value) * rail.2 as f32).round() as i32;
            p.rect(Rect(rail.0, rail.1, manual - rail.0, 2), color);
            p.rect(Rect(manual - 1, rail.1 - 4, 3, 10), INK);
            let live = rail.0 as f32 + control.fraction(self.macro_output(m)) * rail.2 as f32;
            if (live - manual as f32).abs() > 0.5 {
                p.disc_aa(live, rail.1 as f32 + 1., 3.2, color);
            }
        }
    }
    /// The touched control, a pickup or a notice as a card over the waveform.
    fn floating_readout(&mut self, p: &mut Painter, r: Rect, touched: Option<LiveTarget>) {
        let (name, value, color) = if let Some((name, value, _)) = self.pickup_readout() {
            (name, value, VALUE_FOCUS)
        } else if self.toast_visible() {
            let color = if self.toast_error { RED } else { INK };
            (self.toast.clone(), String::new(), color)
        } else if let Some(target) = touched {
            let (name, value) = self.readout_text(target);
            (name, value, VALUE_FOCUS)
        } else if let Some(plug) = self.main_face.quick_focus {
            let state = if self.plug_on(plug) { "On" } else { "Off" };
            (
                format!("{} · {state}", plug.name()),
                "Select On/Off · Esc back".into(),
                INK2,
            )
        } else {
            return;
        };
        p.round_rect(Rect(r.0 - 1, r.1 - 1, r.2 + 2, r.3 + 2), 11, OUTLINE);
        p.round_rect(r, 10, PLATE);
        p.fit_in(
            Face::Condensed,
            r.0 + 14,
            r.1 + 8,
            16,
            r.2 - 28,
            &name,
            INK2,
        );
        if !value.is_empty() {
            p.fit_in(Face::Bold, r.0 + 14, r.1 + 32, 24, r.2 - 28, &value, color);
        }
    }
}

/// The Readout Main (Matrix, Blueprint): the waveform over a ruled table of
/// values and traces, like an instrument's status panel.
const READOUT_WAVE: Rect = Rect(0, 0, 800, 196);
impl App {
    fn main_readout(&mut self, p: &mut Painter) {
        let touched = self.readout_target();
        self.wave_rows(p, READOUT_WAVE, touched);
        p.group(200, |p| {
            p.rect(Rect(0, 200, 800, 1), INK3);
            for x in [268, 536] {
                p.rect(Rect(x, 206, 1, 210), RULE);
            }
            self.readout_amplitude(p, 12, 256, touched);
            self.readout_modulation(p, 280, 524, touched);
            self.readout_inputs(p, 548, 788, touched);
        });
        p.group(300, |p| self.main_status_bar(p, touched));
    }
    /// One table row: a label, a dotted leader and a right-aligned value.
    fn leader(
        p: &mut Painter,
        (left, right, y): (i32, i32, i32),
        label: &str,
        value: &str,
        hot: bool,
    ) {
        let end = p.text_in(
            Face::Condensed,
            left,
            y,
            16,
            label,
            if hot { AMBER } else { INK2 },
        );
        let start = p.text_right(
            Face::Bold,
            right,
            y,
            16,
            value,
            if hot { AMBER } else { INK },
        );
        let mut x = end + 6;
        while x < start - 6 {
            p.rect(Rect(x, y + 13, 1, 1), INK3);
            x += 4;
        }
    }
    fn heading(p: &mut Painter, x: i32, y: i32, text: &str) {
        p.text_in(Face::Bold, x, y, 13, &text.to_uppercase(), INK3);
    }
    fn readout_amplitude(
        &mut self,
        p: &mut Painter,
        left: i32,
        right: i32,
        touched: Option<LiveTarget>,
    ) {
        Self::heading(p, left, 208, "Amplitude");
        let lit = ["attack", "decay", "sustain", "release"]
            .iter()
            .position(|id| touched == Some(LiveTarget::Setting(self.setting_index(id))));
        for (n, (name, id)) in [
            ("Attack", "attack"),
            ("Decay", "decay"),
            ("Sustain", "sustain"),
            ("Release", "release"),
        ]
        .into_iter()
        .enumerate()
        {
            let value = if id == "sustain" {
                format!("{:.0}%", self.get(id))
            } else {
                seconds(self.get(id))
            };
            Self::leader(
                p,
                (left, right, 228 + n as i32 * 22),
                name,
                &value,
                lit == Some(n),
            );
        }
        let length = self.param_value(1, self.patch().params[1], false);
        Self::leader(
            p,
            (left, right, 316),
            "Window",
            &length,
            touched == Some(LiveTarget::Param(1, false)),
        );
        let mut x = left;
        for id in ["sides", "tilt", "curve"] {
            let hot = touched == Some(LiveTarget::Setting(self.setting_index(id)));
            let label = format!("{} {:.0}%", &id[..1].to_uppercase(), self.get(id));
            let full = format!(
                "{}{} {:.0}%",
                &id[..1].to_uppercase(),
                &id[1..],
                self.get(id)
            );
            let text = if p.width_in(Face::Condensed, &full, 13) < 76. {
                full
            } else {
                label
            };
            p.text_in(
                Face::Condensed,
                x,
                342,
                13,
                &text,
                if hot { AMBER } else { INK2 },
            );
            x += 84;
        }
        let well = Rect(left, 364, right - left, 48);
        p.rect(well, WELL);
        p.outline(well, 1, RULE);
        self.draw_envelope(
            p,
            (
                (well.0 + 4) as f32,
                (well.0 + well.2 - 4) as f32,
                (well.1 + 5) as f32,
                (well.1 + well.3 - 5) as f32,
            ),
            lit,
            super::main_face::CURVE,
        );
        self.hits.push(Hit {
            r: Rect(left, 206, right - left, 210),
            a: Action::Op("envelope"),
        });
        // The Window, Sides, Tilt and Curve rows open the grain window.
        self.hits.push(Hit {
            r: Rect(left, 314, right - left, 46),
            a: Action::Op("grain_window"),
        });
    }
    fn readout_modulation(
        &mut self,
        p: &mut Painter,
        left: i32,
        right: i32,
        touched: Option<LiveTarget>,
    ) {
        Self::heading(p, left, 208, "Modulation");
        for lfo in 0..2 {
            let y = 228 + lfo as i32 * 94;
            let wave_id = format!("lfo{}_wave", lfo + 1);
            let wi = self.setting_index(&wave_id);
            let shape = Self::val_text(&self.catalog[wi], self.get(&wave_id));
            let rate = self
                .device
                .as_ref()
                .map(|d| d.display.lfo_speeds[lfo])
                .unwrap_or_else(|| self.get(&format!("lfo{}_rate", lfo + 1)));
            let rate_hot = touched
                == Some(LiveTarget::Setting(
                    self.setting_index(&format!("lfo{}_rate", lfo + 1)),
                ));
            let end = p.text_in(Face::Bold, left, y, 16, &format!("LFO {}", lfo + 1), INK);
            p.text_in(
                Face::Condensed,
                end + 10,
                y,
                16,
                &shape,
                if touched == Some(LiveTarget::Setting(wi)) {
                    AMBER
                } else {
                    INK2
                },
            );
            p.text_right(
                Face::Bold,
                right,
                y,
                16,
                &format!("{rate:.2} Hz"),
                if rate_hot { AMBER } else { INK },
            );
            let well = Rect(left, y + 22, right - left, 40);
            self.draw_lfo_trace(
                p,
                lfo,
                rate,
                well,
                ((well.0 + well.2 - 6) as f32, (well.2 - 12) as f32),
            );
            p.outline(well, 1, RULE);
            let selected = self.patch().lfo_destinations[lfo];
            let mut targets = Vec::new();
            if let Some(d) = selected {
                targets.push(d);
            }
            for (d, value) in self.patch().routes[lfo].iter().enumerate() {
                if value.abs() > 0.001 && !targets.contains(&d) {
                    targets.push(d);
                }
            }
            match targets.first() {
                Some(&dest) => {
                    let hot = touched == Some(LiveTarget::Route(lfo, dest));
                    let more = if targets.len() > 1 {
                        format!("  +{}", targets.len() - 1)
                    } else {
                        String::new()
                    };
                    Self::leader(
                        p,
                        (left, right, y + 66),
                        &format!("> {}{more}", catalog::DESTINATIONS[dest]),
                        &signed_percent(self.patch().routes[lfo][dest]),
                        hot,
                    );
                }
                None => {
                    p.text_in(Face::Condensed, left, y + 66, 16, "> No route", INK3);
                }
            }
            self.hits.push(Hit {
                r: Rect(left, y, right - left, 88),
                a: Action::Op(if lfo == 0 { "lfo1" } else { "lfo2" }),
            });
        }
    }
    fn readout_inputs(
        &mut self,
        p: &mut Painter,
        left: i32,
        right: i32,
        touched: Option<LiveTarget>,
    ) {
        Self::heading(p, left, 208, "Inputs");
        for cv in 0..2 {
            let y = 228 + cv as i32 * 22;
            let dest = self.patch().cv_destinations[cv];
            let routed = self.patch().routes[cv + 2].iter().any(|d| *d != 0.);
            let (label, value) = match (routed, dest) {
                (true, Some(d)) => (
                    format!("CV {} > {}", cv + 1, catalog::DESTINATION_SHORT[d]),
                    signed_percent(self.patch().routes[cv + 2][d]),
                ),
                (true, None) => (format!("CV {}", cv + 1), "Routed".into()),
                (false, _) => (format!("CV {}", cv + 1), "None".into()),
            };
            let hot = dest.is_some_and(|d| touched == Some(LiveTarget::Route(cv + 2, d)));
            Self::leader(p, (left, right, y), &label, &value, hot);
            self.hits.push(Hit {
                r: Rect(left, y, right - left, 22),
                a: Action::Op(if cv == 0 { "cv1" } else { "cv2" }),
            });
        }
        for m in 0..4 {
            let y = 280 + m as i32 * 20;
            let color = MACRO_COLORS[m];
            let control = &self.patch().macros.0[m];
            p.text_in(Face::Bold, left, y, 13, &format!("M{}", m + 1), color);
            let rail = Rect(left + 30, y + 7, right - left - 80, 3);
            p.rect(rail, OUTLINE);
            let manual = rail.0 + (control.fraction(control.value) * rail.2 as f32).round() as i32;
            p.rect(Rect(rail.0, rail.1, manual - rail.0, rail.3), color);
            p.rect(Rect(manual - 1, rail.1 - 4, 3, 11), INK);
            p.text_right(
                Face::Condensed,
                right,
                y,
                13,
                &control.percent(control.value),
                INK2,
            );
        }
        p.rect(Rect(left, 364, right - left, 1), RULE);
        let (name, value, color) = if let Some((name, value, _)) = self.pickup_readout() {
            (name, value, VALUE_FOCUS)
        } else if self.toast_visible() {
            (
                self.toast.clone(),
                String::new(),
                if self.toast_error { RED } else { INK },
            )
        } else if let Some(target) = touched {
            let (name, value) = self.readout_text(target);
            (name, value, VALUE_FOCUS)
        } else {
            ("Readout".into(), "Turn a control".into(), INK3)
        };
        p.fit_in(
            Face::Bold,
            left,
            370,
            13,
            right - left,
            &name.to_uppercase(),
            INK3,
        );
        if !value.is_empty() {
            let face = if color == INK3 {
                Face::Condensed
            } else {
                Face::Bold
            };
            p.fit_in(face, left, 388, 20, right - left, &value, color);
        } else {
            p.fit_in(Face::Condensed, left, 388, 16, right - left, &name, color);
        }
    }
}

/// The Module Main (Panel): the waveform in a screen bezel, and Envelope,
/// Grain and LFO modules with knobs showing the patch's values.
impl App {
    fn main_module(&mut self, p: &mut Painter) {
        let touched = self.readout_target();
        super::rack::plate(p, Rect(8, 4, 784, 206), "", None);
        self.wave_rows(p, Rect(22, 16, 756, 162), touched);
        p.group(200, |p| {
            self.studio_sources(p, Rect(22, 184, 756, 20), touched);
            self.module_envelope(p, Rect(8, 216, 300, 200), touched);
            self.module_grain(p, Rect(316, 216, 236, 200), touched);
            self.module_lfos(p, Rect(560, 216, 232, 200), touched);
            self.floating_readout(p, Rect(530, 24, 240, 66), touched);
        });
        p.group(300, |p| self.main_status_bar(p, touched));
    }
    /// A display knob for a setting: its value inside, amber when touched.
    fn value_knob(
        &self,
        p: &mut Painter,
        (x, y): (f32, f32),
        id: &str,
        label: &str,
        (value, unit): (String, &str),
        touched: Option<LiveTarget>,
    ) {
        let i = self.setting_index(id);
        let target = LiveTarget::Setting(i);
        let hot = touched == Some(target);
        super::rack::knob(
            p,
            super::rack::Knob {
                caption_width: 0.,
                unit,
                x,
                y,
                r: 26.,
                base: self.range_fraction(target, self.get(id)),
                live: None,
                zero: None,
                label,
                value: &value,
                value_color: if hot { AMBER } else { INK },
                arcs: Vec::new(),
                focus: hot.then_some(AMBER),
                legend: "",
            },
        );
    }
    fn module_envelope(&mut self, p: &mut Painter, r: Rect, touched: Option<LiveTarget>) {
        super::rack::plate(p, r, "Envelope", None);
        for (n, (key, id)) in [
            ("A", "attack"),
            ("D", "decay"),
            ("S", "sustain"),
            ("R", "release"),
        ]
        .into_iter()
        .enumerate()
        {
            let v = self.get(id);
            let value = if id == "sustain" {
                (format!("{v:.0}"), "%")
            } else if v < 1. {
                (format!("{v:.2}"), "s")
            } else {
                (format!("{v:.1}"), "s")
            };
            let x = (r.0 + 40 + n as i32 * 73) as f32;
            self.value_knob(p, (x, (r.1 + 96) as f32), id, key, value, touched);
        }
        let lit = ["attack", "decay", "sustain", "release"]
            .iter()
            .position(|id| touched == Some(LiveTarget::Setting(self.setting_index(id))));
        let well = Rect(r.0 + 14, r.1 + 148, r.2 - 28, 40);
        p.rect(well, WELL);
        self.draw_envelope(
            p,
            (
                (well.0 + 4) as f32,
                (well.0 + well.2 - 4) as f32,
                (well.1 + 4) as f32,
                (well.1 + well.3 - 4) as f32,
            ),
            lit,
            super::main_face::CURVE,
        );
        self.hits.push(Hit {
            r,
            a: Action::Op("envelope"),
        });
    }
    fn module_grain(&mut self, p: &mut Painter, r: Rect, touched: Option<LiveTarget>) {
        super::rack::plate(p, r, "Grain", None);
        let length = self.param_value(1, self.patch().params[1], false);
        let hot = touched == Some(LiveTarget::Param(1, false));
        p.text_right(
            Face::Bold,
            r.0 + r.2 - 14,
            r.1 + 9,
            16,
            &length,
            if hot { AMBER } else { INK },
        );
        for (n, (name, id)) in [("Sides", "sides"), ("Tilt", "tilt"), ("Curve", "curve")]
            .into_iter()
            .enumerate()
        {
            let x = (r.0 + 44 + n as i32 * 74) as f32;
            let value = (format!("{:.0}", self.get(id)), "%");
            self.value_knob(p, (x, (r.1 + 96) as f32), id, name, value, touched);
        }
        let well = Rect(r.0 + 14, r.1 + 148, r.2 - 28, 40);
        p.rect(well, WELL);
        let (left, right) = ((well.0 + 4) as f32, (well.0 + well.2 - 4) as f32);
        let (top, bottom) = ((well.1 + 4) as f32, (well.1 + well.3 - 4) as f32);
        let points: Vec<(f32, f32)> = self
            .envelope_curve(true)
            .into_iter()
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .map(|(x, y)| {
                (
                    left + x.clamp(0., 1.) * (right - left),
                    bottom - y.clamp(0., 1.) * (bottom - top),
                )
            })
            .collect();
        fill_under(p, &points, bottom, MAIN_CURVE_FILL);
        p.stroke(&points, 2, super::main_face::CURVE);
        self.hits.push(Hit {
            r,
            a: Action::Op("grain_window"),
        });
    }
    fn module_lfos(&mut self, p: &mut Painter, r: Rect, touched: Option<LiveTarget>) {
        super::rack::plate(p, r, "LFO", None);
        for lfo in 0..2 {
            let y = r.1 + 36 + lfo as i32 * 82;
            let rate = self
                .device
                .as_ref()
                .map(|d| d.display.lfo_speeds[lfo])
                .unwrap_or_else(|| self.get(&format!("lfo{}_rate", lfo + 1)));
            let rate_hot = touched
                == Some(LiveTarget::Setting(
                    self.setting_index(&format!("lfo{}_rate", lfo + 1)),
                ));
            let end = p.text_in(Face::Bold, r.0 + 14, y, 13, &format!("{}", lfo + 1), INK2);
            let shape = self.get(&format!("lfo{}_wave", lfo + 1)) as usize;
            Self::wave_glyph(p, shape, Rect(end + 6, y + 3, 14, 10), 1, INK2);
            p.text_right(
                Face::Bold,
                r.0 + r.2 - 14,
                y,
                13,
                &format!("{rate:.2} Hz"),
                if rate_hot { AMBER } else { INK },
            );
            let well = Rect(r.0 + 14, y + 18, r.2 - 28, 36);
            self.draw_lfo_trace(
                p,
                lfo,
                rate,
                well,
                ((well.0 + well.2 - 6) as f32, (well.2 - 12) as f32),
            );
            let dest = self.patch().lfo_destinations[lfo].or_else(|| {
                self.patch().routes[lfo]
                    .iter()
                    .position(|v| v.abs() > 0.001)
            });
            match dest {
                Some(d) => {
                    let hot = touched == Some(LiveTarget::Route(lfo, d));
                    let value = signed_percent(self.patch().routes[lfo][d]);
                    let vw = p.width_in(Face::Bold, &value, 13).ceil() as i32;
                    p.fit_in(
                        Face::Condensed,
                        r.0 + 14,
                        y + 58,
                        13,
                        r.2 - 34 - vw,
                        catalog::DESTINATIONS[d],
                        if hot { AMBER } else { INK2 },
                    );
                    p.text_right(
                        Face::Bold,
                        r.0 + r.2 - 14,
                        y + 58,
                        13,
                        &value,
                        if hot { AMBER } else { BLUE },
                    );
                }
                None => {
                    p.text_in(Face::Condensed, r.0 + 14, y + 58, 13, "No route", INK3);
                }
            }
            self.hits.push(Hit {
                r: Rect(r.0, y, r.2, 78),
                a: Action::Op(if lfo == 0 { "lfo1" } else { "lfo2" }),
            });
        }
    }
}
