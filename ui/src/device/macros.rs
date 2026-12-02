//! One serialized host controller for relative macro offsets and control LFOs.
use super::*;
use crate::macros::{Bank, Target, KEY};
impl Device {
    pub fn set_macros(&mut self, bank: Bank) -> Result<()> {
        let context = (
            self.performance_slot,
            self.performance.current,
            self.part(),
            self.slot(),
        );
        self.set_macros_at(bank, context)
    }
    pub fn set_macros_at(
        &mut self,
        bank: Bank,
        context: (usize, usize, usize, usize),
    ) -> Result<()> {
        Bank::parse(&bank.encode())?;
        let slot = self.capture()?;
        self.editable()?;
        if (
            self.performance_slot,
            self.performance.current,
            self.part(),
            slot,
        ) != context
        {
            return Err("Macro mapping context changed; select the macro again".into());
        }
        self.macros[slot] = bank;
        self.documents[slot].put(KEY, self.macros[slot].encode());
        self.dirty[slot] = true;
        self.view.patch(slot);
        self.tick_macros(true)?;
        Ok(())
    }
    pub fn set_shared(&mut self, shared: crate::resonator::Shared) -> Result<()> {
        crate::resonator::Shared::recall(&shared.encode(), &Bank::default())?;
        if (shared.sound.get("rings_enabled") == Some(1.)
            || shared.post.enabled()
            || shared.graph.as_ref().is_some_and(|g| g.enabled))
            && !crate::resonator::available()
        {
            return Err("Resonator processor is unavailable".into());
        }
        let midi_changed = self.shared.midi != shared.midi;
        let previous = std::mem::replace(&mut self.shared, shared);
        let publication = self.tick_macros(true);
        if let Err(error) = finish_shared_update(
            &mut self.performance.document,
            &mut self.shared,
            previous,
            publication,
        ) {
            // Restore the old atomic controls too. The original error remains
            // visible even if memory pressure prevents another preparation.
            let _ = self.tick_macros(true);
            return Err(error);
        }
        if midi_changed {
            self.engine.midi.configure(&self.shared.midi);
        }
        self.view.shared = self.view.shared.wrapping_add(1);
        Ok(())
    }
    pub fn macro_seconds(&self) -> f64 {
        self.macro_frame_seconds
    }
    pub(super) fn base_snapshot(&mut self) -> Ipc {
        let mut state = self.engine.snapshot();
        let slot = unsafe { (self.engine.api.gr_get_patchnum)() } as usize;
        if slot < 32 {
            self.macro_runtime[slot].observe(self.engine.macro_raw(slot));
            self.macro_runtime[slot].strip(&mut state);
        }
        state
    }
    pub(super) fn recall_macro_membership(&mut self) {
        let multi = &self.performance.multis[self.performance.current];
        for slot in 0..32 {
            let active = multi
                .patchnums
                .iter()
                .zip(multi.partenables)
                .any(|(p, on)| on != 0 && *p == slot as i32);
            if active && !self.macro_active[slot] {
                if self.macros[slot] != self.macro_backups[slot] {
                    self.macros[slot] = self.macro_backups[slot].clone();
                    self.documents[slot].put(KEY, self.macros[slot].encode());
                }
                self.macro_runtime[slot].reset();
                self.macro_runtime[slot].observe(self.engine.macro_raw(slot));
                self.macro_runtime[slot].strip(&mut self.states[slot]);
                self.documents[slot].update(&self.states[slot]);
                self.view.patch(slot);
            }
            self.macro_active[slot] = active;
        }
    }
    pub(super) fn tick_macros(&mut self, force: bool) -> Result<()> {
        if !force && self.macro_last_tick.elapsed().as_secs_f64() < 1. / 30. {
            return Ok(());
        }
        self.macro_last_tick = std::time::Instant::now();
        let seconds = self.macro_started.elapsed().as_secs_f64();
        self.macro_frame_seconds = seconds;
        for slot in 0..32 {
            let multi = &self.performance.multis[self.performance.current];
            let active = multi
                .patchnums
                .iter()
                .zip(multi.partenables)
                .any(|(p, on)| on != 0 && *p == slot as i32);
            let raw = self.engine.macro_raw(slot);
            let runtime = &mut self.macro_runtime[slot];
            runtime.observe(raw);
            if runtime.strip(&mut self.states[slot]) {
                let old = self.documents[slot].clone();
                self.documents[slot].update(&self.states[slot]);
                self.dirty[slot] |= old != self.documents[slot];
                self.view.patch(slot);
            }
            let offsets = if active {
                self.macros[slot].offsets(seconds, slot)
            } else {
                [0.; Target::COUNT]
            };
            let desired = runtime.desired(offsets);
            for i in 0..Target::NATIVE_COUNT {
                if desired[i].is_finite() && desired[i].to_bits() != raw[i].to_bits() {
                    let actual = self.engine.macro_write(slot, i, desired[i]);
                    runtime.wrote(i, actual);
                }
            }
        }
        let multi = &self.performance.multis[self.performance.current];
        let offsets = crate::macros::shared_offsets(
            multi
                .patchnums
                .iter()
                .zip(multi.partenables)
                .filter(|(_, on)| *on != 0)
                .map(|(slot, _)| (*slot as usize, &self.macros[*slot as usize])),
            seconds,
        );
        crate::resonator::publish_shared(
            self.shared.sound,
            offsets[Target::NATIVE_COUNT..Target::RINGS_END]
                .try_into()
                .unwrap(),
            self.shared.motion.raw(
                offsets[Target::RINGS_END..Target::MOTION_END]
                    .try_into()
                    .unwrap(),
            ),
            self.shared
                .post
                .raw_modulated(offsets[Target::MOTION_END..].try_into().unwrap()),
        );
        crate::resonator::publish_graph(&self.shared)
    }
    /// Native preset backups/copies must contain bases, never animated outputs.
    /// The next poll resumes modulation; no oscillator state is stored on disk.
    pub(super) fn suspend_macros(&mut self) {
        for slot in 0..32 {
            let raw = self.engine.macro_raw(slot);
            let runtime = &mut self.macro_runtime[slot];
            runtime.observe(raw);
            for (i, base) in runtime.base().into_iter().enumerate() {
                if base.is_finite() && base.to_bits() != raw[i].to_bits() {
                    let actual = self.engine.macro_write(slot, i, base);
                    runtime.wrote(i, actual);
                }
            }
        }
    }
}

// Commit the Shared owner/document only after preparation accepts or coalesces.
fn finish_shared_update(
    document: &mut Document,
    shared: &mut crate::resonator::Shared,
    previous: crate::resonator::Shared,
    publication: Result<()>,
) -> Result<()> {
    if let Err(error) = publication {
        *shared = previous;
        return Err(error);
    }
    document.put(crate::resonator::SHARED_KEY, shared.encode());
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_preparation_preserves_shared_and_document_while_busy_can_coalesce() {
        let original = crate::resonator::Shared::default();
        let mut shared = original.clone();
        let mut document = Document::defaults("system");
        document.put(crate::resonator::SHARED_KEY, original.encode());
        let before = document.clone();
        shared.graph = Some(Default::default());
        assert_eq!(
            finish_shared_update(
                &mut document,
                &mut shared,
                original.clone(),
                Err("Cannot prepare audio matrix".into())
            ),
            Err("Cannot prepare audio matrix".into())
        );
        assert_eq!(shared, original);
        assert_eq!(document, before);
        shared.graph = Some(Default::default());
        finish_shared_update(&mut document, &mut shared, original, Ok(())).unwrap();
        let saved = serde_json::from_str(document.text(crate::resonator::SHARED_KEY)).unwrap();
        assert_eq!(
            crate::resonator::Shared::recall(&saved, &Default::default()).unwrap(),
            shared
        );
    }
}
