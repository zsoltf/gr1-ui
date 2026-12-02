//! Performance-owned fixed effects. DSP state stays in the audio callback.
use serde_json::{json, Value};

pub const RAW_WORDS: usize = 39;
pub const IDS: [&str; 44] = [
    "post_streams_enabled",
    "post_streams_l_mode",
    "post_streams_r_mode",
    "post_streams_l_shape",
    "post_streams_r_shape",
    "post_streams_l_amount",
    "post_streams_r_amount",
    "post_streams_l_curve",
    "post_streams_r_curve",
    "post_streams_l_level",
    "post_streams_r_level",
    "post_drive_enabled",
    "post_drive",
    "post_noise",
    "post_drive_mix",
    "post_delay_enabled",
    "post_delay_time",
    "post_delay_feedback",
    "post_delay_mix",
    "post_reverb_enabled",
    "post_reverb_time",
    "post_reverb_damping",
    "post_reverb_mix",
    "post_bands_enabled",
    "post_band1_frequency",
    "post_band1_resonance",
    "post_band1_level",
    "post_band2_frequency",
    "post_band2_resonance",
    "post_band2_level",
    "post_band3_frequency",
    "post_band3_resonance",
    "post_band3_level",
    "post_bands_mix",
    "post_noise_tone",
    "post_streams_link",
    "post_streams_excite",
    "post_noise_filter",
    "post_numberz_enabled",
    "post_numberz_program",
    "post_numberz_pot0",
    "post_numberz_pot1",
    "post_numberz_pot2",
    "post_numberz_mix",
];
pub const DEFAULTS: [f32; 44] = [
    0., 0., 0., 50., 50., 25., 25., 100., 100., 100., 100., 0., 25., 0., 100., 0., 300., 35., 25.,
    0., 65., 50., 25., 0., 20., 50., 100., 50., 50., 100., 80., 50., 100., 100., 80., 0., 24., 0.,
    0., 0., 40., 60., 65., 100.,
];
// Stable continuous destination order, appended after Resonate's seven IDs.
pub const MOD_INDICES: [usize; 33] = [
    3, 5, 7, 9, 4, 6, 8, 10, 12, 13, 14, 16, 17, 18, 20, 21, 22, 24, 25, 26, 27, 28, 29, 30, 31,
    32, 33, 34, 36, 40, 41, 42, 43,
];
pub const MOD_IDS: [&str; 33] = {
    let mut ids = [""; 33];
    let mut i = 0;
    while i < 33 {
        ids[i] = IDS[MOD_INDICES[i]];
        i += 1;
    }
    ids
};
pub const MOD_NAMES: [&str; 33] = [
    "Breathe L Shape",
    "Breathe L Amount",
    "Breathe L Response",
    "Breathe L Level",
    "Breathe R Shape",
    "Breathe R Amount",
    "Breathe R Response",
    "Breathe R Level",
    "Grime Drive",
    "Grime Noise",
    "Grime Mix",
    "Delay Time",
    "Delay Feedback",
    "Delay Mix",
    "Reverb Time",
    "Reverb Damping",
    "Reverb Mix",
    "Band 1 Freq",
    "Band 1 Reso",
    "Band 1 Level",
    "Band 2 Freq",
    "Band 2 Reso",
    "Band 2 Level",
    "Band 3 Freq",
    "Band 3 Reso",
    "Band 3 Level",
    "Bands Mix",
    "Grime Noise Freq",
    "Breathe Excite",
    "FX 1 Pot 1",
    "FX 1 Pot 2",
    "FX 1 Pot 3",
    "FX 1 Mix",
];
pub fn frequency_hz(value: f32) -> f32 {
    40. * 300f32.powf(value * 0.01)
}
pub fn supports(id: &str) -> bool {
    IDS.contains(&id)
}
pub const fn range(index: usize) -> (f32, f32, f32) {
    match index {
        0 | 11 | 15 | 19 | 23 | 35 | 37 | 38 => (0., 1., 1.),
        1 | 2 => (0., 2., 1.),
        9 | 10 => (0., 200., 1.),
        16 => (10., 2000., 1.),
        17 => (0., 95., 1.),
        20 => (0., 98., 1.),
        36 => (0., 36., 1.),
        39 => (0., (crate::numberz::PROGRAM_COUNT - 1) as f32, 1.),
        _ => (0., 100., 1.),
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bank([f32; 44]);
impl Default for Bank {
    fn default() -> Self {
        Self(DEFAULTS)
    }
}
impl Bank {
    pub fn get(&self, id: &str) -> Option<f32> {
        IDS.iter().position(|s| *s == id).map(|i| self.0[i])
    }
    pub fn set(&mut self, id: &str, value: f32) -> Result<(), String> {
        self.set_inner(id, value, true)
    }
    fn set_inner(&mut self, id: &str, value: f32, mode_defaults: bool) -> Result<(), String> {
        let i = IDS
            .iter()
            .position(|s| *s == id)
            .ok_or("Unknown post-effect control")?;
        let (lo, hi, _) = range(i);
        if !value.is_finite() || !(lo..=hi).contains(&value) {
            return Err("Invalid post-effect setting".into());
        }
        if mode_defaults && i == 39 && self.0[i] != value.round() {
            self.0[40..43].copy_from_slice(
                &crate::numberz::program(value.round() as usize)
                    .defaults
                    .map(|v| v * 100.),
            );
        }
        if mode_defaults && matches!(i, 1 | 2) && self.0[i] != value.round() {
            let channel = i - 1;
            let previous = if self.0[i] == 0. {
                (25., 100.)
            } else {
                (75., 0.)
            };
            if (self.0[5 + channel], self.0[7 + channel]) == previous {
                let next = if value.round() == 0. {
                    (25., 100.)
                } else {
                    (75., 0.)
                };
                self.0[5 + channel] = next.0;
                self.0[7 + channel] = next.1;
            }
        }
        self.0[i] = if matches!(i, 0..=2 | 11 | 15 | 19 | 23 | 35 | 37 | 38 | 39) {
            value.round()
        } else {
            value
        };
        if mode_defaults && self.0[35] != 0. && (i == 35 || i == 1 || i == 2) {
            let other = if i == 2 { 1 } else { 2 };
            let selected = if i == 2 { self.0[2] } else { self.0[1] };
            if self.0[other] != selected {
                self.set_inner(IDS[other], selected, mode_defaults)?;
            }
        }
        Ok(())
    }
    pub fn enabled(&self) -> bool {
        [0, 11, 15, 19, 23, 38].into_iter().any(|i| self.0[i] != 0.)
    }
    pub fn encode(&self) -> Value {
        Value::Object(
            IDS.iter()
                .zip(self.0)
                .map(|(id, v)| (id.to_string(), json!(v)))
                .collect(),
        )
    }
    /// Keep the ABI5 saved subsection readable by its strict parser.
    pub fn legacy_encode(&self) -> Value {
        Value::Object(
            IDS[..23]
                .iter()
                .zip(self.0)
                .map(|(id, v)| (id.to_string(), json!(v)))
                .collect(),
        )
    }
    pub fn bands_encode(&self) -> Value {
        Value::Object(
            IDS[23..34]
                .iter()
                .zip(&self.0[23..34])
                .map(|(id, v)| (id.to_string(), json!(v)))
                .collect(),
        )
    }
    pub fn recall_bands(&mut self, value: &Value) -> Result<(), String> {
        if value.is_null() {
            return Ok(());
        }
        for (id, v) in value.as_object().ok_or("Invalid Bands metadata")? {
            if !IDS[23..34].contains(&id.as_str()) {
                return Err("Unknown Bands control".into());
            }
            self.set(id, v.as_f64().ok_or("Invalid Bands number")? as f32)?;
        }
        Ok(())
    }
    pub fn grime_encode(&self) -> Value {
        json!({"post_noise_tone": self.0[34]})
    }
    // Older hosts parse post_grime strictly; keep the new mode separate.
    pub fn grime_filter_encode(&self) -> Value {
        json!({"post_noise_filter": self.0[37]})
    }
    pub fn recall_grime_filter(&mut self, value: &Value) -> Result<(), String> {
        if value.is_null() {
            return Ok(());
        }
        for (id, v) in value.as_object().ok_or("Invalid Grime filter metadata")? {
            if id != "post_noise_filter" {
                return Err("Unknown Grime filter control".into());
            }
            self.set(id, v.as_f64().ok_or("Invalid Grime filter mode")? as f32)?;
        }
        Ok(())
    }
    pub fn recall_grime(&mut self, value: &Value) -> Result<(), String> {
        if value.is_null() {
            // ABI6 reused compressor defaults for modes whose filter/gain then
            // practically closed. Preserve every explicitly different setting.
            for ch in 0..2 {
                if self.0[1 + ch] != 0. && (self.0[5 + ch], self.0[7 + ch]) == (25., 100.) {
                    self.0[5 + ch] = 75.;
                    self.0[7 + ch] = 0.;
                }
            }
            return Ok(());
        }
        for (id, v) in value.as_object().ok_or("Invalid Grime metadata")? {
            if id != "post_noise_tone" {
                return Err("Unknown Grime control".into());
            }
            self.set(id, v.as_f64().ok_or("Invalid Grime number")? as f32)?;
        }
        Ok(())
    }
    pub fn breathe_encode(&self) -> Value {
        json!({"post_streams_link":self.0[35], "post_streams_excite":self.0[36]})
    }
    pub fn recall_breathe(&mut self, value: &Value) -> Result<(), String> {
        if value.is_null() {
            // Repair only inherited gated-mode defaults. Custom older modes
            // retain their original unity sensitivity and independent controls.
            if (0..2).any(|ch| {
                self.0[1 + ch] != 0.
                    && (
                        self.0[3 + ch],
                        self.0[5 + ch],
                        self.0[7 + ch],
                        self.0[9 + ch],
                    ) != (50., 75., 0., 100.)
            }) {
                self.0[36] = 0.;
            }
            return Ok(());
        }
        for (id, v) in value.as_object().ok_or("Invalid Breathe metadata")? {
            if !IDS[35..37].contains(&id.as_str()) {
                return Err("Unknown Breathe control".into());
            }
            let number = v.as_f64().ok_or("Invalid Breathe number")? as f32;
            let index = IDS.iter().position(|s| *s == id).unwrap();
            let (lo, hi, _) = range(index);
            if !number.is_finite() || !(lo..=hi).contains(&number) {
                return Err("Invalid Breathe setting".into());
            }
            self.0[index] = if index == 35 { number.round() } else { number };
        }
        if self.0[35] != 0. && self.0[1] != self.0[2] {
            return Err("Linked Breathe modes differ".into());
        }
        Ok(())
    }
    /// The same six values represented by numberz_encode, without JSON work.
    pub(crate) fn numberz_key(&self) -> [u32; 6] {
        [
            self.0[38].to_bits(),
            self.0[39] as u32,
            self.0[40].to_bits(),
            self.0[41].to_bits(),
            self.0[42].to_bits(),
            self.0[43].to_bits(),
        ]
    }
    pub fn numberz_encode(&self) -> Value {
        json!({"program":crate::numberz::program(self.0[39] as usize).id,
            "enabled":self.0[38], "pots":&self.0[40..43], "mix":self.0[43]})
    }
    pub fn recall_numberz(&mut self, value: &Value) -> Result<(), String> {
        if value.is_null() {
            return Ok(());
        }
        let program = crate::numberz::programs()
            .iter()
            .position(|p| Some(p.id.as_str()) == value["program"].as_str())
            .ok_or("Unknown FX program")?;
        self.set_inner("post_numberz_program", program as f32, false)?;
        let pots = value["pots"]
            .as_array()
            .filter(|p| p.len() == 3)
            .ok_or("Invalid FX controls")?;
        for (id, number) in [IDS[38], IDS[40], IDS[41], IDS[42], IDS[43]]
            .into_iter()
            .zip([
                &value["enabled"],
                &pots[0],
                &pots[1],
                &pots[2],
                &value["mix"],
            ])
        {
            self.set_inner(id, number.as_f64().ok_or("Invalid FX value")? as f32, false)?;
        }
        Ok(())
    }
    pub fn parse(value: &Value) -> Result<Self, String> {
        let mut bank = Self::default();
        if value.is_null() {
            return Ok(bank);
        }
        for (id, v) in value.as_object().ok_or("Invalid post-effects metadata")? {
            bank.set_inner(
                id,
                v.as_f64().ok_or("Invalid post-effect number")? as f32,
                false,
            )?;
        }
        if bank.0[35] != 0. && bank.0[1] != bank.0[2] {
            return Err("Linked Breathe modes differ".into());
        }
        Ok(bank)
    }
    pub fn effective(&self, offsets: [f32; 33]) -> [f32; 33] {
        std::array::from_fn(|n| {
            let i = MOD_INDICES[n];
            let (lo, hi, _) = range(i);
            (self.0[i] + offsets[n]).clamp(lo, hi)
        })
    }
    pub fn raw_modulated(&self, offsets: [f32; 33]) -> Raw {
        let mut bank = *self;
        for (i, value) in MOD_INDICES.into_iter().zip(self.effective(offsets)) {
            bank.0[i] = value;
        }
        bank.raw()
    }
    pub fn raw(&self) -> Raw {
        let v = self.0;
        Raw {
            enabled: u32::from(v[0] != 0.)
                | u32::from(v[11] != 0.) << 1
                | u32::from(v[15] != 0.) << 2
                | u32::from(v[19] != 0.) << 3
                | u32::from(v[23] != 0.) << 4
                | u32::from(v[38] != 0.) << 5,
            mode: [v[1] as u32, v[2] as u32],
            shape: [v[3] * 0.01, v[4] * 0.01],
            amount: [v[5] * 0.01, v[6] * 0.01],
            curve: [v[7] * 0.01, v[8] * 0.01],
            level: [v[9] * 0.01, v[10] * 0.01],
            drive: v[12] * 0.01,
            noise: v[13] * 0.01,
            drive_mix: v[14] * 0.01,
            delay_ms: v[16],
            feedback: v[17] * 0.01,
            delay_mix: v[18] * 0.01,
            reverb_time: v[20] * 0.01,
            damping: v[21] * 0.01,
            reverb_mix: v[22] * 0.01,
            frequency: [v[24], v[27], v[30]].map(frequency_hz),
            resonance: [v[25] * 0.01, v[28] * 0.01, v[31] * 0.01],
            band_level: [v[26] * 0.01, v[29] * 0.01, v[32] * 0.01],
            band_mix: v[33] * 0.01,
            noise_hz: frequency_hz(v[34]),
            streams_link: v[35] as u32,
            excite_gain: 10f32.powf(v[36] / 20.),
            noise_filter: v[37] as u32,
            numberz_program: v[39] as u32,
            numberz_pots: [v[40], v[41], v[42]].map(|v| v * 0.01),
            numberz_mix: v[43] * 0.01,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Raw {
    pub enabled: u32,
    pub mode: [u32; 2],
    pub shape: [f32; 2],
    pub amount: [f32; 2],
    pub curve: [f32; 2],
    pub level: [f32; 2],
    pub drive: f32,
    pub noise: f32,
    pub drive_mix: f32,
    pub delay_ms: f32,
    pub feedback: f32,
    pub delay_mix: f32,
    pub reverb_time: f32,
    pub damping: f32,
    pub reverb_mix: f32,
    pub frequency: [f32; 3],
    pub resonance: [f32; 3],
    pub band_level: [f32; 3],
    pub band_mix: f32,
    pub noise_hz: f32,
    pub streams_link: u32,
    pub excite_gain: f32,
    pub noise_filter: u32,
    pub numberz_program: u32,
    pub numberz_pots: [f32; 3],
    pub numberz_mix: f32,
}
impl Default for Raw {
    fn default() -> Self {
        Bank::default().raw()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn noise_filter_mode_recalls_separately_and_legacy_banks_keep_low_pass() {
        let mut shared = crate::resonator::Shared::default();
        shared.post.set("post_noise_tone", 42.).unwrap();
        let legacy = shared.encode();
        shared.post.set("post_noise_filter", 1.).unwrap();
        let saved = shared.encode();
        for key in [
            "post_fx",
            "post_grime",
            "post_breathe",
            "post_bands",
            "motion",
        ] {
            assert_eq!(saved[key], legacy[key], "preserve {key}");
        }
        assert_eq!(shared.post.raw().noise_filter, 1);
        assert_eq!(
            crate::resonator::Shared::recall(&saved, &Default::default()).unwrap(),
            shared
        );
        let mut old = saved.clone();
        old.as_object_mut().unwrap().remove("post_grime_filter");
        let recalled = crate::resonator::Shared::recall(&old, &Default::default()).unwrap();
        assert_eq!(recalled.post.get("post_noise_filter"), Some(0.));
        assert_eq!(recalled.post.get("post_noise_tone"), Some(42.));
        for bad in [json!(2), json!(-1), json!("BP"), json!(null)] {
            let mut invalid = saved.clone();
            invalid["post_grime_filter"]["post_noise_filter"] = bad;
            assert!(crate::resonator::Shared::recall(&invalid, &Default::default()).is_err());
        }
        let mut invalid = saved;
        invalid["post_breathe"]["post_noise_filter"] = json!(1);
        assert!(crate::resonator::Shared::recall(&invalid, &Default::default()).is_err());
    }
    #[test]
    fn breathe_link_and_sensitivity_recall_without_rewriting_legacy_subsections() {
        let mut b = crate::resonator::Shared::default();
        b.post.set("post_streams_l_mode", 1.).unwrap();
        b.post.set("post_streams_link", 1.).unwrap();
        assert_eq!(b.post.get("post_streams_r_mode"), Some(1.));
        b.post.set("post_streams_r_mode", 2.).unwrap();
        assert_eq!(b.post.get("post_streams_l_mode"), Some(2.));
        b.post.set("post_streams_l_shape", 13.).unwrap();
        b.post.set("post_streams_r_shape", 87.).unwrap();
        b.post.set("post_streams_excite", 31.).unwrap();
        let encoded = b.encode();
        assert_eq!(encoded["post_fx"].as_object().unwrap().len(), 23);
        assert_eq!(encoded["post_breathe"].as_object().unwrap().len(), 2);
        assert_eq!(
            crate::resonator::Shared::recall(&encoded, &Default::default()).unwrap(),
            b
        );
        assert_eq!(b.post.get("post_streams_l_shape"), Some(13.));
        assert_eq!(
            b.post.get("post_streams_r_shape"),
            Some(87.),
            "global timing knobs remain distinct"
        );
        let mut invalid = encoded.clone();
        invalid["post_fx"]["post_streams_r_mode"] = json!(1);
        assert!(crate::resonator::Shared::recall(&invalid, &Default::default()).is_err());
        invalid = encoded.clone();
        invalid["post_breathe"]["post_streams_excite"] = json!(37);
        assert!(crate::resonator::Shared::recall(&invalid, &Default::default()).is_err());
        let mut old = encoded;
        old["post_fx"]["post_streams_l_shape"] = json!(50);
        old["post_fx"]["post_streams_r_shape"] = json!(50);
        old.as_object_mut().unwrap().remove("post_breathe");
        let defaults = crate::resonator::Shared::recall(&old, &Default::default()).unwrap();
        assert_eq!(defaults.post.get("post_streams_link"), Some(0.));
        assert_eq!(defaults.post.get("post_streams_excite"), Some(24.));
        old["post_fx"]["post_streams_l_amount"] = json!(61);
        let custom = crate::resonator::Shared::recall(&old, &Default::default()).unwrap();
        assert_eq!(
            custom.post.get("post_streams_excite"),
            Some(0.),
            "authored old gated settings retain unity excitation"
        );
        assert_eq!(custom.post.get("post_streams_l_amount"), Some(61.));
    }
    #[test]
    fn dynamics_modes_use_audible_defaults_and_preserve_custom_values() {
        for channel in ["l", "r"] {
            let mode = format!("post_streams_{channel}_mode");
            let amount = format!("post_streams_{channel}_amount");
            let curve = format!("post_streams_{channel}_curve");
            let mut b = Bank::default();
            b.set(&mode, 1.).unwrap();
            assert_eq!((b.get(&amount), b.get(&curve)), (Some(75.), Some(0.)));
            b.set(&mode, 2.).unwrap();
            assert_eq!((b.get(&amount), b.get(&curve)), (Some(75.), Some(0.)));
            b.set(&mode, 0.).unwrap();
            assert_eq!((b.get(&amount), b.get(&curve)), (Some(25.), Some(100.)));
            b.set(&amount, 61.).unwrap();
            b.set(&curve, 37.).unwrap();
            b.set(&mode, 1.).unwrap();
            assert_eq!((b.get(&amount), b.get(&curve)), (Some(61.), Some(37.)));
        }
    }
    #[test]
    fn legacy_closed_dynamics_defaults_migrate_without_changing_authored_settings() {
        let mut value = crate::resonator::Shared::default().encode();
        value.as_object_mut().unwrap().remove("post_grime");
        value["post_fx"]["post_streams_l_mode"] = json!(1);
        value["post_fx"]["post_streams_r_mode"] = json!(2);
        value["post_fx"]["post_streams_r_amount"] = json!(61);
        let b = crate::resonator::Shared::recall(&value, &Default::default())
            .unwrap()
            .post;
        assert_eq!(b.get("post_streams_l_amount"), Some(75.));
        assert_eq!(b.get("post_streams_l_curve"), Some(0.));
        assert_eq!(b.get("post_streams_r_amount"), Some(61.));
        assert_eq!(b.get("post_streams_r_curve"), Some(100.));
        let mut shared = crate::resonator::Shared::default();
        shared.post = b;
        shared.post.set("post_noise_tone", 13.).unwrap();
        let saved = shared.encode();
        assert_eq!(saved["post_fx"].as_object().unwrap().len(), 23);
        assert_eq!(saved["post_bands"].as_object().unwrap().len(), 11);
        assert!(saved["post_fx"].get("post_noise_tone").is_none());
        assert!(saved["post_bands"].get("post_noise_tone").is_none());
        assert_eq!(
            crate::resonator::Shared::recall(&saved, &Default::default()).unwrap(),
            shared
        );
    }
    #[test]
    fn old_performances_stay_dry_and_new_stereo_settings_recall() {
        let mut old = crate::resonator::Shared::default().encode();
        old.as_object_mut().unwrap().remove("post_fx");
        let recalled = crate::resonator::Shared::recall(&old, &Default::default()).unwrap();
        assert!(!recalled.post.enabled());
        assert_eq!(recalled.post.get("post_streams_l_mode"), Some(0.));
        assert_eq!(recalled.post.get("post_streams_r_mode"), Some(0.));
        let mut shared = recalled;
        shared.post.set("post_streams_enabled", 1.).unwrap();
        shared.post.set("post_streams_r_mode", 2.).unwrap();
        shared.post.set("post_streams_r_level", 37.).unwrap();
        shared.post.set("post_delay_time", 735.).unwrap();
        shared.post.set("post_bands_enabled", 1.).unwrap();
        shared.post.set("post_band2_resonance", 83.).unwrap();
        let encoded = shared.encode();
        assert!(
            encoded["post_fx"]
                .as_object()
                .unwrap()
                .keys()
                .all(|id| IDS[..23].contains(&id.as_str())),
            "ABI5 parser must retain the known effects"
        );
        let legacy = Bank::parse(&encoded["post_fx"]).unwrap();
        assert_eq!(legacy.get("post_delay_time"), Some(735.));
        assert_eq!(legacy.get("post_bands_enabled"), Some(0.));
        let result = crate::resonator::Shared::recall(&encoded, &Default::default()).unwrap();
        assert_eq!(result, shared);
        assert_eq!(result.post.get("post_streams_l_level"), Some(100.));
        assert_eq!(result.post.get("post_streams_r_level"), Some(37.));
        let mut invalid = encoded;
        invalid["post_fx"]["post_delay_feedback"] = json!(100.);
        assert!(crate::resonator::Shared::recall(&invalid, &Default::default()).is_err());
        assert_eq!(std::mem::size_of::<Raw>(), RAW_WORDS * 4);
    }
}
