//! Editing journeys through the production panel dispatcher and Painter.
//! Demo parameters substitute for native-engine readback; no device is loaded.
use super::panel_tests::Panel;
use super::patch_root::{self, Item};
use super::*;
const PRESS: (u8, u8) = (7, 0);
const ESC: (u8, u8) = (14, 0);
fn turn(p: &mut Panel, delta: i32) {
    if delta != 0 {
        p.events(&[(5, delta as i8 as u8)]);
    }
}
fn patch(page: usize, view: usize, mode: usize, effect: usize) -> Panel {
    let mut p = Panel::new();
    p.app.demo_clock = Some(0.);
    for (id, value) in [("sample_mode", mode as f32), ("fx_type", effect as f32)] {
        let i = p.app.setting_index(id);
        p.app.set(i, value);
    }
    p.events(&[(13, 0)]);
    if matches!(
        page,
        patch_root::RESONATOR | patch_root::FILTERS | patch_root::AUDIO_MATRIX
    ) {
        let tab = if page == patch_root::AUDIO_MATRIX {
            11
        } else if page == patch_root::FILTERS {
            if view == 0 {
                1
            } else {
                match view {
                    4 => 9,
                    5 => 8,
                    _ => 4 + view,
                }
            }
        } else {
            match view {
                0 => 2,
                1 => 3,
                _ => 4,
            }
        };
        p.events(&[(5, 1), PRESS]);
        patch_menu::tests::open(&mut p, tab);
    } else {
        let at = patch_menu::TOP_PAGES
            .iter()
            .position(|p| *p == page)
            .unwrap();
        p.events(&[(5, at as u8), PRESS]);
    }
    p
}
fn control_area(p: &Panel, item: Item) -> Rect {
    let boxes: Vec<_> = p
        .app
        .hits
        .iter()
        .filter(|h| h.a == Action::PatchItem(item))
        .map(|h| h.r)
        .collect();
    let x = boxes.iter().map(|r| r.0).min().unwrap();
    let y = boxes.iter().map(|r| r.1).min().unwrap();
    let right = boxes.iter().map(|r| r.0 + r.2).max().unwrap();
    let bottom = boxes.iter().map(|r| r.1 + r.3).max().unwrap();
    Rect(x, y, right - x, bottom - y)
}
fn check(ok: bool, label: &str, failures: &mut Vec<String>, p: &Panel) {
    if !ok {
        failures.push(label.into());
        if let Some(folder) = std::env::var_os("GR1_EDIT_CAPTURE") {
            let path = std::path::PathBuf::from(folder)
                .join(format!("{}.png", label.replace(['/', ':', ' '], "-")));
            p.painter.png(&path).unwrap();
        }
    }
}
#[test]
fn every_patch_setting_edits_visibly_applies_cancels_and_returns() {
    let mut failures = vec![];
    let mut count = 0;
    let mut contexts: Vec<_> = (1..patch_root::PAGES.len())
        .filter(|p| !matches!(*p, patch_root::RESONATOR | patch_root::FILTERS))
        .map(|page| (page, 0, 0, 0))
        .collect();
    contexts.extend((0..3).map(|view| (patch_root::RESONATOR, view, 0, 0)));
    contexts.extend((1..=5).map(|view| (patch_root::FILTERS, view, 0, 0)));
    contexts.push((patch_root::PLAY, 0, 2, 0));
    contexts.extend((1..5).map(|fx| (patch_root::FX, 0, 0, fx)));
    for (page, view, mode, effect) in contexts {
        let initial = patch(page, view, mode, effect);
        let ids: Vec<_> = initial
            .app
            .page_items(page)
            .into_iter()
            .filter_map(|item| {
                // The FX program opens its bank picker; its own test
                // covers browsing, keeping and restoring.
                if let Item::Setting(i) = item {
                    Some(initial.app.catalog[i].id.clone())
                        .filter(|id| id != crate::numberz::PROGRAM)
                } else {
                    None
                }
            })
            .collect();
        for id in ids {
            let mut p = patch(page, view, mode, effect);
            let index = p.app.setting_index(&id);
            let item = Item::Setting(index);
            let items = p.app.page_items(page);
            let from = items
                .iter()
                .position(|i| *i == p.app.patch_active())
                .unwrap();
            let to = items.iter().position(|i| *i == item).unwrap();
            turn(&mut p, to as i32 - from as i32);
            let name = format!("page{page}-view{view}-mode{mode}-fx{effect}-{id}");
            check(
                p.app.patch_active() == item,
                &format!("{name}-focus"),
                &mut failures,
                &p,
            );
            let area = control_area(&p, item);
            let original = p.app.get(&id);
            let kind = p.app.catalog[index].kind.clone();
            match kind {
                Kind::Toggle => {
                    let before = p.painter.save(area);
                    p.events(&[PRESS]);
                    check(
                        p.app.get(&id) != original,
                        &format!("{name}-toggle"),
                        &mut failures,
                        &p,
                    );
                    check(
                        p.painter.save(area) != before,
                        &format!("{name}-toggle-pixels"),
                        &mut failures,
                        &p,
                    );
                    p.events(&[PRESS]);
                    check(
                        p.app.get(&id) == original,
                        &format!("{name}-toggle-back"),
                        &mut failures,
                        &p,
                    );
                }
                Kind::Choice(options) => {
                    p.events(&[PRESS]);
                    for step in 1..=options.len() {
                        let before = p.painter.save(area);
                        turn(&mut p, 1);
                        check(
                            p.app.get(&id) == original,
                            &format!("{name}-draft-not-applied"),
                            &mut failures,
                            &p,
                        );
                        check(
                            p.painter.save(area) != before,
                            &format!("{name}-option{step}-pixels"),
                            &mut failures,
                            &p,
                        );
                    }
                    p.events(&[ESC]);
                    check(
                        p.app.get(&id) == original && p.app.patch_ui.choice.is_none(),
                        &format!("{name}-cancel"),
                        &mut failures,
                        &p,
                    );
                    p.events(&[PRESS]);
                    turn(&mut p, 1);
                    p.events(&[PRESS]);
                    check(
                        p.app.get(&id) == (original + 1.).rem_euclid(options.len() as f32),
                        &format!("{name}-apply"),
                        &mut failures,
                        &p,
                    );
                }
                Kind::Number { min, max, step, .. } => {
                    // The range an edit can reach: a voice slider plays Root
                    // to Root + Range; splits stay ordered.
                    let (min, max) = {
                        let index = p.app.setting_index(&id);
                        let (lo, hi, _) = p.app.target_range(LiveTarget::Setting(index));
                        let (lo, hi) = (lo.max(min), hi.min(max));
                        match id.as_str() {
                            "split1" => (lo, hi.min(p.app.get("split2"))),
                            "split2" => (lo.max(p.app.get("split1")), hi),
                            _ => (lo, hi),
                        }
                    };
                    let delta = if original + 3. * step <= max { 3 } else { -3 };
                    p.events(&[PRESS]);
                    let before = p.painter.save(area);
                    turn(&mut p, delta);
                    let next = p.app.get(&id);
                    check(
                        next != original && next >= min && next <= max,
                        &format!("{name}-number"),
                        &mut failures,
                        &p,
                    );
                    check(
                        p.painter.save(area) != before,
                        &format!("{name}-number-pixels"),
                        &mut failures,
                        &p,
                    );
                    p.events(&[ESC]);
                    check(
                        (p.app.get(&id) - original).abs() < 0.0001,
                        &format!("{name}-cancel"),
                        &mut failures,
                        &p,
                    );
                    p.events(&[PRESS]);
                    turn(&mut p, delta);
                    let next = p.app.get(&id);
                    p.events(&[PRESS]);
                    check(
                        p.app.get(&id) == next && p.app.live.is_none(),
                        &format!("{name}-apply"),
                        &mut failures,
                        &p,
                    );
                    p.events(&[(22, 0)]);
                    check(
                        (p.app.get(&id) - min).abs() < 0.001,
                        &format!("{name}-Position-min"),
                        &mut failures,
                        &p,
                    );
                    let low = p.painter.save(area);
                    p.events(&[(22, 255)]);
                    check(
                        (p.app.get(&id) - max).abs() < 0.001 && p.painter.save(area) != low,
                        &format!("{name}-Position-max-pixels"),
                        &mut failures,
                        &p,
                    );
                }
            }
            check(
                p.app.patch_grabbed().is_none(),
                &format!("{name}-released"),
                &mut failures,
                &p,
            );
            // Editing does not move encoder focus onto a different field.
            check(
                p.app.patch_active() == item,
                &format!("{name}-return-focus"),
                &mut failures,
                &p,
            );
            count += 1;
        }
    }
    eprintln!(
        "EDIT AUDIT: {count} Patch setting contexts; {} failures: {failures:#?}",
        failures.len()
    );
    assert!(failures.is_empty(), "editing failures listed above");
}

#[test]
fn record_and_sample_settings_edit_visibly_and_keep_or_cancel() {
    use super::sample_root::{Field, Page};
    let mut failures = vec![];
    let mut count = 0;
    for page in Page::ALL {
        for (at, field) in page.fields().iter().copied().enumerate() {
            let Field::Setting(id) = field else { continue };
            let mut p = Panel::new();
            p.app.demo_clock = Some(0.);
            p.events(&[(15, 0)]);
            if page == Page::Sample {
                p.events(&[ESC, (5, 1), PRESS]);
            }
            turn(&mut p, at as i32);
            assert_eq!(p.app.sample_field(), field);
            let index = p.app.setting_index(id);
            let original = p.app.get(id);
            let area = super::sample_draw::field_rect(page, field);
            let label = format!("{page:?}-{id}");
            let kind = p.app.catalog[index].kind.clone();
            if matches!(kind, Kind::Toggle) {
                let before = p.painter.save(area);
                p.events(&[PRESS]);
                check(
                    p.app.get(id) != original && p.painter.save(area) != before,
                    &format!("{label}-toggle"),
                    &mut failures,
                    &p,
                );
                p.events(&[PRESS]);
                check(
                    p.app.get(id) == original,
                    &format!("{label}-toggle-back"),
                    &mut failures,
                    &p,
                );
            } else {
                let delta = match kind {
                    Kind::Number { max, step, .. } if original + 3. * step > max => -3,
                    _ => 1,
                };
                p.events(&[PRESS]);
                let before = p.painter.save(area);
                turn(&mut p, delta);
                check(
                    p.painter.save(area) != before,
                    &format!("{label}-draft-pixels"),
                    &mut failures,
                    &p,
                );
                check(
                    p.app.sample_ui.grab.is_some_and(|g| g.draft != g.original),
                    &format!("{label}-draft"),
                    &mut failures,
                    &p,
                );
                let staged = matches!(kind, Kind::Choice(_)) || id == "sample_size";
                check(
                    (p.app.get(id) == original) == staged,
                    &format!("{label}-live-or-staged"),
                    &mut failures,
                    &p,
                );
                p.events(&[ESC]);
                check(
                    (p.app.get(id) - original).abs() < 0.0001 && p.app.sample_ui.grab.is_none(),
                    &format!("{label}-cancel"),
                    &mut failures,
                    &p,
                );
                p.events(&[PRESS]);
                turn(&mut p, delta);
                let draft = p.app.sample_ui.grab.unwrap().draft;
                p.events(&[PRESS]);
                check(
                    (p.app.get(id) - draft).abs() < 0.0001 && p.app.sample_ui.grab.is_none(),
                    &format!("{label}-apply"),
                    &mut failures,
                    &p,
                );
            }
            assert_eq!(p.app.sample_field(), field);
            p.events(&[ESC]);
            check(
                p.app.sample_ui.strip,
                &format!("{label}-return"),
                &mut failures,
                &p,
            );
            count += 1;
        }
    }
    eprintln!(
        "EDIT AUDIT: {count} Record/Sample settings; {} failures: {failures:#?}",
        failures.len()
    );
    assert!(failures.is_empty());
}

fn perf_edit(
    p: &mut Panel,
    field: super::perf_root::Field,
    area: Rect,
    failures: &mut Vec<String>,
) {
    use super::perf_root::{Field, FieldKind};
    let label = format!("Perf-{field:?}");
    let original = p.app.perf_field_value(field);
    let kind = p.app.perf_field_kind(field);
    if matches!(kind, FieldKind::Toggle) {
        let before = p.painter.save(area);
        p.events(&[PRESS]);
        check(
            p.app.perf_field_value(field) != original && p.painter.save(area) != before,
            &format!("{label}-toggle"),
            failures,
            p,
        );
        p.events(&[PRESS]);
        check(
            p.app.perf_field_value(field) == original,
            &format!("{label}-toggle-back"),
            failures,
            p,
        );
    } else {
        let last = match &kind {
            FieldKind::Choice(v) => v.len() as f32 - 1.,
            FieldKind::Number { max, .. } => *max,
            _ => unreachable!(),
        };
        let delta = if original >= last { -1 } else { 1 };
        p.events(&[PRESS]);
        let before = p.painter.save(area);
        turn(p, delta);
        check(
            p.painter.save(area) != before,
            &format!("{label}-draft-pixels"),
            failures,
            p,
        );
        check(
            p.app.perf.grab.is_some_and(|g| g.value != g.original),
            &format!("{label}-draft"),
            failures,
            p,
        );
        // Brightness and Appearance preview while turning; other choices stage.
        if matches!(kind, FieldKind::Choice(_))
            && !matches!(field, Field::Brightness | Field::Appearance)
        {
            check(
                p.app.perf_field_value(field) == original,
                &format!("{label}-staged"),
                failures,
                p,
            );
        }
        p.events(&[ESC]);
        check(
            (p.app.perf_field_value(field) - original).abs() < 0.001 && p.app.perf.grab.is_none(),
            &format!("{label}-cancel"),
            failures,
            p,
        );
        p.events(&[PRESS]);
        turn(p, delta);
        let draft = p.app.perf.grab.unwrap().value;
        p.events(&[PRESS]);
        check(
            (p.app.perf_field_value(field) - draft).abs() < 0.001 && p.app.perf.grab.is_none(),
            &format!("{label}-apply"),
            failures,
            p,
        );
    }
}
#[test]
fn system_and_every_parts_field_edit_visibly_apply_and_cancel() {
    use super::perf_root::{Field, FieldKind};
    let mut failures = vec![];
    let mut count = 0;
    let base = Panel::new();
    for (at, field) in base.app.perf_system_fields().into_iter().enumerate() {
        if matches!(base.app.perf_field_kind(field), FieldKind::Action) {
            continue;
        }
        let mut p = Panel::new();
        p.app.demo_clock = Some(0.);
        p.events(&[(12, 0), ESC, (5, 4), PRESS]);
        turn(&mut p, at as i32);
        assert_eq!(p.app.perf_system_fields()[p.app.perf.system], field);
        let area = match at {
            0 => Rect(36, 88, 340, 26),
            1 => Rect(36, 130, 340, 52),
            2..=6 => Rect(36, 244 + (at - 2) as i32 * 32, 340, 25),
            7..=11 => Rect(424, 86 + (at - 7) as i32 * 30, 340, 24),
            _ => Rect(424, 288 + (at - 12) as i32 * 26, 340, 24),
        };
        perf_edit(&mut p, field, area, &mut failures);
        p.events(&[ESC]);
        check(
            p.app.perf.strip,
            &format!("System-{at}-return"),
            &mut failures,
            &p,
        );
        count += 1;
    }
    for part in 0..4 {
        for (position, field) in [
            Field::PartOn(part),
            Field::PartChannel(part),
            Field::PartPreset(part),
            Field::PartLevel(part),
        ]
        .into_iter()
        .enumerate()
        {
            let mut p = Panel::new();
            p.app.demo_clock = Some(0.);
            if part == 0 && position == 0 {
                p.app.enabled[1] = true;
            }
            p.events(&[(12, 0), ESC, (5, 2), PRESS]);
            turn(&mut p, part as i32 + 1);
            p.events(&[PRESS]);
            turn(&mut p, position as i32 - 3);
            let area = Rect(16 + part as i32 * 196, 90, 180, 328);
            perf_edit(&mut p, field, area, &mut failures);
            count += 1;
        }
    }
    let mut p = Panel::new();
    p.events(&[(12, 0), ESC, (5, 2), PRESS]);
    perf_edit(&mut p, Field::Multi, Rect(68, 49, 190, 34), &mut failures);
    count += 1;
    eprintln!(
        "EDIT AUDIT: {count} System/Parts controls; {} failures: {failures:#?}",
        failures.len()
    );
    assert!(failures.is_empty());
}

#[test]
fn all_macros_routes_and_lfos_edit_visibly_apply_and_cancel() {
    use super::macros_ui::View;
    let mut failures = vec![];
    let mut count = 0;
    for m in 0..4 {
        for editor in 0..3 {
            let fields: Vec<usize> = match editor {
                0 => vec![m * 3],
                1 => (0..=8).chain(11..=14).collect(),
                _ => vec![0, 1, 2, 3],
            };
            for field in fields {
                let mut p = Panel::new();
                p.app.demo_clock = Some(0.);
                let mut fixture = p.app.patch().macros.clone();
                for row in 0..4 {
                    fixture.0[m].routes[row].target = Some(crate::macros::Target(row));
                }
                p.app.write_macro_bank(fixture);
                p.events(&[(13, 0), (13, 0), PRESS]);
                if editor != 0 {
                    let wanted = m * 3 + editor;
                    let at = p
                        .app
                        .macro_order()
                        .iter()
                        .position(|f| *f == wanted)
                        .unwrap();
                    turn(&mut p, at as i32);
                    p.events(&[PRESS]);
                }
                let order = p.app.macro_order();
                let from = order
                    .iter()
                    .position(|f| *f == p.app.macros_ui.focus)
                    .unwrap();
                let to = order.iter().position(|f| *f == field).unwrap();
                turn(&mut p, to as i32 - from as i32);
                let label = format!("Macro{}-{editor}-{field}", m + 1);
                let item = Item::MacroField(field);
                let area = control_area(&p, item);
                let original = p.app.patch().macros.encode();
                let toggle = editor == 1 && field == 11 || editor == 2 && field == 0;
                let choice = editor == 1 && (field <= 8 && field % 2 == 0 || field == 12)
                    || editor == 2 && field == 1;
                p.events(&[PRESS]);
                if toggle {
                    check(
                        p.app.patch().macros.encode() != original,
                        &format!("{label}-toggle"),
                        &mut failures,
                        &p,
                    );
                    p.events(&[PRESS]);
                    check(
                        p.app.patch().macros.encode() == original,
                        &format!("{label}-toggle-back"),
                        &mut failures,
                        &p,
                    );
                } else {
                    let before = p.painter.save(area);
                    turn(&mut p, 1);
                    check(
                        p.painter.save(area) != before,
                        &format!("{label}-draft-pixels"),
                        &mut failures,
                        &p,
                    );
                    check(
                        (p.app.patch().macros.encode() == original) == choice,
                        &format!("{label}-live-or-staged"),
                        &mut failures,
                        &p,
                    );
                    p.events(&[ESC]);
                    check(
                        p.app.patch().macros.encode() == original && p.app.macros_ui.grab.is_none(),
                        &format!("{label}-cancel"),
                        &mut failures,
                        &p,
                    );
                    p.events(&[PRESS]);
                    turn(&mut p, 1);
                    p.events(&[PRESS]);
                    check(
                        p.app.patch().macros.encode() != original && p.app.macros_ui.grab.is_none(),
                        &format!("{label}-apply"),
                        &mut failures,
                        &p,
                    );
                }
                if editor != 0 {
                    p.events(&[ESC]);
                    check(
                        p.app.macros_ui.view == View::Overview,
                        &format!("{label}-return"),
                        &mut failures,
                        &p,
                    );
                }
                count += 1;
            }
        }
    }
    eprintln!(
        "EDIT AUDIT: {count} Macro/Routes/LFO controls; {} failures: {failures:#?}",
        failures.len()
    );
    assert!(failures.is_empty());
}

#[test]
fn matrix_cells_scale_keys_and_grain_size_edit_through_panel() {
    let mut failures = vec![];
    let mut count = 0;
    for row in 0..catalog::SOURCES.len() {
        let probe = patch(patch_root::MATRIX, 0, 0, 0);
        let cells = probe.app.inner_items(Item::Row(row));
        for (at, item) in cells.into_iter().enumerate() {
            let mut p = patch(patch_root::MATRIX, 0, 0, 0);
            turn(&mut p, row as i32);
            p.events(&[PRESS]);
            turn(&mut p, at as i32);
            assert_eq!(p.app.patch_active(), item);
            let target = p.app.item_target(item).unwrap();
            let original = p.app.target_value(target);
            p.events(&[PRESS]);
            let area = p
                .app
                .hits
                .iter()
                .find(|h| h.a == Action::PatchItem(item))
                .unwrap()
                .r;
            let before = p.painter.save(area);
            turn(&mut p, 3);
            let label = format!("Matrix-{row}-{at}");
            check(
                p.app.target_value(target) != original && p.painter.save(area) != before,
                &format!("{label}-live-pixels"),
                &mut failures,
                &p,
            );
            p.events(&[ESC]);
            check(
                p.app.target_value(target) == original,
                &format!("{label}-cancel"),
                &mut failures,
                &p,
            );
            p.events(&[PRESS]);
            turn(&mut p, 3);
            let value = p.app.target_value(target);
            p.events(&[PRESS]);
            check(
                value == p.app.target_value(target) && value != original,
                &format!("{label}-apply"),
                &mut failures,
                &p,
            );
            p.events(&[ESC]);
            check(
                p.app.patch_ui.entered.is_none(),
                &format!("{label}-return"),
                &mut failures,
                &p,
            );
            count += 1;
        }
    }
    for key in 0..12 {
        let mut p = patch(patch_root::VOICES, 0, 0, 0);
        let to = p
            .app
            .page_items(patch_root::VOICES)
            .iter()
            .position(|i| *i == Item::Scale)
            .unwrap();
        turn(&mut p, to as i32);
        p.events(&[PRESS]);
        turn(&mut p, key as i32);
        let before = p.app.scale_notes();
        p.events(&[PRESS]);
        let after = p.app.scale_notes();
        check(
            before[key] != after[key],
            &format!("Scale-{key}-toggle"),
            &mut failures,
            &p,
        );
        p.events(&[PRESS]);
        check(
            p.app.scale_notes() == before,
            &format!("Scale-{key}-toggle-back"),
            &mut failures,
            &p,
        );
        p.events(&[ESC]);
        assert!(p.app.patch_ui.entered.is_none());
        count += 1;
    }
    let mut p = patch(patch_root::SHAPE, 0, 0, 0);
    turn(&mut p, 7);
    assert_eq!(p.app.patch_active(), Item::GrainSize);
    let t = p.app.item_target(Item::GrainSize).unwrap();
    let before = p.app.target_value(t);
    p.events(&[PRESS]);
    turn(&mut p, 3);
    check(
        p.app.target_value(t) != before,
        "GrainSize-live",
        &mut failures,
        &p,
    );
    p.events(&[ESC]);
    check(
        p.app.target_value(t) == before,
        "GrainSize-cancel",
        &mut failures,
        &p,
    );
    count += 1;
    eprintln!(
        "EDIT AUDIT: {count} Matrix/Scale/Size controls; {} failures: {failures:#?}",
        failures.len()
    );
    assert!(failures.is_empty());
}

#[test]
fn voice_pitch_and_keyboard_splits_edit_within_what_the_engine_accepts() {
    // Voices: the engine refuses a voice pitch outside Root..Root+Range
    // ("Voice slider range is 60 to 72"); the edit range follows them.
    let mut p = Panel::new();
    for (id, v) in [("root", 60.), ("range", 12.)] {
        let i = p.app.setting_index(id);
        p.app.set(i, v);
    }
    for n in 1..=4 {
        let i = p.app.setting_index(&format!("voice{n}_pitch"));
        assert_eq!(p.app.target_range(LiveTarget::Setting(i)), (60., 72., 1.));
    }
    // Keys: a live edit keeps Split 1 at or below Split 2 and the reverse,
    // through the shared write path the device also uses.
    p.app.open_patch_page(patch_root::KEYS, None);
    let (s1, s2) = (p.app.setting_index("split1"), p.app.setting_index("split2"));
    p.app.set(s1, 0.);
    p.app.set(s2, 0.);
    p.app.set_page_focus(Item::Setting(s1));
    p.events(&[PRESS]);
    turn(&mut p, 2);
    assert_eq!(p.app.get("split1"), 0., "Split 1 stops at Split 2");
    p.events(&[ESC]);
    p.app.set(s1, 10.);
    p.app.set(s2, 10.);
    p.app.set_page_focus(Item::Setting(s2));
    p.events(&[PRESS]);
    turn(&mut p, -2);
    assert_eq!(p.app.get("split2"), 10., "Split 2 stops at Split 1");
}

#[test]
fn a_negative_slider_range_from_patch_data_keeps_voice_pitch_editable() {
    // Panic audit: Root plus a negative Range inverted the bounds that
    // f32::clamp was given, so a slider move on a voice pitch panicked.
    let mut p = Panel::new();
    for (id, v) in [("root", 60.), ("range", -5.)] {
        let i = p.app.setting_index(id);
        p.app.set(i, v);
    }
    assert_eq!(p.app.get("range"), -5.);
    let i = p.app.setting_index("voice1_pitch");
    assert_eq!(p.app.target_range(LiveTarget::Setting(i)), (60., 60., 1.));
    p.app.open_patch_page(patch_root::VOICES, None);
    p.app.set_page_focus(Item::Setting(i));
    p.events(&[(22, 200)]);
    assert_eq!(p.app.get("voice1_pitch"), 60.);
    // The shared clamp tolerates inverted and NaN bounds.
    assert_eq!(within(5., 10., 0.), 5.);
    assert_eq!(within(20., 10., 0.), 10.);
    assert_eq!(within(0.5, f32::NAN, 1.), 0.5);
    assert_eq!(within(2., 0., f32::NAN), 2.);
    assert_eq!(within(f32::NAN, 0., 1.), 0.);
}

#[test]
fn macro_route_depths_show_one_target_step_and_fit_the_routes_row() {
    // remaining-macro-0-route-2-kept: one Scan detent (0.01) read "+0.0".
    use crate::draw::Face;
    use crate::macros::Target;
    let target = |id: &str| Target::from_id(id).unwrap();
    assert_eq!(target("scan").depth_text(0.01), "+0.01");
    assert_eq!(target("scan").depth_text(-0.0), "+0.00");
    assert_eq!(target("density").depth_text(-0.1), "-0.1");
    assert_eq!(target("resonance").depth_text(3.), "+3");
    assert_eq!(target("cutoff").depth_text(-20000.), "-20000");
    // Every target's widest depth fits beside its name in the Routes row:
    // the name from x 92 (fit to 226 px), the depth right-aligned at 392.
    let p = Panel::new();
    for t in (0..Target::COUNT).map(Target) {
        let (lo, hi, _) = t.range();
        let depth = p.painter.width_in(Face::Bold, &t.depth_text(lo - hi), 20);
        let name = p.painter.width_in(Face::Bold, t.name(), 20).min(226.);
        assert!(
            92. + name + 8. + depth <= 392.,
            "{}: {} beside the name",
            t.name(),
            t.depth_text(lo - hi)
        );
    }
}
