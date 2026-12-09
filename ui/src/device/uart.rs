//! Ready-byte gate for the pinned engine's UART read, with native parsing intact.
use super::storage::Result;
use std::{ffi::c_void, sync::OnceLock};

type Read = unsafe extern "C" fn(i32, *mut c_void, usize) -> isize;
struct Hooks {
    original: Read,
    uart: i32,
    nonblocking: bool,
}
static HOOKS: OnceLock<Hooks> = OnceLock::new();

unsafe extern "C" fn read(fd: i32, buffer: *mut c_void, count: usize) -> isize {
    let h = HOOKS.get().unwrap();
    read_ready(h, fd, buffer, count)
}
unsafe fn read_ready(h: &Hooks, fd: i32, buffer: *mut c_void, count: usize) -> isize {
    if fd != h.uart || count == 0 {
        return (h.original)(fd, buffer, count);
    }
    // Linux5.15 N_TTY flushes queued TTY work before its empty-read
    // O_NONBLOCK check. Leave that work to run independently and let the
    // original MCU parser try again on its next normal synthesis iteration.
    let mut available: libc::c_int = 0;
    if libc::ioctl(fd, libc::FIONREAD, &mut available) != 0 {
        return -1;
    }
    if available <= 0 {
        return if h.nonblocking {
            set_errno(libc::EAGAIN);
            -1
        } else {
            0 // Native raw UART: VMIN=VTIME=0, preserving its empty result.
        };
    }
    (h.original)(fd, buffer, count.min(available as usize))
}

unsafe fn set_errno(value: i32) {
    #[cfg(target_os = "linux")]
    {
        *libc::__errno_location() = value;
    }
    #[cfg(target_os = "macos")]
    {
        *libc::__error() = value;
    }
}

/// Discard stale pre-synthesis UART input on a quiet packet boundary.
///
/// On a warm Pi reboot (`shutdown -r now`), the 12 V ATmega644 panel MCU stays
/// in `pi_up` mode at 115200 baud while the kernel PL011 driver holds
/// `/dev/ttyAMA0` at 9600 baud until `init_mcu_proto` calls
/// `tcsetattr(..., TCSANOW)` (without `TCSAFLUSH`). Wrong-baud bytes queued
/// before `libgr_start_synthesis` would otherwise parse as spurious `POT`
/// packets (such as `[0x01, 0x00, hi >= 4, lo]` zeroing Part 1 Sustain).
pub(super) unsafe fn flush_startup_input(fd: i32, settle_first: bool) -> usize {
    if fd < 0 || libc::isatty(fd) != 1 {
        return 0;
    }
    if settle_first {
        // Allow any frame straddling `init_mcu_proto`'s `TCSANOW` baud switch
        // (~0.35 ms for a 4-byte 115200-baud packet) to finish arriving.
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let mut total = 0usize;
    for _ in 0..5 {
        let mut available: libc::c_int = 0;
        if libc::ioctl(fd, libc::FIONREAD, &mut available) != 0 || available <= 0 {
            if !settle_first && total == 0 {
                break;
            }
            let _ = libc::tcflush(fd, libc::TCIFLUSH);
            break;
        }
        total = total.saturating_add(available as usize);
        if libc::tcflush(fd, libc::TCIFLUSH) != 0 {
            break;
        }
        // 1 ms is >11 byte-times at 115200 baud: if another byte arrived during
        // that window, flush again so a 4-byte packet is never split in half.
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    total
}

pub(super) struct Prepared {
    original: Read,
    slot: *mut Read,
    uart: *const i32,
}
pub(super) unsafe fn prepare(lib: &libloading::Library) -> Result<Prepared> {
    let init: unsafe extern "C" fn() -> i32 =
        *lib.get(b"init_mcu_proto\0").map_err(|e| e.to_string())?;
    let base = (init as usize)
        .checked_sub(0x20d98)
        .ok_or("Invalid MCU base")?;
    let uart = *lib
        .get::<*const i32>(b"mcu_uart\0")
        .map_err(|e| e.to_string())?;
    let original: Read = *lib.get(b"read\0").map_err(|e| e.to_string())?;
    let slot = (base + 0x1b642c) as *mut Read;
    if uart as usize != base + 0x1b6afc
        || slot.read() as usize != original as usize
        || HOOKS.get().is_some()
    {
        return Err("UART read slot differs from pinned3.4.4".into());
    }
    Ok(Prepared {
        original,
        slot,
        uart,
    })
}
impl Prepared {
    /// Called after native MCU initialization and before synthesis starts.
    pub(super) unsafe fn install(self) -> Result<()> {
        let fd = self.uart.read_volatile();
        let flags = libc::fcntl(fd, libc::F_GETFL);
        let mut attributes = std::mem::MaybeUninit::<libc::termios>::uninit();
        if libc::tcgetattr(fd, attributes.as_mut_ptr()) != 0 {
            return Err("Cannot inspect native UART terminal settings".into());
        }
        let attributes = attributes.assume_init();
        let nonblocking = flags & libc::O_NONBLOCK != 0;
        if fd < 0
            || flags < 0
            || attributes.c_lflag & libc::ICANON != 0
            || (!nonblocking
                && (attributes.c_cc[libc::VMIN] != 0 || attributes.c_cc[libc::VTIME] != 0))
            || std::fs::read_link(format!("/proc/self/fd/{fd}"))
                .ok()
                .as_deref()
                != Some(std::path::Path::new("/dev/ttyAMA0"))
        {
            return Err(
                "UART read gate requires native raw ttyAMA0 with immediate empty reads".into(),
            );
        }
        HOOKS
            .set(Hooks {
                original: self.original,
                uart: fd,
                nonblocking,
            })
            .map_err(|_| "UART read gate already installed")?;
        self.slot.write(read);
        eprintln!("[gr1-uart-ready] native UART ready-byte gate installed; nonblocking={nonblocking} VMIN={} VTIME={}", attributes.c_cc[libc::VMIN], attributes.c_cc[libc::VTIME]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        os::fd::AsRawFd,
        os::unix::net::UnixStream,
        sync::atomic::{AtomicUsize, Ordering::Relaxed},
    };
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    unsafe extern "C" fn original(fd: i32, buffer: *mut c_void, count: usize) -> isize {
        CALLS.fetch_add(1, Relaxed);
        COUNT.store(count, Relaxed);
        libc::read(fd, buffer, count)
    }
    #[test]
    fn uart_gate_preserves_bytes_partial_reads_and_unrelated_descriptors() {
        // A socket substitutes for UART readiness; native parsing is not run.
        let (reader, mut writer) = UnixStream::pair().unwrap();
        let (other, mut other_writer) = UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        other.set_nonblocking(true).unwrap();
        let fd = reader.as_raw_fd();
        assert!(HOOKS
            .set(Hooks {
                original,
                uart: fd,
                nonblocking: true
            })
            .is_ok());
        let mut buffer = [99u8; 8];
        let p = buffer.as_mut_ptr().cast();
        unsafe {
            assert_eq!(read(fd, p, 8), -1);
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::EAGAIN)
            );
            assert_eq!(CALLS.load(Relaxed), 0);
            writer.write_all(&[1, 2, 3, 4, 5]).unwrap();
            assert_eq!(read(fd, p, 2), 2);
            assert_eq!(&buffer[..2], &[1, 2]);
            assert_eq!(COUNT.load(Relaxed), 2);
            assert_eq!(read(fd, p, 8), 3);
            assert_eq!(&buffer[..3], &[3, 4, 5]);
            assert_eq!(COUNT.load(Relaxed), 3);
            assert_eq!(read(fd, p, 8), -1);
            assert_eq!(CALLS.load(Relaxed), 2);
            assert_eq!(read(fd, p, 0), 0);
            assert_eq!(COUNT.load(Relaxed), 0);
            other_writer.write_all(&[71, 72]).unwrap();
            assert_eq!(read(other.as_raw_fd(), p, 8), 2);
            assert_eq!(COUNT.load(Relaxed), 8);
            assert_eq!(&buffer[..2], &[71, 72]);
            assert_eq!(read(-1, p, 8), -1);
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::EBADF)
            );
        }
    }

    #[test]
    fn raw_terminal_gate_retains_zero_timeout_empty_and_packet_reads() {
        use std::{
            ffi::CStr,
            fs::File,
            os::fd::FromRawFd,
            time::{Duration, Instant},
        };
        unsafe {
            let master = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
            assert!(master >= 0);
            let mut writer = File::from_raw_fd(master);
            assert_eq!(libc::grantpt(master), 0);
            assert_eq!(libc::unlockpt(master), 0);
            let name = libc::ptsname(master);
            assert!(!name.is_null());
            let name = CStr::from_ptr(name).to_owned();
            let slave = libc::open(name.as_ptr(), libc::O_RDWR | libc::O_NOCTTY);
            assert!(slave >= 0);
            let _reader = File::from_raw_fd(slave);
            let mut attrs = std::mem::MaybeUninit::<libc::termios>::uninit();
            assert_eq!(libc::tcgetattr(slave, attrs.as_mut_ptr()), 0);
            let mut attrs = attrs.assume_init();
            libc::cfmakeraw(&mut attrs);
            attrs.c_cc[libc::VMIN] = 0;
            attrs.c_cc[libc::VTIME] = 0;
            assert_eq!(libc::tcsetattr(slave, libc::TCSANOW, &attrs), 0);
            let h = Hooks {
                original: libc::read,
                uart: slave,
                nonblocking: false,
            };
            let mut bytes = [0u8; 1024];
            assert_eq!(
                read_ready(&h, slave, bytes.as_mut_ptr().cast(), bytes.len()),
                0
            );
            writer.write_all(&[2, 9, 0, 17, 255]).unwrap();
            let end = Instant::now() + Duration::from_secs(1);
            let mut received = Vec::new();
            while received.len() < 5 {
                assert!(Instant::now() < end);
                let n = read_ready(&h, slave, bytes.as_mut_ptr().cast(), 2);
                assert!(n >= 0 && n <= 2);
                received.extend_from_slice(&bytes[..n as usize]);
                if n == 0 {
                    std::thread::yield_now();
                }
            }
            assert_eq!(received, [2, 9, 0, 17, 255]);
            assert_eq!(
                read_ready(&h, slave, bytes.as_mut_ptr().cast(), bytes.len()),
                0
            );
            // Stale wrong-baud boot bytes (e.g. [1, 0, 0xfe, 0xff]) must be
            // discarded cleanly before synthesis starts without corrupting the
            // next valid 4-byte MCU packet.
            writer.write_all(&[1, 0, 0xfe, 0xff]).unwrap();
            let wait_end = Instant::now() + Duration::from_secs(1);
            let mut queued: libc::c_int = 0;
            while queued < 4 {
                assert!(Instant::now() < wait_end);
                assert_eq!(libc::ioctl(slave, libc::FIONREAD, &mut queued), 0);
                if queued < 4 {
                    std::thread::yield_now();
                }
            }
            assert_eq!(flush_startup_input(slave, true), 4);
            assert_eq!(flush_startup_input(slave, false), 0);
            assert_eq!(
                read_ready(&h, slave, bytes.as_mut_ptr().cast(), bytes.len()),
                0
            );
            writer.write_all(&[1, 0, 1, 160]).unwrap();
            let end = Instant::now() + Duration::from_secs(1);
            let mut post_flush = Vec::new();
            while post_flush.len() < 4 {
                assert!(Instant::now() < end);
                let n = read_ready(&h, slave, bytes.as_mut_ptr().cast(), 4);
                assert!(n >= 0 && n <= 4);
                post_flush.extend_from_slice(&bytes[..n as usize]);
                if n == 0 {
                    std::thread::yield_now();
                }
            }
            assert_eq!(post_flush, [1, 0, 1, 160]);
        }
    }
}
