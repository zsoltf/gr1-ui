//! Real dispatcher/rendering journeys, with disposable desktop synth state.
use super::{panel_tests::Panel, patch_root::*, *};
fn open() -> Panel {
    let mut p = patch_menu::tests::modules();
    patch_menu::tests::open(&mut p, 11);
    p
}
/// Turn onto `item`, reaching Chain, a station's actions or a face first.
fn focus(p: &mut Panel, item: Item) {
    patch_menu::tests::focus(p, item);
}
fn shot(p: &mut Panel, name: &str) {
    p.app.render(&mut p.painter);
    if matches!(name, "parallel-loaded" | "dual-loaded" | "dual-edit") {
        assert!(
            p.app
                .audio_ui
                .canvas
                .borrow()
                .as_ref()
                .unwrap()
                .station_labels_clear(),
            "{name}: chips and forward cables must leave station names/programs clear"
        );
    }
    if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR").filter(|_| {
        matches!(
            name,
            "parallel-loaded" | "dual-loaded" | "dual-edit" | "preview-3"
        )
    }) {
        let path = std::path::PathBuf::from(dir);
        let brightness = p.app.appearance.brightness;
        p.app.appearance.brightness = 100;
        p.app.render(&mut p.painter);
        p.painter
            .png(&path.join(format!("chain-{name}.png")))
            .unwrap();
        p.app.appearance.brightness = brightness;
        p.app.render(&mut p.painter);
    }
}
/// The chooser position of a chain, by its identity.
fn index(p: &Panel, id: &str) -> u8 {
    let choices = p.app.audio_ui.chain.choices.as_ref().unwrap();
    let at = choices.iter().position(|e| e.id == id).unwrap();
    let from = match p.app.patch_active() {
        Item::ChainEntry(n) => n,
        _ => 0,
    };
    (at as i32 - from as i32) as i8 as u8
}
fn load(p: &mut Panel, id: &str) {
    focus(p, Item::Chain(0));
    p.events(&[(7, 0)]);
    let n = index(p, &format!("factory-{id}"));
    p.events(&[(5, n), (7, 0)]);
}
#[test]
fn chain_preview_live_edit_and_unused_inventory_returns() {
    let mut p = open();
    let before = p.app.shared.clone();
    shot(&mut p, "linear");
    focus(&mut p, Item::Chain(0));
    p.events(&[(7, 0)]);
    for n in 0..crate::effect_chain::factories(&before).len() {
        if n > 0 {
            p.events(&[(5, 1)]);
        }
        shot(&mut p, &format!("preview-{n}"));
        if p.app.audio_graph().enabled {
            assert!(
                p.app
                    .audio_ui
                    .canvas
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .station_labels_clear(),
                "preview {n}: station names/programs must stay clear"
            );
        }
        assert_eq!(p.app.shared, before);
    }
    p.events(&[(14, 0)]);
    assert_eq!(p.app.shared, before);
    load(&mut p, "parallel-space");
    shot(&mut p, "parallel-loaded");
    load(&mut p, "dual-resonators");
    shot(&mut p, "dual-loaded");
    focus(&mut p, Item::AudioNode(2));
    shot(&mut p, "dual-edit");
    load(&mut p, "parallel-space");
    let parallel = p.app.shared.clone();
    let ids = parallel.graph.as_ref().unwrap().numberz.clone();
    load(&mut p, "parallel-space");
    assert_eq!(p.app.shared.graph.as_ref().unwrap().numberz, ids);
    assert!(!p.app.audio_items().contains(&Item::AudioNode(2)));
    shot(&mut p, "edit");
    focus(&mut p, Item::AudioNode(6));
    p.events(&[(7, 0)]);
    shot(&mut p, "connections");
    focus(&mut p, Item::AudioConn(6, 8));
    p.events(&[(7, 0), (5, 25)]);
    shot(&mut p, "level-edit");
    p.events(&[(14, 0)]);
    assert_eq!(p.app.shared, parallel);
    p.events(&[(14, 0)]);
    focus(&mut p, Item::Chain(5));
    p.events(&[(7, 0)]);
    shot(&mut p, "existing");
    focus(&mut p, Item::AudioShelf(2));
    p.events(&[(7, 0)]);
    shot(&mut p, "unused-connections");
    p.events(&[(14, 0)]);
    assert!(p.app.audio_ui.chain.existing);
    p.events(&[(14, 0)]);
    assert!(
        !p.app.audio_items().contains(&Item::Chain(4)),
        "nothing changed, so there is nothing to revert"
    );
    assert_eq!(p.app.shared, parallel);
    load(&mut p, "linear");
    let linear = p.app.shared.clone();
    focus(&mut p, Item::Chain(0));
    p.events(&[(7, 0)]);
    assert_eq!(
        p.app.audio_ui.chain.choices.as_ref().unwrap().len(),
        crate::effect_chain::factories(&p.app.shared).len(),
        "returning to Linear must not invent Saved routing from the previous factory graph"
    );
    p.events(&[(14, 0)]);
    assert!(!linear.graph.as_ref().unwrap().enabled);
    focus(&mut p, Item::AudioNode(1));
    p.events(&[(7, 0)]);
    focus(&mut p, Item::AudioConn(1, 3));
    p.events(&[(7, 0), (5, 35)]);
    assert!(p.app.shared.graph.as_ref().unwrap().enabled);
    shot(&mut p, "linear-first-mutation");
    p.events(&[(14, 0)]);
    assert_eq!(
        p.app.shared, linear,
        "cancel restores fixed route, settings and metadata exactly"
    );
    p.events(&[(14, 0)]);
    assert!(!p.app.audio_items().contains(&Item::Chain(4)));
    // A real change shows Revert, which restores the fixed chain exactly.
    focus(&mut p, Item::AudioNode(4));
    p.events(&[(7, 0)]);
    focus(&mut p, Item::AudioDetail(8));
    p.events(&[(7, 0)]);
    assert!(p.app.shared.graph.as_ref().unwrap().enabled);
    assert!(
        p.app.audio_graph().pair_routes(3, 5).len() == 2,
        "Breathe joins Grime"
    );
    shot(&mut p, "linear-taken-out");
    focus(&mut p, Item::Chain(4));
    p.events(&[(7, 0)]);
    assert_eq!(p.app.shared, linear);
    assert_eq!(p.app.patch_active(), Item::Chain(0));
}
#[test]
fn chain_save_name_collision_cancel_replace_and_disk_load() {
    let dir = std::env::temp_dir().join(format!(
        "gr1-chain-ui-{}",
        crate::effect_chain::new_identity()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = open();
    p.app.audio_ui.chain.directory = Some(dir.clone());
    load(&mut p, "parallel-space");
    focus(&mut p, Item::Chain(2));
    p.events(&[(7, 0)]);
    shot(&mut p, "save-name");
    p.events(&[(14, 0)]);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    focus(&mut p, Item::Chain(2));
    p.events(&[(7, 0)]);
    if let Some(overlay::Layer::Name(n)) = p.app.files_ui.layers.last_mut() {
        n.chars.clear();
        n.cursor = 0;
    } else {
        panic!("name overlay absent");
    }
    assert!(p.app.name_text("My Space"));
    p.events(&[(2, 0)]);
    assert!(!p.app.overlay_active());
    let file = dir.join("My Space.json");
    let bytes = std::fs::read(&file).unwrap();
    let entry = crate::effect_chain::Entry::load(&file).unwrap();
    shot(&mut p, "saved");
    focus(&mut p, Item::Chain(2));
    p.events(&[(7, 0), (2, 0)]);
    shot(&mut p, "replace-cancel");
    assert!(matches!(
        p.app.files_ui.layers.last(),
        Some(overlay::Layer::Confirm(_))
    ));
    p.events(&[(14, 0), (14, 0)]);
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    p.app.shared.post.set("post_drive", 47.).unwrap();
    focus(&mut p, Item::Chain(2));
    p.events(&[(7, 0), (2, 0), (5, 1)]);
    shot(&mut p, "replace-selected");
    p.events(&[(7, 0)]);
    assert!(!p.app.overlay_active());
    let replaced = crate::effect_chain::Entry::load(&file).unwrap();
    assert_eq!(replaced.id, entry.id);
    assert_eq!(replaced.preset.post.get("post_drive"), Some(47.));
    load(&mut p, "serial-echo");
    focus(&mut p, Item::Chain(0));
    p.events(&[(7, 0)]);
    let index = p
        .app
        .audio_ui
        .chain
        .choices
        .as_ref()
        .unwrap()
        .iter()
        .position(|e| e.id == entry.id)
        .unwrap();
    p.events(&[(5, index as u8)]);
    shot(&mut p, "user-preview");
    p.events(&[(7, 0)]);
    assert_eq!(p.app.shared.post.get("post_drive"), Some(47.));
    shot(&mut p, "user-loaded");
    let a_id = p.app.shared.chain.mappings[&entry.id][&9];
    let factory_id = p.app.shared.chain.mappings["factory-parallel-space"][&9];
    assert_ne!(
        a_id, factory_id,
        "Save as must not alias the factory instance"
    );
    let a_block = p
        .app
        .shared
        .graph
        .as_ref()
        .unwrap()
        .numberz
        .iter()
        .find(|n| n.id == a_id)
        .unwrap()
        .clone();
    focus(&mut p, Item::Chain(2));
    p.events(&[(7, 0)]);
    if let Some(overlay::Layer::Name(n)) = p.app.files_ui.layers.last_mut() {
        n.chars.clear();
        n.cursor = 0;
    }
    assert!(p.app.name_text("Second Space"));
    p.events(&[(2, 0)]);
    let b = crate::effect_chain::Entry::load(&dir.join("Second Space.json")).unwrap();
    assert!(p.app.shared.chain.mappings[&b.id].is_empty());
    focus(&mut p, Item::Chain(0));
    p.events(&[(7, 0)]);
    let index = p
        .app
        .audio_ui
        .chain
        .choices
        .as_ref()
        .unwrap()
        .iter()
        .position(|e| e.id == b.id)
        .unwrap();
    p.events(&[(5, index as u8), (7, 0)]);
    let b_id = p.app.shared.chain.mappings[&b.id][&9];
    assert_ne!(a_id, b_id);
    assert_ne!(factory_id, b_id);
    assert_eq!(
        p.app
            .shared
            .graph
            .as_ref()
            .unwrap()
            .numberz
            .iter()
            .find(|n| n.id == a_id)
            .unwrap(),
        &a_block
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn chain_add_remove_controls_returns_and_failed_io_preserve_state() {
    let dir = std::env::temp_dir().join(format!(
        "gr1-chain-failure-{}",
        crate::effect_chain::new_identity()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = open();
    p.app.audio_ui.chain.directory = Some(dir.clone());
    load(&mut p, "parallel-space");
    let mut original = p.app.shared.clone();
    original
        .motion
        .instances
        .push(crate::motion::InstanceRoute {
            node: 9,
            target: 36,
            source: 0,
            amount: 0.3,
        });
    p.app.write_shared(original.clone());
    focus(&mut p, Item::AudioNode(9));
    shot(&mut p, "focused-fx");
    p.events(&[(7, 0)]);
    focus(&mut p, Item::AudioDetail(4));
    p.events(&[(7, 0)]);
    assert_eq!(p.app.audio_ui.instance, Some(9));
    shot(&mut p, "fx-controls");
    assert_eq!(
        p.app.patch_active(),
        Item::ChainButton(9),
        "Controls returns to FX 2's face"
    );
    focus(&mut p, Item::AudioRemove(9));
    p.events(&[(7, 0), (5, 1), (7, 0)]);
    assert!(!p
        .app
        .shared
        .graph
        .as_ref()
        .unwrap()
        .numberz
        .iter()
        .any(|n| n.id == 9));
    focus(&mut p, Item::Chain(4));
    p.events(&[(7, 0)]);
    assert_eq!(
        p.app.shared, original,
        "Revert restores removed block and its own CV routes"
    );
    focus(&mut p, Item::AudioAdd);
    super::audio_add::tests::place_unconnected(&mut p);
    let added = p.app.shared.graph.as_ref().unwrap().next_id - 1;
    assert_eq!(p.app.patch_active(), Item::AudioShelf(added));
    shot(&mut p, "added-unconnected");
    p.events(&[(14, 0)]);
    // Escape keeps the change and what Revert restores; Select returns.
    patch_menu::tests::to_bar(&mut p);
    assert!(p.app.audio_ui.chain.edit.is_some());
    p.events(&[(7, 0)]);
    assert!(!p.app.audio_items().contains(&Item::AudioNode(added)));
    assert!(!p.app.audio_items().contains(&Item::AudioShelf(added)));
    focus(&mut p, Item::AudioAdd);
    super::audio_add::tests::place_unconnected(&mut p);
    let cancelled = p.app.shared.graph.as_ref().unwrap().next_id - 1;
    p.app
        .shared
        .motion
        .instances
        .push(crate::motion::InstanceRoute {
            node: cancelled,
            target: 36,
            source: 0,
            amount: 0.1,
        });
    p.events(&[(14, 0)]);
    focus(&mut p, Item::Chain(4));
    p.events(&[(7, 0)]);
    assert!(!p
        .app
        .shared
        .graph
        .as_ref()
        .unwrap()
        .numberz
        .iter()
        .any(|n| n.id == cancelled));
    assert!(!p
        .app
        .shared
        .motion
        .instances
        .iter()
        .any(|r| r.node == cancelled));
    assert!(p.app.shared.graph.as_ref().unwrap().next_id > cancelled);
    let before = p.app.shared.clone();
    std::fs::write(dir.join("broken.json"), b"broken").unwrap();
    focus(&mut p, Item::Chain(0));
    p.events(&[(7, 0)]);
    assert!(p.app.audio_ui.chain.choices.is_none());
    assert_eq!(p.app.shared, before);
    shot(&mut p, "load-error");
    p.app.audio_ui.chain.directory = Some(dir.join("broken.json"));
    focus(&mut p, Item::Chain(2));
    p.events(&[(7, 0), (2, 0)]);
    assert_eq!(p.app.shared, before);
    assert_eq!(std::fs::read(dir.join("broken.json")).unwrap(), b"broken");
    shot(&mut p, "save-error");
    p.events(&[(14, 0)]);
    focus(&mut p, Item::AudioNode(6));
    p.events(&[(7, 0)]);
    assert!(p.app.audio_ui.chain.edit.is_some());
    p.app.action(Action::Nav(0));
    assert!(
        p.app.audio_ui.chain.edit.is_some(),
        "Main keeps what Revert restores"
    );
    assert_eq!(p.app.tab, 0);
    shot(&mut p, "main-return");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn long_user_chain_preview_pans_without_loading_or_allocating() {
    let dir = std::env::temp_dir().join(format!(
        "gr1-chain-pan-{}",
        crate::effect_chain::new_identity()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = open();
    p.app.audio_ui.chain.directory = Some(dir.clone());
    let mut shared = p.app.shared.clone();
    let mut graph = crate::audio_graph::Graph::default();
    graph.routes.clear();
    let mut from = 0;
    for _ in 0..14 {
        let to = graph.add().unwrap();
        graph.replace_pair(from, to, &[(0, 0, 1.), (1, 1, 1.)]);
        from = to;
    }
    graph.replace_pair(from, 0, &[(0, 0, 1.), (1, 1, 1.)]);
    shared.graph = Some(graph);
    let entry = crate::effect_chain::Entry {
        id: "user-long".into(),
        name: "Long serial chain".into(),
        preset: crate::effect_chain::Preset::capture(&shared),
    };
    std::fs::write(
        dir.join("Long serial chain.json"),
        serde_json::to_vec(&entry.encode()).unwrap(),
    )
    .unwrap();
    let original = p.app.shared.clone();
    focus(&mut p, Item::Chain(0));
    p.events(&[(7, 0)]);
    let n = index(&p, "user-long");
    p.events(&[(5, n)]);
    let at = p.app.patch_active();
    shot(&mut p, "long-preview-start");
    p.app.shift = true; // substitute held Shift; encoder still traverses the production handler
    p.events(&[(5, 30)]);
    shot(&mut p, "long-preview-out");
    assert_eq!(p.app.shared, original);
    assert_eq!(p.app.patch_active(), at);
    p.events(&[(5, 226)]);
    shot(&mut p, "long-preview-grains");
    p.app.shift = false;
    p.events(&[(14, 0)]);
    assert_eq!(p.app.shared, original);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn revert_names_its_chain_survives_leaving_modules_and_ends_with_load_or_save() {
    let dir = std::env::temp_dir().join(crate::effect_chain::new_identity());
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = open();
    p.app.audio_ui.chain.directory = Some(dir.clone());
    load(&mut p, "parallel-space");
    assert!(p.app.audio_ui.chain.edit.is_none(), "a load starts afresh");
    let loaded = p.app.shared.clone();
    let control = p.app.setting_index("post_numberz_mix");
    // FX 1's station opens its stop with controls entered; edit Mix there.
    let edit = |p: &mut Panel| {
        focus(p, Item::AudioNode(6));
        p.events(&[(7, 0)]);
        assert_eq!(p.app.current_plug(), Some(patch_menu::Plug::Fv1(6)));
        patch_menu::tests::focus(p, Item::Setting(control));
        p.events(&[(7, 0), (5, 246), (7, 0)]);
    };
    edit(&mut p);
    let kept = p.app.shared.post.get("post_numberz_mix").unwrap();
    assert_ne!(loaded.post.get("post_numberz_mix"), Some(kept));
    // Leave Modules for Main, then come back: the change and Revert stay.
    p.app.action(Action::Nav(0));
    assert_eq!(p.app.tab, 0);
    assert!(p.app.audio_ui.chain.edit.is_some(), "leaving keeps Revert");
    p.events(&[(13, 0), (5, 255), (5, 1), (7, 0), (7, 0)]);
    assert!(p.app.on_chain());
    assert_eq!(p.app.shared.post.get("post_numberz_mix"), Some(kept));
    assert!(p.app.chain_header_items().contains(&Item::Chain(4)));
    assert_eq!(p.app.revert_target().as_deref(), Some("Parallel Space"));
    shot(&mut p, "revert-kept");
    // Escape to the bar and Shift+Patch keep it too.
    patch_menu::tests::to_bar(&mut p);
    p.events(&[(13, 0), (7, 0), (7, 0)]);
    assert!(p.app.chain_header_items().contains(&Item::Chain(4)));
    focus(&mut p, Item::Chain(4));
    p.events(&[(7, 0)]);
    assert_eq!(p.app.shared, loaded, "Revert restores the loaded chain");
    assert!(!p.app.chain_header_items().contains(&Item::Chain(4)));
    // Saving the chain ends it.
    edit(&mut p);
    patch_menu::tests::to_bar(&mut p);
    patch_menu::tests::focus(&mut p, Item::ChainTab);
    p.events(&[(7, 0)]);
    assert!(p.app.chain_header_items().contains(&Item::Chain(4)));
    p.app.chain_save_name("Kept mix");
    assert!(p.app.audio_ui.chain.edit.is_none(), "a save ends Revert");
    assert!(!p.app.chain_header_items().contains(&Item::Chain(4)));
    // Loading another chain ends it.
    edit(&mut p);
    patch_menu::tests::to_bar(&mut p);
    patch_menu::tests::focus(&mut p, Item::ChainTab);
    p.events(&[(7, 0)]);
    assert!(p.app.chain_header_items().contains(&Item::Chain(4)));
    load(&mut p, "serial-echo");
    assert!(p.app.audio_ui.chain.edit.is_none(), "a load ends Revert");
    assert!(!p.app.chain_header_items().contains(&Item::Chain(4)));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_saved_or_loaded_performance_ends_revert() {
    let mut p = open();
    load(&mut p, "parallel-space");
    focus(&mut p, Item::AudioNode(6));
    p.events(&[(7, 0)]);
    let control = p.app.setting_index("post_numberz_mix");
    patch_menu::tests::focus(&mut p, Item::Setting(control));
    p.events(&[(7, 0), (5, 246), (7, 0)]);
    assert!(p.app.audio_ui.chain.edit.is_some());
    p.app.action(Action::Nav(0));
    // The performance is saved (demo stand-in for the device's save).
    p.app.performance_shared[p.app.performance_slot] = p.app.shared.clone();
    p.events(&[]);
    assert!(p.app.audio_ui.chain.edit.is_none(), "saving ends Revert");
}

#[test]
fn breathe_preview_uses_its_own_settings_and_cancel_preserves_live_state() {
    let dir = std::env::temp_dir().join(crate::effect_chain::new_identity());
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = open();
    p.app.audio_ui.chain.directory = Some(dir.clone());
    p.app.shared.post.set("post_streams_l_mode", 0.).unwrap();
    let mut entry = crate::effect_chain::Entry {
        id: "user-breathe".into(),
        name: "Breathe Follow".into(),
        preset: crate::effect_chain::Preset::capture(&p.app.shared),
    };
    entry.preset.post.set("post_streams_l_mode", 2.).unwrap();
    std::fs::write(
        dir.join("Breathe.json"),
        serde_json::to_vec(&entry.encode()).unwrap(),
    )
    .unwrap();
    let original = p.app.shared.clone();
    focus(&mut p, Item::Chain(0));
    p.events(&[(7, 0)]);
    let n = index(&p, "user-breathe");
    p.events(&[(5, n)]);
    p.app.render(&mut p.painter);
    assert_eq!(p.app.node_subtitle(&p.app.audio_graph(), 3), "Follow");
    assert_eq!(p.app.shared, original);
    p.events(&[(14, 0)]);
    assert_eq!(p.app.node_subtitle(&p.app.audio_graph(), 3), "Comp");
    assert_eq!(p.app.shared, original);
    std::fs::remove_dir_all(dir).unwrap();
}
