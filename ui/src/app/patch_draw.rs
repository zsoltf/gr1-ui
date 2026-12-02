//! Draws the panel interface from shared components.
use super::components::FieldState;
use super::patch_root::*;
use super::*;

fn note_name(value: f32) -> String {
    if value < 0. {
        "None".into()
    } else {
        App::note(value.round() as usize)
    }
}

/// A number with a true minus sign.
fn signed(value: f32, decimals: usize) -> String {
    let text = format!("{:.*}", decimals, value.abs());
    if value < 0. && text.trim_start_matches(['0', '.']) != "" {
        format!("\u{2212}{text}")
    } else {
        text
    }
}

impl App {
    pub(super) fn dial_unit(&self, index: usize) -> &'static str {
        match self.catalog[index].kind {
            Kind::Number { unit: "MIDI", .. } => "",
            Kind::Number { unit, .. } => unit,
            _ => "",
        }
    }
    /// A setting's value as its page shows it.
    pub(super) fn field_text(&self, index: usize, value: f32) -> String {
        let s = &self.catalog[index];
        if s.id == "post_noise_tone" {
            let hz = crate::post_fx::frequency_hz(value);
            return if hz >= 1000. {
                format!("{:.2}k", hz / 1000.)
            } else {
                format!("{hz:.0}Hz")
            };
        }
        if s.id.ends_with("_curve") && s.id.starts_with("post_streams_") {
            if value == 0. {
                return "Lin".into();
            }
            if value == 100. {
                return "Exp".into();
            }
        }

        if s.id.starts_with("post_band") && s.id.ends_with("_frequency") {
            let hz = crate::post_fx::frequency_hz(value);
            return if hz >= 1000. {
                format!("{:.2}k", hz / 1000.)
            } else {
                format!("{hz:.0}Hz")
            };
        }
        if s.id.starts_with("motion_route_") && s.id.ends_with("_amount") {
            let row =
                s.id.strip_prefix("motion_route_")
                    .and_then(|s| s.split('_').next())
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap();
            return format!(
                "{value:+.0}{}",
                if self.shared.motion.routes[row].target == 0 {
                    " st"
                } else {
                    "%"
                }
            );
        }
        match (&s.kind, s.id.as_str()) {
            (Kind::Toggle, "cubic") => if value > 0. { "Cubic" } else { "Linear" }.into(),
            (Kind::Choice(_), "matrix_mode") => {
                if value > 0. { "Matrix" } else { "One-to-one" }.into()
            }
            (Kind::Number { unit: "MIDI", .. }, _) => note_name(value),
            (Kind::Number { .. }, id) if id.starts_with("rings_") => format!("{value:.0}"),
            (_, id) if id.ends_with("_mul") => format!("\u{d7}{value:.0}"),
            (_, id) if id.ends_with("_div") => format!("\u{f7}{value:.0}"),
            (Kind::Number { .. }, "cutoff") if value >= 1000. => {
                format!("{:.2} kHz", value / 1000.)
            }
            (Kind::Number { step, unit, .. }, _) => {
                let decimals = if *step < 1. { 2 } else { 0 };
                let number = signed(value, decimals);
                if unit.is_empty() {
                    number
                } else if *unit == "%" {
                    format!("{number}%")
                } else {
                    format!("{number} {unit}")
                }
            }
            _ => Self::val_text(s, value),
        }
    }

    /// A target's value as a fraction of its range, for the grab's bar.
    pub(super) fn range_fraction(&self, target: LiveTarget, value: f32) -> f32 {
        let (min, max, _) = self.target_range(target);
        if max <= min {
            0.
        } else if min > 0. && max / min >= 999. {
            (value / min).ln() / (max / min).ln()
        } else {
            (value - min) / (max - min)
        }
    }

    pub(super) fn item_state(&self, item: Item) -> FieldState {
        let (active, grabbed) = self.patch_ui.drawn;
        if grabbed == Some(item) {
            FieldState::Grabbed
        } else if !self.patch_ui.on_strip && active == Some(item) {
            FieldState::Focused
        } else {
            FieldState::Normal
        }
    }

    /// The Patch root: page strip, the page, the status bar with the strip.
    pub(super) fn draw_patch_root(&mut self, p: &mut Painter) {
        // Focus and grab, resolved once for this frame's fields.
        self.patch_ui.drawn = (Some(self.patch_active()), self.patch_grabbed());
        let page = self.patch_ui.page;
        if self.patch_ui.module_nav {
            self.draw_module_bar(p);
        } else {
            let start = super::components::header_root(p, "Patch", false);
            self.hits.push(Hit {
                r: Rect(0, 0, 82, 44),
                a: Action::PatchDirectory,
            });
            p.rect(Rect(0, 44, 800, 1), RULE);
            let names = super::patch_menu::TOP_NAMES;
            let (size, widths) = [super::components::TAB_SIZE, 13]
                .into_iter()
                .map(|size| {
                    let widths: Vec<i32> = names
                        .iter()
                        .map(|name| p.width_in(Face::Condensed, name, size).ceil() as i32)
                        .collect();
                    (size, widths)
                })
                .find(|(_, w)| start + w.iter().sum::<i32>() + 12 * w.len() as i32 <= 790)
                .unwrap_or_else(|| {
                    let w = names
                        .iter()
                        .map(|name| p.width_in(Face::Condensed, name, 13).ceil() as i32)
                        .collect();
                    (13, w)
                });
            let gap = super::components::tab_gap(start, &widths);
            let mut x = start;
            for (index, name) in names.iter().enumerate() {
                let destination = super::patch_menu::TOP_PAGES[index];
                let selected = destination == super::patch_menu::top_page(page);
                let width = widths[index];
                super::components::header_tab(
                    p,
                    x,
                    size,
                    name,
                    width,
                    if selected {
                        super::components::TabState::Current
                    } else {
                        super::components::TabState::Other
                    },
                    selected && self.patch_ui.on_strip,
                );
                self.hits.push(Hit {
                    r: Rect(x - gap / 2, 0, width + gap, 44),
                    a: Action::PatchPage(destination),
                });
                x += width + gap;
            }
        }
        if page == MACROS {
            self.draw_macros(p);
        } else {
            match page {
                RESONATOR => {
                    self.draw_motion(p);
                }
                FILTERS => self.draw_filters(p),
                AUDIO_MATRIX => self.draw_audio_matrix(p),
                PLAY => self.draw_play(p),
                TIMING => self.draw_timing(p),
                SHAPE => self.draw_shape(p),
                FX => self.draw_fx(p),
                VOICES => self.draw_voices(p),
                KEYS => self.draw_keys(p),
                MATRIX => self.draw_matrix(p),
                _ => self.draw_lfo(p, page - LFO1),
            }
        }
        let grabbed = self.patch_ui.drawn.1.is_some();
        self.menu_status_bar(p, grabbed);
        if page == RESONATOR || (page == FILTERS && self.motion_ui.armed.is_some()) {
            // Temporary patch feedback covers only part of the waveform strip;
            // module jacks/cables and the sample name remain visible.
            self.draw_rack_readout(p);
        }
        // Focus here is by identity, not by drawn hits: one pass is enough.
        self.navigation_dirty = false;
        self.rendered_context = self.focus_context();
    }

    fn draw_play(&mut self, p: &mut Painter) {
        self.rack_play(p);
    }

    fn draw_timing(&mut self, p: &mut Painter) {
        self.rack_timing(p);
    }

    fn draw_shape(&mut self, p: &mut Painter) {
        self.rack_shape(p);
    }

    fn draw_fx(&mut self, p: &mut Painter) {
        self.rack_fx(p);
    }

    fn draw_voices(&mut self, p: &mut Painter) {
        self.rack_voices(p);
    }

    /// One voice's pitch or level cell.

    fn draw_keys(&mut self, p: &mut Painter) {
        self.rack_keys(p);
    }

    fn draw_matrix(&mut self, p: &mut Painter) {
        self.rack_matrix(p);
    }

    /// A matrix cell: the signed percent and a bar from the centre, right
    /// for positive and left for negative; zero shows a dot.

    fn draw_lfo(&mut self, p: &mut Painter, lfo: usize) {
        self.rack_lfo(p, lfo);
    }
}
