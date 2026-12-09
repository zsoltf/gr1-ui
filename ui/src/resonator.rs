//! Optional master insert. UI publishes controls; only the pinned audio callback
//! mutates the DSP handle and scratch buffer. No output device is opened here.
use libloading::Library;
use std::{
    cell::{Cell, UnsafeCell},
    path::Path,
    sync::{
        atomic::{
            fence, AtomicBool, AtomicU32,
            Ordering::{AcqRel, Acquire, Relaxed, Release, SeqCst},
        },
        OnceLock,
    },
};

pub const IDS: [&str; 11] = [
    "rings_enabled",
    "rings_bypass",
    "rings_model",
    "rings_voices",
    "rings_mix",
    "rings_note",
    "rings_structure",
    "rings_brightness",
    "rings_damping",
    "rings_position",
    "rings_width",
];
const DEFAULTS: [f32; 11] = [0., 0., 1., 0., 35., 48., 35., 65., 70., 30., 0.];
pub const MOD_IDS: [&str; 7] = [
    "rings_note",
    "rings_structure",
    "rings_brightness",
    "rings_damping",
    "rings_position",
    "rings_mix",
    "rings_width",
];
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound([f32; 11]);
impl Default for Sound {
    fn default() -> Self {
        Self(DEFAULTS)
    }
}
impl Sound {
    pub fn get(&self, id: &str) -> Option<f32> {
        IDS.iter().position(|s| *s == id).map(|i| self.0[i])
    }
    pub fn set(&mut self, id: &str, value: f32) -> Result<(), String> {
        let i = IDS
            .iter()
            .position(|s| *s == id)
            .ok_or("Unknown resonator control")?;
        let (lo, hi) = match i {
            0 | 1 => (0., 1.),
            2 | 3 => (0., 2.),
            5 => (24., 96.),
            _ => (0., 100.),
        };
        if !value.is_finite() || value < lo || value > hi {
            return Err("Invalid resonator setting".into());
        }
        self.0[i] = if i < 4 { value.round() } else { value };
        Ok(())
    }
    pub fn encode(&self) -> serde_json::Value {
        serde_json::Value::Object(
            IDS.iter()
                .zip(self.0)
                .map(|(id, v)| (id.to_string(), serde_json::json!(v)))
                .collect(),
        )
    }
    pub fn parse(value: &serde_json::Value) -> Result<Self, String> {
        let mut sound = Self::default();
        if value.is_null() {
            return Ok(sound);
        }
        let object = value.as_object().ok_or("Invalid resonator metadata")?;
        for (id, value) in object {
            sound.set(id, value.as_f64().ok_or("Invalid resonator number")? as f32)?;
        }
        Ok(sound)
    }
    pub fn effective(&self, id: &str, offsets: [f32; 7]) -> Option<f32> {
        IDS.iter()
            .position(|s| *s == id)
            .map(|i| modulated(self.0, offsets)[i])
    }
}
/// One shared section, saved with the performance, independent of part focus.
pub const PROCESSOR_ABI: u32 = 18;
pub const SHARED_KEY: &str = "gr1_resonator";
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shared {
    pub sound: Sound,
    pub motion: crate::motion::Bank,
    pub midi: Vec<crate::midi::Binding>,
    pub post: crate::post_fx::Bank,
    pub graph: Option<crate::audio_graph::Graph>,
    pub chain: crate::effect_chain::Metadata,
}
impl Shared {
    pub fn value(&self, target: usize) -> f32 {
        if target < 11 {
            self.sound.get(&crate::midi::target_id(target)).unwrap()
        } else if target < 25 {
            self.motion.get(&crate::midi::target_id(target)).unwrap()
        } else if target < crate::midi::DEPTH_END {
            self.motion.depth((target - 25) / 8, (target - 25) % 8)
        } else {
            self.post.get(&crate::midi::target_id(target)).unwrap()
        }
    }
    pub fn set_value(&mut self, target: usize, value: f32) -> Result<(), String> {
        if target < 11 {
            self.sound.set(&crate::midi::target_id(target), value)
        } else if target < 25 {
            self.motion.set(&crate::midi::target_id(target), value)
        } else if target < crate::midi::DEPTH_END {
            self.motion
                .set_depth((target - 25) / 8, (target - 25) % 8, value)
        } else {
            self.post.set(&crate::midi::target_id(target), value)
        }
    }
    pub fn encode(&self) -> serde_json::Value {
        let (midi, post_midi, numberz_midi) = crate::midi::encode_shared(&self.midi);
        serde_json::json!({"effect_chain":self.chain.encode(),"audio_matrix":self.graph.as_ref().map(|g|g.encode()),"version":1,"sound":self.sound.encode(),"motion":self.motion.encode(),"midi":midi,"post_midi":post_midi,"numberz_midi":numberz_midi,"post_fx":self.post.legacy_encode(),"post_bands":self.post.bands_encode(),"post_grime":self.post.grime_encode(),"post_breathe":self.post.breathe_encode(),"post_grime_filter":self.post.grime_filter_encode(),"post_numberz":self.post.numberz_encode()})
    }
    pub fn recall(value: &serde_json::Value, legacy: &crate::macros::Bank) -> Result<Self, String> {
        if value.is_null() {
            return Ok(Self {
                sound: legacy.1,
                motion: legacy.2.clone(),
                midi: vec![],
                post: Default::default(),
                graph: None,
                chain: Default::default(),
            });
        }
        if value["version"] != 1 {
            return Err("Unsupported shared Resonator version".into());
        }
        let mut post = crate::post_fx::Bank::parse(&value["post_fx"])?;
        post.recall_bands(&value["post_bands"])?;
        post.recall_grime(&value["post_grime"])?;
        post.recall_breathe(&value["post_breathe"])?;
        post.recall_grime_filter(&value["post_grime_filter"])?;
        post.recall_numberz(&value["post_numberz"])?;
        let result = Self {
            sound: Sound::parse(&value["sound"])?,
            motion: crate::motion::Bank::parse(&value["motion"])?,
            midi: crate::midi::parse_shared(
                &value["midi"],
                &value["post_midi"],
                &value["numberz_midi"],
            )?,
            post,
            graph: crate::audio_graph::Graph::parse(&value["audio_matrix"])?,
            chain: crate::effect_chain::Metadata::parse(&value["effect_chain"])?,
        };
        if result.motion.second_trigger_mask != 0 && result.graph.is_none() {
            return Err("Missing trigger instance".into());
        }
        for r in &result.motion.envelope.routes {
            if r.node != 0
                && !result
                    .graph
                    .as_ref()
                    .is_some_and(|g| g.nodes().iter().any(|n| n.0 == r.node))
            {
                return Err("Missing Envelope destination".into());
            }
        }
        for r in &result.motion.instances {
            if !result.graph.as_ref().is_some_and(|g| {
                g.nodes().iter().any(|n| {
                    n.0 == r.node && ((r.node == 2 && n.1 == 1) || (r.node >= 9 && n.1 == 5))
                })
            }) {
                return Err("Missing modulation instance".into());
            }
        }
        Ok(result)
    }
}
pub fn available() -> bool {
    controls().available.load(Acquire)
}
#[cfg(test)]
pub fn publish(sound: Sound, offsets: [f32; 7]) {
    publish_motion(sound, offsets, crate::motion::Raw::default());
}
#[cfg(test)]
pub fn publish_motion(sound: Sound, offsets: [f32; 7], motion: crate::motion::Raw) {
    publish_shared(sound, offsets, motion, crate::post_fx::Raw::default());
}
pub fn publish_shared(
    sound: Sound,
    offsets: [f32; 7],
    motion: crate::motion::Raw,
    post: crate::post_fx::Raw,
) {
    let c = controls();
    c.revision.fetch_add(1, Relaxed);
    fence(AcqRel);
    for (target, value) in c.values.iter().zip(sound.0) {
        target.store(value.to_bits(), Relaxed);
    }
    if !available() {
        c.values[0].store(0, Relaxed);
    }
    for (target, value) in c.offsets.iter().zip(offsets) {
        target.store(value.to_bits(), Relaxed);
    }
    let words: [u32; crate::motion::RAW_WORDS] = unsafe { std::mem::transmute(motion) };
    for (target, value) in c.motion.iter().zip(words) {
        target.store(value, Relaxed);
    }
    let words: [u32; crate::post_fx::RAW_WORDS] = unsafe { std::mem::transmute(post) };
    for (target, value) in c.post.iter().zip(words) {
        target.store(value, Relaxed);
    }
    c.revision.fetch_add(1, Release);
}
struct Controls {
    revision: AtomicU32,
    values: [AtomicU32; 11],
    offsets: [AtomicU32; 7],
    motion: [AtomicU32; crate::motion::RAW_WORDS],
    post: [AtomicU32; crate::post_fx::RAW_WORDS],
    post_meters: [AtomicU32; 4],
    post_effective: [AtomicU32; 33],
    cv: [AtomicU32; 8],
    triggers: [AtomicU32; 2],
    effective: [AtomicU32; 7],
    envelope: [AtomicU32; 3],
    live_revision: AtomicU32,
    available: AtomicBool,
}
fn controls() -> &'static Controls {
    static C: OnceLock<Controls> = OnceLock::new();
    C.get_or_init(|| Controls {
        revision: AtomicU32::new(0),
        values: DEFAULTS.map(|v| AtomicU32::new(v.to_bits())),
        offsets: std::array::from_fn(|_| AtomicU32::new(0)),
        motion: unsafe {
            std::mem::transmute::<crate::motion::Raw, [u32; crate::motion::RAW_WORDS]>(
                crate::motion::Raw::default(),
            )
        }
        .map(AtomicU32::new),
        post: unsafe {
            std::mem::transmute::<crate::post_fx::Raw, [u32; crate::post_fx::RAW_WORDS]>(
                crate::post_fx::Raw::default(),
            )
        }
        .map(AtomicU32::new),
        post_meters: [1.0f32, 0., 1., 0.].map(|v| AtomicU32::new(v.to_bits())),
        post_effective: std::array::from_fn(|_| AtomicU32::new(0)),
        cv: std::array::from_fn(|_| AtomicU32::new(0)),
        triggers: std::array::from_fn(|_| AtomicU32::new(0)),
        effective: std::array::from_fn(|_| AtomicU32::new(0)),
        envelope: std::array::from_fn(|_| AtomicU32::new(0)),
        live_revision: AtomicU32::new(0),
        available: AtomicBool::new(false),
    })
}
pub fn live() -> Option<([f32; 8], [f32; 7], [u32; 2])> {
    let c = controls();
    let before = c.live_revision.load(Acquire);
    if before % 2 != 0 {
        return None;
    }
    let result = (
        c.cv.each_ref().map(|v| f32::from_bits(v.load(Relaxed))),
        c.effective
            .each_ref()
            .map(|v| f32::from_bits(v.load(Relaxed))),
        c.triggers.each_ref().map(|v| v.load(Relaxed)),
    );
    fence(Acquire);
    (c.live_revision.load(Relaxed) == before).then_some(result)
}
/// Input magnitude, envelope CV and tap availability from one callback snapshot.
pub fn envelope_live() -> Option<(f32, f32, u32)> {
    let c = controls();
    let before = c.live_revision.load(Acquire);
    if !available() || before % 2 != 0 {
        return None;
    }
    let v = c.envelope.each_ref().map(|a| a.load(Relaxed));
    fence(Acquire);
    (c.live_revision.load(Relaxed) == before).then_some((
        f32::from_bits(v[0]),
        f32::from_bits(v[1]),
        v[2],
    ))
}
/// Streams L gain/cutoff, then R gain/cutoff, from the sole DSP consumer.
pub fn post_live() -> Option<[f32; 4]> {
    let c = controls();
    let before = c.live_revision.load(Acquire);
    if !available() || before % 2 != 0 {
        return None;
    }
    let value = c
        .post_meters
        .each_ref()
        .map(|a| f32::from_bits(a.load(Relaxed)));
    fence(Acquire);
    (c.live_revision.load(Relaxed) == before).then_some(value)
}
pub fn post_effective() -> Option<[f32; 33]> {
    let c = controls();
    let before = c.live_revision.load(Acquire);
    if !available() || before % 2 != 0 {
        return None;
    }
    let values = c
        .post_effective
        .each_ref()
        .map(|v| f32::from_bits(v.load(Relaxed)));
    fence(Acquire);
    (c.live_revision.load(Relaxed) == before).then_some(values)
}
fn modulated(mut bases: [f32; 11], offsets: [f32; 7]) -> [f32; 11] {
    for ((i, id), offset) in [5, 6, 7, 8, 9, 4, 10].into_iter().zip(MOD_IDS).zip(offsets) {
        debug_assert_eq!(IDS[i], id);
        bases[i] = (bases[i] + offset).clamp(
            if i == 5 { 24. } else { 0. },
            if i == 5 { 96. } else { 100. },
        );
    }
    bases
}
pub fn supports(id: &str) -> bool {
    IDS.contains(&id)
}
#[cfg(test)]
pub fn set(id: &str, value: f32) -> Result<(), String> {
    let i = IDS
        .iter()
        .position(|&s| s == id)
        .ok_or("Unknown resonator control")?;
    if !value.is_finite() {
        return Err("Resonator value must be finite".into());
    }
    if i == 0 && value != 0. && !controls().available.load(Acquire) {
        return Err("Resonator processor is unavailable".into());
    }
    let c = controls();
    c.revision.fetch_add(1, Relaxed);
    fence(AcqRel);
    c.values[i].store(value.to_bits(), Relaxed);
    c.revision.fetch_add(1, Release);
    Ok(())
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    enabled: u32,
    bypass: u32,
    model: u32,
    voices: u32,
    mix: f32,
    note: f32,
    structure: f32,
    brightness: f32,
    damping: f32,
    position: f32,
    width: f32,
    motion: crate::motion::Raw,
    post: crate::post_fx::Raw,
}
impl Params {
    fn defaults() -> Self {
        Self {
            enabled: 0,
            bypass: 0,
            model: DEFAULTS[2] as u32,
            voices: 1,
            mix: 0.35,
            note: 48.,
            structure: 0.35,
            brightness: 0.65,
            damping: 0.7,
            position: 0.3,
            width: 0.,
            motion: crate::motion::Raw::default(),
            post: crate::post_fx::Raw::default(),
        }
    }
    fn snapshot(&mut self) {
        self.snapshot_if_changed(None);
    }
    fn snapshot_if_changed(&mut self, last_revision: Option<&Cell<u32>>) {
        let c = controls();
        let before = c.revision.load(Acquire);
        if before % 2 != 0 || last_revision.is_some_and(|last| last.get() == before) {
            return;
        }
        let v = c.values.each_ref().map(|a| f32::from_bits(a.load(Relaxed)));
        let offsets = c
            .offsets
            .each_ref()
            .map(|a| f32::from_bits(a.load(Relaxed)));
        let words = c.motion.each_ref().map(|a| a.load(Relaxed));
        let post = c.post.each_ref().map(|a| a.load(Relaxed));
        fence(Acquire);
        if c.revision.load(Relaxed) != before {
            return;
        }
        if let Some(last) = last_revision {
            last.set(before);
        }
        let v = modulated(v, offsets);
        *self = Self {
            enabled: u32::from(v[0] != 0.),
            bypass: u32::from(v[1] != 0.),
            model: v[2].clamp(0., 2.) as u32,
            voices: [1, 2, 4][v[3].clamp(0., 2.) as usize],
            mix: v[4] / 100.,
            note: v[5],
            structure: v[6] / 100.,
            brightness: v[7] / 100.,
            damping: v[8] / 100.,
            position: v[9] / 100.,
            width: v[10] / 100.,
            motion: unsafe { std::mem::transmute(words) },
            post: unsafe { std::mem::transmute(post) },
        };
    }
}
type Process =
    unsafe extern "C" fn(*mut libc::c_void, *const Params, u32, *const f32, *mut f32) -> i32;
#[repr(C)]
struct GraphNode {
    id: u32,
    kind: u32,
    sound: [f32; 11],
    post: crate::post_fx::Raw,
    depths: [[f32; 8]; 7],
    trigger_mask: u32,
    envelope_depths: [f32; 7],
}
#[repr(C)]
struct GraphRoute {
    source: u32,
    source_port: u32,
    destination: u32,
    destination_port: u32,
    gain: f32,
}
type PrepareGraph = unsafe extern "C" fn(
    *mut libc::c_void,
    *const Params,
    u32,
    *const GraphNode,
    u32,
    *const GraphRoute,
    u32,
) -> i32;
type ParamWords = [u32; std::mem::size_of::<Params>() / 4];
struct PublishedGraph {
    graph: Option<crate::audio_graph::Graph>,
    params: ParamWords,
    instances: Vec<crate::motion::InstanceRoute>,
    envelope_routes: Vec<crate::follower::Route>,
    second_trigger_mask: u32,
}
impl PublishedGraph {
    fn matches(&self, graph: Option<&crate::audio_graph::Graph>, params: &ParamWords) -> bool {
        match (self.graph.as_ref(), graph) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                self.params == *params
                    && a.enabled == b.enabled
                    && a.next_id == b.next_id
                    && a.second.0.map(f32::to_bits) == b.second.0.map(f32::to_bits)
                    && a.numberz.len() == b.numberz.len()
                    && a.numberz
                        .iter()
                        .zip(&b.numberz)
                        .all(|(a, b)| a.id == b.id && a.bank.numberz_key() == b.bank.numberz_key())
                    && a.routes.len() == b.routes.len()
                    && a.routes.iter().zip(&b.routes).all(|(a, b)| {
                        a.source == b.source
                            && a.destination == b.destination
                            && a.gain.to_bits() == b.gain.to_bits()
                    })
            }
            _ => false,
        }
    }
}
struct GraphControl {
    context: usize,
    prepare: PrepareGraph,
    collect: unsafe extern "C" fn(*mut libc::c_void),
    last: Option<PublishedGraph>,
}
fn graph_controls() -> &'static std::sync::Mutex<Vec<GraphControl>> {
    static C: OnceLock<std::sync::Mutex<Vec<GraphControl>>> = OnceLock::new();
    C.get_or_init(|| std::sync::Mutex::new(vec![]))
}
/// Only called on the serialized control owner, never on audio. Busy publication
/// coalesces to the next tick. An accepted plan is reclaimed by this same owner.
pub fn publish_graph(shared: &Shared) -> Result<(), String> {
    let mut cfg = Params::defaults();
    cfg.snapshot();
    // Params is the paired ABI's u32/f32-only snapshot.
    let words: ParamWords = unsafe { std::mem::transmute(cfg) };
    let mut controls = graph_controls().lock().unwrap();
    let mut needs_preparation = false;
    for c in controls.iter() {
        unsafe {
            (c.collect)(c.context as *mut _);
        }
        if !c.last.as_ref().map_or(shared.graph.is_none(), |last| {
            last.matches(shared.graph.as_ref(), &words)
                && last.envelope_routes == shared.motion.envelope.routes
                && last.instances == shared.motion.instances
                && last.second_trigger_mask == shared.motion.second_trigger_mask
        }) {
            needs_preparation = true;
        }
    }
    if !needs_preparation {
        return Ok(());
    }
    let mut nodes = vec![];
    let mut routes = vec![];
    if let Some(g) = &shared.graph {
        for (id, kind, _) in g.nodes() {
            nodes.push(GraphNode {
                id,
                kind,
                envelope_depths: std::array::from_fn(|t| {
                    shared
                        .motion
                        .envelope
                        .depth(id, if kind == 5 { 36 + t } else { t })
                }),
                depths: std::array::from_fn(|t| {
                    std::array::from_fn(|source| {
                        shared
                            .motion
                            .instance_depth(id, if kind == 5 { 36 + t } else { t }, source)
                    })
                }),
                trigger_mask: if id == 2 {
                    shared.motion.second_trigger_mask
                } else {
                    0
                },
                sound: if id == 2 { g.second.0 } else { shared.sound.0 },
                post: g
                    .numberz
                    .iter()
                    .find(|n| n.id == id)
                    .map_or(cfg.post, |n| n.bank.raw()),
            });
        }
        routes.extend(g.routes.iter().map(|r| GraphRoute {
            source: r.source.node,
            source_port: r.source.channel,
            destination: r.destination.node,
            destination_port: r.destination.channel,
            gain: r.gain,
        }));
    }
    for c in controls.iter_mut() {
        if c.last.as_ref().map_or(shared.graph.is_none(), |last| {
            last.matches(shared.graph.as_ref(), &words)
                && last.envelope_routes == shared.motion.envelope.routes
                && last.instances == shared.motion.instances
                && last.second_trigger_mask == shared.motion.second_trigger_mask
        }) {
            continue;
        }
        let result = unsafe {
            (c.prepare)(
                c.context as *mut _,
                &cfg,
                u32::from(shared.graph.as_ref().is_some_and(|g| g.enabled)),
                nodes.as_ptr(),
                nodes.len().try_into().map_err(|_| "Too many audio nodes")?,
                routes.as_ptr(),
                routes
                    .len()
                    .try_into()
                    .map_err(|_| "Too many audio routes")?,
            )
        };
        if result < 0 {
            return Err("Cannot prepare audio matrix; current audio retained".into());
        }
        if result > 0 {
            c.last = Some(PublishedGraph {
                graph: shared.graph.clone(),
                params: words,
                instances: shared.motion.instances.clone(),
                envelope_routes: shared.motion.envelope.routes.clone(),
                second_trigger_mask: shared.motion.second_trigger_mask,
            });
        }
    }
    Ok(())
}
type Destroy = unsafe extern "C" fn(*mut libc::c_void);
type Readback = unsafe extern "C" fn(*mut libc::c_void, *mut f32, *mut f32, *mut u32);
type PostReadback = unsafe extern "C" fn(*mut libc::c_void, *mut f32);
pub struct Processor {
    context: *mut libc::c_void,
    process: Process,
    destroy: Destroy,
    readback: Readback,
    post_readback: PostReadback,
    post_mod_readback: PostReadback,
    envelope_readback: unsafe extern "C" fn(*mut libc::c_void, *mut f32, *mut u32),
    buffer: UnsafeCell<[f32; 4096]>,
    params: UnsafeCell<Params>,
    last_revision: Cell<u32>,
    _library: Library,
}
// The sole native converter caller owns mutable DSP/buffer access. UI accesses
// only the atomics above. Nothing exposes this handle to another audio consumer.
unsafe impl Send for Processor {}
unsafe impl Sync for Processor {}
impl Processor {
    pub fn load(path: &Path) -> Result<Self, String> {
        unsafe {
            let library = Library::new(path).map_err(|e| e.to_string())?;
            let abi = *library
                .get::<unsafe extern "C" fn() -> u32>(b"gr1_rings_abi\0")
                .map_err(|e| e.to_string())?;
            if abi() != PROCESSOR_ABI {
                return Err("Resonator ABI differs".into());
            }
            let params_size = *library
                .get::<unsafe extern "C" fn() -> u32>(b"gr1_rings_params_size\0")
                .map_err(|e| e.to_string())?;
            if params_size() as usize != std::mem::size_of::<Params>() {
                return Err("Resonator parameter size differs".into());
            }
            let create = *library
                .get::<unsafe extern "C" fn() -> *mut libc::c_void>(b"gr1_rings_create\0")
                .map_err(|e| e.to_string())?;
            let process = *library
                .get::<Process>(b"gr1_rings_process\0")
                .map_err(|e| e.to_string())?;
            let destroy = *library
                .get::<Destroy>(b"gr1_rings_destroy\0")
                .map_err(|e| e.to_string())?;
            let readback = *library
                .get::<Readback>(b"gr1_rings_readback\0")
                .map_err(|e| e.to_string())?;
            let post_readback = *library
                .get::<PostReadback>(b"gr1_post_fx_readback\0")
                .map_err(|e| e.to_string())?;
            let post_mod_readback = *library
                .get::<PostReadback>(b"gr1_post_mod_readback\0")
                .map_err(|e| e.to_string())?;
            let envelope_readback = *library
                .get::<unsafe extern "C" fn(*mut libc::c_void, *mut f32, *mut u32)>(
                    b"gr1_envelope_readback\0",
                )
                .map_err(|e| e.to_string())?;
            let context = create();
            if context.is_null() {
                return Err("Cannot prepare resonator".into());
            }
            let prepare = *library
                .get::<PrepareGraph>(b"gr1_graph_prepare\0")
                .map_err(|e| e.to_string())?;
            let collect = *library
                .get::<unsafe extern "C" fn(*mut libc::c_void)>(b"gr1_graph_collect\0")
                .map_err(|e| e.to_string())?;
            graph_controls().lock().unwrap().push(GraphControl {
                context: context as usize,
                prepare,
                collect,
                last: None,
            });
            controls().available.store(true, SeqCst);
            Ok(Self {
                context,
                process,
                destroy,
                readback,
                post_readback,
                post_mod_readback,
                envelope_readback,
                buffer: UnsafeCell::new([0.; 4096]),
                params: UnsafeCell::new(Params::defaults()),
                last_revision: Cell::new(u32::MAX),
                _library: library,
            })
        }
    }
    /// Caller is the one native audio thread. Returned scratch lives through
    /// the immediately following original converter call; no pointer escapes it.
    pub unsafe fn input(&self, frames: u32, input: *const f32) -> *const f32 {
        if frames == 0 || frames > 2048 || input.is_null() {
            return input;
        }
        let params = &mut *self.params.get();
        params.snapshot_if_changed(Some(&self.last_revision));
        let output = (*self.buffer.get()).as_mut_ptr();
        let changed = (self.process)(self.context, params, frames, input, output) != 0;
        let mut cv = [0.; 8];
        let mut effective = [0.; 7];
        let mut triggers = [0; 2];
        let mut meters = [0.; 4];
        let mut post_effective = [0.; 33];
        (self.readback)(
            self.context,
            cv.as_mut_ptr(),
            effective.as_mut_ptr(),
            triggers.as_mut_ptr(),
        );
        (self.post_readback)(self.context, meters.as_mut_ptr());
        (self.post_mod_readback)(self.context, post_effective.as_mut_ptr());
        let mut envelope = [0.; 2];
        let mut envelope_status = 0;
        (self.envelope_readback)(self.context, envelope.as_mut_ptr(), &mut envelope_status);
        let c = controls();
        c.live_revision.fetch_add(1, Relaxed);
        fence(AcqRel);
        for (a, v) in c.envelope.iter().zip([
            envelope[0].to_bits(),
            envelope[1].to_bits(),
            envelope_status,
        ]) {
            a.store(v, Relaxed);
        }

        for (a, v) in c.cv.iter().zip(cv) {
            a.store(v.to_bits(), Relaxed);
        }
        for (a, v) in c.effective.iter().zip(effective) {
            a.store(v.to_bits(), Relaxed);
        }
        for (a, v) in c.triggers.iter().zip(triggers) {
            a.store(v, Relaxed);
        }
        for (a, v) in c.post_meters.iter().zip(meters) {
            a.store(v.to_bits(), Relaxed);
        }
        for (a, v) in c.post_effective.iter().zip(post_effective) {
            a.store(v.to_bits(), Relaxed);
        }
        c.live_revision.fetch_add(1, Release);
        if changed {
            output
        } else {
            input
        }
    }
}
#[cfg(test)]
impl Processor {
    pub(crate) fn observed_node_frames(&self, id: u32) -> u32 {
        unsafe {
            let read = self
                ._library
                .get::<unsafe extern "C" fn(*mut libc::c_void, u32) -> u32>(
                    b"gr1_graph_node_frames\0",
                )
                .unwrap();
            read(self.context, id)
        }
    }
}
impl Drop for Processor {
    fn drop(&mut self) {
        let mut controls = graph_controls().lock().unwrap();
        controls.retain(|c| c.context != self.context as usize);
        unsafe { (self.destroy)(self.context) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publication_snapshot_matches_legacy_serialized_change_detection() {
        fn old_key(graph: &Option<crate::audio_graph::Graph>, cfg: Params) -> Vec<u8> {
            let mut key = serde_json::to_vec(&graph.as_ref().map(|g| g.encode())).unwrap();
            if graph.is_some() {
                let words: ParamWords = unsafe { std::mem::transmute(cfg) };
                for word in words {
                    key.extend_from_slice(&word.to_ne_bytes());
                }
            }
            key
        }
        let cfg = Params::defaults();
        let mut graph = crate::audio_graph::Graph::default();
        graph.add().unwrap();
        graph.add().unwrap();
        graph.routes[0].gain = 0.;
        let base = Some(graph.clone());
        let snapshot = PublishedGraph {
            graph: base.clone(),
            params: unsafe { std::mem::transmute(cfg) },
            instances: vec![],
            envelope_routes: vec![],
            second_trigger_mask: 0,
        };
        let mut variants = vec![None, base.clone()];
        for field in 0..12 {
            let mut g = graph.clone();
            match field {
                0 => g.enabled = !g.enabled,
                1 => g.next_id += 1,
                2 => g.second.set("rings_structure", 52.).unwrap(),
                3 => g.numberz.swap(0, 1),
                4 => g.numberz[0].bank.set("post_numberz_program", 7.).unwrap(),
                5 => g.numberz[0].bank.set("post_numberz_program", -0.).unwrap(),
                6 => g.numberz[0].bank.set("post_numberz_pot1", -0.).unwrap(),
                7 => g.numberz[0].bank.set("post_delay_time", 600.).unwrap(),
                8 => g.routes[0].gain = -0.,
                9 => g.routes.swap(0, 1),
                10 => g.routes[0].source.channel = 1,
                _ => {
                    g.routes.pop();
                }
            }
            variants.push(Some(g));
        }
        for alternative in variants {
            for change_params in [false, true] {
                let mut other = cfg;
                if change_params {
                    other.note += 1.;
                }
                let words: ParamWords = unsafe { std::mem::transmute(other) };
                assert_eq!(
                    snapshot.matches(alternative.as_ref(), &words),
                    old_key(&base, cfg) == old_key(&alternative, other)
                );
            }
        }
        let none = PublishedGraph {
            graph: None,
            params: unsafe { std::mem::transmute(cfg) },
            instances: vec![],
            envelope_routes: vec![],
            second_trigger_mask: 0,
        };
        let mut changed = cfg;
        changed.note += 1.;
        assert!(none.matches(None, &unsafe { std::mem::transmute(changed) }));
    }

    #[test]
    #[ignore = "requires current public DSP library; run compiled tests serially"]
    fn compiled_publication_retains_busy_latest_failure_and_context_lifecycle() {
        use std::sync::atomic::AtomicUsize;
        static COLLECT: AtomicUsize = AtomicUsize::new(0);
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "C" fn observed_collect(context: *mut libc::c_void) {
            CALLS.fetch_add(1, SeqCst);
            let real: unsafe extern "C" fn(*mut libc::c_void) =
                std::mem::transmute(COLLECT.load(SeqCst));
            real(context);
        }
        let path = std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap();
        let first = Processor::load(Path::new(&path)).unwrap();
        let context = first.context as usize;
        {
            let mut controls = graph_controls().lock().unwrap();
            let c = controls.iter_mut().find(|c| c.context == context).unwrap();
            COLLECT.store(c.collect as usize, SeqCst);
            c.collect = observed_collect;
        }
        CALLS.store(0, SeqCst);
        let mut shared = Shared::default();
        shared.graph = Some(crate::audio_graph::Graph::default());
        publish_shared(
            shared.sound,
            [0.; 7],
            shared.motion.raw([0.; 12]),
            shared.post.raw(),
        );
        let words = || {
            let mut cfg = Params::defaults();
            cfg.snapshot();
            unsafe { std::mem::transmute::<Params, ParamWords>(cfg) }
        };
        publish_graph(&shared).unwrap();
        publish_graph(&shared).unwrap();
        assert_eq!(CALLS.load(SeqCst), 2, "unchanged ticks still collect");
        let accepted = shared.clone();
        shared.graph.as_mut().unwrap().routes[0].gain = 0.75;
        publish_graph(&shared).unwrap();
        shared.graph.as_mut().unwrap().routes[0].gain = -0.25;
        publish_graph(&shared).unwrap();
        {
            let controls = graph_controls().lock().unwrap();
            assert!(controls
                .iter()
                .find(|c| c.context == context)
                .unwrap()
                .last
                .as_ref()
                .unwrap()
                .matches(accepted.graph.as_ref(), &words()));
        }
        let signal = [4096f32; 4096];
        unsafe {
            first.input(2048, signal.as_ptr());
        }
        publish_graph(&shared).unwrap();
        unsafe {
            first.input(2048, signal.as_ptr());
        }
        let count = CALLS.load(SeqCst);
        publish_graph(&shared).unwrap();
        assert_eq!(CALLS.load(SeqCst), count + 1);
        {
            let controls = graph_controls().lock().unwrap();
            assert!(controls
                .iter()
                .find(|c| c.context == context)
                .unwrap()
                .last
                .as_ref()
                .unwrap()
                .matches(shared.graph.as_ref(), &words()));
        }
        let second = Processor::load(Path::new(&path)).unwrap();
        publish_graph(&shared).unwrap();
        unsafe {
            second.input(2048, signal.as_ptr());
        }
        let mut invalid = shared.clone();
        invalid.graph.as_mut().unwrap().routes[0].source.channel = 99;
        assert!(publish_graph(&invalid).is_err());
        publish_graph(&shared).unwrap();
        {
            let controls = graph_controls().lock().unwrap();
            assert!(controls.iter().all(|c| c
                .last
                .as_ref()
                .unwrap()
                .matches(shared.graph.as_ref(), &words())));
        }
        drop(first);
        shared.graph.as_mut().unwrap().routes[0].gain = 0.5;
        publish_graph(&shared).unwrap();
        unsafe {
            second.input(2048, signal.as_ptr());
        }
        assert_eq!(graph_controls().lock().unwrap().len(), 1);
        drop(second);
        assert!(graph_controls().lock().unwrap().is_empty());
    }

    #[test]
    #[ignore = "requires ABI13 public DSP; run compiled tests serially"]
    fn compiled_excite_is_independent_and_keeps_source_time_across_callbacks() {
        unsafe {
            let lib = Library::new(std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap()).unwrap();
            let create = lib
                .get::<unsafe extern "C" fn() -> *mut libc::c_void>(b"gr1_rings_create\0")
                .unwrap();
            let process = lib.get::<Process>(b"gr1_rings_process\0").unwrap();
            let destroy = lib.get::<Destroy>(b"gr1_rings_destroy\0").unwrap();
            let run = |mode: usize, masks: [u32; 2], partition: usize, scatter: bool| {
                let mut shared = Shared::default();
                shared
                    .motion
                    .set("motion_marbles_enabled", if scatter { 1. } else { 0. })
                    .unwrap();
                shared.motion.set("motion_marbles_rate", 5.).unwrap();
                shared.motion.excite_masks = masks;
                shared.post.set("post_streams_enabled", 1.).unwrap();
                for id in ["post_streams_l_mode", "post_streams_r_mode"] {
                    shared.post.set(id, mode as f32).unwrap();
                }
                let mut cfg = Params::defaults();
                cfg.motion = shared.motion.raw([0.; 12]);
                cfg.post = shared.post.raw();
                let ctx = create();
                assert!(!ctx.is_null());
                let input: Vec<f32> = (0..44100)
                    .flat_map(|n| {
                        let v = (n as f32 * 0.043).sin() * 4096.;
                        [v, v * 0.7]
                    })
                    .collect();
                let mut output = vec![0.; input.len()];
                for start in (0..44100).step_by(partition) {
                    let frames = partition.min(44100 - start);
                    assert_eq!(
                        process(
                            ctx,
                            &cfg,
                            frames as u32,
                            input.as_ptr().add(start * 2),
                            output.as_mut_ptr().add(start * 2)
                        ),
                        1
                    );
                }
                destroy(ctx);
                assert!(output.iter().all(|v| v.is_finite()));
                output
            };
            for mode in 0..3 {
                let normal = run(mode, [0, 0], 512, true);
                assert_eq!(normal, run(mode, [0, 0], 512, false));
                for channel in 0..2 {
                    for mask in [1, 2, 4, 7] {
                        let mut masks = [0; 2];
                        masks[channel] = mask;
                        let gated = run(mode, masks, 512, true);
                        assert!(
                            gated
                                .iter()
                                .skip(channel)
                                .step_by(2)
                                .zip(normal.iter().skip(channel).step_by(2))
                                .any(|(a, b)| (a - b).abs() > 0.01),
                            "mode{mode} channel{channel} mask{mask} EXCITE must reach the audio"
                        );
                        assert!(
                            gated
                                .iter()
                                .skip(1 - channel)
                                .step_by(2)
                                .zip(normal.iter().skip(1 - channel).step_by(2))
                                .all(|(a, b)| a.to_bits() == b.to_bits()),
                            "unpatched channel must retain audio normalization"
                        );
                        let split = run(mode, masks, 73, true);
                        assert_eq!(
                            gated, split,
                            "EXCITE/source clock must ignore callback boundaries"
                        );
                        if mode > 0 {
                            let closed = run(mode, masks, 73, false);
                            // Skip the retained 5ms stage-enable fade. Exponential
                            // VCFA gain has a tiny nonzero floor at DAC code zero.
                            let peak = closed
                                .iter()
                                .skip(512 * 2 + channel)
                                .step_by(2)
                                .fold(0f32, |a, v| a.max(v.abs()));
                            assert!(
                                peak < 0.001,
                                "mode{mode} channel{channel} mask{mask}: stopped Scatter peak {peak}"
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn numberz_extensions_recall_without_putting_new_names_in_legacy_metadata() {
        let mut shared = Shared::default();
        shared.post.set("post_drive", 63.).unwrap();
        shared.post.set("post_numberz_enabled", 1.).unwrap();
        shared.post.set("post_numberz_program", 34.).unwrap();
        shared.post.set("post_numberz_pot1", 42.).unwrap();
        shared.motion.set_depth(0, 0, 12.).unwrap();
        shared.motion.set_depth(7, 1, 13.).unwrap();
        for t in 36..40 {
            shared.motion.set_depth(t, 2, 14.).unwrap();
        }
        shared.midi = [
            "post_numberz_pot0",
            "rings_note",
            "post_reverb_mix",
            "motion_depth_36_2",
            "motion_tides_rate",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, id)| crate::midi::Binding {
            channel: 0,
            cc: 20 + i as u8,
            target: crate::midi::target(id).unwrap(),
        })
        .collect();
        let encoded = shared.encode();
        assert_eq!(
            Shared::recall(&encoded, &Default::default()).unwrap(),
            shared
        );
        assert_eq!(
            encoded["motion"]["post_routes"].as_array().unwrap().len(),
            1
        );
        assert_eq!(
            encoded["motion"]["numberz_routes"]
                .as_array()
                .unwrap()
                .len(),
            4
        );
        assert_eq!(encoded["post_numberz"]["program"], "layer-loop");
        let mut stripped = encoded;
        stripped.as_object_mut().unwrap().remove("post_numberz");
        stripped.as_object_mut().unwrap().remove("numberz_midi");
        stripped["motion"]
            .as_object_mut()
            .unwrap()
            .remove("numberz_routes");
        let old = Shared::recall(&stripped, &Default::default()).unwrap();
        assert_eq!(old.post.get("post_numberz_enabled"), Some(0.));
        assert_eq!(old.post.get("post_drive"), Some(63.));
        assert_eq!(old.motion.depth(0, 0), 12.);
        assert_eq!(old.motion.depth(7, 1), 13.);
        assert_eq!(
            old.midi,
            vec![
                shared.midi[1].clone(),
                shared.midi[2].clone(),
                shared.midi[4].clone()
            ]
        );
        let mut macros = crate::macros::Bank::default();
        macros.0[0].routes[0] = crate::macros::Mapping {
            target: crate::macros::Target::from_id("post_numberz_pot0"),
            amount: 23.,
        };
        let saved = macros.encode();
        let value: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert!(value["macros"][0]["routes"][0]["target"].is_null());
        assert!(value["macros"][0]["routes"][0]["post_target"].is_null());
        assert_eq!(crate::macros::Bank::parse(&saved).unwrap(), macros);
    }
    #[test]
    fn filter_mapping_extensions_preserve_legacy_fields_and_exact_recall() {
        let mut shared = Shared::default();
        shared.motion.set_depth(0, 0, 17.).unwrap();
        shared.motion.set_depth(7, 1, 25.).unwrap();
        shared.midi = vec![
            crate::midi::Binding {
                channel: 0,
                cc: 20,
                target: crate::midi::target("post_reverb_mix").unwrap(),
            },
            crate::midi::Binding {
                channel: 0,
                cc: 21,
                target: 6,
            },
            crate::midi::Binding {
                channel: 0,
                cc: 22,
                target: 25 + 7 * 8,
            },
            crate::midi::Binding {
                channel: 0,
                cc: 23,
                target: 7,
            },
        ];
        let encoded = shared.encode();
        assert_eq!(
            encoded["motion"]["routes"][0]["target"],
            serde_json::json!("rings_note")
        );
        assert!(encoded["motion"]["routes"][1]["target"].is_null());
        assert_eq!(encoded["motion"]["routes"][1]["amount"], 0.);
        assert_eq!(encoded["motion"]["post_routes"][0]["slot"], 1);
        assert_eq!(encoded["midi"].as_array().unwrap().len(), 2);
        assert_eq!(
            Shared::recall(&encoded, &Default::default()).unwrap(),
            shared
        );
        let mut invalid = encoded.clone();
        invalid["motion"]["post_routes"][0]["slot"] = serde_json::json!(0);
        assert!(Shared::recall(&invalid, &Default::default()).is_err());
        let mut stripped = encoded;
        stripped["motion"]
            .as_object_mut()
            .unwrap()
            .remove("post_routes");
        stripped.as_object_mut().unwrap().remove("post_midi");
        let old_content = Shared::recall(&stripped, &Default::default()).unwrap();
        assert_eq!(old_content.motion.depth(0, 0), 17.);
        assert_eq!(old_content.motion.depth(7, 1), 0.);
        assert_eq!(
            old_content.midi,
            vec![shared.midi[1].clone(), shared.midi[3].clone()]
        );
        let mut macros = crate::macros::Bank::default();
        macros.0[0].routes[0] = crate::macros::Mapping {
            target: Some(crate::macros::Target::from_id("post_band1_frequency").unwrap()),
            amount: 25.,
        };
        let text = macros.encode();
        let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
        let row = &doc["macros"][0]["routes"][0];
        assert!(row["target"].is_null() && row.get("motion_target").is_none());
        assert_eq!(row["post_target"], "post_band1_frequency");
        assert_eq!(crate::macros::Bank::parse(&text).unwrap(), macros);
    }
    #[test]
    #[ignore = "requires ABI13 public DSP, run compiled tests serially"]
    fn compiled_mixed_and_dense_modulation_keep_a_sample_clock_across_partitions() {
        unsafe {
            let library =
                Library::new(std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap()).unwrap();
            let create = library
                .get::<unsafe extern "C" fn() -> *mut libc::c_void>(b"gr1_rings_create\0")
                .unwrap();
            let process = library.get::<Process>(b"gr1_rings_process\0").unwrap();
            let destroy = library.get::<Destroy>(b"gr1_rings_destroy\0").unwrap();
            let input: Vec<f32> = (0..22050)
                .flat_map(|n| {
                    [
                        (n as f32 * 0.103).sin() * 12000.,
                        (n as f32 * 0.071).cos() * 8000.,
                    ]
                })
                .collect();
            for dense in [false, true] {
                let mut shared = Shared::default();
                shared.motion.set("motion_tides_enabled", 1.).unwrap();
                shared.motion.set("motion_marbles_enabled", 1.).unwrap();
                shared.motion.set("motion_tides_rate", 2.31).unwrap();
                shared.post.set("post_drive_enabled", 1.).unwrap();
                if dense {
                    for id in [
                        "post_streams_enabled",
                        "post_bands_enabled",
                        "post_delay_enabled",
                        "post_reverb_enabled",
                    ] {
                        shared.post.set(id, 1.).unwrap();
                    }
                    for id in [
                        "rings_structure",
                        "rings_brightness",
                        "post_band1_frequency",
                        "post_band2_frequency",
                        "post_band3_frequency",
                        "post_reverb_mix",
                        "post_noise_tone",
                    ] {
                        let target = crate::motion::target_index(id).unwrap();
                        for source in 0..8 {
                            shared.motion.set_depth(target, source, 2.).unwrap();
                        }
                    }
                    shared.motion.trigger_mask = 5;
                } else {
                    shared.motion.set_depth(1, 0, 30.).unwrap();
                    shared
                        .motion
                        .set_depth(crate::motion::target_index("post_drive").unwrap(), 0, 20.)
                        .unwrap();
                }
                for model in 0..3 {
                    let mut params = Params::defaults();
                    params.enabled = 1;
                    params.model = model;
                    params.mix = 0.75;
                    params.motion = shared.motion.raw([0.; 12]);
                    params.post = shared.post.raw();
                    let render = |pattern: &[usize], empty: bool| {
                        let ctx = create();
                        assert!(!ctx.is_null());
                        let mut out = vec![0f32; input.len()];
                        let mut at = 0;
                        let mut index = 0;
                        while at < input.len() / 2 {
                            if empty {
                                assert_eq!(
                                    process(
                                        ctx,
                                        &params,
                                        0,
                                        input.as_ptr().add(at * 2),
                                        out.as_mut_ptr().add(at * 2)
                                    ),
                                    1
                                );
                            }
                            let frames = pattern[index % pattern.len()].min(input.len() / 2 - at);
                            index += 1;
                            assert_eq!(
                                process(
                                    ctx,
                                    &params,
                                    frames as u32,
                                    input.as_ptr().add(at * 2),
                                    out.as_mut_ptr().add(at * 2)
                                ),
                                1
                            );
                            at += frames;
                        }
                        destroy(ctx);
                        assert!(out.iter().all(|v| v.is_finite()));
                        out.into_iter().map(f32::to_bits).collect::<Vec<_>>()
                    };
                    let whole = render(&[1024], false);
                    for (pattern, empty) in [(&[7][..], false), (&[1, 13, 257, 64, 511][..], true)]
                    {
                        let split = render(pattern, empty);
                        let first_difference = whole.iter().zip(&split).position(|(a, b)| a != b);
                        assert!(first_difference.is_none(), "model{model} dense{dense}: callback boundary changes PCM at {first_difference:?}");
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "requires ABI13 public DSP, run compiled tests serially"]
    fn compiled_filter_sources_keep_gate_history_across_rings_enable() {
        unsafe {
            let library =
                Library::new(std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap()).unwrap();
            let create = library
                .get::<unsafe extern "C" fn() -> *mut libc::c_void>(b"gr1_rings_create\0")
                .unwrap();
            let process = library.get::<Process>(b"gr1_rings_process\0").unwrap();
            let readback = library
                .get::<unsafe extern "C" fn(*mut libc::c_void, *mut f32, *mut f32, *mut u32)>(
                    b"gr1_rings_readback\0",
                )
                .unwrap();
            let source_create = library
                .get::<unsafe extern "C" fn(u32) -> *mut libc::c_void>(b"gr1_motion_create\0")
                .unwrap();
            let source_process = library
                .get::<unsafe extern "C" fn(
                    *mut libc::c_void,
                    *const crate::motion::Settings,
                    u32,
                    *mut f32,
                    *mut u32,
                )>(b"gr1_motion_process\0")
                .unwrap();
            let source_destroy = library.get::<Destroy>(b"gr1_motion_destroy\0").unwrap();
            let destroy = library.get::<Destroy>(b"gr1_rings_destroy\0").unwrap();
            let mut shared = Shared::default();
            shared.motion.set("motion_tides_enabled", 1.).unwrap();
            shared.motion.set("motion_marbles_enabled", 1.).unwrap();
            shared.motion.set("motion_tides_rate", 2.31).unwrap();
            shared
                .motion
                .set_depth(crate::motion::target_index("post_drive").unwrap(), 0, 20.)
                .unwrap();
            shared.motion.trigger_mask = 2;
            shared.post.set("post_drive_enabled", 1.).unwrap();
            let mut params = Params::defaults();
            params.motion = shared.motion.raw([0.; 12]);
            params.post = shared.post.raw();
            let ctx = create();
            let source = source_create(44100);
            assert!(!ctx.is_null() && !source.is_null());
            let input = [0f32; 1024];
            let mut out = [0f32; 1024];
            let mut cv = [0f32; 8];
            let mut actual_cv = [0f32; 8];
            let mut effective = [0f32; 7];
            let mut triggers = [0u32; 2];
            let mut gates = 0u32;
            // An odd boundary also catches a zero-frame start consuming the
            // deliberate transport update before the first real sample.
            for (enabled, frames) in [(0, 257), (1, 255)] {
                params.enabled = enabled;
                assert_eq!(
                    process(ctx, &params, 0, input.as_ptr(), out.as_mut_ptr()),
                    1
                );
                assert_eq!(
                    process(ctx, &params, frames, input.as_ptr(), out.as_mut_ptr()),
                    1
                );
                source_process(
                    source,
                    &params.motion.settings,
                    frames,
                    actual_cv.as_mut_ptr(),
                    &mut gates,
                );
                readback(
                    ctx,
                    cv.as_mut_ptr(),
                    effective.as_mut_ptr(),
                    triggers.as_mut_ptr(),
                );
                assert_eq!(gates, 2, "independent original source holds T2 high");
                assert_eq!(
                    triggers,
                    [2, 0],
                    "Rings enable cannot manufacture a rising edge"
                );
            }
            let mut previous = gates;
            let mut rises = 0;
            let mut delivered = false;
            for _ in 0..44100 / 64 {
                process(ctx, &params, 64, input.as_ptr(), out.as_mut_ptr());
                source_process(
                    source,
                    &params.motion.settings,
                    64,
                    actual_cv.as_mut_ptr(),
                    &mut gates,
                );
                readback(
                    ctx,
                    cv.as_mut_ptr(),
                    effective.as_mut_ptr(),
                    triggers.as_mut_ptr(),
                );
                rises += u32::from(gates & !previous & 2 != 0);
                previous = gates;
                assert_eq!(triggers[0], gates);
                assert!(triggers[1] <= rises, "only genuine source edges can strum");
                if rises != 0 && triggers[1] == rises {
                    delivered = true;
                    break;
                }
            }
            assert!(delivered, "the next genuine T2 rise still strums");
            source_destroy(source);
            destroy(ctx);
        }
    }

    #[test]
    #[ignore = "requires ABI13 public DSP, run compiled tests serially"]
    fn compiled_filter_routes_resolve_all_controls_with_rings_off_and_preserve_partitions() {
        let path = std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap();
        let mut shared = Shared::default();
        shared.motion.set("motion_tides_enabled", 1.).unwrap();
        shared.motion.set("motion_tides_rate", 2.31).unwrap();
        for id in [
            "post_streams_enabled",
            "post_bands_enabled",
            "post_drive_enabled",
            "post_delay_enabled",
            "post_reverb_enabled",
        ] {
            shared.post.set(id, 1.).unwrap();
        }
        shared.post.set("post_noise", 20.).unwrap();
        let input: Vec<f32> = (0..44100)
            .flat_map(|n| {
                let a = (n as f32 * 0.103).sin() * if n % 2048 < 1024 { 18000. } else { 3000. };
                [a, (n as f32 * 0.071).cos() * 8000.]
            })
            .collect();
        let render = |shared: &Shared, block: usize| {
            let processor = Processor::load(Path::new(&path)).unwrap();
            publish_shared(
                shared.sound,
                [0.; 7],
                shared.motion.raw([0.; 12]),
                shared.post.raw(),
            );
            let mut output = Vec::with_capacity(input.len());
            for chunk in input.chunks(block * 2) {
                unsafe {
                    let data = processor.input((chunk.len() / 2) as u32, chunk.as_ptr());
                    output.extend_from_slice(std::slice::from_raw_parts(data, chunk.len()));
                }
            }
            assert!(output.iter().all(|v| v.is_finite()));
            (output, post_effective().unwrap())
        };
        // Independent oracle: original source CV, applied through the Rust
        // base-control conversion at64-frame boundaries, with no CV routes in
        // the tested processor. This catches a setter wired to the wrong field.
        let oracle = |bank: &Shared, target: usize, depth: f32| unsafe {
            let library = Library::new(&path).unwrap();
            let create = library
                .get::<unsafe extern "C" fn(u32) -> *mut libc::c_void>(b"gr1_motion_create\0")
                .unwrap();
            let process = library
                .get::<unsafe extern "C" fn(
                    *mut libc::c_void,
                    *const crate::motion::Settings,
                    u32,
                    *mut f32,
                    *mut u32,
                )>(b"gr1_motion_process\0")
                .unwrap();
            let destroy = library.get::<Destroy>(b"gr1_motion_destroy\0").unwrap();
            let source = create(44100);
            let mut cv = [0.; 8];
            let mut gates = 0;
            let processor = Processor::load(Path::new(&path)).unwrap();
            let mut output = Vec::with_capacity(input.len());
            for chunk in input.chunks(128) {
                process(
                    source,
                    &bank.motion.raw([0.; 12]).settings,
                    1,
                    cv.as_mut_ptr(),
                    &mut gates,
                );
                let id = crate::motion::target_id(target).unwrap();
                let (lo, hi, _) = crate::motion::target_range(target);
                let mut post = bank.post;
                post.set(id, (post.get(id).unwrap() + cv[0] * depth).clamp(lo, hi))
                    .unwrap();
                publish_shared(
                    bank.sound,
                    [0.; 7],
                    crate::motion::Raw::default(),
                    post.raw(),
                );
                let ptr = processor.input((chunk.len() / 2) as u32, chunk.as_ptr());
                output.extend_from_slice(std::slice::from_raw_parts(ptr, chunk.len()));
                let remaining = (chunk.len() / 2 - 1) as u32;
                if remaining > 0 {
                    process(
                        source,
                        &bank.motion.raw([0.; 12]).settings,
                        remaining,
                        cv.as_mut_ptr(),
                        &mut gates,
                    );
                }
            }
            destroy(source);
            output
        };
        // Independent original-source handle gives the CV at the last64-sample
        // control instant, without borrowing the processor's effective output.
        let cv = unsafe {
            let library = Library::new(&path).unwrap();
            let create = library
                .get::<unsafe extern "C" fn(u32) -> *mut libc::c_void>(b"gr1_motion_create\0")
                .unwrap();
            let process = library
                .get::<unsafe extern "C" fn(
                    *mut libc::c_void,
                    *const crate::motion::Settings,
                    u32,
                    *mut f32,
                    *mut u32,
                )>(b"gr1_motion_process\0")
                .unwrap();
            let destroy = library.get::<Destroy>(b"gr1_motion_destroy\0").unwrap();
            let context = create(44100);
            let mut cv = [0.; 8];
            let mut gates = 0;
            let mut left = 44097;
            while left > 0 {
                let n = left.min(4096);
                process(
                    context,
                    &shared.motion.raw([0.; 12]).settings,
                    n,
                    cv.as_mut_ptr(),
                    &mut gates,
                );
                left -= n;
            }
            destroy(context);
            cv
        };
        assert!(cv[0].abs() > 0.01);
        let (reference, _) = render(&shared, 1024);
        for target in 7..crate::motion::TARGET_COUNT {
            let mut bank = shared.clone();
            let gated_reference = if target >= 36 {
                bank.post.set("post_numberz_enabled", 1.).unwrap();
                let program = crate::numberz::programs()
                    .iter()
                    .position(|p| p.id == "copper-drive")
                    .unwrap();
                bank.post
                    .set("post_numberz_program", program as f32)
                    .unwrap();
                Some(render(&bank, 1024).0)
            } else if target == 35 {
                bank.post.set("post_streams_l_mode", 1.).unwrap();
                bank.post.set("post_streams_r_mode", 1.).unwrap();
                bank.post.set("post_streams_excite", 8.).unwrap();
                Some(render(&bank, 1024).0)
            } else {
                None
            };
            let depth =
                crate::motion::depth_limit(target) * if target % 2 == 0 { 0.25 } else { -0.25 };
            bank.motion.set_depth(target, 0, depth).unwrap();
            let (output, actual) = render(&bank, 1024);
            let n = target - 7;
            let id = crate::post_fx::MOD_IDS[n];
            let (lo, hi, _) = crate::motion::target_range(target);
            let expected = (bank.post.get(id).unwrap() + cv[0] * depth).clamp(lo, hi);
            assert!(
                (actual[n] - expected).abs() < 0.002,
                "{id}: actual={} expected={expected}",
                actual[n]
            );
            for other in 0..33 {
                if other != n {
                    assert!(
                        (actual[other] - bank.post.get(crate::post_fx::MOD_IDS[other]).unwrap())
                            .abs()
                            < 0.002
                    );
                }
            }
            assert!(output.iter().any(|v| v.abs() > 1.));
            let expected_audio = oracle(&bank, target, depth);
            let maximum_delta = output
                .iter()
                .zip(expected_audio)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(
                maximum_delta < 1.,
                "{id}: wrong audio setter, max delta={maximum_delta}"
            );
            let original = gated_reference.as_ref().unwrap_or(&reference);
            assert!(
                output
                    .iter()
                    .zip(original)
                    .any(|(a, b)| (a - b).abs() > 0.0001),
                "{id} route must change actual audio"
            );
        }
        for target in 7..crate::motion::TARGET_COUNT {
            shared
                .motion
                .set_depth(target, target % 8, crate::motion::depth_limit(target) * 0.2)
                .unwrap();
        }
        let (whole, _) = render(&shared, 1024);
        let (split, _) = render(&shared, 7);
        assert_eq!(
            whole, split,
            "CV control cadence is independent of host callback partitions"
        );
        let mut dry_routes = shared.clone();
        dry_routes.motion.set("motion_tides_enabled", 0.).unwrap();
        let (routed, _) = render(&dry_routes, 128);
        dry_routes.motion.routes.fill(Default::default());
        let (base, _) = render(&dry_routes, 128);
        assert_eq!(
            routed, base,
            "disabled sources retain exact base processing"
        );
    }
    #[test]
    #[ignore = "requires ABI10 public DSP library; run compiled tests serially"]
    fn compiled_all_supported_pairs_reach_audio_owned_effective_controls() {
        let p = Processor::load(Path::new(
            &std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap(),
        ))
        .unwrap();
        let mut shared = Shared::default();
        shared.sound.set("rings_enabled", 1.).unwrap();
        shared.motion.set("motion_tides_enabled", 1.).unwrap();
        shared.motion.set("motion_marbles_enabled", 1.).unwrap();
        shared.motion.set("motion_marbles_rate", 10.).unwrap();
        shared.motion.trigger_mask = 7;
        for target in 0..crate::motion::TARGET_COUNT {
            for source in 0..8 {
                shared
                    .motion
                    .set_depth(target, source, (source + target + 1) as f32 * 0.25)
                    .unwrap();
            }
        }
        publish_shared(
            shared.sound,
            [0.; 7],
            shared.motion.raw([0.; 12]),
            shared.post.raw(),
        );
        for _ in 0..22017 {
            unsafe {
                p.input(1, [1000., 500.].as_ptr());
            }
        }
        let (cv, actual, gates) = live().unwrap();
        assert!(cv.iter().any(|v| v.abs() > 0.01));
        assert!(gates[1] > 0);
        for target in 0..7 {
            let base = shared.sound.get(MOD_IDS[target]).unwrap();
            let offset: f32 = (0..8)
                .map(|source| cv[source] * (source + target + 1) as f32 * 0.25)
                .sum();
            let expected = (base + offset).clamp(
                if target == 0 { 24. } else { 0. },
                if target == 0 { 96. } else { 100. },
            );
            assert!(
                (actual[target] - expected).abs() < 0.0001,
                "target{target}: {} != {expected}",
                actual[target]
            );
        }
        let actual_post = post_effective().unwrap();
        for target in 7..crate::motion::TARGET_COUNT {
            let id = crate::motion::target_id(target).unwrap();
            let base = shared.post.get(id).unwrap();
            let offset: f32 = (0..8)
                .map(|source| cv[source] * (source + target + 1) as f32 * 0.25)
                .sum();
            let (lo, hi, _) = crate::motion::target_range(target);
            let expected = (base + offset).clamp(lo, hi);
            assert!(
                (actual_post[target - 7] - expected).abs() < 0.003,
                "{id}: {} != {expected}",
                actual_post[target - 7]
            );
        }
        publish(Sound::default(), [0.; 7]);
    }
    #[test]
    #[ignore = "requires the current public DSP library; run compiled tests serially"]
    fn compiled_post_effects_work_with_rings_off_and_return_to_exact_dry() {
        let path = std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap();
        let input: Vec<f32> = (0..256)
            .map(|n| if n % 2 == 0 { 10000. } else { 2500. })
            .collect();
        for stage in [
            "post_streams_enabled",
            "post_bands_enabled",
            "post_drive_enabled",
            "post_delay_enabled",
            "post_reverb_enabled",
        ] {
            for mode in 0..if stage == "post_streams_enabled" {
                3
            } else {
                1
            } {
                let p = Processor::load(Path::new(&path)).unwrap();
                let mut bank = crate::post_fx::Bank::default();
                bank.set(stage, 1.).unwrap();
                bank.set("post_streams_l_mode", mode as f32).unwrap();
                bank.set("post_streams_r_mode", mode as f32).unwrap();
                publish_shared(Sound::default(), [0.; 7], Default::default(), bank.raw());
                let mut changed = false;
                for _ in 0..128 {
                    unsafe {
                        let out = p.input(128, input.as_ptr());
                        assert_ne!(out, input.as_ptr(), "{stage} processes with Rings Off");
                        let out = std::slice::from_raw_parts(out, 256);
                        assert!(out.iter().all(|v| v.is_finite() && v.abs() < 100000.));
                        changed |= out.iter().zip(&input).any(|(a, b)| (a - b).abs() > 1.);
                    }
                }
                assert!(changed, "{stage} reaches actual audio");
                publish_shared(
                    Sound::default(),
                    [0.; 7],
                    Default::default(),
                    Default::default(),
                );
                unsafe {
                    p.input(128, input.as_ptr());
                    p.input(128, input.as_ptr());
                    assert_eq!(
                        p.input(128, input.as_ptr()),
                        input.as_ptr(),
                        "bypass returns the native input pointer"
                    );
                }
            }
        }
        publish(Sound::default(), [0.; 7]);
    }
    #[test]
    #[ignore = "requires original Rings/Tides/Marbles library"]
    fn compiled_motion_sources_routes_and_source_macro_crossmodulation() {
        use crate::macros::{Bank, Mapping, Target};
        let p = Processor::load(Path::new(
            &std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap(),
        ))
        .unwrap();
        let mut bank = Bank::default();
        bank.1.set("rings_enabled", 1.).unwrap();
        bank.2.set("motion_tides_enabled", 1.).unwrap();
        bank.2.set("motion_marbles_enabled", 1.).unwrap();
        bank.2.routes[0] = crate::motion::Route {
            source: 0,
            target: 1,
            amount: 30.,
        };
        bank.2.routes[1] = crate::motion::Route {
            source: 4,
            target: 3,
            amount: -40.,
        };
        bank.0[0].value = 50.;
        bank.0[0].lfo.enabled = true;
        bank.0[0].lfo.depth = 50.;
        bank.0[0].routes[0] = Mapping {
            target: Some(Target(16)),
            amount: 0.8,
        };
        let saved = bank.encode();
        let offsets = bank.offsets(1.25, 0);
        let raw = bank.2.raw(
            offsets[Target::RINGS_END..Target::MOTION_END]
                .try_into()
                .unwrap(),
        );
        assert!((raw.settings.tides_hz - 1.).abs() < 1e-6);
        publish_motion(
            bank.1,
            offsets[Target::NATIVE_COUNT..Target::RINGS_END]
                .try_into()
                .unwrap(),
            raw,
        );
        let input = [1000.; 1024];
        let mut first = None;
        let mut moved = false;
        for _ in 0..64 {
            unsafe {
                let output = std::slice::from_raw_parts(p.input(512, input.as_ptr()), 1024);
                assert!(output.iter().all(|v| v.is_finite()));
            }
            let (cv, effective, _) = live().unwrap();
            assert!(cv.iter().all(|v| v.is_finite() && v.abs() <= 1.));
            assert!((0.0..=100.).contains(&effective[1]));
            if let Some(previous) = first {
                moved |= cv != previous;
            } else {
                first = Some(cv);
            }
        }
        assert!(moved);
        assert_ne!(live().unwrap().1[1], 35.);
        assert_eq!(bank.encode(), saved);
        bank.1.set("rings_bypass", 1.).unwrap();
        publish_motion(bank.1, [0.; 7], raw);
        let prior = live().unwrap().0;
        unsafe {
            p.input(512, input.as_ptr());
        }
        assert_ne!(
            live().unwrap().0,
            prior,
            "warm bypass keeps sources running"
        );
        publish(crate::resonator::Sound::default(), [0.; 7]);
        unsafe {
            p.input(512, input.as_ptr());
            assert_eq!(p.input(512, input.as_ptr()), input.as_ptr());
        }
        assert_eq!(live().unwrap().0, [0.; 8]);
    }
    #[test]
    #[ignore = "requires separately built original Rings processor library"]
    fn compiled_macro_offsets_reach_dsp_without_changing_saved_bases() {
        use crate::macros::{Bank, Mapping, Target};
        let file = std::env::var("GR1_RESONATOR_TEST_LIBRARY").unwrap();
        let p = Processor::load(Path::new(&file)).unwrap();
        let mut bank = Bank::default();
        bank.1.set("rings_enabled", 1.).unwrap();
        bank.1.set("rings_mix", 100.).unwrap();
        bank.0[0].value = 50.;
        for (r, (id, amount)) in [(9, 12.), (10, 20.), (11, 50.), (12, -100.)]
            .into_iter()
            .enumerate()
        {
            bank.0[0].routes[r] = Mapping {
                target: Some(Target(id)),
                amount,
            };
        }
        bank.0[1].value = 100.;
        for (r, (id, amount)) in [(13, 80.), (14, -60.), (15, 100.)].into_iter().enumerate() {
            bank.0[1].routes[r] = Mapping {
                target: Some(Target(id)),
                amount,
            };
        }
        let saved = bank.encode();
        let offsets = bank.offsets(0., 0);
        publish(
            bank.1,
            offsets[Target::NATIVE_COUNT..Target::RINGS_END]
                .try_into()
                .unwrap(),
        );
        let mut params = Params::defaults();
        params.snapshot();
        assert_eq!(params.note, 54.);
        assert!((params.structure - 0.45).abs() < 1e-6);
        assert!((params.brightness - 0.9).abs() < 1e-6);
        assert!((params.damping - 0.2).abs() < 1e-6);
        assert_eq!(params.position, 1.);
        assert!((params.mix - 0.4).abs() < 1e-6);
        assert_eq!(params.width, 1.);
        let input: Vec<f32> = (0..2048)
            .map(|i| if i % 2 == 0 { 1000. } else { -600. })
            .collect();
        unsafe {
            let output = std::slice::from_raw_parts(p.input(1024, input.as_ptr()), 2048);
            assert!(output.iter().all(|v| v.is_finite()));
            assert!(output[1024..].iter().any(|v| v.abs() > 1.));
        }
        bank.0[0].lfo.enabled = true;
        let offsets = bank.offsets(1.25, 0);
        publish(
            bank.1,
            offsets[Target::NATIVE_COUNT..Target::RINGS_END]
                .try_into()
                .unwrap(),
        );
        params.snapshot();
        assert_eq!(params.note, 60.);
        assert_eq!(params.brightness, 1.);
        assert_eq!(params.damping, 0.);
        bank.0[0].lfo.enabled = false;
        assert_eq!(bank.encode(), saved);
        assert_eq!(bank.1.get("rings_note"), Some(48.));
        publish(Sound::default(), [0.; 7]);
        unsafe {
            p.input(1024, input.as_ptr());
            assert_eq!(p.input(1024, input.as_ptr()), input.as_ptr());
        }
    }
    #[test]
    #[ignore = "requires the separately built original Rings processor library"]
    fn compiled_processor_preserves_native_scale_bypass_off_and_fresh_enable() {
        let file = std::env::var("GR1_RESONATOR_TEST_LIBRARY").expect("processor library required");
        let p = Processor::load(Path::new(&file)).unwrap();
        let input: Vec<f32> = (0..2048).map(|i| ((i % 101) as f32 - 50.) * 300.).collect();
        let original = input.clone();
        unsafe {
            assert_eq!(p.input(1024, input.as_ptr()), input.as_ptr());
        }
        set("rings_bypass", 1.).unwrap();
        set("rings_enabled", 1.).unwrap();
        unsafe {
            let ptr = p.input(1024, input.as_ptr());
            assert_ne!(ptr, input.as_ptr());
            let output = std::slice::from_raw_parts(ptr, 2048);
            assert_eq!(&output[1024..], &input[768..1792]);
        }
        assert_eq!(input, original);
        set("rings_bypass", 0.).unwrap();
        unsafe {
            let output = std::slice::from_raw_parts(p.input(1024, input.as_ptr()), 2048);
            assert!(output.iter().all(|x| x.is_finite()));
            assert!(output.iter().zip(&input).any(|(a, b)| (a - b).abs() > 1.));
        }
        // The two upstream outputs split pickups/voices rather than providing
        // a centered stereo mix. Width affects only wet, before dry mixing.
        set("rings_mix", 100.).unwrap();
        set("rings_voices", 2.).unwrap();
        set("rings_width", 0.).unwrap();
        unsafe {
            let output = std::slice::from_raw_parts(p.input(1024, input.as_ptr()), 2048);
            assert!(output[1024..].chunks_exact(2).all(|f| f[0] == f[1]));
            assert!(output[1024..].iter().any(|v| v.abs() > 1.));
        }
        set("rings_width", 100.).unwrap();
        unsafe {
            let output = std::slice::from_raw_parts(p.input(1024, input.as_ptr()), 2048);
            assert!(output[1024..].chunks_exact(2).any(|f| f[0] != f[1]));
        }
        set("rings_mix", 0.).unwrap();
        unsafe {
            let output = std::slice::from_raw_parts(p.input(1024, input.as_ptr()), 2048);
            assert_eq!(&output[1024..], &input[768..1792]);
        }
        set("rings_mix", 35.).unwrap();
        set("rings_width", 0.).unwrap();
        set("rings_enabled", 0.).unwrap();
        unsafe {
            let output = std::slice::from_raw_parts(p.input(1024, input.as_ptr()), 2048);
            assert_eq!(&output[1024..], &input[1024..]);
            assert_eq!(p.input(1024, input.as_ptr()), input.as_ptr());
        }
        let silence = vec![0.; 2048];
        set("rings_enabled", 1.).unwrap();
        unsafe {
            let output = std::slice::from_raw_parts(p.input(1024, silence.as_ptr()), 2048);
            assert!(
                output.iter().all(|&x| x == 0.),
                "enabling must not replay stale audio"
            );
        }
        set("rings_enabled", 0.).unwrap();
    }
}
