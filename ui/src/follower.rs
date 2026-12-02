//! Envelope settings and sparse destinations, owned by Shared's Motion Bank.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
pub const SOURCE: usize = 15;
pub const SOURCE_NAME: &str = "Envelope";
pub const IDS: [&str; 4] = [
    "envelope_enabled",
    "envelope_attack",
    "envelope_release",
    "envelope_sensitivity",
];
pub fn continuous(source: usize) -> bool {
    source < 12 || source == SOURCE
}
pub fn trigger(source: usize) -> bool {
    (12..15).contains(&source)
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Tap {
    #[default]
    Granular,
    Output,
    ResonateMix,
    ResonateOut,
    ResonateAux,
    Node {
        node: u32,
        output: u32,
    },
}
impl Tap {
    pub fn raw(self) -> (u32, u32, u32) {
        match self {
            Self::Granular => (0, 0, 0),
            Self::Output => (1, 0, 0),
            Self::ResonateMix => (2, 1, 0),
            Self::ResonateOut => (3, 1, 1),
            Self::ResonateAux => (4, 1, 2),
            Self::Node { node, output } => (5, node, output),
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub node: u32,
    pub target: usize,
    pub amount: f32,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Envelope {
    pub enabled: bool,
    pub tap: Tap,
    pub attack: f32,
    pub release: f32,
    pub sensitivity: f32,
    pub routes: Vec<Route>,
}
impl Default for Envelope {
    fn default() -> Self {
        Self {
            enabled: false,
            tap: Tap::Granular,
            attack: 10.,
            release: 150.,
            sensitivity: 0.,
            routes: vec![],
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Raw {
    pub enabled: u32,
    pub tap: u32,
    pub node: u32,
    pub output: u32,
    pub attack: f32,
    pub release: f32,
    pub sensitivity: f32,
    pub depths: [f32; crate::motion::TARGET_COUNT],
}
pub const RAW_WORDS: usize = 7 + crate::motion::TARGET_COUNT;
pub fn range(id: &str) -> Option<(f32, f32, f32)> {
    Some(match id {
        "envelope_enabled" => (0., 1., 1.),
        "envelope_attack" => (0.1, 500., 0.1),
        "envelope_release" => (1., 5000., 1.),
        "envelope_sensitivity" => (-36., 36., 1.),
        _ => return None,
    })
}
impl Envelope {
    pub fn get(&self, id: &str) -> Option<f32> {
        Some(match id {
            "envelope_enabled" => f32::from(self.enabled),
            "envelope_attack" => self.attack,
            "envelope_release" => self.release,
            "envelope_sensitivity" => self.sensitivity,
            _ => return None,
        })
    }
    pub fn set(&mut self, id: &str, value: f32) -> Result<(), String> {
        let (lo, hi, _) = range(id).ok_or("Unknown Envelope control")?;
        if !value.is_finite() || !(lo..=hi).contains(&value) {
            return Err("Invalid Envelope value".into());
        }
        match id {
            "envelope_enabled" => self.enabled = value != 0.,
            "envelope_attack" => self.attack = value,
            "envelope_release" => self.release = value,
            _ => self.sensitivity = value,
        };
        Ok(())
    }
    pub fn depth(&self, node: u32, target: usize) -> f32 {
        self.routes
            .iter()
            .find(|r| r.node == node && r.target == target)
            .map_or(0., |r| r.amount)
    }
    pub fn set_depth(&mut self, node: u32, target: usize, amount: f32) -> Result<(), String> {
        if !(node == 0 && target < crate::motion::TARGET_COUNT
            || crate::motion::instance_target(node, target))
            || !amount.is_finite()
            || amount.abs() > crate::motion::depth_limit(target)
        {
            return Err("Invalid Envelope destination/depth".into());
        }
        self.routes
            .retain(|r| !(r.node == node && r.target == target));
        if amount != 0. {
            self.routes.push(Route {
                node,
                target,
                amount,
            });
            self.routes.sort_by_key(|r| (r.node, r.target));
        }
        Ok(())
    }
    pub fn raw(&self) -> Raw {
        let (tap, node, output) = self.tap.raw();
        Raw {
            enabled: u32::from(self.enabled),
            tap,
            node,
            output,
            attack: self.attack,
            release: self.release,
            sensitivity: self.sensitivity,
            depths: std::array::from_fn(|t| self.depth(0, t)),
        }
    }
    pub fn encode(&self) -> Value {
        json!({"source":SOURCE_NAME,"enabled":self.enabled,"tap":self.tap,"attack_ms":self.attack,"release_ms":self.release,"sensitivity_db":self.sensitivity,"routes":self.routes.iter().map(|r|json!({"node":r.node,"target":crate::motion::target_id(r.target),"amount":r.amount})).collect::<Vec<_>>()})
    }
    pub fn parse(v: &Value) -> Result<Self, String> {
        let mut e = Self::default();
        if v.is_null() {
            return Ok(e);
        }
        if !v["source"].is_null() && v["source"] != SOURCE_NAME {
            return Err("Unknown Envelope source".into());
        }
        e.enabled = v["enabled"].as_bool().ok_or("Invalid Envelope enable")?;
        e.tap = serde_json::from_value(v["tap"].clone()).map_err(|_| "Invalid Envelope tap")?;
        if let Tap::Node { node, output } = e.tap {
            if node == 0 || output > 2 || (output > 0 && !matches!(node, 1 | 2)) {
                return Err("Invalid Envelope node tap".into());
            }
        }
        for (id, key) in [
            (IDS[1], "attack_ms"),
            (IDS[2], "release_ms"),
            (IDS[3], "sensitivity_db"),
        ] {
            e.set(
                id,
                v[key].as_f64().ok_or("Invalid Envelope control")? as f32,
            )?;
        }
        for r in v["routes"].as_array().ok_or("Invalid Envelope routes")? {
            let node = r["node"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or("Invalid Envelope destination")?;
            let target = crate::motion::target_index(
                r["target"].as_str().ok_or("Invalid Envelope control")?,
            )
            .ok_or("Unknown Envelope destination")?;
            if e.routes
                .iter()
                .any(|r| r.node == node && r.target == target)
            {
                return Err("Duplicate Envelope destination".into());
            }
            e.set_depth(
                node,
                target,
                r["amount"].as_f64().ok_or("Invalid Envelope depth")? as f32,
            )?;
        }
        Ok(e)
    }
}
