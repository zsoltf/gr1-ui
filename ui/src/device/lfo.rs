//! Held DEST edits use the existing native matrix and serialized call owner.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Routing {
    pub row: [f32; 11],
    pub dest: usize,
    pub amount: f32,
    pub matrix_mode: bool,
}
impl Routing {
    pub fn agrees(&self, other: &Self) -> bool {
        self.dest == other.dest
            && self.matrix_mode == other.matrix_mode
            && (self.amount - other.amount).abs() < 0.000001
            && self
                .row
                .iter()
                .zip(other.row)
                .all(|(a, b)| (a - b).abs() < 0.000001)
    }
    fn valid(&self) -> bool {
        self.dest < 11
            && self.amount.is_finite()
            && self.amount.abs() <= 1.
            && self.row.iter().all(|v| v.is_finite() && v.abs() <= 1.)
    }
}
impl Device {
    pub fn lfo_routing(&self, source: usize) -> Routing {
        let p = &self.states[self.slot()];
        Routing {
            row: std::array::from_fn(|d| p.mod_matrix[source * 11 + d]),
            dest: if source == 0 { p.lfo1dest } else { p.lfo2dest } as usize,
            amount: if source == 0 { p.lfo1amt } else { p.lfo2amt },
            matrix_mode: self.matrix_mode(),
        }
    }
    pub fn assign_lfos(
        &mut self,
        edits: [Option<(Routing, Routing)>; 2],
        matrix_mode: bool,
        context: (usize, usize, usize, usize),
    ) -> Result<()> {
        let slot = self.capture()?;
        self.editable()?;
        if (
            self.performance_slot,
            self.performance.current,
            self.part(),
            slot,
        ) != context
        {
            return Err("LFO mapping context changed".into());
        }
        // Validate the whole batch before any native mutation. In particular,
        // do not overwrite MIDI/OSC changes observed since the UI's last poll.
        let p = self.states[slot];
        for (source, edit) in edits.iter().enumerate() {
            if let Some((desired, expected)) = edit {
                let shape = if source == 0 {
                    p.lfo1wvform
                } else {
                    p.lfo2wvform
                };
                if !desired.valid() || !(0..5).contains(&shape) {
                    return Err("Invalid LFO mapping".into());
                }
                if !expected.agrees(&self.lfo_routing(source)) {
                    return Err("LFO changed outside mapping; release DEST and retry".into());
                }
            }
        }
        self.engine.set_panel_mode(matrix_mode);
        for (source, edit) in edits.into_iter().enumerate() {
            if let Some((desired, _)) = edit {
                let shape = if source == 0 {
                    p.lfo1wvform
                } else {
                    p.lfo2wvform
                };
                self.engine
                    .select_lfo(slot, source, shape, desired.dest, desired.amount);
                for (dest, amount) in desired.row.into_iter().enumerate() {
                    if amount != p.mod_matrix[source * 11 + dest] {
                        unsafe {
                            (self.engine.api.gr_set_modmatrix_entry_float)(
                                source as i32,
                                dest as i32,
                                amount,
                            );
                        }
                    }
                }
            }
        }
        // Stock derives the route-count flags from the actual matrix here.
        // Recompute once after both rows, including a restore to one-to-one.
        unsafe {
            (self.engine.api.gr_get_matrix_conf)();
        }
        self.capture()?;
        self.dirty[slot] = true;
        self.view.patch(slot);
        Ok(())
    }
}
