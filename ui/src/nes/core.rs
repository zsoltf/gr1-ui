//! Framed IPC to a separate emulator process. This process never loads libgr.
use super::{validate_rom, HEIGHT, WIDTH};
use std::{
    fs::File,
    io::{Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, RawFd},
        unix::process::CommandExt,
    },
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

#[derive(Debug)]
pub struct Core {
    child: Child,
    input: ChildStdin,
    output: ChildStdout,
    pixels: Vec<u8>,
    shared: Shared,
    audio: Vec<f32>,
}

const SHARED_BYTES: usize = 4 + WIDTH * HEIGHT * 4;
#[derive(Debug)]
struct Shared {
    file: File,
    address: *mut u8,
}
// The Core moves into one worker. Only that owner reads, after a release from
// the child and before issuing its next command; no concurrent frame writes.
unsafe impl Send for Shared {}
impl Shared {
    fn new() -> Result<Self, String> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = std::ffi::CString::new(format!(
            "/gr1-nes-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
        .unwrap();
        let fd = unsafe {
            libc::shm_open(
                name.as_ptr(),
                libc::O_CREAT | libc::O_EXCL | libc::O_RDWR,
                0o600,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        unsafe {
            libc::shm_unlink(name.as_ptr());
        }
        let file = unsafe { File::from_raw_fd(fd) };
        file.set_len(SHARED_BYTES as u64)
            .map_err(|e| e.to_string())?;
        let address = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                SHARED_BYTES,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            )
        };
        if address == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(Self {
            file,
            address: address.cast(),
        })
    }
}
impl Drop for Shared {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.address.cast(), SHARED_BYTES);
        }
    }
}

fn ready(fd: RawFd, events: i16, until: Instant) -> Result<(), String> {
    let mut p = libc::pollfd {
        fd,
        events,
        revents: 0,
    };
    loop {
        let remaining = until.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("NES worker timed out; synth session preserved".into());
        }
        let result = unsafe { libc::poll(&mut p, 1, remaining.as_millis().min(1000) as i32) };
        if result > 0 {
            if p.revents & events != 0 {
                return Ok(());
            }
            return Err("NES worker stopped or could not load this ROM".into());
        }
        if result < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }
}

impl Core {
    pub fn load(bytes: &[u8]) -> Result<Self, String> {
        let (header, body) = validate_rom(bytes)?;
        let root = std::env::var_os("GR1_NES_RUNTIME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let exe = std::env::current_exe().expect("current application path");
                let parent = exe.parent().unwrap();
                // Cargo test executables live one directory below normal binaries.
                if parent.file_name().is_some_and(|n| n == "deps") {
                    parent.parent().unwrap()
                } else {
                    parent
                }
                .into()
            });
        let shared = Shared::new()?;
        let shared_fd = shared.file.as_raw_fd();
        let mut command = Command::new(root.join("gr1-nes-worker"));
        command
            .arg(root.join("lib/fceumm_libretro.so"))
            .arg("3")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        unsafe {
            command.pre_exec(move || {
                if libc::dup2(shared_fd, 3) < 0 || libc::fcntl(3, libc::F_SETFD, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("NES worker unavailable: {e}; run tools/nes/build.py"))?;
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let mut core = Self {
            child,
            input,
            output,
            pixels: vec![0; WIDTH * HEIGHT * 4],
            shared,
            audio: Vec::new(),
        };
        // Readiness limits a malformed or stalled core independently of emulation.
        // Nonblocking writes also make a stalled startup bounded for large ROMs.
        for fd in [core.input.as_raw_fd(), core.output.as_raw_fd()] {
            unsafe {
                let flags = libc::fcntl(fd, libc::F_GETFL);
                if flags < 0 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
                    return Err(std::io::Error::last_os_error().to_string());
                }
            }
        }
        let until = Instant::now() + Duration::from_secs(4);
        core.write(&((16 + bytes.len() - body) as u32).to_le_bytes(), until)?;
        core.write(&header, until)?;
        core.write(&bytes[body..], until)?;
        let mut magic = [0; 4];
        core.read(&mut magic, until)?;
        if &magic != b"G1FC" {
            return Err("Unexpected NES worker protocol".into());
        }
        Ok(core)
    }
    fn write(&mut self, mut bytes: &[u8], until: Instant) -> Result<(), String> {
        while !bytes.is_empty() {
            ready(self.input.as_raw_fd(), libc::POLLOUT, until)?;
            match self.input.write(bytes) {
                Ok(0) => return Err("NES worker closed".into()),
                Ok(n) => bytes = &bytes[n..],
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                    ) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(())
    }
    fn read(&mut self, mut bytes: &mut [u8], until: Instant) -> Result<(), String> {
        while !bytes.is_empty() {
            ready(self.output.as_raw_fd(), libc::POLLIN, until)?;
            match self.output.read(bytes) {
                Ok(0) => return Err("NES worker stopped or could not load this ROM".into()),
                Ok(n) => bytes = &mut bytes[n..],
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                    ) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(())
    }
    pub fn step(&mut self, mask: u32) -> Result<(), String> {
        let until = Instant::now() + Duration::from_secs(1);
        self.write(&mask.to_le_bytes(), until)?;
        let mut count = [0; 4];
        self.read(&mut count, until)?;
        let count = u32::from_le_bytes(count) as usize;
        if !(1..=2048).contains(&count) {
            return Err("Invalid NES audio frame".into());
        }
        let mut generation = [0; 4];
        self.read(&mut generation, until)?;
        let published = unsafe { &*self.shared.address.cast::<AtomicU32>() };
        if published.load(Ordering::Acquire) != u32::from_le_bytes(generation) {
            return Err("NES picture generation differs".into());
        }
        self.pixels.copy_from_slice(unsafe {
            std::slice::from_raw_parts(self.shared.address.add(4), WIDTH * HEIGHT * 4)
        });
        let mut bytes = [0; 2048 * 4];
        self.read(&mut bytes[..count * 4], until)?;
        self.audio.clear();
        for b in bytes[..count * 4].chunks_exact(4) {
            let sample = f32::from_le_bytes(b.try_into().unwrap());
            if !sample.is_finite() {
                return Err("Invalid NES sample".into());
            }
            self.audio.push(sample);
        }
        Ok(())
    }
    pub fn frame_buffer(&self) -> &[u8] {
        &self.pixels
    }
    pub fn audio_samples(&self) -> &[f32] {
        &self.audio
    }
}
impl Drop for Core {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn emulator_process_failure_is_bounded_and_a_new_game_can_load() {
        let rom = crate::nes::playground::rom();
        let mut core = Core::load(&rom).unwrap();
        core.step(0).unwrap();
        core.child.kill().unwrap();
        core.child.wait().unwrap();
        let start = Instant::now();
        assert!(core.step(0).is_err());
        assert!(start.elapsed() < Duration::from_secs(1));
        drop(core);
        Core::load(&rom).unwrap().step(0).unwrap();
    }
}
