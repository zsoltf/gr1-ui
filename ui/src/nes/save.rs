//! One in-flight filesystem job; the NES worker retains capture ownership.
use super::{save_wav, View};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

struct Job {
    pcm: Arc<Vec<i16>>,
    write: thread::JoinHandle<Result<PathBuf, String>>,
}
#[derive(Default)]
pub(super) struct Save {
    job: Option<Job>,
    #[cfg(test)]
    pub delay: Option<std::time::Duration>,
}
impl Save {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn start(&mut self, directory: &Path, pcm: &mut Vec<i16>, view: &mut View) {
        view.recording = false;
        if self.job.is_some() || pcm.is_empty() {
            return;
        }
        let retained = Arc::new(std::mem::take(pcm));
        let samples = retained.clone();
        let directory = directory.to_path_buf();
        #[cfg(test)]
        let delay = self.delay;
        let job = thread::Builder::new()
            .name("NES capture save".into())
            .spawn(move || {
                #[cfg(test)]
                if let Some(delay) = delay {
                    thread::sleep(delay);
                }
                save_wav(&directory, &samples)
            });
        match job {
            Ok(write) => {
                self.job = Some(Job {
                    pcm: retained,
                    write,
                });
                view.pending = false;
                view.saving = true;
                view.error = None;
            }
            Err(error) => {
                *pcm = Arc::unwrap_or_clone(retained);
                view.pending = true;
                view.error = Some(format!("Could not save capture: {error}; audio retained"));
            }
        }
    }
    pub fn poll(&mut self, pcm: &mut Vec<i16>, view: &mut View) {
        if self.job.as_ref().is_some_and(|job| job.write.is_finished()) {
            self.finish(pcm, view);
        }
    }
    /// Final application destruction retains the existing finish-save behavior.
    /// Library and synth returns only call start/poll and never join this job.
    pub fn finish(&mut self, pcm: &mut Vec<i16>, view: &mut View) {
        let Some(job) = self.job.take() else {
            return;
        };
        view.saving = false;
        view.revision = view.revision.wrapping_add(1);
        match job
            .write
            .join()
            .unwrap_or_else(|_| Err("Capture save stopped; audio retained".into()))
        {
            Ok(path) => {
                view.saved = Some(path);
                view.pending = false;
                view.error = None;
            }
            Err(error) => {
                *pcm = Arc::unwrap_or_clone(job.pcm);
                view.pending = true;
                view.error = Some(error);
            }
        }
    }
}
