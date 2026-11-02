//! Panel-first relative macros, on their own Patch tab.
use super::*;
use crate::macros::{Bank, Target, SHAPES};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum View {
    Overview,
    Routes(usize),
    Lfo(usize),
}
impl Default for View {
    fn default() -> Self {
        Self::Overview
    }
}
#[derive(Clone)]
pub(super) struct Grab {
    field: usize,
    original: Bank,
    pending: f32,
}
#[derive(Default)]
pub(super) struct Ui {
    pub assignment: super::macro_assign::Assignment,
    pub view: View,
    pub focus: usize,
    pub grab: Option<Grab>,
    context: Option<(usize, usize, usize)>,
    lfo_from_overview: bool,
}
impl App {
    /// Explicit disposable desktop fixture, never applied to a Device.
    pub(super) fn show_macro_preview(&mut self) {
        if self.device.is_some() {
            return;
        }
        let mut bank = Bank::default();
        for (m, (value, rate, shape, depth, routes)) in [
            (35., 0.17, 0, 30., [(1, 400.), (2, 35.)]),
            (60., 0.11, 1, 25., [(6, -5500.), (7, 20.)]),
            (25., 0.08, 2, 20., [(4, 0.8), (5, 40.)]),
            (50., 0.23, 0, 45., [(8, -7.), (3, -12.)]),
        ]
        .into_iter()
        .enumerate()
        {
            bank.0[m].value = value;
            bank.0[m].lfo = crate::macros::Lfo {
                enabled: true,
                rate,
                shape,
                depth,
                ..crate::macros::Lfo::default()
            };
            for (row, (target, amount)) in routes.into_iter().enumerate() {
                bank.0[m].routes[row] = crate::macros::Mapping {
                    target: Some(Target(target)),
                    amount,
                };
            }
        }
        self.patch_mut().macros = bank;
        self.open_patch_page(patch_root::MACROS, None);
        self.macros_ui.view = View::Overview;
        self.macros_ui.focus = 0;
        self.macro_context_check();
        self.seed_assignment_demo();
    }
    pub(super) fn macro_context_check(&mut self) {
        let context = (self.snapshot, self.part, self.parts[self.part]);
        if self.macros_ui.context != Some(context) {
            self.macros_ui.grab = None;
            self.macros_ui.context = Some(context);
        }
    }
    fn macro_count(&self) -> usize {
        match self.macros_ui.view {
            View::Overview => 12,
            View::Routes(_) => 11,
            View::Lfo(m) => {
                if self.patch().macros.0[m].lfo.shape == crate::macros::RANDOM_SHAPE {
                    6
                } else {
                    5
                }
            }
        }
    }
    fn macro_value(&self, field: usize) -> f32 {
        let bank = &self.patch().macros;
        match self.macros_ui.view {
            View::Overview => bank.0[field / 3].value,
            View::Routes(m) => {
                if field < 8 {
                    let r = bank.0[m].routes[field / 2];
                    if field % 2 == 0 {
                        r.target.map_or(0., |t| (t.0 + 1) as f32)
                    } else {
                        r.amount
                    }
                } else if field == 8 {
                    f32::from(bank.0[m].bipolar)
                } else {
                    0.
                }
            }
            View::Lfo(m) => {
                let l = bank.0[m].lfo;
                match field {
                    0 => f32::from(l.enabled),
                    1 => l.shape as f32,
                    2 => l.rate,
                    3 => l.depth,
                    _ => 0.,
                }
            }
        }
    }
    fn macro_range(&self, field: usize) -> (f32, f32, f32) {
        match self.macros_ui.view {
            View::Overview => (self.patch().macros.0[field / 3].minimum(), 100., 1.),
            View::Routes(m) => {
                if field == 8 {
                    (0., 1., 1.)
                } else if field % 2 == 0 {
                    (0., Target::COUNT as f32, 1.)
                } else {
                    self.patch().macros.0[m].routes[field / 2]
                        .target
                        .map(|t| {
                            let (a, b, s) = t.range();
                            (a - b, b - a, s)
                        })
                        .unwrap_or((0., 0., 1.))
                }
            }
            View::Lfo(_) => match field {
                0 => (0., 1., 1.),
                1 => (0., SHAPES.len() as f32 - 1., 1.),
                2 => (0.01, 5., 0.01),
                _ => (0., 100., 1.),
            },
        }
    }
    fn macro_choice(&self, field: usize) -> bool {
        matches!(self.macros_ui.view, View::Routes(_)) && field % 2 == 0
            || matches!(self.macros_ui.view, View::Lfo(_)) && field <= 1
    }
    fn macro_write(&mut self, field: usize, value: f32) {
        let mut bank = self.patch().macros.clone();
        match self.macros_ui.view {
            View::Overview => bank.0[field / 3].value = value,
            View::Routes(m) => {
                if field == 8 {
                    if bank.0[m].bipolar != (value > 0.) {
                        bank.0[m].toggle_polarity();
                    }
                } else {
                    let r = &mut bank.0[m].routes[field / 2];
                    if field % 2 == 0 {
                        r.target = if value < 1. {
                            None
                        } else {
                            Some(Target(value as usize - 1))
                        };
                        r.amount = 0.;
                    } else {
                        r.amount = value;
                    }
                }
            }
            View::Lfo(m) => {
                let control = &mut bank.0[m];
                match field {
                    0 => control.lfo.enabled = value > 0.,
                    1 => control.lfo.shape = value as usize,
                    2 => control.lfo.rate = value,
                    3 => control.lfo.depth = value,
                    _ => {}
                }
            }
        }
        self.write_macro_bank(bank);
    }
    pub(super) fn write_macro_bank(&mut self, bank: Bank) {
        if let Err(e) = Bank::parse(&bank.encode()) {
            self.error(&e);
            return;
        }
        let context = (
            self.performance_slot,
            self.snapshot,
            self.part,
            self.parts[self.part],
        );
        if let Some(d) = &mut self.device {
            let result = d.set_macros_at(bank, context);
            self.device_result(result);
        } else {
            self.patch_mut().macros = bank;
            self.patch_mut().dirty = true;
        }
    }
    pub(super) fn macro_base(&self, target: Target) -> f32 {
        if target.0 < 6 {
            self.patch().params[target.0]
        } else {
            self.get(target.id())
        }
    }
    pub(super) fn macro_seconds(&self) -> f64 {
        self.device
            .as_ref()
            .map(|d| d.macro_seconds())
            .unwrap_or_else(|| self.demo_started.elapsed().as_secs_f64())
    }
    fn macro_choices(&self, field: usize) -> Vec<f32> {
        if let View::Routes(m) = self.macros_ui.view {
            if field == 8 {
                return vec![0., 1.];
            }
            (0..=Target::COUNT)
                .filter(|n| {
                    *n == 0
                        || !self.patch().macros.0[m]
                            .routes
                            .iter()
                            .enumerate()
                            .any(|(row, r)| row != field / 2 && r.target == Some(Target(n - 1)))
                })
                .map(|n| n as f32)
                .collect()
        } else {
            (0..=self.macro_range(field).1 as usize)
                .map(|n| n as f32)
                .collect()
        }
    }
    pub(super) fn macros_turn(&mut self, delta: i32) {
        if self.assignment_input().held() {
            return;
        }
        self.macro_context_check();
        if let Some(g) = &self.macros_ui.grab {
            let field = g.field;
            if self.macro_choice(field) {
                let options = self.macro_choices(field);
                let at = options.iter().position(|v| *v == g.pending).unwrap_or(0) as i32;
                self.macros_ui.grab.as_mut().unwrap().pending =
                    options[(at + delta).clamp(0, options.len() as i32 - 1) as usize];
            } else {
                let old = self.macro_value(field);
                let (lo, hi, step) = self.macro_range(field);
                let next = ((old + delta as f32 * step) / step).round() * step;
                self.macro_write(field, next.clamp(lo, hi));
            }
        } else {
            self.macros_ui.focus = (self.macros_ui.focus as i32 + delta)
                .clamp(0, self.macro_count() as i32 - 1)
                as usize;
        }
    }
    pub(super) fn macros_press(&mut self) {
        if self.assignment_input().held() {
            return;
        }
        self.macro_context_check();
        if self.macros_ui.grab.is_some() {
            self.macros_keep();
            return;
        }
        let f = self.macros_ui.focus;
        match self.macros_ui.view {
            View::Overview if f % 3 == 1 => {
                self.macros_ui.view = View::Routes(f / 3);
                self.macros_ui.focus = 0;
            }
            View::Overview if f % 3 == 2 => {
                self.macros_ui.lfo_from_overview = true;
                self.macros_ui.view = View::Lfo(f / 3);
                self.macros_ui.focus = 0;
            }
            View::Routes(m) if f == 9 => {
                self.macros_ui.lfo_from_overview = false;
                self.macros_ui.view = View::Lfo(m);
                self.macros_ui.focus = 0;
            }
            View::Routes(m) if f == 10 => {
                self.macros_ui.view = View::Overview;
                self.macros_ui.focus = m * 3 + 1;
            }
            View::Lfo(m)
                if f == 4 && self.patch().macros.0[m].lfo.shape == crate::macros::RANDOM_SHAPE =>
            {
                let mut bank = self.patch().macros.clone();
                bank.0[m].lfo.regenerate();
                self.write_macro_bank(bank);
            }
            View::Lfo(m) if f >= 4 => {
                self.macros_back_from_lfo(m);
            }
            _ => {
                if matches!(self.macros_ui.view, View::Routes(_))
                    && f % 2 == 1
                    && self.macro_range(f).1 == 0.
                {
                    return;
                }
                self.macros_ui.grab = Some(Grab {
                    field: f,
                    original: self.patch().macros.clone(),
                    pending: self.macro_value(f),
                });
            }
        }
    }
    fn macros_back_from_lfo(&mut self, m: usize) {
        if self.macros_ui.lfo_from_overview {
            self.macros_ui.view = View::Overview;
            self.macros_ui.focus = m * 3 + 2;
        } else {
            self.macros_ui.view = View::Routes(m);
            self.macros_ui.focus = 9;
        }
    }
    pub(super) fn macro_lfo_back_label(&self) -> &'static str {
        if self.macros_ui.lfo_from_overview {
            "Macros"
        } else {
            "Routes"
        }
    }
    pub(super) fn macros_keep(&mut self) {
        self.macro_context_check();
        if let Some(g) = self.macros_ui.grab.take() {
            if self.macro_choice(g.field) && self.macro_value(g.field) != g.pending {
                self.macro_write(g.field, g.pending);
            }
        }
    }
    pub(super) fn macros_restore(&mut self) {
        self.macro_context_check();
        if let Some(g) = self.macros_ui.grab.take() {
            if !self.macro_choice(g.field) {
                self.write_macro_bank(g.original);
            }
        }
    }
    pub(super) fn macros_escape(&mut self) {
        if self.assignment_escape() {
            return;
        }
        if self.macros_ui.grab.is_some() {
            self.macros_restore();
            return;
        }
        match self.macros_ui.view {
            View::Lfo(m) => {
                self.macros_back_from_lfo(m);
            }
            View::Routes(m) => {
                self.macros_ui.view = View::Overview;
                self.macros_ui.focus = m * 3 + 1;
            }
            View::Overview => self.patch_ui.on_strip = true,
        }
    }
    pub(super) fn macros_slider(&mut self, value: u8) {
        self.macro_context_check();
        if let Some(g) = &self.macros_ui.grab {
            let f = g.field;
            if self.macro_choice(f) {
                let options = self.macro_choices(f);
                let at = (value as f32 / 255. * (options.len() - 1) as f32).round() as usize;
                self.macros_ui.grab.as_mut().unwrap().pending = options[at];
            } else {
                let (lo, hi, s) = self.macro_range(f);
                let v = ((lo + (hi - lo) * value as f32 / 255.) / s).round() * s;
                self.macro_write(f, v.clamp(lo, hi));
            }
        }
    }
    pub(super) fn macro_shown(&self, f: usize) -> f32 {
        self.macros_ui
            .grab
            .as_ref()
            .filter(|g| g.field == f && self.macro_choice(f))
            .map_or_else(|| self.macro_value(f), |g| g.pending)
    }
}

#[cfg(test)]
mod tests {
    use super::super::panel_tests::Panel;
    use super::*;
    fn turn(p: &mut Panel, delta: i8) {
        p.events(&[(5, delta as u8)]);
    }
    fn press(p: &mut Panel) {
        p.events(&[(7, 0)]);
    }
    fn escape(p: &mut Panel) {
        p.events(&[(14, 0)]);
    }
    fn enter(p: &mut Panel) {
        p.events(&[(13, 0)]);
        escape(p);
        turn(p, patch_root::MACROS as i8);
        press(p);
        assert_eq!(p.app.patch_ui.page, patch_root::MACROS);
    }
    #[test]
    fn random_shape_previews_cancels_and_applies_through_panel_navigation() {
        let mut p = Panel::new();
        enter(&mut p);
        turn(&mut p, 2);
        press(&mut p); // the first macro's LFO editor
        turn(&mut p, 1);
        press(&mut p); // Shape
        turn(&mut p, 5);
        assert_eq!(p.app.macro_shown(1), crate::macros::RANDOM_SHAPE as f32);
        assert_eq!(p.app.patch().macros.0[0].lfo.shape, 0);
        escape(&mut p);
        assert_eq!(p.app.patch().macros.0[0].lfo.shape, 0);
        press(&mut p);
        turn(&mut p, 5);
        press(&mut p);
        assert_eq!(
            p.app.patch().macros.0[0].lfo.shape,
            crate::macros::RANDOM_SHAPE
        );
        escape(&mut p);
        assert_eq!(p.app.macros_ui.view, View::Overview);
        escape(&mut p);
        escape(&mut p);
        assert_eq!(p.app.tab, 0);
    }

    #[test]
    fn each_random_editor_regenerates_only_its_seed_and_select_returns_normally() {
        let mut p = Panel::new();
        p.app.show_macro_preview();
        for m in 0..4 {
            p.app.patch_mut().macros.0[m].lfo.shape = crate::macros::RANDOM_SHAPE;
            p.app.macros_ui.focus = m * 3 + 2;
            press(&mut p);
            let mut expected = p.app.patch().macros.clone();
            let bases = p.app.patch().params;
            turn(&mut p, 4);
            press(&mut p);
            expected.0[m].lfo.regenerate();
            assert_eq!(p.app.patch().macros, expected);
            assert_eq!(p.app.patch().params, bases);
            assert!(p.app.macros_ui.grab.is_none());
            assert_eq!(p.app.macros_ui.focus, 4);
            assert_eq!(Bank::parse(&expected.encode()).unwrap(), expected);
            // Shape previews do not expose a live regeneration action.
            turn(&mut p, -3);
            press(&mut p);
            turn(&mut p, -5);
            assert_eq!(p.app.macro_shown(1), 0.);
            escape(&mut p);
            assert_eq!(p.app.patch().macros, expected);
            turn(&mut p, 4);
            press(&mut p); // Back after Regenerate
            assert_eq!(p.app.macros_ui.view, View::Overview);
            assert_eq!(p.app.macros_ui.focus, m * 3 + 2);
        }
        p.app.compare_patch();
        let original = p.app.patch().macros.clone();
        let mut changed = original.clone();
        changed.0[0].lfo.regenerate();
        p.app.write_macro_bank(changed.clone());
        p.app.compare_patch();
        assert_eq!(p.app.patch().macros, original);
        p.app.compare_patch();
        assert_eq!(p.app.patch().macros, changed);
        p.app.action(Action::Save);
        assert_eq!(p.app.saved[p.app.parts[p.app.part]].macros, changed);
    }

    #[test]
    fn routes_polarity_previews_cancels_and_applies_to_the_whole_macro() {
        let mut p = Panel::new();
        p.app.show_macro_preview();
        for m in 0..4 {
            p.app.macros_ui.focus = m * 3 + 1;
            press(&mut p);
            let original = p.app.patch().macros.clone();
            let bases = p.app.patch().params;
            turn(&mut p, 8);
            press(&mut p);
            turn(&mut p, 1);
            assert_eq!(p.app.macro_shown(8), 1.);
            assert_eq!(p.app.patch().macros, original, "polarity is a draft choice");
            escape(&mut p);
            assert_eq!(p.app.patch().macros, original);
            press(&mut p);
            turn(&mut p, 1);
            press(&mut p);
            let mut expected = original.clone();
            expected.0[m].toggle_polarity();
            assert_eq!(p.app.patch().macros, expected);
            expected.0[m].value = -45.;
            p.app.write_macro_bank(expected.clone());
            press(&mut p);
            turn(&mut p, -1);
            assert_eq!(p.app.macro_shown(8), 0.);
            assert_eq!(
                p.app.patch().macros,
                expected,
                "negative value survives preview"
            );
            escape(&mut p);
            assert_eq!(p.app.patch().macros, expected);
            press(&mut p);
            turn(&mut p, -1);
            press(&mut p);
            expected.0[m].toggle_polarity();
            assert_eq!(expected.0[m].value, 0.);
            assert_eq!(p.app.patch().macros, expected);
            assert_eq!(p.app.patch().params, bases);
            assert_eq!(Bank::parse(&expected.encode()).unwrap(), expected);
            turn(&mut p, 2);
            press(&mut p); // Back after the shared Polarity and LFO controls
            assert_eq!(p.app.macros_ui.view, View::Overview);
        }
        p.app.action(Action::Save);
        assert_eq!(
            p.app.saved[p.app.parts[p.app.part]].macros,
            p.app.patch().macros
        );
    }

    #[test]
    fn panel_maps_relative_routes_and_its_lfo_then_returns_and_cancels() {
        let mut p = Panel::new();
        enter(&mut p);
        turn(&mut p, 1);
        press(&mut p); // routes for macro 1
        press(&mut p);
        turn(&mut p, 2);
        escape(&mut p);
        assert_eq!(
            p.app.patch().macros.0[0].routes[0].target,
            None,
            "target choice is a draft"
        );
        press(&mut p);
        turn(&mut p, 2);
        press(&mut p); // size
        turn(&mut p, 1);
        press(&mut p);
        turn(&mut p, 100);
        escape(&mut p);
        assert_eq!(p.app.patch().macros.0[0].routes[0].amount, 0.);
        press(&mut p);
        turn(&mut p, 100);
        press(&mut p);
        turn(&mut p, 1);
        press(&mut p);
        turn(&mut p, 6);
        press(&mut p); // cutoff (the already-mapped Size is skipped)
        turn(&mut p, 1);
        press(&mut p);
        turn(&mut p, -100);
        press(&mut p);
        assert_eq!(p.app.patch().macros.0[0].routes[1].target, Some(Target(6)));
        let base = p.app.patch().params;
        turn(&mut p, 6);
        press(&mut p); // LFO
        press(&mut p);
        turn(&mut p, 1);
        press(&mut p);
        turn(&mut p, 1);
        press(&mut p);
        turn(&mut p, 1);
        press(&mut p);
        turn(&mut p, 1);
        press(&mut p);
        turn(&mut p, 10);
        press(&mut p);
        assert!(p.app.patch().macros.0[0].lfo.enabled);
        assert_eq!(p.app.patch().macros.0[0].lfo.shape, 1);
        assert!((p.app.patch().macros.0[0].lfo.rate - 0.3).abs() < 1e-5);
        escape(&mut p);
        escape(&mut p);
        turn(&mut p, -1);
        press(&mut p);
        turn(&mut p, 50);
        press(&mut p);
        assert_eq!(p.app.patch().macros.0[0].value, 50.);
        assert_eq!(
            p.app.patch().params,
            base,
            "macro must not overwrite knob bases"
        );
        // A knob edit is independent; cancel a macro grab retains it.
        press(&mut p);
        turn(&mut p, 20);
        p.app.patch_mut().params[1] = 330.;
        escape(&mut p);
        assert_eq!(p.app.patch().macros.0[0].value, 50.);
        assert_eq!(p.app.patch().params[1], 330.);
        escape(&mut p);
        assert!(p.app.patch_ui.on_strip);
        press(&mut p);
        assert!(
            !p.app.patch_ui.on_strip,
            "return preserves macro entry focus"
        );
        assert_eq!(p.app.macros_ui.focus, 0);
        p.app.shift = true;
        escape(&mut p);
        p.app.shift = false;
        assert_eq!(p.app.tab, 0);
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.app.open_patch_page(patch_root::MACROS, None);
            for theme in [Theme::White, Theme::Dark] {
                p.app.appearance.theme = theme;
                for view in [View::Overview, View::Routes(0), View::Lfo(0)] {
                    p.app.macros_ui.view = view;
                    p.app.macros_ui.focus = 0;
                    p.app.render(&mut p.painter);
                    p.painter
                        .png(
                            &std::path::PathBuf::from(&dir)
                                .join(format!("macros-{theme:?}-{view:?}.png")),
                        )
                        .unwrap();
                }
            }
        }
    }
    #[test]
    fn leaving_a_macro_grab_cannot_restore_it_over_a_new_patch() {
        let mut p = Panel::new();
        enter(&mut p);
        press(&mut p);
        turn(&mut p, 70);
        p.events(&[(6, 0)]);
        assert_eq!(p.app.tab, 0);
        assert!(p.app.macros_ui.grab.is_none());
        assert_eq!(
            p.app.patch().macros.0[0].value,
            70.,
            "leaving keeps a live number"
        );
        p.app.patch_mut().macros = Bank::default(); // loaded into the same preset
        p.events(&[(13, 0)]);
        escape(&mut p);
        assert_eq!(p.app.patch().macros, Bank::default());
        assert!(
            p.app.patch_ui.on_strip,
            "Escape returns, without restoring the old grab"
        );
        press(&mut p);
        press(&mut p);
        turn(&mut p, 25);
        p.events(&[(2, 0)]);
        assert!(p.app.macros_ui.grab.is_none(), "Save first keeps the edit");
        p.events(&[(2, 0)]);
        let slot = p.app.parts[p.app.part];
        assert_eq!(p.app.saved[slot].macros.0[0].value, 25.);
    }
    #[test]
    fn all_four_macro_strips_open_lfos_directly_and_return_to_the_same_control() {
        let mut p = Panel::new();
        p.app.show_macro_preview();
        p.events(&[]);
        let original = p.app.patch().macros.clone();
        for m in 0..4 {
            let delta = (m * 3 + 2) as i8 - p.app.macros_ui.focus as i8;
            turn(&mut p, delta);
            press(&mut p);
            assert_eq!(p.app.macros_ui.view, View::Lfo(m));
            assert_eq!(p.app.macro_lfo_back_label(), "Macros");
            escape(&mut p);
            assert_eq!(p.app.macros_ui.view, View::Overview);
            assert_eq!(p.app.macros_ui.focus, m * 3 + 2);
            turn(&mut p, -2);
            press(&mut p);
            turn(&mut p, 100);
            assert_eq!(p.app.patch().macros.0[m].value, 100.);
            escape(&mut p);
            assert_eq!(p.app.patch().macros, original);
            turn(&mut p, 1);
            press(&mut p);
            assert_eq!(p.app.macros_ui.view, View::Routes(m));
            escape(&mut p);
            assert_eq!(p.app.macros_ui.focus, m * 3 + 1);
        }
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            for (theme, brightness) in [(Theme::Dark, 50), (Theme::Dark, 75), (Theme::White, 100)] {
                p.app.appearance.theme = theme;
                p.app.appearance.brightness = brightness;
                for view in [View::Overview, View::Routes(0), View::Lfo(0)] {
                    p.app.macros_ui.view = view;
                    p.app.macros_ui.focus = 0;
                    p.app.render(&mut p.painter);
                    p.painter
                        .png(
                            &std::path::PathBuf::from(&dir)
                                .join(format!("strips-{theme:?}-{brightness}-{view:?}.png")),
                        )
                        .unwrap();
                }
                p.app.macros_ui.view = View::Overview;
                p.app.macros_ui.focus = 0;
                press(&mut p);
                turn(&mut p, 100);
                p.painter
                    .png(
                        &std::path::PathBuf::from(&dir)
                            .join(format!("strip-grab-{theme:?}-{brightness}.png")),
                    )
                    .unwrap();
                escape(&mut p);
            }
        }
    }
    #[test]
    fn comparison_and_demo_save_retain_macro_configuration() {
        let mut p = Panel::new();
        let original = p.app.patch().macros.clone();
        p.app.compare_patch();
        let mut bank = original.clone();
        bank.0[2].value = 75.;
        bank.0[2].routes[1] = crate::macros::Mapping {
            target: Some(Target(6)),
            amount: -2000.,
        };
        bank.0[2].lfo.enabled = true;
        p.app.write_macro_bank(bank.clone());
        p.app.compare_patch();
        assert_eq!(p.app.patch().macros, original);
        p.app.compare_patch();
        assert_eq!(p.app.patch().macros, bank);
        p.app.action(Action::Save);
        let slot = p.app.parts[p.app.part];
        assert_eq!(p.app.saved[slot].macros, bank);
        assert_eq!(p.app.comparison_side(), Some('B'));
    }
}
