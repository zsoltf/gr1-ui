//! Fixed stereo resampling storage. The converter is the only frame writer.
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, Ordering::*},
        mpsc::{self, Receiver, TryRecvError},
        Arc, OnceLock,
    },
};

pub const RATE: u32 = 44100;
pub const SECONDS: u32 = 30;
const IDLE: u32 = 0;
const ARMING: u32 = 1;
const RECORDING: u32 = 2;
const STOP: u32 = 3;
const READY: u32 = 4;
const SAVING: u32 = 5;
const SAVED: u32 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Idle,
    Recording,
    Stopping,
    Ready,
    Saving,
    Saved,
}
pub struct Recorder {
    // One packed PCM16 stereo frame per atomic word; initialized before audio.
    frames: Box<[AtomicU32]>,
    used: AtomicU32,
    state: AtomicU32,
}
static RECORDER: OnceLock<Arc<Recorder>> = OnceLock::new();
impl Recorder {
    fn with_capacity(frames: u32) -> Self {
        let frames: Box<[AtomicU32]> = (0..frames).map(|_| AtomicU32::new(0)).collect();
        // Zero allocation can use lazy pages. Fault them in before synthesis,
        // rather than making the first recording callback pay that cost.
        for frame in frames.iter().step_by(4096 / 4) {
            unsafe {
                frame.as_ptr().write_volatile(0);
            }
        }
        Self {
            frames,
            used: AtomicU32::new(0),
            state: AtomicU32::new(IDLE),
        }
    }
    /// Called before the native synthesis workers start.
    pub fn prepare() -> Arc<Self> {
        RECORDER
            .get_or_init(|| Arc::new(Self::with_capacity(RATE * SECONDS)))
            .clone()
    }
    /// UI lookup does not allocate a recording buffer or enable desktop audio.
    pub fn installed() -> Option<Arc<Self>> {
        RECORDER.get().cloned()
    }
    #[cfg(test)]
    pub(crate) fn fixture(frames: u32) -> Arc<Self> {
        Arc::new(Self::with_capacity(frames))
    }
    pub fn status(&self) -> Status {
        match self.state.load(Acquire) {
            RECORDING => Status::Recording,
            STOP => Status::Stopping,
            READY => Status::Ready,
            SAVING => Status::Saving,
            SAVED => Status::Saved,
            _ => Status::Idle,
        }
    }
    pub fn frames(&self) -> u32 {
        self.used.load(Acquire)
    }
    pub fn start(&self) -> Result<(), String> {
        let state = self.state.load(Acquire);
        if !matches!(state, IDLE | SAVED) && !(state == READY && self.frames() == 0) {
            return Err("Save the current take before recording another".into());
        }
        self.state
            .compare_exchange(state, ARMING, AcqRel, Acquire)
            .map_err(|_| "Capture state changed; try again")?;
        self.used.store(0, Relaxed);
        self.state.store(RECORDING, Release);
        Ok(())
    }
    pub fn stop(&self) {
        let _ = self
            .state
            .compare_exchange(RECORDING, STOP, AcqRel, Acquire);
    }
    /// Exactly one converter callback calls this. Off is one state read.
    /// Stop/capacity publication happens after all frame stores are complete.
    pub fn render_i32(&self, stereo: &[i32]) {
        match self.state.load(Acquire) {
            STOP => {
                self.state.store(READY, Release);
                return;
            }
            RECORDING => {}
            _ => return,
        }
        let start = self.used.load(Relaxed) as usize;
        let count = (stereo.len() / 2).min(self.frames.len() - start);
        for (dst, pair) in self.frames[start..start + count]
            .iter()
            .zip(stereo.chunks_exact(2))
        {
            let left = (pair[0] >> 16) as u16 as u32;
            let right = (pair[1] >> 16) as u16 as u32;
            dst.store(left | right << 16, Relaxed);
        }
        self.used.store((start + count) as u32, Release);
        if start + count == self.frames.len() {
            self.state.store(READY, Release);
        } else {
            // A stop arriving later is acknowledged at the next callback.
            let _ = self.state.compare_exchange(STOP, READY, AcqRel, Acquire);
        }
    }
    pub fn save(self: &Arc<Self>, directory: PathBuf) -> Result<Save, String> {
        if self.frames() == 0 {
            return Err("The take is empty".into());
        }
        self.state
            .compare_exchange(READY, SAVING, AcqRel, Acquire)
            .map_err(|_| "Wait for capture to stop before saving")?;
        let (sender, receiver) = mpsc::channel();
        let recorder = self.clone();
        if let Err(e) = std::thread::Builder::new()
            .name("capture-save".into())
            .spawn(move || {
                let result = recorder.write_wav(&directory);
                let _ = sender.send(result);
            })
        {
            self.state.store(READY, Release);
            return Err(format!("Could not start capture save: {e}"));
        }
        Ok(Save {
            receiver,
            recorder: self.clone(),
            finished: false,
        })
    }
    fn write_wav(&self, directory: &Path) -> Result<PathBuf, String> {
        // SAVING excludes both the audio writer and another recording.
        let size = self.used.load(Acquire) * 4;
        let mut bytes = Vec::with_capacity(44 + size as usize);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + size).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&RATE.to_le_bytes());
        bytes.extend_from_slice(&(RATE * 4).to_le_bytes());
        bytes.extend_from_slice(&4u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&size.to_le_bytes());
        for frame in &self.frames[..size as usize / 4] {
            bytes.extend_from_slice(&frame.load(Relaxed).to_le_bytes());
        }
        fs::create_dir_all(directory).map_err(|e| format!("Capture folder: {e}"))?;
        for n in 1..=99999 {
            let path = directory.join(format!("Rings-{n:05}.wav"));
            let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => file,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("Capture save: {e}")),
            };
            if let Err(e) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
                drop(file);
                let _ = fs::remove_file(&path);
                return Err(format!("Capture save: {e}"));
            }
            return Ok(path);
        }
        Err("Capture folder has no free take names".into())
    }
}
pub struct Save {
    receiver: Receiver<Result<PathBuf, String>>,
    recorder: Arc<Recorder>,
    finished: bool,
}
impl Save {
    pub fn poll(&mut self) -> Option<Result<PathBuf, String>> {
        if self.finished {
            return None;
        }
        let result = match self.receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                Err("Capture save worker stopped; retry save".into())
            }
        };
        self.finished = true;
        self.recorder
            .state
            .store(if result.is_ok() { SAVED } else { READY }, Release);
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(crate) fn wait(mut save: Save) -> Result<PathBuf, String> {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Some(result) = save.poll() {
                return result;
            }
            assert!(std::time::Instant::now() < until, "capture save timed out");
            std::thread::yield_now();
        }
    }
    fn directory(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("gr1-capture-{name}-{}", std::process::id()))
    }
    #[test]
    fn stereo_take_requires_callback_stop_then_saves_exact_pcm_and_reuses_storage() {
        let r = Arc::new(Recorder::with_capacity(4));
        let root = directory("stereo");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("Rings-00001.wav"), b"keep this file").unwrap();
        r.render_i32(&[i32::MAX, i32::MIN]);
        assert_eq!(r.frames(), 0);
        r.start().unwrap();
        r.render_i32(&[i32::MAX, i32::MIN, 0x12345678, -1]);
        r.stop();
        assert_eq!(r.status(), Status::Stopping);
        assert!(r.save(root.clone()).is_err());
        r.render_i32(&[123, 456]); // Stop acknowledges without adding a frame.
        assert_eq!(r.status(), Status::Ready);
        assert_eq!(r.frames(), 2);
        assert!(r.start().is_err(), "unsaved material must stay intact");
        let save = r.save(root.clone()).unwrap();
        assert!(
            r.start().is_err(),
            "the file worker owns a stable completed take"
        );
        let path = wait(save).unwrap();
        assert_eq!(path.file_name().unwrap(), "Rings-00002.wav");
        assert_eq!(
            fs::read(root.join("Rings-00001.wav")).unwrap(),
            b"keep this file"
        );
        let bytes = fs::read(&path).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 44);
        assert_eq!(&bytes[8..16], b"WAVEfmt ");
        assert_eq!(u16::from_le_bytes(bytes[20..22].try_into().unwrap()), 1);
        assert_eq!(u16::from_le_bytes(bytes[22..24].try_into().unwrap()), 2);
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), 44100);
        assert_eq!(
            u32::from_le_bytes(bytes[28..32].try_into().unwrap()),
            176400
        );
        assert_eq!(
            &bytes[32..44],
            &[4, 0, 16, 0, b'd', b'a', b't', b'a', 8, 0, 0, 0]
        );
        let pcm: Vec<_> = bytes[44..]
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes(b.try_into().unwrap()))
            .collect();
        assert_eq!(pcm, [32767, -32768, 0x1234, -1]);
        if let Some(output) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            fs::copy(&path, Path::new(&output).join("mix-stereo.wav")).unwrap();
        }
        assert_eq!(r.status(), Status::Saved);
        r.start().unwrap();
        assert_eq!(r.frames(), 0);
        r.render_i32(&[
            65536,
            -65536,
            2 << 16,
            -2 << 16,
            3 << 16,
            -3 << 16,
            4 << 16,
            -4 << 16,
            5 << 16,
            -5 << 16,
        ]);
        assert_eq!(
            r.status(),
            Status::Ready,
            "capacity stops without UI timing"
        );
        assert_eq!(r.frames(), 4);
        r.render_i32(&[i32::MAX, i32::MAX]);
        let path = wait(r.save(root.clone()).unwrap()).unwrap();
        assert_eq!(
            &fs::read(path).unwrap()[44..],
            &[1, 0, 255, 255, 2, 0, 254, 255, 3, 0, 253, 255, 4, 0, 252, 255]
        );
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn failed_save_retains_the_completed_take_for_retry_and_empty_stop_can_restart() {
        let r = Arc::new(Recorder::with_capacity(4));
        r.start().unwrap();
        r.stop();
        r.render_i32(&[]);
        assert_eq!(r.status(), Status::Ready);
        assert!(r.save(directory("empty")).is_err());
        r.start().unwrap();
        r.render_i32(&[65536, -65536]);
        r.stop();
        r.render_i32(&[]);
        let root = directory("retry");
        fs::write(&root, b"a file, not a folder").unwrap();
        assert!(wait(r.save(root.clone()).unwrap()).is_err());
        assert_eq!(r.status(), Status::Ready);
        assert!(r.start().is_err());
        assert_eq!(r.frames(), 1);
        let path = wait(r.save(root.with_extension("takes")).unwrap()).unwrap();
        assert_eq!(&fs::read(&path).unwrap()[44..], &[1, 0, 255, 255]);
        fs::remove_file(root).unwrap();
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
