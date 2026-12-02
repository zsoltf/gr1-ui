//! Three pinned, writable PLT slots. The library still owns UART and dispatch;
//! wrappers capture game controls and assignment/pickup, otherwise forwarding.
use super::{abi::Ipc, storage::Result};
use crate::panel::Input;
use std::sync::{
    atomic::{AtomicBool, Ordering::*},
    OnceLock,
};
type Actuate = unsafe extern "C" fn(i32, i32);
type Map = unsafe extern "C" fn(i32) -> i32;
static HOOKS: OnceLock<Hooks> = OnceLock::new();
struct Hooks {
    input: Input,
    pot: Actuate,
    button: Actuate,
    map: Map,
    shift: usize,
    encoder: Actuate,
    enc_value: usize,
    ipc: usize,
    encoder_seen: AtomicBool,
}

unsafe extern "C" fn pot(id: i32, raw: i32) {
    if let Some(h) = HOOKS.get() {
        let virtual_pot = if h.input.needs_map(id) {
            (h.map)(id)
        } else {
            id
        };
        let virtual_pot = h.input.assignment_pot(id, virtual_pot);
        if let Some(raw) = h.input.pot(id, virtual_pot, raw) {
            (h.pot)(id, raw);
        }
    }
}
// The original encoder edits remembered controls/focus before emitting GUI
// notifications. Establish the retained MCU count before the very first call:
// a fresh engine's zero reference must never fine-edit sound or focus a part.
// NES and Main quick focus also use the original handler's zero-delta path;
// their subsequent movement travels separately. `enc_value` is the handler's
// own previous count (see `prepare`); writing anything else leaves the
// engine's delta intact, so four parts change focus under Main's bottom bar.
unsafe extern "C" fn encoder(id: i32, raw: i32) {
    if let Some(h) = HOOKS.get() {
        let seen = h.encoder_seen.swap(true, Relaxed);
        let game = h.input.game.active.load(Acquire);
        let status = h.input.status_focus.load(Acquire);
        if !seen || game || status {
            let previous = (h.enc_value as *const i32).read_volatile() as i16;
            (h.enc_value as *mut i32).write_volatile(raw);
            let ipc = (h.ipc as *const *const Ipc).read_volatile();
            let invert =
                !ipc.is_null() && std::ptr::addr_of!((*ipc).encoder_invert).read_volatile() != 0;
            if seen {
                let delta = (raw as i16).wrapping_sub(previous) as i32;
                let target = if game {
                    &h.input.game.encoder
                } else {
                    &h.input.status_encoder
                };
                target.fetch_add(if invert { -delta } else { delta }, Release);
            }
        }
        (h.encoder)(id, raw);
    }
}
unsafe extern "C" fn button(id: i32, value: i32) {
    if let Some(h) = HOOKS.get() {
        let shift = (h.shift as *const u8).read_volatile() != 0;
        let consumed = h.input.button(id, value != 0, shift);
        if let Some(tap) = h.input.take_tap() {
            (h.button)(tap, 1);
            (h.button)(tap, 0);
        }
        if !consumed {
            (h.button)(id, value);
        }
    }
}
/// Resolve and validate before any engine initialization. ELF evidence and
/// caller/slot assertions: docs/performance-macros.md. No code bytes are patched.
pub(super) unsafe fn prepare(lib: &libloading::Library) -> Result<Prepared> {
    let original_pot: Actuate = *lib.get(b"phui_actuate_pot\0").map_err(|e| e.to_string())?;
    let original_button: Actuate = *lib
        .get(b"phui_actuate_button\0")
        .map_err(|e| e.to_string())?;
    let map: Map = *lib.get(b"map_virtual_pots\0").map_err(|e| e.to_string())?;
    let shift = *lib
        .get::<*const u8>(b"shift_enabled\0")
        .map_err(|e| e.to_string())? as usize;
    let original_encoder: Actuate = *lib.get(b"phui_actuate_enc\0").map_err(|e| e.to_string())?;
    let ipc = *lib
        .get::<*mut *mut Ipc>(b"ipc\0")
        .map_err(|e| e.to_string())? as usize;
    let base = (original_pot as usize)
        .checked_sub(0x23b88)
        .ok_or("Invalid panel handler base")?;
    if original_button as usize != base + 0x289e4
        || map as usize != base + 0x22e58
        || shift != base + 0x1b6b21
        || original_encoder as usize != base + 0x26f38
    {
        return Err("Panel handler addresses differ from pinned 3.4.4".into());
    }
    // phui_actuate_enc measures each turn against its own previous count in
    // .bss, not the exported enc_val: `ldr r1, [pc, #0xd04]` and
    // `ldrsh r1, [pc, r1]` read it, `ldr r0, [pc, #0x170]` and
    // `str r9, [pc, r0]` store the new raw count; both resolve to 0x40e1a94.
    let code = |offset: usize| ((base + offset) as *const u32).read();
    if code(0x26f58) != 0xe59f_1d04
        || code(0x26f68) != 0xe19f_10f1
        || code(0x27c64) != 0x040b_ab24
        || code(0x27c30) != 0xe59f_0170
        || code(0x27c34) != 0xe78f_9000
        || code(0x27da8) != 0x040b_9e58
    {
        return Err("Encoder count reference differs from pinned 3.4.4".into());
    }
    let enc_value = base + 0x40e_1a94;
    let pot_slot = (base + 0x1b6480) as *mut Actuate;
    let button_slot = (base + 0x1b62b0) as *mut Actuate;
    let encoder_slot = (base + 0x1b6874) as *mut Actuate;
    // RTLD_NOW resolved these R_ARM_JUMP_SLOT entries. The pinned library has
    // no RELRO segment and all slots are in its writable PT_LOAD.
    if pot_slot.read() as usize != original_pot as usize
        || button_slot.read() as usize != original_button as usize
        || encoder_slot.read() as usize != original_encoder as usize
    {
        return Err("Panel dispatch slots are not the pinned original handlers".into());
    }
    if HOOKS.get().is_some() {
        return Err("Panel input bridge is already installed".into());
    }
    Ok(Prepared {
        hooks: Hooks {
            input: Input::default(),
            pot: original_pot,
            button: original_button,
            map,
            shift,
            encoder: original_encoder,
            enc_value,
            ipc,
            encoder_seen: AtomicBool::new(false),
        },
        pot_slot,
        button_slot,
        encoder_slot,
    })
}
pub(super) struct Prepared {
    hooks: Hooks,
    pot_slot: *mut Actuate,
    button_slot: *mut Actuate,
    encoder_slot: *mut Actuate,
}
impl Prepared {
    /// Library lifetime must already be retained; native synthesis has not started.
    pub(super) unsafe fn install(self) -> Result<&'static Input> {
        let Self {
            hooks,
            pot_slot,
            button_slot,
            encoder_slot,
        } = self;
        HOOKS
            .set(hooks)
            .map_err(|_| "Panel input bridge is already installed")?;
        pot_slot.write(pot);
        button_slot.write(button);
        encoder_slot.write(encoder);
        Ok(&HOOKS.get().unwrap().input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI32, AtomicUsize};
    static BASE: AtomicI32 = AtomicI32::new(0);
    static BUTTONS: AtomicI32 = AtomicI32::new(0);
    static ENC_ADDRESS: AtomicUsize = AtomicUsize::new(0);
    static IPC_ADDRESS: AtomicUsize = AtomicUsize::new(0);
    static ENC_DELTA: AtomicI32 = AtomicI32::new(0);
    static PARTS: AtomicI32 = AtomicI32::new(1);
    static FOCUS: AtomicI32 = AtomicI32::new(0);
    unsafe extern "C" fn original_encoder(_: i32, raw: i32) {
        let reference = ENC_ADDRESS.load(Relaxed) as *mut i32;
        let ipc = IPC_ADDRESS.load(Relaxed) as *const Ipc;
        let delta = (raw as i16).wrapping_sub(reference.read() as i16) as i32;
        let delta = if (*ipc).encoder_invert != 0 {
            -delta
        } else {
            delta
        };
        ENC_DELTA.store(delta, Relaxed);
        if PARTS.load(Relaxed) == 1 {
            BASE.fetch_add(delta, Relaxed);
        } else {
            FOCUS.fetch_add(delta, Relaxed);
        }
        reference.write(raw);
    }
    unsafe extern "C" fn original_pot(_: i32, raw: i32) {
        BASE.store(raw, Relaxed);
    }
    unsafe extern "C" fn original_button(_: i32, _: i32) {
        BUTTONS.fetch_add(1, Relaxed);
    }
    unsafe extern "C" fn map(id: i32) -> i32 {
        id
    }
    #[test]
    fn redirected_c_abi_slots_capture_mapping_and_pickup_then_forward_to_originals() {
        // Writable function-pointer slots stand in for the pinned ELF's GOT.
        // No proprietary library is loaded by this composition check.
        let mut pot_slot: Actuate = original_pot;
        let mut button_slot: Actuate = original_button;
        let shift = Box::into_raw(Box::new(0u8));
        let mut encoder_slot: Actuate = original_encoder;
        let reference = Box::into_raw(Box::new(0i32));
        let ipc = Box::into_raw(Box::new(Ipc::default()));
        let ipc_slot = Box::into_raw(Box::new(ipc));
        ENC_ADDRESS.store(reference as usize, Relaxed);
        IPC_ADDRESS.store(ipc as usize, Relaxed);
        let input = unsafe {
            Prepared {
                hooks: Hooks {
                    input: Input::default(),
                    pot: original_pot,
                    button: original_button,
                    map,
                    shift: shift as usize,
                    encoder: original_encoder,
                    enc_value: reference as usize,
                    ipc: ipc_slot as usize,
                    encoder_seen: AtomicBool::new(false),
                },
                pot_slot: &mut pot_slot,
                button_slot: &mut button_slot,
                encoder_slot: &mut encoder_slot,
            }
            .install()
            .unwrap()
        };
        input.arm(9);
        input.goal(2, 400);
        unsafe {
            pot_slot(8, 400);
            assert_eq!(BASE.load(Relaxed), 400);
            button_slot(9, 1);
            pot_slot(8, 700);
            button_slot(9, 1);
            assert_eq!(BASE.load(Relaxed), 400);
            assert_eq!(BUTTONS.load(Relaxed), 0);
            pot_slot(8, 600);
            assert_eq!(BASE.load(Relaxed), 400);
            pot_slot(8, 399);
            assert_eq!(BASE.load(Relaxed), 400);
            pot_slot(8, 398);
            assert_eq!(BASE.load(Relaxed), 398);
            *shift = 1;
            button_slot(9, 1);
            button_slot(9, 1);
            assert_eq!(BUTTONS.load(Relaxed), 2, "Shift+Patch stays native");
            *shift = 0;
            input.arm_lfos(7);
            button_slot(21, 1);
            assert_eq!(BUTTONS.load(Relaxed), 2, "DEST is deferred on down");
            button_slot(21, 0);
            assert_eq!(BUTTONS.load(Relaxed), 4, "tap replays native down and up");
            button_slot(22, 1);
            pot_slot(8, 700);
            button_slot(22, 0);
            assert_eq!(BUTTONS.load(Relaxed), 4, "hold never cycles native DEST");
            *shift = 1;
            button_slot(22, 1);
            button_slot(22, 0);
            assert_eq!(BUTTONS.load(Relaxed), 6, "Shift+DEST stays native");
        }
        unsafe {
            // A retained MCU count must not reach the original Main fine-edit
            // or multi-part focus logic before its reference is established.
            for (parts, initial, inverted) in [(1, 700, 0), (4, -76, 1)] {
                HOOKS.get().unwrap().encoder_seen.store(false, Relaxed);
                reference.write(0);
                PARTS.store(parts, Relaxed);
                (*ipc).encoder_invert = inverted;
                let base = BASE.load(Relaxed);
                let focus = FOCUS.load(Relaxed);
                encoder_slot(0, initial);
                assert_eq!(ENC_DELTA.load(Relaxed), 0);
                assert_eq!(BASE.load(Relaxed), base);
                assert_eq!(FOCUS.load(Relaxed), focus);
                encoder_slot(0, initial + 1);
                assert_eq!(ENC_DELTA.load(Relaxed), if inverted == 0 { 1 } else { -1 });
            }
            HOOKS.get().unwrap().encoder_seen.store(false, Relaxed);
            reference.write(0);
            PARTS.store(1, Relaxed);
            FOCUS.store(0, Relaxed);
            (*ipc).encoder_invert = 0;
            input.game.active.store(true, Release);
            let base = BASE.load(Relaxed);
            let mut stream = crate::device::native::PanelStream::default();
            encoder_slot(0, 700); // First-ever MCU count is a reference only.
            stream.push(&[5, ENC_DELTA.load(Relaxed) as u8]);
            assert!(stream.drain().is_empty());
            assert_eq!(input.game.encoder.swap(0, AcqRel), 0);
            assert_eq!(ENC_DELTA.load(Relaxed), 0);
            encoder_slot(0, 701);
            assert_eq!(input.game.encoder.swap(0, AcqRel), 1);
            assert_eq!(BASE.load(Relaxed), base);
            (*ipc).encoder_invert = 1;
            PARTS.store(4, Relaxed);
            encoder_slot(0, 702);
            assert_eq!(input.game.encoder.swap(0, AcqRel), -1);
            assert_eq!(ENC_DELTA.load(Relaxed), 0);
            assert_eq!(FOCUS.load(Relaxed), 0);
            input.game.active.store(false, Release);
            encoder_slot(0, 703);
            assert_eq!(ENC_DELTA.load(Relaxed), -1, "no accumulated game delta");
            assert_eq!(FOCUS.load(Relaxed), -1);
            stream.push(&[5, ENC_DELTA.load(Relaxed) as u8]);
            assert_eq!(
                stream.drain()[0].value,
                255,
                "first post-game GUI turn is delivered"
            );
            (*ipc).encoder_invert = 0;
            PARTS.store(1, Relaxed);
            encoder_slot(0, 704);
            assert_eq!(BASE.load(Relaxed), base + 1);
            input.status_focus(true);
            let base = BASE.load(Relaxed);
            encoder_slot(0, 705);
            assert_eq!(input.take_status_encoder(), 1);
            assert_eq!(ENC_DELTA.load(Relaxed), 0);
            assert_eq!(
                BASE.load(Relaxed),
                base,
                "quick focus never also fine-adjusts native sound"
            );
            (*ipc).encoder_invert = 1;
            encoder_slot(0, 704);
            assert_eq!(
                input.take_status_encoder(),
                1,
                "native inverted counter direction is retained"
            );
            assert_eq!(ENC_DELTA.load(Relaxed), 0);
            input.status_focus(false);
            encoder_slot(0, 703);
            assert_eq!(
                ENC_DELTA.load(Relaxed),
                1,
                "ordinary native Main encoder resumes without accumulated jump"
            );
            assert_eq!(input.take_status_encoder(), 0);
            let buttons = BUTTONS.load(Relaxed);
            *shift = 1;
            button_slot(23, 1);
            *shift = 0;
            button_slot(11, 0);
            button_slot(23, 0);
            assert_eq!(BUTTONS.load(Relaxed), buttons + 3); // Shift up + one Escape down/up.
            assert_eq!(input.take_tap(), None);
        }
        assert_eq!(
            std::iter::from_fn(|| input.pop())
                .map(|r| r.kind)
                .collect::<Vec<_>>(),
            [1, 2, 3, 1, 3, 1, 2, 3]
        );
        unsafe {
            *shift = 0;
            input.arm_performance(11);
            let buttons = BUTTONS.load(Relaxed);
            button_slot(crate::panel::PERF, 1);
            // The stock MCU emits no Perf release; toggling uses another press.
            button_slot(crate::panel::PERF, 0);
            assert!(input.held(), "a synthetic release cannot close Perf");
            button_slot(crate::panel::PERF, 1);
            assert!(!input.held());
            assert_eq!(
                BUTTONS.load(Relaxed),
                buttons + 2,
                "Perf selects its data type once"
            );
            for id in crate::panel::MACRO_FADERS {
                pot_slot(id, 900);
                assert_eq!(BASE.load(Relaxed), 900);
                button_slot(crate::panel::PERF, 1);
                pot_slot(id, 200);
                assert_eq!(BASE.load(Relaxed), 900, "held fader never reaches stock");
                button_slot(crate::panel::PERF, 1);
                pot_slot(id, 800);
                assert_eq!(BASE.load(Relaxed), 900, "native return waits for pickup");
                pot_slot(id, 900);
                assert_eq!(BASE.load(Relaxed), 900);
                pot_slot(id, 899);
                assert_eq!(BASE.load(Relaxed), 899, "native resumes after pickup");
            }
            assert_eq!(
                BUTTONS.load(Relaxed),
                buttons + 10,
                "each entry selects Perf without navigating"
            );
            *shift = 1;
            button_slot(crate::panel::PERF, 1);
            button_slot(crate::panel::PERF, 0);
            assert_eq!(
                BUTTONS.load(Relaxed),
                buttons + 12,
                "Shift+Perf remains native"
            );
        }
    }
}
