//! Shared controls for the audio-owned original Tides/Marbles sources.
use serde_json::{json, Value};
pub const LEGACY_ROUTE_COUNT: usize = 8;
pub const LEGACY_ROUTE_CAPACITY: usize = 8 * 7;
pub const TARGET_COUNT: usize = 7 + crate::post_fx::MOD_IDS.len();
pub const PAIR_COUNT: usize = 8 * TARGET_COUNT;
// New source/control pairs plus the retained legacy indexed rows. Older files
// can repeat pairs in those rows; keep their arithmetic order and sound.
pub const ROUTE_CAPACITY: usize = PAIR_COUNT + LEGACY_ROUTE_CAPACITY;
pub fn target_id(target: usize) -> Option<&'static str> {
    crate::resonator::MOD_IDS.get(target).copied().or_else(|| {
        target
            .checked_sub(7)
            .and_then(|n| crate::post_fx::MOD_IDS.get(n).copied())
    })
}
pub fn target_index(id: &str) -> Option<usize> {
    (0..TARGET_COUNT).find(|t| target_id(*t) == Some(id))
}
pub fn target_name(target: usize) -> &'static str {
    if target < 7 {
        [
            "Pitch",
            "Structure",
            "Brightness",
            "Damping",
            "Position",
            "Mix",
            "Width",
        ][target]
    } else {
        crate::post_fx::MOD_NAMES[target - 7]
    }
}
pub fn target_range(target: usize) -> (f32, f32, f32) {
    if target == 0 {
        (24., 96., 0.1)
    } else if target < 7 {
        (0., 100., 1.)
    } else {
        crate::post_fx::range(crate::post_fx::MOD_INDICES[target - 7])
    }
}
pub fn target_unit(target: usize) -> &'static str {
    if target == 0 {
        "st"
    } else if target == 18 {
        "ms"
    } else if target == 35 {
        "dB"
    } else {
        "%"
    }
}
pub fn depth_limit(target: usize) -> f32 {
    if target >= TARGET_COUNT {
        return 0.;
    }
    let (lo, hi, _) = target_range(target);
    hi - lo
}
pub const RAW_WORDS: usize = 14 + ROUTE_CAPACITY * 3 + 3 + crate::follower::RAW_WORDS;
pub const SOURCES: [&str; 8] = [
    "Tides 1",
    "Tides 2",
    "Tides 3",
    "Tides 4",
    "Marbles X1",
    "Marbles X2",
    "Marbles X3",
    "Marbles Y",
];
// Display labels are separate: SOURCES above is a saved-metadata vocabulary.
pub const SOURCE_LABELS: [&str; 8] = [
    "Drift 1",
    "Drift 2",
    "Drift 3",
    "Drift 4",
    "Scatter X1",
    "Scatter X2",
    "Scatter X3",
    "Scatter Y",
];
pub const TRIGGER_SOURCES: [&str; 3] = ["Marbles T1", "Marbles T2", "Marbles T3"];
pub const IDS: [&str; 14] = [
    "motion_tides_enabled",
    "motion_tides_rate",
    "motion_tides_slope",
    "motion_tides_shape",
    "motion_tides_smooth",
    "motion_tides_shift",
    "motion_marbles_enabled",
    "motion_marbles_rate",
    "motion_marbles_bias",
    "motion_marbles_spread",
    "motion_marbles_steps",
    "motion_marbles_loop",
    "motion_marbles_length",
    "motion_marbles_jitter",
];
pub const MOD_INDICES: [usize; 12] = [1, 2, 3, 4, 5, 7, 8, 9, 10, 11, 12, 13];
pub const LABELS: [&str; 14] = [
    "Enabled",
    "Rate",
    "Slope",
    "Shape",
    "Smoothness",
    "Shift",
    "Enabled",
    "Rate",
    "Bias",
    "Spread",
    "Steps",
    "Loop",
    "Length",
    "Jitter",
];
pub const DEFAULTS: [f32; 14] = [
    0., 0.2, 50., 50., 50., 72., 0., 2., 50., 65., 35., 0., 8., 8.,
];
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Route {
    pub source: u32,
    pub target: u32,
    pub amount: f32,
}
impl Default for Route {
    fn default() -> Self {
        Self {
            source: 8,
            target: TARGET_COUNT as u32,
            amount: 0.,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub enabled: u32,
    pub seed: u32,
    pub tides_hz: f32,
    pub slope: f32,
    pub shape: f32,
    pub smoothness: f32,
    pub shift: f32,
    pub marbles_hz: f32,
    pub bias: f32,
    pub spread: f32,
    pub steps: f32,
    pub deja_vu: f32,
    pub jitter: f32,
    pub length: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Raw {
    pub envelope: crate::follower::Raw,
    pub settings: Settings,
    pub routes: [Route; ROUTE_CAPACITY],
    pub trigger_mask: u32,
    pub excite_masks: [u32; 2],
}
impl Default for Raw {
    fn default() -> Self {
        Bank::default().raw([0.; 12])
    }
}
/// Sparse added-instance routes use stable graph IDs and canonical control names.
#[derive(Clone, Debug, PartialEq)]
pub struct InstanceRoute {
    pub node: u32,
    pub target: usize,
    pub source: usize,
    pub amount: f32,
}
pub fn instance_target(node: u32, target: usize) -> bool {
    (node == 2 && target < 7) || (node >= 9 && (36..40).contains(&target))
}
#[derive(Clone, Debug, PartialEq)]
pub struct Bank {
    pub envelope: crate::follower::Envelope,
    pub instances: Vec<InstanceRoute>,
    pub second_trigger_mask: u32,
    values: [f32; 14],
    pub seed: u32,
    pub routes: [Route; ROUTE_CAPACITY],
    pub trigger_mask: u32,
    pub excite_masks: [u32; 2],
}
impl Default for Bank {
    fn default() -> Self {
        Self {
            envelope: Default::default(),
            values: DEFAULTS,
            instances: vec![],
            second_trigger_mask: 0,
            seed: 0x4752314d,
            routes: [Route::default(); ROUTE_CAPACITY],
            trigger_mask: 0,
            excite_masks: [0; 2],
        }
    }
}
pub fn parameter_range(index: usize) -> (f32, f32, f32) {
    match index {
        0 | 6 => (0., 1., 1.),
        1 | 7 => (0.01, 10., 0.01),
        12 => (1., 16., 1.),
        _ => (0., 100., 1.),
    }
}
fn route_field(id: &str) -> Option<(usize, &str)> {
    let suffix = id.strip_prefix("motion_route_")?;
    let (row, field) = suffix.split_once('_')?;
    Some((
        row.parse::<usize>().ok().filter(|i| *i < ROUTE_CAPACITY)?,
        field,
    ))
}
pub fn supports(id: &str) -> bool {
    crate::follower::IDS.contains(&id)
        || IDS.contains(&id)
        || route_field(id).is_some_and(|(_, f)| matches!(f, "source" | "target" | "amount"))
}
impl Bank {
    pub fn get(&self, id: &str) -> Option<f32> {
        if let Some(v) = self.envelope.get(id) {
            return Some(v);
        }
        if let Some(i) = IDS.iter().position(|s| *s == id) {
            return Some(self.values[i]);
        }
        let (row, field) = route_field(id)?;
        let r = self.routes[row];
        match field {
            "source" => Some(if r.source < 8 {
                r.source as f32 + 1.
            } else {
                0.
            }),
            "target" => Some(if r.target < TARGET_COUNT as u32 {
                r.target as f32 + 1.
            } else {
                0.
            }),
            "amount" => Some(r.amount),
            _ => None,
        }
    }
    pub fn range(&self, id: &str) -> Option<(f32, f32, f32)> {
        if let Some(r) = crate::follower::range(id) {
            return Some(r);
        }
        if let Some(i) = IDS.iter().position(|s| *s == id) {
            return Some(parameter_range(i));
        }
        let (row, f) = route_field(id)?;
        Some(match f {
            "source" => (0., 8., 1.),
            "target" => (0., TARGET_COUNT as f32, 1.),
            "amount" => {
                let r = self.routes[row];
                let limit = depth_limit(r.target as usize);
                (-limit, limit, 1.)
            }
            _ => return None,
        })
    }
    pub fn set(&mut self, id: &str, value: f32) -> Result<(), String> {
        if crate::follower::IDS.contains(&id) {
            return self.envelope.set(id, value);
        }
        let (lo, hi, step) = self.range(id).ok_or("Unknown motion control")?;
        if !value.is_finite() || value < lo || value > hi {
            return Err("Invalid motion value".into());
        }
        if let Some(i) = IDS.iter().position(|s| *s == id) {
            self.values[i] = if step == 1. { value.round() } else { value };
            return Ok(());
        }
        let (row, field) = route_field(id).unwrap();
        let mut r = self.routes[row];
        match field {
            "source" => {
                r.source = if value < 1. {
                    8
                } else {
                    value.round() as u32 - 1
                }
            }
            "target" => {
                r.target = if value < 1. {
                    TARGET_COUNT as u32
                } else {
                    value.round() as u32 - 1
                };
                let limit = depth_limit(r.target as usize);
                r.amount = r.amount.clamp(-limit, limit);
            }
            "amount" => r.amount = value,
            _ => unreachable!(),
        }
        if row >= LEGACY_ROUTE_CAPACITY
            && r.source < 8
            && r.target < TARGET_COUNT as u32
            && r.amount != 0.
            && self.routes.iter().enumerate().any(|(i, other)| {
                i != row
                    && other.source == r.source
                    && other.target == r.target
                    && other.amount != 0.
            })
        {
            return Err("Duplicate all-control route".into());
        }
        self.routes[row] = r;
        Ok(())
    }
    pub fn depth(&self, target: usize, source: usize) -> f32 {
        self.routes
            .iter()
            .filter(|r| r.target as usize == target && r.source as usize == source)
            .map(|r| r.amount)
            .sum()
    }
    pub fn depths(&self, target: usize) -> [f32; 8] {
        let mut values = [0.; 8];
        for route in &self.routes {
            if route.target as usize == target && route.source < 8 {
                values[route.source as usize] += route.amount;
            }
        }
        values
    }
    pub fn source_depths(&self, source: usize) -> [f32; TARGET_COUNT] {
        let mut values = [0.; TARGET_COUNT];
        for route in &self.routes {
            if route.source as usize == source && route.target < TARGET_COUNT as u32 {
                values[route.target as usize] += route.amount;
            }
        }
        values
    }
    /// Edit a named source/destination pair across every supported control.
    /// Duplicate legacy pairs contribute their sum until deliberately edited.
    pub fn set_depth(&mut self, target: usize, source: usize, amount: f32) -> Result<(), String> {
        let limit = depth_limit(target);
        if target >= TARGET_COUNT || source >= 8 || !amount.is_finite() || amount.abs() > limit {
            return Err("Invalid modulation depth".into());
        }
        let slot = self
            .routes
            .iter()
            .position(|r| r.target as usize == target && r.source as usize == source)
            .or_else(|| {
                self.routes.iter().position(|r| {
                    r.source >= 8 || r.target >= TARGET_COUNT as u32 || r.amount == 0.
                })
            });
        if amount != 0. && slot.is_none() {
            return Err(format!(
                "All{} CV routes are used. Set one depth to0 to free a route.",
                ROUTE_CAPACITY
            ));
        }
        for r in &mut self.routes {
            if r.target as usize == target && r.source as usize == source {
                *r = Route::default();
            }
        }
        if amount != 0. {
            self.routes[slot.unwrap()] = Route {
                target: target as u32,
                source: source as u32,
                amount,
            };
        }
        Ok(())
    }
    pub fn instance_depth(&self, node: u32, target: usize, source: usize) -> f32 {
        self.instances
            .iter()
            .find(|r| r.node == node && r.target == target && r.source == source)
            .map_or(0., |r| r.amount)
    }
    pub fn set_instance_depth(
        &mut self,
        node: u32,
        target: usize,
        source: usize,
        amount: f32,
    ) -> Result<(), String> {
        if !instance_target(node, target)
            || source >= 8
            || !amount.is_finite()
            || amount.abs() > depth_limit(target)
        {
            return Err("Invalid instance modulation depth".into());
        }
        self.instances
            .retain(|r| !(r.node == node && r.target == target && r.source == source));
        if amount != 0. {
            self.instances.push(InstanceRoute {
                node,
                target,
                source,
                amount,
            });
        }
        self.instances.sort_by_key(|r| (r.node, r.target, r.source));
        Ok(())
    }
    pub fn remove_instance(&mut self, node: u32) {
        self.envelope.routes.retain(|r| r.node != node);
        self.instances.retain(|r| r.node != node);
    }
    pub fn regenerate(&mut self) {
        self.seed = self
            .seed
            .wrapping_mul(1664525)
            .wrapping_add(1013904223)
            .max(1);
    }
    pub fn encode(&self) -> Value {
        let encoded: Vec<_> = self
            .routes
            .iter()
            .take(LEGACY_ROUTE_CAPACITY)
            .map(|r| {
                let r = if r.target >= 7 && r.target < TARGET_COUNT as u32 {
                    Route::default()
                } else {
                    *r
                };
                json!({"source":if r.source<8 {Some(SOURCES[r.source as usize])} else {None},
            "target":target_id(r.target as usize),"amount":r.amount})
            })
            .collect();
        json!({"envelope":self.envelope.encode(),"instance_routes":self.instances.iter().map(|r| json!({"node":r.node,"target":target_id(r.target),"source":SOURCES[r.source],"amount":r.amount})).collect::<Vec<_>>(),
            "second_triggers":self.second_trigger_mask,"values":IDS.iter().zip(self.values).map(|(id,v)| (id.to_string(),json!(v))).collect::<serde_json::Map<_,_>>(),
            "seed":self.seed,"triggers":TRIGGER_SOURCES.iter().enumerate().filter(|(i,_)| self.trigger_mask & (1 << i) != 0).map(|(_,name)| *name).collect::<Vec<_>>(),
            "breathe_triggers":self.excite_masks.map(|mask| TRIGGER_SOURCES.iter().enumerate().filter(|(i,_)| mask & (1 << i) != 0).map(|(_,name)| *name).collect::<Vec<_>>()),
            "routes":&encoded[..LEGACY_ROUTE_COUNT],"extra_routes":&encoded[LEGACY_ROUTE_COUNT..],
            "post_routes":self.routes.iter().take(LEGACY_ROUTE_CAPACITY).enumerate().filter(|(_,r)|r.target>=7 && r.target<36).map(|(slot,r)|json!({"slot":slot,"source":SOURCES.get(r.source as usize),"target":target_id(r.target as usize),"amount":r.amount})).collect::<Vec<_>>(),
            "numberz_routes":self.routes.iter().take(LEGACY_ROUTE_CAPACITY).enumerate().filter(|(_,r)|r.target>=36 && r.target<TARGET_COUNT as u32).map(|(slot,r)|json!({"slot":slot,"source":SOURCES.get(r.source as usize),"target":target_id(r.target as usize),"amount":r.amount})).collect::<Vec<_>>(),
            "all_control_routes":self.routes.iter().enumerate().skip(LEGACY_ROUTE_CAPACITY).filter(|(_,r)|**r!=Route::default()).map(|(slot,r)|json!({"slot":slot,"source":SOURCES.get(r.source as usize),"target":target_id(r.target as usize),"amount":r.amount})).collect::<Vec<_>>()})
    }
    pub fn parse(value: &Value) -> Result<Self, String> {
        let mut bank = Self::default();
        if value.is_null() {
            return Ok(bank);
        }
        if let Some(routes) = value.get("instance_routes") {
            for r in routes.as_array().ok_or("Invalid instance routes")? {
                let node = r["node"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or("Invalid modulation node")?;
                let target = target_index(r["target"].as_str().ok_or("Invalid instance control")?)
                    .ok_or("Unknown instance control")?;
                let source = SOURCES
                    .iter()
                    .position(|s| Some(*s) == r["source"].as_str())
                    .ok_or("Unknown instance source")?;
                if bank
                    .instances
                    .iter()
                    .any(|r| r.node == node && r.target == target && r.source == source)
                {
                    return Err("Duplicate instance connection".into());
                }
                bank.set_instance_depth(
                    node,
                    target,
                    source,
                    r["amount"].as_f64().ok_or("Invalid instance depth")? as f32,
                )?;
            }
        }
        if let Some(mask) = value.get("second_triggers") {
            bank.second_trigger_mask =
                mask.as_u64()
                    .filter(|n| *n <= 7)
                    .ok_or("Invalid second trigger mask")? as u32;
        }
        bank.envelope = crate::follower::Envelope::parse(&value["envelope"])?;
        let values = value["values"]
            .as_object()
            .ok_or("Invalid motion controls")?;
        for (id, v) in values {
            if !IDS.contains(&id.as_str()) {
                return Err("Unknown motion parameter".into());
            }
            bank.set(id, v.as_f64().ok_or("Invalid motion number")? as f32)?;
        }
        bank.seed = value["seed"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .ok_or("Invalid motion seed")?;
        let routes = value["routes"]
            .as_array()
            .filter(|v| v.len() == LEGACY_ROUTE_COUNT)
            .ok_or("Expected eight motion routes")?;
        let extra = if value["extra_routes"].is_null() {
            &[][..]
        } else {
            value["extra_routes"]
                .as_array()
                .filter(|v| v.len() == LEGACY_ROUTE_CAPACITY - LEGACY_ROUTE_COUNT)
                .ok_or("Expected48 extended motion routes")?
                .as_slice()
        };
        for (i, v) in routes.iter().chain(extra).enumerate() {
            let s = if v["source"].is_null() {
                0
            } else {
                SOURCES
                    .iter()
                    .position(|s| Some(*s) == v["source"].as_str())
                    .ok_or("Unknown motion source")?
                    + 1
            };
            let t = if v["target"].is_null() {
                0
            } else {
                (0..TARGET_COUNT)
                    .position(|t| target_id(t) == v["target"].as_str())
                    .ok_or("Unknown motion destination")?
                    + 1
            };
            bank.set(&format!("motion_route_{i}_source"), s as f32)?;
            bank.set(&format!("motion_route_{i}_target"), t as f32)?;
            bank.set(
                &format!("motion_route_{i}_amount"),
                v["amount"].as_f64().ok_or("Invalid motion depth")? as f32,
            )?;
        }
        for key in ["post_routes", "numberz_routes"] {
            if let Some(routes) = value.get(key) {
                let routes = routes
                    .as_array()
                    .filter(|r| r.len() <= ROUTE_CAPACITY)
                    .ok_or("Invalid post-FX routes")?;
                let mut used = [false; ROUTE_CAPACITY];
                for route in routes {
                    let slot = route["slot"]
                        .as_u64()
                        .filter(|v| *v < LEGACY_ROUTE_CAPACITY as u64)
                        .ok_or("Invalid post-FX route slot")?
                        as usize;
                    if used[slot] || bank.routes[slot] != Route::default() {
                        return Err("Conflicting post-FX route slot".into());
                    }
                    used[slot] = true;
                    let source = if route["source"].is_null() {
                        8
                    } else {
                        SOURCES
                            .iter()
                            .position(|s| Some(*s) == route["source"].as_str())
                            .ok_or("Unknown post-FX source")?
                    };
                    let target =
                        target_index(route["target"].as_str().ok_or("Invalid post-FX target")?)
                            .filter(|t| *t >= 7)
                            .ok_or("Unknown post-FX destination")?;
                    let amount = route["amount"].as_f64().ok_or("Invalid post-FX depth")? as f32;
                    if !amount.is_finite() || amount.abs() > depth_limit(target) {
                        return Err("Invalid post-FX depth".into());
                    }
                    bank.routes[slot] = Route {
                        source: source as u32,
                        target: target as u32,
                        amount,
                    };
                }
            }
        }
        if let Some(routes) = value.get("all_control_routes") {
            let routes = routes.as_array().ok_or("Invalid all-control routes")?;
            let mut used = [false; ROUTE_CAPACITY];
            for route in routes {
                let slot = route["slot"]
                    .as_u64()
                    .filter(|n| (LEGACY_ROUTE_CAPACITY as u64..ROUTE_CAPACITY as u64).contains(n))
                    .ok_or("Invalid all-control route slot")? as usize;
                if used[slot] || bank.routes[slot] != Route::default() {
                    return Err("Conflicting all-control route slot".into());
                }
                used[slot] = true;
                let source = if route["source"].is_null() {
                    0
                } else {
                    SOURCES
                        .iter()
                        .position(|s| Some(*s) == route["source"].as_str())
                        .ok_or("Unknown all-control source")?
                        + 1
                };
                let target = if route["target"].is_null() {
                    0
                } else {
                    target_index(
                        route["target"]
                            .as_str()
                            .ok_or("Invalid all-control target")?,
                    )
                    .ok_or("Unknown all-control target")?
                        + 1
                };
                bank.set(&format!("motion_route_{slot}_source"), source as f32)?;
                bank.set(&format!("motion_route_{slot}_target"), target as f32)?;
                bank.set(
                    &format!("motion_route_{slot}_amount"),
                    route["amount"]
                        .as_f64()
                        .ok_or("Invalid all-control depth")? as f32,
                )?;
            }
        }
        if !value["triggers"].is_null() {
            for name in value["triggers"]
                .as_array()
                .ok_or("Invalid trigger routes")?
            {
                let lane = TRIGGER_SOURCES
                    .iter()
                    .position(|s| Some(*s) == name.as_str())
                    .ok_or("Unknown trigger source")?;
                bank.trigger_mask |= 1 << lane;
            }
        }
        if let Some(channels) = value.get("breathe_triggers") {
            let channels = channels
                .as_array()
                .filter(|v| v.len() == 2)
                .ok_or("Expected two Breathe EXCITE inputs")?;
            for (channel, names) in channels.iter().enumerate() {
                for name in names.as_array().ok_or("Invalid Breathe EXCITE routes")? {
                    let lane = TRIGGER_SOURCES
                        .iter()
                        .position(|s| Some(*s) == name.as_str())
                        .ok_or("Unknown Breathe EXCITE source")?;
                    bank.excite_masks[channel] |= 1 << lane;
                }
            }
        }
        Ok(bank)
    }
    pub fn set_excite_trigger(
        &mut self,
        channel: usize,
        lane: usize,
        enabled: bool,
    ) -> Result<(), String> {
        let mask = self
            .excite_masks
            .get_mut(channel)
            .filter(|_| lane < 3)
            .ok_or("Unknown Breathe EXCITE connection")?;
        if enabled {
            *mask |= 1 << lane;
        } else {
            *mask &= !(1 << lane);
        }
        Ok(())
    }
    pub fn set_trigger(&mut self, lane: usize, enabled: bool) -> Result<(), String> {
        if lane >= 3 {
            return Err("Unknown trigger source".into());
        }
        if enabled {
            self.trigger_mask |= 1 << lane;
        } else {
            self.trigger_mask &= !(1 << lane);
        }
        Ok(())
    }
    pub fn raw(&self, offsets: [f32; 12]) -> Raw {
        let mut v = self.values;
        for (i, offset) in MOD_INDICES.into_iter().zip(offsets) {
            let (lo, hi, step) = parameter_range(i);
            v[i] = (v[i] + offset).clamp(lo, hi);
            if step == 1. {
                v[i] = v[i].round();
            }
        }
        Raw {
            envelope: self.envelope.raw(),
            settings: Settings {
                enabled: u32::from(v[0] != 0.) | (u32::from(v[6] != 0.) << 1),
                seed: self.seed,
                tides_hz: v[1],
                slope: v[2] / 100.,
                shape: v[3] / 100.,
                smoothness: v[4] / 100.,
                shift: v[5] / 100.,
                marbles_hz: v[7],
                bias: v[8] / 100.,
                spread: v[9] / 100.,
                steps: v[10] / 100.,
                deja_vu: v[11] / 100.,
                jitter: v[13] / 100.,
                length: v[12] as u32,
            },
            routes: self.routes,
            trigger_mask: self.trigger_mask,
            excite_masks: self.excite_masks,
        }
    }
    pub fn offsets(&self, cv: [f32; 8]) -> [f32; TARGET_COUNT] {
        let mut out = [0.; TARGET_COUNT];
        for r in self.routes {
            if r.source < 8 && r.target < TARGET_COUNT as u32 {
                out[r.target as usize] += cv[r.source as usize] * r.amount;
            }
        }
        out
    }
}

/// Silent browser-only original-source instance. It owns no audio backend.
pub struct Preview {
    context: *mut libc::c_void,
    process: unsafe extern "C" fn(*mut libc::c_void, *const Settings, u32, *mut f32, *mut u32),
    destroy: unsafe extern "C" fn(*mut libc::c_void),
    _library: libloading::Library,
    last: std::time::Instant,
    pub cv: [f32; 8],
    pub gates: u32,
}
impl Preview {
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        unsafe {
            let library = libloading::Library::new(path).map_err(|e| e.to_string())?;
            let abi = *library
                .get::<unsafe extern "C" fn() -> u32>(b"gr1_rings_abi\0")
                .map_err(|e| e.to_string())?;
            if abi() != crate::resonator::PROCESSOR_ABI {
                return Err("Motion preview ABI differs".into());
            }
            let create = *library
                .get::<unsafe extern "C" fn(u32) -> *mut libc::c_void>(b"gr1_motion_create\0")
                .map_err(|e| e.to_string())?;
            let process = *library
                .get(b"gr1_motion_process\0")
                .map_err(|e| e.to_string())?;
            let destroy = *library
                .get(b"gr1_motion_destroy\0")
                .map_err(|e| e.to_string())?;
            let context = create(44100);
            if context.is_null() {
                return Err("Cannot prepare original motion sources".into());
            }
            Ok(Self {
                context,
                process,
                destroy,
                _library: library,
                last: std::time::Instant::now(),
                cv: [0.; 8],
                gates: 0,
            })
        }
    }
    pub fn step(&mut self, settings: &Settings) {
        let now = std::time::Instant::now();
        let n = (now.duration_since(self.last).as_secs_f64().min(0.25) * 44100.) as u32;
        self.last = now;
        unsafe {
            (self.process)(
                self.context,
                settings,
                n,
                self.cv.as_mut_ptr(),
                &mut self.gates,
            );
        }
    }
}
impl Drop for Preview {
    fn drop(&mut self) {
        unsafe { (self.destroy)(self.context) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excite_inputs_recall_without_consuming_cv_or_resonate_trigger_routes() {
        let mut bank = Bank::default();
        for target in 0..7 {
            for source in 0..8 {
                bank.set_depth(target, source, 3.).unwrap();
            }
        }
        bank.trigger_mask = 5;
        bank.set_excite_trigger(0, 0, true).unwrap();
        bank.set_excite_trigger(0, 1, true).unwrap();
        bank.set_excite_trigger(1, 2, true).unwrap();
        let encoded = bank.encode();
        assert_eq!(Bank::parse(&encoded).unwrap(), bank);
        assert_eq!(bank.raw([0.; 12]).excite_masks, [3, 4]);
        let mut legacy = encoded.clone();
        legacy.as_object_mut().unwrap().remove("breathe_triggers");
        let old = Bank::parse(&legacy).unwrap();
        assert_eq!(old.excite_masks, [0; 2]);
        assert_eq!(old.routes, bank.routes);
        assert_eq!(old.trigger_mask, 5);
        let mut malformed = encoded;
        malformed["breathe_triggers"] = json!([["Unknown gate"], []]);
        assert!(Bank::parse(&malformed).is_err());
        assert!(bank.set_excite_trigger(2, 0, true).is_err());
    }
    #[test]
    fn all56_pairs_round_trip_with_legacy_prefix_and_independent_triggers() {
        let mut bank = Bank::default();
        for target in 0..7 {
            for source in 0..8 {
                bank.set_depth(target, source, (target * 8 + source + 1) as f32)
                    .unwrap();
            }
        }
        bank.trigger_mask = 7;
        let saved = bank.encode();
        assert_eq!(saved["routes"].as_array().unwrap().len(), 8);
        assert_eq!(saved["extra_routes"].as_array().unwrap().len(), 48);
        assert_eq!(Bank::parse(&saved).unwrap(), bank);
        let mut legacy = saved.clone();
        legacy.as_object_mut().unwrap().remove("extra_routes");
        let old = Bank::parse(&legacy).unwrap();
        for target in 0..7 {
            for source in 0..8 {
                assert_eq!(bank.depth(target, source), (target * 8 + source + 1) as f32);
                assert_eq!(
                    old.depth(target, source),
                    if target == 0 { (source + 1) as f32 } else { 0. }
                );
            }
        }
        for target in 0..7 {
            for source in 0..8 {
                bank.set_depth(target, source, -1.).unwrap();
            }
        }
        assert_eq!(bank.trigger_mask, 7);
        assert_eq!(bank.routes.iter().filter(|r| r.amount != 0.).count(), 56);
        let cv = [0.5; 8];
        assert_eq!(&bank.offsets(cv)[..7], &[-4.; 7]);
        assert_eq!(&bank.offsets(cv)[7..], &[0.; 33]);
        let mut invalid = saved;
        invalid["extra_routes"].as_array_mut().unwrap().pop();
        assert!(Bank::parse(&invalid).is_err());
        assert_eq!(std::mem::size_of::<Raw>(), RAW_WORDS * 4);
    }
    #[test]
    fn legacy_duplicates_keep_their_order_and_leave_room_for_every_distinct_pair() {
        let mut bank = Bank::default();
        for r in &mut bank.routes[..LEGACY_ROUTE_CAPACITY] {
            *r = Route {
                source: 0,
                target: 0,
                amount: 0.25,
            };
        }
        let prefix = bank.routes[..LEGACY_ROUTE_CAPACITY].to_vec();
        let old = bank.encode();
        bank = Bank::parse(&old).unwrap();
        for target in 0..TARGET_COUNT {
            for source in 0..8 {
                if (target, source) != (0, 0) {
                    bank.set_depth(target, source, 1.).unwrap();
                }
            }
        }
        assert_eq!(bank.depth(0, 0), 14.);
        assert_eq!(&bank.routes[..LEGACY_ROUTE_CAPACITY], prefix.as_slice());
        assert_eq!(
            bank.routes.iter().filter(|r| r.amount != 0.).count(),
            LEGACY_ROUTE_CAPACITY + PAIR_COUNT - 1
        );
        assert_eq!(Bank::parse(&bank.encode()).unwrap(), bank);
        for t in 0..TARGET_COUNT {
            for s in 0..8 {
                assert_eq!(bank.depths(t)[s].to_bits(), bank.depth(t, s).to_bits());
                assert_eq!(
                    bank.source_depths(s)[t].to_bits(),
                    bank.depth(t, s).to_bits()
                );
            }
        }
        // New sparse records cannot create additional aliases of an old pair.
        let mut repeated = bank.encode();
        repeated["all_control_routes"][0]["source"] = json!(SOURCES[0]);
        repeated["all_control_routes"][0]["target"] = json!(target_id(0));
        assert!(Bank::parse(&repeated).is_err());
        bank.set_depth(0, 0, -2.).unwrap();
        assert_eq!(bank.depth(0, 0), -2.);
        assert_eq!(
            bank.routes.iter().filter(|r| r.amount != 0.).count(),
            PAIR_COUNT
        );
    }
    #[test]
    fn every_source_control_pair_survives_a_full_bank_edit_and_sparse_recall() {
        let mut bank = Bank::default();
        for target in 0..TARGET_COUNT {
            for source in 0..SOURCES.len() {
                bank.set_depth(target, source, (source + 1) as f32 * 0.25)
                    .unwrap();
            }
        }
        assert_eq!(
            bank.routes.iter().filter(|r| r.amount != 0.).count(),
            TARGET_COUNT * SOURCES.len()
        );
        let saved = bank.encode();
        assert_eq!(saved["routes"].as_array().unwrap().len(), 8);
        assert_eq!(saved["extra_routes"].as_array().unwrap().len(), 48);
        assert_eq!(
            saved["all_control_routes"].as_array().unwrap().len(),
            PAIR_COUNT - LEGACY_ROUTE_CAPACITY
        );
        assert_eq!(Bank::parse(&saved).unwrap(), bank);
        // Editing an existing pair in the last slot needs no free entry.
        bank.set_depth(TARGET_COUNT - 1, 7, -2.).unwrap();
        assert_eq!(bank.depth(TARGET_COUNT - 1, 7), -2.);
        assert_eq!(Bank::parse(&bank.encode()).unwrap(), bank);
        // Old readers ignore the new root extension; their original56 slots
        // keep the original eight/48 codec and names.
        let mut old = saved.clone();
        old.as_object_mut().unwrap().remove("all_control_routes");
        let prefix = Bank::parse(&old).unwrap();
        assert_eq!(
            &prefix.routes[..LEGACY_ROUTE_CAPACITY],
            &bank.routes[..LEGACY_ROUTE_CAPACITY]
        );
        assert!(prefix.routes[LEGACY_ROUTE_CAPACITY..]
            .iter()
            .all(|r| *r == Route::default()));
        for slot in [0, LEGACY_ROUTE_CAPACITY - 1, ROUTE_CAPACITY] {
            let mut invalid = saved.clone();
            invalid["all_control_routes"][0]["slot"] = json!(slot);
            assert!(Bank::parse(&invalid).is_err());
        }
        let mut duplicate = saved.clone();
        let first = duplicate["all_control_routes"][0].clone();
        duplicate["all_control_routes"]
            .as_array_mut()
            .unwrap()
            .push(first);
        assert!(Bank::parse(&duplicate).is_err());
    }
    #[test]
    fn binary_triggers_round_trip_without_consuming_or_reordering_cv_routes() {
        let mut bank = Bank::default();
        for source in 0..8 {
            bank.set_depth(1, source, source as f32 + 1.).unwrap();
        }
        let routes = bank.routes;
        for lane in 0..3 {
            bank.set_trigger(lane, true).unwrap();
        }
        let encoded = bank.encode();
        assert_eq!(
            encoded["triggers"],
            json!(["Marbles T1", "Marbles T2", "Marbles T3"])
        );
        let restored = Bank::parse(&encoded).unwrap();
        assert_eq!(restored, bank);
        assert_eq!(restored.routes, routes);
        assert_eq!(restored.raw([0.; 12]).trigger_mask, 7);
        let mut legacy = encoded.clone();
        legacy.as_object_mut().unwrap().remove("triggers");
        let legacy = Bank::parse(&legacy).unwrap();
        assert_eq!(legacy.trigger_mask, 0);
        assert_eq!(legacy.routes, routes);
        let mut invalid = encoded;
        invalid["triggers"] = json!(["Made-up gate"]);
        assert!(Bank::parse(&invalid).is_err());
    }
    #[test]
    fn display_aliases_do_not_change_saved_source_vocabulary() {
        let mut bank = Bank::default();
        bank.set_depth(1, 0, 20.).unwrap();
        let saved = bank.encode();
        assert_eq!(saved["routes"][0]["source"], "Tides 1");
        assert_eq!(SOURCE_LABELS[0], "Drift 1");
        assert_eq!(Bank::parse(&saved).unwrap(), bank);
    }
    #[test]
    fn bank_routes_roundtrip_and_old_host_retains_known_macros() {
        use crate::macros::{Bank as Macros, Mapping, Target};
        let mut bank = Macros::default();
        bank.2.set("motion_tides_enabled", 1.).unwrap();
        bank.2.set("motion_route_0_source", 1.).unwrap();
        bank.2.set("motion_route_0_target", 1.).unwrap();
        bank.2.set("motion_route_0_amount", -12.).unwrap();
        bank.0[0].value = 50.;
        bank.0[0].routes[0] = Mapping {
            target: Some(Target(0)),
            amount: 30.,
        };
        bank.0[0].routes[1] = Mapping {
            target: Some(Target(16)),
            amount: 1.,
        };
        let encoded = bank.encode();
        assert_eq!(Macros::parse(&encoded).unwrap(), bank);
        let mut old: Value = serde_json::from_str(&encoded).unwrap();
        let extra = &old["macros"][0]["routes"][1];
        assert!(extra["target"].is_null() && extra["host_target"].is_null());
        assert_eq!(extra["amount"], 0.);
        // The preceding host reads target/amount and ignores the new fields.
        old.as_object_mut().unwrap().remove("motion");
        old["macros"][0]["routes"][1]
            .as_object_mut()
            .unwrap()
            .remove("motion_target");
        old["macros"][0]["routes"][1]
            .as_object_mut()
            .unwrap()
            .remove("motion_amount");
        let old = Macros::parse(&old.to_string()).unwrap();
        assert_eq!(old.0[0].routes[0], bank.0[0].routes[0]);
        assert_eq!(old.0[0].routes[1].target, None);
        assert_eq!(old.2, Bank::default());
        assert!(bank.2.set("motion_route_0_amount", 73.).is_err());
        let raw = bank.2.raw([100.; 12]);
        assert_eq!(raw.settings.tides_hz, 10.);
        assert_eq!(raw.settings.slope, 1.);
        assert_eq!(raw.settings.length, 16);
        assert_eq!(bank.2.get("motion_tides_rate"), Some(0.2));
        bank.2.regenerate();
        assert_ne!(bank.2.seed, 0x4752314d);
    }
}
