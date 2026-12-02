//! Module-stop and Routing usability repairs from the 2026-11-24
//! actual-device review, carried over to the Modules bar: each face owns its
//! faders, confirmed instance removal and grabbed value readouts. Expected
//! behaviour is written out from the accepted design
//! (module navigation contract), not derived from
//! App::page_items; desktop panel journeys are not physical acceptance.
use super::overlay::{Layer, Verb};
use super::panel_tests::Panel;
use super::patch_menu::tests::{focus, modules, open, to_bar};
use super::patch_menu::Plug;
use super::patch_root::*;
use super::rack_input::Binding;
use super::*;

const PRESS: (u8, u8) = (7, 0);
const ESC: (u8, u8) = (14, 0);
const TURN_UP: (u8, u8) = (5, 1);

/// The faders' settings in binding order A, D, S, R, Sides, Tilt, Curve.
fn faders(p: &Panel) -> Vec<String> {
    p.app
        .menu_bindings()
        .iter()
        .map(|b| match b {
            Some(Binding::Setting(i)) => p.app.catalog[*i].id.clone(),
            Some(other) => format!("{other:?}"),
            None => String::new(),
        })
        .collect()
}
/// The face that owns the faders.
fn owner(p: &Panel) -> String {
    p.app
        .current_plug()
        .map(|plug| plug.name())
        .unwrap_or_default()
}
fn values(p: &Panel) -> Vec<f32> {
    p.app.catalog.iter().map(|s| p.app.value(s)).collect()
}
fn pixels(p: &Panel, r: Rect) -> Vec<u8> {
    let mut out = vec![];
    for y in r.1..r.1 + r.3 {
        let i = ((y * 800 + r.0) * 4) as usize;
        out.extend_from_slice(&p.painter.pixels[i..i + (r.2 * 4) as usize]);
    }
    out
}
/// The raised fill along a value readout box's top edge.
fn edit_border(p: &Panel, x: i32) -> usize {
    // The readout is a neutral raised box; count its fill along the top.
    let raised = crate::draw::RAISED.rgb(p.painter.theme, p.painter.brightness);
    pixels(p, Rect(x + 8, 84, 340, 1))
        .chunks(4)
        .filter(|c| c[..3] == raised)
        .count()
}

const RESONATE: [&str; 7] = [
    "rings_structure",
    "rings_brightness",
    "rings_damping",
    "rings_position",
    "rings_note",
    "rings_mix",
    "rings_width",
];
// Drift's own face: Rate A, Slope D, Shape S, Smooth R, Shift Sides.
const DRIFT: [&str; 7] = [
    "motion_tides_rate",
    "motion_tides_slope",
    "motion_tides_shape",
    "motion_tides_smooth",
    "motion_tides_shift",
    "",
    "",
];
const SCATTER: [&str; 7] = [
    "motion_marbles_rate",
    "motion_marbles_bias",
    "motion_marbles_spread",
    "motion_marbles_steps",
    "motion_marbles_loop",
    "motion_marbles_length",
    "motion_marbles_jitter",
];

#[test]
fn each_module_stop_owns_its_faces_faders() {
    let mut p = modules();
    let shared = p.app.shared.clone();
    let before = values(&p);
    open(&mut p, 2);
    assert_eq!(owner(&p), "Resonate 1");
    assert_eq!(faders(&p), RESONATE);
    let structure = p.app.setting_index("rings_structure");
    assert_eq!(
        p.app.binding_legend(structure),
        Some("A"),
        "its caption names its fader"
    );
    // Drift's stop lends the faders to Drift; its captions name them.
    open(&mut p, 3);
    assert_eq!(owner(&p), "Drift");
    assert_eq!(faders(&p), DRIFT);
    let slope = p.app.setting_index("motion_tides_slope");
    assert_eq!(p.app.binding_legend(slope), Some("D"));
    assert_eq!(
        p.app.binding_legend(structure),
        None,
        "Resonate's captions go with the faders"
    );
    // The bar keeps the stop's faders.
    to_bar(&mut p);
    assert_eq!(faders(&p), DRIFT);
    open(&mut p, 4);
    assert_eq!(owner(&p), "Scatter");
    assert_eq!(faders(&p), SCATTER);
    open(&mut p, 7);
    assert_eq!(owner(&p), "Grime");
    assert_eq!(
        &faders(&p)[..4],
        [
            "post_drive",
            "post_noise",
            "post_drive_mix",
            "post_noise_tone"
        ]
    );
    assert_eq!(p.app.shared, shared, "selection writes nothing");
    assert_eq!(values(&p), before);
}

#[test]
fn removing_an_instance_asks_first_and_cancel_keeps_everything() {
    let mut p = modules();
    open(&mut p, 11);
    for _ in 0..2 {
        focus(&mut p, Item::AudioAdd);
        super::audio_add::tests::place_unconnected(&mut p);
    }
    // FX 2 (9) and FX 3 (10), each with its own settings, cables and a
    // source route.
    let mut shared = p.app.shared.clone();
    let g = shared.graph.as_mut().unwrap();
    assert_eq!(g.numberz.iter().map(|n| n.id).collect::<Vec<_>>(), [9, 10]);
    g.numberz[1]
        .bank
        .set(crate::numberz::CONTROLS[0], 77.)
        .unwrap();
    g.replace_pair(5, 9, &[(0, 0, 1.), (1, 1, 1.)]);
    g.replace_pair(5, 10, &[(0, 0, 0.5), (1, 1, 0.5)]);
    shared.motion.set_instance_depth(9, 36, 0, 2.).unwrap();
    shared.motion.set_instance_depth(10, 36, 1, 3.).unwrap();
    p.app.write_shared(shared);
    p.events(&[]);
    focus(&mut p, Item::AudioRemove(9));
    let before = p.app.shared.clone();
    let asking = |p: &Panel| {
        matches!(
            p.app.files_ui.layers.last(),
            Some(Layer::Confirm(c)) if matches!(c.action, Verb::RemoveInstance(9))
        )
    };
    // Select asks, opening on Cancel; nothing changes yet.
    p.events(&[PRESS]);
    assert!(asking(&p));
    assert!(matches!(p.app.files_ui.layers.last(), Some(Layer::Confirm(c)) if !c.on_verb));
    assert_eq!(p.app.shared, before, "asking removes nothing");
    // Escape keeps it, with focus back on its remove control.
    p.events(&[ESC]);
    assert!(p.app.files_ui.layers.is_empty());
    assert_eq!(p.app.shared, before);
    assert_eq!(p.app.patch_active(), Item::AudioRemove(9));
    // Select on Cancel keeps it too.
    p.events(&[PRESS, PRESS]);
    assert!(p.app.files_ui.layers.is_empty());
    assert_eq!(p.app.shared, before);
    // Remove: turn to it and press. Only FX 2 goes.
    p.events(&[PRESS, TURN_UP, PRESS]);
    assert!(p.app.files_ui.layers.is_empty());
    let g = p.app.shared.graph.as_ref().unwrap();
    let old = before.graph.as_ref().unwrap();
    assert_eq!(
        g.numberz,
        vec![old.numberz[1].clone()],
        "FX 3 keeps id and settings"
    );
    assert!(g
        .routes
        .iter()
        .all(|r| r.source.node != 9 && r.destination.node != 9));
    let survivors = |g: &crate::audio_graph::Graph| {
        g.routes
            .iter()
            .filter(|r| r.source.node != 9 && r.destination.node != 9)
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(survivors(g), survivors(old), "every other cable stays");
    assert_eq!(p.app.shared.motion.instance_depth(9, 36, 0), 0.);
    assert_eq!(p.app.shared.motion.instance_depth(10, 36, 1), 3.);
    assert_eq!(crate::audio_graph::fv1_name(10), "FX 3");
    assert_eq!(p.app.patch_active(), Item::AudioAdd);
    // A preset button during the question cancels it, as for other menu
    // operations, and removes nothing.
    let kept = p.app.shared.clone();
    focus(&mut p, Item::AudioRemove(10));
    p.events(&[PRESS, (6, 0), (10, 0)]);
    assert!(p.app.files_ui.layers.is_empty());
    assert_eq!(p.app.shared, kept);
}

#[test]
fn a_grabbed_resonate_number_reads_out_and_cancel_restores_it() {
    let mut p = modules();
    open(&mut p, 2);
    let structure = p.app.setting_index("rings_structure");
    focus(&mut p, Item::Setting(structure));
    p.events(&[]);
    assert_eq!(edit_border(&p, 420), 0, "focus alone shows no readout");
    let original = p.app.value(&p.app.catalog[structure]);
    p.events(&[PRESS]);
    assert_eq!(p.app.readout_target(), Some(LiveTarget::Setting(structure)));
    assert!(edit_border(&p, 420) > 200, "grabbed: the readout is up");
    let opened = pixels(&p, Rect(422, 108, 352, 38));
    p.events(&[TURN_UP, TURN_UP, TURN_UP]);
    assert_ne!(p.app.target_value(LiveTarget::Setting(structure)), original);
    assert_ne!(
        pixels(&p, Rect(422, 108, 352, 38)),
        opened,
        "the draft value is shown"
    );
    p.events(&[ESC]);
    assert_eq!(p.app.readout_target(), None);
    assert_eq!(edit_border(&p, 420), 0, "cancel closes it");
    assert_eq!(
        p.app.value(&p.app.catalog[structure]),
        original,
        "cancel restores the value"
    );
}

#[test]
fn knob_numbers_stay_clear_of_the_pointer_on_the_space_face() {
    // module-return-0-1-enter.png: Delay Time 300 read as "-300": a radial
    // dash level with the number. A numbered dial now marks its position with
    // a round handle on the ring, apart from the number, which keeps its size.
    let mut p = modules();
    open(&mut p, 9);
    assert_eq!(p.app.current_plug(), Some(Plug::Space));
    to_bar(&mut p);
    let time = p.app.setting_index("post_delay_time");
    // 300 ms sits level at 9 o'clock, 1660 ms at 3 o'clock.
    for ms in [300., 1000., 1660., 2000.] {
        p.app.set(time, ms);
        p.events(&[]);
        let hit = p
            .app
            .hits
            .iter()
            .find(|h| h.a == Action::PatchItem(Item::Setting(time)))
            .expect("Delay Time drawn")
            .r;
        // fx_big's target is (x - r - 14, y - r - 32, 2r + 28, 2r + 68).
        let r = (hit.2 - 28) as f32 / 2.;
        let (cx, cy) = ((hit.0 + 14) as f32 + r, (hit.1 + 32) as f32 + r);
        // Bright, neutral pixels: the marker and the number (both INK).
        let mut marker = vec![];
        let mut digits = vec![];
        for y in (cy - r - 5.) as i32..=(cy + r + 5.) as i32 {
            for x in (cx - r - 5.) as i32..=(cx + r + 5.) as i32 {
                let i = ((y * 800 + x) * 4) as usize;
                let c = &p.painter.pixels[i..i + 3];
                let (lo, hi) = (*c.iter().min().unwrap(), *c.iter().max().unwrap());
                if hi - lo > 30 || c.iter().map(|v| *v as u32).sum::<u32>() < 150 {
                    continue;
                }
                let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                if d >= r - 6. && d <= r + 4. {
                    marker.push((x as f32 - cx, y as f32 - cy));
                } else if d < r - 8. {
                    digits.push((x as f32 - cx, y as f32 - cy));
                }
            }
        }
        assert!(!marker.is_empty() && !digits.is_empty(), "{ms} ms drawn");
        let gap = marker
            .iter()
            .flat_map(|a| {
                digits
                    .iter()
                    .map(move |b| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt())
            })
            .fold(f32::MAX, f32::min);
        assert!(gap >= 5., "{ms} ms: marker {gap:.1} px from the number");
        // Round, not a dash: as wide across the radius as along it.
        let (mx, my) = marker.iter().fold((0., 0.), |(x, y), m| (x + m.0, y + m.1));
        let a = my.atan2(mx);
        let across: Vec<f32> = marker
            .iter()
            .map(|m| -m.0 * a.sin() + m.1 * a.cos())
            .collect();
        let width = across.iter().cloned().fold(f32::MIN, f32::max)
            - across.iter().cloned().fold(f32::MAX, f32::min);
        assert!(width >= 5., "{ms} ms: a round marker, {width:.1} px across");
    }
}

#[test]
fn readouts_carry_units_and_show_edits_while_a_source_is_armed() {
    let mut p = modules();
    open(&mut p, 2);
    // Units as the dials show them; a pitch stays a note name.
    let structure = p.app.setting_index("rings_structure");
    assert!(p.app.rack_readout_value(structure).ends_with(" %"));
    let pitch = p.app.setting_index("rings_note");
    assert!(!p.app.rack_readout_value(pitch).contains('%'));
    let rate = p.app.setting_index("motion_tides_rate");
    assert!(p.app.rack_readout_value(rate).ends_with(" Hz"));
    let delay = p.app.setting_index("post_delay_time");
    p.app.set(delay, 300.);
    assert_eq!(p.app.rack_readout_value(delay), "300 ms");
    // Scatter's T1 armed on its face jumps to Resonate 1; Structure edited:
    // the edit reads out (armed-number-trigger: live=1 with no value on the
    // device).
    open(&mut p, 4);
    focus(&mut p, Item::MotionSource(12));
    p.events(&[PRESS]);
    assert_eq!(p.app.motion_ui.armed, Some(12));
    assert_eq!(p.app.current_plug(), Some(Plug::Resonate(1)));
    focus(&mut p, Item::Setting(structure));
    p.events(&[PRESS]);
    assert_eq!(p.app.readout_target(), Some(LiveTarget::Setting(structure)));
    assert!(
        edit_border(&p, 420) > 200,
        "Structure's readout while T1 is armed"
    );
    p.events(&[ESC]);
    assert_eq!(p.app.readout_target(), None);
    // Drift 1 armed: a depth being edited keeps the source's own readout.
    let mut p = modules();
    open(&mut p, 3);
    focus(&mut p, Item::MotionSource(0));
    p.events(&[PRESS]);
    assert_eq!(p.app.motion_ui.armed, Some(0));
    focus(&mut p, Item::Setting(structure));
    p.events(&[PRESS]);
    assert!(p.app.motion_ui.route_grab.is_some(), "a depth edit");
    assert_eq!(edit_border(&p, 420) + edit_border(&p, 24), 0);
    // The connection readout sits in the footer strip slot.
    let source = pixels(&p, Rect(252, 430, 340, 1))
        .chunks(4)
        .filter(|c| c[0] > 90 && c[0] > c[1] + 30 && c[1] > c[2] + 25)
        .count();
    assert!(source > 200, "the source's depth readout stays");
}

#[test]
fn a_stopped_voice_level_is_shown_unavailable_and_is_not_a_stop() {
    // Native set_voice_vol changes a voice only while it plays; its level
    // (velos) does not exist otherwise. Voices 2 and 4 stopped here.
    let mut p = Panel::new();
    p.app.open_patch_page(VOICES, None);
    p.app.test_voices_playing = Some([true, false, true, false]);
    let level =
        |p: &Panel, n: usize| Item::Setting(p.app.setting_index(&format!("voice{n}_volume")));
    let items = p.app.page_items(VOICES);
    assert!(items.contains(&level(&p, 1)) && items.contains(&level(&p, 3)));
    assert!(!items.contains(&level(&p, 2)) && !items.contains(&level(&p, 4)));
    assert_eq!(
        &faders(&p)[..6],
        ["voice1_volume", "", "voice3_volume", "", "root", "range"],
        "a stopped voice's fader binds nothing"
    );
    p.events(&[]);
    let target = |p: &Panel, item: Item| p.app.hits.iter().any(|h| h.a == Action::PatchItem(item));
    assert!(target(&p, level(&p, 1)) && !target(&p, level(&p, 2)));
    // Focus on a Level when its voice stops moves to that voice's Pitch.
    p.app.test_voices_playing = Some([true; 4]);
    let two = level(&p, 2);
    p.app.set_page_focus(two);
    p.app.test_voices_playing = Some([true, false, true, true]);
    p.app.settle_voice_focus();
    assert_eq!(
        p.app.patch_active(),
        Item::Setting(p.app.setting_index("voice2_pitch"))
    );
    // All playing: every level is a stop again, bound to its fader.
    p.app.test_voices_playing = Some([true; 4]);
    assert!(p.app.page_items(VOICES).contains(&level(&p, 4)));
    assert_eq!(faders(&p)[3], "voice4_volume");
}
