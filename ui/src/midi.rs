//! Learned host controls. Only bounded atomics run on the native MIDI thread.
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU32, Ordering::*};

pub const DEPTH_END: usize = 25 + crate::motion::TARGET_COUNT * 8;
pub const CONTROL_COUNT: usize = DEPTH_END + crate::post_fx::MOD_IDS.len();
const LEARN: u32 = 1 << 31;
const MATCHED: u32 = 1 << 30;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub channel: u8,
    pub cc: u8,
    pub target: usize,
}
pub fn is_post(target: usize) -> bool {
    target >= 25 + 7 * 8
}
pub fn encode_shared(bindings: &[Binding]) -> (Value, Value, Value) {
    let encoded = encode(bindings);
    let mut legacy = vec![];
    let mut post = vec![];
    let mut numberz = vec![];
    for (order, (binding, value)) in bindings.iter().zip(encoded.as_array().unwrap()).enumerate() {
        let mut value = value.clone();
        if (25..DEPTH_END).contains(&binding.target) && (binding.target - 25) / 8 >= 36
            || binding.target >= DEPTH_END + 29
        {
            value["order"] = json!(order);
            numberz.push(value);
        } else if is_post(binding.target) {
            value["order"] = json!(order - numberz.len());
            post.push(value);
        } else {
            legacy.push(value);
        }
    }
    (
        Value::Array(legacy),
        Value::Array(post),
        Value::Array(numberz),
    )
}
pub fn parse_shared(legacy: &Value, post: &Value, numberz: &Value) -> Result<Vec<Binding>, String> {
    let mut entries = if legacy.is_null() {
        vec![]
    } else {
        legacy.as_array().ok_or("Invalid MIDI bindings")?.clone()
    };
    for extension in [post, numberz] {
        if !extension.is_null() {
            for value in extension
                .as_array()
                .ok_or("Invalid post-FX MIDI bindings")?
            {
                let order = match value.get("order") {
                    None => entries.len(),
                    Some(v) => {
                        v.as_u64()
                            .filter(|n| *n <= entries.len() as u64)
                            .ok_or("Invalid MIDI binding order")? as usize
                    }
                };
                entries.insert(order, value.clone());
            }
        }
    }
    parse(&Value::Array(entries))
}
pub fn eligible(cc: u8) -> bool {
    cc < 120 && !matches!(cc, 6 | 38 | 64 | 69 | 71 | 74 | 96..=101 | 106)
}
pub fn target_id(target: usize) -> String {
    match target {
        0..=10 => crate::resonator::IDS[target].into(),
        11..=24 => crate::motion::IDS[target - 11].into(),
        _ if target < DEPTH_END => {
            format!("motion_depth_{}_{}", (target - 25) / 8, (target - 25) % 8)
        }
        _ => crate::post_fx::MOD_IDS[target - DEPTH_END].into(),
    }
}
pub fn target(id: &str) -> Option<usize> {
    (0..CONTROL_COUNT).find(|i| target_id(*i) == id)
}
pub fn range(target: usize) -> (f32, f32, f32) {
    match target {
        0..=1 => (0., 1., 1.),
        2..=3 => (0., 2., 1.),
        5 => (24., 96., 0.1),
        0..=10 => (0., 100., 1.),
        11..=24 => crate::motion::parameter_range(target - 11),
        _ if target < DEPTH_END => {
            let limit = crate::motion::depth_limit((target - 25) / 8);
            (-limit, limit, 1.)
        }
        _ => crate::post_fx::range(crate::post_fx::MOD_INDICES[target - DEPTH_END]),
    }
}
pub fn scaled(target: usize, value: u8) -> f32 {
    let (lo, hi, step) = range(target);
    let x = value as f32 / 127.;
    let v = if matches!(target, 12 | 18) {
        lo * (hi / lo).powf(x)
    } else {
        lo + (hi - lo) * x
    };
    ((v / step).round() * step).clamp(lo, hi)
}
pub fn encode(bindings: &[Binding]) -> Value {
    json!(bindings
        .iter()
        .map(|b| json!({"channel":b.channel+1,"cc":b.cc,"target":target_id(b.target)}))
        .collect::<Vec<_>>())
}
pub fn parse(value: &Value) -> Result<Vec<Binding>, String> {
    if value.is_null() {
        return Ok(vec![]);
    }
    let mut out: Vec<Binding> = vec![];
    for v in value.as_array().ok_or("Invalid MIDI bindings")? {
        let channel = v["channel"]
            .as_u64()
            .filter(|v| (1..=16).contains(v))
            .ok_or("Invalid MIDI channel")? as u8
            - 1;
        let cc = v["cc"]
            .as_u64()
            .filter(|v| *v < 128 && eligible(*v as u8))
            .ok_or("Reserved or invalid MIDI CC")? as u8;
        let target = target(v["target"].as_str().ok_or("Invalid MIDI target")?)
            .ok_or("Unknown MIDI target")?;
        if out
            .iter()
            .any(|b| b.target == target || (b.channel == channel && b.cc == cc))
        {
            return Err("Duplicate MIDI binding".into());
        }
        out.push(Binding {
            channel,
            cc,
            target,
        });
    }
    Ok(out)
}
pub fn bind(bindings: &mut Vec<Binding>, binding: Binding) {
    bindings.retain(|b| {
        b.target != binding.target && (b.channel != binding.channel || b.cc != binding.cc)
    });
    bindings.push(binding);
}

pub struct Input {
    epoch: AtomicU32,
    maps: [AtomicU32; 4096],
    values: [AtomicU32; CONTROL_COUNT],
    learn: AtomicU32,
}
impl Default for Input {
    fn default() -> Self {
        Self {
            epoch: AtomicU32::new(0),
            maps: std::array::from_fn(|_| AtomicU32::new(0)),
            values: std::array::from_fn(|_| AtomicU32::new(0)),
            learn: AtomicU32::new(0),
        }
    }
}
impl Input {
    pub fn configure(&self, bindings: &[Binding]) {
        // Prepare the inactive table. The native reader can keep forwarding
        // unmapped traffic through the previous complete table during recall.
        let previous = self.epoch.fetch_add(1, AcqRel);
        let bank = ((previous / 2 + 1) % 2) as usize;
        for map in &self.maps[bank * 2048..(bank + 1) * 2048] {
            map.store(0, Relaxed);
        }
        for b in bindings {
            self.maps[bank * 2048 + b.channel as usize * 128 + b.cc as usize]
                .store(b.target as u32 + 1, Relaxed);
        }
        for v in &self.values {
            v.store(0, Relaxed);
        }
        self.epoch.fetch_add(1, Release);
        self.learn.store(0, Release);
    }
    pub fn learn(&self, target: Option<usize>) {
        self.learn
            .store(target.map_or(0, |i| LEARN | ((i as u32) << 18)), Release);
    }
    pub fn learned(&self) -> Option<(Binding, u8)> {
        let word = self.learn.load(Acquire);
        if word & (LEARN | MATCHED) != (LEARN | MATCHED) {
            return None;
        }
        let key = ((word >> 7) & 2047) as usize;
        let target = ((word >> 18) & 511) as usize;
        Some((
            Binding {
                channel: (key / 128) as u8,
                cc: (key % 128) as u8,
                target,
            },
            (word & 127) as u8,
        ))
    }
    pub fn take(&self, target: usize) -> Option<u8> {
        let word = self.values[target].swap(0, AcqRel);
        let epoch = self.epoch.load(Acquire);
        (word & 255 != 0 && epoch & 1 == 0 && word >> 8 == epoch & 0xffffff)
            .then(|| ((word & 255) - 1) as u8)
    }
    /// True consumes only learned/learning ordinary CC, preserving other MIDI.
    pub fn capture(&self, channel: u8, cc: u8, value: u8) -> bool {
        if channel >= 16 || value >= 128 || !eligible(cc) {
            return false;
        }
        let epoch = self.epoch.load(Acquire);
        let key = channel as usize * 128 + cc as usize;
        let learn = self.learn.load(Acquire);
        if learn & LEARN != 0 && (learn & MATCHED == 0 || ((learn >> 7) & 2047) == key as u32) {
            // One atomic publication owns the entire Learn result. It cannot
            // borrow a queued mapped value or be drained by take(). A stale
            // producer cannot overwrite cancellation or a newly armed target.
            let matched =
                LEARN | MATCHED | (learn & (511 << 18)) | ((key as u32) << 7) | value as u32;
            if self
                .learn
                .compare_exchange(learn, matched, AcqRel, Acquire)
                .is_ok()
            {
                return true;
            }
        }
        let dest = self.maps[((epoch / 2) % 2) as usize * 2048 + key].load(Acquire);
        let after = self.epoch.load(Acquire);
        if dest == 0 {
            // A configuration boundary can discard a stale mapped value,
            // but must never send it to the native controller accidentally.
            return after != epoch
                && self.maps[((after / 2) % 2) as usize * 2048 + key].load(Acquire) != 0;
        }
        if after == epoch && epoch & 1 == 0 {
            self.values[dest as usize - 1]
                .store(((epoch & 0xffffff) << 8) | (value as u32 + 1), Release);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extended_filter_learn_targets_keep_their_full_identity() {
        let input = Input::default();
        for target in 128..CONTROL_COUNT {
            input.learn(Some(target));
            assert!(input.capture(3, 20, 91));
            assert_eq!(
                input.learned(),
                Some((
                    Binding {
                        channel: 3,
                        cc: 20,
                        target
                    },
                    91
                ))
            );
        }
        assert_eq!(target("motion_depth_6_7"), Some(80));
        assert_eq!(
            parse(&encode(&[Binding {
                channel: 3,
                cc: 20,
                target: CONTROL_COUNT - 1
            }]))
            .unwrap()[0]
                .target,
            CONTROL_COUNT - 1
        );
    }
    #[test]
    fn learned_tuple_survives_interleaved_drains_and_never_borrows_queued_values() {
        let input = Input::default();
        input.configure(&[Binding {
            channel: 2,
            cc: 20,
            target: 6,
        }]);
        input.capture(2, 20, 127);
        input.learn(Some(6));
        assert!(input.learned().is_none()); // consumer's pre-capture snapshot
        assert!(input.capture(2, 21, 0));
        assert_eq!(input.take(6), Some(127)); // draining mapped values cannot steal Learn
        let (b, value) = input.learned().unwrap();
        assert_eq!((b.channel, b.cc, b.target, value), (2, 21, 6, 0));
        for target in 0..CONTROL_COUNT {
            input.take(target);
        }
        assert_eq!(input.learned().unwrap().1, 0);
        input.learn(None);
        assert!(input.learned().is_none());
        assert!(!input.capture(2, 21, 100));
    }
    #[test]
    fn publication_retains_native_forwarding_for_unmapped_messages() {
        let input = Input::default();
        input.configure(&[Binding {
            channel: 0,
            cc: 20,
            target: 6,
        }]);
        // While the UI fills the inactive table, read the complete active table.
        input.epoch.fetch_add(1, AcqRel);
        assert!(!input.capture(0, 21, 100));
        assert!(input.capture(0, 20, 100));
        input.epoch.fetch_sub(1, Release);
    }
    #[test]
    fn learn_latches_one_cc_preserves_protocol_and_recall_drops_old_values() {
        let input = Input::default();
        input.learn(Some(6));
        assert!(!input.capture(0, 74, 90));
        assert!(input.learned().is_none());
        assert!(input.capture(2, 20, 0));
        assert!(input.capture(2, 20, 127));
        assert!(!input.capture(2, 21, 99));
        let (b, v) = input.learned().unwrap();
        assert_eq!((b.channel, b.cc, b.target, v), (2, 20, 6, 127));
        input.configure(&[b.clone()]);
        assert!(input.take(6).is_none());
        assert!(input.capture(2, 20, 65));
        assert!(!input.capture(3, 20, 65));
        assert_eq!(input.take(6), Some(65));
        input.capture(2, 20, 0);
        input.configure(&[]);
        assert!(input.take(6).is_none());
        assert!(!input.capture(2, 20, 127));
        for cc in [
            6, 38, 64, 69, 71, 74, 96, 97, 98, 99, 100, 101, 106, 120, 123, 127,
        ] {
            assert!(!input.capture(0, cc, 1));
        }
        assert_eq!(parse(&encode(&[b.clone()])).unwrap(), vec![b]);
        for t in 0..CONTROL_COUNT {
            let (lo, hi, _) = range(t);
            assert_eq!(scaled(t, 0), lo);
            assert!((scaled(t, 127) - hi).abs() < 0.001);
        }
    }
}
