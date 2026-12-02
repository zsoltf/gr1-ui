//! Envelope's real App/panel path; compiled DSP supplies its meter values.
use super::{panel_tests::Panel, patch_root::*, *};
pub(super) fn focus(p: &mut Panel, item: Item) {
    super::instance_tests::focus(p, item);
}
pub(super) fn module(p: &mut Panel, index: usize) {
    super::patch_menu::tests::open(p, index);
}
pub(super) fn setup() -> Panel {
    let mut p = Panel::new();
    p.events(&[(13, 0), (5, 1), (7, 0)]);
    module(&mut p, 12);
    assert_eq!(p.app.motion_ui.view, 5);
    let on = Item::Setting(p.app.setting_index("envelope_enabled"));
    focus(&mut p, on);
    p.events(&[(7, 0)]);
    focus(&mut p, Item::MotionSource(crate::follower::SOURCE));
    p.events(&[(7, 0)]);
    module(&mut p, 2);
    let on = Item::Setting(p.app.setting_index("rings_enabled"));
    focus(&mut p, on);
    p.events(&[(7, 0)]);
    let structure = Item::Setting(p.app.setting_index("rings_structure"));
    focus(&mut p, structure);
    p.events(&[(7, 0), (5, 25), (7, 0)]);
    assert_eq!(p.app.shared.motion.envelope.depth(0, 1), 25.);
    assert_eq!(p.app.shared.sound.get("rings_structure"), Some(35.));
    module(&mut p, 11);
    focus(&mut p, Item::AudioAdd);
    super::audio_add::tests::place_unconnected(&mut p);
    // The first kept route activates the editable chain; there is no mode toggle.
    for (from, to) in [(0, 9), (9, 0)] {
        focus(&mut p, Item::AudioOut(from, false));
        p.events(&[(7, 0)]);
        focus(
            &mut p,
            Item::AudioNode(if to == 0 {
                super::audio_canvas::OUTPUT
            } else {
                to
            }),
        );
        p.events(&[(7, 0), (7, 0), (14, 0)]);
    }
    focus(&mut p, Item::AudioNode(9));
    p.events(&[(7, 0)]);
    let on = Item::Setting(p.app.setting_index("post_numberz_enabled"));
    focus(&mut p, on);
    p.events(&[(7, 0)]);
    let mix = Item::Setting(p.app.setting_index("post_numberz_mix"));
    focus(&mut p, mix);
    p.events(&[(7, 0), (5, 246), (7, 0)]);
    assert_eq!(p.app.shared.motion.envelope.depth(9, 39), -10.);
    assert_eq!(
        p.app.shared.graph.as_ref().unwrap().numberz[0]
            .bank
            .get("post_numberz_mix"),
        Some(100.)
    );
    // FX 2's station opened its stop; Escape returns to it on the bar.
    p.events(&[(14, 0)]);
    assert_eq!(
        p.app.patch_active(),
        Item::PluginTab(super::patch_menu::Plug::Fv1(9))
    );
    focus(&mut p, Item::AudioNode(9));
    p
}
#[test]
#[ignore = "requires the matched public Envelope DSP library"]
fn compiled_envelope_panel_primary_instance_real_meter_and_disk_reopen() {
    let processor = crate::resonator::Processor::load(Path::new(
        &std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap(),
    ))
    .unwrap();
    let mut p = setup();
    let input = [16384., -16384.].repeat(1024);
    for _ in 0..16 {
        crate::resonator::publish_shared(
            p.app.shared.sound,
            [0.; 7],
            p.app.shared.motion.raw([0.; 12]),
            p.app.shared.post.raw(),
        );
        crate::resonator::publish_graph(&p.app.shared).unwrap();
        let out =
            unsafe { std::slice::from_raw_parts(processor.input(1024, input.as_ptr()), 2048) };
        assert!(out.iter().all(|v| v.is_finite()));
        p.app.motion_frame();
        std::thread::sleep(Duration::from_millis(34));
    }
    let (input, value, status) = crate::resonator::envelope_live().unwrap();
    assert_eq!(input, 0.5);
    assert!((value - 0.5).abs() < 0.0001);
    assert_eq!(status, 1);
    assert!((crate::resonator::live().unwrap().1[1] - 47.5).abs() < 0.01);
    module(&mut p, 12);
    p.events(&[]);
    assert_eq!(p.app.envelope_ui.live, crate::resonator::envelope_live());
    let reopened = crate::device::tests::matrix_disk_roundtrip(&p.app.shared);
    assert_eq!(reopened, p.app.shared);
    if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
        for theme in [Theme::Dark, Theme::White] {
            for brightness in [50, 100] {
                p.app.appearance.theme = theme;
                p.app.appearance.brightness = brightness;
                p.events(&[]);
                p.painter
                    .png(
                        &Path::new(&dir)
                            .join(format!("envelope-{}-{brightness}.png", theme.name())),
                    )
                    .unwrap();
            }
        }
    }
}
#[test]
fn envelope_all_destinations_inline_scoped_cancel_zero_missing_and_legacy_identity() {
    use crate::follower::{Tap, SOURCE};
    let mut p = setup();
    module(&mut p, 5);
    focus(&mut p, Item::FxMode(0, 1));
    p.events(&[(7, 0)]);
    let bases = (p.app.shared.sound, p.app.shared.post.clone());
    for target in 0..crate::motion::TARGET_COUNT {
        let post = target.saturating_sub(7);
        let m = if target < 7 {
            2
        } else if post >= 29 {
            8
        } else if post < 8 || post == 28 {
            5
        } else if (17..27).contains(&post) {
            6
        } else if post < 11 || post == 27 {
            7
        } else {
            9
        };
        module(&mut p, m);
        assert_eq!(p.app.motion_ui.armed, Some(SOURCE));
        let id = crate::motion::target_id(target).unwrap();
        let item = Item::Setting(p.app.setting_index(id));
        focus(&mut p, item);
        p.events(&[(7, 0)]);
        let previous = p.app.shared.motion.envelope.depth(0, target);
        p.events(&[(5, if target % 2 == 0 { 3 } else { 253 })]);
        assert_ne!(p.app.shared.motion.envelope.depth(0, target), previous);
        p.events(&[(14, 0)]);
        assert_eq!(p.app.shared.motion.envelope.depth(0, target), previous);
        p.events(&[(7, 0), (5, 2), (7, 0)]);
        assert_eq!(p.app.shared.motion.envelope.depth(0, target), previous + 2.);
        assert!(p.app.modulation_arcs(id).iter().any(|r| r.1 == BLUE));
    }
    assert_eq!((p.app.shared.sound, p.app.shared.post.clone()), bases);
    module(&mut p, 11);
    focus(&mut p, Item::AudioAdd);
    super::audio_add::tests::place_unconnected(&mut p);
    for node in [2, 9, 10] {
        let tile = if node == 9 {
            Item::AudioNode(node)
        } else {
            Item::AudioShelf(node)
        };
        focus(&mut p, tile);
        p.events(&[(7, 0)]);
        for target in if node == 2 {
            (0..7).collect::<Vec<_>>()
        } else {
            (36..40).collect()
        } {
            let item = Item::Setting(
                p.app
                    .setting_index(crate::motion::target_id(target).unwrap()),
            );
            focus(&mut p, item);
            let previous = p.app.shared.motion.envelope.depth(node, target);
            p.events(&[(7, 0), (5, 3), (7, 0)]);
            assert_eq!(
                p.app.shared.motion.envelope.depth(node, target),
                previous + 3.
            );
        }
        p.events(&[(28, 0)]);
        assert!(p.app.motion_ui.actions.is_none());
        p.events(&[(14, 0)]);
        if node == 9 {
            // A playing module's station opened its stop.
            assert_eq!(
                p.app.patch_active(),
                Item::PluginTab(super::patch_menu::Plug::Fv1(9))
            );
        } else {
            assert_eq!(p.app.patch_active(), Item::AudioDetail(4));
            p.events(&[(14, 0)]);
            assert_eq!(p.app.patch_active(), tile);
        }
    }
    p.app
        .assignment_input()
        .button(crate::panel::PATCH, true, false);
    p.app.poll_assignment();
    p.events(&[]);
    module(&mut p, 12);
    let item = Item::InstanceConnection(SOURCE, 10, 36);
    focus(&mut p, item);
    p.events(&[(7, 0), (5, 253)]);
    assert_eq!(p.app.shared.motion.envelope.depth(10, 36), 0.);
    assert!(p.app.page_items(RESONATOR).contains(&item));
    let mut s = p.app.shared.clone();
    s.motion.set_depth(1, 0, 13.).unwrap();
    p.app.write_shared(s);
    p.events(&[(14, 0)]);
    assert_eq!(p.app.shared.motion.envelope.depth(10, 36), 3.);
    assert_eq!(p.app.shared.motion.depth(1, 0), 13.);
    p.events(&[(7, 0), (5, 253), (7, 0)]);
    assert!(!p.app.page_items(RESONATOR).contains(&item));
    let item = Item::InstanceConnection(SOURCE, 9, 36);
    focus(&mut p, item);
    p.events(&[(7, 0), (5, 1)]);
    let mut s = p.app.shared.clone();
    s.graph.as_mut().unwrap().remove(9);
    s.motion.remove_instance(9);
    s.motion.envelope.tap = Tap::Node { node: 9, output: 0 };
    p.app.write_shared(s.clone());
    p.events(&[(5, 1), (14, 0)]);
    assert_eq!(p.app.shared, s);
    assert!(p
        .app
        .envelope_tap_name(s.motion.envelope.tap)
        .contains("Missing"));
    let reopened = crate::device::tests::matrix_disk_roundtrip(&p.app.shared);
    assert_eq!(reopened, p.app.shared);
    // Numeric legacy source8 is still invalid; Envelope lives in its own sparse namespace.
    assert_eq!(crate::motion::Route::default().source, 8);
    assert!(p.app.shared.motion.routes.iter().all(|r| r.source <= 8));
    module(&mut p, 12);
    focus(&mut p, Item::EnvelopeTap);
    p.events(&[(7, 0), (5, 129)]);
    assert_eq!(
        p.app.shared.motion.envelope.tap,
        Tap::Node { node: 9, output: 0 }
    );
    p.events(&[(14, 0)]);
    assert_eq!(
        p.app.shared.motion.envelope.tap,
        Tap::Node { node: 9, output: 0 }
    );
    p.events(&[(7, 0), (5, 129), (7, 0)]);
    assert_eq!(p.app.shared.motion.envelope.tap, Tap::Granular);
}
