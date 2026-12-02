//! Patch journeys replayed through the production panel dispatcher, counting
//! presses as panel input does: every button event counts, an
//! encoder turn (event 5) does not. No native engine is loaded; desktop
//! values stand in for engine readback.
use super::panel_tests::Panel;
use super::patch_menu::Plug;
use super::patch_root::{Item, MATRIX, PAGES, PLAY, TIMING};
use super::*;

const PATCH: (u8, u8) = (13, 0);
const PRESS: (u8, u8) = (7, 0);
const ESC: (u8, u8) = (14, 0);

#[test]
fn second_patch_press_retains_every_visible_tab_and_escape_returns_controls_to_tabs() {
    let mut p = Panel::new();
    p.events(&[PATCH, PATCH]);
    assert!(p.app.patch_ui.on_strip);
    for page in patch_menu::TOP_PAGES {
        let hit = p
            .app
            .hits
            .iter()
            .find(|h| h.a == Action::PatchPage(page))
            .unwrap();
        assert!(
            hit.r.0 >= 82 && hit.r.0 + hit.r.2 <= 800,
            "visible tab {}",
            PAGES[page]
        );
    }
    p.events(&[(5, 1)]);
    assert_eq!(p.app.patch_ui.page, patch_root::AUDIO_MATRIX);
    assert!(p.app.patch_ui.on_strip);
    p.events(&[PRESS]);
    assert!(!p.app.patch_ui.on_strip);
    assert!(
        p.app.live.is_none(),
        "entering controls never grabs or writes"
    );
    assert!(p.app.patch_ui.module_nav);
    assert_eq!(p.app.patch_active(), Item::ChainTab);
    p.events(&[PRESS]); // Enter Chain's controls, then return to its stop.
    p.events(&[ESC]);
    assert_eq!(p.app.patch_active(), Item::ChainTab);
    p.events(&[ESC]);
    assert!(p.app.patch_ui.on_strip);
    p.events(&[(5, 1)]);
    assert_eq!(p.app.patch_ui.page, PLAY);
    p.events(&[PRESS, ESC, ESC]);
    assert_eq!(
        p.app.tab, 0,
        "peer-page browsing adds no false Escape stops"
    );
}

#[test]
fn position_quick_edits_native_and_shared_numbers_without_a_grab() {
    for (page, view, id, expected) in [
        (PLAY, None, "pitch", 12.),
        (patch_root::RESONATOR, None, "rings_brightness", 100.),
        (patch_root::RESONATOR, Some(1), "motion_tides_rate", 10.),
        (patch_root::RESONATOR, Some(2), "motion_marbles_bias", 100.),
        (patch_root::LFO1, None, "lfo1_amount", 100.),
    ] {
        let mut p = Panel::new();
        p.app.open_patch_page(page, None);
        if let Some(view) = view {
            p.app.enter_motion_view(view);
        }
        let index = p.app.setting_index(id);
        p.app.set_page_focus(Item::Setting(index));
        p.app.render(&mut p.painter);
        p.events(&[(22, 255)]);
        assert_eq!(
            p.app.get(id),
            expected,
            "highlighted {id} edits on movement"
        );
        assert!(p.app.live.is_none());
        assert!(p.app.patch_ui.choice.is_none());
        assert_eq!(p.app.patch_active(), Item::Setting(index));
    }
}

#[test]
fn resonate_units_are_plain_values_and_shared_explicit_edits_still_cancel() {
    let mut p = Panel::new();
    for id in crate::resonator::MOD_IDS {
        let index = p.app.setting_index(id);
        assert!(!p.app.field_text(index, p.app.get(id)).contains('%'));
    }
    let note = p.app.setting_index("rings_note");
    assert_eq!(p.app.field_text(note, 48.), "C3");
    p.app.open_patch_page(patch_root::RESONATOR, None);
    p.app.enter_motion_view(1);
    let index = p.app.setting_index("motion_tides_rate");
    p.app.set_page_focus(Item::Setting(index));
    let original = p.app.get("motion_tides_rate");
    p.events(&[PRESS, (5, 1)]);
    assert!(p.app.get("motion_tides_rate") > original);
    p.events(&[ESC]);
    assert_eq!(p.app.get("motion_tides_rate"), original);
}

#[test]
fn visible_parameter_groups_walk_forward_and_backward_without_changing_values() {
    let groups = [
        (
            PLAY,
            vec![
                "sample_mode",
                "pitch",
                "patch_volume",
                "spawn",
                "anti_alias",
                "glide",
                "sample_loop",
                "stealing",
            ],
        ),
        (
            TIMING,
            vec![
                "grain_key",
                "grain_clock",
                "grain_mul",
                "grain_div",
                "scan_mode",
                "scan_key",
                "scan_loop",
                "scan_clock",
                "scan_mul",
                "scan_div",
            ],
        ),
        (
            patch_root::VOICES,
            vec!["responds", "free_scale", "root", "range"],
        ),
        (
            patch_root::LFO1,
            vec![
                "lfo1_wave",
                "lfo1_rate",
                "lfo1_amount",
                "crossmod",
                "lfo1_quant",
                "lfo1_max",
                "lfo1_sync",
                "lfo1_mul",
                "lfo1_div",
                "lfo1_key",
                "lfo1_wheel",
            ],
        ),
        (
            patch_root::LFO1 + 1,
            vec![
                "lfo2_wave",
                "lfo2_rate",
                "lfo2_amount",
                "lfo_delay",
                "lfo2_quant",
                "lfo2_max",
                "lfo2_sync",
                "lfo2_mul",
                "lfo2_div",
                "lfo2_key",
                "lfo2_wheel",
            ],
        ),
    ];
    for (page, ids) in groups {
        let mut p = Panel::new();
        p.app.open_patch_page(page, None);
        let before: Vec<_> = ids.iter().map(|id| p.app.get(id)).collect();
        for (at, id) in ids.iter().enumerate() {
            if at > 0 {
                p.events(&[(5, 1)]);
            }
            assert_eq!(
                p.app.patch_active(),
                Item::Setting(p.app.setting_index(id)),
                "{}: forward {id}",
                PAGES[page]
            );
        }
        for (at, id) in ids.iter().rev().enumerate() {
            if at > 0 {
                p.events(&[(5, 255)]);
            }
            assert_eq!(
                p.app.patch_active(),
                Item::Setting(p.app.setting_index(id)),
                "{}: reverse {id}",
                PAGES[page]
            );
        }
        assert_eq!(
            ids.iter().map(|id| p.app.get(id)).collect::<Vec<_>>(),
            before
        );
    }
}

#[test]
fn every_effect_variant_walks_its_visible_groups_in_both_directions() {
    for (kind, effect) in [
        (0., vec![]),
        (1., vec!["delay_time", "delay_feedback"]),
        (2., vec!["distortion"]),
        (3., vec!["bit_reduction", "rate_reduction"]),
        (4., vec!["reverb_time", "reverb_amount"]),
    ] {
        let mut p = Panel::new();
        p.app.set(p.app.setting_index("fx_type"), kind);
        p.app.open_patch_page(patch_root::FX, None);
        let mut expected = vec!["fx_map", "fx_type"];
        expected.extend(effect);
        expected.extend([
            "filter",
            "cutoff",
            "resonance",
            "sub_on",
            "sub_freq",
            "sub_amp",
            "sub_balance",
        ]);
        for (at, id) in expected.iter().enumerate() {
            if at > 0 {
                p.events(&[(5, 1)]);
            }
            assert_eq!(p.app.patch_active(), Item::Setting(p.app.setting_index(id)));
        }
        for (at, id) in expected.iter().rev().enumerate() {
            if at > 0 {
                p.events(&[(5, 255)]);
            }
            assert_eq!(p.app.patch_active(), Item::Setting(p.app.setting_index(id)));
        }
        assert_eq!(p.app.get("fx_type"), kind);
    }
}

#[test]
fn position_while_browsing_patch_pages_does_not_edit_a_remembered_body_value() {
    for (page, id) in [(PLAY, "pitch"), (patch_root::RESONATOR, "rings_structure")] {
        let mut p = Panel::new();
        p.app.open_patch_page(page, None);
        p.app.set_page_focus(Item::Setting(p.app.setting_index(id)));
        let before = p.app.get(id);
        p.events(&[PATCH, PATCH, (22, 255)]);
        assert!(p.app.patch_ui.on_strip);
        assert_eq!(p.app.get(id), before);
    }
    let mut p = Panel::new();
    p.events(&[PATCH, PATCH, (22, 255)]);
    assert!(p.app.patch_ui.on_strip);
    assert_eq!(p.app.patch().macros.0[0].value, 0.);
}

#[test]
fn each_module_opens_on_its_power_switch_and_select_toggles_once() {
    for (view, id) in [
        (0, "rings_enabled"),
        (1, "motion_tides_enabled"),
        (2, "motion_marbles_enabled"),
    ] {
        let mut p = Panel::new();
        let original = p.app.shared.clone();
        p.app.open_patch_page(patch_root::RESONATOR, None);
        p.app.enter_motion_view(view);
        assert_eq!(p.app.shared, original, "entry alone makes no sound change");
        assert_eq!(p.app.patch_active(), Item::Setting(p.app.setting_index(id)));
        p.events(&[(5, 1), (5, 255)]);
        assert_eq!(p.app.shared, original, "focus movement is not a toggle");
        p.events(&[PRESS]);
        assert_eq!(p.app.get(id), 1.);
        assert!(p.app.live.is_none());
        p.events(&[PRESS]);
        assert_eq!(p.app.get(id), 0.);
    }
}

struct Journey {
    p: Panel,
    presses: usize,
}
impl Journey {
    fn new() -> Self {
        let mut p = Panel::new();
        // Historical Patch journeys measure navigation from the remembered Play
        // page. Fresh startup now enters Macros; covered separately below.
        p.app.patch_ui.page = PLAY;
        Self { p, presses: 0 }
    }
    fn go(&mut self, events: &[(u8, u8)]) {
        self.presses += events.iter().filter(|(action, _)| *action != 5).count();
        for event in events {
            self.p.events(&[*event]);
        }
    }
    fn turn(&mut self, delta: i32) {
        if delta != 0 {
            self.p.events(&[(5, (delta.clamp(-127, 127) as i8) as u8)]);
        }
    }
    /// Shift+Escape: ESC while the engine reports Shift (observed 2026-10-12).
    fn shift_escape(&mut self) {
        self.p.app.shift = true;
        self.go(&[ESC]);
        self.p.app.shift = false;
    }
    fn app(&self) -> &App {
        &self.p.app
    }
    fn active(&self) -> Item {
        self.p.app.patch_active()
    }
    fn setting(&self, id: &str) -> Item {
        Item::Setting(self.p.app.setting_index(id))
    }
    fn page(&self) -> &'static str {
        PAGES[self.p.app.patch_ui.page]
    }
    fn screen(&self) -> i32 {
        self.p.app.screen_id()
    }
    /// Turn onto `item` on the page or in the entered container.
    fn turn_to(&mut self, item: Item) {
        let app = &self.p.app;
        let items = match app.patch_ui.entered {
            Some(container) => app.inner_items(container),
            None => app.page_items(app.patch_ui.page),
        };
        let from = items.iter().position(|i| *i == app.patch_active()).unwrap();
        let to = items
            .iter()
            .position(|i| *i == item)
            .unwrap_or_else(|| panic!("{item:?} is not on {}", self.page()));
        self.turn(to as i32 - from as i32);
        assert_eq!(self.active(), item);
    }
}

#[test]
fn visible_header_enters_controls_and_escape_returns_to_header_then_caller() {
    let mut j = Journey::new();
    j.go(&[PATCH, PATCH]); // First press focuses the visible page bar.
    j.turn(-20);
    j.turn(1);
    assert_eq!(j.page(), "Audio Matrix");
    assert!(j.app().patch_ui.on_strip);
    let before = j.app().shared.clone();
    j.go(&[PRESS]);
    assert_eq!(
        j.app().patch_grabbed(),
        None,
        "Select moves focus into controls without an accidental edit"
    );
    assert_eq!(j.app().shared, before);
    assert_eq!(j.active(), Item::ChainTab);
    j.turn_to(Item::PluginTab(Plug::Resonate(1)));
    j.go(&[PRESS]);
    assert_eq!(j.active(), j.setting("rings_enabled"));
    j.go(&[PRESS]);
    assert_eq!(j.app().get("rings_enabled"), 1.);
    j.go(&[ESC]);
    assert_eq!(j.active(), Item::PluginTab(Plug::Resonate(1)));
    j.go(&[ESC]);
    assert!(
        j.app().patch_ui.on_strip,
        "Escape on the bar: the Patch bar"
    );
    j.turn(1);
    assert_eq!(
        j.page(),
        "Play",
        "peer browsing shows the next page immediately"
    );
    j.go(&[ESC]);
    assert_eq!(j.app().tab, 0);
}

#[test]
fn header_browses_every_page_and_modules_previews_chain() {
    let mut j = Journey {
        p: Panel::new(),
        presses: 0,
    };
    j.go(&[PATCH, PATCH]);
    for (at, page) in patch_menu::TOP_PAGES.into_iter().enumerate() {
        if at > 0 {
            j.turn(1);
        }
        assert_eq!(j.page(), PAGES[page]);
        assert!(j.app().patch_ui.on_strip);
        assert!(
            j.app()
                .hits
                .iter()
                .any(|h| matches!(h.a, Action::PatchItem(_))),
            "real page is drawn"
        );
        if page == patch_root::AUDIO_MATRIX {
            assert!(j.app().on_chain(), "the Modules tab previews Chain");
        }
    }
    j.turn(-100);
    assert_eq!(j.page(), "Macros");
}

#[test]
fn module_tabs_replace_overview_links_and_return_after_cancel() {
    let mut j = Journey::new();
    j.go(&[PATCH, PATCH]);
    j.turn(-20);
    j.turn(1);
    j.go(&[PRESS]);
    // The Modules bar starts at Chain; each module is a stop whose face
    // opens with one press.
    assert_eq!(j.active(), Item::ChainTab);
    let origin = j.setting("rings_enabled");
    j.turn_to(Item::PluginTab(Plug::Drift));
    j.go(&[PRESS]);
    assert_eq!(j.p.app.motion_ui.view, 1);
    j.turn_to(j.setting("motion_tides_rate"));
    j.go(&[PRESS]); // rate grab
    j.turn(10);
    j.go(&[ESC]);
    assert_eq!(j.p.app.motion_ui.view, 1, "first Escape restores edit");
    j.go(&[ESC]);
    assert_eq!(j.active(), Item::PluginTab(Plug::Drift));
    j.turn(-1);
    j.go(&[PRESS]);
    assert_eq!(j.p.app.motion_ui.view, 0);
    assert_eq!(j.active(), origin);
    let all = j.app().page_items(patch_root::RESONATOR);
    assert_eq!(all[0], Item::ChainTab);
    assert_eq!(all[1], Item::PluginTab(Plug::Resonate(1)));
    let controls = &all[1 + j.app().plugins().len()..];
    assert_eq!(controls[0], origin);
    assert_eq!(controls[2], Item::ChainButton(1), "its Chain button");
    assert_eq!(
        &controls[3..10],
        &[
            "rings_structure",
            "rings_brightness",
            "rings_damping",
            "rings_position",
            "rings_note",
            "rings_mix",
            "rings_width"
        ]
        .map(|id| j.setting(id))
    );
}

#[test]
fn matrix_route_edits_keep_and_restore_through_existing_panel_handlers() {
    let mut j = Journey::new();
    j.p.app.open_patch_page(MATRIX, Some(Item::Row(1)));
    j.go(&[PRESS]);
    j.turn_to(Item::Cell(1, 3));
    j.go(&[PRESS]);
    j.turn(-30);
    j.go(&[PRESS]);
    assert!((j.app().patch().routes[1][3] + 0.3).abs() < 1e-4);
    j.go(&[PRESS]);
    j.turn(60);
    j.go(&[ESC]);
    assert!((j.app().patch().routes[1][3] + 0.3).abs() < 1e-4);
}

#[test]
fn escape_restores_a_grabbed_choice_and_a_grabbed_number() {
    let mut j = Journey::new();
    j.go(&[PATCH, PATCH, PRESS]);
    let mode = j.setting("sample_mode");
    assert_eq!(j.active(), mode);
    j.go(&[PRESS]);
    j.turn(1);
    assert_eq!(
        j.app().get("sample_mode"),
        0.,
        "a choice is not sent while turning"
    );
    j.go(&[ESC]);
    assert_eq!(j.app().get("sample_mode"), 0.);
    assert_eq!(j.app().patch_grabbed(), None);
    assert_eq!(j.active(), mode, "Escape releases and keeps the field");
    assert!(!j.app().patch_ui.on_strip);
    let volume = j.setting("patch_volume");
    j.turn_to(volume);
    j.go(&[PRESS]);
    j.turn(7);
    assert_eq!(j.app().get("patch_volume"), 87., "a number changes live");
    j.go(&[ESC]);
    assert_eq!(j.app().get("patch_volume"), 80.);
    assert!(
        !j.app().patch().dirty,
        "the restore also restores unsaved state"
    );
    // Shift+Escape restores, then goes to the main screen.
    j.go(&[PRESS]);
    j.turn(5);
    j.shift_escape();
    assert_eq!(j.app().get("patch_volume"), 80.);
    assert_eq!(j.app().tab, 0);
}

#[test]
fn matrix_rows_are_entered_and_cells_carry_their_sign() {
    let mut j = Journey::new();
    j.p.app.open_patch_page(MATRIX, None);
    // Turning moves across rows; a press enters one.
    j.turn_to(Item::Row(4));
    j.go(&[PRESS]);
    // MPE sources cannot reach Tune or the window: Timbre starts at Pos.
    assert_eq!(j.active(), Item::Cell(4, 1));
    j.turn(20);
    assert_eq!(j.active(), Item::Cell(4, 6), "only Pitch reaches Cutoff");
    j.turn(-5);
    assert_eq!(j.active(), Item::Cell(4, 1));
    // Grab, go negative, keep: the sign is in the route.
    j.go(&[PRESS]);
    j.turn(-25);
    j.go(&[PRESS]);
    assert!((j.app().patch().routes[4][1] + 0.25).abs() < 1e-4);
    // Grab, go positive, Escape: the negative value comes back.
    j.go(&[PRESS]);
    j.turn(60);
    assert!((j.app().patch().routes[4][1] - 0.35).abs() < 1e-4);
    if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
        j.p.painter
            .png(&std::path::PathBuf::from(dir).join("matrix-grab.png"))
            .unwrap();
    }
    j.go(&[ESC]);
    assert!((j.app().patch().routes[4][1] + 0.25).abs() < 1e-4);
    assert_eq!(j.app().patch_ui.entered, Some(Item::Row(4)));
    // Escape leaves the row onto the row; the row remembers its cell.
    j.go(&[ESC]);
    assert_eq!((j.app().patch_ui.entered, j.active()), (None, Item::Row(4)));
    j.go(&[PRESS]);
    assert_eq!(j.active(), Item::Cell(4, 1));
}

#[test]
fn a_preset_press_returns_to_the_main_screen_from_any_state() {
    let mut j = Journey::new();
    // A choice being turned is dropped: MAIN, then SET_PRESET.
    j.go(&[PATCH, PATCH, PRESS]);
    j.go(&[PRESS]);
    j.turn(1);
    j.go(&[(6, 0), (10, 0)]);
    assert_eq!((j.app().tab, j.screen()), (0, 0));
    assert_eq!(j.app().get("sample_mode"), 0.);
    assert_eq!(j.app().patch_ui.choice, None);
    // A number keeps what it already sent; nothing is written afterwards.
    j.go(&[PATCH, PATCH, PRESS]);
    let volume = j.setting("patch_volume");
    j.turn_to(volume);
    j.go(&[PRESS]);
    j.turn(3);
    j.go(&[(10, 0)]);
    assert_eq!(j.app().tab, 0);
    assert!(j.app().live.is_none());
    assert_eq!(j.app().get("patch_volume"), 83.);
    // From the strip and from inside a matrix row.
    j.go(&[PATCH, PATCH, ESC, (10, 0)]);
    assert_eq!(j.app().tab, 0);
    j.go(&[PATCH, PATCH]);
    j.turn(MATRIX as i32 - PLAY as i32);
    j.go(&[PRESS, PRESS, (6, 0), (10, 0)]);
    assert_eq!(j.app().tab, 0);
    assert_eq!(j.app().patch_ui.entered, None);
}

#[test]
fn a_panel_verb_keeps_the_grab_then_acts() {
    let mut j = Journey::new();
    j.p.app.open_patch_page(TIMING, None);
    let mode = j.setting("scan_mode");
    j.turn_to(mode);
    j.go(&[PRESS]);
    j.turn(1);
    j.go(&[(1, 1)]);
    assert_eq!(j.app().get("scan_mode"), 1., "the shown option was kept");
    assert!(j.app().overlay_active(), "then Load opened the browser");
    j.go(&[ESC, ESC]);
    assert_eq!((j.app().tab, j.page(), j.active()), (1, "Timing", mode));
    assert_eq!(j.screen(), 4);
}

#[test]
fn keyboard_tuning_learns_a_played_note_only_while_grabbed() {
    let mut j = Journey::new();
    j.p.app.open_patch_page(patch_root::KEYS, None);
    assert_eq!(j.page(), "Keys");
    let tuning = j.setting("tuning");
    assert_eq!(j.active(), tuning);
    // Focused but not grabbed: playing does not retune the patch.
    j.go(&[(24, 48)]);
    assert_eq!(j.app().get("tuning"), 60.);
    j.go(&[PRESS, (24, 48)]);
    assert_eq!(j.app().get("tuning"), 48.);
    j.go(&[PRESS]);
    assert_eq!(j.app().get("tuning"), 48.);
    assert!(j.app().live.is_none());
}

#[test]
fn toggles_flip_and_the_scale_toggles_keys_at_once() {
    let mut j = Journey::new();
    j.p.app.open_patch_page(TIMING, None);
    let clock = j.setting("scan_clock");
    j.turn_to(clock);
    j.go(&[PRESS]);
    assert_eq!(j.app().get("scan_clock"), 1.);
    assert_eq!(j.app().patch_grabbed(), None, "a toggle never grabs");
    j.go(&[PATCH, PATCH]);
    assert!(
        j.app().patch_ui.on_strip,
        "header browsing does not undo a toggle"
    );
    assert_eq!(j.app().get("scan_clock"), 1.);
    j.turn(3);
    assert_eq!(j.page(), "Voices");
    j.p.app.patch_ui.on_strip = false; // control-only fixture; live browsing is covered above
    j.turn_to(Item::Scale);
    j.go(&[PRESS]);
    j.turn_to(Item::Key(1));
    j.go(&[PRESS]);
    assert!(!j.app().scale_notes()[1]);
    j.go(&[PRESS]);
    assert!(j.app().scale_notes()[1]);
    j.go(&[ESC]);
    assert_eq!((j.app().patch_ui.entered, j.active()), (None, Item::Scale));
    // Shift+press may arrive as UNMOUNT: in the root it neither unmounts
    // nor asks to.
    j.go(&[(28, 0)]);
    assert!(j.app().modal.is_none() && j.app().in_patch_root());
    // AUX shape Record/Stop runs at once.
    j.p.app.open_patch_page(patch_root::LFO1, None);
    j.turn_to(Item::Aux);
    j.go(&[PRESS]);
    assert!(j.app().aux_recording);
    j.go(&[PRESS]);
    assert!(!j.app().aux_recording);
}

#[test]
fn every_patch_page_walks_grabs_restores_and_keeps_focus() {
    for page in 0..PAGES.len() {
        let mut j = Journey::new();
        j.p.app.open_patch_page(page, None);
        assert_eq!(j.page(), PAGES[page]);
        let items: Vec<_> = j
            .app()
            .page_items(page)
            .into_iter()
            .filter(|item| !App::bar_item(*item))
            .collect();
        if matches!(
            page,
            patch_root::RESONATOR | patch_root::FILTERS | patch_root::AUDIO_MATRIX
        ) {
            assert!(
                items.contains(&j.active()),
                "entry focuses a visible rack item"
            );
            j.turn_to(items[0]);
        }
        for (n, item) in items.iter().enumerate() {
            assert_eq!(j.active(), *item, "{} item {n}", PAGES[page]);
            if let Item::Setting(i) = item {
                let id = j.app().catalog[*i].id.clone();
                let before = j.app().get(&id);
                match j.app().catalog[*i].kind {
                    Kind::Number { .. } => {
                        j.go(&[PRESS]);
                        j.turn(1);
                        j.go(&[ESC]);
                        assert_eq!(j.app().get(&id), before, "restore {id}");
                    }
                    Kind::Choice(_) => {
                        j.go(&[PRESS]);
                        j.turn(1);
                        assert_eq!(j.app().get(&id), before, "{id} waits for Select");
                        j.go(&[ESC]);
                        assert_eq!(j.app().get(&id), before);
                    }
                    Kind::Toggle => {
                        j.go(&[PRESS, PRESS]);
                        assert_eq!(j.app().get(&id), before, "{id} flips back");
                    }
                }
                assert_eq!(j.active(), *item, "focus stays on {id}");
            }
            // The page keeps its layout when a grab ends (FX type, Tape mode).
            let body: Vec<_> = j
                .app()
                .page_items(page)
                .into_iter()
                .filter(|item| !App::bar_item(*item))
                .collect();
            assert_eq!(body, items);
            j.turn(1);
        }
        assert_eq!(
            j.active(),
            *items.last().unwrap(),
            "the walk ends at the last item"
        );
        // Ordinary pages retain their field. Modules entry focuses its tab;
        // selecting that tab is a separate, non-editing action.
        j.go(&[PATCH, PATCH, PRESS]);
        if matches!(
            page,
            patch_root::RESONATOR | patch_root::FILTERS | patch_root::AUDIO_MATRIX
        ) {
            assert!(App::bar_item(j.active()));
            j.go(&[PRESS]);
            assert!(j.app().live.is_none());
        } else {
            assert_eq!(j.active(), *items.last().unwrap());
        }
    }
}

#[test]
fn every_patch_and_modulation_setting_has_one_place_in_the_root() {
    let mut app = App::new();
    let mut placed: Vec<usize> = vec![];
    for page in 0..PAGES.len() {
        for item in app.page_items(page) {
            if let Item::Setting(i) = item {
                placed.push(i);
            }
        }
    }
    for view in [1, 2, 3, 5] {
        app.motion_ui.view = view;
        for item in app.page_items(patch_root::RESONATOR) {
            if let Item::Setting(i) = item {
                placed.push(i);
            }
        }
    }
    for view in 1..=5 {
        app.fx_ui.view = view;
        let items = app.page_items(patch_root::FILTERS);
        if view == 1 {
            for (channel, id) in ["post_streams_l_mode", "post_streams_r_mode"]
                .into_iter()
                .enumerate()
            {
                for mode in 0..3 {
                    assert_eq!(
                        items
                            .iter()
                            .filter(|i| **i == Item::FxMode(channel, mode))
                            .count(),
                        1,
                        "each Breathe mode has its own reachable button"
                    );
                }
                placed.push(app.setting_index(id));
            }
        }
        if view == 3 {
            for mode in 0..2 {
                assert_eq!(
                    items
                        .iter()
                        .filter(|i| **i == Item::FxNoiseMode(mode))
                        .count(),
                    1,
                    "each Grime noise filter mode has its own reachable button"
                );
            }
            placed.push(app.setting_index("post_noise_filter"));
        }
        for item in items {
            if let Item::Setting(i) = item {
                placed.push(i);
            }
        }
    }
    // Excitation sensitivity appears only in gated modes. Exercise its actual
    // conditional stop rather than counting an unused Comp control.
    app.fx_ui.view = 1;
    let mode = app.setting_index("post_streams_l_mode");
    app.set(mode, 1.);
    let excite = app.setting_index("post_streams_excite");
    assert_eq!(
        app.page_items(patch_root::FILTERS)
            .iter()
            .filter(|i| **i == Item::Setting(excite))
            .count(),
        1
    );
    placed.push(excite);
    // Effect parameters appear with their type, Tape slew in Tape mode.
    for i in app.group_settings(patch_root::FX, "Effect") {
        placed.push(i);
    }
    placed.push(app.setting_index("tape_slew"));
    placed.sort();
    placed.dedup();
    let old_pages: Vec<&str> = app
        .catalog
        .iter()
        .filter(|s| !s.system || s.id == "matrix_mode")
        .filter(|s| !matches!(s.page, "Sample" | "System"))
        // The saved slot triplets are now presented as named destination/source depths.
        .filter(|s| !s.id.starts_with("motion_route_"))
        .map(|s| s.id.as_str())
        .collect();
    for id in old_pages {
        assert!(
            placed.contains(&app.setting_index(id)),
            "{id} has no place in the Patch root"
        );
    }
}

#[test]
fn main_shortcuts_return_to_the_actual_main_caller_not_an_unvisited_remembered_page() {
    for remembered in [patch_root::MACROS, patch_root::RESONATOR, PLAY] {
        for op in [
            "envelope",
            "grain_window",
            "lfo1",
            "lfo2",
            "cv1",
            "cv2",
            "resonate",
        ] {
            let mut j = Journey::new();
            j.p.app.patch_ui.page = remembered; // remembered state, never visited in this journey
            if op == "resonate" {
                // Patch opens Resonate's panel while Resonate plays.
                let on = j.p.app.setting_index("rings_enabled");
                j.p.app.set(on, 1.);
                j.p.app.assignment_context();
                assert!(j
                    .p
                    .app
                    .assignment_input()
                    .button(crate::panel::PATCH, true, false));
                j.p.app.poll_assignment(); // Real Main performance-mode input.
                assert!(j.p.app.resonate_performance_active());
            }
            j.p.app.render(&mut j.p.painter);
            let hit =
                j.p.app
                    .hits
                    .iter()
                    .find(|h| h.a == Action::Op(op))
                    .unwrap()
                    .clone();
            let (x, y) = (hit.r.0 + hit.r.2 / 2, hit.r.1 + hit.r.3 / 2);
            j.p.app.pointer(x, y, true);
            j.p.app.release_pointer(x, y);
            assert!(j.app().in_patch_root());
            assert!(
                matches!(
                    j.app().page_return.as_slice(),
                    [patch_root::Visit::Outside { tab: 0, .. }]
                ),
                "{op} records only its actual caller"
            );
            if op == "resonate" {
                let field = j.setting("rings_structure");
                j.turn_to(field);
                let before = j.app().get("rings_structure");
                j.go(&[PRESS]);
                j.turn(1);
                assert_ne!(j.app().get("rings_structure"), before);
                j.go(&[ESC]);
                assert_eq!(j.app().get("rings_structure"), before);
                assert!(j.app().in_patch_root(), "first Escape cancels the edit");
            }
            j.go(&[ESC]);
            assert_eq!(j.app().tab, 0, "{op} returns directly to Main");
        }
    }
    let mut j = Journey::new();
    j.p.app.action(Action::Op("envelope"));
    let attack = j.app().get("attack");
    j.go(&[PRESS]);
    j.turn(1);
    assert_ne!(j.app().get("attack"), attack);
    j.go(&[ESC]);
    assert_eq!(j.app().get("attack"), attack);
    assert_eq!(
        j.app().tab,
        1,
        "Escape cancels the active edit before returning"
    );
    j.go(&[ESC]);
    assert_eq!(j.app().tab, 0);
}

#[test]
fn mod_entry_after_modules_restores_the_parent_bar_and_all_matrix_rows() {
    let mut j = Journey::new();
    j.p.app.open_module_page(2);
    j.p.app.action(Action::Nav(0));
    j.p.app.action(Action::Nav(2));
    j.p.events(&[]);
    assert_eq!(j.app().patch_ui.page, MATRIX);
    assert!(!j.app().patch_ui.module_nav);
    assert!(!j.app().patch_ui.on_strip);
    j.turn(-100);
    assert_eq!(j.active(), Item::Row(0));
    j.turn(8);
    assert_eq!(j.active(), Item::Row(8));
    j.turn(100);
    assert!(
        matches!(j.active(), Item::Setting(_)),
        "trailing Matrix controls remain reachable"
    );
    j.turn(-100);
    j.go(&[PRESS, PRESS]);
    let before = j.app().patch().routes.clone();
    j.turn(10);
    assert_ne!(j.app().patch().routes, before);
    j.go(&[ESC]);
    assert_eq!(j.app().patch().routes, before);
    j.go(&[ESC, ESC]);
    assert!(j.app().patch_ui.on_strip);
    assert!(!j.app().patch_ui.module_nav);
}

#[test]
fn the_mod_tab_and_main_screen_shortcuts_open_patch_pages() {
    let mut j = Journey::new();
    j.p.app.action(Action::Nav(2));
    assert_eq!((j.app().tab, j.page()), (1, "Matrix"));
    j.p.app.action(Action::Nav(0));
    j.p.app.action(Action::Op("lfo2"));
    assert_eq!((j.app().tab, j.page()), (1, "LFO 2"));
    j.p.app.action(Action::Op("cv2"));
    assert_eq!(j.page(), "Matrix");
    assert_eq!(j.active(), j.setting("cv2_amount"));
    j.go(&[ESC]);
    assert_eq!(
        j.page(),
        "LFO 2",
        "an actually visited Patch page stays in history"
    );
    j.go(&[ESC]);
    assert_eq!(j.app().tab, 0);
}

fn luminance([r, g, b]: [u8; 3]) -> f32 {
    let channel = |c: u8| {
        let c = c as f32 / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

/// The largest 4-connected area of pixels brighter than 0.20.
pub(super) fn largest_bright_area(p: &Painter) -> usize {
    let bright: Vec<bool> = p
        .pixels
        .chunks_exact(4)
        .map(|px| luminance([px[0], px[1], px[2]]) > 0.20)
        .collect();
    let mut seen = vec![false; bright.len()];
    let mut largest = 0;
    for start in 0..bright.len() {
        if !bright[start] || seen[start] {
            continue;
        }
        let (mut stack, mut size) = (vec![start], 0);
        seen[start] = true;
        while let Some(i) = stack.pop() {
            size += 1;
            let (x, y) = (i % 800, i / 800);
            let mut push = |j: usize| {
                if bright[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                push(i - 1);
            }
            if x < 799 {
                push(i + 1);
            }
            if y > 0 {
                push(i - 800);
            }
            if y < 479 {
                push(i + 800);
            }
        }
        largest = largest.max(size);
    }
    largest
}

#[test]
fn dark_patch_pages_draw_no_large_bright_fills_and_show_the_strip() {
    let mut j = Journey::new();
    j.p.app.patch_ui.page = patch_root::MACROS;
    j.p.app.appearance.theme = Theme::Dark;
    j.p.app.appearance.brightness = 100;
    j.p.app.playing = true;
    // The simulated LFOs follow the demo clock; pinned, every run draws the
    // same traces.
    j.p.app.demo_clock = Some(100.);
    j.go(&[PATCH, PATCH]);
    for page in 0..PAGES.len() {
        j.p.app.open_patch_page(page, None);
        j.go(&[]);
        assert_eq!(
            j.p.app.patch_ui.page, page,
            "inspect the named page, not a repeated frame"
        );
        let mut p = Painter::new().unwrap();
        j.p.app.render(&mut p);
        // Redesign 5.5: no connected area above 0.20 larger than 2% of the
        // screen (7,680 pixels). The largest here is the LFO page's trace:
        // its 2-pixel blue line over 760 pixels and the current-value dot,
        // no fill (the band's wash stays below 0.20). At the default 0.12 Hz
        // it measures 887 to 1,942 pixels over the phase, up to 2,138 for any
        // wave below 2 Hz; the limit allows that line, not a filled block.
        let largest = largest_bright_area(&p);
        assert!(
            largest < 2400,
            "{}: {largest} bright pixels in one area",
            PAGES[page]
        );
        let strip = status::STRIP;
        let waveform = WAVEFORM.rgb(Theme::Dark, 100);
        let columns = (strip.1..strip.1 + strip.3)
            .flat_map(|y| (strip.0..strip.0 + strip.2).map(move |x| (x, y)))
            .filter(|(x, y)| {
                let i = (*y as usize * 800 + *x as usize) * 4;
                p.pixels[i..i + 3] == waveform
            })
            .count();
        assert!(columns > 200, "{}: the live strip is drawn", PAGES[page]);
    }
}

#[test]
fn the_strip_fallback_drops_grains_and_the_rate_fallbacks_reuse_pixels() {
    let mut j = Journey::new();
    j.p.app.appearance.theme = Theme::Dark;
    j.p.app.playing = true;
    j.go(&[PATCH, PATCH, PRESS]);
    let grain = GRAIN.rgb(Theme::Dark, j.p.app.appearance.brightness);
    let count = |app: &mut App| {
        let mut p = Painter::new().unwrap();
        app.render(&mut p);
        let s = status::STRIP;
        (s.1..s.1 + s.3)
            .flat_map(|y| (s.0..s.0 + s.2).map(move |x| (x, y)))
            .filter(|(x, y)| {
                let i = (*y as usize * 800 + *x as usize) * 4;
                p.pixels[i..i + 3] == grain
            })
            .count()
    };
    assert!(count(&mut j.p.app) > 0, "live: grains in the strip");
    j.p.app.strip_policy = patch_root::StripPolicy::parse("no-grains");
    assert_eq!(count(&mut j.p.app), 0, "fallback: no grains");
    // Frozen while grabbed: the drawn frame is reused, not redrawn.
    j.p.app.strip_policy = patch_root::StripPolicy::parse("freeze-grab");
    let mut p = Painter::new().unwrap();
    j.p.app.render(&mut p);
    assert!(j.p.app.strip_drawn.take().is_some());
    j.turn(2);
    j.go(&[PRESS]);
    assert!(j.p.app.patch_grabbed().is_some());
    j.p.app.strip_drawn = None;
    j.p.app.render(&mut p);
    assert!(j.p.app.strip_drawn.is_none(), "frozen while grabbed");
    j.go(&[ESC]);
    j.p.app.render(&mut p);
    assert!(j.p.app.strip_drawn.is_some());
    // Off: nothing drawn, for the measurement without the strip.
    j.p.app.strip_policy = patch_root::StripPolicy::parse("off");
    j.p.app.strip_drawn = None;
    j.p.app.render(&mut p);
    assert!(j.p.app.strip_drawn.is_none());
}

#[test]
fn the_panel_trace_names_the_patch_page_and_focus() {
    let mut j = Journey::new();
    j.p.app.panel_trace = true;
    j.go(&[PATCH, PATCH]);
    let lines = &j.p.app.panel_trace_lines;
    assert!(lines[0].contains("-> ctx=patch:Play:strip"), "{}", lines[0]);
    assert!(lines[0].ends_with("next_screen=4"), "{}", lines[0]);
    assert!(lines[1].contains("-> ctx=patch:Play:strip"), "{}", lines[1]);
}

#[test]
fn a_readout_takes_the_strip_place_only_when_the_chips_leave_no_room() {
    let mut j = Journey::new();
    j.go(&[PATCH, PATCH, PRESS]);
    let mut p = Painter::new().unwrap();
    // One chip (the desktop's Demo, as the device's USB would be): the
    // readout fits at the right; the strip stays.
    j.p.app.usb_mounted = false;
    j.p.app.touched(LiveTarget::Param(2, false));
    j.p.app.strip_drawn = None;
    j.p.app.render(&mut p);
    assert!(j.p.app.strip_drawn.is_some());
    // USB, Shift and Rec chips as well: the readout takes the strip's place.
    j.p.app.usb_mounted = true;
    j.p.app.shift = true;
    j.p.app.recording = Some(0);
    j.p.app.strip_drawn = None;
    j.p.app.render(&mut p);
    assert!(j.p.app.strip_drawn.is_none());
    j.p.app.touch.last = None;
    j.p.app.render(&mut p);
    assert!(
        j.p.app.strip_drawn.is_some(),
        "the strip returns after the hold"
    );
}

#[test]
fn the_sample_root_draws_the_shared_strip_and_page_strip() {
    let mut j = Journey::new();
    j.go(&[(15, 0)]);
    assert!(j.app().sample_root_active());
    let mut p = Painter::new().unwrap();
    j.p.app.strip_drawn = None;
    j.p.app.render(&mut p);
    assert!(j.p.app.strip_drawn.is_some());
    assert_eq!(
        j.app().sample_ui.tabs.len(),
        3,
        "Record, Sample and Capture have boxes"
    );
    // While its buffer records, the strip carries the red wiper.
    j.p.app.recording = Some(j.p.app.parts[j.p.app.part]);
    j.p.app.sample_ui.demo_record_started = Some(Instant::now() - Duration::from_secs(2));
    let view = j.p.app.strip_view(status::STRIP.2 as usize, true);
    assert!(view.wiper.is_some());
}

#[test]
fn comparison_keeps_two_editable_versions_and_keeps_the_chosen_sound() {
    let mut j = Journey::new();
    j.go(&[PATCH, PATCH, PRESS]);
    let sample = j.app().patch().sample.clone();
    let routes = j.app().patch().routes;
    j.turn_to(Item::Compare);
    j.go(&[PRESS]);
    assert_eq!(j.app().comparison_side(), Some('B'));
    assert_eq!(j.app().patch().routes, routes);
    assert!(!j.app().patch().dirty, "starting does not edit the sound");
    let pitch = j.setting("pitch");
    j.turn_to(pitch);
    j.go(&[PRESS]);
    j.turn(20);
    j.go(&[PRESS]);
    let b = j.app().get("pitch");
    assert!(b > 0.);
    j.turn_to(Item::Compare);
    j.go(&[PRESS]);
    assert_eq!(j.app().comparison_side(), Some('A'));
    assert_eq!(j.app().get("pitch"), 0.);
    assert!(
        j.app().readout_target().is_none(),
        "swap is not a pot movement"
    );
    j.turn_to(pitch);
    j.go(&[PRESS]);
    j.turn(-10);
    j.go(&[PRESS]);
    let a = j.app().get("pitch");
    j.turn_to(Item::Compare);
    j.go(&[PRESS]);
    assert_eq!(j.app().get("pitch"), b);
    j.go(&[PRESS]);
    assert_eq!(j.app().get("pitch"), a);
    assert_eq!(j.app().patch().sample, sample);
    assert!(j.app().patch().dirty);
    if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
        j.p.painter
            .png(&std::path::PathBuf::from(dir).join("compare-a.png"))
            .unwrap();
    }
    j.turn_to(Item::KeepComparison);
    j.go(&[PRESS]);
    assert_eq!(j.app().comparison_side(), None);
    assert_eq!(j.app().get("pitch"), a);
    assert_eq!(
        j.active(),
        Item::Compare,
        "focus survives the Keep row disappearing"
    );
    j.shift_escape();
    assert_eq!(j.app().tab, 0);
}

#[test]
fn comparison_expires_for_material_changes_and_refuses_recording() {
    for change in 0..7 {
        let mut p = Panel::new();
        p.app.compare_patch();
        assert_eq!(p.app.comparison_side(), Some('B'));
        match change {
            0 => p.app.parts[0] = 1,
            1 => p.app.part = 1,
            2 => p.app.snapshot = 1,
            3 => p
                .app
                .load_sample_path("/Internal/REEDS_04.wav", "REEDS_04.wav"),
            4 => p.app.load_patch_path("/Internal/patch.grp", "patch.grp"),
            5 => p.events(&[(10, 0)]),
            _ => p.app.recording = Some(0),
        }
        p.events(&[]);
        assert!(p.app.comparison_side().is_none(), "change {change}");
    }
    for aux in [false, true] {
        let mut p = Panel::new();
        if aux {
            p.app.aux_recording = true;
        } else {
            p.app.recording = Some(0);
        }
        let before = p.app.patch().params;
        p.app.compare_patch();
        assert!(p.app.comparison_side().is_none());
        assert_eq!(p.app.patch().params, before);
        assert!(p.app.toast.contains("Stop recording"));
    }
}

#[test]
fn comparison_saves_the_active_version_and_retains_the_other_until_context_changes() {
    let mut p = Panel::new();
    p.app.compare_patch();
    let pitch = p.app.setting_index("pitch");
    p.app.set(pitch, 4.);
    p.events(&[(2, 0), (2, 0)]);
    let slot = p.app.parts[p.app.part];
    assert_eq!(p.app.saved[slot].values.get("pitch"), Some(&4.));
    assert!(!p.app.patch().dirty);
    assert_eq!(p.app.comparison_side(), Some('B'));
    p.app.compare_patch();
    assert_eq!(p.app.comparison_side(), Some('A'));
    assert_eq!(p.app.get("pitch"), 0.);
    assert!(p.app.patch().dirty);
    p.app.compare_patch();
    assert_eq!(p.app.get("pitch"), 4.);
    assert_eq!(p.app.saved[slot].values.get("pitch"), Some(&4.));
}

#[test]
fn repaired_faces_walk_every_visible_stop_from_the_real_patch_bar() {
    fn name(app: &App, item: Item) -> String {
        match item {
            Item::Setting(i) => app.catalog[i].id.clone(),
            item => format!("{item:?}"),
        }
    }
    for (page, view, order) in [
        (patch_root::RESONATOR, 0, "rings_enabled rings_bypass ChainButton(1) rings_structure rings_brightness rings_damping rings_position rings_note rings_mix rings_width MotionTrigger Capture(0) rings_model rings_voices"),
        (patch_root::RESONATOR, 1, "motion_tides_enabled motion_tides_rate motion_tides_slope motion_tides_shape motion_tides_smooth motion_tides_shift MotionSource(0) MotionSource(1) MotionSource(2) MotionSource(3)"),
        (patch_root::RESONATOR, 2, "motion_marbles_enabled motion_marbles_rate motion_marbles_bias motion_marbles_spread motion_marbles_steps motion_marbles_loop motion_marbles_length motion_marbles_jitter MotionRegenerate MotionSource(4) MotionSource(5) MotionSource(6) MotionSource(7) MotionSource(12) MotionSource(13) MotionSource(14)"),
        (patch_root::SHAPE, 0, "attack decay sustain release sides tilt curve GrainSize"),
        (patch_root::VOICES, 0, "responds free_scale root range Scale voice1_pitch voice1_volume voice2_pitch voice2_volume voice3_pitch voice3_volume voice4_pitch voice4_volume"),
        (patch_root::KEYS, 0, "tuning split1 split2 zone0_offset zone0_scale zone0_pitch zone1_offset zone1_scale zone1_pitch zone2_offset zone2_scale zone2_pitch"),
    ] {
        let mut p = Panel::new();
        let tab = patch_menu::TOP_PAGES.iter().position(|p| *p == patch_menu::top_page(page)).unwrap();
        p.events(&[PATCH, PATCH, (5, tab as u8), PRESS]);
        assert!(!p.app.patch_ui.on_strip);
        if page == patch_root::RESONATOR {
            let stop = match view { 0 => 2, 1 => 3, _ => 4 };
            patch_menu::tests::open(&mut p, stop);
        }
        assert_eq!(p.app.patch_ui.page, page);
        if page == patch_root::RESONATOR {
            assert_eq!(p.app.motion_ui.view, view);
            p.events(&[(5, 255)]);
        }
        let expected: Vec<_> = order.split_whitespace().collect();
        let values: Vec<_> = p.app.catalog.iter().map(|s| p.app.value(s)).collect();
        for backwards in [false, true] {
            let stops: Vec<_> = if backwards { expected.iter().rev().copied().collect() } else { expected.clone() };
            for (at, expected) in stops.into_iter().enumerate() {
                if at != 0 { p.events(&[(5, if backwards { 255 } else { 1 })]); }
                let item = p.app.patch_active();
                assert_eq!(name(&p.app, item), expected, "page{page}/view{view}/reverse{backwards}/stop{at}");
                assert!(p.app.hits.iter().any(|h| h.a == Action::PatchItem(item) && h.r.2 > 0 && h.r.3 > 0 && h.r.1 >= 50 && h.r.1 + h.r.3 <= 424), "visible complete target: {expected}");
            }
        }
        assert_eq!(p.app.catalog.iter().map(|s| p.app.value(s)).collect::<Vec<_>>(), values, "browsing changes no values");
        p.events(&[ESC]);
        if page == patch_root::RESONATOR {
            assert!(App::bar_item(p.app.patch_active()));
            p.events(&[ESC]);
        }
        assert!(p.app.patch_ui.on_strip);
    }
}

#[test]
fn native_lfo_bottom_row_has_disjoint_focus_targets() {
    for page in [patch_root::LFO1, patch_root::LFO1 + 1] {
        let mut p = Panel::new();
        p.events(&[
            PATCH,
            PATCH,
            (
                5,
                patch_menu::TOP_PAGES
                    .iter()
                    .position(|p| *p == page)
                    .unwrap() as u8,
            ),
            PRESS,
        ]);
        let prefix = if page == patch_root::LFO1 {
            "lfo1"
        } else {
            "lfo2"
        };
        let mut boxes = vec![];
        for suffix in ["sync", "mul", "div", "key", "wheel"] {
            let item = Item::Setting(p.app.setting_index(&format!("{prefix}_{suffix}")));
            boxes.push(
                p.app
                    .hits
                    .iter()
                    .find(|h| h.a == Action::PatchItem(item))
                    .unwrap()
                    .r,
            );
        }
        for (n, a) in boxes.iter().enumerate() {
            for b in &boxes[n + 1..] {
                assert_eq!(
                    a.intersection(*b).2,
                    0,
                    "separate LFO controls: {a:?} and {b:?}"
                );
            }
        }
    }
}

#[test]
fn module_navigation_and_voice_drafts_are_visible_through_panel_input() {
    for view in [0] {
        let mut p = Panel::new();
        p.events(&[PATCH, PATCH, (5, 1), PRESS]);
        patch_menu::tests::open(&mut p, 2);
        let voices = p.app.setting_index("rings_voices");
        p.app.set(voices, 0.);
        let steps = 13;
        p.events(&[(5, steps)]);
        assert_eq!(p.app.patch_active(), Item::Setting(voices));
        let area = if view == 0 {
            Rect(736, 393, 44, 20)
        } else {
            Rect(128, 136, 248, 32)
        };
        p.events(&[PRESS]);
        let first = p.painter.save(area);
        p.events(&[(5, 1)]);
        let second = p.painter.save(area);
        assert!(
            first != second,
            "pending 1 -> 2 voices must change displayed text on view{view}"
        );
        assert_eq!(
            p.app.get("rings_voices"),
            0.,
            "draft is not applied before Select"
        );
        p.events(&[(5, 1)]);
        let fourth = p.painter.save(area);
        assert!(
            second != fourth,
            "pending 2 -> 4 voices must change displayed text"
        );
        assert!(first != fourth);
        p.events(&[ESC]);
        assert_eq!(p.app.get("rings_voices"), 0.);
        p.events(&[PRESS, (5, 2), PRESS]);
        assert_eq!(p.app.get("rings_voices"), 2., "Select applies four voices");
        assert!(p.app.patch_ui.choice.is_none());
        let model = p.app.setting_index("rings_model");
        // Model is immediately before Voices.
        p.events(&[(5, 255)]);
        assert_eq!(p.app.patch_active(), Item::Setting(model));
        p.events(&[PRESS]);
        let area = if view == 0 {
            Rect(556, 393, 122, 20)
        } else {
            Rect(128, 96, 248, 36)
        };
        let before = p.painter.save(area);
        p.events(&[(5, 1)]);
        assert!(
            before != p.painter.save(area),
            "pending model name must change"
        );
        p.events(&[ESC]);
    }
    for (tab, view) in [(2, 0), (3, 1), (4, 2)] {
        let mut p = Panel::new();
        p.events(&[PATCH, PATCH, (5, 1), PRESS]);
        assert_eq!(p.app.patch_active(), Item::ChainTab);
        patch_menu::tests::open(&mut p, tab);
        assert_eq!(p.app.motion_ui.view, view);
        p.events(&[(5, 255)]);
        assert_eq!(
            p.app.motion_ui.view, view,
            "first control stays on its face"
        );
        p.events(&[ESC]);
        assert_eq!(p.app.motion_ui.view, view);
        assert_eq!(
            p.app.patch_active(),
            Item::PluginTab([Plug::Resonate(1), Plug::Drift, Plug::Scatter][view])
        );
        p.events(&[ESC]);
        assert!(
            p.app.patch_ui.on_strip,
            "the stop returns to the Patch bar, never into the face"
        );
    }
}
