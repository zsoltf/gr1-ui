pub mod abi;
pub mod bindings;
mod comparison;
pub mod copy;
pub mod display;
pub mod firmware;
pub mod grains;
mod gui_pipe;
pub mod layout;
pub mod lfo;
pub mod listing;
mod macros;
mod midi;
pub mod native;
mod nes_audio;
#[cfg(test)]
pub(crate) use nes_audio::render_fixture;
mod panel;
pub mod storage;
#[cfg(test)]
pub(crate) mod tests;
mod uart;
pub mod view;

use abi::{Ipc, Multi};
use native::{Engine, PanelEvent};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use storage::{Document, Performance, Result};

pub type CaptureTarget = (usize, usize, usize, usize, String);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartEdit {
    Enable(usize),
    Disable(usize),
    Focus(usize),
}
/// One GUI notification the engine owes after a part edit this host asked
/// for: its event id, its value (None: any), and whether it may be absent.
/// Readback still runs for these events; only navigation skips them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EchoStep {
    pub action: u8,
    pub value: Option<u8>,
    pub optional: bool,
}
const SET_MULTIDISPLAY: u8 = abi::ACTION_SET_MULTIDISPLAY as u8;
const SET_PRESET: u8 = abi::ACTION_SET_PRESET as u8;
const MAIN: u8 = 6;

#[cfg(target_os = "linux")]
fn current_task_tids() -> Vec<i32> {
    fs::read_dir("/proc/self/task")
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().to_str()?.parse::<i32>().ok())
        .filter(|tid| *tid > 0)
        .collect()
}

#[cfg(target_os = "linux")]
fn pin_pre_engine_threads_to_cpu0(pre_engine_tids: &[i32]) {
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        libc::CPU_ZERO(&mut set);
        libc::CPU_SET(0, &mut set);
        for &tid in pre_engine_tids {
            let comm =
                fs::read_to_string(format!("/proc/self/task/{tid}/comm")).unwrap_or_default();
            if matches!(comm.trim(), "synth" | "grains1" | "grains2") {
                continue;
            }
            let _ = libc::sched_setaffinity(tid, std::mem::size_of::<libc::cpu_set_t>(), &set);
        }
    }
}
/// The notifications the applied edits produce, in order, starting from the
/// native multi `start` (part edits keep its patch slots). From the pinned
/// libgr.so.1.0.1, read statically and never run here:
/// - synth_enable_part(p) sends SET_MULTIDISPLAY when one part was on, then
///   SET_PRESET with p's patch slot (ipc_get_patchnum), no MAIN before it;
/// - synth_disable_part(p) focuses the lowest-numbered part still on, sends
///   SET_MULTIDISPLAY when only one remains, then SET_PRESET with that
///   part's patch slot, no MAIN before it;
/// - gr_focus_part(f) sends MAIN, then SET_PRESET with f's patch slot
///   (update_preset_to_uis), exactly as the player's preset button does.
/// All three send only while the library's display flag is set, as it was
/// in the recorded trace. A focus tail equals a preset press of the focused
/// part's slot, so only that exact press can be taken for it, and only
/// before the engine's own; the engine's tail then navigates instead.
pub fn part_echo(edits: &[PartEdit], start: &Multi) -> Vec<EchoStep> {
    let slot = |p: usize| Some(start.patchnums[p] as u8);
    let mut on = start.partenables.map(|v| v == 1);
    let owe = |action, value, optional| EchoStep {
        action,
        value,
        optional,
    };
    let mut steps = vec![];
    for edit in edits {
        match *edit {
            PartEdit::Enable(p) => {
                on[p] = true;
                steps.push(owe(SET_MULTIDISPLAY, None, true));
                steps.push(owe(SET_PRESET, slot(p), false));
            }
            PartEdit::Disable(p) => {
                // Native refuses to disable the last part, so one remains.
                on[p] = false;
                let focused = (0..4).find(|q| on[*q]).unwrap_or(p);
                steps.push(owe(SET_MULTIDISPLAY, None, true));
                steps.push(owe(SET_PRESET, slot(focused), false));
            }
            PartEdit::Focus(f) => {
                steps.push(owe(MAIN, Some(0), false));
                steps.push(owe(SET_PRESET, slot(f), false));
            }
        }
    }
    steps
}
/// Consume one event against the owed notifications: true when it is the
/// next one owed (skip its navigation). Only the kinds an echo is made of
/// (MAIN, SET_PRESET, SET_MULTIDISPLAY) are compared: WIN_NOTIFY, encoder
/// turns and pushes, menu buttons and other notifications are handled as
/// usual and leave the expectation in place. One of those kinds that is not
/// the next owed ends the expectation and is handled as the player's input.
/// The engine sends these while visual feedback is on, which the host turns
/// off only around its own preset visits (performance load, save and
/// initialize, copy between presets, patch load and revert), never around a
/// part edit.
pub fn consume_echo(steps: &mut Vec<EchoStep>, action: u8, value: u8) -> bool {
    if steps.is_empty() || ![MAIN, SET_PRESET, SET_MULTIDISPLAY].contains(&action) {
        return false;
    }
    while let Some(step) = steps.first().copied() {
        if step.action == action && step.value.is_none_or(|v| v == value) {
            steps.remove(0);
            return true;
        }
        if step.optional {
            steps.remove(0);
        } else {
            break;
        }
    }
    steps.clear();
    false
}
/// What full apply's gr_multitimbral_ipc2engine (0xfdc8) sends for the
/// multi already written to IPC: for each part on, in order,
/// synth_enable_part's SET_MULTIDISPLAY (one part on) and SET_PRESET with its
/// slot; parts off are refused before any notification. Each enable focuses
/// its part, writing IPC's focus (synth_focus_part 0x19240), and the walk
/// reloads that field (0xffc8) for its closing gr_focus_part: MAIN and the
/// slot of the last part on, not the requested focus. Device::multi then
/// restores the requested focus with synth_focus_part, which sends nothing.
/// The part a multi walk leaves focused is its last part on; the multi's
/// stored focus is the one to restore, when that part is on.
fn walk_focus(multi: &Multi) -> Option<i32> {
    let focus = usize::try_from(multi.stencilnr_in_focus)
        .ok()
        .filter(|f| *f < 4)?;
    (multi.partenables[focus] != 0).then_some(focus as i32)
}
fn full_apply_echo(multi: &Multi) -> Vec<EchoStep> {
    let mut calls: Vec<PartEdit> = (0..4)
        .filter(|p| multi.partenables[*p] != 0)
        .map(PartEdit::Enable)
        .collect();
    if let Some(&PartEdit::Enable(last)) = calls.last() {
        calls.push(PartEdit::Focus(last));
    }
    part_echo(&calls, multi)
}
/// A CV amount is also its matrix entry [CV row][cvNdest]: set_cv1amt
/// @0x26b10 writes both, and gr_ipc2patch then applies IPC's matrix with
/// gr_update_modmatrix @0x1e088, which copies only nonzero entries. A stale
/// entry in the snapshot therefore won over a new amount of 0 ("+2" kept
/// after cancel). Keep IPC's entry equal to the amount.
fn link_cv_route(p: &mut Ipc, id: &str) {
    let (row, dest, amount) = match id {
        "cv1_amount" => (2, p.cv1dest, p.cv1amt),
        "cv2_amount" => (3, p.cv2dest, p.cv2amt),
        _ => return,
    };
    if let Ok(dest) = usize::try_from(dest) {
        if dest < 11 {
            p.mod_matrix[row * 11 + dest] = amount;
        }
    }
}
/// The Parts On/Off request for `part`. Turning off the focused part moves
/// focus to the lowest-numbered part still on, which is the part the native
/// synth_disable_part focuses (stock behaviour). The request then keeps focus
/// on a part that is on and takes the narrow part-edit path.
pub fn toggle_part(m: &mut Multi, part: usize) {
    let on = m.partenables[part] == 0;
    m.partenables[part] = i32::from(on);
    if !on && m.stencilnr_in_focus == part as i32 {
        if let Some(remaining) = (0..4).find(|q| m.partenables[*q] == 1) {
            m.stencilnr_in_focus = remaining as i32;
        }
    }
}
#[derive(Debug, PartialEq, Eq)]
struct PartChanges {
    additions: [bool; 4],
    removals: [bool; 4],
    focus: usize,
}
// Performance::validate runs first, including uniqueness of every desired
// enabled preset (also when two previously-Off parts are enabled together).
fn part_changes(before: &Multi, desired: &Multi) -> Option<PartChanges> {
    let focus = usize::try_from(desired.stencilnr_in_focus).ok()?;
    if before.name != desired.name
        || before.patchnums != desired.patchnums
        || before.part_volumes.map(f32::to_bits) != desired.part_volumes.map(f32::to_bits)
        || before
            .partenables
            .iter()
            .chain(&desired.partenables)
            .any(|v| !matches!(v, 0 | 1))
        || !before.partenables.contains(&1)
        || !desired.partenables.contains(&1)
        || focus >= 4
        || desired.partenables[focus] != 1
    {
        return None;
    }
    let additions =
        std::array::from_fn(|p| before.partenables[p] == 0 && desired.partenables[p] == 1);
    // Native enable rejects an already-active copy of this preset, including
    // a part that would be removed later. Keep full apply for those handoffs.
    if (0..4).any(|p| {
        additions[p]
            && (0..4).any(|other| {
                other != p
                    && before.partenables[other] == 1
                    && before.patchnums[other] == desired.patchnums[p]
            })
    }) {
        return None;
    }
    Some(PartChanges {
        additions,
        removals: std::array::from_fn(|p| {
            before.partenables[p] == 1 && desired.partenables[p] == 0
        }),
        focus,
    })
}
fn apply_part_changes(
    changes: &PartChanges,
    mut call: impl FnMut(PartEdit) -> Result<()>,
) -> Result<()> {
    for p in 0..4 {
        if changes.additions[p] {
            call(PartEdit::Enable(p))?;
        }
    }
    for p in 0..4 {
        if changes.removals[p] {
            call(PartEdit::Disable(p))?;
        }
    }
    call(PartEdit::Focus(changes.focus))
}
/// Run the changes, recording each native call that succeeded (focus has no
/// status), so a refused or partial change owes only what ran.
fn apply_recorded(
    changes: &PartChanges,
    mut call: impl FnMut(PartEdit) -> Result<()>,
) -> (Vec<PartEdit>, Result<()>) {
    let mut applied = vec![];
    let result = apply_part_changes(changes, |edit| {
        call(edit)?;
        applied.push(edit);
        Ok(())
    });
    (applied, result)
}
#[cfg(test)]
mod echo_tests {
    use super::*;
    /// A native multi with these patch slots and enabled parts.
    fn multi(patchnums: [i32; 4], partenables: [i32; 4]) -> Multi {
        Multi {
            patchnums,
            partenables,
            ..Multi::default()
        }
    }
    /// Panel events as (action, value), WIN_NOTIFY included.
    fn feed(steps: &mut Vec<EchoStep>, events: &[(u8, u8)]) -> Vec<bool> {
        events
            .iter()
            .map(|(a, v)| consume_echo(steps, *a, *v))
            .collect()
    }
    const IDENTITY: [i32; 4] = [0, 1, 2, 3];
    #[test]
    fn enabling_parts_owes_the_recorded_native_sequences_across_batches() {
        // Part 2 (index 1), focus 0: b5118 of the 2026-11-24 native audit,
        // where the multi's slots were the identity [0, 1, 2, 3].
        let start = multi(IDENTITY, [1, 0, 0, 0]);
        let mut owed = part_echo(&[PartEdit::Enable(1), PartEdit::Focus(0)], &start);
        // A WIN_NOTIFY-only batch first: the notifications arrive later.
        assert_eq!(feed(&mut owed, &[(9, 0), (9, 0)]), [false, false]);
        assert_eq!(
            feed(&mut owed, &[(25, 2), (10, 1), (6, 0), (10, 0), (9, 0)]),
            [true, true, true, true, false]
        );
        assert!(owed.is_empty(), "completed");
        // Parts 3 and 4: no SET_MULTIDISPLAY (b5874, b6635), split batches.
        let start = multi(IDENTITY, [1, 1, 0, 0]);
        for part in [2, 3] {
            let mut owed = part_echo(&[PartEdit::Enable(part), PartEdit::Focus(0)], &start);
            assert_eq!(feed(&mut owed, &[(10, part as u8)]), [true]);
            assert_eq!(
                feed(&mut owed, &[(9, 0), (6, 0), (10, 0)]),
                [false, true, true]
            );
            assert!(owed.is_empty());
        }
    }
    #[test]
    fn set_preset_carries_patch_slots_not_part_numbers() {
        // Parts hold slots 5, 9, 2 and 7; focus stays on part 3 (slot 2).
        let mut start = multi([5, 9, 2, 7], [0, 0, 1, 0]);
        start.stencilnr_in_focus = 2;
        // Enabling part 2 owes its slot 9, then the restored focus slot 2.
        let owed = part_echo(&[PartEdit::Enable(1), PartEdit::Focus(2)], &start);
        let mut taken = owed.clone();
        assert_eq!(
            feed(&mut taken, &[(25, 2), (10, 9), (9, 0), (6, 0), (10, 2)]),
            [true, true, false, true, true]
        );
        assert!(taken.is_empty());
        // The part number in place of the slot is not this echo.
        let mut taken = owed.clone();
        assert_eq!(feed(&mut taken, &[(10, 1)]), [false]);
        assert!(taken.is_empty());
        // Nor is a refocus onto the part index (2) when its slot differs:
        // the tail's SET_PRESET must name the focused part's slot.
        let mut start = multi([5, 9, 4, 7], [0, 0, 1, 0]);
        start.stencilnr_in_focus = 2;
        let mut taken = part_echo(&[PartEdit::Enable(1), PartEdit::Focus(2)], &start);
        assert_eq!(
            feed(&mut taken, &[(10, 9), (6, 0), (10, 2)]),
            [true, true, false]
        );
        assert!(taken.is_empty());
    }
    #[test]
    fn disabling_owes_the_slot_of_the_lowest_part_still_on() {
        // Parts 1, 2 and 4 on (slots 5, 9, 7); focus on part 4.
        let start = multi([5, 9, 2, 7], [1, 1, 0, 1]);
        // Disabling part 1 refocuses part 2 natively (slot 9), then host
        // focus returns to part 4 (slot 7).
        let mut owed = part_echo(&[PartEdit::Disable(0), PartEdit::Focus(3)], &start);
        assert_eq!(
            feed(&mut owed, &[(10, 9), (9, 0), (6, 0), (10, 7)]),
            [true, false, true, true]
        );
        assert!(owed.is_empty());
        // Down to one part: SET_MULTIDISPLAY comes first, slot 5 of part 1.
        let start = multi([5, 9, 2, 7], [1, 0, 0, 1]);
        let mut owed = part_echo(&[PartEdit::Disable(3), PartEdit::Focus(0)], &start);
        assert_eq!(
            feed(&mut owed, &[(25, 0), (10, 5), (6, 0), (10, 5)]),
            [true, true, true, true]
        );
        // Two removals: the first refocuses the second until it goes too.
        let start = multi([5, 9, 2, 7], [1, 1, 1, 0]);
        let mut owed = part_echo(
            &[
                PartEdit::Disable(0),
                PartEdit::Disable(1),
                PartEdit::Focus(2),
            ],
            &start,
        );
        assert_eq!(
            feed(&mut owed, &[(10, 9), (25, 0), (10, 2), (6, 0), (10, 2)]),
            [true, true, true, true, true]
        );
        assert!(owed.is_empty());
    }
    #[test]
    fn focusing_a_part_owes_main_and_its_slot() {
        // Parts 1 and 3 on (slots 5 and 2); the host focuses part 3.
        let start = multi([5, 9, 2, 7], [1, 0, 1, 0]);
        let owed = || part_echo(&[PartEdit::Focus(2)], &start);
        let mut taken = owed();
        assert_eq!(
            feed(&mut taken, &[(9, 0), (6, 0), (9, 0), (10, 2)]),
            [false, true, false, true]
        );
        assert!(taken.is_empty());
        // The part index (3) or another slot is the player's preset press.
        for other in [3, 5, 9] {
            let mut taken = owed();
            assert_eq!(feed(&mut taken, &[(6, 0), (10, other)]), [true, false]);
            assert!(taken.is_empty());
        }
        // The one shared shape: a press of slot 2 itself before the engine's
        // report is taken for it, and the engine's report then navigates.
        let mut taken = owed();
        assert_eq!(
            feed(&mut taken, &[(6, 0), (10, 2), (6, 0), (10, 2)]),
            [true, true, false, false]
        );
    }
    #[test]
    fn a_physical_preset_press_is_never_taken_for_the_echo() {
        let start = multi(IDENTITY, [1, 0, 0, 0]);
        let owed = || part_echo(&[PartEdit::Enable(1), PartEdit::Focus(0)], &start);
        // The player's preset button (MAIN, SET_PRESET) before the echo.
        let mut taken = owed();
        assert_eq!(feed(&mut taken, &[(6, 0), (10, 0)]), [false, false]);
        assert!(taken.is_empty(), "a mismatch ends the expectation");
        // After completion, the same press navigates as stock does.
        let mut taken = owed();
        feed(&mut taken, &[(25, 2), (10, 1), (6, 0), (10, 0)]);
        assert_eq!(feed(&mut taken, &[(6, 0), (10, 0)]), [false, false]);
        // Encoder turns and pushes, menu buttons and other notifications
        // pass through untouched and leave the expectation in place.
        let mut taken = owed();
        assert_eq!(
            feed(
                &mut taken,
                &[(5, 1), (7, 0), (9, 0), (5, 255), (12, 0), (20, 3)]
            ),
            [false; 6]
        );
        assert_eq!(
            feed(
                &mut taken,
                &[(25, 2), (5, 1), (10, 1), (6, 0), (5, 1), (10, 0)]
            ),
            [true, false, true, true, false, true]
        );
        assert!(taken.is_empty());
        // A lone MAIN (send_main_screen_switch) before the head ends it.
        let mut taken = owed();
        assert_eq!(feed(&mut taken, &[(6, 0), (10, 1)]), [false, false]);
        assert!(taken.is_empty());
        // A SET_PRESET for another slot is not this enable's echo.
        let mut taken = owed();
        assert_eq!(feed(&mut taken, &[(10, 3)]), [false]);
        assert!(taken.is_empty());
    }
    #[test]
    fn refused_and_partial_changes_owe_only_what_ran() {
        let start = multi([5, 9, 2, 7], [1, 1, 0, 0]);
        // Nothing ran (the enable was refused): nothing is owed.
        assert!(part_echo(&[], &start).is_empty());
        // The enable ran but refocus did not: only its head is owed, so a
        // following MAIN, SET_PRESET stays the player's press.
        let mut owed = part_echo(&[PartEdit::Enable(2)], &start);
        assert_eq!(
            feed(&mut owed, &[(10, 2), (6, 0), (10, 5)]),
            [true, false, false]
        );
        // The enable ran and the later disable was refused: the enable's head
        // and nothing more.
        let mut owed = part_echo(&[PartEdit::Enable(2)], &start);
        assert_eq!(feed(&mut owed, &[(10, 2), (10, 5)]), [true, false]);
        // A failed capture or validation runs nothing.
        assert!(part_echo(&[], &multi([5, 9, 2, 7], [1, 0, 0, 0])).is_empty());
        // Enable and disable together (a handoff): heads in call order, then
        // the tail. Part 4 on, part 2 off: part 1 (slot 5) takes native
        // focus; the host then focuses part 4 (slot 7).
        let mut owed = part_echo(
            &[
                PartEdit::Enable(3),
                PartEdit::Disable(1),
                PartEdit::Focus(3),
            ],
            &start,
        );
        assert_eq!(
            feed(&mut owed, &[(10, 7), (10, 5), (6, 0), (10, 7)]),
            [true, true, true, true]
        );
        assert!(owed.is_empty());
    }
}
// The real controller and the native-boundary substitute use this ordering:
// refresh, validate the named target, then load exactly once.
fn load_capture_with<T>(
    host: &mut T,
    expected: &CaptureTarget,
    refresh: impl FnOnce(&mut T) -> Result<CaptureTarget>,
    load: impl FnOnce(&mut T, usize) -> Result<()>,
) -> Result<()> {
    let actual = refresh(host)?;
    if &actual != expected {
        return Err("Capture load cancelled: the target patch changed".into());
    }
    load(host, actual.3)
}
pub struct Device {
    engine: Engine,
    view: view::Revisions,
    comparison: Option<crate::compare::Comparison<comparison::Version>>,
    /// The data layout under the data root, detected once at startup.
    pub layout: layout::Layout,
    pub documents: Vec<Document>,
    pub states: Vec<Ipc>,
    pub macros: Vec<crate::macros::Bank>,
    macro_runtime: Vec<crate::macros::Runtime>,
    macro_backups: Vec<crate::macros::Bank>,
    pub shared: crate::resonator::Shared,
    /// The shared modules as last loaded or saved, in their saved form.
    saved_shared: serde_json::Value,
    macro_active: [bool; 32],
    macro_started: std::time::Instant,
    macro_frame_seconds: f64,
    macro_last_tick: std::time::Instant,
    pub dirty: [bool; 32],
    pub system: Document,
    pub performance: Performance,
    pub performance_slot: usize,
    pub performance_paths: Vec<PathBuf>,
    performance_source: PathBuf,
    pub directory: PathBuf,
    pub files: Vec<String>,
    pub clipboard: Vec<PathBuf>,
    pub display: display::Display,
    pub playing: bool,
    pub recording: Option<usize>,
    pub shift: bool,
    /// Shift physically held, as opposed to latched (`gr_get_shift_explicitly_pressed`).
    pub shift_explicit: bool,
    pub vu: f32,
    pub clipped: bool,
    pub dsp: f32,
    pub voice_pitch: [f32; 4],
    pub voice_volume: [f32; 4],
    pub normalize: bool,
    last_slot: usize,
    screen: Option<i32>,
    audio_cards: String,
    last_hotplug: std::time::Instant,
    /// GUI notifications the engine owes for the last `multi`, derived from
    /// the native calls that actually ran (a refused or partial change owes
    /// only what ran). Taken by the App when it navigates.
    pub part_echo: Vec<EchoStep>,
    /// What the last load replaced, one line each; taken by the App to show.
    pub notices: Vec<String>,
}
impl Device {
    pub fn open(library: &Path, root: &Path) -> Result<Self> {
        let layout = layout::Layout::detect(root);
        let (system, mut notices) = read_system(&layout.system_settings());
        let slot = system.number("current_performance")?.clamp(0., 49.) as usize;
        let performance_paths = layout.slots();
        // Files are read before native state or audio is changed.
        let loaded = read_performance(&layout.slot(slot));
        notices.extend(loaded.notices);
        let (perf, docs) = (loaded.performance, loaded.docs);
        let engine = Engine::open(library)?;
        let mut result = Self {
            engine,
            view: Default::default(),
            comparison: None,
            documents: docs.clone(),
            states: vec![Ipc::default(); 32],
            macros: docs
                .iter()
                .map(|d| crate::macros::Bank::decode(d.text(crate::macros::KEY)))
                .collect(),
            macro_runtime: vec![crate::macros::Runtime::default(); 32],
            shared: Default::default(),
            saved_shared: serde_json::Value::Null,
            macro_backups: docs
                .iter()
                .map(|d| crate::macros::Bank::decode(d.text(crate::macros::KEY)))
                .collect(),
            macro_active: [false; 32],
            macro_started: std::time::Instant::now(),
            macro_frame_seconds: 0.,
            macro_last_tick: std::time::Instant::now(),
            dirty: [false; 32],
            system,
            performance: perf,
            performance_slot: slot,
            performance_paths,
            performance_source: layout.slot(slot),
            directory: layout.internal(),
            layout,
            files: vec![],
            clipboard: vec![],
            display: display::Display::default(),
            playing: false,
            recording: None,
            shift: false,
            shift_explicit: false,
            vu: 0.,
            clipped: false,
            dsp: 0.,
            voice_pitch: [60.; 4],
            voice_volume: [100.; 4],
            normalize: true,
            last_slot: usize::MAX,
            screen: None,
            audio_cards: fs::read_to_string("/proc/asound/cards").unwrap_or_default(),
            last_hotplug: std::time::Instant::now(),
            part_echo: vec![],
            notices,
        };
        result.system.merge(result.performance.document.clone());
        result.send_settings()?;
        result.install_performance(docs, loaded.samples)?;
        if let Err(e) = result.change_directory(result.layout.internal()) {
            result.notices.push(format!("Files: {e}"));
        }
        Ok(result)
    }
    pub fn start(&mut self) -> Result<()> {
        // SDL/VideoCore must create their threads first, as in the stock GUI.
        // libgr_start_synthesis pins its caller to CPU 0 with SCHED_FIFO;
        // graphics threads created afterwards inherit those constraints.
        #[cfg(target_os = "linux")]
        let pre_engine_tids = current_task_tids();
        self.engine.start()?;
        // Keep pre-existing SDL/VideoCore worker threads (such as VCHIQ) on
        // CPU 0 under SCHED_OTHER so they never migrate onto Core 1's synth loop.
        #[cfg(target_os = "linux")]
        pin_pre_engine_threads_to_cpu0(&pre_engine_tids);
        self.poll()?;
        Ok(())
    }
    pub fn master_volume(&self) -> f32 {
        self.engine.master_volume() * 100.
    }
    pub fn view_revisions(&self) -> view::Revisions {
        self.view
    }
    pub fn set_clipboard(&mut self, paths: Vec<PathBuf>) {
        self.clipboard = paths;
        self.view.files = self.view.files.wrapping_add(1);
    }
    /// The engine's own capture connection (sampler_connected, set when
    /// arecord_connect_sampler opens an input).
    pub fn input_connected(&self) -> bool {
        self.engine.sampler_connected()
    }
    pub fn scan_live_input(&self) -> bool {
        self.states[self.slot()].sampling_enabled != 0 && self.engine.sampler_connected()
    }
    pub fn midi_input(&self) -> &crate::midi::Input {
        self.engine.midi
    }
    pub fn panel_input(&self) -> &crate::panel::Input {
        self.engine.panel
    }
    pub fn slot(&self) -> usize {
        self.performance.multis[self.performance.current].patchnums[self.part()] as usize
    }
    /// Whether the focused part has a level for Play voice `voice` (0..4):
    /// set_voice_vol @0x23778 changes a part's engine voice only while the
    /// voice plays (playing_notes), the part responds to Play (patch +0x3cc,
    /// responds_to_playmode) and the voice map gives it an engine voice.
    pub fn voice_playing(&self, voice: usize) -> bool {
        self.engine.voice_playing(voice)
            && self.states[self.slot()].responds_to_playmode != 0
            && self.engine.voice_controls(self.part()).1[voice.min(3)].is_some()
    }
    pub fn part(&self) -> usize {
        self.performance.multis[self.performance.current].stencilnr_in_focus as usize
    }
    fn capture(&mut self) -> Result<usize> {
        let raw_slot = unsafe { (self.engine.api.gr_get_patchnum)() };
        let slot = if (0..32).contains(&raw_slot) {
            raw_slot as usize
        } else {
            let fallback = self.slot().min(31);
            eprintln!(
                "[gr1-capture] native engine reported preset {raw_slot}; using slot {fallback}"
            );
            fallback
        };
        let state = self.base_snapshot();
        self.view.capture_patch(
            slot,
            &mut self.states[slot],
            &mut self.documents[slot],
            &mut self.dirty[slot],
            state,
        );
        let previous = (self.performance.current, self.performance.multis);
        self.performance.current = state.current_multi_preset.clamp(0, 3) as usize;
        self.performance.multis = state.multi_presets;
        if self.performance.validate().is_err() {
            for note in self.performance.repair() {
                eprintln!("[gr1-capture] repaired live multi state: {note}");
            }
            if let Err(e) = self.performance.validate() {
                eprintln!("[gr1-capture] keeping previous multi state ({e})");
                (self.performance.current, self.performance.multis) = previous;
            }
        }
        self.recall_macro_membership();
        self.expire_comparison();
        Ok(slot)
    }
    pub fn poll(&mut self) -> Result<Vec<PanelEvent>> {
        if self.last_hotplug.elapsed() >= std::time::Duration::from_secs(1) {
            if let Ok(cards) = fs::read_to_string("/proc/asound/cards") {
                if cards != self.audio_cards {
                    unsafe {
                        (self.engine.api.alsamidi_restart)();
                        (self.engine.api.arecord_connect_sampler)();
                    }
                    self.audio_cards = cards;
                }
            }
            self.last_hotplug = std::time::Instant::now();
        }
        let synchronized = self.engine.encoder_reference().is_some();
        let events = self.engine.events()?;
        if !synchronized
            && (std::env::var_os("GR1_UI_TRACE").is_some()
                || std::env::var_os("GR1_UI_PANEL_TRACE").is_some())
        {
            if let Some(value) = self.engine.encoder_reference() {
                eprintln!(
                    "[gr1-panel] event=5 ENC_ROT value={value} screen={} skipped=first-report",
                    self.screen.map_or("-".into(), |s| s.to_string())
                );
            }
        }
        let slot = self.capture()?;
        self.tick_macros(false)?;
        self.playing = self.engine.playing();
        let was_recording = self.recording;
        unsafe {
            self.shift = (self.engine.api.gr_get_shift_enabled)() != 0;
            self.shift_explicit = (self.engine.api.gr_get_shift_explicitly_pressed)() != 0;
            self.recording = if (self.engine.api.gr_is_recording)() != 0 {
                self.recording.or(Some(slot))
            } else {
                None
            };
            self.vu = (self.engine.api.gr_get_vu)();
            self.clipped = self.engine.input_clipped();
            self.dsp = (self.engine.api.get_dsp_usage)();
        }
        let (sliders, levels) = self.engine.voice_controls(self.part());
        for i in 0..4 {
            if let Some(v) = sliders[i] {
                self.voice_pitch[i] = self.states[slot].basenote as f32
                    + v as f32 / 1023. * self.states[slot].slider_semitones as f32;
            }
            if let Some(v) = levels[i] {
                self.voice_volume[i] = v * 100.;
            }
        }
        if self.last_slot == usize::MAX || was_recording.is_some() && self.recording.is_none() {
            self.display.invalidate();
        }
        // UPDATE_PATCH (11) is emitted while turning sound controls. Like
        // stock, refresh parameter readback without rescanning unchanged PCM.
        // Loads/edits invalidate explicitly; recording and length changes are
        // handled separately. Preset recall may restore PCM of the same length.
        if events.iter().any(|e| matches!(e.action, 10 | 27)) {
            self.end_comparison();
            self.display.waves[slot].frames = -1;
        }
        self.last_slot = slot;
        self.expire_comparison();
        self.poll_display();
        Ok(events)
    }
    fn refresh_waveform(&mut self) {
        self.end_comparison();
        self.display.invalidate();
        self.poll_display();
    }
    fn editable(&self) -> Result<()> {
        if self.performance.multis[self.performance.current].partenables[self.part()] == 0
            || unsafe { (self.engine.api.gr_get_patchnum)() } != self.slot() as i32
        {
            return Err("Enable this part before editing its sound".into());
        }
        Ok(())
    }
    fn apply(&mut self, p: Ipc) -> Result<()> {
        self.editable()?;
        storage::validate_ipc(&p)?;
        self.engine.apply_patch(&p);
        let slot = self.slot();
        self.macro_runtime[slot].reset();
        let slot = self.capture()?;
        self.dirty[slot] = true;
        self.view.patch(slot);
        self.tick_macros(true)?;
        Ok(())
    }
    pub fn param(&mut self, index: usize, alternate: bool, value: f32) -> Result<()> {
        let mut p = self.base_snapshot();
        if alternate && matches!(index, 4 | 5) {
            bindings::patch(if index == 4 { "direction" } else { "pan" })
                .unwrap()
                .write(&mut p, value);
        } else {
            bindings::param(&mut p, index, value);
        }
        self.apply(p)
    }
    /// Bounded Parts trace only: apply the existing native fader selector and
    /// its UI mirror without persisting system or performance preferences.
    pub(crate) fn diagnostic_parts_slider_mode(&mut self, text: &str) -> Result<()> {
        if std::env::var("GR1_UI_TRACE").as_deref() != Ok("1")
            || std::env::var("GR1_UI_TRACE_PARTS").as_deref() != Ok("1")
        {
            return Err("Transient Parts mode requires the explicit device trace".into());
        }
        let mode = storage::number(text)? as i32;
        if !(0..=2).contains(&mode) {
            return Err("Invalid native ADSR slider mode".into());
        }
        // Pinned 0x1e5ac -> 0x2a030: debug_log then controller+0x1c store.
        unsafe {
            (self.engine.api.gr_set_adsr_slider_mode)(mode);
        }
        self.system.put("adsr_slider_mode", text);
        self.view.system = self.view.system.wrapping_add(1);
        Ok(())
    }

    pub fn setting(&mut self, id: &str, value: f32) -> Result<()> {
        if crate::motion::supports(id) || crate::resonator::supports(id) {
            let mut shared = self.shared.clone();
            if crate::motion::supports(id) {
                shared.motion.set(id, value)?;
            } else {
                shared.sound.set(id, value)?;
            }
            return self.set_shared(shared);
        }
        if !value.is_finite() {
            return Err("Setting must be finite".into());
        }
        if let Some((key, scale)) = bindings::system(id) {
            let old = self.system.clone();
            self.system.put(key, value / scale);
            self.view.system = self.view.system.wrapping_add(1);
            if let Err(e) = self.send_settings() {
                self.system = old;
                return Err(e);
            }
            self.system.save(&self.layout.system_settings(), "system")?;
            self.performance.document.put(key, value / scale);
        } else if id == "sample_size" {
            self.editable()?;
            if self.recording.is_some() {
                return Err("Stop recording before resizing the sample".into());
            }
            if !(0.01..=112.).contains(&value) {
                return Err("Sample size must be 0.01 to 112 seconds".into());
            }
            unsafe {
                (self.engine.api.gr_init_current_sample)(value, 0);
            }
            self.dirty[self.slot()] = true;
            self.view.patch(self.slot());
            self.refresh_waveform();
        } else if id == "normalize" {
            self.normalize = value != 0.;
            self.view.normalize = self.view.normalize.wrapping_add(1);
        } else if id == "samba" {
            self.samba(value != 0.)?;
            self.system.put("samba", value);
            self.view.system = self.view.system.wrapping_add(1);
        } else if let Some(rest) = id.strip_prefix("voice") {
            self.editable()?;
            let index = rest
                .chars()
                .next()
                .and_then(|c| c.to_digit(10))
                .filter(|i| (1..=4).contains(i))
                .ok_or("Invalid voice")? as usize
                - 1;
            if id.ends_with("_pitch") {
                let p = self.base_snapshot();
                let range = p.slider_semitones as f32;
                if range <= 0. || value < p.basenote as f32 || value > p.basenote as f32 + range {
                    return Err(format!(
                        "Voice slider range is {} to {}",
                        p.basenote,
                        p.basenote + p.slider_semitones
                    ));
                }
                unsafe {
                    (self.engine.api.handle_note_slider)(
                        ((value - p.basenote as f32) / range * 1023.).round() as i32,
                        index as i32,
                    );
                }
                self.voice_pitch[index] = value;
            } else {
                // Native set_voice_vol only reaches a voice while its note
                // plays; otherwise the level would silently read back.
                if !self.voice_playing(index) {
                    return Err(format!("Voice {} level changes while it plays", index + 1));
                }
                unsafe {
                    (self.engine.api.set_voice_vol)(index as i32, value / 100.);
                }
                self.voice_volume[index] = value;
            }
        } else if id == "matrix_mode" {
            self.engine.set_panel_mode(value != 0.);
        } else if let Some(binding) = bindings::patch(id) {
            let mut p = self.base_snapshot();
            binding.write(&mut p, value);
            link_cv_route(&mut p, id);
            self.apply(p)?;
            // gr_ipc2patch never applies these flags and gr_patch2ipc copies
            // the patch's own value back over IPC; stock uses their setters.
            let flag = i32::from(value != 0.);
            unsafe {
                match id {
                    "free_scale" => (self.engine.api.gr_set_freescale)(flag),
                    "mpe_clip" => (self.engine.api.gr_set_mpe_pos_clip_enabled)(flag),
                    "lfo_delay" => (self.engine.api.gr_set_lfo_delay_enabled)(flag),
                    _ => {}
                }
            }
            if id == "sampling" {
                unsafe {
                    (self.engine.api.gr_set_sampling_enabled)(i32::from(value != 0.));
                }
            }
        } else {
            return Err(format!("No native binding for {id}"));
        }
        self.capture()?;
        Ok(())
    }
    pub fn route(&mut self, source: usize, dest: usize, value: f32) -> Result<()> {
        self.editable()?;
        if source >= 9 || dest >= 11 || !value.is_finite() {
            return Err("Invalid modulation route".into());
        }
        unsafe {
            (self.engine.api.gr_set_modmatrix_entry_float)(source as i32, dest as i32, value);
        }
        self.capture()?;
        self.dirty[self.slot()] = true;
        self.view.patch(self.slot());
        Ok(())
    }
    pub fn scale(&mut self, notes: [bool; 12]) -> Result<()> {
        let mut p = self.base_snapshot();
        p.western_scale = notes.map(i32::from);
        self.apply(p)
    }
    fn send_settings(&mut self) -> Result<()> {
        let s = &self.system;
        let mut channels = [0; 4];
        for (i, ch) in channels.iter_mut().enumerate() {
            *ch = s.number(&format!("midi_channel{}", i + 1))? as i32;
            if !(0..=16).contains(ch) {
                return Err("MIDI channel must be 0 to 16".into());
            }
        }
        let direct = s.number("direct_shift")? as i32;
        let menu = s.number("menu_slider_enabled")? as i32;
        let invert = s.number("encoder_invert")? as i32;
        let conv = s.number("conv44")? as i32;
        unsafe {
            for (i, ch) in channels.iter().enumerate() {
                (self.engine.api.midi_set_channel)(i as i32, *ch);
            }
            (self.engine.api.set_led_brightness)(
                (s.number("led_brightness")?.clamp(0., 100.) * 2.55) as i32,
            );
            (self.engine.api.phui_set_setpoints)(s.number("setpoints")? as i32);
            (self.engine.api.phui_set_playtogglemode)(s.number("playtogglemode")? as i32);
            (self.engine.api.gr_set_adsr_slider_mode)(s.number("adsr_slider_mode")? as i32);
            (self.engine.api.gr_set_cc2cv)(s.number("cc2cv")? as i32);
            (self.engine.api.gr_set_ccvis)(s.number("cc_vis_updates")? as i32);
            (self.engine.api.gr_set_grainstop)(s.number("grainstop")? as i32);
            (self.engine.api.midi_set_mpe_enabled)(s.number("mpe_enabled")? as i32);
            (self.engine.api.gr_set_pitchbend_range)(s.number("pitchbend_range")? / 12.);
            (self.engine.api.set_precision_cc_enabled)(s.number("precision_cc_enabled")? as i32);
            (self.engine.api.gr_set_monitor_level)(s.number("monitor_level")?);
        }
        self.engine.edit_global(|p| {
            p.direct_shift = direct;
            p.menu_slider_enabled = menu;
            p.encoder_invert = invert;
            p.conv44 = conv;
        });
        Ok(())
    }
    /// The screen id last given to the engine; panel events are emitted under it.
    pub fn screen_id(&self) -> Option<i32> {
        self.screen
    }
    pub fn screen(&mut self, screen: i32) {
        if self.screen != Some(screen) {
            unsafe {
                (self.engine.api.set_screen)(screen);
            }
            if screen != 1 {
                self.stop_preview();
            }
            self.screen = Some(screen);
        }
    }
    pub fn is_playing(&self) -> bool {
        self.engine.playing()
    }
    pub fn audio_timing_trace(&self) -> Option<String> {
        nes_audio::timing_trace()
    }
    pub fn play(&mut self) {
        unsafe {
            (self.engine.api.phui_actuate_button)(14, 1);
            (self.engine.api.phui_actuate_button)(14, 0);
        }
    }
    pub fn shift(&mut self, on: bool) {
        unsafe {
            (self.engine.api.phui_actuate_button)(11, i32::from(on));
        }
    }
    pub fn record(&mut self, on: bool) -> Result<()> {
        if on {
            self.editable()?;
            self.end_comparison();
        }
        let mut p = self.base_snapshot();
        if on {
            if p.startmode == 0 {
                p.startmode = 1;
            }
            p.sampling_enabled = 1;
            self.apply(p)?;
        }
        unsafe {
            (self.engine.api.gr_set_sampling_enabled)(i32::from(on));
            (self.engine.api.gr_enable_rec_to_patch)(i32::from(on));
        }
        self.dirty[self.slot()] = true;
        self.view.patch(self.slot());
        Ok(())
    }
    pub fn aux(&mut self, on: bool) {
        if on {
            self.end_comparison();
        }
        self.engine.aux_record(on);
    }
    pub fn multi(&mut self, f: impl FnOnce(&mut Multi)) -> Result<()> {
        // Nothing is owed until native calls run below.
        self.part_echo.clear();
        self.capture()?;
        let current = self.performance.current;
        let before = self.performance.multis[current];
        f(&mut self.performance.multis[current]);
        if let Err(e) = self.performance.validate() {
            self.performance.multis[current] = before;
            return Err(e);
        }
        let multi = self.performance.multis[current];
        self.performance.multis[current] = before;
        if let Some(changes) = part_changes(&before, &multi) {
            // Leave IPC's old enables intact: these stock operations inspect
            // the old count/assignments and update the flags themselves.
            let (applied, result) = apply_recorded(&changes, |edit| {
                let (status, operation, part) = unsafe {
                    match edit {
                        PartEdit::Enable(p) => {
                            ((self.engine.api.synth_enable_part)(p as i32), "enable", p)
                        }
                        PartEdit::Disable(p) => {
                            ((self.engine.api.synth_disable_part)(p as i32), "disable", p)
                        }
                        PartEdit::Focus(p) => {
                            (self.engine.api.gr_focus_part)(p as i32);
                            return Ok(());
                        }
                    }
                };
                if status == 0 {
                    Ok(())
                } else {
                    Err(format!(
                        "Native engine refused to {operation} part {} (status {status})",
                        part + 1
                    ))
                }
            });
            self.part_echo = part_echo(&applied, &before);
            let captured = self.capture();
            if let Err(error) = result {
                return Err(match captured {
                    Ok(_) => error,
                    Err(readback) => format!("{error}; readback failed: {readback}"),
                });
            }
            captured?;
            let actual = self.performance.multis[self.performance.current];
            if self.performance.current != current
                || actual != multi
                || actual.part_volumes.map(f32::to_bits) != multi.part_volumes.map(f32::to_bits)
            {
                return Err("Native part change did not reach the requested state".into());
            }
            // Full apply backs up the desired IPC before its callbacks. Here
            // that same state is backed up only after native ops really reach it.
            unsafe {
                (self.engine.api.gr_backup_mt_preset)(current as i32);
            }
            return Ok(());
        }
        self.engine
            .edit_global(|p| p.multi_presets[current] = multi);
        unsafe {
            (self.engine.api.gr_multitimbral_ipc2engine)();
            // Enabling each part focuses it and overwrites IPC's requested focus.
            // Reassert the validated request after that synchronous native walk.
            (self.engine.api.synth_focus_part)(multi.stencilnr_in_focus);
        }
        // synth_focus_part sends nothing; the walk's notifications are owed.
        self.part_echo = full_apply_echo(&multi);
        self.capture()?;
        Ok(())
    }
    pub fn part_volume(&mut self, part: usize, volume: f32) -> Result<()> {
        if part >= 4 {
            return Err("Invalid part".into());
        }
        self.edit_part_volumes(|volumes| volumes[part] = volume)
    }
    pub fn part_volumes(&mut self, volumes: [f32; 4]) -> Result<()> {
        self.edit_part_volumes(|current| *current = volumes)
    }
    fn edit_part_volumes(&mut self, edit: impl FnOnce(&mut [f32; 4])) -> Result<()> {
        self.capture()?;
        let current = self.performance.current;
        let mut volumes = self.performance.multis[current].part_volumes;
        edit(&mut volumes);
        if volumes
            .iter()
            .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
        {
            return Err("Invalid part volume".into());
        }
        // Part::postprocess (pinned engine 0x10470..0x104c0) reads these
        // levels directly each block, including levels retained for Off parts.
        // Whole-multi apply refocuses the part and emits MAIN/SET_PRESET.
        self.engine
            .edit_global(|p| p.multi_presets[current].part_volumes = volumes);
        self.capture()?;
        Ok(())
    }
    pub fn select_multi(&mut self, index: usize) -> Result<()> {
        if index >= 4 {
            return Err("Invalid multi preset".into());
        }
        self.capture()?;
        unsafe {
            (self.engine.api.synth_set_multi_preset)(index as i32);
        }
        // synth_set_multi_preset @0x18aac restores the multi it leaves from
        // backup_multi_preset (when mt_preset_backup_valid), sets the index
        // and tail-calls gr_multitimbral_ipc2engine, which backs up the
        // chosen multi (gr_backup_mt_preset @0x18a04) before the walk. Each
        // enable then focuses its part and rewrites the multi's stored focus
        // (synth_focus_part 0x19240, IPC multi +0x100): the walk ends on the
        // last part on. Put back the focus the backup kept, as Device::multi
        // does after full apply (synth_focus_part sends nothing), and owe
        // the walk's notifications for the multi it walked.
        let walked = self.engine.walked_multi();
        if let Some(focus) = walk_focus(&walked) {
            unsafe {
                (self.engine.api.synth_focus_part)(focus);
            }
        }
        self.part_echo = full_apply_echo(&walked);
        self.capture()?;
        Ok(())
    }
    pub fn load_capture(&mut self, path: &Path, expected: &CaptureTarget) -> Result<()> {
        load_capture_with(
            self,
            expected,
            |host| {
                host.capture()?;
                host.editable()?;
                let slot = host.slot();
                Ok((
                    host.performance_slot,
                    host.performance.current,
                    host.part(),
                    slot,
                    host.documents[slot].text("sample").into(),
                ))
            },
            |host, slot| host.load_sample(path, slot),
        )
    }
    pub fn load_sample(&mut self, path: &Path, slot: usize) -> Result<()> {
        self.suspend_macros();
        if slot >= 32 || !path.is_file() {
            return Err("Select an audio file".into());
        }
        let c = Engine::string(path)?;
        let name = path.file_name().unwrap().to_string_lossy();
        let preset = path.file_stem().unwrap().to_string_lossy();
        let sample = std::ffi::CString::new(name.as_bytes()).map_err(|e| e.to_string())?;
        let preset = std::ffi::CString::new(preset.as_bytes()).map_err(|e| e.to_string())?;
        if name.len() > 255 || preset.as_bytes().len() > 255 {
            return Err("Sample filename exceeds native limit".into());
        }
        let loaded = unsafe {
            (self.engine.api.gr_load_sample)(c.as_ptr(), slot as i32, i32::from(self.normalize))
        };
        if loaded < 0 {
            return Err(format!("Could not load {}", path.display()));
        }
        unsafe {
            (self.engine.api.gr_set_sample_name)(slot as i32, sample.as_ptr());
            (self.engine.api.gr_set_preset_name)(slot as i32, preset.as_ptr());
            (self.engine.api.gr_backup_patch)(slot as i32);
            self.macro_backups[slot] = self.macros[slot].clone();
        }
        self.documents[slot].put("sample", name);
        self.documents[slot].put("name", preset.to_string_lossy());
        self.documents[slot].put("samplesize", loaded as f32 / 44100.);
        self.dirty[slot] = true;
        self.view.patch(slot);
        self.capture()?;
        self.refresh_waveform();
        Ok(())
    }
    pub fn preview(&mut self, path: &Path) -> Result<()> {
        unsafe {
            (self.engine.api.gr_disable_preview)();
        }
        if self.system.number("soundpreviews")? != 0. && path.is_file() {
            let c = Engine::string(path)?;
            let result = unsafe { (self.engine.api.gr_load_temp_sample)(c.as_ptr()) };
            if result < 0 {
                return Err("Could not preview this sample".into());
            }
            unsafe {
                (self.engine.api.gr_enable_preview)();
            }
        }
        Ok(())
    }
    pub fn stop_preview(&mut self) {
        unsafe {
            (self.engine.api.gr_disable_preview)();
        }
    }
    pub fn load_patch(&mut self, path: &Path, slot: usize) -> Result<()> {
        self.editable()?;
        if slot != self.slot() {
            return Err("Select the destination part first".into());
        }
        let (mut doc, sample, notice) = if path.is_dir() {
            read_preset(path)
        } else {
            read_patch_file(path)?
        };
        let mut notices = Vec::new();
        if let Some(notice) = notice {
            notices.push(notice);
        }
        // install_patch re-selects the focused preset with gr_set_preset,
        // whose parts_set_preset reports MAIN and SET_PRESET while visual
        // feedback is on (0x1a0ec): Revert and Load then left Presets for
        // Main. Re-selecting is how the host installs, not the player's
        // navigation; keep it silent as install_performance does.
        unsafe {
            (self.engine.api.gr_visual_updates_off)();
        }
        let installed = match sample.as_deref() {
            Some(sample_path) => match self.install_patch(slot, &doc, Some(sample_path)) {
                Ok(frames) => Ok(frames),
                Err(e) => {
                    let name = sample_path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy();
                    let short = e.replace(&sample_path.display().to_string(), &name);
                    notices.push(format!("{short}; silent"));
                    doc.put("sample", "empty.wav");
                    self.install_patch(slot, &doc, None)
                }
            },
            None => self.install_patch(slot, &doc, None),
        };
        unsafe {
            (self.engine.api.gr_visual_updates_on)();
        }
        installed?;
        self.notices.extend(notices);
        self.documents[slot] = doc;
        self.dirty[slot] = true;
        self.view.patch(slot);
        self.capture()?;
        self.refresh_waveform();
        Ok(())
    }
    fn install_patch(&mut self, slot: usize, doc: &Document, sample: Option<&Path>) -> Result<i32> {
        self.suspend_macros();
        self.end_comparison();
        let p = doc.ipc()?;
        let c = sample.map(Engine::string).transpose()?;
        unsafe {
            (self.engine.api.gr_set_preset)(slot as i32);
        }
        let loaded = match (sample, c) {
            (Some(sample), Some(c)) => {
                let loaded =
                    unsafe { (self.engine.api.gr_load_sample)(c.as_ptr(), slot as i32, 0) };
                if loaded < 0 {
                    return Err(format!("Engine could not load {}", sample.display()));
                }
                loaded
            }
            _ => {
                let via_file = self
                    .empty_sample()
                    .and_then(|empty| Engine::string(&empty))
                    .ok()
                    .map(|c| unsafe {
                        (self.engine.api.gr_load_sample)(c.as_ptr(), slot as i32, 0)
                    })
                    .filter(|&n| n >= 0);
                match via_file {
                    Some(frames) => frames,
                    None => unsafe {
                        (self.engine.api.gr_init_current_sample)(1., 1);
                        (self.engine.api.gr_get_samplelength)(slot as i32)
                    },
                }
            }
        };
        // gr_load_sample leaves a reversible edit. Without the stock GUI's
        // sample backup, the next preset selection restores the previous PCM
        // and length (one frame for a slot that has never been loaded).
        unsafe {
            (self.engine.api.gr_duplicate_sample)();
        }
        self.engine.apply_patch(&p);
        self.macro_runtime[slot].reset();
        self.macros[slot] = crate::macros::Bank::decode(doc.text(crate::macros::KEY));
        self.states[slot] = self.base_snapshot();
        self.view.patch(slot);
        unsafe {
            (self.engine.api.gr_backup_patch)(slot as i32);
            self.macro_backups[slot] = self.macros[slot].clone();
        }
        if self.display.trace {
            eprintln!(
                "[gr1-load] slot={slot} frames={loaded} path={}",
                sample.map_or_else(|| "<silent>".into(), |s| s.display().to_string())
            );
        }
        Ok(loaded)
    }
    fn install_performance(
        &mut self,
        mut docs: Vec<Document>,
        samples: Vec<Option<PathBuf>>,
    ) -> Result<()> {
        let text = self.performance.document.text(crate::resonator::SHARED_KEY);
        let value = if text.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_str(text).map_err(|e| format!("Invalid shared Resonator: {e}"))?
        };
        let legacy = crate::macros::Bank::decode(docs[self.slot()].text(crate::macros::KEY));
        let shared = crate::resonator::Shared::recall(&value, &legacy)?;
        let mut loaded_frames = [0; 32];
        unsafe {
            (self.engine.api.gr_visual_updates_off)();
            (self.engine.api.gr_set_monotimbral)();
            (self.engine.api.gr_mute_sound)();
        }
        let result: Result<()> = (|| {
            for (i, sample) in samples.iter().enumerate() {
                // As stock: a sample the engine cannot load leaves the preset
                // playing on; here it gets the engine's empty sample (or an
                // in-memory silent frame if /tmp cannot be written).
                let installed = match sample {
                    Some(path) => self.install_patch(i, &docs[i], Some(path)).map_err(|e| {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        e.replace(&path.display().to_string(), &name)
                    }),
                    None => Err(String::new()),
                };
                loaded_frames[i] = match installed {
                    Ok(frames) => frames,
                    Err(e) => {
                        if !e.is_empty() {
                            self.notices.push(format!("Preset {}: {e}; silent", i + 1));
                        }
                        docs[i].put("sample", "empty.wav");
                        self.install_patch(i, &docs[i], None)?
                    }
                };
            }
            Ok(())
        })();
        // Failed loads remain muted and return the failing file; never claim success.
        result?;
        self.documents = docs;
        self.engine.midi.configure(&shared.midi);
        self.shared = shared;
        self.view.shared = self.view.shared.wrapping_add(1);
        self.performance
            .document
            .put(crate::resonator::SHARED_KEY, self.shared.encode());
        self.restore_multi();
        // Check after every preset has been visited and the active multi has
        // been recalled: if the engine truncated or dropped a sample, warn and
        // surface a notice instead of aborting startup.
        let mut retained_all = true;
        for (slot, expected) in loaded_frames.iter().enumerate() {
            let actual = unsafe { (self.engine.api.gr_get_samplelength)(slot as i32) };
            if actual != *expected {
                retained_all = false;
                eprintln!(
                    "[gr1-load] preset {} sample length changed during recall: {expected} -> {actual} frames",
                    slot + 1
                );
                self.notices.push(format!(
                    "Preset {}: sample length {actual} frames (expected {expected})",
                    slot + 1
                ));
            }
        }
        if retained_all && self.display.trace {
            eprintln!("[gr1-load] performance retained all 32 sample lengths after recall");
        }
        unsafe {
            (self.engine.api.gr_visual_updates_on)();
            (self.engine.api.gr_unmute_sound)();
        }
        self.capture()?;
        self.dirty = [false; 32];
        self.saved_shared = self.shared.encode();
        self.view.all_patches();
        self.last_slot = usize::MAX;
        Ok(())
    }
    /// Modules, routing or FX differ from what was loaded or saved, compared
    /// in the saved form so values that do not persist never count.
    pub fn shared_edited(&self) -> bool {
        self.shared.encode() != self.saved_shared
    }
    pub fn load_performance(&mut self, index: usize) -> Result<()> {
        let path = self
            .performance_paths
            .get(index)
            .ok_or("Invalid performance slot")?
            .clone();
        self.load_performance_path(&path)?;
        self.performance_slot = index;
        self.system.put("current_performance", index);
        self.view.system = self.view.system.wrapping_add(1);
        self.system.save(&self.layout.system_settings(), "system")
    }
    pub fn load_performance_path(&mut self, path: &Path) -> Result<()> {
        let loaded = read_performance(path);
        self.notices = loaded.notices;
        let (perf, docs) = (loaded.performance, loaded.docs);
        let path = if path.is_file() {
            path.parent().ok_or("Performance has no folder")?
        } else {
            path
        };
        self.performance = perf;
        self.performance_source = path.into();
        self.system.merge(self.performance.document.clone());
        self.view.system = self.view.system.wrapping_add(1);
        self.send_settings()?;
        self.install_performance(docs, loaded.samples)
    }
    /// The engine's own empty sample, written once outside the instrument's
    /// data, for presets whose sample is missing or unreadable.
    fn empty_sample(&self) -> Result<PathBuf> {
        let path = std::env::temp_dir().join("gr1-ui-empty.wav");
        if !path.is_file() {
            let c = Engine::string(&path)?;
            if unsafe { (self.engine.api.gr_save_empty_sample)(c.as_ptr()) } != 0 {
                return Err("Could not prepare an empty sample".into());
            }
        }
        Ok(path)
    }
    pub fn imported(&self) -> bool {
        self.performance_source != self.performance_paths[self.performance_slot]
    }
    fn capture_all(&mut self) -> Result<()> {
        self.suspend_macros();
        self.record(false)?;
        self.capture()?;
        let perf = self.performance.clone();
        // Follow the stock save flow: preserve active edits before preset recall,
        // then silence playback while visiting all 32 presets.
        unsafe {
            for (slot, on) in perf.multis[perf.current]
                .patchnums
                .iter()
                .zip(perf.multis[perf.current].partenables)
            {
                if on != 0 {
                    (self.engine.api.gr_backup_patch)(*slot);
                    self.macro_backups[*slot as usize] = self.macros[*slot as usize].clone();
                }
            }
            // Match stock save_perf: keep the current sample edit while
            // visiting other presets to collect their state for saving.
            (self.engine.api.gr_clear_sample_dirty)();
            (self.engine.api.gr_visual_updates_off)();
            (self.engine.api.gr_all_notes_off)();
            (self.engine.api.gr_mute_sound)();
            (self.engine.api.gr_set_monotimbral)();
            for i in 0..32 {
                (self.engine.api.gr_set_preset)(i as i32);
                let state = self.base_snapshot();
                self.states[i] = state;
                self.view.patch(i);
                self.documents[i].update(&state);
            }
        }
        self.performance = perf;
        self.restore_multi();
        unsafe {
            (self.engine.api.gr_visual_updates_on)();
            (self.engine.api.gr_unmute_sound)();
        }
        Ok(())
    }
    fn restore_multi(&mut self) {
        let multis = self.performance.multis;
        let current = self.performance.current;
        self.engine.edit_global(|p| {
            p.multi_presets = multis;
            p.current_multi_preset = current as i32;
        });
        unsafe {
            (self.engine.api.gr_multitimbral_ipc2engine)();
            // The walk leaves focus on the last part on (each enable rewrites
            // IPC focus); restore the saved focus, as Device::multi does.
            (self.engine.api.synth_focus_part)(multis[current].stencilnr_in_focus);
        }
    }
    pub fn auxiliary_active(&self) -> bool {
        self.engine.aux_active()
    }
    pub fn matrix_mode(&self) -> bool {
        self.engine.panel_mode()
    }
    fn write_patch_dir(&mut self, directory: &Path, slot: usize) -> Result<()> {
        write_patch_files(directory, &self.documents[slot], |sample_path| {
            let c = Engine::string(sample_path)?;
            let ret = unsafe {
                if (self.engine.api.gr_get_samplelength)(slot as i32) > 0 {
                    (self.engine.api.gr_save_sample)(c.as_ptr(), slot as i32)
                } else {
                    (self.engine.api.gr_save_empty_sample)(c.as_ptr())
                }
            };
            if ret != 0 {
                return Err(format!("Could not save {}", sample_path.display()));
            }
            Ok(())
        })
    }
    pub fn save_patch(&mut self) -> Result<()> {
        self.editable()?;
        self.record(false)?;
        self.capture()?;
        let slot = self.slot();
        if self.performance_source != self.performance_paths[self.performance_slot] {
            return Err(
                "Save this imported performance to a user slot before saving a patch".into(),
            );
        }
        let dest = self.performance_paths[self.performance_slot].join(format!("{slot:03}"));
        let stage = staging(&dest)?;
        let result =
            preserve_extras(&dest, &stage, true).and_then(|_| self.write_patch_dir(&stage, slot));
        if let Err(e) = result {
            let _ = fs::remove_dir_all(&stage);
            return Err(e);
        }
        replace_directory(&stage, &dest)?;
        self.dirty[slot] = false;
        self.view.patch(slot);
        self.suspend_macros();
        unsafe {
            (self.engine.api.gr_backup_patch)(slot as i32);
            self.macro_backups[slot] = self.macros[slot].clone();
            (self.engine.api.gr_clear_sample_dirty)();
        }
        self.tick_macros(true)?;
        Ok(())
    }
    pub fn save_performance(&mut self, index: usize) -> Result<()> {
        let dest = self
            .performance_paths
            .get(index)
            .ok_or("Invalid performance slot")?
            .clone();
        self.capture_all()?;
        save_performance_directory(&dest, &self.performance.clone(), |directory, i| {
            self.write_patch_dir(directory, i)
        })?;
        self.performance_slot = index;
        self.performance_source = dest;
        self.dirty = [false; 32];
        self.saved_shared = self.shared.encode();
        self.view.all_patches();
        self.system.put("current_performance", index);
        self.view.system = self.view.system.wrapping_add(1);
        self.system.save(&self.layout.system_settings(), "system")
    }
    /// Write the focused preset's sample as a WAV file in `directory`. An
    /// existing file of that name is moved to the folder's trash only when
    /// `replace` is set (the operator confirmed it).
    pub fn save_sample_to(&mut self, directory: &Path, name: &str, replace: bool) -> Result<()> {
        self.reachable(directory)?;
        self.writable(directory)?;
        self.record(false)?;
        storage::save_sample_with(directory, name, replace, |target| {
            let c = Engine::string(target)?;
            if unsafe { (self.engine.api.gr_save_sample)(c.as_ptr(), self.slot() as i32) } != 0 {
                return Err("Sample save failed".into());
            }
            Ok(())
        })
    }
    /// The file the preset's sample was loaded from, in the performance's
    /// preset folder, when it exists.
    pub fn sample_path(&self, slot: usize) -> Option<PathBuf> {
        let doc = self.documents.get(slot)?;
        let patch =
            storage::first_patch_file(&self.performance_source.join(format!("{slot:03}"))).ok()?;
        resolve_sample(&patch, doc).ok()
    }
    pub fn rename_patch(&mut self, name: &str) -> Result<()> {
        storage::file_name(name)?;
        let mut p = self.base_snapshot();
        storage::set_text(&mut p.name, name)?;
        self.apply(p)
    }
    pub fn copy(&mut self, kind: &str, destination: usize) -> Result<()> {
        // The focused preset as the engine reports it now.
        self.capture()?;
        let source = self.slot();
        self.copy_from(kind, source, destination)
    }
    /// Copy `kind` from preset `source` into `destination`, as stock's
    /// copy and paste between presets does (manual p.49).
    pub fn copy_from(&mut self, kind: &str, source: usize, destination: usize) -> Result<()> {
        self.suspend_macros();
        self.end_comparison();
        self.editable()?;
        if destination >= 32 || source >= 32 {
            return Err("Invalid preset slot".into());
        }
        self.capture()?;
        if destination == source {
            return Ok(());
        }
        let perf = self.performance.clone();
        let sample = if kind == "template_all" {
            self.documents[destination].text("sample").to_string()
        } else {
            self.documents[source].text("sample").to_string()
        };
        let c = std::ffi::CString::new(sample.as_bytes()).map_err(|e| e.to_string())?;
        unsafe {
            for (slot, on) in perf.multis[perf.current]
                .patchnums
                .iter()
                .zip(perf.multis[perf.current].partenables)
            {
                if on != 0 {
                    (self.engine.api.gr_backup_patch)(*slot);
                    self.macro_backups[*slot as usize] = self.macros[*slot as usize].clone();
                }
            }
            // As stock save_perf and load_performance visit presets: the
            // engine's visual feedback is off, so gr_set_monotimbral,
            // gr_set_preset and the multi walk send no MAIN/SET_PRESET
            // (each is gated on visual_feedback_enabled) and the panel is
            // not stepped through other presets. Copy to all ended on Main.
            (self.engine.api.gr_visual_updates_off)();
            (self.engine.api.gr_all_notes_off)();
            (self.engine.api.gr_mute_sound)();
            (self.engine.api.gr_set_monotimbral)();
            (self.engine.api.gr_set_preset)(destination as i32);
            match kind {
                "copy_sample" => {
                    (self.engine.api.gr_copy_sample)(destination as i32, source as i32)
                }
                "template_all" => {
                    (self.engine.api.gr_copy_template)(destination as i32, source as i32)
                }
                _ => (self.engine.api.gr_copy_patch)(destination as i32, source as i32),
            }
            (self.engine.api.gr_set_sample_name)(destination as i32, c.as_ptr());
            (self.engine.api.gr_backup_patch)(destination as i32);
        }
        self.macro_runtime[destination].reset();
        if kind != "copy_sample" {
            self.macros[destination] = self.macros[source].clone();
            self.documents[destination].put(crate::macros::KEY, self.macros[destination].encode());
        }
        self.macro_backups[destination] = self.macros[destination].clone();
        self.states[destination] = self.base_snapshot();
        self.view.patch(destination);
        self.documents[destination].update(&self.states[destination]);
        self.documents[destination].put(
            "samplesize",
            unsafe { (self.engine.api.gr_get_samplelength)(destination as i32) } as f32 / 44100.,
        );
        self.performance = perf;
        self.restore_multi();
        unsafe {
            (self.engine.api.gr_visual_updates_on)();
            (self.engine.api.gr_unmute_sound)();
        }
        self.dirty[destination] = true;
        self.view.patch(destination);
        self.last_slot = usize::MAX;
        Ok(())
    }
    pub fn clear(&mut self, sample_only: bool) -> Result<()> {
        self.suspend_macros();
        self.editable()?;
        self.record(false)?;
        unsafe {
            (self.engine.api.gr_init_current_sample)(1., 1);
        }
        if !sample_only {
            let slot = self.slot();
            self.macros[slot] = Default::default();
            self.documents[slot].put(crate::macros::KEY, self.macros[slot].encode());
            self.apply(Document::defaults("patch").ipc()?)?;
        }
        self.refresh_waveform();
        self.dirty[self.slot()] = true;
        self.view.patch(self.slot());
        Ok(())
    }
    pub fn revert(&mut self) -> Result<()> {
        let slot = self.slot();
        let dir = self.performance_source.join(format!("{slot:03}"));
        self.load_patch(&dir, slot)?;
        self.dirty[slot] = false;
        self.view.patch(slot);
        Ok(())
    }
    pub fn initialize_performance(&mut self) -> Result<()> {
        self.suspend_macros();
        self.end_comparison();
        // Read before the engine is muted, so a failure leaves it as it was.
        let defaults = Document::defaults("patch").ipc()?;
        unsafe {
            // Silent bulk visit, as in copy_from and stock save_perf.
            (self.engine.api.gr_visual_updates_off)();
            (self.engine.api.gr_all_notes_off)();
            (self.engine.api.gr_mute_sound)();
            (self.engine.api.gr_set_monotimbral)();
        }
        for i in 0..32 {
            unsafe {
                (self.engine.api.gr_set_preset)(i);
                (self.engine.api.gr_init_current_sample)(1., 1);
            }
            self.engine.apply_patch(&defaults);
            self.macro_runtime[i as usize].reset();
            self.macros[i as usize] = Default::default();
            self.documents[i as usize].put(crate::macros::KEY, self.macros[i as usize].encode());
            self.states[i as usize] = self.base_snapshot();
            self.view.patch(i as usize);
            self.documents[i as usize].update(&self.states[i as usize]);
            self.documents[i as usize].put("samplesize", 1.);
            unsafe {
                (self.engine.api.gr_duplicate_sample)();
                (self.engine.api.gr_backup_patch)(i);
                self.macro_backups[i as usize] = self.macros[i as usize].clone();
            }
        }
        self.performance = Performance::default();
        self.restore_multi();
        unsafe {
            (self.engine.api.gr_visual_updates_on)();
            (self.engine.api.gr_unmute_sound)();
        }
        self.dirty = [true; 32];
        self.view.all_patches();
        self.last_slot = usize::MAX;
        Ok(())
    }
    fn reachable(&self, path: &Path) -> Result<()> {
        let actual = path.canonicalize().map_err(|e| e.to_string())?;
        let root = self
            .layout
            .root()
            .canonicalize()
            .map_err(|e| e.to_string())?;
        let usb = self.location(1).ok().and_then(|p| p.canonicalize().ok());
        if !actual.starts_with(root) && !usb.is_some_and(|p| actual.starts_with(p)) {
            return Err("Choose a folder on Internal, Factory or the mounted USB drive".into());
        }
        Ok(())
    }
    pub fn start_listing(&self, path: PathBuf) -> listing::ListingJob {
        let mut roots = vec![self.layout.root().to_path_buf()];
        if let Ok(usb) = self.location(1) {
            roots.push(usb);
        }
        listing::ListingJob::start(path, roots)
    }
    /// Adopt a completed, location-checked read on the UI thread.
    pub fn accept_listing(&mut self, path: PathBuf, names: Vec<String>) {
        self.directory = path;
        self.files = names;
        self.view.files = self.view.files.wrapping_add(1);
        self.stop_preview();
    }
    pub fn change_directory(&mut self, path: PathBuf) -> Result<()> {
        self.reachable(&path)?;
        let files = list_files(&path)?;
        self.directory = path;
        self.files = files;
        self.view.files = self.view.files.wrapping_add(1);
        self.stop_preview();
        Ok(())
    }
    pub fn location(&self, index: usize) -> Result<PathBuf> {
        match index {
            0 => Ok(self.layout.internal()),
            2 => Ok(self.layout.factory()),
            1 => {
                let mounts = fs::read_to_string("/proc/mounts").map_err(|e| e.to_string())?;
                mounts
                    .lines()
                    .filter_map(|l| l.split_whitespace().nth(1))
                    .find(|p| p.starts_with("/media/") && *p != "/media/internal")
                    .map(PathBuf::from)
                    .ok_or_else(|| "No mounted USB drive".into())
            }
            _ => Err("Unknown location".into()),
        }
    }
    /// Rename a file or folder in place.
    pub fn rename_path(&mut self, source: &Path, name: &str) -> Result<()> {
        let folder = source.parent().ok_or("Invalid file")?;
        self.reachable(folder)?;
        self.writable(folder)?;
        storage::file_name(name)?;
        let dest = folder.join(name);
        if dest.exists() {
            return Err("Name already exists".into());
        }
        fs::rename(source, dest).map_err(|e| e.to_string())
    }
    pub fn mkdir(&mut self, name: &str) -> Result<()> {
        self.writable_directory()?;
        storage::file_name(name)?;
        fs::create_dir(self.directory.join(name)).map_err(|e| e.to_string())
    }
    /// Move a file or folder into its folder's recoverable trash.
    pub fn trash_path(&mut self, path: &Path) -> Result<()> {
        let folder = path.parent().ok_or("Invalid file")?;
        self.reachable(folder)?;
        self.writable(folder)?;
        storage::trash_path(path)
    }
    fn writable_directory(&self) -> Result<()> {
        self.writable(&self.directory)
    }
    fn writable(&self, directory: &Path) -> Result<()> {
        let current = directory.canonicalize().map_err(|e| e.to_string())?;
        let factory = self
            .layout
            .factory()
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if current.starts_with(factory) {
            return Err("Factory files are read-only. Choose a user or USB folder.".into());
        }
        Ok(())
    }
    /// Rename the saved performance in a user slot on disk; the working
    /// performance is unchanged.
    pub fn rename_slot(&mut self, index: usize, name: &str) -> Result<()> {
        let file = self
            .performance_paths
            .get(index)
            .ok_or("Invalid performance slot")?
            .join("performance.grm");
        let name = name.trim();
        if name.is_empty() || name.contains(['\n', '\r']) {
            return Err("Invalid performance name".into());
        }
        let mut doc = Document::read(&file, "performance")?;
        doc.put("name", name);
        doc.save(&file, "performance")
    }
    /// Write an initialized performance (32 empty presets) into a user slot
    /// on disk, replacing what it held; the working performance is unchanged.
    pub fn initialize_slot(&mut self, index: usize) -> Result<()> {
        let dest = self
            .performance_paths
            .get(index)
            .ok_or("Invalid performance slot")?
            .clone();
        let stage = staging(&dest)?;
        let result: Result<()> = (|| {
            preserve_extras(&dest, &stage, false)?;
            let mut doc = Document::defaults("patch");
            doc.put("sample", "empty.wav");
            doc.put("sample_dirty", "False");
            let name = match doc.text("name") {
                "" => "empty".to_string(),
                name => name.to_string(),
            };
            storage::file_name(&name)?;
            for i in 0..32 {
                let directory = stage.join(format!("{i:03}"));
                fs::create_dir(&directory).map_err(|e| e.to_string())?;
                let sample = directory.join("empty.wav");
                let c = Engine::string(&sample)?;
                if unsafe { (self.engine.api.gr_save_empty_sample)(c.as_ptr()) } != 0 {
                    return Err(format!("Could not save {}", sample.display()));
                }
                fs::File::open(&sample)
                    .and_then(|f| f.sync_all())
                    .map_err(|e| e.to_string())?;
                doc.save(&directory.join(format!("{name}.grp")), "gr-1 patch")?;
            }
            Performance::default()
                .document()
                .save(&stage.join("performance.grm"), "performance")
        })();
        if let Err(e) = result {
            let _ = fs::remove_dir_all(&stage);
            return Err(e);
        }
        replace_directory(&stage, &dest)
    }
    /// Plan pasting the clipboard into the Files directory, a slice per frame.
    pub fn start_paste(&self) -> Result<copy::CopyJob> {
        self.reachable(&self.directory)?;
        self.writable_directory()?;
        copy::CopyJob::new(&self.clipboard, &self.directory)
    }
    /// Free bytes on the filesystem holding the Files directory.
    pub fn free_bytes(&self) -> Result<u64> {
        let path = std::ffi::CString::new(self.directory.as_os_str().as_encoded_bytes())
            .map_err(|e| e.to_string())?;
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(stat.f_bavail as u64 * stat.f_frsize as u64)
    }
    pub fn unmount(&mut self) -> Result<()> {
        let target = self.location(1)?;
        self.stop_preview();
        command("umount", &[target.to_str().ok_or("Invalid USB path")?])
    }
    pub fn reset_settings(&mut self) -> Result<()> {
        self.system = Document::defaults("system");
        self.view.system = self.view.system.wrapping_add(1);
        self.send_settings()?;
        self.system.save(&self.layout.system_settings(), "system")
    }
    pub fn shutdown(&mut self) -> Result<()> {
        unsafe {
            (self.engine.api.gr_mute_sound)();
        }
        command("systemctl", &["poweroff"])
    }
    /// The update files at the root of every mounted USB stick, sorted.
    pub fn update_files(&self) -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = (0..4)
            .filter_map(|n| fs::read_dir(format!("/media/usb/.usb{n}")).ok())
            .flatten()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("gr1_firmware_") && n.ends_with(".tgz"))
            })
            .collect();
        found.sort();
        found
    }
    /// The installed Phoenix build, from the runtime's SOURCE_REVISION.
    pub fn installed_revision(&self) -> Option<String> {
        let exe = std::env::current_exe().ok()?;
        let text = fs::read_to_string(exe.with_file_name("SOURCE_REVISION")).ok()?;
        let rev: String = text.trim().chars().take(7).collect();
        (rev.len() == 7).then_some(rev)
    }
    /// Install an update file as the official updater does; restart after.
    pub fn install_update(&mut self, file: &Path) -> Result<()> {
        unsafe {
            (self.engine.api.gr_mute_sound)();
        }
        command("mount", &["-o", "rw,remount,noatime", "/"])?;
        command("mount", &["-o", "rw,remount,noatime", "/boot"])?;
        firmware::install(file, &firmware::Paths::device())
    }
    pub fn restart(&mut self) -> Result<()> {
        unsafe {
            (self.engine.api.gr_mute_sound)();
        }
        command("systemctl", &["reboot"])
    }
    fn samba(&mut self, on: bool) -> Result<()> {
        if on {
            command("mount", &["-o", "rw,remount,noatime", "/"])?;
        }
        command(
            "systemctl",
            &[
                if on { "start" } else { "stop" },
                "smbd.service",
                "nmbd.service",
            ],
        )
    }
}
/// Read system settings as stock's load_system_settings does: an unreadable
/// file keeps the defaults, and an unreadable value its default.
pub fn read_system(path: &Path) -> (Document, Vec<String>) {
    let defaults = Document::defaults("system");
    let mut system = defaults.clone();
    let mut notices = vec![];
    if path.exists() {
        match Document::read(path, "system") {
            Ok(file) => system.merge(file),
            Err(_) if storage::is_blank(path) => {
                notices.push("system_settings.ini is empty; defaults".into())
            }
            Err(e) => notices.push(format!("System settings: {e}; defaults")),
        }
    }
    notices.extend(system.repair_numbers(&defaults, "System"));
    (system, notices)
}
/// A performance as stock-like loading reads it from disk.
pub struct LoadedPerformance {
    pub performance: Performance,
    pub docs: Vec<Document>,
    /// The sample each preset loads; `None` loads the engine's empty sample.
    pub samples: Vec<Option<PathBuf>>,
    /// What was replaced, one line each; nothing on disk is changed.
    pub notices: Vec<String>,
}
/// Read a performance as stock 3.4.4's load_performance does: an unreadable
/// performance.grm loads the default performance, an unreadable or missing
/// patch the default patch, the first of several patch files is used, and a
/// missing sample is replaced by the folder's first WAV, else silence.
pub fn read_performance(path: &Path) -> LoadedPerformance {
    let (file, folder) = if path.is_file() {
        let folder = path.parent().unwrap_or(Path::new("."));
        (path.to_path_buf(), folder.to_path_buf())
    } else {
        (path.join("performance.grm"), path.to_path_buf())
    };
    let (mut performance, mut notices) = Performance::load(&file);
    let text = performance.document.text(crate::resonator::SHARED_KEY);
    if !text.is_empty() {
        let shared = serde_json::from_str(text)
            .map_err(|e| e.to_string())
            .and_then(|v| crate::resonator::Shared::recall(&v, &crate::macros::Bank::default()));
        if shared.is_err() {
            notices.push("Modules and routing unreadable; defaults".into());
            performance.document.0.remove(crate::resonator::SHARED_KEY);
        }
    }
    let mut docs = vec![];
    let mut samples = vec![];
    for i in 0..32 {
        let dir = folder.join(format!("{i:03}"));
        let (doc, sample, notice) = read_preset(&dir);
        if let Some(notice) = notice {
            notices.push(format!("Preset {}: {notice}", i + 1));
        }
        docs.push(doc);
        samples.push(sample);
    }
    LoadedPerformance {
        performance,
        docs,
        samples,
        notices,
    }
}
const SAMPLE_EXTENSIONS: [&str; 6] = ["wav", "avr", "ogg", "flac", "aiff", "aif"];

/// One explicit `.grp` file as `Load > Patch` reads it: parse `[gr-1 patch]`,
/// repair out-of-range fields in place, and resolve or fall back the sample.
pub(crate) fn read_patch_file(path: &Path) -> Result<(Document, Option<PathBuf>, Option<String>)> {
    let (mut doc, has_sample, mut notes) = Document::load_patch(path)?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let sample = resolve_preset_sample(Some(dir), Some(path), &mut doc, has_sample, &mut notes);
    let notice = (!notes.is_empty()).then(|| notes.join("; "));
    Ok((doc, sample, notice))
}

/// One preset folder as stock's load_patch and find_sample_in_dir read it.
fn read_preset(dir: &Path) -> (Document, Option<PathBuf>, Option<String>) {
    let file_name = |p: &Path| {
        p.file_name()
            .map_or(String::new(), |n| n.to_string_lossy().into())
    };
    let mut notes = vec![];
    let patch = match storage::patch_files(dir) {
        Ok(files) if files.is_empty() => {
            notes.push("no patch file; default patch".to_string());
            None
        }
        Ok(files) => {
            if files.len() > 1 {
                notes.push(format!(
                    "{} patch files; {} used",
                    files.len(),
                    file_name(&files[0])
                ));
            }
            Some(files[0].clone())
        }
        Err(_) => {
            notes.push("no preset folder; default patch".to_string());
            None
        }
    };
    let read = patch
        .as_ref()
        .map(|p| Document::load_patch(p).map_err(|e| e.replace(&format!("{}: ", p.display()), "")));
    let (mut doc, has_sample) = match read {
        Some(Ok((doc, has_sample, patch_notes))) => {
            notes.extend(patch_notes);
            (doc, has_sample)
        }
        Some(Err(e)) => {
            notes.push(match patch.as_deref() {
                Some(p) if storage::is_blank(p) => {
                    format!("{} is empty; default patch", file_name(p))
                }
                _ => format!("{e}; default patch"),
            });
            (Document::defaults("patch"), false)
        }
        None => (Document::defaults("patch"), false),
    };
    let sample = resolve_preset_sample(
        Some(dir),
        patch.as_deref(),
        &mut doc,
        has_sample,
        &mut notes,
    );
    let notice = (!notes.is_empty()).then(|| notes.join("; "));
    (doc, sample, notice)
}

fn resolve_preset_sample(
    dir: Option<&Path>,
    patch: Option<&Path>,
    doc: &mut Document,
    has_sample: bool,
    notes: &mut Vec<String>,
) -> Option<PathBuf> {
    let file_name = |p: &Path| {
        p.file_name()
            .map_or(String::new(), |n| n.to_string_lossy().into())
    };
    let stored = match (patch, has_sample) {
        (Some(p), true) => Some(resolve_sample(p, doc)),
        _ => None,
    };
    match stored {
        Some(Ok(path)) => Some(path),
        stored => {
            let missing = stored.map(|_| doc.text("sample").trim().to_string());
            let found = dir.and_then(first_sample);
            let used = match &found {
                Some(path) => format!("{} used", file_name(path)),
                None => "silent".to_string(),
            };
            notes.push(match missing.filter(|s| !s.is_empty()) {
                Some(name) => format!("{name} is missing; {used}"),
                None => format!("sample {used}"),
            });
            doc.put(
                "sample",
                found.as_deref().map_or("empty.wav".into(), file_name),
            );
            found
        }
    }
}

/// The first visible supported sample file in a folder, by name.
fn first_sample(dir: &Path) -> Option<PathBuf> {
    let mut found: Vec<_> = fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.extension().is_some_and(|e| {
                    SAMPLE_EXTENSIONS
                        .iter()
                        .any(|ext| e.eq_ignore_ascii_case(ext))
                })
                && !p.file_name().unwrap().to_string_lossy().starts_with('.')
        })
        .collect();
    found.sort();
    found.into_iter().next()
}
fn resolve_sample(patch: &Path, doc: &Document) -> Result<PathBuf> {
    let sample = Path::new(doc.text("sample"));
    let path = if sample.is_absolute() {
        sample.into()
    } else {
        patch.parent().unwrap().join(sample)
    };
    if !path.is_file() {
        return Err(format!("Missing sample {}", path.display()));
    }
    Ok(path)
}
fn list_files(path: &Path) -> Result<Vec<String>> {
    let mut files = vec![];
    for e in fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))? {
        let e = e.map_err(|e| e.to_string())?;
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        files.push(if e.path().is_dir() {
            format!("{name}/")
        } else {
            name
        });
    }
    files.sort_by_key(|s| (!s.ends_with('/'), s.to_lowercase()));
    Ok(files)
}
// Patch naming, sample synchronization and Document IO have one owner. Tests
// substitute only the final native sample writer.
fn write_patch_files(
    directory: &Path,
    original: &Document,
    write_sample: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let mut doc = original.clone();
    let mut sample = doc.text("sample").to_string();
    if sample.is_empty() {
        sample = "empty.wav".into();
    }
    storage::file_name(&sample)?;
    let sample_path = directory.join(&sample);
    write_sample(&sample_path)?;
    fs::File::open(&sample_path)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())?;
    doc.put("sample", sample);
    doc.put("sample_dirty", "False");
    let name = if doc.text("name").is_empty() {
        "empty"
    } else {
        doc.text("name")
    };
    storage::file_name(name)?;
    doc.save(&directory.join(format!("{name}.grp")), "gr-1 patch")
}
// Native capture precedes this transaction. The same disk writer is exercised
// without loading the proprietary engine by the complete-folder fixture.
fn save_performance_directory(
    dest: &Path,
    performance: &Performance,
    mut write_patch: impl FnMut(&Path, usize) -> Result<()>,
) -> Result<()> {
    let stage = staging(dest)?;
    let result: Result<()> = (|| {
        preserve_extras(dest, &stage, false)?;
        for i in 0..32 {
            let directory = stage.join(format!("{i:03}"));
            fs::create_dir(&directory).map_err(|e| e.to_string())?;
            preserve_extras(&dest.join(format!("{i:03}")), &directory, true)?;
            write_patch(&directory, i)?;
        }
        performance
            .document()
            .save(&stage.join("performance.grm"), "performance")
    })();
    if let Err(e) = result {
        let _ = fs::remove_dir_all(&stage);
        return Err(e);
    }
    replace_directory(&stage, dest)?;
    Ok(())
}
fn staging(target: &Path) -> Result<PathBuf> {
    let path = target.with_file_name(format!(
        ".{}.gr1-ui-stage",
        target.file_name().unwrap().to_string_lossy()
    ));
    fs::create_dir(&path).map_err(|e| format!("Cannot stage save at {}: {e}", path.display()))?;
    Ok(path)
}
// Preserve files that the synthesizer does not own when replacing a slot.
fn preserve_extras(source: &Path, target: &Path, patch: bool) -> Result<()> {
    if !source.exists() {
        return Ok(());
    }
    let old_sample = if patch {
        storage::first_patch_file(source)
            .and_then(|p| Document::load_patch(&p))
            .ok()
            .map(|(d, _, _)| d.text("sample").to_string())
    } else {
        None
    };
    for e in fs::read_dir(source).map_err(|e| e.to_string())? {
        let e = e.map_err(|e| e.to_string())?;
        let name = e.file_name();
        let name = name.to_string_lossy();
        let owned = if patch {
            name.ends_with(".grp") || old_sample.as_deref() == Some(name.as_ref())
        } else {
            name == "performance.grm"
                || (name.len() == 3 && name.parse::<usize>().is_ok_and(|i| i < 32))
        };
        if !owned {
            copy_tree(&e.path(), &target.join(name.as_ref()))?;
        }
    }
    Ok(())
}
fn replace_directory(stage: &Path, target: &Path) -> Result<()> {
    let backup = target.with_file_name(format!(
        ".{}.gr1-ui-previous",
        target.file_name().unwrap().to_string_lossy()
    ));
    if backup.exists() {
        fs::remove_dir_all(&backup).map_err(|e| e.to_string())?;
    }
    let existed = target.exists();
    if existed {
        fs::rename(target, &backup).map_err(|e| e.to_string())?;
    }
    if let Err(e) = fs::rename(stage, target) {
        if existed {
            let _ = fs::rename(&backup, target);
        }
        return Err(e.to_string());
    }
    fs::File::open(target.parent().unwrap())
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}
fn copy_tree(source: &Path, target: &Path) -> Result<()> {
    if source
        .symlink_metadata()
        .map_err(|e| e.to_string())?
        .file_type()
        .is_symlink()
    {
        return Err("Copy the original file instead of a symbolic link".into());
    }
    if source.is_dir() {
        let source = source.canonicalize().map_err(|e| e.to_string())?;
        let parent = target
            .parent()
            .unwrap()
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if parent.starts_with(&source) {
            return Err("Cannot copy a folder into itself".into());
        }
        fs::create_dir(target).map_err(|e| e.to_string())?;
        for e in fs::read_dir(source).map_err(|e| e.to_string())? {
            let e = e.map_err(|e| e.to_string())?;
            copy_tree(&e.path(), &target.join(e.file_name()))?;
        }
    } else {
        fs::copy(source, target).map_err(|e| e.to_string())?;
    }
    Ok(())
}
fn command(name: &str, args: &[&str]) -> Result<()> {
    let result = Command::new(name)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if result.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{name}: {}",
            String::from_utf8_lossy(&result.stderr)
        ))
    }
}
