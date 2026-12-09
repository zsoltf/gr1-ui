//! Local checks never load the engine; capture identity/loader closures are substituted.
use super::{abi, bindings, load_capture_with, native, storage::*, CaptureTarget};
use std::{fs, path::PathBuf};

#[test]
fn narrow_parts_follow_stock_mutation_order_without_reenabling_unchanged_parts() {
    use super::{apply_part_changes, part_changes, PartEdit};
    let mut perf = Performance::default();
    let before = perf.multis[0];
    let mut desired = before;
    desired.partenables = [1, 1, 0, 1];
    desired.stencilnr_in_focus = 1;
    perf.multis[0] = desired;
    perf.validate().unwrap();
    let mut actual = before;
    let mut calls = vec![];
    apply_part_changes(&part_changes(&before, &desired).unwrap(), |edit| {
        calls.push(edit);
        match edit {
            PartEdit::Enable(p) => {
                assert_eq!(
                    actual.partenables[p], 0,
                    "native enable must see old IPC flags"
                );
                actual.partenables[p] = 1;
                actual.stencilnr_in_focus = p as i32;
            }
            PartEdit::Disable(_) => panic!("no removal requested"),
            PartEdit::Focus(p) => actual.stencilnr_in_focus = p as i32,
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(
        calls,
        [PartEdit::Enable(1), PartEdit::Enable(3), PartEdit::Focus(1)]
    );
    assert_eq!(actual, desired);
    let before = actual;
    desired.partenables = [0, 0, 1, 0];
    desired.stencilnr_in_focus = 2;
    let mut calls = vec![];
    apply_part_changes(&part_changes(&before, &desired).unwrap(), |edit| {
        calls.push(edit);
        match edit {
            PartEdit::Enable(p) => {
                assert_eq!(actual.partenables[p], 0);
                actual.partenables[p] = 1;
            }
            PartEdit::Disable(p) => {
                assert_eq!(actual.partenables[p], 1);
                assert!(
                    actual.partenables.iter().filter(|v| **v == 1).count() > 1,
                    "native last-part protection must not be tripped"
                );
                actual.partenables[p] = 0;
            }
            PartEdit::Focus(p) => actual.stencilnr_in_focus = p as i32,
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(
        calls,
        [
            PartEdit::Enable(2),
            PartEdit::Disable(0),
            PartEdit::Disable(1),
            PartEdit::Disable(3),
            PartEdit::Focus(2)
        ]
    );
    assert_eq!(actual, desired);
    let mut calls = vec![];
    apply_part_changes(&part_changes(&actual, &actual).unwrap(), |edit| {
        calls.push(edit);
        Ok(())
    })
    .unwrap();
    assert_eq!(
        calls,
        [PartEdit::Focus(2)],
        "same state does not restart any part's voices"
    );
}

#[test]
fn narrow_parts_keep_full_apply_for_other_fields_and_unsupported_handoffs() {
    use super::part_changes;
    let before = Performance::default().multis[0];
    let mut desired = before;
    desired.patchnums[1] = 8;
    assert!(part_changes(&before, &desired).is_none());
    desired = before;
    desired.name[0] = b'X';
    assert!(part_changes(&before, &desired).is_none());
    desired = before;
    desired.part_volumes[0] = 0.5;
    assert!(part_changes(&before, &desired).is_none());
    let mut before_zero = before;
    before_zero.part_volumes[0] = 0.;
    desired = before_zero;
    desired.part_volumes[0] = -0.;
    assert!(
        part_changes(&before_zero, &desired).is_none(),
        "preserve volume bits"
    );
    desired = before;
    desired.partenables = [0; 4];
    assert!(part_changes(&before, &desired).is_none());
    desired = before;
    desired.stencilnr_in_focus = 1;
    assert!(
        part_changes(&before, &desired).is_none(),
        "Off focus keeps native fallback"
    );
    desired = before;
    desired.partenables[1] = 2;
    assert!(part_changes(&before, &desired).is_none());
    let mut handoff = before;
    handoff.patchnums[1] = handoff.patchnums[0];
    desired = handoff;
    desired.partenables = [0, 1, 0, 0];
    desired.stencilnr_in_focus = 1;
    let mut perf = Performance::default();
    perf.multis[0] = desired;
    perf.validate().unwrap();
    assert!(
        part_changes(&handoff, &desired).is_none(),
        "enable-first would hit an active duplicate, despite a valid final state"
    );
    perf.multis[0] = before;
    perf.multis[0].patchnums[2] = perf.multis[0].patchnums[1];
    perf.multis[0].partenables = [1, 1, 1, 0];
    assert_eq!(
        perf.validate().unwrap_err(),
        "A preset cannot occupy two parts",
        "two simultaneous additions sharing a preset are rejected before planning/native calls"
    );
}

/// The pinned engine's part calls as read statically from libgr.so.1.0.1
/// (never run here): the IPC multi and the engine's own focused part each
/// changes, and the GUI notifications sent while visual feedback is on.
pub(crate) struct NativeParts {
    pub(crate) multi: abi::Multi,
    focus: i32,
    pub(crate) events: Vec<(u8, u8)>,
}
impl NativeParts {
    fn new(multi: &abi::Multi) -> Self {
        Self {
            multi: *multi,
            focus: multi.stencilnr_in_focus,
            events: vec![],
        }
    }
    fn on(&self) -> usize {
        self.multi.partenables.iter().filter(|v| **v != 0).count()
    }
    fn slot(&self, part: usize) -> u8 {
        self.multi.patchnums[part] as u8
    }
    fn focus_part(&mut self, part: usize) {
        self.focus = part as i32;
        self.multi.stencilnr_in_focus = part as i32;
    }
    fn call(&mut self, edit: super::PartEdit) -> Result<()> {
        use super::PartEdit::*;
        match edit {
            // synth_enable_part @0x1c510: refuses a preset another part
            // plays (DUPLICATE); counts parts on before setting this one.
            Enable(p) => {
                if (0..4).any(|q| {
                    q != p && self.multi.partenables[q] == 1 && self.slot(q) == self.slot(p)
                }) {
                    self.events.push((30, 0));
                    return Err("native refusal".into());
                }
                if self.on() == 1 {
                    let focused = self.focus == p as i32;
                    self.events
                        .push((25, if focused { 0 } else { p as u8 + 1 }));
                }
                self.multi.partenables[p] = 1;
                self.focus_part(p);
                self.events.push((10, self.slot(p)));
            }
            // synth_disable_part @0x18be0: refuses an Off part or the last
            // part; otherwise focuses the lowest-numbered part still on.
            Disable(p) => {
                if self.multi.partenables[p] != 1 || self.on() == 1 {
                    return Err("native refusal".into());
                }
                self.multi.partenables[p] = 0;
                let focus = (0..4).find(|q| self.multi.partenables[*q] == 1).unwrap();
                self.focus_part(focus);
                if self.on() == 1 {
                    self.events.push((25, 0));
                }
                self.events.push((10, self.slot(focus)));
            }
            // gr_focus_part @0x1961c -> update_preset_to_uis @0x29d98
            Focus(f) => {
                if self.multi.partenables[f] != 0 {
                    self.focus_part(f);
                    self.events.extend([(6, 0), (10, self.slot(f))]);
                }
            }
        }
        Ok(())
    }
    /// Full apply: Device::multi writes the multi to IPC, then
    /// gr_multitimbral_ipc2engine @0xfdc8 enables each part on and disables
    /// each part off (refused silently), then reloads IPC's focus (0xffc8),
    /// which each enable rewrote, for gr_focus_part. Device::multi's
    /// synth_focus_part then restores the requested focus, sending nothing.
    fn full_apply(&mut self, multi: &abi::Multi) {
        self.walk(multi);
        self.focus_part(multi.stencilnr_in_focus as usize);
    }
    /// gr_multitimbral_ipc2engine's walk over `multi`, without any host
    /// refocus afterwards.
    fn walk(&mut self, multi: &abi::Multi) {
        self.multi = *multi;
        for p in 0..4 {
            let _ = self.call(if multi.partenables[p] != 0 {
                super::PartEdit::Enable(p)
            } else {
                super::PartEdit::Disable(p)
            });
        }
        if let Ok(f) = usize::try_from(self.multi.stencilnr_in_focus) {
            let _ = self.call(super::PartEdit::Focus(f));
        }
    }
}
/// One part request as Device::multi runs it against the simulated engine:
/// the request, validation, the branch (narrow part edits or full apply),
/// the native calls and what Device::multi records as owed.
pub(crate) struct NativeRun {
    pub(crate) desired: abi::Multi,
    pub(crate) narrow: bool,
    pub(crate) reached: abi::Multi,
    pub(crate) owed: Vec<super::EchoStep>,
    pub(crate) events: Vec<(u8, u8)>,
}
pub(crate) fn run_on_native(
    before: &abi::Multi,
    request: impl FnOnce(&mut abi::Multi),
) -> NativeRun {
    let mut desired = *before;
    request(&mut desired);
    let mut perf = Performance::default();
    perf.multis[0] = desired;
    perf.validate().unwrap();
    let mut native = NativeParts::new(before);
    let changes = super::part_changes(before, &desired);
    let owed = match &changes {
        Some(changes) => {
            let (applied, result) = super::apply_recorded(changes, |edit| native.call(edit));
            result.unwrap();
            super::part_echo(&applied, before)
        }
        None => {
            native.full_apply(&desired);
            super::full_apply_echo(&desired)
        }
    };
    NativeRun {
        desired,
        narrow: changes.is_some(),
        reached: native.multi,
        owed,
        events: native.events,
    }
}

/// Selecting multi `next` as synth_set_multi_preset @0x18aac does: set the
/// index, then gr_multitimbral_ipc2engine's walk over the backed-up `next`;
/// then select_multi's refocus and what it owes.
pub(crate) fn select_multi_on_native(previous: &abi::Multi, next: &abi::Multi) -> NativeRun {
    let mut native = NativeParts::new(previous);
    native.walk(next);
    if let Some(focus) = super::walk_focus(next) {
        // synth_focus_part: IPC focus only, no notification.
        native.focus_part(focus as usize);
    }
    NativeRun {
        desired: *next,
        narrow: false,
        reached: native.multi,
        owed: super::full_apply_echo(next),
        events: native.events,
    }
}

#[test]
fn selecting_a_multi_owes_the_walks_notifications() {
    use super::consume_echo;
    let multi = |patchnums, partenables, focus| abi::Multi {
        patchnums,
        partenables,
        stencilnr_in_focus: focus,
        ..Default::default()
    };
    let cases = [
        (
            multi([0, 1, 2, 3], [1, 0, 0, 0], 0),
            multi([4, 5, 6, 7], [1, 1, 0, 0], 0),
        ),
        (
            multi([0, 1, 2, 3], [1, 1, 1, 1], 2),
            multi([9, 2, 30, 7], [0, 1, 0, 1], 1),
        ),
        (
            multi([5, 9, 2, 7], [0, 0, 1, 0], 2),
            multi([12, 3, 8, 1], [0, 0, 1, 0], 2),
        ),
        // Four parts on, focus on the first: the walk alone ends on part 4.
        (
            multi([8, 9, 10, 11], [1, 1, 1, 1], 2),
            multi([2, 21, 5, 17], [1, 1, 1, 1], 0),
        ),
    ];
    for (previous, next) in cases {
        let run = select_multi_on_native(&previous, &next);
        // The chosen multi keeps its stored focus, which the walk alone
        // would leave on the last part on.
        assert_eq!(run.reached.stencilnr_in_focus, next.stencilnr_in_focus);
        let mut walk_only = NativeParts::new(&previous);
        walk_only.walk(&next);
        let last = (0..4).rev().find(|p| next.partenables[*p] != 0).unwrap();
        assert_eq!(walk_only.multi.stencilnr_in_focus, last as i32);
        let on: Vec<usize> = (0..4).filter(|p| next.partenables[*p] != 0).collect();
        let slot = |p: usize| next.patchnums[p] as u8;
        let mut expected: Vec<(u8, u8)> = on.iter().map(|p| (10, slot(*p))).collect();
        expected.extend([(6, 0), (10, slot(*on.last().unwrap()))]);
        let heads: Vec<_> = run.events.iter().filter(|e| e.0 != 25).copied().collect();
        assert_eq!(heads, expected, "{next:?}");
        let mut owed = run.owed.clone();
        for (action, value) in &run.events {
            assert!(!consume_echo(&mut owed, 9, 0));
            assert!(!consume_echo(&mut owed, 5, 1));
            assert!(consume_echo(&mut owed, *action, *value), "{next:?}");
        }
        assert!(owed.is_empty());
        // The refocus sent nothing, so the next preset press is the player's.
        assert!(!consume_echo(&mut owed, 6, 0));
        assert!(!consume_echo(&mut owed, 10, next.patchnums[0] as u8));
        let mut owed = run.owed.clone();
        assert!(
            !consume_echo(&mut owed, 6, 0),
            "a preset press is not the echo"
        );
    }
}

#[test]
fn parts_on_off_takes_the_narrow_path_and_owes_what_the_engine_sends() {
    use super::{consume_echo, part_changes, toggle_part};
    for patchnums in [[0, 1, 2, 3], [5, 9, 2, 7]] {
        let multi = |partenables, focus| abi::Multi {
            patchnums,
            partenables,
            stencilnr_in_focus: focus,
            ..Default::default()
        };
        let slot = |p: usize| patchnums[p] as u8;
        // The previous request left focus on the part it turned off, which
        // full apply took (no expectation, so the engine's report went Main).
        let before = multi([1, 1, 0, 1], 0);
        let mut old = before;
        old.partenables[0] = 0;
        assert!(part_changes(&before, &old).is_none());
        // (enables, focus, toggled part) -> (enables, focus, engine events)
        let cases = [
            // The focused part off: the lowest part still on takes focus.
            (
                ([1, 1, 0, 1], 0, 0),
                ([0, 1, 0, 1], 1, vec![(10, slot(1)), (6, 0), (10, slot(1))]),
            ),
            (
                ([1, 1, 0, 1], 3, 3),
                ([1, 1, 0, 0], 0, vec![(10, slot(0)), (6, 0), (10, slot(0))]),
            ),
            // Down to one part: SET_MULTIDISPLAY first.
            (
                ([1, 0, 0, 1], 0, 0),
                (
                    [0, 0, 0, 1],
                    3,
                    vec![(25, 0), (10, slot(3)), (6, 0), (10, slot(3))],
                ),
            ),
            // An unfocused part off: native focus moves, the host restores it.
            (
                ([1, 1, 0, 1], 3, 1),
                ([1, 0, 0, 1], 3, vec![(10, slot(0)), (6, 0), (10, slot(3))]),
            ),
            // A part on keeps focus (b5118 of the native audit).
            (
                ([1, 0, 0, 0], 0, 1),
                (
                    [1, 1, 0, 0],
                    0,
                    vec![(25, 2), (10, slot(1)), (6, 0), (10, slot(0))],
                ),
            ),
        ];
        for ((enables, focus, part), (after, focus_after, events)) in cases {
            let run = run_on_native(&multi(enables, focus), |m| toggle_part(m, part));
            assert!(run.narrow);
            let case = format!("{patchnums:?} {enables:?} focus {focus} toggle {part}");
            assert_eq!(
                (run.desired.partenables, run.desired.stencilnr_in_focus),
                (after, focus_after),
                "{case}"
            );
            assert_eq!(run.reached, run.desired, "{case}: the engine reaches it");
            assert_eq!(run.events, events, "{case}");
            // Every notification is owed in order; WIN_NOTIFY and encoder
            // turns between them neither match nor end the expectation.
            let mut owed = run.owed.clone();
            for (action, value) in &run.events {
                assert!(!consume_echo(&mut owed, 9, 0));
                assert!(!consume_echo(&mut owed, 5, 1));
                assert!(consume_echo(&mut owed, *action, *value), "{case}");
            }
            assert!(owed.is_empty(), "{case}");
            // The player's preset press before the report is not the echo.
            let mut owed = run.owed.clone();
            assert!(!consume_echo(&mut owed, 6, 0), "{case}");
            assert!(owed.is_empty(), "{case}");
        }
    }
}

#[test]
fn preset_assignment_owes_the_full_apply_notifications() {
    use super::consume_echo;
    // perf_assign's request: put preset `cell` on `part`.
    let assign = |part: usize, cell: i32| move |m: &mut abi::Multi| m.patchnums[part] = cell;
    let multi = |patchnums, partenables, focus| abi::Multi {
        patchnums,
        partenables,
        stencilnr_in_focus: focus,
        ..Default::default()
    };
    // The two actual-device cases (preset-assignment-native-trace.log):
    // focused part 1 slot 0 -> 4, then Off part 2 slot 1 -> 5. Both report
    // SET_MULTIDISPLAY 0, SET_PRESET 4, MAIN, SET_PRESET 4.
    let run = run_on_native(&multi([0, 1, 2, 3], [1, 0, 0, 0], 0), assign(0, 4));
    assert!(!run.narrow, "a slot change takes full apply");
    assert_eq!(run.events, [(25, 0), (10, 4), (6, 0), (10, 4)]);
    let run = run_on_native(&run.reached, assign(1, 5));
    assert_eq!(run.events, [(25, 0), (10, 4), (6, 0), (10, 4)]);
    // Several parts on: the walk's closing report names the last part on,
    // not the requested focus, which the host then restores silently. Parts
    // 1, 2 and 4 on, focus part 2, slot 6 onto part 4 (review of 705df82).
    for (patchnums, slots) in [([0, 1, 2, 3], [0, 1, 6]), ([5, 9, 2, 7], [5, 9, 6])] {
        let run = run_on_native(&multi(patchnums, [1, 1, 0, 1], 1), assign(3, 6));
        assert_eq!(
            run.events,
            [
                (10, slots[0]),
                (10, slots[1]),
                (10, slots[2]),
                (6, 0),
                (10, 6)
            ]
        );
        assert_eq!(run.reached.stencilnr_in_focus, 1, "focus stays on part 2");
    }
    // Further shapes, identity and not: focus before, on or after the last
    // part on; the part assigned on or off.
    let cases = [
        (multi([0, 1, 2, 3], [1, 1, 0, 1], 1), 3, 6),
        (multi([5, 9, 2, 7], [1, 1, 0, 1], 1), 3, 6),
        (multi([0, 1, 2, 3], [1, 1, 0, 1], 3), 0, 8),
        (multi([5, 9, 2, 7], [1, 1, 0, 1], 3), 1, 11),
        (multi([5, 9, 2, 7], [1, 1, 1, 0], 0), 3, 12),
        (multi([5, 9, 2, 7], [0, 0, 1, 0], 2), 0, 20),
        (multi([5, 9, 2, 7], [0, 1, 1, 0], 1), 3, 31),
    ];
    for (before, part, cell) in cases {
        let run = run_on_native(&before, assign(part, cell));
        let case = format!("{before:?} part {part} -> {cell}");
        assert!(!run.narrow, "{case}");
        assert_eq!(run.reached, run.desired, "{case}: the engine reaches it");
        let on: Vec<usize> = (0..4).filter(|p| before.partenables[*p] != 0).collect();
        let last = *on.last().unwrap();
        let slot = |p: usize| run.desired.patchnums[p] as u8;
        let mut expected: Vec<(u8, u8)> = on.iter().map(|p| (10, slot(*p))).collect();
        expected.extend([(6, 0), (10, slot(last))]);
        let heads: Vec<_> = run.events.iter().filter(|e| e.0 != 25).copied().collect();
        assert_eq!(heads, expected, "{case}");
        // Every notification is owed in order, with WIN_NOTIFY and encoder
        // turns between them.
        let mut owed = run.owed.clone();
        for (action, value) in &run.events {
            assert!(!consume_echo(&mut owed, 9, 0));
            assert!(!consume_echo(&mut owed, 5, 1));
            assert!(consume_echo(&mut owed, *action, *value), "{case}");
        }
        assert!(owed.is_empty(), "{case}");
        // The player's preset press before the report is not the echo.
        let mut owed = run.owed.clone();
        assert!(!consume_echo(&mut owed, 6, 0), "{case}");
        assert!(owed.is_empty(), "{case}");
    }
}

#[test]
fn narrow_parts_stop_at_native_refusal_without_running_removals_or_focus() {
    use super::{apply_part_changes, part_changes, PartEdit};
    let before = Performance::default().multis[0];
    let mut desired = before;
    desired.partenables = [0, 1, 1, 0];
    desired.stencilnr_in_focus = 1;
    let mut actual = before;
    let mut calls = vec![];
    let result = apply_part_changes(&part_changes(&before, &desired).unwrap(), |edit| {
        calls.push(edit);
        match edit {
            PartEdit::Enable(1) => {
                actual.partenables[1] = 1;
                Ok(())
            }
            PartEdit::Enable(2) => Err("native refusal".into()),
            _ => panic!("no later commands may run after refusal"),
        }
    });
    assert_eq!(result.unwrap_err(), "native refusal");
    assert_eq!(calls, [PartEdit::Enable(1), PartEdit::Enable(2)]);
    assert_eq!(
        actual.partenables,
        [1, 1, 0, 0],
        "substituted native state remains partially applied, not fabricated desired state"
    );
}

#[test]
fn native_stencil_preserves_asymmetry_and_subpixel_amplitude() {
    let raw = [
        0.,
        512.,
        0.,
        768.,
        1.,
        511.99,
        1.,
        512.01,
        2.,
        f32::NAN,
        2.,
        f32::NAN,
    ];
    let points = super::display::stencil_columns(&raw, 1024);
    assert_eq!(points[0], (0.5, 0.75));
    assert!(points[1].0 < 0.5 && points[1].1 > 0.5);
    assert!(
        points[2].0.is_nan(),
        "Unavailable data must remain distinguishable from silence"
    );
}

fn temp(name: &str) -> PathBuf {
    static INVOCATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = INVOCATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("gr1-{}-{name}-{id}", std::process::id()));
    fs::create_dir(&path).unwrap();
    path
}

#[test]
fn panel_stream_retains_split_utf8_and_following_events() {
    let mut bytes = vec![5, 255, 21, 3, 0xc3];
    assert_eq!(
        native::frames(&mut bytes),
        vec![native::PanelEvent {
            action: 5,
            value: 255,
            text: None
        }]
    );
    assert_eq!(bytes, [21, 3, 0xc3]);
    bytes.extend([0xa9, b'!', 7, 0]);
    let events = native::frames(&mut bytes);
    assert_eq!(events[0].text.as_deref(), Some("\u{e9}!"));
    assert_eq!(events[1].action, 7);
    assert!(bytes.is_empty());
}

#[test]
fn encoder_sync_survives_split_frames_and_preserves_subsequent_deltas() {
    for initial in [0, 1, 76, 128, 180, 255] {
        let mut stream = native::PanelStream::default();
        stream.push(&[13, 0, 5]);
        let events = stream.drain();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, 13);
        stream.push(&[initial, 5, 1, 7, 0, 5, 255, 5, 10]);
        let events = stream.drain();
        assert_eq!(
            events
                .iter()
                .map(|e| (e.action, e.value))
                .collect::<Vec<_>>(),
            [(5, 1), (7, 0), (5, 255), (5, 10)]
        );
    }
}

#[test]
fn all_visible_settings_have_a_native_or_operation_binding() {
    let defaults = Document::defaults("patch").ipc().unwrap();
    let system = Document::defaults("system");
    for s in crate::catalog::catalog() {
        if let Some(binding) = bindings::patch(&s.id) {
            assert!(binding.read(&defaults).unwrap().is_finite(), "{}", s.id);
            let mut state = defaults;
            assert!(binding.write(&mut state, s.default), "{}", s.id);
        } else if let Some((key, _)) = bindings::system(&s.id) {
            assert!(system.number(key).is_ok(), "{}", s.id);
        } else if crate::post_fx::supports(&s.id) {
            let mut post = crate::post_fx::Bank::default();
            post.set(&s.id, s.default).unwrap();
            assert_eq!(post.get(&s.id), Some(s.default));
        } else if crate::motion::supports(&s.id) {
            let mut motion = crate::motion::Bank::default();
            motion.set(&s.id, s.default).unwrap();
            assert_eq!(motion.get(&s.id), Some(s.default));
        } else {
            assert!(
                s.id.starts_with("voice")
                    || crate::resonator::supports(&s.id)
                    || ["normalize", "sample_size", "samba", "matrix_mode"]
                        .contains(&s.id.as_str()),
                "Unconnected setting: {}",
                s.id
            );
        }
    }
}

#[test]
fn musical_units_and_effect_ids_match_pinned_native_conversions() {
    let mut p = Document::defaults("patch").ipc().unwrap();
    bindings::patch("pitch").unwrap().write(&mut p, 12.);
    assert_eq!(p.sample_tune, 2.);
    bindings::patch("delay_time").unwrap().write(&mut p, 5000.);
    assert_eq!(p.delay_time, 5.);
    bindings::patch("reverb_time").unwrap().write(&mut p, 100.);
    assert!((p.reverb_time - f32::from_bits(0x3dbe37c6)).abs() < 1e-7);
    assert_eq!(abi::FXTYPE_NONE, 0);
    assert_eq!(abi::FXTYPE_REVERB, 4);
}

#[test]
fn legacy_matrix_is_reordered_by_names_and_unknown_keys_survive() {
    let mut doc = Document::defaults("patch");
    doc.put("matrix_rows", "CV2, LFO1");
    doc.put("matrix_cols", "AMP, TUNE");
    doc.put("mod_matrix", "0.25 -0.5 0.75 1");
    for key in ["lfo1dest", "lfo2dest", "cv1dest", "cv2dest"] {
        doc.put(key, 1);
    }
    doc.put("future_field", "opaque 100%");
    doc.put("grain_size", 0); // Shipped empty factory patches have zero size.
    let state = doc.ipc().unwrap();
    assert_eq!(state.mod_matrix[3 * 11 + 5], 0.25);
    assert_eq!(state.mod_matrix[0], 1.);
    assert_eq!(state.lfo1dest, 0);
    doc.update(&state);
    let parsed = Document::parse(&doc.render("gr-1 patch"), "gr-1 patch").unwrap();
    assert_eq!(parsed.text("future_field"), "opaque 100%");
    assert_eq!(state, parsed.ipc().unwrap());
}

#[test]
fn performance_literal_handles_quotes_booleans_and_nonexecuting_rejection() {
    let root = temp("performance");
    let path = root.join("performance.grm");
    let mut p = Performance::default();
    set_text(&mut p.multis[2].name, "Player's \\ \u{e9}").unwrap();
    p.multis[2].partenables = [1, 1, 0, 0];
    p.current = 2;
    p.document().save(&path, "performance").unwrap();
    let roundtrip = Performance::read(&path).unwrap();
    assert_eq!(roundtrip.multis, p.multis);
    assert_eq!(roundtrip.current, 2);
    let text = fs::read_to_string(&path).unwrap().replace(
        "\"partenables\":[1,1,0,0]",
        "\"partenables\":[True,True,False,False]",
    );
    fs::write(&path, text).unwrap();
    assert_eq!(Performance::read(&path).unwrap().multis, p.multis);
    fs::write(
        &path,
        "[performance]\nmulti_presets = __import__('os').system('false')\n",
    )
    .unwrap();
    assert!(Performance::read(&path).is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn interrupted_save_retains_original_and_success_keeps_previous_directory() {
    let root = temp("save");
    let target = root.join("000");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("notes.txt"), "keep me").unwrap();
    let stage = super::staging(&target).unwrap();
    super::preserve_extras(&target, &stage, true).unwrap();
    fs::write(stage.join("new.grp"), "new").unwrap();
    assert_eq!(
        fs::read_to_string(target.join("notes.txt")).unwrap(),
        "keep me"
    );
    assert!(super::staging(&target).is_err());
    super::replace_directory(&stage, &target).unwrap();
    assert!(target.join("new.grp").is_file());
    assert!(target.join("notes.txt").is_file());
    assert!(root.join(".000.gr1-ui-previous/notes.txt").is_file());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lfo_window_is_two_periods_within_two_and_sixty_seconds() {
    use super::display::lfo_window;
    assert_eq!(lfo_window(10.), 2.);
    assert_eq!(lfo_window(0.5), 4.);
    assert_eq!(lfo_window(0.01), 60.);
    assert_eq!(lfo_window(0.), 60.);
    assert_eq!(lfo_window(f32::NAN), 2.);
}

#[test]
fn lfo_trace_keeps_one_bucket_per_column_and_merges_on_a_longer_window() {
    use super::display::{lfo_window, LfoTrace, LFO_COLUMNS};
    let mut trace = LfoTrace::default();
    let sine = |t: f64| (t * std::f64::consts::TAU).sin() as f32;
    // Two seconds of a 1 Hz oscillator observed at 60 Hz.
    for i in 0..120 {
        let t = i as f64 / 60.;
        trace.push(t, sine(t), lfo_window(1.));
    }
    let extremes = |trace: &LfoTrace| {
        trace
            .buckets()
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), b| {
                (lo.min(b.min), hi.max(b.max))
            })
    };
    let before = extremes(&trace);
    assert!(before.0 < -0.99 && before.1 > 0.99);
    // A slower rate widens the window: neighbours merge, history survives.
    trace.push(2., sine(2.), lfo_window(0.25));
    assert!(trace.bucket_seconds() * LFO_COLUMNS as f64 >= 8.);
    assert_eq!(extremes(&trace), (before.0.min(sine(2.)), before.1));
    // A minute of a slow oscillator never exceeds one bucket per column.
    for i in 0..3600 {
        let t = 2. + i as f64 / 60.;
        trace.push(t, sine(t * 0.05), lfo_window(0.05));
    }
    assert!(trace.buckets().len() <= LFO_COLUMNS);
    assert!(trace.bucket_seconds() * LFO_COLUMNS as f64 >= 40.);
    // Returning to a fast rate keeps the newest value and the column bound.
    trace.push(62., 0.5, lfo_window(5.));
    assert!(trace.buckets().len() <= LFO_COLUMNS);
    assert_eq!(trace.buckets().back().unwrap().last, 0.5);
    assert!(trace.bucket_seconds() * LFO_COLUMNS as f64 >= 2.);
}

/// A stock-format performance folder: performance.grm and 32 preset folders,
/// each with one patch and its (empty) sample file.
/// A performance that must load as stored, with nothing replaced.
fn read_clean(path: &std::path::Path) -> (Performance, Vec<Document>) {
    let loaded = super::read_performance(path);
    assert!(loaded.notices.is_empty(), "{:?}", loaded.notices);
    assert!(loaded.samples.iter().all(Option::is_some));
    (loaded.performance, loaded.docs)
}

fn performance_fixture(folder: &std::path::Path, name: &str) {
    let mut perf = Performance::default();
    perf.document.put("name", name);
    perf.document()
        .save(&folder.join("performance.grm"), "performance")
        .unwrap();
    let mut patch = Document::defaults("patch");
    patch.put("sample", "empty.wav");
    for i in 0..32 {
        let preset = folder.join(format!("{i:03}"));
        fs::create_dir_all(&preset).unwrap();
        fs::write(preset.join("empty.wav"), b"").unwrap();
        patch.save(&preset.join("empty.grp"), "gr-1 patch").unwrap();
    }
}

/// Every file under `root` with its bytes, to show a load rewrote nothing.
fn snapshot(root: &std::path::Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = vec![];
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                files.push((path.clone(), fs::read(&path).unwrap()));
            }
        }
    }
    files.sort();
    files
}

/// Replace `key`'s line in an INI file, or add it at the end.
fn set_line(path: &std::path::Path, key: &str, value: &str) {
    let text = fs::read_to_string(path).unwrap();
    let mut lines: Vec<_> = text
        .lines()
        .filter(|l| !l.starts_with(&format!("{key} =")))
        .map(String::from)
        .collect();
    lines.push(format!("{key} = {value}"));
    fs::write(path, lines.join("\n") + "\n").unwrap();
}

fn append(path: &std::path::Path, bytes: &[u8]) {
    let mut all = fs::read(path).unwrap();
    all.extend_from_slice(bytes);
    fs::write(path, all).unwrap();
}

fn write_performance(folder: &std::path::Path, change: impl FnOnce(&mut Performance)) {
    let mut perf = Performance::default();
    change(&mut perf);
    // Document::save writes without Phoenix's write-time validation.
    perf.document()
        .save(&folder.join("performance.grm"), "performance")
        .unwrap();
}

/// The data conditions the startup robustness audit found stopping Phoenix
/// at startup while stock 3.4.4 loads them. Each, applied
/// alone, loads as stock does: a valid performance, 32 installable patches,
/// a notice naming the replacement, and nothing on disk rewritten.
#[test]
fn data_stock_tolerates_loads_with_a_notice_and_nothing_rewritten() {
    use std::path::Path;
    let grp = |d: &Path| d.join("003/empty.grp");
    let cases: Vec<(&str, Box<dyn Fn(&Path)>, &str)> = vec![
        (
            "performance.grm missing",
            Box::new(|d| fs::remove_file(d.join("performance.grm")).unwrap()),
            "performance.grm missing; default performance",
        ),
        (
            "performance.grm empty after power loss",
            Box::new(|d| fs::write(d.join("performance.grm"), b"").unwrap()),
            "performance.grm is empty; default performance",
        ),
        (
            "part volume 1.5",
            Box::new(|d| write_performance(d, |p| p.multis[1].part_volumes[2] = 1.5)),
            "Multi 2 part 3: volume 1.5 set to 1",
        ),
        (
            "current_multi_preset 7",
            Box::new(|d| write_performance(d, |p| p.current = 7)),
            "Multi 8 does not exist; multi 1",
        ),
        (
            "one preset in two parts",
            Box::new(|d| {
                write_performance(d, |p| {
                    p.multis[0].patchnums = [0, 0, 2, 3];
                    p.multis[0].partenables = [1, 1, 0, 0];
                })
            }),
            "Multi 1 part 2: preset 1 is in another part; part off",
        ),
        (
            "unreadable shared Resonator",
            Box::new(|d| {
                write_performance(d, |p| p.document.put(crate::resonator::SHARED_KEY, "{"))
            }),
            "Modules and routing unreadable; defaults",
        ),
        (
            "unreadable setting in performance.grm",
            Box::new(|d| set_line(&d.join("performance.grm"), "midi_channel1", "abc")),
            "Performance setting midi_channel1 = \"abc\"; default 1",
        ),
        (
            "no patch file, as after power loss in save_patch",
            Box::new(move |d| fs::remove_file(grp(d)).unwrap()),
            "Preset 4: no patch file; default patch; sample empty.wav used",
        ),
        (
            "empty patch file, as after power loss",
            Box::new(move |d| fs::write(grp(d), b"").unwrap()),
            "Preset 4: empty.grp is empty; default patch; sample empty.wav used",
        ),
        (
            "two patch files",
            Box::new(move |d| {
                fs::copy(grp(d), d.join("003/a.grp")).unwrap();
            }),
            "Preset 4: 2 patch files; a.grp used",
        ),
        (
            "stored sample renamed",
            Box::new(|d| fs::rename(d.join("003/empty.wav"), d.join("003/Take.WAV")).unwrap()),
            "Preset 4: empty.wav is missing; Take.WAV used",
        ),
        (
            "no WAV in the preset",
            Box::new(|d| fs::remove_file(d.join("003/empty.wav")).unwrap()),
            "Preset 4: empty.wav is missing; silent",
        ),
        (
            "patch without a sample key",
            Box::new(move |d| {
                let text = fs::read_to_string(grp(d)).unwrap();
                let kept: Vec<_> = text
                    .lines()
                    .filter(|l| !l.starts_with("sample ="))
                    .collect();
                fs::write(grp(d), kept.join("\n")).unwrap();
            }),
            "Preset 4: Patch has no sample reference; sample empty.wav used",
        ),
        (
            "empty sample value",
            Box::new(move |d| set_line(&grp(d), "sample", "")),
            "Preset 4: sample empty.wav used",
        ),
        (
            "stored sample replaced by FLAC",
            Box::new(|d| fs::rename(d.join("003/empty.wav"), d.join("003/pad.FLAC")).unwrap()),
            "Preset 4: empty.wav is missing; pad.FLAC used",
        ),
        (
            "all parts disabled in multi",
            Box::new(|d| write_performance(d, |p| p.multis[0].partenables = [0, 0, 0, 0])),
            "Multi 1: no parts on; part 1 on",
        ),
        (
            "focused part disabled in multi",
            Box::new(|d| {
                write_performance(d, |p| {
                    p.multis[0].partenables = [0, 1, 0, 0];
                    p.multis[0].stencilnr_in_focus = 0;
                })
            }),
            "Multi 1: focused part 2",
        ),
        (
            "non-numeric patch value",
            Box::new(move |d| set_line(&grp(d), "attack_time", "abc")),
            "Preset 4: attack_time: Invalid number \"abc\"; default 0",
        ),
        (
            "nan patch value",
            Box::new(move |d| set_line(&grp(d), "attack_time", "nan")),
            "Preset 4: attack_time: Invalid number \"nan\"; default 0",
        ),
        (
            "scale without 12 notes",
            Box::new(move |d| set_line(&grp(d), "western_scale", "0 1 2 3 4 5 6 7 8 9 10")),
            "Preset 4: Scale must contain 12 notes (found 11); repaired",
        ),
        (
            "aux_len beyond aux_buf",
            Box::new(move |d| {
                set_line(&grp(d), "aux_len", "5");
                set_line(&grp(d), "aux_buf", "0 0");
            }),
            "Preset 4: Incomplete AUX recording (2 of 5); padded",
        ),
        (
            "inverted or slightly overshot sample loop",
            Box::new(move |d| {
                set_line(&grp(d), "startpos", "80.0");
                set_line(&grp(d), "endpos", "20.0");
            }),
            "Preset 4: sample loop repaired to 20..80",
        ),
        (
            "out-of-range clock quant and modulation destination",
            Box::new(move |d| {
                set_line(&grp(d), "lfo1_quant", "0");
                set_line(&grp(d), "lfo1dest", "99");
            }),
            "Preset 4: lfo1_quant = 0; set to 1",
        ),
        (
            "duplicate key",
            Box::new(move |d| append(&grp(d), b"attack_time = 1\n")),
            "; default patch",
        ),
        (
            "line without =",
            Box::new(move |d| append(&grp(d), b"garbage\n")),
            "; default patch",
        ),
        (
            "non-UTF-8 byte",
            Box::new(move |d| {
                let text = fs::read_to_string(grp(d)).unwrap();
                let mut out: Vec<u8> = text
                    .lines()
                    .filter(|l| !l.starts_with("name ="))
                    .collect::<Vec<_>>()
                    .join("\n")
                    .into_bytes();
                out.extend_from_slice(b"\nname = caf\xe9\n");
                fs::write(grp(d), out).unwrap();
            }),
            "Preset 4: invalid UTF-8 replaced",
        ),
        (
            "performance.grm over 4 MiB",
            Box::new(|d| fs::write(d.join("performance.grm"), vec![b' '; 5 << 20]).unwrap()),
            "file too large; default performance",
        ),
        (
            "ADSR slider mode 7, beyond the engine's three",
            Box::new(|d| set_line(&d.join("performance.grm"), "adsr_slider_mode", "7")),
            "Performance setting adsr_slider_mode = \"7\"; default",
        ),
        (
            "grain clock sync 5, beyond the engine's five",
            Box::new(move |d| set_line(&grp(d), "grain_clocksync", "5")),
            "Preset 4: Invalid grain clock sync value 5; default False",
        ),
        (
            "patch file over 4 MiB",
            Box::new(move |d| append(&grp(d), &vec![b'#'; 5 << 20])),
            "file too large; default patch",
        ),
    ];
    for (condition, mutate, expected) in cases {
        let folder = temp("stock-tolerated");
        performance_fixture(&folder, "Audit");
        mutate(&folder);
        let before = snapshot(&folder);
        let loaded = super::read_performance(&folder);
        assert!(
            loaded.notices.iter().any(|n| n.contains(expected)),
            "{condition}: {:?}",
            loaded.notices
        );
        assert_eq!(snapshot(&folder), before, "{condition}: rewrote a file");
        loaded
            .performance
            .validate()
            .unwrap_or_else(|e| panic!("{condition}: {e}"));
        assert_eq!(loaded.docs.len(), 32, "{condition}");
        assert_eq!(loaded.samples.len(), 32, "{condition}");
        for (i, doc) in loaded.docs.iter().enumerate() {
            doc.ipc()
                .unwrap_or_else(|e| panic!("{condition}: preset {i}: {e}"));
        }
        fs::remove_dir_all(folder).unwrap();
    }

    // The sample each replacement loads.
    let folder = temp("stock-tolerated-samples");
    performance_fixture(&folder, "Audit");
    fs::rename(folder.join("003/empty.wav"), folder.join("003/Take.WAV")).unwrap();
    fs::remove_file(folder.join("004/empty.wav")).unwrap();
    fs::remove_file(folder.join("005/empty.grp")).unwrap();
    let loaded = super::read_performance(&folder);
    assert_eq!(loaded.samples[3], Some(folder.join("003/Take.WAV")));
    assert_eq!(loaded.docs[3].text("sample"), "Take.WAV");
    assert_eq!(loaded.samples[4], None);
    assert_eq!(loaded.docs[4].text("sample"), "empty.wav");
    assert_eq!(loaded.samples[5], Some(folder.join("005/empty.wav")));
    assert!(loaded.samples[6].is_some());
    assert_eq!(loaded.notices.len(), 3, "{:?}", loaded.notices);
    fs::remove_dir_all(folder).unwrap();

    // Single-field quirks repair in place without wiping the rest of the patch,
    // both during performance recall and in explicit single-file Load > Patch.
    let folder = temp("stock-field-preservation");
    performance_fixture(&folder, "Preserve");
    let patch_path = folder.join("003/empty.grp");
    set_line(&patch_path, "cutoff", "1234.5");
    set_line(&patch_path, "grain_clocksync", "5");
    set_line(&patch_path, "western_scale", "1 0 1 0 1");
    set_line(&patch_path, "aux_len", "4");
    set_line(&patch_path, "aux_buf", "0.25 -0.5");
    fs::rename(folder.join("003/empty.wav"), folder.join("003/Drone.AIFF")).unwrap();
    let loaded = super::read_performance(&folder);
    let ipc = loaded.docs[3].ipc().unwrap();
    assert_eq!(ipc.cutoff, 1234.5, "custom cutoff preserved");
    assert_eq!(ipc.grain_clocksync, 0, "bad enum field defaulted");
    assert_eq!(&ipc.western_scale[..5], &[1, 0, 1, 0, 1]);
    assert_eq!(&ipc.western_scale[5..], &[1; 7]);
    assert_eq!(&ipc.aux_buf[..4], &[0.25, -0.5, 0., 0.]);
    assert_eq!(loaded.samples[3], Some(folder.join("003/Drone.AIFF")));
    let (single_doc, single_sample, single_notice) = super::read_patch_file(&patch_path).unwrap();
    assert_eq!(single_doc.ipc().unwrap().cutoff, 1234.5);
    assert_eq!(single_sample, Some(folder.join("003/Drone.AIFF")));
    assert!(single_notice
        .as_deref()
        .is_some_and(|n| n.contains("Drone.AIFF used")));
    // A completely non-patch file selected in Load > Patch still reports an error.
    let not_a_patch = folder.join("notes.grp");
    fs::write(&not_a_patch, "[other]\nfoo = 1\n").unwrap();
    assert!(super::read_patch_file(&not_a_patch).is_err());

    // Multi repair always leaves at least one part enabled and focused on an enabled part.
    write_performance(&folder, |p| {
        p.multis[0].partenables = [0, 0, 0, 0];
        p.multis[0].stencilnr_in_focus = 3;
        p.multis[1].partenables = [0, 0, 1, 0];
        p.multis[1].stencilnr_in_focus = 0;
    });
    let repaired = super::read_performance(&folder).performance;
    assert_eq!(repaired.multis[0].partenables, [1, 0, 0, 0]);
    assert_eq!(repaired.multis[0].stencilnr_in_focus, 0);
    assert_eq!(repaired.multis[1].partenables, [0, 0, 1, 0]);
    assert_eq!(repaired.multis[1].stencilnr_in_focus, 2);
    fs::remove_dir_all(folder).unwrap();
}

/// Stock's load_system_settings keeps its defaults when the file fails.
#[test]
fn unreadable_system_settings_load_defaults_with_a_notice() {
    let root = temp("system-settings");
    let path = root.join("system_settings.ini");
    let (system, notices) = super::read_system(&path);
    assert!(notices.is_empty(), "a missing file is a first start");
    assert_eq!(system, Document::defaults("system"));
    for (text, expected) in [
        ("", "system_settings.ini is empty; defaults"),
        ("[other]\nled_brightness = 5\n", "System settings: "),
        (
            "[system]\nled_brightness = 5\nled_brightness = 6\n",
            "System settings: ",
        ),
        (
            "[system]\nled_brightness = abc\n",
            "System setting led_brightness = \"abc\"; default 100",
        ),
        (
            "[system]\nmidi_channel2 = 40\n",
            "System setting midi_channel2 = \"40\"; default 1",
        ),
        (
            "[system]\ncurrent_performance = x\n",
            "System setting current_performance",
        ),
    ] {
        fs::write(&path, text).unwrap();
        let (system, notices) = super::read_system(&path);
        assert!(
            notices.iter().any(|n| n.contains(expected)),
            "{text:?}: {notices:?}"
        );
        assert!(system.number("current_performance").is_ok());
        assert!(system.number("led_brightness").is_ok());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            text,
            "nothing rewritten"
        );
    }
    fs::write(&path, "[system]\nled_brightness = 40\nmidi_channel3 = 16\n").unwrap();
    let (system, notices) = super::read_system(&path);
    assert!(notices.is_empty(), "{notices:?}");
    assert_eq!(system.text("led_brightness"), "40");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn layout_prefers_user_perf_and_otherwise_detects_the_legacy_root() {
    use super::layout::{Kind, Layout};
    let current = temp("layout-user");
    fs::create_dir_all(current.join("user/perf")).unwrap();
    // A stray legacy folder does not override an existing user/perf.
    fs::create_dir(current.join("performance01")).unwrap();
    let layout = Layout::detect(&current);
    assert_eq!(layout.kind, Kind::User);
    assert_eq!(layout.slot(0), current.join("user/perf/performance01"));
    assert_eq!(layout.slot(49), current.join("user/perf/performance50"));
    assert_eq!(layout.internal(), current.join("user"));
    assert_eq!(layout.factory(), current.join("factory"));
    assert_eq!(
        layout.system_settings(),
        current.join("system_settings.ini")
    );
    assert_eq!(layout.appearance(), current.join("ui-appearance.json"));

    // An official firmware upgrade must not discard the user's UI preferences.
    let previous_appearance = current.join("gr1-ui-settings/appearance.json");
    fs::create_dir(previous_appearance.parent().unwrap()).unwrap();
    fs::write(&previous_appearance, br#"{"theme":"dark","brightness":25}"#).unwrap();
    assert_eq!(layout.appearance(), previous_appearance);
    let current_appearance = current.join("ui-appearance.json");
    fs::write(&current_appearance, br#"{"theme":"light","brightness":75}"#).unwrap();
    assert_eq!(layout.appearance(), current_appearance);

    let legacy = temp("layout-legacy");
    fs::create_dir(legacy.join("performance01")).unwrap();
    let layout = Layout::detect(&legacy);
    assert_eq!(layout.kind, Kind::Legacy);
    let slots = layout.slots();
    assert_eq!(slots.len(), 50);
    assert_eq!(slots[0], legacy.join("performance01"));
    assert_eq!(slots[49], legacy.join("performance50"));
    assert_eq!(layout.internal(), legacy);
    assert_eq!(layout.factory(), legacy.join("factory"));
    // Host files stay in the host's folder, never in or as a performance.
    let host = legacy.join("gr1-ui-settings");
    assert_eq!(layout.system_settings(), host.join("system_settings.ini"));
    assert_eq!(layout.appearance(), host.join("appearance.json"));
    assert!(slots.iter().all(|s| !host.starts_with(s)));

    // Neither layout present: the current layout, whose read names user/perf.
    let empty = temp("layout-empty");
    let layout = Layout::detect(&empty);
    assert_eq!(layout.kind, Kind::User);
    // As stock: an empty root loads the default performance, named.
    assert_eq!(layout.slot(0), empty.join("user/perf/performance01"));
    let loaded = super::read_performance(&layout.slot(0));
    assert_eq!(
        loaded.notices[0],
        "performance.grm missing; default performance"
    );
    assert!(loaded.samples.iter().all(Option::is_none));
    for root in [current, legacy, empty] {
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn slots_also_find_the_short_folders_stock_creates() {
    // Stock 3.4.4 (gen_internal_performance_path) reads performanceNN, else
    // performanceN, and creates a new slot as performanceN. A performance in
    // such a folder must load at startup instead of stopping Phoenix.
    use super::layout::{Kind, Layout};
    let root = temp("layout-short");
    let perf = root.join("user/perf");
    performance_fixture(&perf.join("performance01"), "Padded one");
    performance_fixture(&perf.join("performance8"), "Short eight");
    performance_fixture(&perf.join("performance2"), "Short two");
    performance_fixture(&perf.join("performance02"), "Padded two");
    let layout = Layout::detect(&root);
    assert_eq!(layout.slot(0), perf.join("performance01"));
    assert_eq!(layout.slot(7), perf.join("performance8"));
    // Stock reads the padded folder first when both exist.
    assert_eq!(layout.slot(1), perf.join("performance02"));
    // A slot with neither folder keeps the padded name for new saves.
    assert_eq!(layout.slot(2), perf.join("performance03"));
    assert_eq!(layout.slots()[7], perf.join("performance8"));
    let (eight, docs) = read_clean(&layout.slot(7));
    assert_eq!(eight.document.text("name"), "Short eight");
    assert_eq!(docs.len(), 32);

    let legacy = temp("layout-short-legacy");
    performance_fixture(&legacy.join("performance1"), "Legacy short");
    let layout = Layout::detect(&legacy);
    assert_eq!(layout.kind, Kind::Legacy);
    assert_eq!(layout.slot(0), legacy.join("performance1"));
    let (one, _) = read_clean(&layout.slot(0));
    assert_eq!(one.document.text("name"), "Legacy short");
    for root in [root, legacy] {
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn legacy_root_reads_saves_and_lists_in_place_without_user_perf() {
    use super::layout::{Kind, Layout};
    let root = temp("layout-legacy-save");
    performance_fixture(&root.join("performance01"), "Stock one");
    performance_fixture(&root.join("factory/default2017"), "Factory");
    let layout = Layout::detect(&root);
    assert_eq!(layout.kind, Kind::Legacy);

    // Startup's read of the selected slot.
    let (perf, docs) = read_clean(&layout.slot(0));
    assert_eq!(perf.document.text("name"), "Stock one");
    assert_eq!(docs.len(), 32);

    // A save to user slot 2 goes through the same stage/replace path as
    // Device::save_performance, with the layout's slot as its destination.
    let dest = layout.slot(1);
    let stage = super::staging(&dest).unwrap();
    super::preserve_extras(&dest, &stage, false).unwrap();
    performance_fixture(&stage, "Saved two");
    super::replace_directory(&stage, &dest).unwrap();
    assert_eq!(dest, root.join("performance02"));
    let (saved, _) = read_clean(&dest);
    assert_eq!(saved.document.text("name"), "Saved two");
    // Replacing slot 1 keeps its previous folder beside it, hidden.
    let dest = layout.slot(0);
    let stage = super::staging(&dest).unwrap();
    super::preserve_extras(&dest, &stage, false).unwrap();
    performance_fixture(&stage, "Saved one");
    super::replace_directory(&stage, &dest).unwrap();
    assert!(root
        .join(".performance01.gr1-ui-previous/performance.grm")
        .is_file());

    // Host settings land in the host folder only.
    Document::defaults("system")
        .save(&layout.system_settings(), "system")
        .unwrap();
    assert!(root.join("gr1-ui-settings/system_settings.ini").is_file());
    assert!(!root.join("system_settings.ini").exists());
    assert!(
        !root.join("user").exists(),
        "nothing is written to user/perf"
    );

    // Internal (the root itself) lists the slots with Factory beside them and
    // hides host staging; Factory lists its own content.
    assert_eq!(
        super::list_files(&layout.internal()).unwrap(),
        [
            "factory/",
            "gr1-ui-settings/",
            "performance01/",
            "performance02/"
        ]
    );
    assert_eq!(
        super::list_files(&layout.factory()).unwrap(),
        ["default2017/"]
    );
    let (factory, _) = read_clean(&layout.factory().join("default2017"));
    assert_eq!(factory.document.text("name"), "Factory");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn sample_replacement_checks_trashes_and_writes_the_same_wav_target() {
    let root = temp("sample-wav-target");
    for name in [
        "take.ogg",
        "take.flac",
        "take.aiff",
        "take.wave",
        "take.WAV",
    ] {
        let directory = root.join(name);
        fs::create_dir(&directory).unwrap();
        let target_name = sample_file_name(name).unwrap();
        let target = directory.join(&target_name);
        fs::write(&target, b"previous WAV").unwrap();
        if name != target_name {
            fs::write(directory.join(name), b"import source").unwrap();
        }
        let result = save_sample_with(&directory, name, false, |_| {
            panic!("an unconfirmed replacement reached the writer")
        });
        assert_eq!(result.unwrap_err(), "File already exists");
        assert_eq!(fs::read(&target).unwrap(), b"previous WAV");
        // The native writer is substituted only at this final callback;
        // canonicalization, collision and recoverable trash are production IO.
        save_sample_with(&directory, name, true, |path| {
            assert_eq!(path, target);
            fs::write(path, b"new WAV fixture").map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new WAV fixture");
        assert_eq!(
            fs::read(directory.join(".gr1-ui-trash").join(&target_name)).unwrap(),
            b"previous WAV"
        );
        if name != target_name {
            assert_eq!(fs::read(directory.join(name)).unwrap(), b"import source");
        }
        println!(
            "Sample target {name}: collision, recoverable trash and writer all use {target_name}"
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn comparison_variants_keep_sample_identity_and_recording_controls_current() {
    let mut a = Document::defaults("patch").ipc().unwrap();
    a.cutoff = 440.;
    a.mod_matrix[1] = -0.4;
    a.aux_len = 1;
    a.aux_buf[0] = 0.7;
    let mut current = a;
    current.cutoff = 880.;
    current.name[0] = b'B';
    current.sample[0] = b'X';
    current.sampling_enabled = 1;
    current.rec_level = 1.5;
    current.loopingrec = 1;
    current.startmode = 2;
    current.direct_shift = 1;
    current.encoder_invert = 1;
    let next = super::comparison::variant_for_current_sample(a, &current);
    assert_eq!(next.cutoff, 440.);
    assert_eq!(next.mod_matrix[1], -0.4);
    assert_eq!(next.aux_buf[0], 0.7);
    assert_eq!(next.sample, current.sample);
    assert_eq!(next.name, current.name);
    assert_eq!(next.sampling_enabled, current.sampling_enabled);
    assert_eq!(next.rec_level, current.rec_level);
    assert_eq!(next.loopingrec, current.loopingrec);
    assert_eq!(next.startmode, current.startmode);
    assert_eq!(next.direct_shift, current.direct_shift);
    assert_eq!(next.encoder_invert, current.encoder_invert);
}

#[test]
fn capture_loading_refreshes_native_identity_before_any_loader_call() {
    let expected: CaptureTarget = (1, 0, 0, 3, "original.wav".into());
    for field in 0..5 {
        let mut native = expected.clone(); // UI poll captured expected earlier.
        match field {
            0 => native.0 += 1,
            1 => native.1 += 1,
            2 => native.2 += 1,
            3 => native.3 += 1,
            _ => native.4 = "another.wav".into(),
        }
        let loads = std::cell::Cell::new(0);
        let result = load_capture_with(
            &mut native,
            &expected,
            |host| Ok(host.clone()),
            |_, _| {
                loads.set(loads.get() + 1);
                Ok(())
            },
        );
        assert!(result.is_err());
        assert_eq!(
            loads.get(),
            0,
            "a native change after the UI poll must not load"
        );
    }
    let mut native = expected.clone();
    let loads = std::cell::Cell::new(0);
    load_capture_with(
        &mut native,
        &expected,
        |host| Ok(host.clone()),
        |_, slot| {
            assert_eq!(slot, 3);
            loads.set(loads.get() + 1);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(loads.get(), 1);
}

// The fixture substitutes only native sample capture/writing. Directory staging,
// stock Document formatting, extras preservation, replacement and reopen are real.
pub(crate) fn matrix_disk_roundtrip(shared: &crate::resonator::Shared) -> crate::resonator::Shared {
    disk_roundtrip(shared, None)
}
pub(crate) fn capture_disk_roundtrip(
    shared: &crate::resonator::Shared,
    take: &std::path::Path,
) -> crate::resonator::Shared {
    disk_roundtrip(shared, Some(take))
}
fn disk_roundtrip(
    shared: &crate::resonator::Shared,
    take: Option<&std::path::Path>,
) -> crate::resonator::Shared {
    let root = temp("audio-matrix-recall");
    let folder = root.join("performance01");
    performance_fixture(&folder, "Matrix fixture");
    fs::write(folder.join("owner-notes.txt"), "preserve").unwrap();
    let (mut performance, mut patches) = read_clean(&folder);
    let original_take = take.map(|p| fs::read(p).unwrap());
    if let Some(take) = take {
        patches[0].put("sample", take.file_name().unwrap().to_str().unwrap());
        patches[0].put("name", "Captured mix");
        patches[0].put("sample_dirty", "True");
        patches[0].put("capture_note", "unknown metadata survives");
        fs::write(folder.join("000/owner-notes.txt"), "patch extra").unwrap();
    }
    let encoded = shared.encode();
    if let Some(g) = &shared.graph {
        for (n, node) in g.numberz.iter().enumerate() {
            assert_eq!(
                encoded["audio_matrix"]["numberz"][n]["settings"]["program"],
                crate::numberz::program(node.bank.get("post_numberz_program").unwrap() as usize).id
            );
            assert!(encoded["audio_matrix"]["numberz"][n]["settings"]
                .get("post_numberz_program")
                .is_none());
        }
    }
    performance
        .document
        .put(crate::resonator::SHARED_KEY, encoded);
    super::save_performance_directory(&folder, &performance, |directory, i| {
        super::write_patch_files(directory, &patches[i], |destination| {
            if let Some(take) = take.filter(|_| i == 0) {
                fs::copy(take, destination).map_err(|e| e.to_string())?;
                Ok(())
            } else {
                fs::write(destination, []).map_err(|e| e.to_string())
            }
        })
    })
    .unwrap();
    // Recall cannot depend on the original capture folder still being present.
    let moved_take = take.map(|take| {
        let moved = take.with_extension("source-away");
        assert!(!moved.exists());
        fs::rename(take, &moved).unwrap();
        moved
    });
    drop(performance);
    drop(patches);
    let (reopened, patches) = read_clean(&folder);
    assert_eq!(patches.len(), 32);
    assert_eq!(
        fs::read_to_string(folder.join("owner-notes.txt")).unwrap(),
        "preserve"
    );
    let saved = serde_json::from_str(reopened.document.text(crate::resonator::SHARED_KEY)).unwrap();
    let recalled = crate::resonator::Shared::recall(&saved, &Default::default()).unwrap();
    assert_eq!(&recalled, shared);
    if let Some(take) = take {
        let copied =
            super::resolve_sample(&folder.join("000/Captured mix.grp"), &patches[0]).unwrap();
        assert!(copied.starts_with(&folder));
        assert_eq!(fs::read(&copied).unwrap(), *original_take.as_ref().unwrap());
        assert_eq!(patches[0].text("sample_dirty"), "False");
        assert_eq!(patches[0].text("capture_note"), "unknown metadata survives");
        assert_eq!(
            fs::read_to_string(folder.join("000/owner-notes.txt")).unwrap(),
            "patch extra"
        );
        if let Some(out) = std::env::var_os("GR1_PERSISTENCE_EVIDENCE_DIR") {
            fs::copy(
                &copied,
                std::path::Path::new(&out).join("reopened-capture.wav"),
            )
            .unwrap();
        }
        // Exercise the real transaction's cleanup after a native writer fails
        // halfway through. The published folder and prior backup stay intact.
        fn tree(root: &std::path::Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
            fn walk(
                root: &std::path::Path,
                path: &std::path::Path,
                files: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>,
            ) {
                for entry in fs::read_dir(path).unwrap() {
                    let path = entry.unwrap().path();
                    if path.is_dir() {
                        walk(root, &path, files);
                    } else {
                        files.insert(
                            path.strip_prefix(root).unwrap().to_owned(),
                            fs::read(path).unwrap(),
                        );
                    }
                }
            }
            let mut files = Default::default();
            walk(root, root, &mut files);
            files
        }
        let before = tree(&root);
        let error = super::save_performance_directory(&folder, &reopened, |directory, i| {
            super::write_patch_files(directory, &patches[i], |destination| {
                if i == 17 {
                    fs::write(destination, b"partial native write").map_err(|e| e.to_string())?;
                    return Err("injected sample writer failure".into());
                }
                fs::copy(
                    super::resolve_sample(
                        &patch_file(&folder.join(format!("{i:03}")))?,
                        &patches[i],
                    )?,
                    destination,
                )
                .map_err(|e| e.to_string())?;
                Ok(())
            })
        })
        .unwrap_err();
        assert_eq!(error, "injected sample writer failure");
        assert_eq!(
            tree(&root),
            before,
            "failure preserves project and previous backup bytes"
        );
        assert!(!root.join(".performance01.gr1-ui-stage").exists());
        let (after, docs) = read_clean(&folder);
        assert_eq!(after.document, reopened.document);
        assert_eq!(docs, patches);
        fs::rename(moved_take.unwrap(), take).unwrap();
    }
    fs::remove_dir_all(root).unwrap();
    recalled
}
#[test]
fn complete_performance_reopens_audio_matrix_instances_ports_gains_and_settings() {
    let mut shared = crate::resonator::Shared::default();
    let mut graph = crate::audio_graph::Graph::default();
    graph.second.set("rings_note", 67.).unwrap();
    for program in [7., 43.] {
        let id = graph.add().unwrap();
        let node = graph.numberz.iter_mut().find(|n| n.id == id).unwrap();
        node.bank.set("post_numberz_program", program).unwrap();
        node.bank.set("post_numberz_pot1", 87.).unwrap();
        node.bank.set("post_numberz_enabled", 1.).unwrap();
    }
    graph.routes.clear();
    graph.set_gain(
        crate::audio_graph::Port {
            node: 9,
            channel: 1,
        },
        crate::audio_graph::Port {
            node: 10,
            channel: 0,
        },
        -0.73,
    );
    shared.graph = Some(graph);
    matrix_disk_roundtrip(&shared);
}

/// A preset visit the host makes for an operation (gr_set_monotimbral,
/// gr_set_preset, restore_multi's multi walk, install_patch's re-select)
/// reports MAIN and SET_PRESET while visual feedback is on: parts_set_preset
/// 0x1a0ec, gr_set_monotimbral 0x19af8, gr_focus_part 0x1966c and
/// synth_enable_part 0x1c6bc/0x1c760 all test 0x1b6a60 first. Copy to all,
/// Clear performance, patch copy and Revert left Presets for Main. Device
/// cannot run here (native engine), so check that each visit sits inside the
/// stock save_perf/load_performance bracket in its own function.
#[test]
fn host_preset_visits_run_with_visual_feedback_off() {
    let source = include_str!("mod.rs");
    let visits = [
        "(self.engine.api.gr_set_preset)(",
        "(self.engine.api.gr_set_monotimbral)(",
        "self.restore_multi()",
        "self.install_patch(",
    ];
    let header = |line: &str| {
        let indent = line.len() - line.trim_start().len();
        let t = line.trim_start();
        let t = ["pub fn ", "pub(crate) fn ", "pub(super) fn ", "fn "]
            .iter()
            .find_map(|p| t.strip_prefix(p))?;
        (indent <= 4).then(|| t.split(['(', '<']).next().unwrap().to_string())
    };
    let lines: Vec<&str> = source.lines().collect();
    let starts: Vec<(usize, String)> = lines
        .iter()
        .enumerate()
        .filter_map(|(i, l)| header(l).map(|n| (i, n)))
        .collect();
    let mut visited = Vec::new();
    for (k, (start, name)) in starts.iter().enumerate() {
        // install_patch is checked where it is called.
        if name == "install_patch" {
            continue;
        }
        let end = starts.get(k + 1).map_or(lines.len(), |s| s.0);
        let body = &lines[*start..end];
        let mut off = false;
        let mut seen = false;
        for line in body {
            if line.contains("(self.engine.api.gr_visual_updates_off)()") {
                off = true;
            } else if line.contains("(self.engine.api.gr_visual_updates_on)()") {
                off = false;
            } else if visits.iter().any(|v| line.contains(v)) && !line.contains("fn ") {
                assert!(off, "{name}: preset visit with visual feedback on: {line}");
                seen = true;
            }
        }
        assert!(!off, "{name} leaves visual feedback off");
        if seen {
            visited.push(name.as_str());
        }
    }
    visited.sort();
    assert_eq!(
        visited,
        [
            "capture_all",
            "copy_from",
            "initialize_performance",
            "install_performance",
            "load_patch"
        ]
    );
}

#[test]
fn a_cv_amount_keeps_its_matrix_entry_in_step() {
    // Patch Mod CV1 0 -> +2 -> cancel kept "+2" on the device: the snapshot
    // carried the engine's 0.02 matrix entry, which gr_update_modmatrix
    // (nonzero entries only) applied over set_cv1amt's restored 0.
    let mut p = abi::Ipc::default();
    p.cv1dest = 0;
    p.cv2dest = 4;
    p.cv1amt = 0.02;
    p.mod_matrix[2 * 11] = 0.02;
    let cv1 = bindings::patch("cv1_amount").unwrap();
    cv1.write(&mut p, 0.);
    super::link_cv_route(&mut p, "cv1_amount");
    assert_eq!(
        (p.cv1amt, p.mod_matrix[2 * 11]),
        (0., 0.),
        "cancel clears the route"
    );
    let cv2 = bindings::patch("cv2_amount").unwrap();
    cv2.write(&mut p, 35.);
    super::link_cv_route(&mut p, "cv2_amount");
    assert_eq!(p.mod_matrix[3 * 11 + 4], p.cv2amt);
    // Other settings leave the matrix alone.
    let before = p.mod_matrix;
    super::link_cv_route(&mut p, "cutoff");
    assert_eq!(p.mod_matrix, before);
}
