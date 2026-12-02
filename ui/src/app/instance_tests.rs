//! Actual App/Painter/panel journeys for stable additional-instance modulation.
use super::{panel_tests::Panel, patch_root::*, *};
pub(super) fn focus(p: &mut Panel, item: Item) {
    super::routing_views::tests::prepare_focus(p, item);
    let items = p.app.page_items(p.app.patch_ui.page);
    let from = items
        .iter()
        .position(|i| *i == p.app.patch_active())
        .unwrap_or_else(|| {
            panic!(
                "active {:?} absent on page{}: {:?}",
                p.app.patch_active(),
                p.app.patch_ui.page,
                items
            )
        });
    let to = items.iter().position(|i| *i == item).unwrap_or_else(|| {
        panic!(
            "target {:?} absent on page{}: {:?}",
            item, p.app.patch_ui.page, items
        )
    });
    let delta = to as i32 - from as i32;
    for _ in 0..delta.abs() {
        p.events(&[(5, if delta > 0 { 1 } else { 255 })]);
    }
    assert_eq!(p.app.patch_active(), item);
}
fn module(p: &mut Panel, index: usize) {
    super::patch_menu::tests::open(p, index);
}
fn capture(p: &mut Panel, name: &str) {
    if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
        for theme in [Theme::Dark, Theme::White] {
            for brightness in [50, 100] {
                p.app.appearance.theme = theme;
                p.app.appearance.brightness = brightness;
                p.events(&[]);
                p.painter
                    .png(
                        &Path::new(&dir)
                            .join(format!("instance-{name}-{}-{brightness}.png", theme.name())),
                    )
                    .unwrap();
            }
        }
    }
}
pub(super) fn enter() -> Panel {
    let mut p = Panel::new();
    p.events(&[(13, 0), (5, 1), (7, 0)]);
    module(&mut p, 11);
    for _ in 0..2 {
        focus(&mut p, Item::AudioAdd);
        super::audio_add::tests::place_unconnected(&mut p);
    }
    p
}
#[test]
fn source_first_added_faces_all_pairs_scoped_cancel_inline_delete_and_reopen() {
    let mut p = enter();
    let bases = p.app.shared.clone();
    for source in 0..8 {
        module(&mut p, if source < 4 { 3 } else { 4 });
        focus(&mut p, Item::MotionSource(source));
        p.events(&[(7, 0)]);
        module(&mut p, 11);
        assert_eq!(
            p.app.motion_ui.armed,
            Some(source),
            "source survives matrix entry"
        );
        for node in [2, 9, 10] {
            let item = Item::AudioShelf(node);
            focus(&mut p, item);
            p.events(&[(7, 0), (7, 0)]);
            assert_eq!(p.app.audio_ui.instance, Some(node));
            assert_eq!(p.app.motion_ui.armed, Some(source));
            for target in if node == 2 {
                (0..7).collect::<Vec<_>>()
            } else {
                (36..40).collect()
            } {
                let id = crate::motion::target_id(target).unwrap();
                let setting = Item::Setting(p.app.setting_index(id));
                focus(&mut p, setting);
                p.events(&[(7, 0), (5, 3)]);
                assert_eq!(p.app.shared.motion.instance_depth(node, target, source), 3.);
                assert!(p.app.modulation_arcs(id).iter().any(|a| a.2));
                // An unrelated primary update survives Escape.
                let mut shared = p.app.shared.clone();
                shared.motion.set_depth(1, 7, 12.).unwrap();
                p.app.write_shared(shared);
                p.events(&[(14, 0)]);
                assert_eq!(p.app.shared.motion.instance_depth(node, target, source), 0.);
                assert_eq!(p.app.shared.motion.depth(1, 7), 12.);
                p.events(&[(7, 0), (5, 2)]);
                if source == 0 && (target == 6 || target == 39) {
                    capture(&mut p, &format!("node{node}-editing"));
                }
                p.events(&[(7, 0)]);
                assert_eq!(p.app.shared.motion.instance_depth(node, target, source), 2.);
            }
            p.events(&[(28, 0)]);
            assert!(p.app.motion_ui.actions.is_none());
            capture(&mut p, &format!("node{node}-source{source}"));
            p.events(&[(14, 0)]);
            assert_eq!(p.app.patch_active(), Item::AudioDetail(4));
            p.events(&[(14, 0)]);
            assert_eq!(p.app.patch_active(), item, "returns to actual caller");
        }
    }
    assert_eq!(p.app.shared.motion.instances.len(), 120);
    assert_eq!(p.app.shared.sound, bases.sound);
    assert_eq!(p.app.shared.post, bases.post);
    let graph = p.app.shared.graph.as_ref().unwrap();
    assert_eq!(graph.second, bases.graph.as_ref().unwrap().second);
    assert_eq!(graph.numberz, bases.graph.as_ref().unwrap().numberz);
    p.app.motion_ui.armed = None;
    module(&mut p, 3);
    let item = Item::InstanceConnection(0, 10, 36);
    focus(&mut p, item);
    p.events(&[(7, 0), (5, 254)]);
    assert_eq!(p.app.shared.motion.instance_depth(10, 36, 0), 0.);
    assert!(
        p.app.page_items(RESONATOR).contains(&item),
        "zero stays editable"
    );
    capture(&mut p, "source-inline-zero");
    p.events(&[(14, 0)]);
    assert_eq!(p.app.shared.motion.instance_depth(10, 36, 0), 2.);
    p.events(&[(7, 0), (5, 254), (7, 0)]);
    assert!(!p.app.page_items(RESONATOR).contains(&item));
    module(&mut p, 11);
    focus(&mut p, Item::AudioRemove(9));
    // Opens the confirmation on Cancel; turn to Remove, press.
    p.events(&[(7, 0), (5, 1), (7, 0)]);
    assert!(!p.app.shared.motion.instances.iter().any(|r| r.node == 9));
    focus(&mut p, Item::AudioAdd);
    super::audio_add::tests::place_unconnected(&mut p);
    assert_eq!(
        p.app
            .shared
            .graph
            .as_ref()
            .unwrap()
            .numberz
            .last()
            .unwrap()
            .id,
        11
    );
    let saved = crate::device::tests::matrix_disk_roundtrip(&p.app.shared);
    let mut reopened = Panel::new();
    reopened.app.write_shared(saved.clone());
    assert_eq!(reopened.app.shared, p.app.shared);
    let mut invalid = saved.encode();
    invalid["motion"]["instance_routes"][0]["node"] = serde_json::json!(999);
    assert!(crate::resonator::Shared::recall(&invalid, &Default::default()).is_err());
}
#[test]
fn secondary_trigger_own_mask_source_page_edit_and_configured_noise() {
    let mut p = enter();
    module(&mut p, 4);
    focus(&mut p, Item::MotionSource(13));
    p.events(&[(7, 0)]);
    module(&mut p, 11);
    focus(&mut p, Item::AudioShelf(2));
    p.events(&[(7, 0)]);
    focus(&mut p, Item::MotionTrigger);
    p.events(&[(7, 0)]);
    assert_eq!(p.app.shared.motion.second_trigger_mask, 2);
    assert_eq!(p.app.shared.motion.trigger_mask, 0);
    capture(&mut p, "trigger2");
    p.events(&[(14, 0)]);
    assert_eq!(p.app.shared.motion.second_trigger_mask, 0);
    p.events(&[(7, 0)]);
    p.app
        .assignment_input()
        .button(crate::panel::PATCH, true, false);
    p.app.poll_assignment();
    p.events(&[]);
    assert_eq!(p.app.shared.motion.second_trigger_mask, 2);
    p.app.motion_ui.armed = None;
    module(&mut p, 4);
    let item = Item::InstanceConnection(13, 2, super::motion_ui::TRIGGER_TARGET);
    focus(&mut p, item);
    p.events(&[(7, 0), (5, 255)]);
    assert_eq!(p.app.shared.motion.second_trigger_mask, 0);
    p.events(&[(14, 0)]);
    assert_eq!(p.app.shared.motion.second_trigger_mask, 2);
    capture(&mut p, "scatter-trigger2");
    for mode in [0., 1.] {
        p.app.open_module_page(7);
        p.app.shared.post.set("post_noise", 0.).unwrap();
        p.app.shared.post.set("post_noise_filter", mode).unwrap();
        p.events(&[]);
        capture(&mut p, if mode == 0. { "grime-lp0" } else { "grime-bp0" });
    }
}

#[test]
fn removed_inline_instance_never_reappears_on_late_turn_or_cancel() {
    for late_turn in [false, true] {
        let mut p = enter();
        p.app
            .shared
            .motion
            .set_instance_depth(9, 36, 0, 17.)
            .unwrap();
        p.app
            .shared
            .motion
            .set_instance_depth(10, 36, 0, 21.)
            .unwrap();
        p.app.open_module_page(3);
        p.events(&[]);
        focus(&mut p, Item::InstanceConnection(0, 9, 36));
        p.events(&[(7, 0), (5, 2)]);
        let mut shared = p.app.shared.clone();
        shared.graph.as_mut().unwrap().remove(9);
        shared.motion.remove_instance(9);
        shared.motion.set_depth(1, 3, 9.).unwrap();
        p.app.write_shared(shared.clone());
        if late_turn {
            p.events(&[(5, 1)]);
        }
        p.events(&[(14, 0)]);
        assert_eq!(p.app.shared, shared);
        assert!(crate::resonator::Shared::recall(&shared.encode(), &Default::default()).is_ok());
    }
}

#[test]
fn fresh_secondary_patches_without_first_adding_an_effect_or_changing_a_base() {
    let mut p = Panel::new();
    p.events(&[(13, 0), (5, 1), (7, 0)]);
    assert!(p.app.shared.graph.is_none());
    module(&mut p, 3);
    focus(&mut p, Item::MotionSource(0));
    p.events(&[(7, 0)]);
    module(&mut p, 11);
    focus(&mut p, Item::AudioShelf(2));
    p.events(&[(7, 0)]);
    assert!(
        p.app.shared.graph.is_none(),
        "browsing does not write a graph"
    );
    let setting = Item::Setting(p.app.setting_index("rings_structure"));
    focus(&mut p, setting);
    p.events(&[(7, 0), (5, 5), (7, 0)]);
    assert_eq!(p.app.shared.motion.instance_depth(2, 1, 0), 5.);
    assert!(!p.app.shared.graph.as_ref().unwrap().enabled);
    assert_eq!(
        p.app.shared.graph.as_ref().unwrap().second,
        Default::default()
    );
    assert!(crate::resonator::Shared::recall(&p.app.shared.encode(), &Default::default()).is_ok());
}
