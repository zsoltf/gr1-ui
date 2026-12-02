//! Pinned message-level MIDI bridge; no byte parser, extra device or thread.
use super::storage::Result;
use std::sync::OnceLock;
type Handler = unsafe extern "C" fn(*mut u8, i32, i32, i32, i32);
struct Hooks {
    input: crate::midi::Input,
    original: Handler,
    usb: usize,
    din: usize,
}
static HOOKS: OnceLock<Hooks> = OnceLock::new();
unsafe extern "C" fn handle(object: *mut u8, cc: i32, value: i32, bits: i32, mask: i32) {
    if let Some(h) = HOOKS.get() {
        if (object as usize == h.usb || object as usize == h.din)
            && bits == 7
            && mask == 127
            && (0..128).contains(&cc)
            && (0..128).contains(&value)
        {
            let channel = object.add(0x15c).read_volatile();
            if h.input.capture(channel, cc as u8, value as u8) {
                return;
            }
        }
        (h.original)(object, cc, value, bits, mask);
    }
}
pub(super) struct Prepared {
    hooks: Hooks,
    slot: *mut Handler,
}
pub(super) unsafe fn prepare(lib: &libloading::Library) -> Result<Prepared> {
    let original: Handler = *lib
        .get(b"_ZN4Midi16handle_valued_ccEiiii\0")
        .map_err(|e| e.to_string())?;
    let base = (original as usize)
        .checked_sub(0x2a5b8)
        .ok_or("Invalid MIDI handler base")?;
    let usb = *lib
        .get::<*mut u8>(b"usbmidi\0")
        .map_err(|e| e.to_string())? as usize;
    let din = *lib
        .get::<*mut u8>(b"din_midi\0")
        .map_err(|e| e.to_string())? as usize;
    let slot = (base + 0x1b620c) as *mut Handler;
    if usb != base + 0x1b7140
        || din != base + 0x40e1298
        || slot.read() as usize != original as usize
        || HOOKS.get().is_some()
    {
        return Err("MIDI dispatch differs from pinned 3.4.4".into());
    }
    Ok(Prepared {
        hooks: Hooks {
            input: Default::default(),
            original,
            usb,
            din,
        },
        slot,
    })
}
impl Prepared {
    pub(super) unsafe fn install(self) -> Result<&'static crate::midi::Input> {
        HOOKS
            .set(self.hooks)
            .map_err(|_| "MIDI bridge already installed")?;
        self.slot.write(handle);
        Ok(&HOOKS.get().unwrap().input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering::*};
    static FORWARDED: AtomicUsize = AtomicUsize::new(0);
    static LAST: [AtomicI32; 4] = [const { AtomicI32::new(0) }; 4];
    unsafe extern "C" fn original(_: *mut u8, cc: i32, value: i32, bits: i32, mask: i32) {
        for (a, v) in LAST.iter().zip([cc, value, bits, mask]) {
            a.store(v, Relaxed);
        }
        FORWARDED.fetch_add(1, Relaxed);
    }
    #[test]
    fn c_abi_consumes_mapped_cc_and_forwards_nrpn_unknown_objects_and_special_cc() {
        let mut object = [0u8; 416];
        object[0x15c] = 2;
        let ptr = object.as_mut_ptr();
        let mut slot: Handler = original;
        let input = unsafe {
            Prepared {
                hooks: Hooks {
                    input: Default::default(),
                    original,
                    usb: ptr as usize,
                    din: 1,
                },
                slot: &mut slot,
            }
            .install()
            .unwrap()
        };
        input.configure(&[crate::midi::Binding {
            channel: 2,
            cc: 20,
            target: 6,
        }]);
        unsafe {
            slot(ptr, 20, 127, 7, 127);
            slot(ptr, 20, 8192, 14, 16383);
            assert_eq!(
                LAST.each_ref().map(|a| a.load(Relaxed)),
                [20, 8192, 14, 16383]
            );
            slot(ptr, 74, 100, 7, 127);
            slot(std::ptr::null_mut(), 20, 127, 7, 127);
        }
        assert_eq!(FORWARDED.load(Relaxed), 3);
        assert_eq!(input.take(6), Some(127));
    }
}
