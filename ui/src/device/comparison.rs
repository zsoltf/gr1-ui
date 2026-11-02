//! Same-sample A/B through the existing serialized native-call path.
use super::*;
use crate::compare::{Comparison, Context};
#[derive(Clone)]
pub(super) struct Version {
    state: Ipc,
    macros: crate::macros::Bank,
}

impl Device {
    fn comparison_context(&self) -> Context {
        (
            self.performance.current,
            self.part(),
            self.slot(),
            self.documents[self.slot()].text("sample").into(),
        )
    }
    pub fn comparison_side(&self) -> Option<char> {
        self.comparison
            .as_ref()
            .filter(|c| c.context == self.comparison_context())
            .map(|c| c.side)
    }
    pub fn end_comparison(&mut self) {
        self.comparison = None;
    }
    pub(super) fn expire_comparison(&mut self) {
        if self.recording.is_some() || self.auxiliary_active() {
            self.end_comparison();
        }
        if self
            .comparison
            .as_ref()
            .is_some_and(|c| c.context != self.comparison_context())
        {
            self.end_comparison();
        }
    }
    pub fn compare_patch(&mut self) -> Result<()> {
        self.editable()?;
        if self.recording.is_some() || self.auxiliary_active() {
            return Err("Stop recording before comparing".into());
        }
        let slot = self.capture()?;
        let current = Version {
            state: self.states[slot],
            macros: self.macros[slot].clone(),
        };
        if let Some(c) = &self.comparison {
            let next = c.other.clone();
            let state = variant_for_current_sample(next.state, &current.state);
            self.apply(state)?;
            self.set_macros(next.macros)?;
            let Some(comparison) = self.comparison.as_mut() else {
                return Err("Comparison ended: active sound or recording changed".into());
            };
            comparison.swap(current);
            self.poll_display();
        } else {
            self.comparison = Some(Comparison::start(self.comparison_context(), current));
        }
        Ok(())
    }
}

/// A/B owns sound settings; sample metadata and device/recording configuration
/// stay current even when changed after the comparison started.
pub(super) fn variant_for_current_sample(mut next: Ipc, current: &Ipc) -> Ipc {
    next.name = current.name;
    next.sample = current.sample;
    next.version = current.version;
    next.sampling_enabled = current.sampling_enabled;
    next.rec_level = current.rec_level;
    next.loopingrec = current.loopingrec;
    next.startmode = current.startmode;
    next.conv44 = current.conv44;
    next.direct_shift = current.direct_shift;
    next.menu_slider_enabled = current.menu_slider_enabled;
    next.encoder_invert = current.encoder_invert;
    next
}
