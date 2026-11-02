//! Relative performance controls. Saved state contains bases and configuration;
//! oscillator phase and effective values belong only to the running controller.
use crate::device::abi::Ipc;
use serde_json::{json, Value};
pub const KEY: &str = "gr1_ui_macros";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target(pub usize);
const TARGETS: [(&str, &str, f32, f32, f32, &str); 9] = [
    ("position", "Position", 0., 100., 0.1, "%"),
    ("size", "Grain Size", 5., 5000., 1., "ms"),
    ("spray", "Spray", 0., 100., 0.1, "%"),
    ("density", "Density", 0.1, 1000., 0.1, "/s"),
    ("scan", "Scan", -2., 2., 0.01, "x"),
    ("pan_spray", "Pan Spray", 0., 100., 0.1, "%"),
    ("cutoff", "Cutoff", 0., 20000., 10., "Hz"),
    ("resonance", "Resonance", 0., 100., 1., "%"),
    ("pitch", "Pitch", -12., 12., 0.01, "st"),
];
impl Target {
    pub const COUNT: usize = TARGETS.len();
    pub fn id(self) -> &'static str {
        TARGETS[self.0].0
    }
    pub fn name(self) -> &'static str {
        TARGETS[self.0].1
    }
    pub fn range(self) -> (f32, f32, f32) {
        let s = TARGETS[self.0];
        (s.2, s.3, s.4)
    }
    pub fn text(self, v: f32) -> String {
        let s = TARGETS[self.0];
        format!("{:.*} {}", if s.4 < 1. { 2 } else { 0 }, v, s.5)
    }
    /// Native virtual pot identities after map_virtual_pots (pinned 3.4.4).
    pub fn from_pot(pot: i32) -> Option<Self> {
        [21, 9, 8, 10, 13, 15, 38, 39, 11]
            .iter()
            .position(|p| *p == pot)
            .map(Self)
    }
    pub fn pot(self) -> i32 {
        [21, 9, 8, 10, 13, 15, 38, 39, 11][self.0]
    }
    /// The native positive Scan curve changes while sampling to a patch.
    /// Invert its second dead zone around 1x before the ordinary Scan curve.
    pub fn scan_pickup_base(value: f32, live: bool) -> f32 {
        if !live || value <= 0. {
            value
        } else if value < 1. {
            ((value - 1. / 7.) * 14. / 15.).max(0.)
        } else if value == 1. {
            1.
        } else {
            (value + 0.5) / 1.25
        }
    }
    /// Inverse of the stock physical curves, in MCU ADC units (6..1006).
    /// Macros use canonical bases here, never their changing LFO output.
    pub fn pickup_raw(self, value: f32) -> i32 {
        let x = match self.0 {
            0 | 5 => value / 100.,
            1 => ((value.max(0.) / 5000. + (-10f32).exp()).ln() + 10.) / 10.,
            2 | 7 => (value.max(0.) / 100.).cbrt(),
            3 => (value.max(0.) / 1024.).cbrt(),
            4 | 8 => {
                let v = if self.0 == 4 { value / 2. } else { value / 12. };
                if v == 0. {
                    0.5
                } else {
                    (1. + v.signum() * (0.1 + v.abs() * 0.9)) / 2.
                }
            }
            6 => (value.max(0.) / 20000.).cbrt(),
            _ => unreachable!(),
        };
        (6. + 1000. * x.clamp(0., 1.)).round() as i32
    }
    /// Disposable desktop substitute for the original parameter handler.
    pub fn knob_value(self, raw: i32) -> f32 {
        let adc = (((raw - 6) as f32 * 1023. / 1000.).round()).clamp(0., 1023.);
        let x = adc / 1023.;
        match self.0 {
            0 | 5 => x * 100.,
            1 => 5000. * ((10. * x - 10.).exp() - (-10f32).exp()),
            2 | 7 => 100. * x.powi(3),
            3 => 1024. * x.powi(3),
            4 | 8 => {
                let n = 2. * x - 1.;
                n.signum() * ((n.abs() - 0.1).max(0.) / 0.9) * if self.0 == 4 { 2. } else { 12. }
            }
            6 => 20000. * x.powi(3),
            _ => unreachable!(),
        }
    }
    // Native Patch setter units, distinct from panel units.
    pub fn to_native(self, value: f32) -> f32 {
        match self.0 {
            0 | 2 | 5 | 7 => value / 100.,
            1 => value / 1000.,
            8 => 2f32.powf(value / 12.),
            _ => value,
        }
    }
    pub fn from_native(self, value: f32) -> f32 {
        match self.0 {
            0 | 2 | 5 | 7 => value * 100.,
            1 => value * 1000.,
            8 => value.log2() * 12.,
            _ => value,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mapping {
    pub target: Option<Target>,
    pub amount: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lfo {
    pub enabled: bool,
    pub rate: f32,
    pub shape: usize,
    pub depth: f32,
    pub seed: u32,
}
impl Default for Lfo {
    fn default() -> Self {
        Self {
            enabled: false,
            rate: 0.2,
            shape: 0,
            depth: 50.,
            seed: 0,
        }
    }
}
pub const RANDOM_SHAPE: usize = 5;
pub const RANDOM_STEPS: usize = 8;
pub const SHAPES: [&str; 6] = [
    "Sine",
    "Triangle",
    "Ramp up",
    "Ramp down",
    "Square",
    "Random",
];
impl Lfo {
    pub fn regenerate(&mut self) {
        self.seed = self.seed.wrapping_add(1);
    }
    pub fn wave(&self, seconds: f64, source: usize) -> f32 {
        let phase = (seconds * self.rate as f64).rem_euclid(1.);
        let p = phase as f32;
        match self.shape {
            1 => 1. - 4. * (p - 0.5).abs(),
            2 => p * 2. - 1.,
            3 => 1. - p * 2.,
            4 => {
                if p < 0.5 {
                    1.
                } else {
                    -1.
                }
            }
            RANDOM_SHAPE => {
                // One seeded loop, independent of cycle count and UI polling.
                let step = (phase * RANDOM_STEPS as f64).floor() as u64;
                let mut x = step
                    .wrapping_add((source as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15))
                    .wrapping_add((self.seed as u64).wrapping_mul(0xd1b54a32d192ed03));
                x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
                x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
                x ^= x >> 31;
                ((x >> 40) as f32 / 16777215.) * 2. - 1.
            }
            _ => (p * std::f32::consts::TAU).sin(),
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Macro {
    pub value: f32,
    pub bipolar: bool,
    pub routes: [Mapping; 4],
    pub lfo: Lfo,
}
impl Macro {
    pub fn minimum(&self) -> f32 {
        if self.bipolar {
            -100.
        } else {
            0.
        }
    }
    pub fn fraction(&self, value: f32) -> f32 {
        ((value - self.minimum()) / (100. - self.minimum())).clamp(0., 1.)
    }
    pub fn fader_value(&self, percent: f32) -> f32 {
        if self.bipolar {
            percent * 2. - 100.
        } else {
            percent
        }
    }
    pub fn percent(&self, value: f32) -> String {
        if self.bipolar {
            format!("{value:+.0}%")
        } else {
            format!("{value:.0}%")
        }
    }
    pub fn toggle_polarity(&mut self) {
        self.bipolar = !self.bipolar;
        self.value = self.value.clamp(self.minimum(), 100.);
    }
    pub fn output(&self, seconds: f64, source: usize) -> f32 {
        (self.value
            + if self.lfo.enabled {
                self.lfo.wave(seconds, source) * self.lfo.depth
            } else {
                0.
            })
        .clamp(self.minimum(), 100.)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bank(pub [Macro; 4]);
impl Bank {
    pub fn offsets(&self, seconds: f64, slot: usize) -> [f32; Target::COUNT] {
        let mut out = [0.; Target::COUNT];
        for (source, m) in self.0.iter().enumerate() {
            let output = m.output(seconds, slot * 4 + source);
            for r in &m.routes {
                if let Some(t) = r.target {
                    out[t.0] += r.amount * output / 100.;
                }
            }
        }
        out
    }
    pub fn encode(&self) -> String {
        let version = if self
            .0
            .iter()
            .any(|m| m.lfo.shape == RANDOM_SHAPE || m.lfo.seed != 0)
        {
            3
        } else if self.0.iter().any(|m| m.bipolar) {
            2
        } else {
            1
        };
        json!({"version":version,"macros":self.0.iter().map(|m| json!({"value":m.value,"bipolar":m.bipolar,"lfo":{"enabled":m.lfo.enabled,"rate":m.lfo.rate,"shape":m.lfo.shape,"depth":m.lfo.depth,"seed":m.lfo.seed},"routes":m.routes.iter().map(|r| json!({"target":r.target.map(Target::id),"amount":r.amount})).collect::<Vec<_>>()})).collect::<Vec<_>>()}).to_string()
    }
    pub fn decode(text: &str) -> Self {
        Self::parse(text).unwrap_or_default()
    }
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.is_empty() {
            return Ok(Self::default());
        }
        if text.len() > 8192 {
            return Err("Macro metadata is too large".into());
        }
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if !matches!(v["version"].as_u64(), Some(1 | 2 | 3)) {
            return Err("Unknown macro version".into());
        }
        let entries = v["macros"]
            .as_array()
            .filter(|a| a.len() == 4)
            .ok_or("Expected four macros")?;
        let mut bank = Self::default();
        for (m, entry) in bank.0.iter_mut().zip(entries) {
            m.bipolar = match entry.get("bipolar") {
                None => false,
                Some(v) => v.as_bool().ok_or("Invalid macro polarity")?,
            };
            m.value = number(&entry["value"], m.minimum(), 100.)?;
            let l = &entry["lfo"];
            m.lfo = Lfo {
                enabled: l["enabled"].as_bool().ok_or("Invalid LFO enable")?,
                rate: number(&l["rate"], 0.01, 5.)?,
                shape: l["shape"]
                    .as_u64()
                    .filter(|n| *n < SHAPES.len() as u64)
                    .ok_or("Invalid LFO shape")? as usize,
                depth: number(&l["depth"], 0., 100.)?,
                seed: match l.get("seed") {
                    None => 0,
                    Some(value) => value
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or("Invalid random seed")?,
                },
            };
            let routes = entry["routes"]
                .as_array()
                .filter(|a| a.len() == 4)
                .ok_or("Expected four routes")?;
            let mut used = Vec::new();
            for (r, row) in m.routes.iter_mut().zip(routes) {
                r.target = if row["target"].is_null() {
                    None
                } else {
                    let id = row["target"].as_str().ok_or("Invalid target")?;
                    let t = Target(
                        TARGETS
                            .iter()
                            .position(|s| s.0 == id)
                            .ok_or("Unknown macro target")?,
                    );
                    if used.contains(&t) {
                        return Err("Duplicate macro target".into());
                    }
                    used.push(t);
                    Some(t)
                };
                let limit = r
                    .target
                    .map(|t| {
                        let (a, b, _) = t.range();
                        b - a
                    })
                    .unwrap_or(0.);
                r.amount = number(&row["amount"], -limit, limit)?;
            }
        }
        Ok(bank)
    }
}
fn number(v: &Value, lo: f32, hi: f32) -> Result<f32, String> {
    let n = v.as_f64().ok_or("Expected a macro number")? as f32;
    if n.is_finite() && (lo..=hi).contains(&n) {
        Ok(n)
    } else {
        Err("Invalid macro number".into())
    }
}

/// Canonical parameter bases and the exact last native write. A changed native
/// value is a knob/MIDI edit of the base, never an offset to the previous frame.
#[derive(Clone, Default)]
pub struct Runtime {
    base: [f32; Target::COUNT],
    applied: [Option<f32>; Target::COUNT],
}
impl Runtime {
    pub fn observe(&mut self, raw: [f32; Target::COUNT]) {
        for (i, v) in raw.into_iter().enumerate() {
            if v.is_finite() && self.applied[i].map(f32::to_bits) != Some(v.to_bits()) {
                self.base[i] = v;
                self.applied[i] = None;
            }
        }
    }
    pub fn base(&self) -> [f32; Target::COUNT] {
        self.base
    }
    pub fn desired(&self, offsets: [f32; Target::COUNT]) -> [f32; Target::COUNT] {
        std::array::from_fn(|i| {
            let t = Target(i);
            let offset = offsets[i];
            if offset == 0. {
                self.base[i]
            } else {
                let (lo, hi, _) = t.range();
                t.to_native((t.from_native(self.base[i]) + offset).clamp(lo, hi))
            }
        })
    }
    pub fn wrote(&mut self, i: usize, value: f32) {
        self.applied[i] = Some(value);
    }
    pub fn strip(&self, state: &mut Ipc) {
        // Preserve exact native base bits, including legacy values outside UI ranges.
        state.sample_pos = self.base[0];
        state.grain_size = self.base[1];
        state.grain_spray = self.base[2];
        state.grain_dens = self.base[3];
        state.grain_scan = self.base[4];
        state.grain_panspray = self.base[5];
        state.cutoff = self.base[6];
        state.resonance = self.base[7];
        state.sample_tune = self.base[8];
    }
    pub fn reset(&mut self) {
        self.applied = [None; Target::COUNT];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn random_holds_each_step_and_repeats_the_seeded_loop_without_polling_state() {
        let l = Lfo {
            enabled: true,
            shape: RANDOM_SHAPE,
            rate: 2.,
            depth: 100.,
            seed: 0,
        };
        let held = l.wave(0., 0);
        for time in [0.001, 0.01, 0.03, 0.062499] {
            assert_eq!(l.wave(time, 0), held);
        }
        assert_ne!(l.wave(0.0625, 0), held);
        assert_eq!(l.wave(0.0625, 0), l.wave(0.124999, 0));
        for source in 0..128 {
            for step in 0..RANDOM_STEPS {
                let time = (step as f64 + 0.5) / (2. * RANDOM_STEPS as f64);
                let value = l.wave(time, source);
                assert!((-1. ..=1.).contains(&value));
                for cycle in [-10., -1., 0., 1., 1000.] {
                    assert_eq!(l.wave(time + cycle / 2., source), value);
                }
            }
        }
        let mut bank = Bank::default();
        for (i, m) in bank.0.iter_mut().enumerate() {
            m.bipolar = true;
            m.lfo = l;
            m.routes[0] = Mapping {
                target: Some(Target(i)),
                amount: 1.,
            };
        }
        let a = bank.offsets(0.01, 0);
        assert_eq!(
            bank.offsets(0.03, 0),
            a,
            "rendering/polling cannot advance randomness"
        );
        assert_ne!(bank.offsets(0.07, 0), a);
        assert_eq!(bank.offsets(0.51, 0), a, "the complete pattern repeats");
        assert_ne!(
            bank.offsets(0.01, 1),
            a,
            "different patch slots have independent sequences"
        );
        for i in 0..4 {
            for j in i + 1..4 {
                assert_ne!(a[i], a[j]);
            }
        }
        for m in &mut bank.0 {
            m.bipolar = false;
            m.value = 50.;
            m.lfo.depth = 50.;
        }
        for cycle in 0..100 {
            assert!(bank.offsets(cycle as f64 / 2., 0)[..4]
                .iter()
                .all(|v| (0. ..=1.).contains(v)));
        }
        assert_eq!(Bank::parse(&bank.encode()).unwrap(), bank);
    }

    #[test]
    fn regenerate_changes_only_the_pattern_and_seed_survives_shape_and_rate_changes() {
        let mut l = Lfo {
            enabled: true,
            shape: RANDOM_SHAPE,
            rate: 1.,
            depth: 25.,
            ..Lfo::default()
        };
        let pattern = |l: Lfo| {
            std::array::from_fn::<_, RANDOM_STEPS, _>(|step| {
                l.wave((step as f64 + 0.5) / RANDOM_STEPS as f64 / l.rate as f64, 0)
            })
        };
        let original = l;
        let a = pattern(l);
        l.regenerate();
        assert_ne!(pattern(l), a);
        assert_eq!(
            Lfo {
                seed: original.seed,
                ..l
            },
            original
        );
        let b = pattern(l);
        l.rate = 0.5;
        assert_eq!(pattern(l), b, "rate changes timing, not the sequence");
        l.shape = 0;
        l.shape = RANDOM_SHAPE;
        assert_eq!(pattern(l), b);
        l.seed = u32::MAX;
        l.regenerate();
        assert_eq!(l.seed, 0);
    }

    #[test]
    fn legacy_random_metadata_gets_a_stable_seed_and_invalid_seeds_are_rejected() {
        let mut bank = Bank::default();
        bank.0[0].lfo.shape = RANDOM_SHAPE;
        let mut legacy: Value = serde_json::from_str(&bank.encode()).unwrap();
        for version in [1, 2] {
            legacy["version"] = json!(version);
            for m in legacy["macros"].as_array_mut().unwrap() {
                m["lfo"].as_object_mut().unwrap().remove("seed");
            }
            assert_eq!(Bank::parse(&legacy.to_string()).unwrap(), bank);
        }
        for seed in [
            json!(-1),
            json!(1.5),
            json!("new"),
            json!(4294967296u64),
            Value::Null,
        ] {
            legacy["macros"][0]["lfo"]["seed"] = seed;
            assert!(Bank::parse(&legacy.to_string()).is_err());
        }
        bank.0[0].lfo.seed = u32::MAX;
        bank.0[0].lfo.shape = 0;
        assert_eq!(
            Bank::parse(&bank.encode()).unwrap(),
            bank,
            "keep the seed while using another shape"
        );
    }

    #[test]
    fn bipolar_movement_is_relative_to_the_latest_base_and_legacy_stays_unipolar() {
        let mut bank = Bank::default();
        bank.0[0].bipolar = true;
        bank.0[0].routes[0] = Mapping {
            target: Some(Target(1)),
            amount: 200.,
        };
        bank.0[0].routes[1] = Mapping {
            target: Some(Target(8)),
            amount: -4.,
        };
        let mut raw = [0.; 9];
        raw[1] = 0.300;
        raw[8] = 1.;
        let mut runtime = Runtime::default();
        runtime.observe(raw);
        for (value, size, pitch) in [(-100., 0.100, 4.), (0., 0.300, 0.), (100., 0.500, -4.)] {
            bank.0[0].value = value;
            let offsets = bank.offsets(0., 0);
            assert_eq!(offsets[8], pitch);
            assert!((runtime.desired(offsets)[1] - size).abs() < 1e-6);
        }
        bank.0[0].value = -50.;
        runtime.wrote(1, 0.200);
        raw[1] = 0.450; // an actual new knob base, rather than the last host output
        runtime.observe(raw);
        assert!((runtime.desired(bank.offsets(0., 0))[1] - 0.350).abs() < 1e-6);
        bank.0[0].value = 0.;
        assert_eq!(runtime.desired(bank.offsets(0., 0))[1], 0.450);
        bank.0[0].lfo = Lfo {
            enabled: true,
            rate: 1.,
            shape: 0,
            depth: 100.,
            ..Lfo::default()
        };
        assert!((bank.0[0].output(0.25, 0) - 100.).abs() < 1e-4);
        assert!((bank.0[0].output(0.75, 0) + 100.).abs() < 1e-4);
        let mut legacy: Value = serde_json::from_str(&Bank::default().encode()).unwrap();
        for m in legacy["macros"].as_array_mut().unwrap() {
            m.as_object_mut().unwrap().remove("bipolar");
        }
        assert_eq!(Bank::parse(&legacy.to_string()).unwrap(), Bank::default());
        legacy["macros"][0]["bipolar"] = json!("yes");
        assert!(Bank::parse(&legacy.to_string()).is_err());
    }

    #[test]
    fn offsets_add_and_native_edits_move_the_base_without_drift() {
        let mut bank = Bank::default();
        bank.0[0].value = 50.;
        bank.0[0].routes[0] = Mapping {
            target: Some(Target(1)),
            amount: 200.,
        };
        bank.0[1].value = 25.;
        bank.0[1].routes[0] = Mapping {
            target: Some(Target(1)),
            amount: -100.,
        };
        let mut raw = [0.; 9];
        raw[1] = 0.180;
        raw[8] = 1.;
        let mut runtime = Runtime::default();
        runtime.observe(raw);
        let mut out = runtime.desired(bank.offsets(0., 0));
        assert!((out[1] - 0.255).abs() < 1e-6);
        for _ in 0..1000 {
            runtime.wrote(1, out[1]);
            raw[1] = out[1];
            runtime.observe(raw);
            out = runtime.desired(bank.offsets(0., 0));
            assert!((out[1] - 0.255).abs() < 1e-6, "offsets must not accumulate");
        }
        raw[1] = 0.300;
        runtime.observe(raw); // real knob/MIDI write, not a host output
        assert!((runtime.desired(bank.offsets(0., 0))[1] - 0.375).abs() < 1e-6);
        assert_eq!(
            runtime.desired([0.; 9])[1],
            0.300,
            "zero restores the NEW base"
        );
        let mut state = Ipc::default();
        runtime.strip(&mut state);
        assert_eq!(
            state.grain_size, 0.300,
            "save/readout sees base, never effective"
        );
    }
    #[test]
    fn saturation_is_reversible_and_legacy_zero_survives() {
        let mut raw = [0.; 9];
        raw[0] = 0.9;
        raw[8] = 1.;
        let mut runtime = Runtime::default();
        runtime.observe(raw);
        let mut offsets = [0.; 9];
        offsets[0] = 50.;
        offsets[1] = 100.;
        offsets[8] = 24.;
        let out = runtime.desired(offsets);
        assert_eq!(out[0], 1.);
        assert_eq!(out[8], 2.);
        for i in [0, 1, 8] {
            runtime.wrote(i, out[i]);
            raw[i] = out[i];
        }
        runtime.observe(raw);
        assert_eq!(runtime.desired([0.; 9])[0], 0.9);
        assert_eq!(
            runtime.desired([0.; 9])[1],
            0.,
            "unmapped legacy size is exact"
        );
    }
    #[test]
    fn independent_lfos_animate_positions_without_changing_saved_values() {
        let mut bank = Bank::default();
        for (i, m) in bank.0.iter_mut().enumerate() {
            m.value = 50.;
            m.lfo = Lfo {
                enabled: true,
                rate: 0.25 * (i + 1) as f32,
                shape: 0,
                depth: 50.,
                ..Lfo::default()
            };
        }
        let saved = bank.encode();
        assert_eq!(bank.0[0].output(1., 0), 100.);
        assert!((bank.0[1].output(1., 1) - 50.).abs() < 1e-4);
        for i in 0..10000 {
            for m in &bank.0 {
                assert!((0. ..=100.).contains(&m.output(i as f64 / 30., 0)));
            }
        }
        assert_eq!(bank.encode(), saved);
        assert_eq!(Bank::parse(&saved).unwrap(), bank);
        for shape in 0..SHAPES.len() {
            let l = Lfo {
                shape,
                ..Lfo::default()
            };
            for i in 0..1000 {
                assert!((-1.00001..=1.00001).contains(&l.wave(i as f64 / 97., 0)));
            }
        }
    }
    #[test]
    fn optional_metadata_is_validated_before_it_can_control_sound() {
        let bank = Bank::default();
        let mut value: Value = serde_json::from_str(&bank.encode()).unwrap();
        assert_eq!(Bank::decode(""), bank);
        assert_eq!(Bank::decode("bad"), bank);
        value["macros"][0]["lfo"]["rate"] = json!(5000);
        assert!(Bank::parse(&value.to_string()).is_err());
        value = serde_json::from_str(&bank.encode()).unwrap();
        value["macros"][0]["routes"][0] = json!({"target":"cutoff","amount":-1500.});
        let mut valid = Bank::parse(&value.to_string()).unwrap();
        assert_eq!(valid.0[0].routes[0].amount, -1500.);
        valid.0[0].bipolar = true;
        valid.0[0].value = -25.;
        valid.0[0].lfo.enabled = true;
        valid.0[0].lfo.shape = RANDOM_SHAPE;
        valid.0[0].lfo.seed = 419;
        assert_eq!(
            serde_json::from_str::<Value>(&valid.encode()).unwrap()["version"],
            3
        );
        let mut doc = crate::device::storage::Document::defaults("patch");
        doc.put(KEY, valid.encode());
        let state = doc.ipc().unwrap();
        doc.update(&state);
        assert_eq!(
            Bank::decode(doc.text(KEY)),
            valid,
            "stock-format updates retain configuration"
        );
        let dir = std::env::temp_dir().join(format!("gr1-macros-roundtrip-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("relative.grp");
        doc.save(&path, "gr-1 patch").unwrap();
        let loaded = crate::device::storage::Document::patch(&path).unwrap();
        assert_eq!(
            Bank::decode(loaded.text(KEY)),
            valid,
            "disk GRP round-trip retains all mappings and LFO settings"
        );
        assert_eq!(
            loaded.ipc().unwrap(),
            state,
            "macro metadata never rewrites base fields"
        );
        std::fs::remove_dir_all(&dir).unwrap();
        value["macros"][0]["routes"][1] = value["macros"][0]["routes"][0].clone();
        assert!(Bank::parse(&value.to_string()).is_err());
    }
}
