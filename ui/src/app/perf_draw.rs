//! Draws the panel interface from shared components.
use super::components::{self, SheetLine};
use super::perf_pages::SlotRow;
use super::perf_root::*;
use super::rack::*;
use super::*;

impl App {
    /// The Performances page's header: the working performance's slot, or
    /// "imported" when it came from outside the user slots.
    pub(super) fn perf_working_caption(&self) -> String {
        if self.imported_working() {
            "Working: imported".to_string()
        } else {
            format!(
                "Working: {:02} {}{}",
                self.performance_slot + 1,
                self.performance,
                if self.working_unsaved() {
                    " · unsaved"
                } else {
                    ""
                }
            )
        }
    }
    pub(super) fn draw_perf_root(&mut self, p: &mut Painter) {
        let right = match self.perf.page {
            PERFORMANCES => self.perf_working_caption(),
            PRESETS => match self.copy_arm {
                Some(copy) => format!("Copy {:02} to", copy.from + 1),
                None => format!("Focused part {}", self.part + 1),
            },
            SYSTEM => self.phoenix_version(),
            _ => String::new(),
        };
        self.perf_header(p, &right);
        // A sheet or confirmation takes the selection from the page below.
        p.hide_focus = !self.perf.layers.is_empty();
        match self.perf.page {
            PERFORMANCES => self.draw_performances(p),
            PRESETS => self.draw_presets(p),
            PARTS => self.draw_parts(p),
            FILES => self.draw_files(p),
            _ => self.draw_system(p),
        }
        p.hide_focus = false;
        self.draw_perf_layers(p);
        // The shared menu status bar: identity, the live strip and a moved
        // knob's readout or a notice, as in the Patch and Sample roots.
        let grabbed = self.perf.grab.is_some();
        self.menu_status_bar(p, grabbed);
        self.navigation_dirty = false;
        self.rendered_context = self.focus_context();
    }
    /// The shared page strip , with the page's context at the
    /// right when the names leave room for it.
    fn perf_header(&mut self, p: &mut Painter, right: &str) {
        let boxes = components::draw_page_strip(p, "Perf", &PAGES, self.perf.page, self.perf.strip);
        let x = boxes.last().map_or(120, |r| r.0 + r.2) + 12;
        if !self.panel_mode {
            for (i, r) in boxes.iter().enumerate() {
                self.hits.push(Hit {
                    r: *r,
                    a: Action::OpenMenu(4, i),
                });
            }
        }
        if !right.is_empty() {
            let width = p.width_in(Face::Condensed, right, 16).round() as i32;
            if 784 - width > x {
                p.text_right(Face::Condensed, 784, 13, 16, right, INK2);
            }
        }
    }
    /// A thin line under the header: what the list is and a count or state.
    fn perf_subheader(&mut self, p: &mut Painter, left: &str, right: &str, right_color: Color) {
        let start = p.text_right(Face::Condensed, 776, 50, 16, right, right_color);
        p.fit_in(Face::Condensed, 24, 50, 16, start - 40, left, INK2);
    }

    // ----- Performances  -----

    fn draw_performances(&mut self, p: &mut Painter) {
        let rows = self.perf_slot_rows();
        let used = (0..50).filter(|i| !self.slot_name(*i).1).count();
        self.perf_subheader(p, "User slots", &format!("{used} saved"), INK2);
        for (n, row) in rows.iter().enumerate().skip(self.perf.slots.top).take(9) {
            let y = 84 + (n - self.perf.slots.top) as i32 * 37;
            let r = Rect(16, y, 768, 36);
            p.rect(r, if n % 2 == 0 { PLATE } else { BACKGROUND });
            let focus = n == self.perf.slots.focus && !self.perf.strip;
            if focus {
                p.rect(r, RAISED);
                brackets(p, r, VALUE_FOCUS);
            }
            match row {
                SlotRow::Imported => {
                    p.text(32, y + 4, 20, "Working: imported", INK);
                }
                SlotRow::Slot(slot) => {
                    let (name, empty) = self.slot_name(*slot);
                    p.text_in(
                        Face::Condensed,
                        32,
                        y + 4,
                        20,
                        &format!("{:02}", slot + 1),
                        INK3,
                    );
                    p.fit_in(
                        Face::Condensed,
                        70,
                        y + 4,
                        20,
                        360,
                        if empty { "Empty" } else { &name },
                        if focus {
                            VALUE_FOCUS
                        } else if empty {
                            INK3
                        } else {
                            INK
                        },
                    );
                    if self.is_working_slot(*slot) {
                        led(p, 222., (y + 16) as f32, 1., BLUE, 3.5);
                        p.text(232, y + 7, 13, "Current", BLUE);
                        for part in 0..4 {
                            p.rect(
                                Rect(458 + part as i32 * 16, y + 10, 12, 14),
                                if self.enabled[part] { BLUE } else { TRACK },
                            );
                        }
                    }
                    if !empty {
                        let (date, _) = self.perf_slot_info(*slot);
                        p.fit_in(Face::Condensed, 528, y + 7, 16, 142, &date, INK2);
                    }
                    if focus {
                        if !empty {
                            legend(p, 676, y + 6, "Load");
                        }
                        legend(p, 734, y + 6, "Save");
                    }
                }
            }
        }
    }

    // ----- Presets  -----

    fn draw_presets(&mut self, p: &mut Painter) {
        for bank in 0..4 {
            p.text_in(
                Face::Condensed,
                24,
                84 + bank * 92,
                16,
                &(bank + 1).to_string(),
                INK2,
            );
        }
        let playing = self.parts[self.part];
        for cell in 0..32 {
            let r = cell_rect(cell);
            let focused = cell == self.perf.cell && !self.perf.strip;
            let copying = self.copy_arm.is_some_and(|c| c.from == cell);
            // Focus is the shared orange brackets, as on every other page.
            p.round_rect(r, 4, if focused { RAISED } else { WELL });
            if focused {
                super::rack::brackets(p, Rect(r.0 - 3, r.1 - 3, r.2 + 6, r.3 + 6), VALUE_FOCUS);
            }
            if copying {
                // The armed source: an amber frame (the Copy chip names it).
                p.outline(Rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2), 2, AMBER);
            }
            let patch = &self.patches[cell];
            let empty = patch.sample.is_empty()
                || patch.sample.eq_ignore_ascii_case("empty.wav")
                || patch.sample == "Empty sample.wav";
            let number_end = p.text_in(
                Face::Condensed,
                r.0 + 8,
                r.1 + 4,
                16,
                &format!("{:02}", cell + 1),
                INK3,
            );
            if patch.dirty {
                p.disc((number_end + 8) as f32, (r.1 + 13) as f32, 3.5, AMBER);
            }
            // Part badges on the presets each part plays.
            let mut bx = r.0 + r.2 - 6;
            for part in (0..4).rev() {
                if self.parts[part] == cell && (self.enabled[part] || part == self.part) {
                    let b = Rect(bx - 20, r.1 + 4, 20, 20);
                    p.rect(b, if part == self.part { BLUE } else { BLUE_WASH });
                    let label = (part + 1).to_string();
                    let w = p.width_in(Face::Bold, &label, 16).round() as i32;
                    p.text_in(
                        Face::Bold,
                        b.0 + (20 - w) / 2,
                        b.1 + 1,
                        16,
                        &label,
                        if part == self.part { BACKGROUND } else { BLUE },
                    );
                    bx -= 24;
                }
            }
            let color = if empty {
                INK3
            } else if cell == playing {
                BLUE
            } else {
                INK
            };
            if empty {
                p.text_in(Face::Condensed, r.0 + 8, r.1 + 24, 20, "Empty", INK3);
            } else {
                let lines = name_lines(p, &patch.name, r.2 - 14);
                for (i, line) in lines.iter().enumerate() {
                    p.fit_in(
                        Face::Condensed,
                        r.0 + 8,
                        r.1 + 24 + i as i32 * 20,
                        20,
                        r.2 - 14,
                        line,
                        color,
                    );
                }
            }
            self.mini_wave(p, Rect(r.0 + 8, r.1 + 66, r.2 - 16, 16), cell, empty, false);
            if !self.panel_mode {
                self.hits.push(Hit {
                    r,
                    a: Action::Preset(cell),
                });
            }
        }
    }
    /// A preset's waveform downsampled from the cached stencil by each
    /// column's extremes ; an empty preset is a flat line.
    fn mini_wave(&self, p: &mut Painter, r: Rect, slot: usize, empty: bool, bright: bool) {
        let center = r.1 + r.3 / 2;
        let tone = if bright { WAVEFORM } else { WAVEFORM_DIM };
        if empty {
            p.rect(Rect(r.0, center, r.2, 1), INK3);
            return;
        }
        #[cfg(test)]
        if parts_probe::fixture_wave(p, r, slot, tone) {
            return;
        }
        #[cfg(test)]
        if let Some(columns) = self
            .fixture_waves
            .as_ref()
            .and_then(|waves| waves.get(slot))
        {
            native_mini_wave(p, r, columns, !columns.is_empty(), tone);
            return;
        }
        match &self.device {
            Some(d) => {
                let w = &d.display.waves[slot];
                native_mini_wave(p, r, &w.columns, w.frames > 0, tone);
            }
            None => {
                let sample = &self.patches[slot].sample;
                for x in 0..r.2 {
                    let fraction = (x as f32 + 0.5) / r.2 as f32;
                    let a = (Self::sample_amplitude(sample, fraction) * r.3 as f32 * 0.46) as i32;
                    p.rect(Rect(r.0 + x, center - a, 1, 2 * a + 1), tone);
                }
            }
        }
    }

    // ----- Parts  -----

    fn draw_parts(&mut self, p: &mut Painter) {
        p.text(16, 54, 16, "Multi", INK2);
        let shown = self
            .perf
            .grab
            .filter(|g| g.field == Field::Multi)
            .map_or(self.snapshot, |g| g.value as usize);
        for n in 0..4 {
            let r = Rect(72 + n as i32 * 46, 52, 38, 28);
            p.round_rect(r, 3, if n == self.snapshot { BLUE_WASH } else { CAP });
            p.outline(
                r,
                1,
                if n == shown && shown != self.snapshot {
                    VALUE_FOCUS
                } else {
                    OUTLINE
                },
            );
            center(p, (r.0 + 19) as f32, 55., 16, &format!("{}", n + 1), INK2);
        }
        if self.perf.part_row == 0 && !self.perf.strip {
            brackets(p, Rect(66, 47, 194, 38), VALUE_FOCUS);
        }
        if self.get("adsr_mode") == 2. {
            p.text_right(
                Face::Condensed,
                784,
                54,
                16,
                "ADSR faders: part volume",
                INK2,
            );
        }
        for part in 0..4 {
            p.group(400 + part as u64, |p| self.draw_part_row(p, part));
        }
    }
    fn draw_part_row(&mut self, p: &mut Painter, part: usize) {
        let x = 16 + part as i32 * 196;
        let r = Rect(x, 90, 180, 328);
        // The four replaceable slots retain 944,640 RGBA bytes in total.
        // Focus is deliberately outside: moving into/through a card never
        // invalidates its expensive dimmed body or hides navigation feedback.
        let version = self.part_card_version(part, r);
        #[cfg(test)]
        let uncached = p.bypass_aa_cache;
        #[cfg(not(test))]
        let uncached = false;
        if let Some(version) = version.filter(|_| !uncached) {
            p.layer_version(&format!("perf-part-{part}"), &version, r, |p| {
                self.draw_part_card(p, part);
            });
        } else {
            self.draw_part_card(p, part);
        }
        #[cfg(test)]
        let _focus_scope = parts_probe::measure(4);
        let focus = self.perf.part_row == part + 1 && !self.perf.strip;
        if focus {
            // The part holds the focused field: its corners stay open while
            // that field is edited, so only the field closes into a frame.
            if self.perf.inside.is_some() {
                corner_brackets(p, r, VALUE_FOCUS);
            } else {
                brackets(p, r, VALUE_FOCUS);
            }
            if let Some(inner) = self.perf.inside {
                let inner = match inner {
                    0 => Rect(x + 50, 100, 60, 30),
                    1 => Rect(x + 10, 138, 160, 48),
                    2 => Rect(x + 54, 266, 72, 142),
                    _ => Rect(x + 110, 100, 60, 30),
                };
                brackets(p, inner, VALUE_FOCUS);
            }
        }
    }

    fn part_card_version(&self, part: usize, card: Rect) -> Option<String> {
        let slot = self.parts[part];
        let value = self
            .perf
            .grab
            .filter(|g| g.field == Field::PartLevel(part))
            .map_or(self.volumes[part], |g| g.value);
        let physical = self.context_physical(super::rack_input::Binding::Part(part));
        let mut key = format!(
            "{slot}:{}:{}:{}:{}:{:?}:{}:{:?}:{:?}:",
            part == self.part,
            self.enabled[part],
            self.perf_field_value(Field::PartChannel(part)).to_bits(),
            value.to_bits(),
            physical.map(f32::to_bits),
            self.get("adsr_mode") == 2.,
            self.patches[slot].name,
            self.patches[slot].sample
        );
        // Focus changes recolor only this retained card; idle reuse is unchanged.
        key.push_str(&format!(
            ":{:?}",
            self.perf
                .grab
                .filter(|g| g.field == Field::PartPreset(part))
                .map(|g| g.value.to_bits())
        ));
        key.push_str(&format!(
            ":{:?}",
            if !self.perf.strip && self.perf.part_row == part + 1 {
                self.perf.inside
            } else {
                None
            }
        ));
        let r = Rect(card.0 + 14, 200, 152, 54);
        #[cfg(test)]
        if let Some(wave) = parts_probe::wave_version(r, slot, card) {
            key.push_str(&wave?);
            return Some(key);
        }
        if let Some(d) = &self.device {
            let w = &d.display.waves[slot];
            key.push_str(&native_mini_wave_version(
                r,
                &w.columns,
                w.frames > 0,
                card,
            )?);
        }
        // Desktop waveforms are a pure function of the sample name above.
        Some(key)
    }

    fn draw_part_card(&mut self, p: &mut Painter, part: usize) {
        #[cfg(test)]
        let mut stage = parts_probe::measure(0);
        let x = 16 + part as i32 * 196;
        let r = Rect(x, 90, 180, 328);
        plate(p, r, "", None);
        let slot = self.parts[part];
        let selected = if !self.perf.strip && self.perf.part_row == part + 1 {
            self.perf.inside
        } else {
            None
        };
        p.disc_aa(
            (x + 30) as f32,
            120.,
            15.,
            if part == self.part { BLUE } else { INK2 },
        );
        center(
            p,
            (x + 30) as f32,
            107.,
            20,
            &format!("{}", part + 1),
            BACKGROUND,
        );
        led(
            p,
            (x + 60) as f32,
            116.,
            f32::from(self.enabled[part]),
            BLUE,
            4.,
        );
        p.text(
            x + 76,
            104,
            16,
            if self.enabled[part] { "On" } else { "Off" },
            if selected == Some(0) {
                VALUE_FOCUS
            } else {
                INK2
            },
        );
        let channel = self.perf_field_value(Field::PartChannel(part));
        p.text_right(
            Face::Condensed,
            x + 166,
            104,
            16,
            &format!("Ch {:.0}", channel),
            if selected == Some(3) {
                VALUE_FOCUS
            } else {
                INK2
            },
        );
        p.fit_in(
            Face::Condensed,
            x + 14,
            144,
            18,
            156,
            &if let Some(draft) = self
                .perf
                .grab
                .filter(|g| g.field == Field::PartPreset(part))
            {
                let chosen = draft.value as usize;
                format!("< {:02} {} >", chosen + 1, self.patches[chosen].name)
            } else {
                format!("{:02} {}", slot + 1, self.patches[slot].name)
            },
            if selected == Some(1) {
                VALUE_FOCUS
            } else {
                INK
            },
        );
        p.fit_in(
            Face::Condensed,
            x + 14,
            168,
            13,
            152,
            &self.patches[slot].sample,
            INK2,
        );
        #[cfg(test)]
        {
            drop(stage);
            stage = parts_probe::measure(1);
        }
        self.mini_wave(p, Rect(x + 14, 200, 152, 54), slot, false, true);
        #[cfg(test)]
        {
            drop(stage);
            stage = parts_probe::measure(2);
        }
        let value = self
            .perf
            .grab
            .filter(|g| g.field == Field::PartLevel(part))
            .map_or(self.volumes[part], |g| g.value);
        fader(
            p,
            (x + 90) as f32,
            282.,
            94.,
            value / 100.,
            None,
            self.context_physical(super::rack_input::Binding::Part(part)),
            if self.get("adsr_mode") == 2. {
                ["A", "D", "S", "R"][part]
            } else {
                ""
            },
            &format!("{value:.0}%"),
            INK,
            if selected == Some(2) {
                VALUE_FOCUS
            } else {
                INK
            },
        );
        #[cfg(test)]
        {
            drop(stage);
            stage = parts_probe::measure(3);
        }
        if !self.enabled[part] {
            p.dim(r, 0.75);
        }
        #[cfg(test)]
        {
            drop(stage);
            // End the body scopes before focus is drawn over the retained pixels.
        }
    }

    // ----- Files  -----

    fn draw_files(&mut self, p: &mut Painter) {
        self.perf_files_relist();
        let f = &self.perf.files;
        let title = if f.at_locations {
            "Locations".into()
        } else {
            self.place_title(&overlay::Place::Folder(self.directory.clone()))
        };
        let right = format!(
            "{} selected · {} in clipboard",
            f.selection.len(),
            self.clipboard.len()
        );
        self.perf_subheader(p, &title, &right, INK2);
        let f = &self.perf.files;
        for (n, row) in f.rows.iter().enumerate().skip(f.list.top).take(8) {
            let y = 84 + (n - f.list.top) as i32 * 40;
            let r = Rect(16, y, 768, 38);
            p.rect(r, if n % 2 == 0 { PLATE } else { BACKGROUND });
            let selected = f.selection.contains(&row.key);
            if selected {
                p.rect(r, BLUE_WASH);
            }
            if n == f.list.focus && !self.perf.strip {
                p.rect(r, RAISED);
                brackets(p, r, VALUE_FOCUS);
                legend(p, 724, y + 7, "Copy");
            }
            p.outline(Rect(28, y + 10, 16, 16), 1, INK2);
            if selected {
                p.stroke_aa(
                    &[
                        (31., (y + 18) as f32),
                        (35., (y + 22) as f32),
                        (41., (y + 13) as f32),
                    ],
                    2.,
                    BLUE,
                );
            }
            if row.folder {
                p.outline(Rect(58, y + 12, 22, 16), 1, INK3);
                p.rect(Rect(58, y + 8, 10, 4), INK3);
            } else {
                p.stroke_aa(
                    &[
                        (58., (y + 20) as f32),
                        (62., (y + 12) as f32),
                        (66., (y + 27) as f32),
                        (71., (y + 16) as f32),
                        (79., (y + 20) as f32),
                    ],
                    1.5,
                    INK3,
                );
            }
            let focused_row = n == f.list.focus && !self.perf.strip;
            p.fit_in(
                Face::Condensed,
                96,
                y + 6,
                20,
                530,
                &row.label,
                if focused_row { VALUE_FOCUS } else { INK },
            );
            p.text_right(Face::Condensed, 708, y + 9, 16, &row.count, INK2);
        }
        let paste = self.perf.files.selection.is_empty() && !self.clipboard.is_empty();
        super::components::key_hints(
            p,
            784,
            396,
            &[
                ("Shift+turn", "Range"),
                ("Copy", if paste { "Paste here" } else { "Copy" }),
                ("Load", "Load"),
            ],
        );
    }

    // ----- System  -----

    fn draw_system(&mut self, p: &mut Painter) {
        plate(p, Rect(16, 50, 380, 152), "Display", None);
        plate(p, Rect(16, 210, 380, 208), "Controls", None);
        plate(p, Rect(404, 50, 380, 196), "MIDI", None);
        plate(p, Rect(404, 254, 380, 164), "Audio and device", None);
        let fields = self.perf_system_fields();
        for (n, field) in fields.iter().copied().enumerate() {
            let r = self.system_field_rect(field);
            let grab = self.perf.grab.filter(|g| g.field == field);
            let value = grab.map_or_else(|| self.perf_field_value(field), |g| g.value);
            let focused = n == self.perf.system && !self.perf.strip;
            let label = match field {
                Field::Setting(i) => self.catalog[i].label.as_str(),
                Field::Appearance => "Appearance",
                Field::Brightness => "Brightness",
                Field::Disk => "Disk",
                Field::Firmware => "Firmware",
                Field::Reset => "Reset",
                Field::Shutdown => "Shut down",
                _ => "",
            };
            if field == Field::Appearance {
                // Name, a swatch per skin (its page with its accent), and the
                // shown skin's name; turning restyles the whole screen.
                p.text(r.0, r.1, 16, label, INK2);
                let shown = Theme::CHOICES[value as usize];
                for (n, theme) in Theme::CHOICES.iter().enumerate() {
                    let s = Rect(r.0 + 104 + n as i32 * 15, r.1 + 5, 12, 16);
                    p.round_rect(s, 2, BACKGROUND.as_in(*theme));
                    p.rect(Rect(s.0 + 3, s.1 + 10, 8, 3), BLUE.as_in(*theme));
                    if *theme == shown {
                        p.outline(Rect(s.0 - 3, s.1 - 3, s.2 + 6, s.3 + 6), 2, INK);
                    } else {
                        p.outline(s, 1, OUTLINE);
                    }
                }
                p.text_right(
                    Face::Bold,
                    r.0 + r.2,
                    r.1,
                    16,
                    shown.label(),
                    if focused { VALUE_FOCUS } else { INK },
                );
            } else if field == Field::Brightness {
                caption_text(p, r.0 + 106, r.1, "A");
                p.text(r.0, r.1, 16, label, INK2);
                p.text_right(
                    Face::Bold,
                    r.0 + r.2,
                    r.1,
                    16,
                    &format!("{:.0}%", self.appearance.brightness),
                    if focused { VALUE_FOCUS } else { INK },
                );
                p.rect(Rect(r.0, r.1 + 30, r.2, 4), TRACK);
                p.rect(
                    Rect(
                        r.0,
                        r.1 + 30,
                        (r.2 as f32 * self.appearance.brightness as f32 / 100.) as i32,
                        4,
                    ),
                    KNOB_BASE,
                );
                p.rect(Rect(r.0 + r.2 / 2, r.1 + 25, 1, 14), INK2);
                p.text(r.0 + r.2 / 2 - 8, r.1 + 38, 13, "default 50%", INK2);
            } else if matches!(
                field,
                Field::Disk | Field::Firmware | Field::Reset | Field::Shutdown
            ) {
                // Drawn as buttons: Select runs them.
                let ink = if field == Field::Shutdown { RED } else { INK };
                p.outline(Rect(r.0, r.1 - 4, r.2, r.3 + 8), 1, OUTLINE);
                p.fit_in(Face::Bold, r.0 + 6, r.1, 15, r.2 - 12, label, ink);
            } else {
                let control = match field {
                    Field::Setting(i) => self.binding_legend(i),
                    _ => None,
                };
                if let Some(control) = control {
                    self.slider_legend(p, (r.0 + r.2 - 108) as f32, (r.1 + 2) as f32, control);
                }
                led(
                    p,
                    (r.0 + 8) as f32,
                    (r.1 + 11) as f32,
                    if value > 0. { 1. } else { 0. },
                    BLUE,
                    4.,
                );
                p.fit_in(Face::Regular, r.0 + 24, r.1, 16, r.2 - 102, label, INK2);
                p.text_right(
                    Face::Bold,
                    r.0 + r.2,
                    r.1,
                    16,
                    &self.perf_field_text(field, value),
                    if focused { VALUE_FOCUS } else { INK },
                );
            }
            if focused {
                brackets(p, Rect(r.0 - 5, r.1 - 3, r.2 + 10, r.3 + 6), VALUE_FOCUS);
            }
        }
    }
    /// The System header: which Phoenix build runs, for tester reports.
    pub(super) fn phoenix_version(&self) -> String {
        let version = env!("CARGO_PKG_VERSION").trim_end_matches(".0");
        match self.device.as_ref().and_then(|d| d.installed_revision()) {
            Some(rev) => format!("Phoenix {version} · {rev} · engine 3.4.4"),
            None => format!("Phoenix {version} · engine 3.4.4"),
        }
    }
    fn system_field_rect(&self, field: Field) -> Rect {
        match field {
            Field::Appearance => Rect(36, 88, 340, 26),
            Field::Brightness => Rect(36, 130, 340, 52),
            Field::Disk => Rect(420, 396, 70, 18),
            Field::Firmware => Rect(496, 396, 80, 18),
            Field::Reset => Rect(582, 396, 70, 18),
            Field::Shutdown => Rect(668, 396, 98, 18),
            Field::Setting(i) => {
                let id = self.catalog[i].id.as_str();
                if let Some(n) = [
                    "pickup",
                    "direct_shift",
                    "adsr_mode",
                    "menu_slider",
                    "invert",
                ]
                .iter()
                .position(|s| *s == id)
                {
                    Rect(36, 244 + n as i32 * 32, 340, 25)
                } else if let Some(n) = ["mpe", "bend", "cc_cv", "cc_vis", "precision"]
                    .iter()
                    .position(|s| *s == id)
                {
                    Rect(424, 86 + n as i32 * 30, 340, 24)
                } else {
                    let n = ["stop_grains", "dsp", "samba", "leds"]
                        .iter()
                        .position(|s| *s == id)
                        .unwrap_or(0);
                    Rect(424, 288 + n as i32 * 26, 340, 24)
                }
            }
            _ => Rect(0, 0, 0, 0),
        }
    }
    /// A System row on the shared field row : label and value,
    /// a grabbed choice's dots, a grabbed number's range and restore tick.

    // ----- sheets and confirmations -----

    /// The root's sheets beside the focused row, and confirmations in their
    /// place; over the main screen a confirmation is centered.
    pub(super) fn draw_perf_layers(&mut self, p: &mut Painter) {
        let (x, row_y) = self.perf_layer_anchor();
        for layer in &self.perf.layers {
            match layer {
                Layer::Sheet(s) => {
                    let lines: Vec<SheetLine> = s
                        .items
                        .iter()
                        .map(|i| SheetLine {
                            label: &i.label,
                            keycap: i.keycap,
                            destructive: i.destructive,
                        })
                        .collect();
                    components::draw_sheet(p, x, &s.title, &lines, s.focus, row_y);
                }
                Layer::Ask(a) => components::draw_question(
                    p,
                    x,
                    &a.lines,
                    &a.loss,
                    &a.verb_label,
                    a.keycap,
                    a.on_verb,
                ),
            }
        }
    }
    /// Where sheets open: beside the focused row or cell, never over it.
    fn perf_layer_anchor(&self) -> (i32, i32) {
        if self.tab != 4 {
            return (234, 150);
        }
        match self.perf.page {
            PERFORMANCES => (452, self.perf.slots.focus_y()),
            FILES => (452, self.perf.files.list.focus_y()),
            PRESETS => {
                let r = cell_rect(self.perf.cell);
                (if r.0 < 400 { 452 } else { 16 }, r.1)
            }
            PARTS => (452, 100 + self.perf.part_row.saturating_sub(1) as i32 * 80),
            _ => (234, 150),
        }
    }
}

/// The cell of preset `cell` in the 4x8 grid laid out like the panel's bank
/// and preset buttons .
pub(super) fn cell_rect(cell: usize) -> Rect {
    let (bank, preset) = ((cell / 8) as i32, (cell % 8) as i32);
    Rect(48 + preset * 92, 52 + bank * 91, 86, 84)
}

/// A name on up to two lines at word boundaries, cut at the end.
fn name_lines(p: &Painter, name: &str, width: i32) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    for word in name.split_whitespace() {
        let joined = lines.last().map(|line| format!("{line} {word}"));
        match joined {
            Some(joined)
                if lines.len() == 2 || p.width_in(Face::Condensed, &joined, 20) <= width as f32 =>
            {
                *lines.last_mut().unwrap() = joined;
            }
            _ => lines.push(word.into()),
        }
    }
    lines
}

// The same bottom-up native stencil projection used by the device and the
// bounded drawing fixture. It owns no readback or parameter state.
fn native_mini_span(r: Rect, columns: &[(f32, f32)], x: i32) -> Option<(i32, i32)> {
    let n = columns.len();
    let a = x as usize * n / r.2 as usize;
    let b = ((x as usize + 1) * n / r.2 as usize).max(a + 1).min(n);
    let (lo, hi) = columns[a..b]
        .iter()
        .filter(|(lo, hi)| lo.is_finite() && hi.is_finite())
        .fold((f32::NAN, f32::NAN), |(lo, hi), (a, b)| {
            (lo.min(a.min(*b)), hi.max(a.max(*b)))
        });
    if !lo.is_finite() {
        return None;
    }
    let center = r.1 + r.3 / 2;
    let half = r.3 as f32 / 2.;
    let top = (center as f32 - (hi - 0.5) * 2. * half).round() as i32;
    let bottom = (center as f32 - (lo - 0.5) * 2. * half).round() as i32;
    Some((top.min(bottom), top.max(bottom)))
}
fn native_mini_wave(p: &mut Painter, r: Rect, columns: &[(f32, f32)], loaded: bool, tone: Color) {
    if !loaded || columns.is_empty() {
        p.rect(Rect(r.0, r.1 + r.3 / 2, r.2, 1), INK3);
        return;
    }
    for x in 0..r.2 {
        if let Some((top, bottom)) = native_mini_span(r, columns, x) {
            p.rect(Rect(r.0 + x, top, 1, bottom - top + 1), tone);
        }
    }
}
/// Exact rendered-column identity, including same-frame-count stencil updates.
/// No float formatting/hash, and no retained copy of native sample data.
fn native_mini_wave_version(
    r: Rect,
    columns: &[(f32, f32)],
    loaded: bool,
    card: Rect,
) -> Option<String> {
    if !loaded || columns.is_empty() {
        return Some("empty".into());
    }
    let mut key = String::with_capacity(r.2 as usize * 4);
    for x in 0..r.2 {
        if let Some((top, bottom)) = native_mini_span(r, columns, x) {
            // Unusual out-of-card stencils keep the original uncached path.
            if top < card.1 || bottom >= card.1 + card.3 {
                return None;
            }
            key.push(char::from_u32(top as u32 + 1)?);
            key.push(char::from_u32(bottom as u32 + 1)?);
        } else {
            key.push('\0');
            key.push('\0');
        }
    }
    Some(key)
}

#[cfg(test)]
mod parts_probe {
    use super::*;
    use std::cell::{Cell, RefCell};
    thread_local! {
        static ACTIVE:Cell<bool>=const{Cell::new(false)};
        static COSTS:RefCell<[f64;5]>=const{RefCell::new([0.;5])};
        static WAVES:RefCell<Option<Vec<Vec<(f32,f32)>>>>=const{RefCell::new(None)};
    }
    fn equivalent(app: &mut App, p: &mut Painter, reference: &mut Painter, label: &str) {
        app.render(p);
        let hits = format!(
            "{:?}",
            app.hits
                .iter()
                .map(|h| (h.r, format!("{:?}", h.a)))
                .collect::<Vec<_>>()
        );
        reference.bypass_aa_cache = true;
        app.render(reference);
        assert_eq!(
            p.pixels, reference.pixels,
            "Parts cached/uncached RGBA: {label}"
        );
        assert_eq!(
            hits,
            format!(
                "{:?}",
                app.hits
                    .iter()
                    .map(|h| (h.r, format!("{:?}", h.a)))
                    .collect::<Vec<_>>()
            ),
            "Parts hits: {label}"
        );
    }
    fn panel(app: &mut App, p: &mut Painter, action: u8, value: u8) {
        app.dispatch_panel_events(
            p,
            vec![crate::device::native::PanelEvent {
                action,
                value,
                text: None,
            }],
        );
    }
    pub(super) struct Scope {
        kind: usize,
        start: f64,
    }
    impl Drop for Scope {
        fn drop(&mut self) {
            COSTS.with(|c| {
                c.borrow_mut()[self.kind] += crate::draw::tests::cpu_seconds() - self.start
            });
        }
    }
    pub(super) fn measure(kind: usize) -> Option<Scope> {
        ACTIVE.with(|a| a.get()).then(|| Scope {
            kind,
            start: crate::draw::tests::cpu_seconds(),
        })
    }
    pub(super) fn fixture_wave(p: &mut Painter, r: Rect, slot: usize, tone: Color) -> bool {
        WAVES.with(|w| {
            let w = w.borrow();
            let Some(columns) = w.as_ref().and_then(|w| w.get(slot)) else {
                return false;
            };
            native_mini_wave(p, r, columns, !columns.is_empty(), tone);
            true
        })
    }
    pub(super) fn wave_version(r: Rect, slot: usize, card: Rect) -> Option<Option<String>> {
        WAVES.with(|w| {
            w.borrow()
                .as_ref()
                .and_then(|w| w.get(slot))
                .map(|w| native_mini_wave_version(r, w, !w.is_empty(), card))
        })
    }
    fn waves() -> Vec<Vec<(f32, f32)>> {
        (0..4)
            .map(|part| {
                (0..544)
                    .map(|x| {
                        let t = x as f32 / 543.;
                        let envelope = match part {
                            0 => (std::f32::consts::PI * t).sin().abs(),
                            1 => (-(t * 16.).fract() * 8.).exp(),
                            2 => 0.8,
                            _ => 0.6 + 0.4 * (t * 17.).sin().abs(),
                        };
                        let a = (0.08 + 0.36 * (t * 119. + part as f32).sin().abs()) * envelope;
                        (0.5 - a, 0.5 + a * (0.6 + 0.4 * (t * 47.).cos().abs()))
                    })
                    .collect()
            })
            .collect()
    }
    #[test]
    fn native_format_parts_drawing_profile() {
        let mut app = App::new();
        assert!(app.device.is_none());
        assert!(app.motion_ui.preview.is_none());
        app.panel_mode = true;
        app.demo_clock = Some(0.);
        app.appearance.theme = Theme::Dark;
        app.appearance.brightness = 100;
        app.parts = [0, 1, 2, 3];
        app.enabled = [true, false, false, false];
        app.volumes = [100.; 4];
        for (i, name) in [
            "Spatial Strings",
            "Digital Chimes",
            "Quantum Collapse",
            "Panic Percussion",
        ]
        .iter()
        .enumerate()
        {
            app.patches[i].name = (*name).into();
            app.patches[i].sample = format!("{name}.wav");
            let index = app.setting_index(&format!("midi{}", i + 1));
            app.set(index, 1.);
        }
        let stencils = waves();
        app.fixture_strip_columns = Some(components::strip_columns(
            &stencils[0],
            super::super::status::STRIP.2 as usize,
        ));
        WAVES.with(|w| *w.borrow_mut() = Some(stencils));
        app.action(Action::OpenMenu(4, PARTS));
        let mut p = Painter::new().unwrap();
        for frame in 0..5 {
            app.demo_clock = Some(frame as f32 / 60.);
            let start = crate::draw::tests::cpu_seconds();
            app.render(&mut p);
            eprintln!("[parts-fixture] frame={frame} cpu_ms={:.3}; full App/Painter,1On3Off,4distinct544column native-format fixtures,noDevice/Engine/SDL/audio,notdisplayFPS",(crate::draw::tests::cpu_seconds()-start)*1000.);
        }
        p.profile = Some(crate::draw::tests::Profile::new());
        ACTIVE.with(|a| a.set(true));
        app.render(&mut p);
        ACTIVE.with(|a| a.set(false));
        COSTS.with(|c|{let c=c.borrow();eprintln!("[parts-stages] headers_ms={:.3} waves_ms={:.3} faders_ms={:.3} dim_ms={:.3} focus_ms={:.3}; separate coarse-profile frame",c[0]*1000.,c[1]*1000.,c[2]*1000.,c[3]*1000.,c[4]*1000.);});
        eprintln!(
            "[parts-painter-profile] {}",
            p.profile.take().unwrap().report()
        );
        assert_eq!(app.perf.page, PARTS);
        assert_eq!(app.parts, [0, 1, 2, 3]);
        assert_eq!(app.enabled, [true, false, false, false]);
        let mut reference = Painter::new().unwrap();
        equivalent(&mut app, &mut p, &mut reference, "warm entry");
        panel(&mut app, &mut p, 5, 1);
        app.render(&mut p);
        assert!(
            p.repaint_regions()
                .iter()
                .all(|r| r.intersection(Rect(212, 128, 572, 256)).2 == 0
                    || r.intersection(Rect(212, 128, 572, 256)).3 == 0),
            "focus damaged unrelated card interiors"
        );
        panel(&mut app, &mut p, 7, 0);
        panel(&mut app, &mut p, 7, 0);
        assert_eq!(app.perf.grab.unwrap().field, Field::PartLevel(0));
        let original = app.volumes[0];
        for frame in 0..5 {
            panel(&mut app, &mut p, 5, 255);
            let start = crate::draw::tests::cpu_seconds();
            app.render(&mut p);
            eprintln!("[parts-volume-edit] frame={frame} cpu_ms={:.3}; one changed card,fixture timing,notdisplayFPS",(crate::draw::tests::cpu_seconds()-start)*1000.);
            assert!(
                p.repaint_regions()
                    .iter()
                    .all(|r| r.intersection(Rect(212, 128, 572, 256)).2 == 0
                        || r.intersection(Rect(212, 128, 572, 256)).3 == 0),
                "volume edit rasterized unrelated card interiors"
            );
            equivalent(
                &mut app,
                &mut p,
                &mut reference,
                "continuous grabbed volume",
            );
        }
        panel(&mut app, &mut p, 14, 0);
        assert_eq!(app.volumes[0], original, "Escape restores live volume edit");
        equivalent(&mut app, &mut p, &mut reference, "restored volume");
        panel(&mut app, &mut p, 7, 0);
        panel(&mut app, &mut p, 5, 255);
        let kept = app.volumes[0];
        panel(&mut app, &mut p, 7, 0);
        assert!(app.perf.grab.is_none());
        assert_eq!(app.volumes[0], kept);
        equivalent(&mut app, &mut p, &mut reference, "kept volume");
        panel(&mut app, &mut p, 14, 0);
        panel(&mut app, &mut p, 5, 1);
        equivalent(&mut app, &mut p, &mut reference, "next off card focus");
        app.action(Action::PartEnable(1));
        equivalent(&mut app, &mut p, &mut reference, "Off to On");
        app.action(Action::Part(1));
        equivalent(&mut app, &mut p, &mut reference, "selected part circle");
        let midi = app.setting_index("midi2");
        app.set(midi, 8.);
        equivalent(&mut app, &mut p, &mut reference, "MIDI channel");
        app.patches[1].name = "Renamed captured preset".into();
        app.patches[1].sample = "Replacement waveform.wav".into();
        equivalent(&mut app, &mut p, &mut reference, "names");
        // The stencil changes without changing its length or loaded state.
        WAVES.with(|w| {
            let mut w = w.borrow_mut();
            w.as_mut().unwrap()[1].fill((0.4, 0.6));
        });
        equivalent(
            &mut app,
            &mut p,
            &mut reference,
            "same frame count new native stencil",
        );
        let mode = app.setting_index("adsr_mode");
        app.set(mode, 2.);
        equivalent(&mut app, &mut p, &mut reference, "part volume mode");
        app.assignment_context();
        for raw in [900, 700, 6, 300] {
            app.assignment_input().pot(2, 2, raw);
            app.poll_assignment();
            equivalent(
                &mut app,
                &mut p,
                &mut reference,
                "physical slider pickup marker and takeover",
            );
        }
        assert_ne!(
            app.volumes[0], kept,
            "physical slider movement takes over after crossing"
        );
        for (theme, brightness) in [(Theme::Dark, 50), (Theme::White, 100), (Theme::Dark, 100)] {
            app.appearance.theme = theme;
            app.appearance.brightness = brightness;
            equivalent(&mut app, &mut p, &mut reference, "theme/brightness");
        }
        app.action(Action::Nav(0));
        app.action(Action::OpenMenu(4, PARTS));
        equivalent(&mut app, &mut p, &mut reference, "leave/return");
        eprintln!("[parts-contracts] exact cached/uncached RGBA/hits,per-card invalidation,focus,inside,live volume keep/restore,OnOff,selected part,channel,names,same-count native stencil,pickup,theme/brightness,leave/return passed");
        WAVES.with(|w| *w.borrow_mut() = None);
    }
}
