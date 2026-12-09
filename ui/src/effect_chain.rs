//! Complete effect-chain recall data. Shared remains the only live owner.
use crate::{
    audio_graph::Graph,
    post_fx::Bank,
    resonator::{Shared, Sound},
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub linear: bool,
    pub sound: Sound,
    pub post: Bank,
    pub graph: Graph,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metadata {
    pub name: String,
    pub entry: String,
    pub reference: Option<Preset>,
    pub saved: Option<Preset>,
    pub legacy_checked: bool,
    pub mappings: BTreeMap<String, BTreeMap<u32, u32>>,
}
#[derive(Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub preset: Preset,
}
impl Preset {
    pub fn capture(shared: &Shared) -> Self {
        let linear = !shared.graph.as_ref().is_some_and(|g| g.enabled);
        let mut graph = if linear {
            Graph::default()
        } else {
            shared.graph.clone().unwrap()
        };
        graph.numberz.retain(|n| {
            graph
                .routes
                .iter()
                .any(|r| r.source.node == n.id || r.destination.node == n.id)
        });
        graph.next_id = graph.numberz.iter().map(|n| n.id + 1).max().unwrap_or(9);
        graph.enabled = !linear;
        if !graph
            .routes
            .iter()
            .any(|r| r.source.node == 2 || r.destination.node == 2)
        {
            graph.second = Sound::default();
        }
        Self {
            linear,
            sound: shared.sound,
            post: shared.post,
            graph,
        }
    }
    pub fn encode(&self) -> Value {
        json!({"linear":self.linear,"sound":self.sound.encode(),"post":self.post.encode(),"graph":self.graph.encode()})
    }
    pub fn parse(value: &Value) -> Result<Self, String> {
        Ok(Self {
            linear: value["linear"].as_bool().ok_or("Missing chain mode")?,
            sound: Sound::parse(&value["sound"])?,
            post: Bank::parse(&value["post"])?,
            graph: Graph::parse(&value["graph"])?.ok_or("Missing chain graph")?,
        })
    }
}
impl Metadata {
    pub fn encode(&self) -> Value {
        json!({"version":1,"name":self.name,"entry":self.entry,"reference":self.reference.as_ref().map(Preset::encode),"saved":self.saved.as_ref().map(Preset::encode),"legacy_checked":self.legacy_checked,"mappings":self.mappings})
    }
    pub fn parse(v: &Value) -> Result<Self, String> {
        if v.is_null() {
            return Ok(Self::default());
        }
        if v["version"] != 1 {
            return Err("Unsupported chain metadata".into());
        }
        Ok(Self {
            name: v["name"].as_str().unwrap_or("").into(),
            entry: v["entry"].as_str().unwrap_or("").into(),
            reference: if v["reference"].is_null() {
                None
            } else {
                Some(Preset::parse(&v["reference"])?)
            },
            saved: if v["saved"].is_null() {
                None
            } else {
                Some(Preset::parse(&v["saved"])?)
            },
            legacy_checked: v["legacy_checked"].as_bool().unwrap_or(false),
            mappings: serde_json::from_value(v["mappings"].clone())
                .map_err(|_| "Invalid chain identities")?,
        })
    }
}
/// Retain the pre-preset custom topology once; never writes a library file.
pub fn preserve_saved(shared: &mut Shared) {
    if !shared.chain.legacy_checked {
        shared.chain.legacy_checked = true;
        if let Some(g) = &shared.graph {
            let saved = Preset {
                linear: false,
                sound: shared.sound,
                post: shared.post,
                graph: g.clone(),
            };
            shared.chain.mappings.insert(
                "saved-routing".into(),
                g.numberz.iter().map(|n| (n.id, n.id)).collect(),
            );
            shared.chain.saved = Some(saved);
        }
    }
}
impl Entry {
    pub fn encode(&self) -> Value {
        json!({"version":1,"id":self.id,"name":self.name,"chain":self.preset.encode()})
    }
    pub fn parse(v: &Value) -> Result<Self, String> {
        if v["version"] != 1 {
            return Err("Unsupported effect chain".into());
        }
        Ok(Self {
            id: v["id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or("Missing chain identity")?
                .into(),
            name: v["name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or("Missing chain name")?
                .into(),
            preset: Preset::parse(&v["chain"])?,
        })
    }
    pub fn load(path: &Path) -> Result<Self, String> {
        // A saved chain is a few kilobytes; a huge file is refused unread.
        if std::fs::metadata(path).is_ok_and(|m| m.len() > 1 << 20) {
            return Err("Effect chain file too large".into());
        }
        Self::parse(
            &serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
                .map_err(|e| format!("Invalid effect chain: {e}"))?,
        )
    }
    /// Save a portable definition, retaining this entry's local role identities.
    /// Already-owned live instances remain with their entry until explicit recall.
    pub fn prepare_save(
        &mut self,
        current: &Shared,
        previous: Option<&Entry>,
    ) -> BTreeMap<u32, u32> {
        let mut owned = current
            .chain
            .mappings
            .get(&self.id)
            .cloned()
            .unwrap_or_default();
        let others: std::collections::BTreeSet<_> = current
            .chain
            .mappings
            .iter()
            .filter(|(entry, _)| **entry != self.id)
            .flat_map(|(_, map)| map.values().copied())
            .collect();
        owned.retain(|_, id| !others.contains(id));
        let prior_roles: Vec<_> = previous
            .into_iter()
            .flat_map(|e| e.preset.graph.numberz.iter().map(|n| n.id))
            .collect();
        let mut available = prior_roles.clone();
        let mut remap = BTreeMap::new();
        // Preserve known roles first, including when live IDs differ after recall
        // into another performance. Remaining roles follow the saved slot order.
        for n in &self.preset.graph.numberz {
            if let Some((&role, _)) = owned.iter().find(|(_, id)| **id == n.id) {
                remap.insert(n.id, role);
                available.retain(|r| *r != role);
            }
        }
        let mut next_role = prior_roles
            .iter()
            .chain(owned.keys())
            .copied()
            .max()
            .unwrap_or(8)
            + 1;
        for n in &self.preset.graph.numberz {
            let role = *remap.entry(n.id).or_insert_with(|| {
                if !available.is_empty() {
                    available.remove(0)
                } else {
                    let role = next_role;
                    next_role += 1;
                    role
                }
            });
            if !owned.contains_key(&role) && !others.contains(&n.id) {
                owned.insert(role, n.id);
            }
        }
        for n in &mut self.preset.graph.numberz {
            n.id = remap[&n.id];
        }
        for r in &mut self.preset.graph.routes {
            if r.source.node >= 9 {
                r.source.node = remap[&r.source.node];
            }
            if r.destination.node >= 9 {
                r.destination.node = remap[&r.destination.node];
            }
        }
        self.preset.graph.next_id = self
            .preset
            .graph
            .numberz
            .iter()
            .map(|n| n.id + 1)
            .max()
            .unwrap_or(9);
        owned
    }
    pub fn apply(&self, current: &Shared) -> Result<Shared, String> {
        let mut next = current.clone();
        preserve_saved(&mut next);
        let mut g = next.graph.clone().unwrap_or_default();
        // Deletion never makes an old mapping eligible to commandeer another ID.
        for map in next.chain.mappings.values_mut() {
            map.retain(|_, id| g.numberz.iter().any(|n| n.id == *id));
        }
        next.chain.mappings.retain(|_, map| !map.is_empty());
        if !self.preset.linear {
            // Old metadata may contain aliases from earlier Save-as behavior.
            // Saved routing retains its original IDs; other recalls allocate their
            // own block rather than overwrite another entry's disconnected state.
            let occupied: std::collections::BTreeSet<_> = next
                .chain
                .mappings
                .iter()
                .filter(|(entry, _)| **entry != self.id)
                .flat_map(|(_, map)| map.values().copied())
                .collect();
            if self.id == "saved-routing" {
                let reserved: std::collections::BTreeSet<_> = next
                    .chain
                    .mappings
                    .get(&self.id)
                    .into_iter()
                    .flat_map(|map| map.values().copied())
                    .collect();
                for (entry, map) in &mut next.chain.mappings {
                    if entry != &self.id {
                        map.retain(|_, id| !reserved.contains(id));
                    }
                }
            }
            let map = next.chain.mappings.entry(self.id.clone()).or_default();
            if self.id != "saved-routing" {
                map.retain(|_, id| !occupied.contains(id));
            }
            for n in &self.preset.graph.numberz {
                let id = match map.get(&n.id) {
                    Some(id) => *id,
                    None => {
                        let id = g.add()?;
                        map.insert(n.id, id);
                        id
                    }
                };
                g.numberz.iter_mut().find(|n| n.id == id).unwrap().bank = n.bank;
            }
            let remap = |id: u32| {
                if id >= 9 {
                    map.get(&id).copied().ok_or("Missing chain role")
                } else {
                    Ok(id)
                }
            };
            let mut routes = self.preset.graph.routes.clone();
            for r in &mut routes {
                r.source.node = remap(r.source.node)?;
                r.destination.node = remap(r.destination.node)?;
            }
            g.routes = routes;
            if g.routes
                .iter()
                .any(|r| r.source.node == 2 || r.destination.node == 2)
            {
                g.second = self.preset.graph.second;
            }
        }
        g.enabled = !self.preset.linear;
        next.graph = Some(g);
        next.sound = self.preset.sound;
        next.post = self.preset.post;
        next.chain.name = self.name.clone();
        next.chain.entry = self.id.clone();
        next.chain.reference = Some(Preset::capture(&next));
        Ok(next)
    }
}
pub fn new_identity() -> String {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    format!(
        "user-{}-{}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        std::process::id(),
        COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}
/// A serial chain through `nodes`, from Granular and back to Out, each link a
/// unity stereo pair.
fn serial(nodes: &[u32]) -> Graph {
    let mut graph = Graph::default();
    graph.routes.clear();
    let mut path = vec![0];
    path.extend_from_slice(nodes);
    path.push(0);
    for pair in path.windows(2) {
        graph.replace_pair(pair[0], pair[1], &[(0, 0, 1.), (1, 1, 1.)]);
    }
    graph
}
/// Set a primary FV-1 program with its own default controls.
fn program(post: &mut Bank, index: usize, mix: f32) {
    post.set("post_numberz_enabled", 1.).unwrap();
    post.set("post_numberz_program", index as f32).unwrap();
    for (i, v) in crate::numberz::program(index)
        .defaults
        .into_iter()
        .enumerate()
    {
        post.set(crate::numberz::CONTROLS[i], v * 100.).unwrap();
    }
    post.set("post_numberz_mix", mix).unwrap();
}
fn settings<T>(bank: &mut T, set: fn(&mut T, &str, f32) -> Result<(), String>, v: &[(&str, f32)]) {
    for (id, value) in v {
        set(bank, id, *value).unwrap();
    }
}
pub fn factories(shared: &Shared) -> Vec<Entry> {
    // The stock GR-1 path: every Phoenix module off at its default settings,
    // so only the original engine (with its own Patch FX) reaches Out.
    let original = Preset {
        linear: true,
        sound: Sound::default(),
        post: Bank::default(),
        graph: Graph {
            enabled: false,
            ..Default::default()
        },
    };
    let mut linear = Preset::capture(shared);
    linear.linear = true;
    linear.graph = Graph::default();
    linear.graph.enabled = false;
    let mut echo = Preset {
        linear: false,
        sound: shared.sound,
        post: shared.post,
        graph: Graph::default(),
    };
    echo.post.set("post_numberz_enabled", 1.).unwrap();
    echo.post.set("post_numberz_program", 0.).unwrap();
    for (i, v) in crate::numberz::program(0).defaults.into_iter().enumerate() {
        echo.post
            .set(crate::numberz::CONTROLS[i], v * 100.)
            .unwrap();
    }
    echo.graph.routes.clear();
    for (s, d) in [(0, 6), (6, 8), (8, 0)] {
        echo.graph.replace_pair(s, d, &[(0, 0, 1.), (1, 1, 1.)]);
    }
    echo.post.set("post_numberz_mix", 35.).unwrap();
    echo.post.set("post_reverb_enabled", 1.).unwrap();
    echo.post.set("post_reverb_mix", 18.).unwrap();
    let mut parallel = echo.clone();
    parallel.post.set("post_numberz_mix", 100.).unwrap();
    parallel.post.set("post_reverb_enabled", 1.).unwrap();
    let id = parallel.graph.add().unwrap();
    let bank = &mut parallel.graph.numberz[0].bank;
    bank.set("post_numberz_program", 1.).unwrap();
    bank.set("post_numberz_enabled", 1.).unwrap();
    bank.set("post_numberz_mix", 100.).unwrap();
    for (s, d, v) in [(0, id, 1.), (6, 8, 0.5), (id, 8, 0.5)] {
        parallel.graph.replace_pair(s, d, &[(0, 0, v), (1, 1, v)]);
    }
    let mut dual = echo.clone();
    dual.sound.set("rings_enabled", 1.).unwrap();
    dual.sound.set("rings_model", 0.).unwrap();
    dual.sound.set("rings_mix", 65.).unwrap();
    dual.graph.second.set("rings_enabled", 1.).unwrap();
    dual.graph.second.set("rings_model", 2.).unwrap();
    dual.graph.second.set("rings_note", 55.).unwrap();
    dual.graph.second.set("rings_mix", 65.).unwrap();
    dual.post.set("post_numberz_enabled", 0.).unwrap();
    dual.graph.remove_pair(0, 6);
    dual.graph.remove_pair(6, 8);
    for (s, d, v) in [(0, 1, 1.), (0, 2, 1.), (1, 8, 0.5), (2, 8, 0.5)] {
        dual.graph.replace_pair(s, d, &[(0, 0, v), (1, 1, v)]);
    }
    let base = Preset {
        linear: false,
        sound: shared.sound,
        post: shared.post,
        graph: Graph::default(),
    };
    // Grains swell through Bloom Reverb, long repeats and a long, dark hall.
    let mut wash = base.clone();
    wash.graph = serial(&[6, 7, 8]);
    program(&mut wash.post, 51, 70.);
    settings(
        &mut wash.post,
        Bank::set,
        &[
            ("post_delay_enabled", 1.),
            ("post_delay_time", 620.),
            ("post_delay_feedback", 55.),
            ("post_delay_mix", 30.),
            ("post_reverb_enabled", 1.),
            ("post_reverb_time", 90.),
            ("post_reverb_damping", 60.),
            ("post_reverb_mix", 45.),
        ],
    );
    // Grains excite a plucked string resonator, with a short echo after it.
    let mut pluck = base.clone();
    pluck.graph = serial(&[1, 7]);
    settings(
        &mut pluck.sound,
        crate::resonator::Sound::set,
        &[
            ("rings_enabled", 1.),
            ("rings_bypass", 0.),
            ("rings_model", 2.),
            ("rings_mix", 75.),
            ("rings_structure", 40.),
            ("rings_brightness", 70.),
            ("rings_damping", 55.),
            ("rings_position", 30.),
        ],
    );
    settings(
        &mut pluck.post,
        Bank::set,
        &[
            ("post_delay_enabled", 1.),
            ("post_delay_time", 180.),
            ("post_delay_feedback", 35.),
            ("post_delay_mix", 22.),
        ],
    );
    // Drive and noise, a narrow three-band voice, then worn tape repeats.
    let mut grime = base.clone();
    grime.graph = serial(&[5, 4, 6]);
    settings(
        &mut grime.post,
        Bank::set,
        &[
            ("post_drive_enabled", 1.),
            ("post_drive", 60.),
            ("post_noise", 20.),
            ("post_noise_tone", 40.),
            ("post_drive_mix", 100.),
            ("post_bands_enabled", 1.),
            ("post_band1_frequency", 35.),
            ("post_band1_resonance", 50.),
            ("post_band1_level", 100.),
            ("post_band2_frequency", 55.),
            ("post_band2_resonance", 40.),
            ("post_band2_level", 80.),
            ("post_band3_frequency", 72.),
            ("post_band3_resonance", 40.),
            ("post_band3_level", 60.),
            ("post_bands_mix", 100.),
        ],
    );
    program(&mut grime.post, 48, 60.);
    // The dry grains straight to Out, with a fully wet reverb returned
    // beside them: a send, not an insert.
    let mut send = base;
    send.graph = Graph::default();
    send.graph.routes.clear();
    for (s, d, v) in [(0, 0, 1.), (0, 8, 1.), (8, 0, 0.35)] {
        send.graph.replace_pair(s, d, &[(0, 0, v), (1, 1, v)]);
    }
    settings(
        &mut send.post,
        Bank::set,
        &[
            ("post_reverb_enabled", 1.),
            ("post_reverb_time", 85.),
            ("post_reverb_damping", 45.),
            ("post_reverb_mix", 100.),
        ],
    );
    vec![
        ("original", "Original", original),
        ("linear", "Linear", linear),
        ("serial-echo", "Serial Echo", echo),
        ("parallel-space", "Parallel Space", parallel),
        ("dual-resonators", "Dual Resonators", dual),
        ("ambient-wash", "Ambient Wash", wash),
        ("resonant-pluck", "Resonant Pluck", pluck),
        ("lofi-grime", "Lo-fi Grime", grime),
        ("reverb-send", "Reverb Send", send),
    ]
    .into_iter()
    .map(|(id, name, preset)| Entry {
        id: format!("factory-{id}"),
        name: name.into(),
        preset,
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn factory(shared: &Shared, id: &str) -> Entry {
        factories(shared).into_iter().find(|e| e.id == id).unwrap()
    }
    #[test]
    fn an_oversized_chain_file_is_refused_unread() {
        // Panic audit: a huge file in the chain folder was read whole.
        let dir = std::env::temp_dir().join(format!("gr1-chain-big-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.json");
        let shared = Shared::default();
        let mut bytes = serde_json::to_vec(&factories(&shared)[0].encode()).unwrap();
        bytes.resize((1 << 20) + 1, b' ');
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(
            Entry::load(&path).err().as_deref(),
            Some("Effect chain file too large")
        );
        bytes.truncate(1 << 20);
        std::fs::write(&path, &bytes).unwrap();
        assert!(Entry::load(&path).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn identities_survive_repeated_recall_collision_restart_and_saved_routing() {
        let mut original = Shared::default();
        let mut g = Graph::default();
        let id = g.add().unwrap();
        g.numberz[0].bank.set("post_numberz_program", 3.).unwrap();
        g.replace_pair(5, id, &[(0, 0, 1.35), (1, 1, 1.35), (0, 1, 0.25)]);
        g.replace_pair(id, 0, &[(0, 0, 1.), (1, 1, 1.)]);
        g.enabled = false;
        original.graph = Some(g.clone());
        original
            .motion
            .instances
            .push(crate::motion::InstanceRoute {
                node: id,
                target: 36,
                source: 0,
                amount: 0.25,
            });
        original
            .motion
            .envelope
            .routes
            .push(crate::follower::Route {
                node: id,
                target: 36,
                amount: 0.2,
            });
        original.midi.push(crate::midi::Binding {
            channel: 0,
            cc: 20,
            target: 6,
        });
        original.motion.set("motion_tides_enabled", 1.).unwrap();
        let choice = factory(&original, "factory-parallel-space");
        let a = choice.apply(&original).unwrap();
        let mapped = a.chain.mappings[&choice.id][&9];
        assert_ne!(mapped, id);
        assert_eq!(a.graph.as_ref().unwrap().numberz[0], g.numberz[0]);
        assert_eq!(a.motion, original.motion);
        assert_eq!(a.midi, original.midi);
        let b = choice.apply(&a).unwrap();
        assert_eq!(a, b);
        let disk = crate::device::tests::matrix_disk_roundtrip(&b);
        assert_eq!(choice.apply(&disk).unwrap(), b);
        let saved = Entry {
            id: "saved-routing".into(),
            name: "Saved routing".into(),
            preset: b.chain.saved.clone().unwrap(),
        };
        let c = saved.apply(&b).unwrap();
        assert_eq!(c.graph.as_ref().unwrap().routes, g.routes);
        assert_eq!(c.chain.mappings["saved-routing"][&id], id);
        assert_eq!(c.graph.as_ref().unwrap().numberz[0], g.numberz[0]);
        assert_eq!(c.motion, original.motion);
        assert_eq!(c.chain.saved, b.chain.saved);
        let mut other = Shared::default();
        let mut occupied = Graph::default();
        occupied.add().unwrap();
        occupied.add().unwrap();
        other.graph = Some(occupied.clone());
        let user = Entry {
            id: "user-persistent-id".into(),
            name: "Original name".into(),
            preset: Preset::capture(&a),
        };
        let foreign = user.apply(&other).unwrap();
        let role = user.preset.graph.numberz[0].id;
        assert_eq!(foreign.chain.mappings[&user.id][&role], 11);
        assert_eq!(
            &foreign.graph.as_ref().unwrap().numberz[..2],
            &occupied.numberz[..]
        );
        let mut renamed = user.clone();
        renamed.name = "Renamed".into();
        let reloaded = renamed.apply(&foreign).unwrap();
        assert_eq!(reloaded.graph, foreign.graph);
        assert_eq!(reloaded.chain.mappings, foreign.chain.mappings);
        let mut removed = reloaded.clone();
        removed.graph.as_mut().unwrap().remove(11);
        let newer = user.apply(&removed).unwrap();
        assert_eq!(newer.chain.mappings[&user.id][&role], 12);
    }
    #[test]
    fn saves_keep_exclusive_instances_and_stable_roles_across_performances() {
        fn save(current: &mut Shared, id: &str, previous: Option<&Entry>) -> Entry {
            let mut entry = Entry {
                id: id.into(),
                name: id.into(),
                preset: Preset::capture(current),
            };
            let mapping = entry.prepare_save(current, previous);
            current.chain.mappings.insert(id.into(), mapping);
            entry
        }
        let factory = factory(&Shared::default(), "factory-parallel-space");
        let mut current = factory.apply(&Shared::default()).unwrap();
        current.graph.as_mut().unwrap().numberz[0]
            .bank
            .set("post_numberz_mix", 31.)
            .unwrap();
        current.motion.instances.push(crate::motion::InstanceRoute {
            node: 9,
            target: 36,
            source: 0,
            amount: 0.25,
        });
        let original = current.graph.as_ref().unwrap().numberz[0].clone();
        let a = save(&mut current, "user-a", None);
        assert!(
            current.chain.mappings[&a.id].is_empty(),
            "saving must not adopt the factory's block"
        );
        current = a.apply(&current).unwrap();
        let aid = current.chain.mappings[&a.id][&9];
        assert_ne!(aid, 9);
        assert_eq!(current.graph.as_ref().unwrap().numberz[0], original);
        current
            .graph
            .as_mut()
            .unwrap()
            .numberz
            .iter_mut()
            .find(|n| n.id == aid)
            .unwrap()
            .bank
            .set("post_numberz_mix", 62.)
            .unwrap();
        let b = save(&mut current, "user-b", None);
        assert!(current.chain.mappings[&b.id].is_empty());
        current = b.apply(&current).unwrap();
        let bid = current.chain.mappings[&b.id][&9];
        assert_ne!(aid, bid);
        assert_ne!(bid, 9);
        current.motion.instances.push(crate::motion::InstanceRoute {
            node: bid,
            target: 36,
            source: 1,
            amount: -0.4,
        });
        current
            .graph
            .as_mut()
            .unwrap()
            .numberz
            .iter_mut()
            .find(|n| n.id == bid)
            .unwrap()
            .bank
            .set("post_numberz_mix", 77.)
            .unwrap();
        let bindings = current.motion.clone();
        let disconnected = current
            .graph
            .as_ref()
            .unwrap()
            .numberz
            .iter()
            .find(|n| n.id == bid)
            .unwrap()
            .clone();
        current = a.apply(&current).unwrap();
        assert_eq!(current.chain.mappings[&a.id][&9], aid);
        assert_eq!(
            current
                .graph
                .as_ref()
                .unwrap()
                .numberz
                .iter()
                .find(|n| n.id == bid)
                .unwrap(),
            &disconnected
        );
        assert_eq!(current.motion, bindings);
        assert_eq!(a.apply(&current).unwrap(), current);
        current = b.apply(&current).unwrap();
        assert_eq!(current.chain.mappings[&b.id][&9], bid);
        assert_eq!(b.apply(&current).unwrap(), current);
        assert_eq!(current.motion, bindings);
        let mut foreign = Shared::default();
        let mut graph = Graph::default();
        graph.add().unwrap();
        graph.add().unwrap();
        foreign.graph = Some(graph);
        foreign = a.apply(&foreign).unwrap();
        let foreign_id = foreign.chain.mappings[&a.id][&9];
        assert_eq!(foreign_id, 11);
        let replacement = save(&mut foreign, &a.id, Some(&a));
        assert_eq!(
            replacement.preset.graph.numberz[0].id, 9,
            "saved roles must not become foreign live IDs"
        );
        let roundtrip = Entry::parse(&replacement.encode()).unwrap();
        let recalled = roundtrip.apply(&current).unwrap();
        assert_eq!(recalled.chain.mappings[&a.id][&9], aid);
        assert_eq!(
            recalled.graph.as_ref().unwrap().numberz.len(),
            current.graph.as_ref().unwrap().numberz.len()
        );
        assert_eq!(recalled.motion, bindings);
        let restored = crate::device::tests::matrix_disk_roundtrip(&recalled);
        assert_eq!(
            roundtrip.apply(&restored).unwrap().chain.mappings,
            recalled.chain.mappings
        );
        let owned: Vec<_> = recalled
            .chain
            .mappings
            .values()
            .flat_map(|m| m.values().copied())
            .collect();
        let unique: std::collections::BTreeSet<_> = owned.iter().copied().collect();
        assert_eq!(owned.len(), unique.len());
    }
    #[test]
    fn factory_chains_set_their_modules_and_original_restores_the_stock_path() {
        let mut current = Shared::default();
        current.sound.set("rings_enabled", 1.).unwrap();
        current.post.set("post_delay_enabled", 1.).unwrap();
        current.post.set("post_delay_time", 900.).unwrap();
        let entries = factories(&current);
        let ids: Vec<_> = entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids[0], "factory-original");
        assert_eq!(ids.len(), 9);
        // Every factory round-trips through the saved-chain codec and applies.
        for e in &entries {
            let parsed = Entry::parse(&e.encode()).unwrap();
            assert_eq!(parsed.preset, e.preset, "{}", e.name);
            parsed.apply(&current).unwrap();
        }
        let on = |s: &Shared, id: &str| s.sound.get(id).or_else(|| s.post.get(id)).unwrap() > 0.;
        let pairs = |s: &Shared| {
            let mut v: Vec<_> = s
                .graph
                .as_ref()
                .unwrap()
                .routes
                .iter()
                .map(|r| (r.source.node, r.destination.node))
                .collect();
            v.dedup();
            v
        };
        let original = factory(&current, "factory-original")
            .apply(&current)
            .unwrap();
        assert!(!original.graph.as_ref().unwrap().enabled);
        assert!(!original.post.enabled() && !on(&original, "rings_enabled"));
        assert_eq!(original.post, Bank::default());
        // Linear keeps the current module settings on the fixed path.
        let linear = factory(&current, "factory-linear").apply(&current).unwrap();
        assert!(!linear.graph.as_ref().unwrap().enabled);
        assert_eq!(linear.post.get("post_delay_time"), Some(900.));
        assert!(on(&linear, "rings_enabled"));
        let grime = factory(&original, "factory-lofi-grime")
            .apply(&original)
            .unwrap();
        assert_eq!(pairs(&grime), [(0, 5), (5, 4), (4, 6), (6, 0)]);
        for id in [
            "post_drive_enabled",
            "post_bands_enabled",
            "post_numberz_enabled",
        ] {
            assert!(on(&grime, id), "{id}");
        }
        assert_eq!(grime.post.get("post_numberz_program"), Some(48.));
        let wash = factory(&grime, "factory-ambient-wash")
            .apply(&grime)
            .unwrap();
        assert_eq!(pairs(&wash), [(0, 6), (6, 7), (7, 8), (8, 0)]);
        assert_eq!(wash.post.get("post_numberz_program"), Some(51.));
        let pluck = factory(&wash, "factory-resonant-pluck")
            .apply(&wash)
            .unwrap();
        assert_eq!(pairs(&pluck), [(0, 1), (1, 7), (7, 0)]);
        assert_eq!(pluck.sound.get("rings_model"), Some(2.));
        assert!(on(&pluck, "rings_enabled") && on(&pluck, "post_delay_enabled"));
        let send = factory(&pluck, "factory-reverb-send")
            .apply(&pluck)
            .unwrap();
        let g = send.graph.as_ref().unwrap();
        assert_eq!(g.pair_routes(0, 0), [(0, 0, 1.), (1, 1, 1.)]);
        assert_eq!(g.pair_routes(8, 0), [(0, 0, 0.35), (1, 1, 0.35)]);
        assert_eq!(send.post.get("post_reverb_mix"), Some(100.));
        // On/off states belong to each chain: returning restores them.
        let back = factory(&send, "factory-original").apply(&send).unwrap();
        assert!(!back.post.enabled() && !on(&back, "rings_enabled"));
        let again = factory(&back, "factory-lofi-grime").apply(&back).unwrap();
        assert!(on(&again, "post_drive_enabled") && !on(&again, "rings_enabled"));
    }
    #[test]
    fn complete_chain_codec_preserves_primary_values_without_modulation_or_samples() {
        let mut s = Shared::default();
        s.sound.set("rings_note", 61.).unwrap();
        s.sound.set("rings_width", 77.).unwrap();
        for (i, id) in crate::post_fx::IDS.iter().enumerate() {
            let (lo, hi, step) = crate::post_fx::range(i);
            let v = if step == 1. {
                ((lo + hi) * 0.5).floor()
            } else {
                (lo + hi) * 0.5
            };
            s.post.set(id, v).unwrap();
        }
        let entry = Entry {
            id: "user-codec".into(),
            name: "Every setting".into(),
            preset: Preset::capture(&s),
        };
        let parsed = Entry::parse(
            &serde_json::from_slice::<Value>(&serde_json::to_vec(&entry.encode()).unwrap())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(parsed.preset, entry.preset);
        let mut dest = Shared::default();
        dest.motion.set("motion_tides_rate", 1.5).unwrap();
        let applied = parsed.apply(&dest).unwrap();
        assert_eq!(applied.sound, s.sound);
        assert_eq!(applied.post, s.post);
        assert_eq!(applied.motion, dest.motion);
        assert_eq!(applied.midi, dest.midi);
        let mut bad = entry.encode();
        bad["chain"]["graph"]["routes"][0]["source"]["node"] = json!(999);
        assert!(Entry::parse(&bad).is_err());
        assert_eq!(
            dest,
            Shared {
                motion: dest.motion.clone(),
                ..Default::default()
            }
        );
    }
}
