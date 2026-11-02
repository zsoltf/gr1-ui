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
        self.tick_macros(true);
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
            }
            self.macro_active[slot] = active;
        }
    }
    pub(super) fn tick_macros(&mut self, force: bool) {
        if !force && self.macro_last_tick.elapsed().as_secs_f64() < 1. / 30. {
            return;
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
            let before = self.states[slot];
            runtime.strip(&mut self.states[slot]);
            if before != self.states[slot] {
                let old = self.documents[slot].clone();
                self.documents[slot].update(&self.states[slot]);
                self.dirty[slot] |= old != self.documents[slot];
            }
            let offsets = if active {
                self.macros[slot].offsets(seconds, slot)
            } else {
                [0.; Target::COUNT]
            };
            let desired = runtime.desired(offsets);
            for i in 0..Target::COUNT {
                if desired[i].is_finite() && desired[i].to_bits() != raw[i].to_bits() {
                    let actual = self.engine.macro_write(slot, i, desired[i]);
                    runtime.wrote(i, actual);
                }
            }
        }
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
