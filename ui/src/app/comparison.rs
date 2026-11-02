//! Panel-facing comparison commands. Device state never comes from the demo.
use super::*;
use crate::compare::{Comparison, Context};

impl App {
    fn comparison_context(&self) -> Context {
        (
            self.snapshot,
            self.part,
            self.parts[self.part],
            self.patch().sample.clone(),
        )
    }
    pub(super) fn expire_comparison(&mut self) {
        if self
            .comparison
            .as_ref()
            .is_some_and(|c| c.context != self.comparison_context())
            || self.recording.is_some()
            || self.aux_recording
        {
            self.comparison = None;
        }
    }
    pub(super) fn comparison_side(&self) -> Option<char> {
        if let Some(d) = &self.device {
            d.comparison_side()
        } else {
            self.comparison
                .as_ref()
                .filter(|c| c.context == self.comparison_context())
                .map(|c| c.side)
        }
    }
    pub(super) fn compare_patch(&mut self) {
        self.patch_keep();
        if let Some(d) = &mut self.device {
            let result = d.compare_patch();
            if self.device_result(result).is_none() {
                return;
            }
        } else {
            self.expire_comparison();
            if self.recording.is_some() || self.aux_recording {
                self.error("Stop recording before comparing");
                return;
            }
            if !self.enabled[self.part] {
                self.error("Enable this part before editing its sound");
                return;
            }
            let current = self.patch().clone();
            if let Some(c) = &mut self.comparison {
                let mut next = c.swap(current.clone());
                next.name = current.name;
                next.sample = current.sample;
                for key in [
                    "sample_size",
                    "sampling",
                    "normalize",
                    "rec_level",
                    "loop_rec",
                    "start_mode",
                    "convert",
                ] {
                    if let Some(value) = current.values.get(key) {
                        next.values.insert(key.into(), *value);
                    } else {
                        next.values.remove(key);
                    }
                }
                // Voice faders are live engine controls, outside saved patch settings.
                for (key, value) in &current.values {
                    if key.starts_with("voice") {
                        next.values.insert(key.clone(), *value);
                    }
                }
                next.dirty = true;
                *self.patch_mut() = next;
            } else {
                self.comparison = Some(Comparison::start(self.comparison_context(), current));
            }
        }
        self.touch = status::Touch::default();
        self.notify(&format!(
            "Comparing {}",
            self.comparison_side().unwrap_or('B')
        ));
    }
    pub(super) fn keep_comparison(&mut self) {
        let Some(side) = self.comparison_side() else {
            return;
        };
        if let Some(d) = &mut self.device {
            d.end_comparison();
        }
        self.comparison = None;
        self.notify(&format!("Kept {side}; comparison ended"));
    }
}
