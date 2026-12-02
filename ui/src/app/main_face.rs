//! Main's compact live sources and footer. All values use existing owners.
use super::performance::signed_percent;
use super::*;
pub(super) const CURVE: Color = crate::draw::MAIN_CURVE;
/// Footer grid: three equal module cells (start, width) between identity and
/// the part chips; chips anchor the bottom-right corner with DSP below them
/// and flags ending just left of DSP. Module names and live LEDs share a row.
const FOOTER: ((i32, i32), i32, i32, i32) = ((256, 128), 692, 728, 716);
fn footer_grid() -> ((i32, i32), i32, i32, i32) {
    FOOTER
}
#[derive(Default)]
pub(super) struct Ui {
    /// The footer module selected by Select on Main; Select switches it.
    pub quick_focus: Option<super::patch_menu::Plug>,
    pub resonate: super::resonate_perform::Ui,
    waves: [Option<Wave>; 4],
}
struct Wave {
    slot: usize,
    bounds: Rect,
    single: bool,
    generation: u64,
    frames: i32,
    sample: String,
    picture: std::rc::Rc<ColumnPicture>,
    notice: Option<&'static str>,
    #[cfg(test)]
    fixture: Option<Vec<(f32, f32)>>,
}

impl App {
    pub(super) fn main_quick_allowed(&self) -> bool {
        self.tab == 0
            && self.panel_mode
            && self.live.is_none()
            && self.modal.is_none()
            && !self.overlay_active()
            && !self.nes_active()
            && self.get("sampling") == 0.
            && self.recording.is_none()
            && !self.assignment_input().held()
    }
    pub(super) fn main_quick_context(&mut self) {
        if !self.main_quick_allowed()
            || self
                .main_face
                .quick_focus
                .is_some_and(|q| !self.plugins().contains(&q))
        {
            self.main_face.quick_focus = None;
        }
        self.assignment_input()
            .status_focus(self.main_face.quick_focus.is_some());
    }
    /// Select on Main selects the footer's first module; Select again
    /// switches the selected one on or off; the encoder moves along the
    /// footer and Escape lets go.
    pub(super) fn main_quick_select(&mut self) -> bool {
        if !self.main_quick_allowed() {
            return false;
        }
        if let Some(plug) = self.main_face.quick_focus {
            self.toggle_module(plug, &plug.nodes(), &plug.name());
        } else if let Some(first) = self.plugins().first() {
            self.main_face.quick_focus = Some(*first);
        } else {
            return false;
        }
        self.main_quick_context();
        true
    }
    pub(super) fn main_quick_turn(&mut self, delta: i32) -> bool {
        let Some(focus) = self.main_face.quick_focus else {
            return false;
        };
        let shown = self.plugins();
        let at = shown.iter().position(|f| *f == focus).unwrap_or(0) as i32;
        self.main_face.quick_focus = shown
            .get((at + delta).clamp(0, shown.len() as i32 - 1).max(0) as usize)
            .copied();
        true
    }
    pub(super) fn main_wave_picture(
        &mut self,
        p: &Painter,
        part: usize,
        bounds: Rect,
        single: bool,
    ) -> (std::rc::Rc<ColumnPicture>, Option<&'static str>) {
        let slot = self
            .device
            .as_ref()
            .map_or(self.parts[part], |d| d.display.slots[part]);
        let generation = self.device.as_ref().map_or(0, |d| d.display.generation);
        let frames = self
            .device
            .as_ref()
            .map_or(0, |d| d.display.waves[slot].frames);
        #[cfg(test)]
        let generation = self.fixture_wave_generation.unwrap_or(generation);
        let recording = self.recording == Some(slot);
        let sample = &self.patches[slot].sample;
        #[cfg(test)]
        let fixture = self.fixture_waves.as_ref().and_then(|v| v.get(slot));
        #[cfg(test)]
        let bypass = p.bypass_aa_cache || p.reference_aa;
        #[cfg(not(test))]
        let bypass = {
            let _ = p;
            false
        };
        if let Some(old) = self.main_face.waves[part].as_ref().filter(|w| {
            !bypass
                && !recording
                && w.slot == slot
                && w.bounds == bounds
                && w.single == single
                && w.generation == generation
                && w.frames == frames
                && w.sample == *sample
        }) {
            #[cfg(test)]
            let same = old.fixture.as_ref() == fixture;
            #[cfg(not(test))]
            let same = true;
            if same {
                return (old.picture.clone(), old.notice);
            }
        }
        let scale = if single { 0.44 } else { 0.36 };
        let (picture, notice) = if let Some(d) = &self.device {
            let wave = &d.display.waves[slot];
            let notice = if wave.frames <= 0 {
                Some("No sample loaded. Press Load to choose one")
            } else if wave
                .columns
                .iter()
                .any(|(a, b)| !a.is_finite() || !b.is_finite())
            {
                Some("Waveform data unavailable")
            } else {
                None
            };
            (ColumnPicture::new(bounds, &wave.columns, scale), notice)
        } else if sample.is_empty() {
            (
                ColumnPicture::new(bounds, &[], scale),
                Some("No sample loaded. Press Load to choose one"),
            )
        } else {
            #[cfg(test)]
            let samples = fixture.cloned();
            #[cfg(not(test))]
            let samples: Option<Vec<(f32, f32)>> = None;
            let samples = samples.unwrap_or_else(|| {
                (0..bounds.2)
                    .map(|n| {
                        let amp =
                            Self::sample_amplitude(sample, (n as f32 + 0.5) / bounds.2 as f32);
                        (0.5 - amp * 0.5, 0.5 + amp * 0.5)
                    })
                    .collect()
            });
            (ColumnPicture::new(bounds, &samples, scale), None)
        };
        if !bypass {
            self.main_face.waves[part] = Some(Wave {
                slot,
                bounds,
                single,
                generation,
                frames,
                sample: sample.clone(),
                picture: picture.clone(),
                notice,
                #[cfg(test)]
                fixture: fixture.cloned(),
            });
        }
        (picture, notice)
    }
    fn main_source_readout(&mut self, p: &mut Painter, touched: Option<LiveTarget>) -> bool {
        if let Some((name, value, pickup)) = self.pickup_readout() {
            p.fit_in(Face::Condensed, 552, 337, 16, 240, &name, VALUE_FOCUS);
            pickup::draw_direction(p, pickup, Rect(552, 359, 30, 28));
            p.fit_in(Face::Bold, 590, 359, 24, 202, &value, VALUE_FOCUS);
        } else if self.toast_visible() {
            for (n, line) in components::wrap(p, &self.toast, 240)
                .iter()
                .take(2)
                .enumerate()
            {
                p.text_in(
                    Face::Condensed,
                    552,
                    337 + n as i32 * 23,
                    16,
                    line,
                    if self.toast_error { RED } else { INK },
                );
            }
        } else if let Some(target) = touched.filter(|t| {
            !(self.resonate_performance_active()
                && matches!(t, LiveTarget::Setting(i)
                    if crate::resonator::MOD_IDS.contains(&self.catalog[*i].id.as_str())))
        }) {
            let (name, value) = self.readout_text(target);
            let macro_target = (0..crate::macros::Target::COUNT)
                .map(crate::macros::Target)
                .find(|t| match target {
                    LiveTarget::Param(n, false) => t.0 == n,
                    LiveTarget::Setting(n) => t.id() == self.catalog[n].id,
                    _ => false,
                });
            let mut arcs = Vec::new();
            let mut effective = None;
            if let Some(t) = macro_target {
                let (lo, hi, _) = t.range();
                for m in 0..4 {
                    for route in self.patch().macros.0[m].routes {
                        if route.target == Some(t) && route.amount != 0. {
                            arcs.push((route.amount / (hi - lo), MACRO_COLORS[m], false));
                        }
                    }
                }
                if !arcs.is_empty() {
                    let live = (self.macro_base(t)
                        + self
                            .patch()
                            .macros
                            .offsets(self.macro_seconds(), self.parts[self.part])[t.0])
                        .clamp(lo, hi);
                    effective = Some(self.range_fraction(target, live));
                }
            }
            rack::knob(
                p,
                rack::Knob {
                    caption_width: 0.,
                    unit: "",
                    x: 568.,
                    y: 370.,
                    r: 15.,
                    base: self.readout_fraction(target),
                    live: effective,
                    zero: self.target_zero(target),
                    label: "",
                    value: "",
                    value_color: VALUE_FOCUS,
                    arcs,
                    focus: None,
                    legend: "",
                },
            );
            p.fit_in(Face::Bold, 592, 337, 18, 200, &name, INK);
            if self.readout_shape(target).is_some() {
                self.shape_readout(p, target, Rect(592, 359, 200, 28), 26);
            } else {
                p.fit_in(Face::Bold, 592, 359, 24, 200, &value, VALUE_FOCUS);
            }
        } else if let Some(plug) = self.main_face.quick_focus {
            let state = if self.plug_on(plug) { "On" } else { "Off" };
            p.fit_in(
                Face::Bold,
                552,
                337,
                18,
                240,
                &format!("{} · {state}", plug.name()),
                INK,
            );
            p.text_in(
                Face::Condensed,
                552,
                365,
                16,
                "Select On/Off  ·  Esc back",
                INK2,
            );
        } else {
            return false;
        }
        true
    }
    pub(super) fn main_sources(&mut self, p: &mut Painter, touched: Option<LiveTarget>) {
        let readout = self.main_source_readout(p, touched);
        p.rect(Rect(552, 334, 240, 1), RULE);
        for cv in 0..2 {
            if readout {
                continue;
            }
            self.hits.push(Hit {
                r: Rect(552, 336 + cv as i32 * 26, 240, 26),
                a: Action::Op(if cv == 0 { "cv1" } else { "cv2" }),
            });
            if !self.patch().routes[cv + 2].iter().any(|depth| *depth != 0.) {
                let y = 340 + cv as i32 * 26;
                p.text_in(Face::Condensed, 552, y, 13, &format!("CV {}", cv + 1), INK3);
                p.text_in(Face::Condensed, 592, y, 16, "No routes", INK3);
                continue;
            }
            let y = 340 + cv as i32 * 26;
            p.text_in(Face::Condensed, 552, y, 13, &format!("CV {}", cv + 1), INK2);
            let dest = self.patch().cv_destinations[cv];
            let others = self.patch().routes[cv + 2]
                .iter()
                .enumerate()
                .filter(|(d, value)| Some(*d) != dest && value.abs() > 0.001)
                .count();
            let hot = dest.is_some_and(|d| touched == Some(LiveTarget::Route(cv + 2, d)));
            let mut label = dest
                .map(|d| catalog::DESTINATION_SHORT[d].to_string())
                .unwrap_or_else(|| "Input".into());
            label = format!("Input · {label}");
            if others > 0 {
                label.push_str(&format!(" +{others}"));
            }
            p.fit_in(
                Face::Condensed,
                592,
                y,
                16,
                142,
                &label,
                if hot { AMBER } else { INK },
            );
            if let Some(dest) = dest {
                p.text_right(
                    Face::Condensed,
                    792,
                    y,
                    16,
                    &signed_percent(self.patch().routes[cv + 2][dest]),
                    if hot { AMBER } else { BLUE },
                );
            }
            let value = self
                .device
                .as_ref()
                .and_then(|d| d.display.modulation)
                .and_then(|v| v[cv + 2]);
            let rail = Rect(552, 358 + cv as i32 * 26, 240, 2);
            p.rect(rail, OUTLINE);
            if let Some(value) = value {
                components::draw_signed_fraction(
                    p,
                    rail,
                    (value.clamp(-1., 1.) + 1.) / 2.,
                    0.5,
                    BLUE,
                );
            }
        }
        for m in 0..4 {
            let x = 552 + m as i32 * 62;
            let color = MACRO_COLORS[m];
            let control = &self.patch().macros.0[m];
            p.text_in(Face::Condensed, x, 390, 13, &format!("M{}", m + 1), color);
            p.rect(Rect(x, 410, 52, 2), OUTLINE);
            let manual = x + (control.fraction(control.value) * 52.).round() as i32;
            if control.bipolar {
                p.rect(Rect(x + 26, 407, 1, 10), INK2);
            }
            p.rect(Rect(manual - 1, 406, 3, 10), INK);
            let live = x as f32 + control.fraction(self.macro_output(m)) * 52.;
            if (live - manual as f32).abs() > 0.5 {
                p.disc_aa(live, 411., 3.2, color);
            }
        }
    }
    /// The modules of the current routing, in the Modules bar's order: lit
    /// when on, quiet when off, and underlined while Patch shows one in the
    /// right-hand column. Names show when they all fit; otherwise glyphs.
    fn main_route_strip(&mut self, p: &mut Painter) {
        let plugs = self.plugins();
        if plugs.is_empty() {
            return;
        }
        let (x0, _) = footer_grid().0;
        let right = footer_grid().1 - 12;
        let names: Vec<String> = plugs.iter().map(|q| q.name()).collect();
        // Each column fits its glyph above and its name below; when they do
        // not all fit, the columns share the room and names shorten.
        let natural: Vec<i32> = names
            .iter()
            .map(|n| (p.width_in(Face::Condensed, n, 11).ceil() as i32).max(22) + 12)
            .collect();
        let fits = natural.iter().sum::<i32>() <= right - x0;
        let share = (right - x0) / plugs.len() as i32;
        let current = self
            .resonate_performance_active()
            .then_some(self.main_face.resonate.module)
            .flatten();
        let mut x = x0;
        for (n, plug) in plugs.iter().enumerate() {
            let width = if fits { natural[n] } else { share };
            let cx = x + width / 2;
            let on = self.plug_on(*plug);
            super::motion_draw::plug_glyph(
                p,
                cx as f32 - 10.,
                429.,
                *plug,
                if on { INK2 } else { MODULE_OFF },
            );
            p.fit_centered(
                Face::Condensed,
                cx,
                455,
                11,
                width - 4,
                &names[n],
                if self.main_face.quick_focus == Some(*plug) {
                    VALUE_FOCUS
                } else if current == Some(*plug) {
                    INK
                } else if on {
                    INK2
                } else {
                    INK3
                },
            );
            if current == Some(*plug) {
                p.rect(Rect(x + 4, 472, width - 8, 2), BLUE);
            }
            if self.main_face.quick_focus == Some(*plug) {
                rack::brackets(p, Rect(x + 1, 426, width - 2, 50), VALUE_FOCUS);
            }
            x += width;
        }
    }
    pub(super) fn main_status_bar(&mut self, p: &mut Painter, _touched: Option<LiveTarget>) {
        // Macro performance has Main's right column; the status bar stays.
        if !(self.toast_error && self.toast_visible())
            && !self.macro_performance_shown()
            && self.draw_fader_pickup(p)
        {
            return;
        }
        p.rect(Rect(0, 424, 800, 56), BACKGROUND);
        p.rect(Rect(0, 424, 800, 1), RULE);
        let dsp = self.get("dsp") != 0.;
        {
            let mut name = self.patch().name.clone();
            if let Some(side) = self.comparison_side() {
                name = format!("{side}: {name}");
            }
            let end = p.text_in(
                Face::Bold,
                16,
                424,
                20,
                &format!("{:02}", self.parts[self.part] + 1),
                BLUE,
            );
            let nx = 52.max(end + 10);
            let end = p.fit_in(
                Face::Regular,
                nx,
                424,
                20,
                footer_grid().0 .0
                    - 16
                    - nx
                    - if self.patch().dirty || self.performance_edited() {
                        12
                    } else {
                        0
                    },
                &name,
                INK,
            );
            if self.patch().dirty || self.performance_edited() {
                p.disc((end + 8) as f32, 439., 4., AMBER);
            }
            let length = format!("{:.2} s", self.get("sample_size"));
            let lw = p.width_in(Face::Condensed, &length, 16).ceil() as i32;
            let end = p.fit_in(
                Face::Condensed,
                16,
                461,
                16,
                footer_grid().0 .0 - 16 - 16 - lw - 12,
                &self.patch().sample,
                INK2,
            );
            p.text_in(Face::Condensed, end + 12, 461, 16, &length, INK3);
            if !self.panel_mode {
                self.hits.push(Hit {
                    r: Rect(0, 424, 250, 56),
                    a: Action::Name,
                });
            }
        }
        self.main_route_strip(p);
        let ((_, _), chips_x, dsp_x, flags_right) = footer_grid();
        if dsp {
            self.compact_dsp(p, dsp_x, 463);
        } else {
            self.dsp_display = Default::default();
        }
        let mut flags = Vec::new();
        if self.device.is_none() {
            flags.push("Demo");
        }
        if self.usb_mounted {
            flags.push("USB");
        }
        if self.shift {
            flags.push("Shift");
        }
        if self.copy_arm.is_some() {
            flags.push("Copy");
        }
        if self.recording.is_some() {
            flags.push("Rec");
        }
        let text = flags.join("  ");
        // Keep transient flags in their own gap; long combinations elide
        // rather than painting over Scatter's state and output LEDs.
        let flags_right = if dsp { flags_right } else { 792 };
        let flags_width =
            (p.width_in(Face::Condensed, &text, 13).ceil() as i32).min(flags_right - 646);
        p.fit_in(
            Face::Condensed,
            flags_right - flags_width,
            463,
            13,
            flags_width,
            &text,
            INK3,
        );
        for part in 0..4 {
            let x = chips_x + part as i32 * 26;
            let r = Rect(x, 430, 22, 22);
            let recording = self.recording == Some(self.parts[part]);
            let color = if recording {
                RED
            } else if self.part == part {
                BLUE
            } else if self.enabled[part] {
                INK2
            } else {
                INK3
            };
            if self.part == part {
                p.round_rect(r, 4, color);
            } else if self.enabled[part] {
                p.outline(r, 1, color);
            }
            rack::center(
                p,
                (x + 11) as f32,
                432.,
                13,
                &format!("{}", part + 1),
                if self.part == part { BACKGROUND } else { color },
            );
            self.hits.push(Hit {
                r,
                a: Action::Part(part),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn main_select_walks_the_footer_modules_and_switches_them() {
        use super::super::patch_menu::Plug;
        let mut p = super::super::panel_tests::Panel::new();
        play_all(&mut p.app);
        p.app.action(Action::Param(1));
        p.app.write_live(260.);
        p.events(&[(7, 0)]);
        assert!(
            p.app.live.is_none(),
            "Select finishes an existing Main live edit before quick entry"
        );
        assert!(p.app.main_face.quick_focus.is_none());
        let before = p.app.shared.clone();
        p.events(&[(7, 0)]);
        let strip = p.app.plugins();
        assert_eq!(p.app.main_face.quick_focus, strip.first().copied());
        assert_eq!(p.app.shared, before, "entry alone never toggles");
        // The encoder moves along every module of the routing, on or off.
        let breathe = strip.iter().position(|q| *q == Plug::Breathe).unwrap();
        for _ in 0..breathe {
            p.events(&[(5, 1)]);
        }
        assert_eq!(p.app.main_face.quick_focus, Some(Plug::Breathe));
        assert_eq!(p.app.get("post_streams_enabled"), 0.);
        p.events(&[(7, 0)]);
        assert_eq!(
            p.app.get("post_streams_enabled"),
            1.,
            "Select switches it on"
        );
        assert_eq!(p.app.main_face.quick_focus, Some(Plug::Breathe), "it stays");
        p.events(&[(7, 0)]);
        assert_eq!(p.app.get("post_streams_enabled"), 0.);
        // The device encoder reaches it through the status focus.
        p.app
            .assignment_input()
            .status_encoder
            .fetch_add(1, std::sync::atomic::Ordering::Release);
        p.app.poll_assignment();
        assert_eq!(p.app.main_face.quick_focus, strip.get(breathe + 1).copied());
        p.events(&[(14, 0)]);
        assert!(p.app.main_face.quick_focus.is_none());
        assert!(!p
            .app
            .assignment_input()
            .status_focus
            .load(std::sync::atomic::Ordering::Acquire));
        let sampling = p.app.setting_index("sampling");
        p.app.set(sampling, 1.);
        assert!(
            !p.app.main_quick_select(),
            "sampling Select remains the recording workflow"
        );
        p.app.set(sampling, 0.);
        p.app.assignment_key(Keycode::G, true, false, Mod::NOMOD);
        assert!(
            !p.app.main_quick_select(),
            "Perf retains its Select precedence"
        );
    }
    #[test]
    fn main_cv_unused_checks_every_destination_and_keeps_edit_hits() {
        let mut app = native_format_app();
        app.patch_mut().routes[2] = [0.; 11];
        app.patch_mut().cv_destinations[0] = Some(0);
        let mut p = Painter::new().unwrap();
        app.render(&mut p);
        app.touch.last = None;
        app.render(&mut p);
        let mut expected = Painter::new().unwrap();
        expected.theme = p.theme;
        expected.brightness = p.brightness;
        expected.clear();
        expected.text_in(Face::Condensed, 592, 340, 16, "No routes", INK3);
        assert_eq!(
            p.save(Rect(592, 340, 53, 17)),
            expected.save(Rect(592, 340, 53, 17))
        );
        assert!(app.hits.iter().any(|h| h.a == Action::Op("cv1")));
        app.patch_mut().routes[2][3] = 0.25; // selected destination remains zero
        app.render(&mut p);
        app.touch.last = None;
        app.render(&mut p);
        expected.clear();
        expected.text_in(Face::Condensed, 592, 340, 16, "Input", INK);
        assert_eq!(
            p.save(Rect(592, 340, 31, 17)),
            expected.save(Rect(592, 340, 31, 17)),
            "an unselected active route keeps the real Input row"
        );
    }

    #[test]
    fn main_dsp_presentation_holds_jitter_follows_steps_and_warns_immediately() {
        let mut ui = status::DspDisplay::default();
        assert_eq!(ui.dsp_readout(0.094, 0.), (9, INK3));
        for frame in 1..=300 {
            let raw = if frame % 2 == 0 { 0.094 } else { 0.096 };
            assert_eq!(
                ui.dsp_readout(raw, frame as f64 / 60.),
                (9, INK3),
                "9/10 boundary jitter stays quiet"
            );
        }
        let mut ui = status::DspDisplay::default();
        assert_eq!(ui.dsp_readout(0.1, 0.), (10, INK3));
        for frame in 1..60 {
            assert_eq!(
                ui.dsp_readout(0.2, frame as f64 / 60.).0,
                10,
                "ordinary number updates at most once per second"
            );
        }
        assert!(
            (19..=20).contains(&ui.dsp_readout(0.2, 1.).0),
            "short averaging follows a sustained step"
        );
        assert_eq!(ui.dsp_readout(0.2, 2.), (20, INK3));
        assert_eq!(
            ui.dsp_readout(0.81, 2.01),
            (81, AMBER),
            "warning bypasses normal presentation throttle"
        );
        assert_eq!(ui.dsp_readout(0.95, 2.02), (95, RED));
        assert_eq!(
            ui.dsp_readout(0.9, 2.03).1,
            AMBER,
            "original strict warning thresholds"
        );
    }

    #[test]
    fn main_dsp_number_width_does_not_move_prefix_or_flags() {
        let mut p = Painter::new().unwrap();
        let mut reference = None;
        for value in [9, 10, 99, 100] {
            p.clear();
            status::dsp_label(&mut p, 636, 463, value, INK3);
            p.text_in(Face::Condensed, 712, 463, 13, "USB Shift", INK3);
            let outside_number = [
                p.save(Rect(636, 463, 26, 17)),
                p.save(Rect(712, 463, 80, 17)),
            ];
            if let Some(reference) = &reference {
                assert_eq!(&outside_number, reference);
            } else {
                reference = Some(outside_number);
            }
        }
    }

    #[test]
    fn main_face_nonfocused_recording_progress_uses_the_recorded_samples_length() {
        let mut app = native_format_app();
        app.enabled = [true, true, false, true];
        app.part = 1;
        app.recording = Some(app.parts[3]);
        app.fixture_record_fraction = Some(0.55);
        app.appearance.theme = Theme::Dark;
        app.appearance.brightness = 100;
        let slot = app.parts[3];
        let mut p = Painter::new().unwrap();
        let mut expected = Painter::new().unwrap();
        let label = Rect(330, 292, 144, 20);
        for (length, text) in [
            (None, "Rec 4.4 / 8.0 s"),
            (Some(6.), "Rec 3.3 / 6.0 s"),
            (Some(0.), "Rec 0.0 / 0.0 s"),
        ] {
            app.patches[slot].values.remove("sample_size");
            if let Some(length) = length {
                app.patches[slot]
                    .values
                    .insert("sample_size".into(), length);
            }
            app.render(&mut p);
            expected.rect(label, BACKGROUND);
            expected.text_right(Face::Condensed, 474, 292, 16, text, RED);
            let red = RED.rgb(p.theme, p.brightness);
            let mask = |pixels: Vec<u8>| {
                pixels
                    .chunks_exact(4)
                    .map(|px| px[..3] == red)
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                mask(p.save(label)),
                mask(expected.save(label)),
                "nonfocused {text}"
            );
        }
    }
    /// Resonate on in the fixed chain; Drift and Scatter on, each
    /// modulating Resonate's Structure, so all three play.
    fn play_all(app: &mut App) {
        for id in [
            "rings_enabled",
            "motion_tides_enabled",
            "motion_marbles_enabled",
        ] {
            let i = app.setting_index(id);
            app.set(i, 1.);
        }
        let mut shared = app.shared.clone();
        shared.motion.set_depth(1, 0, 8.).unwrap();
        shared.motion.set_depth(1, 4, 5.).unwrap();
        app.write_shared(shared);
        assert_eq!(
            app.main_cycle_modules(),
            vec![
                super::super::patch_menu::Plug::Resonate(1),
                super::super::patch_menu::Plug::Drift,
                super::super::patch_menu::Plug::Scatter
            ]
        );
    }
    fn native_format_app() -> App {
        let mut app = App::new();
        app.panel_mode = true;
        app.demo_clock = Some(0.375);
        app.fixture_waves = Some(std::array::from_fn(|part| {
            (0..544)
                .map(|n| {
                    let v = ((n as f32 * 0.071 + part as f32).sin().abs() * 0.4).max(0.003);
                    (0.5 - v, 0.5 + v * 0.7)
                })
                .collect()
        }));
        app.fixture_part_grains = Some(std::array::from_fn(|part| {
            vec![(0.2 + part as f32 * 0.1, 0.4), (0.43, 0.72), (0.98, 0.25)]
        }));
        app.fixture_wave_generation = Some(7);
        app
    }
    #[test]
    #[ignore = "bounded standalone raster cost probe; no engine or audio"]
    fn all_part_grain_raster_cost_probe() {
        let wall = Instant::now();
        for voices in [1, 4, 11] {
            for all_parts in [false, true] {
                let mut app = native_format_app();
                app.enabled = [true; 4];
                let resonate = std::env::var("GR1_RASTER_RESONATE").as_deref() == Ok("1");
                if resonate {
                    app.assignment_context();
                    app.assignment_input()
                        .button(crate::panel::PATCH, true, false);
                    app.poll_assignment();
                    assert!(app.resonate_performance_active());
                }
                let mut p = Painter::new().unwrap();
                let mut cpu = vec![];
                let mut upload_max = 0;
                for frame in 0..24 {
                    app.demo_clock = Some(frame as f32 / 60.);
                    app.fixture_part_grains = Some(std::array::from_fn(|part| {
                        if !all_parts && part != app.part {
                            return vec![];
                        }
                        (0..voices * 128)
                            .map(|n| {
                                let x =
                                    (n as f32 / 128. + part as f32 * 0.17 + frame as f32 * 0.003)
                                        .fract();
                                let y = 0.12 + 0.76 * ((n * 17 % 127) as f32 / 126.);
                                (x, y)
                            })
                            .collect()
                    }));
                    let before = crate::draw::tests::cpu_seconds();
                    app.render(&mut p);
                    let elapsed = (crate::draw::tests::cpu_seconds() - before) * 1000.;
                    if frame >= 4 {
                        cpu.push(elapsed);
                    }
                    upload_max = upload_max.max(p.pending_uploads().bytes());
                    p.uploaded();
                    assert!(wall.elapsed().as_secs() < 90, "raster probe wall deadline");
                }
                cpu.sort_by(f64::total_cmp);
                eprintln!("[gr1-grain-raster] resonate={resonate} all_parts={all_parts} voices={voices} points={} frames={} cpu_ms_mean={:.3} cpu_ms_p95={:.3} cpu_ms_max={:.3} upload_max={upload_max}",
                    voices * 128 * if all_parts { 4 } else { 1 }, cpu.len(), cpu.iter().sum::<f64>() / cpu.len() as f64, cpu[cpu.len()*95/100], cpu[cpu.len()-1]);
            }
        }
        eprintln!("[gr1-grain-raster-complete] cases=6 audio_opened=false");
    }
    #[test]
    fn each_enabled_waveform_uses_its_own_grains_across_focus_and_playback_modes() {
        let mut app = native_format_app();
        let points: [(f32, f32); 4] = [(0.15, 0.2), (0.33, 0.35), (0.51, 0.5), (0.69, 0.65)];
        app.fixture_part_grains = Some(points.map(|point| vec![point]));
        let mut p = Painter::new().unwrap();
        for count in 1..=4 {
            app.enabled = std::array::from_fn(|part| part < count);
            for focus in 0..count {
                app.action(Action::Part(focus));
                app.render(&mut p);
                let height = (424 - 5 * (count as i32 - 1)) / count as i32;
                for (part, &(gx, gy)) in points.iter().enumerate().take(count) {
                    let y = part as i32 * (height + 5);
                    let h = if part + 1 == count { 424 - y } else { height };
                    let xx = (gx * 543.).round() as i32;
                    let yy = (y as f32 + h as f32 * 0.5
                        - (gy - 0.5) * h as f32 * if count == 1 { 0.88 } else { 0.72 })
                    .round() as i32;
                    let at = (yy * 800 + xx) as usize * 4;
                    assert_eq!(
                        &p.pixels[at..at + 3],
                        // One part draws quieter 4x4 pixel blocks at the peak.
                        &if count == 1 {
                            GRAIN_MID
                        } else if part == focus {
                            GRAIN
                        } else {
                            GRAIN_DIM_HI
                        }
                        .rgb(p.theme, p.brightness),
                        "part{part}, focus{focus}, rows{count}"
                    );
                }
            }
        }
        app.patches[app.parts[2]]
            .values
            .insert("sample_mode".into(), 1.);
        app.render(&mut p);
        let ink = GRAIN.rgb(p.theme, p.brightness);
        assert!(
            !p.save(Rect(0, 214, 544, 102))
                .chunks_exact(4)
                .any(|px| px[..3] == ink),
            "a non-granular part must not retain its old grain markers"
        );
        app.enabled[1] = false;
        app.action(Action::Part(1));
        app.render(&mut p);
        assert!(
            !p.save(Rect(0, 107, 544, 102))
                .chunks_exact(4)
                .any(|px| px[..3] == ink),
            "an Off focused row never borrows another part's markers"
        );
    }
    #[test]
    fn main_face_keeps_the_playing_row_when_an_off_part_is_focused() {
        let mut app = native_format_app();
        app.enabled = [true, false, false, false];
        app.part = 0;
        let mut p = Painter::new().unwrap();
        let mut q = Painter::new().unwrap();
        q.bypass_aa_cache = true;
        app.render(&mut p);
        let footer = app
            .hits
            .iter()
            .find(|h| h.r.1 >= 424 && h.a == Action::Part(1))
            .unwrap()
            .r;
        app.pointer(footer.0 + 2, footer.1 + 2, true);
        app.render(&mut p);
        assert_eq!(
            app.part, 1,
            "real footer handler focuses the Off part in demo state"
        );
        assert_eq!(app.main_rows(), [0, 1]);
        assert!(app
            .hits
            .iter()
            .any(|h| h.r == Rect(0, 0, 544, 209) && h.a == Action::Part(0)));
        assert!(app
            .hits
            .iter()
            .any(|h| h.r == Rect(0, 214, 544, 210) && h.a == Action::Param(0)));
        let wave = MAIN_WAVEFORM_DIM.rgb(p.theme, p.brightness);
        assert!(
            p.save(Rect(1, 30, 542, 150))
                .chunks_exact(4)
                .any(|px| px[..3] == wave),
            "playing part waveform stays visible above Off focus"
        );
        let grain = GRAIN_DIM_HI.rgb(p.theme, p.brightness);
        assert!(
            !p.save(Rect(0, 214, 544, 210))
                .chunks_exact(4)
                .any(|px| px[..3] == grain),
            "Off focus must not borrow the playing voice's grains"
        );
        assert!(
            p.save(Rect(0, 0, 544, 209))
                .chunks_exact(4)
                .any(|px| px[..3] == grain),
            "the enabled nonfocused part keeps its own real grain list"
        );
        app.render(&mut q);
        assert_eq!(
            p.pixels, q.pixels,
            "two rows match independent immediate stencil composition"
        );
        let position = app.patches[app.parts[1]].params[0];
        app.pointer(250, 50, true);
        assert_eq!(
            app.part, 0,
            "upper waveform hit returns focus to the playing row"
        );
        assert_eq!(
            app.patches[app.parts[1]].params[0], position,
            "row selection is not a single-row position drag"
        );
        app.render(&mut p);
        app.render(&mut q);
        assert_eq!(app.main_rows(), [0]);
        assert_eq!(
            p.pixels, q.pixels,
            "return rebuilds focused full-height geometry"
        );
        app.enabled = [true; 4];
        app.render(&mut p);
        app.render(&mut q);
        assert_eq!(app.main_rows(), [0, 1, 2, 3]);
        assert_eq!(p.pixels, q.pixels);
        app.enabled = [false; 4];
        app.action(Action::Part(1));
        app.render(&mut p);
        assert_eq!(app.main_rows(), [1]);
    }
    #[test]
    fn main_face_native_format_stacks_wrap_recording_and_cache_match_fresh_render() {
        for (theme, brightness) in [
            (Theme::Dark, 100),
            (Theme::Dark, 50),
            (Theme::White, 100),
            (Theme::White, 50),
        ] {
            let mut app = native_format_app();
            app.appearance.theme = theme;
            app.appearance.brightness = brightness;
            let mut p = Painter::new().unwrap();
            let mut q = Painter::new().unwrap();
            q.bypass_aa_cache = true;
            for count in 1..=4 {
                app.enabled = std::array::from_fn(|part| part < count);
                app.part = if count > 1 { 1 } else { 0 };
                for frame in 0..5 {
                    app.fixture_scan = Some([0.98, 0.02, 1., 0.]);
                    app.fixture_record_fraction = Some(0.55);
                    app.recording = (frame == 3).then_some(app.parts[count - 1]);
                    for part in 0..4 {
                        let slot = app.parts[part];
                        app.patches[slot].params[2] = 18.;
                        app.patches[slot].params[6] = if frame == 2 { 10. } else { 0. };
                        app.patches[slot].params[7] = if frame == 2 { 90. } else { 100. };
                    }
                    if frame == 4 {
                        app.fixture_waves.as_mut().unwrap()[0][100] = (0.1, 0.9);
                        app.fixture_wave_generation = Some(8);
                    }
                    for lfo in 0..2 {
                        app.patch_mut().lfo_destinations[lfo] = Some(1);
                        app.patch_mut().routes[lfo][1] = 0.22;
                        app.patch_mut().routes[lfo][3] = -0.08;
                        app.patch_mut().routes[lfo][7] = 0.15;
                    }
                    app.patch_mut().macros.0[0].bipolar = true;
                    app.patch_mut().macros.0[0].value = -35.;
                    app.patch_mut().macros.0[0].lfo.enabled = true;
                    app.patch_mut().macros.0[0].lfo.depth = 40.;
                    app.render(&mut p);
                    let hits = app
                        .hits
                        .iter()
                        .map(|h| (h.r, h.a.clone()))
                        .collect::<Vec<_>>();
                    app.render(&mut q);
                    if p.pixels != q.pixels {
                        p.png(Path::new("/tmp/gr1-ui-followup/main-native-actual.png"))
                            .unwrap();
                        q.png(Path::new("/tmp/gr1-ui-followup/main-native-reference.png"))
                            .unwrap();
                    }
                    assert!(
                        p.pixels == q.pixels,
                        "{theme:?}/{brightness} {count} parts frame{frame}"
                    );
                    assert_eq!(
                        hits,
                        app.hits
                            .iter()
                            .map(|h| (h.r, h.a.clone()))
                            .collect::<Vec<_>>(),
                        "cache must not hide input rectangles"
                    );
                    assert_eq!(app.main_rows().len(), count);
                    let height = (424 - 5 * (count as i32 - 1)) / count as i32;
                    for part in 0..count {
                        let y = part as i32 * (height + 5);
                        let h = if part + 1 == count { 424 - y } else { height };
                        let band = if part == app.part {
                            MAIN_SPRAY_BAND
                        } else {
                            MAIN_SPRAY_BAND_DIM
                        };
                        for yy in [y + 28, y + h - 12] {
                            let at = (yy * 800 + 500) as usize * 4;
                            assert_eq!(
                                &p.pixels[at..at + 3],
                                &band.rgb(theme, brightness),
                                "full-height wrap highlight part{part}"
                            );
                        }
                    }
                    if frame == 3 {
                        let height = (424 - 5 * (count as i32 - 1)) / count as i32;
                        let row_y = (count as i32 - 1) * (height + 5);
                        let head = ((row_y + height / 2) * 800 + 299) as usize * 4;
                        assert_eq!(
                            &p.pixels[head..head + 3],
                            &RED.rgb(theme, brightness),
                            "recording head on its actual row, including nonfocused part"
                        );
                    }
                    assert!(
                        p.retained_stats().2 < 900,
                        "no 544-per-row stencil command regeneration"
                    );
                }
            }
            app.enabled = [false; 4];
            app.recording = None;
            app.render(&mut p);
            let grain = GRAIN.rgb(theme, brightness);
            assert!(
                !p.pixels[..424 * 800 * 4]
                    .chunks_exact(4)
                    .any(|px| px[..3] == grain),
                "focused Off part must not display other voices' grains"
            );
        }
    }
    #[test]
    fn main_face_picture_invalidation_and_perf_column_keep_live_waveforms() {
        let mut app = native_format_app();
        let mut p = Painter::new().unwrap();
        let bounds = Rect(0, 0, 544, 424);
        let (first, _) = app.main_wave_picture(&p, 0, bounds, true);
        app.patch_mut().params[6] = 10.;
        let (same, _) = app.main_wave_picture(&p, 0, bounds, true);
        assert!(
            std::rc::Rc::ptr_eq(&first, &same),
            "live loop recolouring reuses stencil"
        );
        app.fixture_wave_generation = Some(8);
        let (next, _) = app.main_wave_picture(&p, 0, bounds, true);
        assert!(
            !std::rc::Rc::ptr_eq(&first, &next),
            "new native display generation invalidates geometry"
        );
        app.fixture_waves.as_mut().unwrap()[0][3] = (0.2, 0.8);
        let (changed, _) = app.main_wave_picture(&p, 0, bounds, true);
        assert!(!std::rc::Rc::ptr_eq(&next, &changed));
        app.enabled = [true; 4];
        app.fixture_scan = Some([0.4; 4]);
        app.render(&mut p);
        let before = p.save(Rect(0, 0, 544, 424));
        app.assignment_key(Keycode::G, true, false, Mod::NOMOD);
        app.render(&mut p);
        assert!(
            app.macro_performance_shown(),
            "actual Perf handler shows the macros in the right column"
        );
        assert_eq!(
            before,
            p.save(Rect(0, 0, 544, 424)),
            "Perf faders cannot cover any stacked waveform"
        );
        app.assignment_key(Keycode::Escape, true, false, Mod::NOMOD);
        app.render(&mut p);
        assert!(!app.macro_performance_shown());
        assert_eq!(app.main_rows(), vec![0, 1, 2, 3]);
    }
}
