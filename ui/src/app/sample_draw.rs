//! The Sample root's pages at the coordinates of wireframe 12 (Record) and
//! the 4.7 sketch (Sample), in section 5's tokens: the page strip, the
//! recording buffer with its wiper, the input meter, the fields and actions;
//! the page strip and the status bar with the live strip are the shared ones.
use super::components;
use super::rack::*;
use super::sample_root::{label, Field, Page, METER_FLOOR};
use super::*;

/// The recording buffer (item 2) and the meter's well (item 3).
const BUFFER: Rect = Rect(32, 88, 736, 76);
/// The meter stops short of the Clip mark so the loudest levels stay visible.
const METER: Rect = Rect(80, 190, 600, 16);
/// The Sample page's waveform strip, in the same top plate as the buffer.
const STRIP: Rect = Rect(32, 88, 736, 88);
/// Both pages share one frame: the wave plate on top, the actions plate at
/// the lower left and the settings plate at the lower right.
const TOP: Rect = Rect(16, 50, 768, 168);
const LEFT: Rect = Rect(16, 226, 274, 192);
const RIGHT: Rect = Rect(298, 226, 486, 192);
/// The three action tiles in the left plate, the two switch rows beneath
/// them, the dial row and the settings plate's bottom row.
const TILE_Y: i32 = 270;
const TILE: (i32, i32) = (76, 62);
const ROW: [i32; 2] = [348, 384];
const DIAL_Y: f32 = 322.;
const DIAL_X: [f32; 3] = [380., 541., 702.];
/// Start mode's segments; their label sits at the plate's left edge.
const SEGMENTS: Rect = Rect(442, 380, 326, 28);

fn tile(n: i32) -> Rect {
    Rect(32 + n * (TILE.0 + 6), TILE_Y, TILE.0, TILE.1)
}
/// A switch row as on the Patch pages: LED, name, value; focus brackets.
fn row(x: i32, y: i32, w: i32) -> Rect {
    Rect(x - 6, y - 4, w + 12, 30)
}
/// The bracket a page dial draws around itself (rack::knob's geometry).
fn dial(x: f32, unit: bool) -> Rect {
    let top = DIAL_Y - DIAL - 38.;
    let bottom = DIAL_Y + DIAL + if unit { 24. } else { 10. };
    Rect((x - 54.) as i32, top as i32, 108, (bottom - top) as i32)
}

/// Where a field sits on its page; pointer hits use the same rectangles.
pub(super) fn field_rect(page: Page, field: Field) -> Rect {
    match (page, field) {
        (Page::Record, Field::Record) => tile(0),
        (_, Field::Clear) => tile(1),
        (_, Field::Save) => tile(2),
        (Page::Sample, Field::Copy) => tile(0),
        (Page::Record, Field::Setting("sampling")) => row(32, ROW[0], 240),
        (Page::Record, Field::Setting("loop_rec")) => row(32, ROW[1], 240),
        (Page::Record, Field::Setting("rec_level")) => dial(DIAL_X[0], true),
        (Page::Record, Field::Setting("monitor")) => dial(DIAL_X[1], true),
        (Page::Record, Field::Setting("sample_size")) => dial(DIAL_X[2], true),
        (Page::Record, Field::Setting("start_mode")) => Rect(
            SEGMENTS.0 - 3,
            SEGMENTS.1 - 3,
            SEGMENTS.2 + 6,
            SEGMENTS.3 + 6,
        ),
        (Page::Sample, Field::Setting("normalize")) => row(32, ROW[0], 240),
        (Page::Sample, Field::Setting("convert")) => row(32, ROW[1], 240),
        (Page::Sample, Field::Setting("pitch")) => dial(DIAL_X[0], true),
        (Page::Sample, Field::Setting("tuning")) => dial(DIAL_X[1], false),
        (Page::Sample, Field::Setting("preview")) => row(314, ROW[1], 454),
        (Page::Capture, Field::Capture(n)) => super::capture_ui::button_rect(n),
        _ => Rect(0, 0, 0, 0),
    }
}

/// x of a level on the meter.
fn meter_x(db: f32) -> i32 {
    let fraction = ((db - METER_FLOOR) / -METER_FLOOR).clamp(0., 1.);
    METER.0 + (fraction * METER.2 as f32).round() as i32
}

impl App {
    pub(super) fn draw_sample_root(&mut self, p: &mut Painter) {
        self.draw_sample_header(p);
        match self.sample_ui.page {
            Page::Record => self.draw_record_page(p),
            Page::Sample => self.draw_sample_page(p),
            Page::Capture => {
                let focus = match (self.sample_ui.strip, self.sample_field()) {
                    (false, Field::Capture(n)) => Some(n),
                    _ => None,
                };
                self.draw_capture_page(p, focus);
            }
        }
        // The shared menu status bar: identity, the live strip with the
        // recording wiper, and a moved knob's readout or a notice.
        let grabbed = self.sample_ui.grab.is_some();
        self.menu_status_bar(p, grabbed);
    }

    /// Root name, then its pages; the current page is bold and underlined,
    /// and with page-strip focus it also gets the blue wash (4.1).
    fn draw_sample_header(&mut self, p: &mut Painter) {
        let names: Vec<&str> = Page::ALL.iter().map(|page| page.name()).collect();
        let boxes = components::draw_page_strip(
            p,
            "Sample",
            &names,
            self.sample_ui.page.index(),
            self.sample_ui.strip,
        );
        let x = boxes.last().map_or(120, |r| r.0 + r.2);
        let tabs: Vec<(Page, Rect)> = Page::ALL.into_iter().zip(boxes).collect();
        self.sample_ui.tabs = tabs;
        // Item 1: the input the engine reported (CARD_NAME).
        // Capture records the processed mix, not the input.
        let input = match (&self.device, &self.sample_ui.input) {
            _ if self.sample_ui.page == Page::Capture => None,
            (_, Some(name)) => Some(format!("Input: {name}")),
            (None, None) => Some("Input: demo".into()),
            (Some(_), None) => None,
        };
        if let Some(input) = input {
            let width = p.width_in(Face::Condensed, &input, 16).round() as i32;
            let room = 784 - (x + 24);
            if width <= room {
                p.text_right(Face::Condensed, 784, 13, 16, &input, INK2);
            } else {
                p.fit_in(Face::Condensed, x + 24, 13, 16, room, &input, INK2);
            }
        }
    }

    fn draw_record_page(&mut self, p: &mut Painter) {
        plate(p, TOP, "Tape", None);
        plate(p, LEFT, "Transport", None);
        plate(p, RIGHT, "Recording", None);
        let slot = self.recording.unwrap_or(self.parts[self.part]);
        let length = self.sample_length(slot);
        let position = self.record_fraction();
        let preview = self
            .sample_ui
            .grab
            .filter(|g| self.catalog[g.index].id == "sample_size")
            .map(|g| g.draft);
        // Item 2: the buffer, the red wiper and the position within it.
        p.rect(BUFFER, WELL);
        let span = match preview {
            Some(new) if length > 0. => new / length,
            _ => 1.,
        };
        let center = BUFFER.1 as f32 + BUFFER.3 as f32 / 2.;
        let half = BUFFER.3 as f32 * 0.46;
        let columns = self.sample_columns(slot);
        if let Some(columns) = &columns {
            for x in 0..BUFFER.2 {
                let f = (x as f32 + 0.5) / BUFFER.2 as f32 * span;
                if f >= 1. {
                    break;
                }
                let (lo, hi) =
                    columns[((f * columns.len() as f32) as usize).min(columns.len() - 1)];
                if !lo.is_finite() || !hi.is_finite() {
                    continue;
                }
                let top = (center - (hi - 0.5) * 2. * half).round() as i32;
                let bottom = (center - (lo - 0.5) * 2. * half).round() as i32;
                // Not yet overwritten in this pass: the dim tone.
                let ahead = position.is_some_and(|pos| f > pos);
                p.rect(
                    Rect(BUFFER.0 + x, top.min(bottom), 1, (bottom - top).abs() + 1),
                    if ahead { OUTSIDE_LOOP } else { WAVEFORM },
                );
            }
        }
        if preview.is_some() && span > 1. {
            // The current buffer ends here; the rest is the added length.
            let x = BUFFER.0 + (BUFFER.2 as f32 / span).round() as i32;
            p.rect(Rect(x, BUFFER.1, 1, BUFFER.3), AMBER);
        }
        if length <= 0. || columns.is_none() {
            p.text_in(
                Face::Condensed,
                BUFFER.0 + 16,
                center as i32 - 10,
                20,
                "No sample loaded",
                INK2,
            );
        }
        let (text, color) = match (position, preview) {
            (_, Some(new)) => (format!("\u{2039} {new:.2} s \u{203a}"), AMBER),
            (Some(pos), None) => (format!("{:.2} s / {length:.2} s", pos * length), INK),
            (None, None) => (format!("{length:.2} s"), INK2),
        };
        let width = p.width_in(Face::Condensed, &text, 16).round() as i32;
        p.rect(
            Rect(
                BUFFER.0 + BUFFER.2 - width - 16,
                BUFFER.1 + 2,
                width + 12,
                22,
            ),
            WELL,
        );
        p.text_right(
            Face::Condensed,
            BUFFER.0 + BUFFER.2 - 8,
            BUFFER.1 + 3,
            16,
            &text,
            color,
        );
        if let Some(pos) = position.filter(|_| preview.is_none()) {
            let x = BUFFER.0 + (pos.clamp(0., 1.) * (BUFFER.2 - 1) as f32).round() as i32;
            p.rect(Rect(x, BUFFER.1, 2, BUFFER.3), RED);
        }
        for n in 0..=4 {
            p.text_in(
                Face::Condensed,
                32 + n * 180,
                164,
                13,
                &format!("{:.0}", length * n as f32 / 4.),
                INK2,
            );
        }
        self.draw_meter(p);
        // Item 4: Record and Stop, then the other actions and settings.
        let page = Page::Record;
        for field in page.fields() {
            match field {
                Field::Setting(_) => self.draw_field(p, page, *field),
                _ => self.draw_action(p, page, *field),
            }
        }
        p.text(314, ROW[1], 16, "Start mode", INK2);
    }

    /// Item 3: blue, amber within the last 6 dB behind a thin line, a
    /// one-second peak tick and a latching Clip mark. The fill is 10 pixels
    /// tall so a full-scale bar stays under 2% of the screen in Dark (5.5).
    fn draw_meter(&mut self, p: &mut Painter) {
        p.text(32, 187, 16, "In", INK2);
        // The engine reports no capture input: recording would stay silent.
        if self.device.as_ref().is_some_and(|d| !d.input_connected()) {
            p.text_in(Face::Condensed, 32, 203, 13, "No input", RED);
        }
        let level = self.input_level();
        let db = level.map_or(METER_FLOOR, |(db, _)| db);
        for n in 0..48 {
            let x = METER.0 + n * 12;
            let lit = db >= METER_FLOOR + (-METER_FLOOR) * n as f32 / 48.;
            p.round_rect(
                Rect(x, METER.1, 9, 12),
                1,
                if lit {
                    if n >= 42 {
                        AMBER
                    } else {
                        BLUE
                    }
                } else {
                    TRACK
                },
            );
        }
        p.stroke_aa(
            &[(meter_x(-6.) as f32, 186.), (meter_x(-6.) as f32, 208.)],
            1.,
            AMBER,
        );
        if let Some((peak, _)) = self.sample_ui.peak {
            p.rect(Rect(meter_x(peak), 187, 2, 20), INK);
        }
        led(p, 714., 199., f32::from(self.sample_ui.clip), RED, 4.);
        p.text(
            726,
            188,
            13,
            "Clip",
            if self.sample_ui.clip { RED } else { INK3 },
        );
        for db in [-48, -36, -24, -12, -6, 0] {
            p.text_in(
                Face::Condensed,
                meter_x(db as f32) - 10,
                208,
                13,
                &format!("{db}"),
                INK3,
            );
        }
    }

    fn draw_sample_page(&mut self, p: &mut Painter) {
        plate(p, TOP, &self.patch().sample.clone(), None);
        plate(p, LEFT, "File", None);
        plate(p, RIGHT, "Playback", None);
        let slot = self.parts[self.part];
        let patch = self.patches[slot].clone();
        // The focused preset's sample with its loop, spray and playhead.
        p.rect(STRIP, WELL);
        let (scan, radius) = match &self.device {
            Some(d) => (d.display.scan[self.part], d.display.spray[self.part]),
            None => (patch.params[0] / 100., patch.params[2] / 100.),
        };
        let spray = performance::spray_ranges(scan, radius);
        let (loop_lo, loop_hi) = (patch.params[6] / 100., patch.params[7] / 100.);
        let center = STRIP.1 as f32 + STRIP.3 as f32 / 2.;
        let half = STRIP.3 as f32 * 0.46;
        let columns = self.sample_columns(slot);
        if let Some(columns) = &columns {
            for x in 0..STRIP.2 {
                let f = (x as f32 + 0.5) / STRIP.2 as f32;
                let (lo, hi) =
                    columns[((f * columns.len() as f32) as usize).min(columns.len() - 1)];
                if !lo.is_finite() || !hi.is_finite() {
                    continue;
                }
                let top = (center - (hi - 0.5) * 2. * half).round() as i32;
                let bottom = (center - (lo - 0.5) * 2. * half).round() as i32;
                let tone = if f < loop_lo || f > loop_hi {
                    OUTSIDE_LOOP
                } else if spray.iter().any(|(a, b)| f >= *a && f <= *b) {
                    SPOTLIGHT
                } else {
                    WAVEFORM
                };
                p.rect(
                    Rect(STRIP.0 + x, top.min(bottom), 1, (bottom - top).abs() + 1),
                    tone,
                );
            }
        } else {
            p.text_in(
                Face::Condensed,
                STRIP.0 + 16,
                center as i32 - 10,
                20,
                "No sample loaded",
                INK2,
            );
        }
        if scan.is_finite() && columns.is_some() {
            let x = STRIP.0 + (scan.rem_euclid(1.) * (STRIP.2 - 1) as f32).round() as i32;
            p.rect(Rect(x, STRIP.1, 2, STRIP.3), PLAYHEAD);
        }
        // Name, length, rate and channels.
        let length = self.sample_length(slot);
        let info = self.focused_sample_info();
        let info_text = info
            .as_ref()
            .map(|i| {
                format!(
                    "{:.1} kHz     {} channel{}     {:.1} MB",
                    i.rate as f32 / 1000.,
                    i.channels,
                    if i.channels == 1 { "" } else { "s" },
                    i.bytes as f32 / 1_000_000.
                )
            })
            .unwrap_or_default();
        p.text(40, 188, 16, &format!("{length:.2} s     {info_text}"), INK2);
        p.text_right(
            Face::Condensed,
            768,
            188,
            16,
            &format!("Loop {:.2} - {:.2} s", loop_lo * length, loop_hi * length),
            INK2,
        );
        let page = Page::Sample;
        for field in page.fields() {
            match field {
                Field::Setting(_) => self.draw_field(p, page, *field),
                _ => self.draw_action(p, page, *field),
            }
        }
    }

    /// The buffer's min/max columns, 0..1 bottom-up: the native stencil on
    /// the device, the demo's shape on the desktop. None without a sample.
    fn sample_columns(&self, slot: usize) -> Option<Vec<(f32, f32)>> {
        match &self.device {
            Some(d) => {
                let w = &d.display.waves[slot];
                (w.frames > 0 && !w.columns.is_empty()).then(|| w.columns.clone())
            }
            None => {
                let sample = &self.patches[slot].sample;
                (sample != "Empty sample.wav").then(|| {
                    (0..544)
                        .map(|i| {
                            let a = Self::sample_amplitude(sample, (i as f32 + 0.5) / 544.) / 2.;
                            (0.5 - a, 0.5 + a)
                        })
                        .collect()
                })
            }
        }
    }

    fn focused(&self, page: Page, field: Field) -> bool {
        !self.sample_ui.strip && self.sample_ui.page == page && self.sample_field() == field
    }

    /// Record/Stop, Clear, Save and Copy as action tiles: the tile look of
    /// the Patch pages' choices, an icon over the name. Record turns red
    /// while it records; focus is orange with brackets, as everywhere.
    fn draw_action(&mut self, p: &mut Painter, page: Page, field: Field) {
        let t = field_rect(page, field);
        let focused = self.focused(page, field);
        let recording = field == Field::Record && self.recording.is_some();
        p.round_rect(t, 3, if recording { RED } else { CAP_EDGE });
        p.round_rect(
            Rect(t.0 + 1, t.1 + 1, t.2 - 2, t.3 - 2),
            2,
            if recording { RED_WASH } else { CAP },
        );
        let ink = if focused { VALUE_FOCUS } else { INK2 };
        let (cx, cy) = ((t.0 + t.2 / 2) as f32, (t.1 + 20) as f32);
        match field {
            Field::Record if recording => p.rect(Rect(cx as i32 - 6, cy as i32 - 6, 12, 12), RED),
            Field::Record => p.disc_aa(cx, cy, 7., RED),
            Field::Clear => {
                p.stroke_aa(&[(cx - 6., cy - 6.), (cx + 6., cy + 6.)], 1.8, ink);
                p.stroke_aa(&[(cx - 6., cy + 6.), (cx + 6., cy - 6.)], 1.8, ink);
            }
            Field::Save => {
                p.stroke_aa(&[(cx, cy - 9.), (cx, cy + 3.)], 1.8, ink);
                p.stroke_aa(
                    &[(cx - 5., cy - 2.), (cx, cy + 3.), (cx + 5., cy - 2.)],
                    1.8,
                    ink,
                );
                p.stroke_aa(&[(cx - 9., cy + 8.), (cx + 9., cy + 8.)], 1.8, ink);
            }
            Field::Copy => {
                p.outline(Rect(cx as i32 - 9, cy as i32 - 9, 12, 14), 1, ink);
                p.round_rect(Rect(cx as i32 - 4, cy as i32 - 4, 13, 15), 1, ink);
                p.round_rect(Rect(cx as i32 - 3, cy as i32 - 3, 11, 13), 1, CAP);
            }
            Field::Setting(_) | Field::Capture(_) => {}
        }
        let name = match field {
            Field::Record if recording => "Stop",
            Field::Record => "Record",
            Field::Clear => "Clear",
            Field::Save => "Save",
            Field::Copy => "Copy",
            Field::Setting(_) | Field::Capture(_) => "",
        };
        let width = p.width_in(Face::Condensed, name, 16);
        p.text_in(
            Face::Condensed,
            (cx - width / 2.).round() as i32,
            t.1 + t.3 - 24,
            16,
            name,
            ink,
        );
        if focused {
            brackets(p, Rect(t.0 - 3, t.1 - 3, t.2 + 6, t.3 + 6), VALUE_FOCUS);
        }
    }

    /// Settings in the Patch pages' forms: a page dial with its name and
    /// slider caption above, a switch row (LED, name, value), or segments.
    /// Focus and a grab are orange with brackets.
    fn draw_field(&mut self, p: &mut Painter, page: Page, field: Field) {
        let Field::Setting(id) = field else {
            return;
        };
        let i = self.setting_index(id);
        let r = field_rect(page, field);
        let setting = self.catalog[i].clone();
        let grab = self.sample_ui.grab.filter(|g| g.index == i);
        let value = grab.map_or_else(|| self.value(&setting), |g| g.draft);
        let focused = self.focused(page, field);
        match setting.kind {
            Kind::Number { .. } => {
                let x = (r.0 + r.2 / 2) as f32;
                let v = self.sample_value_text(id, &setting.kind, value);
                knob(
                    p,
                    Knob {
                        caption_width: 0.,
                        unit: "",
                        x,
                        y: DIAL_Y,
                        r: DIAL,
                        base: self.range_fraction(LiveTarget::Setting(i), value),
                        live: None,
                        zero: self.target_zero(LiveTarget::Setting(i)),
                        label: "",
                        value: &v,
                        value_color: if focused { VALUE_FOCUS } else { INK },
                        arcs: vec![],
                        focus: focused.then_some(VALUE_FOCUS),
                        legend: "",
                    },
                );
                control_caption(
                    p,
                    x,
                    DIAL_Y - DIAL - 31.,
                    16,
                    match id {
                        "rec_level" => "Level",
                        "monitor" => "Monitor",
                        "sample_size" => "Size",
                        "tuning" => "Keyboard",
                        _ => "Pitch",
                    },
                    self.binding_legend(i),
                    if focused {
                        VALUE_FOCUS
                    } else {
                        crate::draw::CONTROL_LABEL
                    },
                );
                return;
            }
            Kind::Toggle => {
                let (x, y, w) = (r.0 + 6, r.1 + 4, r.2 - 12);
                led(p, (x + 8) as f32, (y + 10) as f32, value, BLUE, 5.);
                p.text(
                    x + 24,
                    y,
                    16,
                    match id {
                        "convert" => "To 44.1 kHz",
                        "preview" => "Sound previews",
                        _ => label(field),
                    },
                    INK2,
                );
                p.text_right(
                    Face::Bold,
                    x + w,
                    y,
                    16,
                    if value > 0. { "On" } else { "Off" },
                    if focused { VALUE_FOCUS } else { INK },
                );
            }
            Kind::Choice(options) => {
                let n = options.len().max(1) as i32;
                let w = (SEGMENTS.2 - 6 * (n - 1)) / n;
                let current = self.get(id) as usize;
                let shown = value.round().max(0.) as usize;
                for (k, name) in options.iter().enumerate() {
                    let t = Rect(SEGMENTS.0 + k as i32 * (w + 6), SEGMENTS.1, w, SEGMENTS.3);
                    let selected = current == k;
                    let pending = grab.is_some() && shown == k && shown != current;
                    p.round_rect(
                        t,
                        3,
                        if pending {
                            VALUE_FOCUS
                        } else if selected {
                            INK2
                        } else {
                            CAP_EDGE
                        },
                    );
                    p.round_rect(
                        Rect(t.0 + 1, t.1 + 1, t.2 - 2, t.3 - 2),
                        2,
                        if selected { BLUE_WASH } else { CAP },
                    );
                    let text = ["Off", "Position", "Wiper", "Start"]
                        .get(k)
                        .copied()
                        .unwrap_or(name);
                    let tw = p.width_in(Face::Condensed, text, 16);
                    p.fit_in(
                        Face::Condensed,
                        (t.0 as f32 + (t.2 as f32 - tw) / 2.).round() as i32,
                        t.1 + 6,
                        16,
                        t.2 - 4,
                        text,
                        if focused && shown == k {
                            VALUE_FOCUS
                        } else if selected {
                            INK
                        } else {
                            INK2
                        },
                    );
                }
            }
        }
        if focused {
            brackets(p, r, VALUE_FOCUS);
        }
    }

    fn sample_value_text(&self, id: &str, kind: &Kind, value: f32) -> String {
        match (id, kind) {
            (_, Kind::Toggle) => if value > 0. { "On" } else { "Off" }.into(),
            (_, Kind::Choice(options)) => options
                .get(value.round().max(0.) as usize)
                .copied()
                .unwrap_or("-")
                .into(),
            ("pitch", _) => format!("{value:+.2} st"),
            ("tuning", _) => Self::note(value.round().clamp(0., 127.) as usize),
            ("sample_size", _) => format!("{value:.2} s"),
            (_, Kind::Number { unit: "%", .. }) => format!("{value:.0}%"),
            (_, Kind::Number { unit, .. }) => format!("{value:.0} {unit}"),
        }
    }
}
