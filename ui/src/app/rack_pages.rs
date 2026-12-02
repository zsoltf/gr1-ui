//! Patch plates use the existing focus, choice transaction and native setters.
use super::patch_root::*;
use super::rack::*;
use super::*;
impl App {
    pub(super) fn plate_item(&mut self, p: &mut Painter, item: Item, r: Rect) {
        let state = self.item_state(item);
        let c = match state {
            components::FieldState::Grabbed | components::FieldState::Focused => Some(VALUE_FOCUS),
            _ => None,
        };
        if let Some(c) = c {
            brackets(p, r, c);
        }
        self.hits.push(Hit {
            r,
            a: Action::PatchItem(item),
        });
    }
    pub(super) fn plate_switch(
        &mut self,
        p: &mut Painter,
        id: &str,
        x: i32,
        y: i32,
        w: i32,
        label: &str,
    ) {
        let i = self.setting_index(id);
        let item = Item::Setting(i);
        let value = self.target_value(LiveTarget::Setting(i));
        led(
            p,
            (x + 8) as f32,
            (y + 10) as f32,
            if value > 0. { 1. } else { 0. },
            BLUE,
            5.,
        );
        let value_text = self.field_text(i, value);
        // The label runs to 8 px before the value. fit_in sums unkerned
        // advances, so "Key sync" beside "Off" needs this room on the device.
        let label_width = w - 32 - p.width_in(Face::Bold, &value_text, 16).ceil() as i32;
        p.fit_in(
            Face::Regular,
            x + 24,
            y,
            16,
            label_width.max(0),
            label,
            INK2,
        );
        p.text_right(
            Face::Bold,
            x + w,
            y,
            16,
            &self.field_text(i, value),
            self.rack_value_color(item),
        );
        self.plate_item(p, item, Rect(x - 6, y - 4, w + 12, 30));
    }
    pub(super) fn plate_tiles(
        &mut self,
        p: &mut Painter,
        id: &str,
        r: Rect,
        labels: Option<&[&str]>,
    ) {
        let i = self.setting_index(id);
        let Kind::Choice(choices) = self.catalog[i].kind.clone() else {
            return;
        };
        let n = choices.len();
        let tile = (r.2 - 6 * (n as i32 - 1)) / n as i32;
        let current = self.get(id) as usize;
        let draft = self
            .patch_ui
            .choice
            .filter(|(idx, _)| *idx == i)
            .map(|(_, v)| v as usize);
        for (n, name) in choices.iter().enumerate() {
            let t = Rect(r.0 + n as i32 * (tile + 6), r.1, tile, r.3);
            let selected = current == n;
            let pending = draft == Some(n) && draft != Some(current);
            let color = if pending {
                VALUE_FOCUS
            } else if selected {
                INK2
            } else {
                CAP_EDGE
            };
            p.round_rect(t, 3, color);
            p.round_rect(
                Rect(t.0 + 1, t.1 + 1, t.2 - 2, t.3 - 2),
                2,
                if selected { BLUE_WASH } else { CAP },
            );
            let icon = if (draft.unwrap_or(current) == n)
                && self.rack_value_color(Item::Setting(i)) == VALUE_FOCUS
            {
                VALUE_FOCUS
            } else if selected {
                INK
            } else {
                INK3
            };
            let cx = (t.0 + t.2 / 2) as f32;
            let yy = (t.1 + 12) as f32;
            if r.3 >= 48 {
                match id {
                    "sample_mode" => match n {
                        0 => {
                            for k in 0..5 {
                                p.disc_aa(
                                    cx - 12. + 6. * k as f32,
                                    yy + 6. * ((k % 2) as f32),
                                    2.,
                                    icon,
                                );
                            }
                        }
                        1 => {
                            p.stroke_aa(
                                &[
                                    (cx - 8., yy - 3.),
                                    (cx + 10., yy + 7.),
                                    (cx - 8., yy + 17.),
                                    (cx - 8., yy - 3.),
                                ],
                                1.7,
                                icon,
                            );
                        }
                        _ => {
                            p.circle(cx - 8., yy + 5., 6., 1.7, icon);
                            p.circle(cx + 8., yy + 5., 6., 1.7, icon);
                        }
                    },
                    "filter" => filter_glyph(p, n, cx, yy, icon),
                    "fx_type" => effect_glyph(p, n, cx, yy, 1., icon),
                    _ => {
                        let yy = yy + 7.;
                        p.stroke_aa(&[(cx - 14., yy), (cx + 10., yy)], 1.7, icon);
                        p.stroke_aa(
                            &[(cx + 4., yy - 5.), (cx + 10., yy), (cx + 4., yy + 5.)],
                            1.7,
                            icon,
                        );
                        if n % 2 == 0 {
                            p.stroke_aa(
                                &[(cx - 8., yy + 7.), (cx - 14., yy), (cx - 8., yy - 7.)],
                                1.7,
                                icon,
                            );
                        }
                    }
                }
            }
            let text = labels.and_then(|l| l.get(n)).copied().unwrap_or(name);
            let size = if tile < 75 { 13 } else { 16 };
            let ww = p.width_in(Face::Condensed, text, size);
            p.fit_in(
                Face::Condensed,
                (cx - ww / 2.) as i32,
                t.1 + t.3 - if r.3 >= 48 { 24 } else { 22 },
                size,
                tile - 4,
                text,
                if draft.unwrap_or(current) == n
                    && self.rack_value_color(Item::Setting(i)) == VALUE_FOCUS
                {
                    VALUE_FOCUS
                } else if selected {
                    INK
                } else {
                    INK2
                },
            );
            if pending {
                brackets(p, t, VALUE_FOCUS);
            }
        }
        self.plate_item(
            p,
            Item::Setting(i),
            Rect(r.0 - 3, r.1 - 3, r.2 + 6, r.3 + 6),
        );
    }
    pub(super) fn rack_play(&mut self, p: &mut Painter) {
        plate(p, Rect(16, 50, 384, 368), "Playback", None);
        plate(p, Rect(408, 50, 376, 236), "Grains", None);
        plate(p, Rect(408, 294, 376, 124), "Compare", None);
        self.plate_tiles(p, "sample_mode", Rect(32, 94, 352, 66), None);
        self.rack_knob(p, "pitch", 88., 230., 28., "Pitch", "A");
        self.rack_knob(p, "patch_volume", 208., 230., 28., "Volume", "D");
        self.rack_knob(p, "tape_slew", 328., 230., 28., "Tape slew", "S");
        if self.get("sample_mode") != 2. {
            p.dim(Rect(278, 174, 106, 126), 0.45);
        } else {
            p.dim(Rect(38, 174, 106, 126), 0.45);
        }
        p.text(32, 303, 16, "Spawn", INK2);
        self.plate_tiles(
            p,
            "spawn",
            Rect(32, 335, 352, 70),
            Some(&["Gradual", "Direct", "Reset", "Recycle"]),
        );
        for (n, (id, label)) in [
            ("anti_alias", "Anti-aliasing"),
            ("glide", "Granular glide"),
            ("sample_loop", "Loop confinement"),
        ]
        .into_iter()
        .enumerate()
        {
            self.plate_switch(p, id, 428, 94 + n as i32 * 40, 336, label);
        }
        p.text(428, 232, 16, "Stealing", INK2);
        p.text_right(
            Face::Bold,
            764,
            232,
            16,
            &format!("{:.2}", self.get("stealing")),
            INK,
        );
        p.rect(Rect(428, 263, 336, 4), TRACK);
        p.rect(
            Rect(428, 263, (336. * self.get("stealing")) as i32, 4),
            KNOB_BASE,
        );
        caption_text(p, 600, 230, "R");
        self.plate_item(
            p,
            Item::Setting(self.setting_index("stealing")),
            Rect(424, 228, 344, 47),
        );
        for (n, name) in ["A", "B"].iter().enumerate() {
            let x = 460. + 74. * n as f32;
            p.disc_aa(
                x,
                362.,
                24.,
                if self.comparison_side() == name.chars().next() {
                    BLUE_WASH
                } else {
                    CAP
                },
            );
            p.circle(
                x,
                362.,
                24.,
                1.5,
                if self.comparison_side() == name.chars().next() {
                    BLUE
                } else {
                    TRACK
                },
            );
            center(p, x, 347., 20, name, INK2);
        }
        // What Select does next: start comparing, or switch to the other side.
        // The longer caption moves left just enough to stay on the plate.
        let caption = match self.comparison_side() {
            Some('A') => "Select Switch to B",
            Some(_) => "Select Switch to A",
            None => "Select Start",
        };
        let action = caption.trim_start_matches("Select ");
        super::components::key_hints(p, 764, 346, &[("Select", action)]);
        self.plate_item(p, Item::Compare, Rect(424, 330, 344, 62));
        if self.comparison_side().is_some() {
            p.text(630, 386, 16, "Keep current", INK2);
            self.plate_item(p, Item::KeepComparison, Rect(614, 380, 158, 30));
        }
    }
    pub(super) fn rack_timing(&mut self, p: &mut Painter) {
        plate(p, Rect(16, 50, 384, 368), "Grain clock", None);
        plate(p, Rect(408, 50, 376, 368), "Scan", None);
        p.round_rect(Rect(32, 90, 352, 100), 3, DEEP);
        p.text(
            36,
            90,
            13,
            if self.get("grain_clock") > 0. {
                "synced"
            } else {
                "free"
            },
            INK2,
        );
        for n in 0..20 {
            let x = 40.
                + n as f32 * 17.
                + if self.get("grain_clock") == 0. {
                    (n as f32 * 7.1).sin() * 5.
                } else {
                    0.
                };
            p.stroke_aa(
                &[(x, 177.), (x, if n % 3 == 0 { 117. } else { 145. })],
                2.,
                INK2,
            );
        }
        self.plate_switch(p, "grain_key", 36, 204, 344, "Key sync");
        self.plate_switch(p, "grain_clock", 36, 244, 344, "Clock sync");
        for (n, id) in ["grain_mul", "grain_div"].iter().enumerate() {
            self.rack_knob(
                p,
                id,
                84. + 128. * n as f32,
                325.,
                26.,
                if n == 0 { "Multiplier" } else { "Divider" },
                if n == 0 { "A" } else { "D" },
            );
        }
        self.plate_tiles(
            p,
            "scan_mode",
            Rect(424, 90, 344, 62),
            Some(&["Loop", "One shot", "Ping pong"]),
        );
        let wave = Rect(428, 168, 336, 46);
        self.draw_rack_wave(p, wave);
        p.text(428, 228, 16, "Key sync", INK2);
        self.plate_tiles(p, "scan_key", Rect(560, 225, 208, 28), None);
        self.plate_switch(p, "scan_loop", 428, 278, 336, "Loop confinement");
        self.plate_switch(p, "scan_clock", 428, 318, 336, "Clock sync");
        for (n, id) in ["scan_mul", "scan_div"].iter().enumerate() {
            let x = 456 + n as i32 * 110;
            p.text(
                x,
                368,
                16,
                &self.field_text(self.setting_index(id), self.get(id)),
                INK2,
            );
            caption_text(p, x + 40, 366, if n == 0 { "S" } else { "R" });
            self.plate_item(
                p,
                Item::Setting(self.setting_index(id)),
                Rect(x - 8, 362, 102, 42),
            );
        }
    }
    pub(super) fn draw_rack_wave(&self, p: &mut Painter, r: Rect) {
        // Same native bottom-up 0..1 stencil, focused slot and playhead as
        // the established menu strip; silence is 0.5, not bipolar zero.
        components::draw_strip(p, r, &self.strip_view(r.2 as usize, false));
    }

    pub(super) fn rack_shape(&mut self, p: &mut Painter) {
        plate(p, Rect(16, 50, 384, 368), "Amplitude", None);
        plate(p, Rect(408, 50, 376, 368), "Grain window", None);
        p.round_rect(Rect(32, 94, 352, 132), 3, DEEP);
        let lit = ["attack", "decay", "sustain", "release"]
            .iter()
            .position(|id| {
                self.readout_target() == Some(LiveTarget::Setting(self.setting_index(id)))
            });
        self.draw_envelope(p, (36., 380., 100., 222.), lit, BLUE);
        for (n, id) in ["attack", "decay", "sustain", "release"].iter().enumerate() {
            let i = self.setting_index(id);
            let v = self.target_value(LiveTarget::Setting(i));
            let frac = self.device.as_ref().map_or_else(
                || self.range_fraction(LiveTarget::Setting(i), v),
                |d| d.display.envelope[n],
            );
            let x = 76. + 88. * n as f32;
            fader(
                p,
                x,
                282.,
                90.,
                frac,
                None,
                self.assignment_input()
                    .pickup_for(crate::panel::MACRO_FADERS[n] as usize)
                    .map(|pickup| crate::panel::native_fader_fraction(pickup.raw)),
                ["A", "D", "S", "R"][n],
                &self.field_text(i, v),
                INK,
                self.rack_value_color(Item::Setting(i)),
            );
            self.plate_item(p, Item::Setting(i), Rect(x as i32 - 34, 244, 68, 164));
        }
        p.round_rect(Rect(424, 94, 344, 132), 3, DEEP);
        let pts = self
            .envelope_curve(true)
            .into_iter()
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .map(|(x, y)| (428. + x.clamp(0., 1.) * 336., 222. - y.clamp(0., 1.) * 122.))
            .collect::<Vec<_>>();
        p.stroke_aa(&pts, 2.2, INK2);
        for (n, id) in ["sides", "tilt", "curve"].iter().enumerate() {
            let index = self.setting_index(id);
            let x = 466. + 86. * n as f32;
            let value = self.get(id) / 100.;
            let physical = [5, 6, 4][n];
            fader(
                p,
                x,
                282.,
                90.,
                value,
                None,
                self.assignment_input()
                    .pickup_for(physical)
                    .map(|pickup| crate::panel::native_fader_fraction(pickup.raw)),
                ["Sides", "Tilt", "Curve"][n],
                &self.field_text(index, self.get(id)),
                INK,
                self.rack_value_color(Item::Setting(index)),
            );
            if n == 1 {
                let y = 327.;
                p.stroke_aa(&[(x - 14., y), (x + 14., y)], 1., INK3);
            }
            self.plate_item(p, Item::Setting(index), Rect(x as i32 - 34, 244, 68, 164));
        }
        let base = self.patch().params[1];
        let i = Item::GrainSize;
        knob(
            p,
            Knob {
                caption_width: 0.,
                unit: "",
                x: 724.,
                y: 320.,
                r: 26.,
                base: self.range_fraction(LiveTarget::Param(1, false), base),
                live: None,
                zero: None,
                label: "Size",
                value: &format!("{base:.0} ms"),
                value_color: self.rack_value_color(i),
                arcs: vec![],
                focus: None,
                legend: "",
            },
        );
        // One focus: the item's bracket around the dial, its name and unit.
        self.plate_item(p, i, Rect(684, 262, 80, 100));
    }
    pub(super) fn rack_fx(&mut self, p: &mut Painter) {
        // The two panel knobs named by their keycaps, measured so the
        // label never runs under them.
        let end = p.text_in(Face::Condensed, 16, 54, 16, "Knobs", INK2);
        let w = caption_text(p, end + 6, 52, "FX-1");
        caption_text(p, end + 6 + w, 52, "FX-2");
        self.plate_tiles(
            p,
            "fx_map",
            Rect(228, 50, 556, 30),
            Some(&["Filter", "Sub-osc", "Delay", "Drive", "Bits", "Verb"]),
        );
        plate(p, Rect(16, 92, 280, 326), "Effect", None);
        plate(p, Rect(304, 92, 260, 326), "Filter", None);
        plate(p, Rect(572, 92, 212, 326), "Sub-osc", None);
        self.plate_tiles(
            p,
            "fx_type",
            Rect(32, 140, 248, 56),
            Some(&["Off", "Delay", "Drive", "Bits", "Verb"]),
        );
        let effect = self.effect_settings();
        let ids = effect
            .iter()
            .skip(1)
            .map(|i| self.catalog[*i].id.clone())
            .collect::<Vec<_>>();
        // The chosen effect's glyph, large, so Off no longer shows delay taps.
        effect_glyph(p, self.get("fx_type") as usize, 156., 218., 3.4, INK2);
        for (n, id) in ids.iter().take(2).enumerate() {
            self.rack_knob(
                p,
                id,
                92. + 128. * n as f32,
                362.,
                28.,
                &self.catalog[self.setting_index(id)].label.clone(),
                if n == 0 { "A" } else { "D" },
            );
        }
        self.plate_tiles(
            p,
            "filter",
            Rect(320, 140, 228, 56),
            Some(&["Off", "Low", "Band", "High"]),
        );
        let cutoff = self.get("cutoff");
        let frac = self.range_fraction(LiveTarget::Setting(self.setting_index("cutoff")), cutoff);
        let pts = (0..60)
            .map(|n| {
                let x = n as f32 / 59.;
                (
                    324. + 220. * x,
                    278. - 54. / (1. + ((x - frac) * 20.).exp()),
                )
            })
            .collect::<Vec<_>>();
        p.stroke_aa(&pts, 2., INK2);
        p.stroke_aa(
            &[(324. + 220. * frac, 220.), (324. + 220. * frac, 280.)],
            1.,
            BLUE,
        );
        self.rack_knob(p, "cutoff", 380., 362., 28., "Cutoff", "S");
        self.rack_knob(p, "resonance", 496., 362., 28., "Res.", "R");
        self.plate_switch(p, "sub_on", 700, 101, 68, "");
        for (n, id) in ["sub_freq", "sub_amp", "sub_balance"].iter().enumerate() {
            self.rack_knob(
                p,
                id,
                // "Balance Curve" stays inside the plate, clear of "Level Tilt".
                if n == 0 {
                    680.
                } else {
                    620. + 102. * (n - 1) as f32
                },
                if n == 0 { 222. } else { 350. },
                25.,
                ["Tuning", "Level", "Balance"][n],
                ["Sides", "Tilt", "Curve"][n],
            );
        }
        if self.get("sub_on") == 0. {
            p.dim(Rect(584, 140, 188, 268), 0.5);
        }
    }
    pub(super) fn rack_voices(&mut self, p: &mut Painter) {
        plate(p, Rect(16, 50, 384, 368), "Play mode", None);
        plate(p, Rect(408, 50, 376, 368), "Voices", None);
        self.plate_switch(p, "responds", 36, 94, 344, "Responds to Play");
        self.plate_switch(p, "free_scale", 36, 132, 344, "Free scale");
        p.text(36, 168, 16, "Root", INK2);
        p.text_right(
            Face::Bold,
            204,
            168,
            16,
            &Self::note(self.get("root") as usize),
            self.rack_value_color(Item::Setting(self.setting_index("root"))),
        );
        p.text(232, 168, 16, "Range", INK2);
        p.text_right(
            Face::Bold,
            380,
            168,
            16,
            // The voices play Root up to Root + Range.
            &format!("0..+{:.0} st", self.get("range")),
            self.rack_value_color(Item::Setting(self.setting_index("range"))),
        );
        p.round_rect(Rect(48, 205, 320, 8), 4, GROOVE);
        p.disc_aa(208., 209., 8., BLUE);
        self.plate_item(
            p,
            Item::Setting(self.setting_index("root")),
            Rect(36, 164, 180, 86),
        );
        self.plate_item(
            p,
            Item::Setting(self.setting_index("range")),
            Rect(220, 164, 164, 86),
        );
        caption_text(p, 36, 228, "Sides");
        caption_text(p, 238, 228, "Tilt");
        p.text(36, 260, 16, "Scale", INK2);
        let notes = self.scale_notes();
        for n in 0..12 {
            let r = Rect(40 + n as i32 * 28, 296, 26, 98);
            let black = [1, 3, 6, 8, 10].contains(&n);
            p.rect(r, if black { CAP } else { TAB });
            p.outline(r, 1, TRACK);
            if notes[n] {
                led(p, (r.0 + 13) as f32, 378., 1., BLUE, 4.);
            }
            self.plate_item(p, Item::Key(n), r);
        }
        self.plate_item(p, Item::Scale, Rect(32, 256, 352, 32));
        for n in 0..4 {
            let x = 454. + 92. * n as f32;
            center(p, x, 92., 20, &format!("{}", n + 1), INK);
            let id = format!("voice{}_pitch", n + 1);
            center(p, x, 130., 20, &Self::note(self.get(&id) as usize), INK);
            p.text(x as i32 - 17, 114, 13, "Note", INK2);
            self.plate_item(
                p,
                Item::Setting(self.setting_index(&id)),
                Rect(x as i32 - 36, 126, 72, 48),
            );
            let id = format!("voice{}_volume", n + 1);
            // A stopped voice has no level to show or edit: dim, no number,
            // not a stop (set_voice_vol acts only while the voice plays).
            if !self.voice_level_active(n) {
                super::rack::idle_fader(p, x, 210., 136., ["A", "D", "S", "R"][n]);
                continue;
            }
            let value = self.get(&id);
            fader(
                p,
                x,
                210.,
                136.,
                value / 100.,
                None,
                None,
                ["A", "D", "S", "R"][n],
                &format!("{value:.0}%"),
                INK,
                self.rack_value_color(Item::Setting(self.setting_index(&id))),
            );
            self.plate_item(
                p,
                Item::Setting(self.setting_index(&id)),
                Rect(x as i32 - 32, 178, 64, 212),
            );
        }
        if (0..4).any(|n| !self.voice_level_active(n)) {
            center(
                p,
                596.,
                396.,
                13,
                "Levels follow the faders while voices play",
                CONTROL_LABEL,
            );
        }
    }
    pub(super) fn rack_keys(&mut self, p: &mut Painter) {
        plate(p, Rect(16, 50, 768, 368), "Keyboard", None);
        let split = [self.get("split1"), self.get("split2")];
        let xof = keyboard_x;
        for n in 0..128 {
            let area = if n as f32 <= split[0] {
                0
            } else if n as f32 <= split[1] {
                1
            } else {
                2
            };
            let black = [1, 3, 6, 8, 10].contains(&(n % 12));
            let x = xof(n as f32);
            p.rect(
                Rect(x as i32, 104, 5, if black { 50 } else { 72 }),
                if black {
                    CAP
                } else {
                    [TAB, BLUE_WASH, WELL][area]
                },
            );
        }
        // Each split's label names it and sits beside its own marker: Split 1
        // to the left, Split 2 to the right, kept inside the plate. Equal or
        // adjacent splits push the labels apart, with a leader back to the
        // marker; the fader that moves a split follows its name.
        let ids = ["split1", "split2"];
        let xs = split.map(|s| xof(s + 1.));
        let names =
            [0, 1].map(|n| format!("Split {} {}", n + 1, Self::note(split[n].max(0.) as usize)));
        let hints = ids.map(|id| self.binding_legend(self.setting_index(id)));
        let widths = [0, 1].map(|n| {
            p.width_in(Face::Bold, &names[n], 16)
                + hints[n].map_or(0., |h| 4. + p.width_in(Face::Condensed, h, 13))
        });
        let left = split_label_lefts(xs, widths);
        for n in 0..2 {
            let item = Item::Setting(self.setting_index(ids[n]));
            let focused = !self.patch_ui.on_strip && self.patch_active() == item;
            let color = if focused { VALUE_FOCUS } else { INK2 };
            let x = xs[n];
            p.stroke_aa(
                &[(x, 94.), (x, 182.)],
                2.,
                if focused { VALUE_FOCUS } else { INK },
            );
            p.triangle_up(x, 188, 12., 8, if focused { VALUE_FOCUS } else { INK });
            let (l, r) = (left[n], left[n] + widths[n]);
            if x < l - 4. || x > r + 4. {
                // The leader runs beneath both labels to this label's edge.
                let edge = if x < l { l + 6. } else { r - 6. };
                p.stroke_aa(
                    &[(x, 192.), (x, 214.), (edge, 214.), (edge, 211.)],
                    1.,
                    INK3,
                );
            }
            let end = p.text_in(Face::Bold, l as i32, 193, 16, &names[n], color);
            if let Some(hint) = hints[n] {
                p.text_in(Face::Condensed, end + 4, 196, 13, hint, CONTROL_LEGEND);
            }
            let x0 = (x - 10.).min(l - 4.) as i32;
            let x1 = (x + 10.).max(r + 4.) as i32;
            self.plate_item(p, item, Rect(x0, 90, x1 - x0, 124));
        }
        let tune = self.get("tuning");
        let x = xof(tune + 0.5);
        p.triangle_up(x, 100, 10., 8, BLUE);
        let end = p.text_in(
            Face::Bold,
            320,
            54,
            16,
            &format!("Tuning {}", Self::note(tune as usize)),
            BLUE,
        );
        if let Some(hint) = self.binding_legend(self.setting_index("tuning")) {
            p.text_in(Face::Condensed, end + 4, 58, 13, hint, CONTROL_LEGEND);
        }
        self.plate_item(
            p,
            Item::Setting(self.setting_index("tuning")),
            Rect(310, 52, 220, 32),
        );
        for n in 0..3 {
            let x = 32 + n as i32 * 248;
            p.text_in(Face::Bold, x + 14, 230, 16, &format!("Area {}", n + 1), INK);
            self.rack_knob(
                p,
                &format!("zone{n}_offset"),
                (x + 62) as f32,
                318.,
                25.,
                "Offset",
                // Only zones 0 and 1 have faders; Area 2 shows no legend.
                ["R", "Tilt", ""][n],
            );
            self.rack_knob(
                p,
                &format!("zone{n}_scale"),
                (x + 172) as f32,
                318.,
                25.,
                "To position",
                ["Sides", "Curve", ""][n],
            );
            self.plate_switch(p, &format!("zone{n}_pitch"), x + 14, 374, 210, "Pitch");
        }
    }
    pub(super) fn rack_matrix(&mut self, p: &mut Painter) {
        p.text_in(Face::Bold, 16, 52, 16, "Modulation", INK);
        let active = self.patch_active();
        let entered = self.patch_ui.entered;
        for (c, name) in catalog::DESTINATION_SHORT.iter().enumerate() {
            center(p, 196. + 56. * c as f32, 80., 13, name, INK2);
        }
        for (r, source) in catalog::SOURCES.iter().enumerate() {
            let y = 108 + r as i32 * 26;
            p.rect(
                Rect(16, y, 768, 25),
                if r % 2 == 0 { PLATE } else { BACKGROUND },
            );
            matrix_source_led(
                p,
                28.,
                (y + 13) as f32,
                r,
                self.device.as_ref().and_then(|d| d.display.modulation),
            );
            p.fit_in(Face::Condensed, 42, y + 1, 16, 120, source, INK2);
            self.plate_item(p, Item::Row(r), Rect(16, y, 146, 25));
            for c in 0..11 {
                if !catalog::route_allowed(r, c) {
                    continue;
                }
                let cell = Rect(168 + c as i32 * 56, y, 56, 25);
                let v = self.target_value(LiveTarget::Route(r, c));
                let x = (cell.0 + 28) as f32;
                let yy = (cell.1 + 12) as f32;
                if v == 0. {
                    p.disc_aa(x, yy, 3., TRACK);
                } else {
                    p.disc_aa(x - 16., yy, 5.5, if r < 2 { BLUE } else { INK2 });
                    p.text_in(
                        Face::Bold,
                        cell.0 + 20,
                        y + 2,
                        13,
                        &format!("{:+.0}", v * 100.),
                        if !self.patch_ui.on_strip
                            && active == Item::Cell(r, c)
                            && entered == Some(Item::Row(r))
                        {
                            VALUE_FOCUS
                        } else if r < 2 {
                            BLUE
                        } else {
                            INK
                        },
                    );
                }
                if active == Item::Cell(r, c) && entered == Some(Item::Row(r)) {
                    brackets(p, cell, VALUE_FOCUS);
                }
                self.hits.push(Hit {
                    r: cell,
                    a: Action::PatchItem(Item::Cell(r, c)),
                });
            }
        }
        // Below the last source row with a clear gap; compact knobs keep their
        // focus inside the plate and name their faders after the caption.
        self.rack_knob(p, "cv1_amount", 80., 372., 13., "CV 1", "A");
        self.rack_knob(p, "cv2_amount", 208., 372., 13., "CV 2", "D");
        self.plate_tiles(p, "matrix_mode", Rect(296, 370, 182, 40), None);
        self.plate_switch(p, "cubic", 496, 350, 280, "Cubic amount curve");
        self.plate_switch(p, "mpe_clip", 496, 384, 280, "MPE position clip");
    }
    fn draw_native_wave_tile(
        &self,
        p: &mut Painter,
        r: Rect,
        wave: usize,
        selected: bool,
        pending: bool,
    ) {
        p.round_rect(
            r,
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
            Rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2),
            2,
            if selected { BLUE_WASH } else { CAP },
        );
        Self::wave_glyph(
            p,
            wave,
            Rect(r.0 + 5, r.1 + 5, r.2 - 10, r.3 - 10),
            2,
            if pending {
                VALUE_FOCUS
            } else if selected {
                INK
            } else {
                INK3
            },
        );
    }
    pub(super) fn rack_lfo(&mut self, p: &mut Painter, lfo: usize) {
        let prefix = format!("lfo{}", lfo + 1);
        plate(p, Rect(16, 50, 768, 368), &format!("LFO {}", lfo + 1), None);
        let wave = format!("{prefix}_wave");
        let current = self.get(&wave) as usize;
        for n in 0..5 {
            let r = Rect(164 + n * 38, 60, 32, 26);
            self.draw_native_wave_tile(
                p,
                r,
                n as usize,
                current == n as usize,
                self.patch_ui
                    .choice
                    .is_some_and(|(i, v)| self.catalog[i].id == wave && v == n as f32),
            );
        }
        self.plate_item(
            p,
            Item::Setting(self.setting_index(&wave)),
            Rect(158, 56, 196, 34),
        );
        let rate = self
            .device
            .as_ref()
            .map(|d| d.display.lfo_speeds[lfo])
            .unwrap_or_else(|| self.get(&format!("{prefix}_rate")));
        let well = Rect(32, 104, 536, 112);
        self.draw_lfo_trace(p, lfo, rate, well, (560., 520.));
        // The window length under the trace's right end, outside the plot.
        p.text_right(
            Face::Condensed,
            568,
            217,
            13,
            &format!("{:.0} s", crate::device::display::lfo_window(rate)),
            crate::draw::CONTROL_LEGEND,
        );
        p.round_rect(Rect(584, 104, 184, 118), 4, TAB);
        jack(p, 614., 150., 8, false, false);
        if let Some(d) = self.patch().lfo_destinations[lfo] {
            p.stroke_aa(&[(624., 150.), (654., 144.)], 2., BLUE);
            p.fit_in(Face::Bold, 666, 134, 16, 100, catalog::DESTINATIONS[d], INK);
            p.text_right(
                Face::Bold,
                760,
                164,
                16,
                &super::performance::signed_percent(self.patch().routes[lfo][d]),
                BLUE,
            );
        }
        p.text(600, 196, 13, self.routing_mode_label(), INK2);
        let ids = [
            format!("{prefix}_rate"),
            format!("{prefix}_amount"),
            if lfo == 0 {
                "crossmod".into()
            } else {
                "lfo_delay".into()
            },
            format!("{prefix}_quant"),
            format!("{prefix}_max"),
        ];
        for (n, id) in ids.iter().enumerate() {
            if id == "lfo_delay" {
                p.text(272, 250, 16, "Delay sync", INK2);
                self.plate_switch(p, id, 286, 286, 96, "");
                continue;
            }
            self.rack_knob(
                p,
                id,
                84. + 124. * n as f32,
                296.,
                28.,
                [
                    "Rate",
                    "Amount",
                    if lfo == 0 { "Cross-mod" } else { "Delay sync" },
                    "Phase q.",
                    "Max freq",
                ][n],
                ["A", "D", "S", "R", "Sides"][n],
            );
        }
        // Same order as before; the two longer switch names get their room.
        let [sync, key, wheel] = LFO_SWITCHES;
        self.plate_switch(
            p,
            &format!("{prefix}_sync"),
            sync.0,
            374,
            sync.1,
            "Clock sync",
        );
        for (n, suffix) in ["mul", "div"].iter().enumerate() {
            let id = format!("{prefix}_{suffix}");
            let x = 226 + n as i32 * 52;
            p.text(
                x,
                375,
                16,
                &self.field_text(self.setting_index(&id), self.get(&id)),
                self.rack_value_color(Item::Setting(self.setting_index(&id))),
            );
            self.slider_legend(
                p,
                (x + 16) as f32,
                398.,
                if n == 0 { "Tilt" } else { "Curve" },
            );
            self.plate_item(
                p,
                Item::Setting(self.setting_index(&id)),
                Rect(x - 3, 370, 46, 30),
            );
        }
        self.plate_switch(p, &format!("{prefix}_key"), key.0, 374, key.1, "Key sync");
        self.plate_switch(
            p,
            &format!("{prefix}_wheel"),
            wheel.0,
            374,
            wheel.1,
            "Mod wheel",
        );
        // The AUX shape's Record/Stop names what Select does next. While it
        // records, the key turns red with a lit dot and reads Stop.
        if self.aux_recording {
            let label = "AUX Stop";
            let r = Rect(
                658,
                372,
                p.width_in(Face::Bold, label, 13).ceil() as i32 + 28,
                20,
            );
            p.round_rect(r, 3, RED);
            p.round_rect(Rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2), 2, RED_WASH);
            p.disc_aa((r.0 + 10) as f32, (r.1 + 10) as f32, 3.5, RED);
            p.text_in(Face::Bold, r.0 + 19, r.1 + 1, 13, label, RED);
        } else {
            let focused = !self.patch_ui.on_strip && self.patch_active() == Item::Aux;
            super::components::action_button(p, Rect(650, 368, 118, 30), "AUX record", focused);
        }
        self.plate_item(p, Item::Aux, Rect(650, 366, 118, 36));
    }
}

fn matrix_source_led(
    p: &mut Painter,
    x: f32,
    y: f32,
    row: usize,
    values: Option<[Option<f32>; 9]>,
) {
    let live = matches!(row, 0 | 1)
        || row == crate::device::abi::CV1_MOD_IDX as usize
        || row == crate::device::abi::CV2_MOD_IDX as usize;
    let level = if live {
        values.and_then(|v| v[row]).map_or(0., |v| (v + 1.) / 2.)
    } else {
        0.
    };
    led(p, x, y, level, BLUE, 3.5);
}
/// The LFO pages' bottom switches (x, width): Clock sync, Key sync, Mod wheel.
const LFO_SWITCHES: [(i32, i32); 3] = [(36, 170), (328, 140), (482, 162)];
/// A key position on the Keys page's keyboard, 0..128.
fn keyboard_x(n: f32) -> f32 {
    32. + n.clamp(0., 128.) / 128. * 736.
}
/// Left edges of the Split 1 and Split 2 labels: Split 1 left of its marker,
/// Split 2 right of its own, both inside the plate and never overlapping.
fn split_label_lefts(xs: [f32; 2], widths: [f32; 2]) -> [f32; 2] {
    let mut left = [(xs[0] - 10. - widths[0]).max(24.), 0.];
    left[1] = (xs[1] + 10.).max(left[0] + widths[0] + 16.);
    if left[1] + widths[1] > 776. {
        left[1] = 776. - widths[1];
        left[0] = (left[1] - 16. - widths[0]).min(left[0]).max(24.);
    }
    left
}

#[cfg(test)]
mod layout_tests {
    use super::super::panel_tests::Panel;
    use super::*;
    fn capture(p: &Panel, name: &str) {
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.painter
                .png(&std::path::PathBuf::from(dir).join(format!("{name}.png")))
                .unwrap();
        }
    }
    #[test]
    fn split_labels_stay_inside_the_plate_and_apart_at_every_spacing() {
        // The widest names: "Split 1 C#-1" style text plus a fader name.
        let widths = [104., 104.];
        for (a, b) in [
            (0., 0.),
            (0., 1.),
            (60., 60.),
            (60., 62.),
            (126., 127.),
            (127., 127.),
            (0., 127.),
        ] {
            let left = split_label_lefts([keyboard_x(a + 1.), keyboard_x(b + 1.)], widths);
            assert!(left[0] >= 24., "{a}/{b} Split 1 inside");
            assert!(left[1] + widths[1] <= 776., "{a}/{b} Split 2 inside");
            assert!(left[0] + widths[0] + 16. <= left[1], "{a}/{b} labels apart");
        }
    }
    #[test]
    fn keys_split_targets_and_patch_mod_controls_fit_their_page() {
        for (a, b, name) in [
            (0., 0., "keys-splits-low"),
            (64., 64., "keys-splits-equal"),
            (127., 127., "keys-splits-high"),
        ] {
            let mut p = Panel::new();
            p.app.open_patch_page(KEYS, None);
            for (id, v) in [("split1", a), ("split2", b)] {
                let i = p.app.setting_index(id);
                p.app.set(i, v);
            }
            p.events(&[]);
            for id in ["split1", "split2"] {
                let item = Item::Setting(p.app.setting_index(id));
                let hit = p
                    .app
                    .hits
                    .iter()
                    .find(|h| h.a == Action::PatchItem(item))
                    .unwrap();
                assert!(
                    hit.r.0 >= 16 && hit.r.0 + hit.r.2 <= 784,
                    "{name}: {id} {:?}",
                    hit.r
                );
            }
            capture(&p, name);
        }
        let mut p = Panel::new();
        p.app.open_patch_page(MATRIX, None);
        p.events(&[]);
        let last_row_bottom = 108 + catalog::SOURCES.len() as i32 * 26;
        for id in ["cv1_amount", "cv2_amount"] {
            let item = Item::Setting(p.app.setting_index(id));
            p.app.set_page_focus(item);
            p.events(&[]);
            for hit in p.app.hits.iter().filter(|h| h.a == Action::PatchItem(item)) {
                assert!(
                    hit.r.1 >= last_row_bottom + 6,
                    "{id} clears the matrix: {:?}",
                    hit.r
                );
                assert!(hit.r.1 + hit.r.3 <= 418, "{id} focus stays on the plate");
            }
            capture(&p, &format!("patch-mod-{id}"));
        }
    }
    #[test]
    fn grain_size_has_one_focus_and_sub_osc_captions_fit_their_plate() {
        let mut p = Panel::new();
        p.app.open_patch_page(SHAPE, Some(Item::GrainSize));
        p.events(&[]);
        let hits: Vec<_> = p
            .app
            .hits
            .iter()
            .filter(|h| h.a == Action::PatchItem(Item::GrainSize))
            .collect();
        assert_eq!(hits.len(), 1, "one target and one bracket");
        // The dial draws no second bracket of its own: its corners would sit
        // outside the item's rectangle.
        let r = hits[0].r;
        let orange = |x: i32, y: i32| {
            let i = ((y * 800 + x) * 4) as usize;
            let c = &p.painter.pixels[i..i + 3];
            // Focus orange at any brightness: red well above green, green
            // well above blue.
            c[0] > 40 && c[0] as f32 > c[1] as f32 * 1.3 && c[1] as f32 > c[2] as f32 * 1.4
        };
        // Orange appears only at this rectangle's four corners: a second
        // bracket's corners would sit along its sides or below it.
        for y in (r.1 + 14..r.1 + r.3 - 14).chain(r.1 + r.3 + 2..r.1 + r.3 + 50) {
            for x in (r.0 - 8..r.0 + 12).chain(r.0 + r.2 - 12..r.0 + r.2 + 8) {
                assert!(!orange(x, y), "no second bracket at {x},{y}");
            }
        }
        capture(&p, "shape-grain-size");
        p.app.open_patch_page(FX, None);
        let on = p.app.setting_index("sub_on");
        p.app.set(on, 1.);
        let balance = Item::Setting(p.app.setting_index("sub_balance"));
        p.app.set_page_focus(balance);
        p.events(&[]);
        let caption = p.painter.width_in(Face::Condensed, "Balance", 16)
            + 3.
            + p.painter.width_in(Face::Condensed, "Curve", 13);
        assert!(
            722. + caption / 2. <= 776.,
            "Balance Curve inside the Sub-osc plate"
        );
        let level = p.painter.width_in(Face::Condensed, "Level", 16)
            + 3.
            + p.painter.width_in(Face::Condensed, "Tilt", 13);
        assert!(
            620. + level / 2. + 8. <= 722. - caption / 2.,
            "captions apart"
        );
        capture(&p, "fx-sub-osc-balance");
    }
    #[test]
    fn lfo_switch_names_fit_beside_their_values() {
        let p = Panel::new();
        let width = |face, text: &str| p.painter.width_in(face, text, 16).ceil() as i32;
        for ((_, w), name) in LFO_SWITCHES
            .into_iter()
            .zip(["Clock sync", "Key sync", "Mod wheel"])
        {
            // plate_switch's label room beside the wider value, "Off", with
            // margin for fit_in's unkerned measure ("Key sy..." on the device).
            let room = w - 32 - width(Face::Bold, "Off");
            assert!(
                width(Face::Regular, name) + 6 <= room,
                "{name} fits in {room}"
            );
        }
        // Switch targets stay apart and clear of the multiplier/divider and AUX.
        let [sync, key, wheel] = LFO_SWITCHES;
        assert!(sync.0 + sync.1 + 6 <= 226 - 3);
        assert!(278 + 43 <= key.0 - 6);
        assert!(key.0 + key.1 + 6 <= wheel.0 - 6);
        assert!(wheel.0 + wheel.1 + 6 <= 650);
        for lfo in 0..2 {
            let mut p = Panel::new();
            p.app.open_patch_page(LFO1 + lfo, None);
            p.events(&[]);
            capture(&p, &format!("lfo{}", lfo + 1));
        }
    }
    #[test]
    fn lfo_aux_key_shows_record_or_stop_for_both_lfos() {
        let red = |p: &Panel| {
            let mut count = 0;
            for y in 366..402 {
                for x in 650..768 {
                    let i = ((y * 800 + x) * 4) as usize;
                    let c = &p.painter.pixels[i..i + 3];
                    if c[0] > 80 && c[0] as f32 > c[1] as f32 * 1.8 {
                        count += 1;
                    }
                }
            }
            count
        };
        for lfo in 0..2 {
            let mut p = Panel::new();
            p.app.open_patch_page(LFO1 + lfo, Some(Item::Aux));
            p.events(&[]);
            assert!(!p.app.aux_recording);
            assert_eq!(red(&p), 0, "LFO {} idle reads AUX Record", lfo + 1);
            capture(&p, &format!("lfo{}-aux-idle", lfo + 1));
            // Select starts the existing AUX capture through its own handler.
            p.events(&[(7, 0)]);
            assert!(p.app.aux_recording);
            assert!(red(&p) > 40, "LFO {} recording reads AUX Stop", lfo + 1);
            assert!(p
                .app
                .hits
                .iter()
                .any(|h| h.a == Action::PatchItem(Item::Aux) && h.r == Rect(650, 366, 118, 36)));
            capture(&p, &format!("lfo{}-aux-recording", lfo + 1));
            p.events(&[(7, 0)]);
            assert!(!p.app.aux_recording);
            assert_eq!(red(&p), 0, "LFO {} back to AUX Record", lfo + 1);
        }
    }
    #[test]
    fn compare_caption_follows_the_active_side() {
        let mut p = Panel::new();
        p.app.open_patch_page(PLAY, Some(Item::Compare));
        p.events(&[]);
        // The keycap's text, read back through the same strings the page draws.
        let caption = |p: &Panel| match p.app.comparison_side() {
            Some('A') => "Select Switch to B",
            Some(_) => "Select Switch to A",
            None => "Select Start",
        };
        let area = Rect(620, 340, 150, 30);
        assert_eq!(p.app.comparison_side(), None);
        assert_eq!(caption(&p), "Select Start");
        let idle = p.painter.save(area);
        capture(&p, "compare-idle");
        // Select starts comparing: the original sound plays as A.
        p.events(&[(7, 0)]);
        let side = p.app.comparison_side();
        assert!(side.is_some(), "comparison started");
        let first = p.painter.save(area);
        assert_ne!(first, idle, "the caption changes once a side is active");
        capture(&p, &format!("compare-{}", side.unwrap()));
        // Select switches sides; the caption names the other side again.
        p.events(&[(7, 0)]);
        let other = p.app.comparison_side();
        assert!(other.is_some() && other != side, "Select switched sides");
        assert_ne!(
            p.painter.save(area),
            first,
            "caption names the new other side"
        );
        capture(&p, &format!("compare-{}", other.unwrap()));
        // The longest caption stays inside the Compare plate (x 408..784) and
        // clear of the B button (right edge 558).
        let width = p
            .painter
            .width_in(Face::Bold, "Select Switch to B", 13)
            .ceil() as i32
            + 12;
        let left = 627.min(764 - width);
        assert!(left + width <= 772 && left >= 570, "{left} {width}");
        assert!(p
            .app
            .hits
            .iter()
            .any(|h| h.a == Action::PatchItem(Item::Compare) && h.r == Rect(424, 330, 344, 62)));
    }
    #[test]
    fn record_and_sample_dials_and_actions_read_cleanly() {
        use super::super::sample_root::{Field, Page};
        let mut p = Panel::new();
        p.app.open_sample_root(false);
        for (page, fields, name) in [
            (
                Page::Record,
                vec![
                    Field::Clear,
                    Field::Setting("rec_level"),
                    Field::Setting("sample_size"),
                ],
                "record",
            ),
            (Page::Sample, vec![Field::Setting("pitch")], "sample"),
        ] {
            p.app.sample_ui.page = page;
            for field in fields {
                p.app.sample_ui.strip = false;
                let at = page.fields().iter().position(|f| *f == field).unwrap();
                p.app.sample_ui.focus[page.index()] = at;
                p.events(&[]);
                capture(
                    &p,
                    &format!("{name}-{field:?}").replace(['(', ')', '"'], ""),
                );
            }
        }
        // Every action tile shows its whole name.
        let r = super::super::sample_draw::field_rect(Page::Record, Field::Clear);
        for name in ["Record", "Clear", "Save", "Copy", "Stop"] {
            assert!(p.painter.width_in(Face::Condensed, name, 16) <= (r.2 - 8) as f32);
        }
    }
}

#[cfg(test)]
mod readback_tests {
    use super::*;
    #[test]
    fn native_stencil_silence_extrema_and_negative_signal_use_strip_coordinates() {
        let mut p = Painter::new().unwrap();
        p.brightness = 100;
        p.clear();
        let r = Rect(428, 168, 336, 46);
        let stencil = [(0.5, 0.5), (0., 1.), (0., 0.25)];
        let view = components::StripView {
            columns: components::strip_columns(&stencil, 336),
            loop_range: (0., 1.),
            spray: vec![],
            scan: None,
            grains: vec![],
            wiper: None,
        };
        components::draw_strip(&mut p, r, &view);
        let lit = |x: i32, y: i32| {
            let i = ((y * 800 + x) * 4) as usize;
            p.pixels[i..i + 3].iter().any(|v| *v > 0)
        };
        assert!(lit(440, 191));
        assert!(!lit(440, 180), "native 0.5 silence belongs at center");
        assert!(
            lit(550, 170) && lit(550, 212),
            "0..1 stencil spans both polarities"
        );
        assert!(lit(700, 202) && lit(700, 212));
        assert!(!lit(700, 180), "negative waveform stays below center");
        assert!(
            !lit(550, 167) && !lit(550, 214),
            "wave stays clipped to the plot well"
        );
    }
    #[test]
    fn matrix_cv_leds_follow_native_source_rows_and_unavailable_is_unlit() {
        let mut p = Painter::new().unwrap();
        p.brightness = 100;
        p.clear();
        let mut values = [0.; 9];
        values[2] = -1.;
        values[3] = 1.;
        matrix_source_led(&mut p, 28., 173., 2, Some(values.map(Some)));
        matrix_source_led(&mut p, 28., 199., 3, Some(values.map(Some)));
        let pixel =
            |p: &Painter, y: usize| p.pixels[(y * 800 + 28) * 4..(y * 800 + 28) * 4 + 3].to_vec();
        assert_ne!(pixel(&p, 173), pixel(&p, 199));
        let dark = pixel(&p, 173);
        matrix_source_led(&mut p, 28., 199., 3, None);
        assert_eq!(pixel(&p, 199), dark);
        values[2] = 1.;
        matrix_source_led(&mut p, 28., 173., 2, Some(values.map(Some)));
        assert_ne!(pixel(&p, 173), dark);
    }
}

/// Patch FX effect choices: Off, Delay, Drive, Bits, Verb. Drawn in a
/// 28x16 box centred on `cx` below `top`, scaled by `s`.
fn effect_glyph(p: &mut Painter, n: usize, cx: f32, top: f32, s: f32, color: Color) {
    let at = |x: f32, y: f32| (cx + x * s, top + y * s);
    let width = 1.7 * s.sqrt();
    match n {
        // Off: the signal passes flat.
        0 => p.stroke_aa(&[at(-13., 8.), at(13., 8.)], width, color),
        // Delay: repeats that fade.
        1 => {
            for k in 0..4 {
                let h = (14 - 3 * k) as f32;
                let x = -12. + k as f32 * 8.;
                p.stroke_aa(&[at(x, 16.), at(x, 16. - h)], 2. * s.sqrt(), color);
            }
        }
        // Drive: a wave clipped flat at both peaks.
        2 => p.stroke_aa(
            &[
                at(-13., 8.),
                at(-9., 1.),
                at(-4., 1.),
                at(0., 8.),
                at(4., 15.),
                at(9., 15.),
                at(13., 8.),
            ],
            width,
            color,
        ),
        // Bits: a ramp reduced to steps.
        3 => p.stroke_aa(
            &[
                at(-13., 15.),
                at(-6., 15.),
                at(-6., 10.),
                at(1., 10.),
                at(1., 5.),
                at(8., 5.),
                at(8., 0.),
                at(13., 0.),
            ],
            width,
            color,
        ),
        // Verb: a dense tail of reflections.
        _ => {
            for k in 0..9 {
                let x = -13. + k as f32 * 3.25;
                let h = 15. * (-(k as f32) / 3.5).exp() + 1.;
                p.stroke_aa(&[at(x, 16.), at(x, 16. - h)], 1.1 * s.sqrt(), color);
            }
        }
    }
}

/// Patch FX filter choices: Off, Low, Band, High as response curves.
fn filter_glyph(p: &mut Painter, n: usize, cx: f32, top: f32, color: Color) {
    let at = |x: f32, y: f32| (cx + x, top + y);
    let points = match n {
        0 => vec![at(-14., 4.), at(14., 4.)],
        1 => vec![at(-14., 0.), at(-2., 0.), at(4., 14.), at(14., 14.)],
        2 => vec![
            at(-14., 14.),
            at(-6., 14.),
            at(-2., 0.),
            at(2., 0.),
            at(6., 14.),
            at(14., 14.),
        ],
        _ => vec![at(-14., 14.), at(-4., 14.), at(2., 0.), at(14., 0.)],
    };
    p.stroke_aa(&points, 1.7, color);
}
