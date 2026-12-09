//! Saved performance audio topology; DSP resources live in the sole consumer.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Port {
    pub node: u32,
    pub channel: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Route {
    pub source: Port,
    pub destination: Port,
    pub gain: f32,
}
#[derive(Clone, Debug, PartialEq)]
pub struct NumberZ {
    pub id: u32,
    pub bank: crate::post_fx::Bank,
}
/// Player-facing FV-1 instance name. The primary fixed-chain instance (node 6)
/// is FX 1; added instances keep their numbers after any deletion.
pub fn fv1_name(id: u32) -> String {
    format!("FX {}", if id == 6 { 1 } else { id.saturating_sub(7) })
}
impl NumberZ {
    pub fn name(&self) -> String {
        fv1_name(self.id)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Graph {
    pub enabled: bool,
    pub second: crate::resonator::Sound,
    pub numberz: Vec<NumberZ>,
    pub routes: Vec<Route>,
    pub next_id: u32,
}
impl Default for Graph {
    fn default() -> Self {
        let mut routes = vec![];
        for (source, destination) in [
            (0, 1),
            (1, 3),
            (3, 4),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 8),
            (8, 0),
        ] {
            for channel in 0..2 {
                routes.push(Route {
                    source: Port {
                        node: source,
                        channel,
                    },
                    destination: Port {
                        node: destination,
                        channel,
                    },
                    gain: 1.,
                });
            }
        }
        Self {
            enabled: true,
            second: Default::default(),
            numberz: vec![],
            routes,
            next_id: 9,
        }
    }
}
impl Graph {
    pub fn nodes(&self) -> Vec<(u32, u32, String)> {
        let mut n = vec![
            (1, 1, "Resonate 1".into()),
            (2, 1, "Resonate 2".into()),
            (3, 2, "Breathe".into()),
            (4, 3, "Bands".into()),
            (5, 4, "Grime".into()),
            (6, 5, fv1_name(6)),
            (7, 6, "Delay".into()),
            (8, 7, "Reverb".into()),
        ];
        n.extend(self.numberz.iter().map(|n| (n.id, 5, n.name())));
        n
    }
    pub fn ports(&self, sources: bool) -> Vec<(Port, String)> {
        let mut ports = vec![
            (
                Port {
                    node: 0,
                    channel: 0,
                },
                if sources { "Granular L" } else { "Output L" }.into(),
            ),
            (
                Port {
                    node: 0,
                    channel: 1,
                },
                if sources { "Granular R" } else { "Output R" }.into(),
            ),
        ];
        for (id, kind, name) in self.nodes() {
            for channel in 0..if sources && kind == 1 { 4 } else { 2 } {
                ports.push((
                    Port { node: id, channel },
                    format!("{name} {}", ["L", "R", "Out", "Aux"][channel as usize]),
                ));
            }
        }
        ports
    }
    pub fn gain(&self, source: Port, destination: Port) -> f32 {
        self.routes
            .iter()
            .find(|r| r.source == source && r.destination == destination)
            .map_or(0., |r| r.gain)
    }
    pub fn set_gain(&mut self, source: Port, destination: Port, gain: f32) {
        if !gain.is_finite() {
            return;
        }
        self.routes
            .retain(|r| r.source != source || r.destination != destination);
        if gain != 0. {
            self.routes.push(Route {
                source,
                destination,
                gain,
            });
        }
        self.routes.sort_by_key(|r| {
            (
                r.destination.node,
                r.destination.channel,
                r.source.node,
                r.source.channel,
            )
        });
    }
    pub fn add(&mut self) -> Result<u32, String> {
        let id = self.next_id;
        self.next_id = id.checked_add(1).ok_or("Instance identity exhausted")?;
        self.numberz.push(NumberZ {
            id,
            bank: Default::default(),
        });
        Ok(id)
    }
    pub fn remove(&mut self, id: u32) {
        if id < 9 {
            return;
        }
        self.numberz.retain(|n| n.id != id);
        self.routes
            .retain(|r| r.source.node != id && r.destination.node != id);
    }
    pub fn encode(&self) -> Value {
        json!({"version":1,"enabled":self.enabled,"next_id":self.next_id,"second":self.second.encode(),"numberz":self.numberz.iter().map(|n|json!({"id":n.id,"settings":n.bank.numberz_encode()})).collect::<Vec<_>>(),"routes":self.routes})
    }
    pub fn parse(value: &Value) -> Result<Option<Self>, String> {
        if value.is_null() {
            return Ok(None);
        }
        if value["version"] != 1 {
            return Err("Unsupported audio matrix version".into());
        }
        let next_id = value["next_id"]
            .as_u64()
            .filter(|v| *v >= 9 && *v <= u32::MAX as u64)
            .ok_or("Invalid matrix identity")? as u32;
        let mut g = Self {
            enabled: if value["enabled"].is_null() {
                true
            } else {
                value["enabled"].as_bool().ok_or("Invalid matrix state")?
            },
            next_id,
            second: crate::resonator::Sound::parse(&value["second"])?,
            numberz: vec![],
            routes: serde_json::from_value(value["routes"].clone())
                .map_err(|_| "Invalid audio routes")?,
        };
        let instances = value["numberz"]
            .as_array()
            .ok_or("Invalid matrix instances")?;
        // Far more than the GR-1 can run; it also bounds the recursive layout
        // of the Modules canvas.
        if instances.len() > MAX_NUMBERZ {
            return Err("Too many effect instances".into());
        }
        for n in instances {
            let id = n["id"]
                .as_u64()
                .filter(|v| *v >= 9 && *v < next_id as u64)
                .ok_or("Invalid effect identity")? as u32;
            if g.numberz.iter().any(|n| n.id == id) {
                return Err("Duplicate effect identity".into());
            }
            let mut bank = crate::post_fx::Bank::default();
            bank.recall_numberz(&n["settings"])?;
            g.numberz.push(NumberZ { id, bank });
        }
        let sources = g.ports(true);
        let destinations = g.ports(false);
        let mut seen = std::collections::HashSet::new();
        for r in &g.routes {
            if !r.gain.is_finite()
                || !sources.iter().any(|p| p.0 == r.source)
                || !destinations.iter().any(|p| p.0 == r.destination)
                || !seen.insert((r.source, r.destination))
            {
                return Err("Invalid audio connection".into());
            }
        }
        Ok(Some(g))
    }
}

/// The most NumberZ instances a saved matrix may hold.
pub const MAX_NUMBERZ: usize = 64;

/// Derived connection shape. This is never persisted alongside the flat routes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairShape {
    Stereo,
    OutAux,
    Custom,
}
pub fn pair_shape(source: u32, routes: &[(u32, u32, f32)]) -> PairShape {
    if routes.len() != 2 || routes[0].2 != routes[1].2 {
        return PairShape::Custom;
    }
    let mut channels = [(routes[0].0, routes[0].1), (routes[1].0, routes[1].1)];
    channels.sort();
    if channels == [(0, 0), (1, 1)] {
        PairShape::Stereo
    } else if matches!(source, 1 | 2) && channels == [(2, 0), (3, 1)] {
        PairShape::OutAux
    } else {
        PairShape::Custom
    }
}
pub fn pair_level(routes: &[(u32, u32, f32)]) -> f32 {
    routes
        .iter()
        .fold(None, |best: Option<f32>, r| {
            if best.is_none_or(|v| r.2.abs() > v.abs()) {
                Some(r.2)
            } else {
                best
            }
        })
        .unwrap_or(0.)
        + 0.
}
impl Graph {
    pub fn pair_routes(&self, source: u32, destination: u32) -> Vec<(u32, u32, f32)> {
        self.routes
            .iter()
            .filter(|r| r.source.node == source && r.destination.node == destination)
            .map(|r| (r.source.channel, r.destination.channel, r.gain))
            .collect()
    }
    pub fn remove_pair(&mut self, source: u32, destination: u32) {
        self.routes
            .retain(|r| r.source.node != source || r.destination.node != destination);
    }
    pub fn replace_pair(&mut self, source: u32, destination: u32, routes: &[(u32, u32, f32)]) {
        let at = self
            .routes
            .iter()
            .position(|r| r.source.node == source && r.destination.node == destination)
            .unwrap_or(self.routes.len());
        self.remove_pair(source, destination);
        self.routes.splice(
            at..at,
            routes.iter().map(|&(s, d, gain)| Route {
                source: Port {
                    node: source,
                    channel: s,
                },
                destination: Port {
                    node: destination,
                    channel: d,
                },
                gain: gain + 0.,
            }),
        );
    }
    /// Every step uses the same snapshot, including a crossing through zero.
    pub fn scale_pair_from(
        &mut self,
        source: u32,
        destination: u32,
        snapshot: &[Route],
        value: f32,
    ) -> bool {
        if !value.is_finite() {
            return false;
        }
        let pair: Vec<_> = snapshot
            .iter()
            .filter(|r| r.source.node == source && r.destination.node == destination)
            .map(|r| (r.source.channel, r.destination.channel, r.gain))
            .collect();
        let base = pair_level(&pair);
        let shape = pair_shape(source, &pair);
        if pair.is_empty() || (base == 0. && shape == PairShape::Custom && value != 0.) {
            return false;
        }
        let mut routes = snapshot.to_vec();
        for r in &mut routes {
            if r.source.node == source && r.destination.node == destination {
                r.gain = if value == base {
                    r.gain
                } else if base == 0. {
                    value + 0.
                } else {
                    r.gain * (value / base) + 0.
                };
                if !r.gain.is_finite() {
                    return false;
                }
            }
        }
        self.routes = routes;
        true
    }
    pub fn set_channel(&mut self, source: Port, destination: Port, value: f32) {
        if !value.is_finite() {
            return;
        }
        if let Some(r) = self
            .routes
            .iter_mut()
            .find(|r| r.source == source && r.destination == destination)
        {
            r.gain = value + 0.;
        } else {
            self.routes.push(Route {
                source,
                destination,
                gain: value + 0.,
            });
        }
    }
}

/// Where a module joins the chain, relative to a station already in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Takes the station's outputs; the station feeds it at unity.
    After,
    /// Takes the station's inputs; it feeds the station at unity.
    Before,
    /// Beside the station: the same inputs, and the same outputs at 50%, so
    /// the new branch starts as an even blend; other levels are kept.
    Parallel,
}
impl Graph {
    /// Each neighbouring node once, in route order, without self-loops.
    pub fn neighbours(&self, id: u32, sources: bool) -> Vec<u32> {
        let mut out = vec![];
        for r in &self.routes {
            let (here, there) = if sources {
                (r.destination.node, r.source.node)
            } else {
                (r.source.node, r.destination.node)
            };
            if here == id && there != id && !out.contains(&there) {
                out.push(there);
            }
        }
        out
    }
    /// Connect `new` (not yet connected) at `place` relative to `anchor`.
    /// Node 0 is Granular as a source and Out as a destination. Existing
    /// gains and channel layouts move with the cables they belong to; a
    /// refused placement leaves every route unchanged.
    pub fn insert(&mut self, anchor: u32, new: u32, place: Place) -> Result<(), String> {
        let stereo = [(0, 0, 1.), (1, 1, 1.)];
        match place {
            Place::After => {
                let outs = self.neighbours(anchor, false);
                let pairs: Vec<_> = outs
                    .iter()
                    .map(|d| (*d, self.pair_routes(anchor, *d)))
                    .collect();
                let taps: Vec<u32> = pairs
                    .iter()
                    .flat_map(|(_, routes)| routes.iter().map(|r| r.0))
                    .collect();
                // Resonate's Out/Aux taps stay on its cable into the new module.
                let aux = !taps.is_empty() && taps.iter().all(|c| *c >= 2);
                if !aux && taps.iter().any(|c| *c >= 2) {
                    return Err("Mixed Mix and Out/Aux outputs: connect it by hand".into());
                }
                for (d, routes) in pairs {
                    self.remove_pair(anchor, d);
                    let moved: Vec<_> = routes
                        .iter()
                        .map(|&(s, c, g)| (if aux { s - 2 } else { s }, c, g))
                        .collect();
                    self.replace_pair(new, d, &moved);
                }
                if aux {
                    self.replace_pair(anchor, new, &[(2, 0, 1.), (3, 1, 1.)]);
                } else {
                    self.replace_pair(anchor, new, &stereo);
                }
            }
            Place::Before => {
                let ins = self.neighbours(anchor, true);
                if ins.is_empty() && anchor == 0 {
                    // Nothing reaches Out yet: start from the grains.
                    self.replace_pair(0, new, &stereo);
                }
                for s in ins {
                    let routes = self.pair_routes(s, anchor);
                    self.remove_pair(s, anchor);
                    self.replace_pair(s, new, &routes);
                }
                self.replace_pair(new, anchor, &stereo);
            }
            Place::Parallel => {
                let ins = self.neighbours(anchor, true);
                let outs = self.neighbours(anchor, false);
                if anchor == 0 || ins.is_empty() || outs.is_empty() {
                    return Err("Parallel needs a module with an input and an output".into());
                }
                for s in ins {
                    let routes = self.pair_routes(s, anchor);
                    self.replace_pair(s, new, &routes);
                }
                for d in outs {
                    // A two-channel module takes Resonate's taps on its L and R;
                    // the new branch's outputs start at 50%.
                    let mut moved: Vec<(u32, u32, f32)> = vec![];
                    for (s, c, _) in self.pair_routes(anchor, d) {
                        if !moved.iter().any(|m| m.0 == s % 2 && m.1 == c) {
                            moved.push((s % 2, c, 0.5));
                        }
                    }
                    self.replace_pair(new, d, &moved);
                }
            }
        }
        Ok(())
    }
    /// Disconnect `id` and join its inputs straight to its outputs, as if
    /// it were a wire: each bridged gain is the product along the old path,
    /// added to any direct cable that already existed. The module and its
    /// settings remain, unconnected.
    pub fn take_out(&mut self, id: u32) -> Result<(), String> {
        if id == 0 {
            return Err("Granular stays in the chain".into());
        }
        let ins: Vec<_> = self
            .routes
            .iter()
            .filter(|r| r.destination.node == id && r.source.node != id)
            .cloned()
            .collect();
        let outs: Vec<_> = self
            .routes
            .iter()
            .filter(|r| r.source.node == id && r.destination.node != id)
            .cloned()
            .collect();
        self.routes
            .retain(|r| r.source.node != id && r.destination.node != id);
        let mut bridged: Vec<(Port, Port, f32)> = vec![];
        for a in &ins {
            for b in &outs {
                // Mix and Out/Aux both carry the input's L or R side. A loop
                // back into its own source never becomes a self-cable.
                if b.source.channel % 2 != a.destination.channel
                    || (a.source.node == b.destination.node && b.destination.node != 0)
                {
                    continue;
                }
                let gain = a.gain * b.gain;
                match bridged
                    .iter_mut()
                    .find(|x| x.0 == a.source && x.1 == b.destination)
                {
                    Some(x) => x.2 += gain,
                    None => bridged.push((a.source, b.destination, gain)),
                }
            }
        }
        for (s, d, gain) in bridged {
            let total = self.gain(s, d) + gain;
            self.set_channel(s, d, total);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn stereo(g: f32) -> Vec<(u32, u32, f32)> {
        vec![(0, 0, g), (1, 1, g)]
    }
    fn chain(nodes: &[u32]) -> Graph {
        let mut g = Graph::default();
        g.routes.clear();
        let mut path = vec![0];
        path.extend_from_slice(nodes);
        path.push(0);
        for w in path.windows(2) {
            g.replace_pair(w[0], w[1], &stereo(1.));
        }
        g
    }
    #[test]
    fn a_saved_matrix_with_more_than_64_instances_is_refused() {
        // Panic audit: the Modules canvas lays instances out recursively.
        let mut g = Graph::default();
        for _ in 0..MAX_NUMBERZ {
            g.add().unwrap();
        }
        assert_eq!(Graph::parse(&g.encode()).unwrap().unwrap(), g);
        g.add().unwrap();
        assert_eq!(
            Graph::parse(&g.encode()),
            Err("Too many effect instances".into())
        );
    }
    #[test]
    fn insert_after_before_and_parallel_move_cables_with_their_levels() {
        let mut g = chain(&[4, 8]);
        g.replace_pair(4, 8, &stereo(0.5));
        let n = g.add().unwrap();
        g.insert(4, n, Place::After).unwrap();
        assert_eq!(g.pair_routes(4, n), stereo(1.));
        assert_eq!(g.pair_routes(n, 8), stereo(0.5), "the old level moves on");
        assert!(g.pair_routes(4, 8).is_empty());
        let m = g.add().unwrap();
        g.insert(0, m, Place::Before).unwrap();
        assert_eq!(g.pair_routes(8, m), stereo(1.));
        assert_eq!(g.pair_routes(m, 0), stereo(1.));
        assert!(g.pair_routes(8, 0).is_empty());
        let p = g.add().unwrap();
        g.replace_pair(n, 8, &stereo(0.8));
        g.insert(n, p, Place::Parallel).unwrap();
        assert_eq!(g.pair_routes(4, p), stereo(1.));
        assert_eq!(
            g.pair_routes(p, 8),
            stereo(0.5),
            "the new branch starts at 50%"
        );
        assert_eq!(
            g.pair_routes(n, 8),
            stereo(0.8),
            "the anchor keeps its level"
        );
        assert_eq!(
            g.pair_routes(4, n),
            stereo(1.),
            "the anchor keeps its cables"
        );
        let before = g.clone();
        assert!(g.insert(0, 99, Place::Parallel).is_err());
        assert_eq!(g, before);
        // Resonate's Out/Aux tap stays on the cable into the inserted module.
        let mut r = chain(&[1]);
        r.replace_pair(1, 0, &[(2, 0, 0.8), (3, 1, 0.8)]);
        let x = r.add().unwrap();
        r.insert(1, x, Place::After).unwrap();
        assert_eq!(r.pair_routes(1, x), [(2, 0, 1.), (3, 1, 1.)]);
        assert_eq!(r.pair_routes(x, 0), stereo(0.8));
        let y = r.add().unwrap();
        r.replace_pair(1, 0, &[(0, 0, 1.), (3, 1, 1.)]);
        let before = r.clone();
        assert!(r.insert(1, y, Place::After).is_err());
        assert_eq!(r, before, "a refused insert leaves the routes alone");
        // An empty output: the grains start the chain.
        let mut empty = Graph::default();
        empty.routes.clear();
        let z = empty.add().unwrap();
        empty.insert(0, z, Place::Before).unwrap();
        assert_eq!(empty.pair_routes(0, z), stereo(1.));
        assert_eq!(empty.pair_routes(z, 0), stereo(1.));
    }
    #[test]
    fn take_out_bridges_through_products_and_keeps_the_module() {
        let mut g = chain(&[4, 5, 8]);
        g.replace_pair(0, 4, &stereo(0.5));
        g.replace_pair(4, 5, &stereo(0.8));
        g.take_out(4).unwrap();
        assert_eq!(g.pair_routes(0, 5), stereo(0.4));
        assert!(g
            .routes
            .iter()
            .all(|r| r.source.node != 4 && r.destination.node != 4));
        // A parallel branch beside an existing direct cable sums into it.
        let mut p = Graph::default();
        p.routes.clear();
        for (s, d, v) in [(0, 0, 1.), (0, 8, 1.), (8, 0, 0.35)] {
            p.replace_pair(s, d, &stereo(v));
        }
        p.take_out(8).unwrap();
        assert_eq!(p.pair_routes(0, 0), stereo(1.35));
        // A feedback loop through the module never becomes a self-cable.
        let mut f = chain(&[4, 5]);
        f.replace_pair(5, 4, &stereo(0.3));
        f.take_out(5).unwrap();
        assert!(f.pair_routes(4, 4).is_empty());
        assert_eq!(f.pair_routes(4, 0), stereo(1.));
        // Out/Aux bridges by side; Granular cannot be taken out.
        let mut r = chain(&[1]);
        r.replace_pair(1, 0, &[(2, 0, 1.), (3, 1, 1.)]);
        r.take_out(1).unwrap();
        assert_eq!(r.pair_routes(0, 0), stereo(1.));
        assert!(r.take_out(0).is_err());
    }
}
