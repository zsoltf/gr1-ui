//! Presentation invalidation owned by Device; no synthesis or persisted state.
use super::{
    abi::{Ipc, PATCH_FIELDS},
    storage::Document,
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Revisions {
    pub patches: [u64; 32],
    pub system: u64,
    pub shared: u64,
    pub files: u64,
    pub normalize: u64,
}
impl Revisions {
    pub(super) fn capture_patch(
        &mut self,
        slot: usize,
        cached: &mut Ipc,
        document: &mut Document,
        dirty: &mut bool,
        current: Ipc,
    ) {
        if *cached != current {
            let changed = !same_patch(cached, &current);
            *cached = current;
            if changed {
                let before = document.clone();
                document.update(&current);
                *dirty |= before != *document;
                self.patch(slot);
            }
        }
    }
    pub(super) fn patch(&mut self, slot: usize) {
        self.patches[slot] = self.patches[slot].wrapping_add(1);
    }
    pub(super) fn all_patches(&mut self) {
        for slot in 0..32 {
            self.patch(slot);
        }
    }
}

/// Exactly the mutable patch payload consumed by Document::update. Global
/// IPC fields (including multi/focus/setpoints) remain fresh in Device.states
/// without serializing or rebuilding an unchanged patch projection.
pub(super) fn same_patch(a: &Ipc, b: &Ipc) -> bool {
    a.name == b.name
        && a.sample == b.sample
        && a.mod_matrix == b.mod_matrix
        && a.western_scale == b.western_scale
        && PATCH_FIELDS
            .iter()
            .all(|key| a.number(key) == b.number(key))
        && a.aux_buf[..a.aux_len.clamp(0, 1024) as usize]
            == b.aux_buf[..b.aux_len.clamp(0, 1024) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn global_capture_stays_fresh_without_patch_serialization_or_invalidation() {
        let mut doc = Document::defaults("patch");
        let mut cached = doc.ipc().unwrap();
        let original = doc.clone();
        let mut current = cached;
        current.setpoint_perc = 91.;
        current.current_multi_preset = 2;
        current.multi_presets[2].stencilnr_in_focus = 3;
        current.multi_presets[2].part_volumes = [0.2, 0.3, 0.4, 0.5];
        current.encoder_invert = 1;
        current.direct_shift = 1;
        current.menu_slider_enabled = 1;
        let mut revisions = Revisions::default();
        let mut dirty = false;
        revisions.capture_patch(7, &mut cached, &mut doc, &mut dirty, current);
        assert_eq!(cached, current, "full native snapshot remains current");
        assert_eq!(
            doc, original,
            "global-only capture must not serialize the patch"
        );
        assert_eq!(revisions.patches, [0; 32]);
        assert!(!dirty);
        current.aux_buf[1023] = 0.9;
        assert_eq!(current.aux_len, 0);
        revisions.capture_patch(7, &mut cached, &mut doc, &mut dirty, current);
        assert_eq!(cached.aux_buf[1023], 0.9);
        assert_eq!(doc, original);
        assert_eq!(revisions.patches, [0; 32]);
    }
    #[test]
    fn every_persisted_patch_field_invalidates_only_its_slot_and_updates_document() {
        let original_doc = Document::defaults("patch");
        let original = original_doc.ipc().unwrap();
        for field in PATCH_FIELDS {
            let mut current = original;
            let value = current.number(field).unwrap();
            assert!(current.set_number(field, value + 1.));
            let mut cached = original;
            let mut doc = original_doc.clone();
            let mut expected = original_doc.clone();
            expected.update(&current);
            let mut revisions = Revisions::default();
            let mut dirty = false;
            revisions.capture_patch(31, &mut cached, &mut doc, &mut dirty, current);
            assert_eq!(doc, expected, "{field}");
            assert_eq!(cached, current, "{field}");
            assert_eq!(revisions.patches[31], 1, "inactive slot {field}");
            assert_eq!(&revisions.patches[..31], &[0; 31]);
            assert!(dirty, "{field}");
            revisions.capture_patch(31, &mut cached, &mut doc, &mut dirty, current);
            assert_eq!(revisions.patches[31], 1, "unchanged {field}");
        }
        for setting in crate::catalog::catalog() {
            if let Some(binding) = crate::device::bindings::patch(&setting.id) {
                assert!(
                    PATCH_FIELDS.contains(&binding.key.as_str()),
                    "untracked binding {}",
                    setting.id
                );
            }
        }
    }
    #[test]
    fn capture_tracks_names_routes_scale_and_recorded_lfo_without_touching_other_slots() {
        let original_doc = Document::defaults("patch");
        let original = original_doc.ipc().unwrap();
        for change in 0..5 {
            let mut current = original;
            match change {
                0 => current.name[0] = b'Z',
                1 => current.sample[0] = b'Y',
                2 => current.mod_matrix[98] = 0.7,
                3 => current.western_scale[11] ^= 1,
                _ => {
                    current.aux_len = 3;
                    current.aux_buf[..3].copy_from_slice(&[0.1, 0.5, 0.9]);
                }
            }
            let mut cached = original;
            let mut doc = original_doc.clone();
            let mut expected = original_doc.clone();
            expected.update(&current);
            let mut revisions = Revisions::default();
            let mut dirty = false;
            revisions.capture_patch(12, &mut cached, &mut doc, &mut dirty, current);
            assert_eq!(doc, expected);
            assert!(dirty);
            assert_eq!(revisions.patches[12], 1);
            assert_eq!(revisions.patches.iter().sum::<u64>(), 1);
        }
    }
}
