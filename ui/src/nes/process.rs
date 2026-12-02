//! The existing emulator child, spawned without copying the running synth VM.
use std::{
    ffi::CString,
    fs::File,
    io,
    mem::MaybeUninit,
    os::{
        fd::{AsRawFd, FromRawFd, RawFd},
        unix::{ffi::OsStrExt, net::UnixStream},
    },
    path::Path,
};

#[derive(Debug)]
pub(super) struct Child {
    pid: Option<libc::pid_t>,
}
impl Child {
    pub fn kill(&mut self) -> io::Result<()> {
        if let Some(pid) = self.pid {
            if unsafe { libc::kill(pid, libc::SIGKILL) } != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
    pub fn wait(&mut self) -> io::Result<()> {
        if let Some(pid) = self.pid {
            loop {
                let result = unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) };
                if result == pid {
                    self.pid = None;
                    break;
                }
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::Interrupted {
                    if error.raw_os_error() == Some(libc::ECHILD) {
                        self.pid = None;
                    }
                    return Err(error);
                }
            }
        }
        Ok(())
    }
}
impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.kill();
        let _ = self.wait();
    }
}

struct Actions(libc::posix_spawn_file_actions_t);
impl Drop for Actions {
    fn drop(&mut self) {
        unsafe {
            libc::posix_spawn_file_actions_destroy(&mut self.0);
        }
    }
}
struct Attributes(libc::posix_spawnattr_t);
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe {
            libc::posix_spawnattr_destroy(&mut self.0);
        }
    }
}
fn result(code: libc::c_int) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code))
    }
}
fn source(fd: RawFd) -> io::Result<File> {
    // Sources stay above all child targets, avoiding dup2 ordering collisions.
    let fd = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 4) };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { File::from_raw_fd(fd) })
    }
}

pub(super) fn spawn(
    program: &Path,
    library: &Path,
    shared: RawFd,
) -> io::Result<(Child, UnixStream, UnixStream)> {
    let (input, child_input) = UnixStream::pair()?;
    let (output, child_output) = UnixStream::pair()?;
    let sources = [
        source(child_input.as_raw_fd())?,
        source(child_output.as_raw_fd())?,
        source(shared)?,
    ];
    let program = CString::new(program.as_os_str().as_bytes())?;
    let library = CString::new(library.as_os_str().as_bytes())?;
    let frame_fd = CString::new("3").unwrap();
    let args = [
        program.as_ptr().cast_mut(),
        library.as_ptr().cast_mut(),
        frame_fd.as_ptr().cast_mut(),
        std::ptr::null_mut(),
    ];
    let environment = std::env::vars_os()
        .map(|(key, value)| {
            let mut bytes = key.as_bytes().to_vec();
            bytes.push(b'=');
            bytes.extend_from_slice(value.as_bytes());
            CString::new(bytes)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut env = environment
        .iter()
        .map(|s| s.as_ptr().cast_mut())
        .collect::<Vec<_>>();
    env.push(std::ptr::null_mut());
    unsafe {
        let mut actions = MaybeUninit::uninit();
        result(libc::posix_spawn_file_actions_init(actions.as_mut_ptr()))?;
        let mut actions = Actions(actions.assume_init());
        for (file, target) in sources.iter().zip([0, 1, 3]) {
            result(libc::posix_spawn_file_actions_adddup2(
                &mut actions.0,
                file.as_raw_fd(),
                target,
            ))?;
            result(libc::posix_spawn_file_actions_addclose(
                &mut actions.0,
                file.as_raw_fd(),
            ))?;
        }
        let mut attributes = MaybeUninit::uninit();
        result(libc::posix_spawnattr_init(attributes.as_mut_ptr()))?;
        let mut attributes = Attributes(attributes.assume_init());
        let mut mask = MaybeUninit::uninit();
        libc::sigemptyset(mask.as_mut_ptr());
        result(libc::posix_spawnattr_setsigmask(
            &mut attributes.0,
            mask.as_ptr(),
        ))?;
        libc::sigaddset(mask.as_mut_ptr(), libc::SIGPIPE);
        result(libc::posix_spawnattr_setsigdefault(
            &mut attributes.0,
            mask.as_ptr(),
        ))?;
        let flags = (libc::POSIX_SPAWN_SETSIGMASK | libc::POSIX_SPAWN_SETSIGDEF) as libc::c_short;
        // Rust's Command deliberately falls back to fork on glibc 2.19 even
        // without pre_exec. This flag selects glibc's existing vfork launcher;
        // all child setup is performed by libc's declarative file actions.
        #[cfg(target_os = "linux")]
        let flags = flags | libc::POSIX_SPAWN_USEVFORK as libc::c_short;
        result(libc::posix_spawnattr_setflags(
            &mut attributes.0,
            flags as _,
        ))?;
        let mut pid = 0;
        result(libc::posix_spawn(
            &mut pid,
            program.as_ptr(),
            &actions.0,
            &attributes.0,
            args.as_ptr(),
            env.as_ptr(),
        ))?;
        Ok((Child { pid: Some(pid) }, input, output))
    }
}
