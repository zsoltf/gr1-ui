//! Stereo-first audio patching. Shared owns routes; this owns navigation/grabs.
use super::patch_menu::Plug;
use super::patch_root::*;
use super::*;
use crate::audio_graph::{Graph, PairShape, Place, Port};
use std::cell::RefCell;

/// Chain's Modulation line: the modules that modulate rather than process.
pub(super) const MODULATION: [Plug; 3] = [Plug::Drift, Plug::Scatter, Plug::Envelope];
#[derive(Clone)]
pub(super) struct Grab {
    original: Option<Graph>,
    metadata: crate::effect_chain::Metadata,
    routes: Vec<crate::audio_graph::Route>,
    pair: (u32, u32),
    channel: Option<(u32, u32)>,
    value: f32,
}
#[derive(Default)]
pub(super) struct Ui {
    pub instance: Option<u32>,
    pub chain: super::chain_ui::State,
    pub module: Option<u32>,
    pub incoming: Option<u32>,
    pub draft: bool,
    pub return_focus: Option<Item>,
    pub grab: Option<Grab>,
    pub pair: Option<(u32, u32)>,
    pub armed: Option<(u32, bool)>,
    pub channels: bool,
    /// Add FX's program/placement draft; Shared changes only on Place.
    pub add: Option<super::audio_add::Draft>,
    pub epoch: u64,
    pub canvas: RefCell<Option<super::audio_canvas::Cache>>,
}
impl App {
    pub(super) fn audio_graph(&self) -> Graph {
        self.audio_ui
            .chain
            .preview
            .as_ref()
            .unwrap_or(&self.shared)
            .graph
            .clone()
            .map(|mut g| {
                if !g.enabled {
                    g.routes = Graph::default().routes;
                }
                g
            })
            .unwrap_or_else(|| Graph {
                enabled: false,
                ..Default::default()
            })
    }
    fn audio_order(&self, g: &Graph) -> Vec<u32> {
        self.audio_ui
            .canvas
            .borrow()
            .as_ref()
            .and_then(|c| c.navigation(g))
            .unwrap_or_else(|| super::audio_canvas::order(g))
    }
    pub(super) fn audio_items(&self) -> Vec<Item> {
        if let Some(choices) = &self.audio_ui.chain.choices {
            return (0..choices.len()).map(Item::ChainEntry).collect();
        }
        if self.audio_ui.add.is_some() {
            return self.add_items();
        }
        if self.audio_ui.chain.existing {
            let mut items = vec![Item::Chain(6)];
            items.extend(
                self.audio_graph()
                    .nodes()
                    .into_iter()
                    .filter(|n| {
                        !self
                            .audio_graph()
                            .routes
                            .iter()
                            .any(|r| r.source.node == n.0 || r.destination.node == n.0)
                    })
                    .map(|n| Item::AudioShelf(n.0)),
            );
            items.push(Item::AudioAdd);
            return items;
        }
        if self.audio_ui.armed.is_some() || self.audio_ui.incoming.is_some() {
            let fallback = self.shared.graph.is_none().then(Graph::default);
            let g = self.shared.graph.as_ref().or(fallback.as_ref()).unwrap();
            return self
                .audio_order(g)
                .into_iter()
                .filter(|id| {
                    if self.audio_ui.incoming.is_some() {
                        *id != super::audio_canvas::OUTPUT
                    } else {
                        *id != 0
                    }
                })
                .map(Item::AudioNode)
                .collect();
        }
        if let Some((source, _)) = self.audio_ui.pair {
            if self.audio_ui.channels {
                return (0..if matches!(source, 1 | 2) { 4 } else { 2 })
                    .flat_map(|s| (0..2).map(move |d| Item::AudioChannel(s, d)))
                    .collect();
            }
            let mut items = vec![Item::AudioDetail(0)];
            if matches!(source, 1 | 2) {
                items.push(Item::AudioDetail(1));
            }
            items.extend([Item::AudioDetail(2), Item::AudioDetail(3)]);
            return items;
        }
        let g = self.audio_graph();
        if let Some(id) = self.audio_ui.module {
            let mut items = vec![];
            let out = id == super::audio_canvas::OUTPUT;
            if !out {
                items.push(Item::AudioDetail(4));
            }
            // Add and take out in place, before the explicit connections.
            let (ins, outs) = if out || id == 0 {
                (true, true)
            } else {
                (
                    !g.neighbours(id, true).is_empty(),
                    !g.neighbours(id, false).is_empty(),
                )
            };
            if ins || outs {
                items.push(Item::AudioDetail(6));
            }
            if !out && id != 0 {
                if ins && outs {
                    items.push(Item::AudioDetail(7));
                }
                if ins || outs {
                    items.push(Item::AudioDetail(8));
                }
            }
            let dest = if id == super::audio_canvas::OUTPUT {
                0
            } else {
                id
            };
            if id != 0 {
                for source in self.audio_order(&g) {
                    if !g.pair_routes(source, dest).is_empty() {
                        items.push(Item::AudioConn(source, dest));
                    }
                }
                items.push(Item::AudioDetail(5));
            }
            if id != super::audio_canvas::OUTPUT {
                for target in self.audio_order(&g) {
                    let dest = if target == super::audio_canvas::OUTPUT {
                        0
                    } else {
                        target
                    };
                    if target != 0 && !g.pair_routes(id, dest).is_empty() {
                        items.push(Item::AudioConn(id, dest));
                    }
                }
                items.push(Item::AudioOut(id, false));
            }
            if id >= 9 && id != super::audio_canvas::OUTPUT {
                items.push(Item::AudioRemove(id));
            }
            return items;
        }
        let mut items = self.chain_header_items();
        let used: std::collections::BTreeSet<_> = g
            .routes
            .iter()
            .flat_map(|r| {
                [
                    r.source.node,
                    if r.destination.node == 0 {
                        super::audio_canvas::OUTPUT
                    } else {
                        r.destination.node
                    },
                ]
            })
            .collect();
        for id in self.audio_order(&g) {
            if id == 0 || id == super::audio_canvas::OUTPUT || used.contains(&id) {
                items.push(Item::AudioNode(id));
            }
        }
        // The modulation modules, below the diagram.
        items.extend(MODULATION.map(Item::ChainModulation));
        items
    }
    pub(super) fn audio_pair(&self) -> Option<(u32, u32)> {
        self.audio_ui.pair.or_else(|| {
            if let Item::AudioConn(s, d) = self.patch_active() {
                Some((s, d))
            } else {
                None
            }
        })
    }
    pub(super) fn audio_cell(&self) -> Option<(Port, Port)> {
        let (s, d) = self.audio_ui.pair?;
        let Item::AudioChannel(sc, dc) = self.patch_active() else {
            return None;
        };
        Some((
            Port {
                node: s,
                channel: sc,
            },
            Port {
                node: d,
                channel: dc,
            },
        ))
    }
    pub(super) fn audio_gain(&self) -> f32 {
        if let Some(grab) = &self.audio_ui.grab {
            return grab.value;
        }
        if let Some((s, d)) = self.audio_cell() {
            return self.audio_graph().gain(s, d);
        }
        self.audio_pair().map_or(0., |(s, d)| {
            crate::audio_graph::pair_level(&self.audio_graph().pair_routes(s, d))
        })
    }
    fn audio_begin(&mut self) {
        let Some(pair) = self.audio_pair() else {
            return;
        };
        let g = self.audio_graph();
        let channel = self.audio_cell().map(|(s, d)| (s.channel, d.channel));
        let value = self.audio_gain();
        self.audio_ui.epoch = self.audio_ui.epoch.wrapping_add(1);
        self.audio_ui.grab = Some(Grab {
            original: self.shared.graph.clone(),
            metadata: self.shared.chain.clone(),
            routes: g.routes.clone(),
            pair,
            channel,
            value,
        });
        self.audio_ui.pair = Some(pair);
        if channel.is_none() {
            self.set_page_focus(Item::AudioDetail(0));
        }
        self.device_context();
    }
    pub(super) fn audio_set_gain(&mut self, value: f32) {
        if !value.is_finite() {
            return;
        }
        if self.audio_ui.grab.is_none() {
            self.audio_begin();
        }
        let Some(grab) = self.audio_ui.grab.clone() else {
            return;
        };
        let mut shared = self.chain_route_shared();
        let g = shared.graph.get_or_insert_with(|| Graph {
            enabled: false,
            ..Default::default()
        });
        if let Some((sc, dc)) = grab.channel {
            g.routes = grab.routes.clone();
            g.set_channel(
                Port {
                    node: grab.pair.0,
                    channel: sc,
                },
                Port {
                    node: grab.pair.1,
                    channel: dc,
                },
                value,
            );
        } else if !g.scale_pair_from(grab.pair.0, grab.pair.1, &grab.routes, value) {
            return;
        }
        let expected = g.routes.clone();
        self.write_shared(shared);
        if self
            .shared
            .graph
            .as_ref()
            .is_some_and(|g| g.routes == expected)
        {
            if let Some(grab) = &mut self.audio_ui.grab {
                grab.value = value + 0.;
            }
        }
    }
    pub(super) fn audio_keep(&mut self) {
        if let Some(grab) = self.audio_ui.grab.take() {
            self.audio_ui.epoch = self.audio_ui.epoch.wrapping_add(1);
            if grab.value != 0. && grab.channel.is_none() {
                self.audio_ui.return_focus = Some(Item::AudioConn(grab.pair.0, grab.pair.1));
            }
            if grab.value == 0. {
                let mut shared = self.shared.clone();
                if let Some(g) = &mut shared.graph {
                    if let Some((sc, dc)) = grab.channel {
                        g.routes.retain(|r| {
                            !(r.source
                                == Port {
                                    node: grab.pair.0,
                                    channel: sc,
                                }
                                && r.destination
                                    == Port {
                                        node: grab.pair.1,
                                        channel: dc,
                                    })
                        });
                    } else {
                        g.remove_pair(grab.pair.0, grab.pair.1);
                    }
                }
                self.write_shared(shared);
                if self
                    .audio_graph()
                    .pair_routes(grab.pair.0, grab.pair.1)
                    .is_empty()
                {
                    self.audio_ui.pair = None;
                    self.audio_ui.channels = false;
                    let focus = match self.audio_ui.module {
                        Some(id) if id != grab.pair.0 => Item::AudioDetail(5),
                        _ => Item::AudioOut(grab.pair.0, false),
                    };
                    self.audio_ui.return_focus = None;
                    self.set_page_focus(focus);
                }
            }
        }
    }
    pub(super) fn audio_cancel(&mut self) -> bool {
        if let Some(grab) = self.audio_ui.grab.take() {
            self.audio_ui.epoch = self.audio_ui.epoch.wrapping_add(1);
            let mut shared = self.shared.clone();
            shared.chain = grab.metadata;
            if let Some(original) = grab.original {
                if let Some(g) = &mut shared.graph {
                    g.routes = original.routes;
                    g.enabled = original.enabled;
                } else {
                    shared.graph = Some(original);
                }
            } else {
                shared.graph = None;
            }
            self.write_shared(shared);
            true
        } else {
            false
        }
    }
    pub(super) fn audio_escape(&mut self) -> bool {
        let channel_grab = self.audio_ui.channels;
        if self.audio_cancel() {
            if !channel_grab && self.audio_ui.module.is_some() {
                let pair = self.audio_ui.pair.take();
                if let Some((s, d)) = pair {
                    let focus = self
                        .audio_ui
                        .return_focus
                        .take()
                        .unwrap_or(Item::AudioConn(s, d));
                    self.set_page_focus(focus);
                }
            }
            return true;
        }
        if self.patch_ui.page != AUDIO_MATRIX {
            return false;
        }
        if self.add_escape() {
            return true;
        }
        if self.audio_ui.incoming.take().is_some() {
            self.set_page_focus(Item::AudioDetail(5));
            return true;
        }
        if let Some((source, tap)) = self.audio_ui.armed.take() {
            self.set_page_focus(Item::AudioOut(source, tap));
            return true;
        }
        if self.audio_ui.channels {
            self.audio_ui.channels = false;
            self.set_page_focus(Item::AudioDetail(2));
            return true;
        }
        if let Some((source, destination)) = self.audio_ui.pair.take() {
            let focus = self
                .audio_ui
                .return_focus
                .take()
                .unwrap_or(Item::AudioConn(source, destination));
            self.set_page_focus(focus);
            return true;
        }
        if self.module_actions_open() {
            self.close_module_actions();
            return true;
        }
        if let Some(id) = self.audio_ui.module.take() {
            let item = if self.audio_items().contains(&Item::AudioNode(id)) {
                Item::AudioNode(id)
            } else {
                self.audio_ui.chain.existing = true;
                Item::AudioShelf(id)
            };
            self.set_page_focus(item);
            return true;
        }
        if self.chain_escape() {
            return true;
        }
        if self.audio_ui.draft && !self.audio_graph().enabled {
            self.audio_ui.draft = false;
            self.set_page_focus(Item::AudioMode(2));
            return true;
        }
        false
    }
    pub(super) fn audio_press(&mut self, item: Item) {
        if matches!(item, Item::Chain(_) | Item::ChainEntry(_)) {
            self.chain_press(item);
            return;
        }
        if self.audio_ui.grab.is_some() {
            self.audio_keep();
            return;
        }
        if self.audio_ui.armed.is_some() || self.audio_ui.incoming.is_some() {
            let (source, out_aux) = self.audio_ui.armed.unwrap_or((0, false));
            if let Item::AudioNode(target) | Item::AudioShelf(target) = item {
                let source = if self.audio_ui.incoming.is_some() {
                    target
                } else {
                    source
                };
                let target = self.audio_ui.incoming.unwrap_or(target);
                let original = self.shared.graph.clone();
                let metadata = self.shared.chain.clone();
                let destination = if target == super::audio_canvas::OUTPUT {
                    0
                } else {
                    target
                };
                let mut shared = self.chain_route_shared();
                let g = shared.graph.get_or_insert_with(|| Graph {
                    enabled: false,
                    ..Default::default()
                });
                let is_new = g.pair_routes(source, destination).is_empty();
                if is_new {
                    let offset = if out_aux { 2 } else { 0 };
                    g.replace_pair(source, destination, &[(offset, 0, 1.), (offset + 1, 1, 1.)]);
                    self.write_shared(shared);
                }
                self.audio_ui.return_focus = Some(if self.audio_ui.incoming.is_some() {
                    Item::AudioDetail(5)
                } else {
                    Item::AudioOut(source, false)
                });
                self.audio_ui.armed = None;
                self.audio_ui.incoming = None;
                self.audio_ui.pair = Some((source, destination));
                self.set_page_focus(Item::AudioDetail(0));
                self.audio_begin();
                if is_new {
                    if let Some(grab) = &mut self.audio_ui.grab {
                        grab.original = original;
                        grab.metadata = metadata;
                    }
                }
            }
            return;
        }
        match item {
            Item::Chain(_) | Item::ChainEntry(_) => self.chain_press(item),
            Item::AudioMode(2) => {
                self.audio_ui.draft = true;
                self.set_page_focus(Item::AudioMode(1));
            }
            Item::AudioMode(mode) => {
                self.audio_ui.draft = false;
                let mut shared = self.shared.clone();
                if mode == 1 || shared.graph.is_some() {
                    shared.graph.get_or_insert_with(Default::default).enabled = mode == 1;
                    self.write_shared(shared);
                }
            }
            Item::AudioAdd if self.audio_ui.chain.existing => {
                self.add_start(super::audio_canvas::OUTPUT, None)
            }
            Item::AudioAdd => self.add_start(super::audio_canvas::OUTPUT, Some(Place::Before)),
            Item::AudioRemove(id) => self.ask_remove_instance(id),
            Item::AudioOut(source, tap) => {
                self.audio_ui.armed = Some((source, tap));
                let target = super::audio_canvas::order(&self.audio_graph())
                    .into_iter()
                    .find(|n| *n != 0)
                    .unwrap();
                self.set_page_focus(Item::AudioNode(target));
            }
            Item::AudioConn(source, destination) => {
                self.audio_ui.return_focus = Some(item);
                self.audio_ui.pair = Some((source, destination));
                self.audio_ui.channels = false;
                self.set_page_focus(Item::AudioDetail(0));
                self.audio_begin();
            }
            Item::AudioDetail(4) if self.module_actions_open() => self.close_module_actions(),
            Item::AudioDetail(4) => {
                if let Some(id) = self.audio_ui.module {
                    self.audio_open_node(id);
                }
            }
            Item::AudioDetail(k @ (6 | 7)) => {
                if let Some(id) = self.audio_ui.module {
                    let place = match (k, id) {
                        (7, _) => Place::Parallel,
                        (_, super::audio_canvas::OUTPUT) => Place::Before,
                        _ => Place::After,
                    };
                    self.add_start(id, Some(place));
                }
            }
            Item::AudioDetail(8) => {
                if let Some(id) = self.audio_ui.module {
                    self.audio_take_out(id);
                }
            }
            Item::AudioDetail(5) => {
                self.audio_ui.incoming = self.audio_ui.module;
                self.set_page_focus(Item::AudioNode(0));
            }
            Item::AudioDetail(0) | Item::AudioChannel(..) => self.audio_begin(),
            Item::AudioDetail(1) => {
                if let Some((source, destination)) = self.audio_ui.pair {
                    let mut shared = self.chain_route_shared();
                    if let Some(g) = &mut shared.graph {
                        let routes = g.pair_routes(source, destination);
                        let shape = crate::audio_graph::pair_shape(source, &routes);
                        if shape != PairShape::Custom {
                            let offset = if shape == PairShape::Stereo { 2 } else { 0 };
                            let gain = crate::audio_graph::pair_level(&routes);
                            g.replace_pair(
                                source,
                                destination,
                                &[(offset, 0, gain), (offset + 1, 1, gain)],
                            );
                            self.write_shared(shared);
                        }
                    }
                }
            }
            Item::AudioDetail(2) => {
                self.audio_ui.channels = true;
                self.set_page_focus(Item::AudioChannel(0, 0));
            }
            Item::AudioDetail(3) => {
                if let Some((source, destination)) = self.audio_ui.pair.take() {
                    let mut shared = self.chain_route_shared();
                    if let Some(g) = &mut shared.graph {
                        g.remove_pair(source, destination);
                    }
                    self.write_shared(shared);
                    let fallback = if self.audio_ui.module == Some(super::audio_canvas::OUTPUT) {
                        Item::AudioDetail(5)
                    } else {
                        Item::AudioDetail(4)
                    };
                    self.audio_ui.return_focus = None;
                    self.set_page_focus(fallback);
                }
            }
            Item::AudioNode(id)
                if self.patch_ui.module_nav
                    && super::patch_menu::Plug::of_node(id)
                        .is_some_and(|plug| self.plugins().contains(&plug)) =>
            {
                // A playing module's station opens its stop, controls entered.
                self.jump_to_station(id);
            }
            Item::AudioNode(id) | Item::AudioShelf(id) => {
                // Grains, Out and unconnected modules open their actions and
                // connections in place; the first change starts what Revert
                // can undo. They belong to Chain, whatever was open.
                self.chain_begin();
                if self.patch_ui.modules.stop.take().is_some() {
                    self.page_return
                        .retain(|v| matches!(v, Visit::Outside { .. }));
                }
                self.audio_ui.chain.existing = false;
                self.audio_ui.module = Some(id);
                let items = self.audio_items();
                self.set_page_focus(items[0]);
            }
            _ => {}
        }
        self.navigation_dirty = true;
        self.device_context();
    }
    /// Take a module out of the chain, joining its neighbours directly.
    /// It stays, unconnected, with its settings; Add offers it again.
    fn audio_take_out(&mut self, id: u32) {
        let mut shared = self.chain_route_shared();
        let g = shared.graph.get_or_insert_with(|| Graph {
            enabled: false,
            ..Default::default()
        });
        let next = g.neighbours(id, false).first().map(|d| {
            if *d == 0 {
                super::audio_canvas::OUTPUT
            } else {
                *d
            }
        });
        if let Err(e) = g.take_out(id) {
            self.notify(&e);
            return;
        }
        self.write_shared(shared);
        self.audio_ui.module = None;
        self.audio_ui.pair = None;
        self.audio_ui.return_focus = None;
        self.patch_ui.modules.stop = None;
        let next = next
            .map(Item::AudioNode)
            .filter(|i| self.audio_items().contains(i))
            .unwrap_or(Item::Chain(0));
        self.actions_to_chain(next);
    }
    fn audio_open_node(&mut self, id: u32) {
        if id == super::audio_canvas::OUTPUT {
            return;
        }
        self.remember_patch_visit();
        self.audio_ui.instance = Some(id);
        self.motion_ui.armed = self.motion_ui.armed.filter(|s| *s < 8 || *s >= 12);
        self.motion_ui.actions = None;
        self.patch_ui.entered = None;
        if id == 0 {
            self.patch_ui.page = PLAY;
            self.patch_ui.module_nav = false;
            self.set_page_focus(self.page_items(PLAY)[0]);
        } else if matches!(id, 1 | 2) {
            self.patch_ui.page = RESONATOR;
            self.motion_ui.view = 0;
            self.set_page_focus(Item::Setting(self.setting_index("rings_enabled")));
        } else {
            self.patch_ui.page = FILTERS;
            self.fx_ui.view = match id {
                3 => 1,
                4 => 2,
                5 => 3,
                7 | 8 => 4,
                _ => 5,
            };
            let control = match id {
                3 => "post_streams_enabled",
                4 => "post_bands_enabled",
                5 => "post_drive_enabled",
                7 => "post_delay_enabled",
                8 => "post_reverb_enabled",
                _ => "post_numberz_enabled",
            };
            self.set_page_focus(Item::Setting(self.setting_index(control)));
        }
    }
    pub(super) fn audio_return(&mut self) -> bool {
        if self.audio_ui.instance.take().is_some() {
            self.patch_previous();
            true
        } else {
            false
        }
    }
    pub(super) fn numberz_instance_name(&self) -> String {
        self.audio_ui
            .instance
            .and_then(|id| {
                self.shared
                    .graph
                    .as_ref()?
                    .numberz
                    .iter()
                    .find(|n| n.id == id)
            })
            .map_or(crate::audio_graph::fv1_name(6), |n| n.name())
    }
    pub(super) fn extra_instance(&self) -> bool {
        self.audio_ui.instance.is_some_and(|id| id == 2 || id >= 9)
    }
    pub(super) fn instance_value(&self, id: &str) -> Option<f32> {
        // The instance's own face: in the Patch root, or Main's Patch cycle.
        if !self.in_patch_root() && !self.resonate_performance_active() {
            return None;
        }
        let node = self.audio_ui.instance?;
        if node == 2 && self.patch_ui.page == RESONATOR {
            return self.shared.graph.as_ref().map_or_else(
                || crate::resonator::Sound::default().get(id),
                |g| g.second.get(id),
            );
        }
        if node >= 9 && self.patch_ui.page == FILTERS && id.starts_with("post_numberz_") {
            return self
                .shared
                .graph
                .as_ref()?
                .numberz
                .iter()
                .find(|n| n.id == node)?
                .bank
                .get(id);
        }
        None
    }
    pub(super) fn set_instance_value(&mut self, id: &str, value: f32) -> bool {
        if self.instance_value(id).is_none() {
            return false;
        }
        let mut s = self.shared.clone();
        let g = s.graph.get_or_insert_with(|| Graph {
            enabled: false,
            ..Default::default()
        });
        let node = self.audio_ui.instance.unwrap();
        let result = if node == 2 {
            g.second.set(id, value)
        } else {
            g.numberz
                .iter_mut()
                .find(|n| n.id == node)
                .unwrap()
                .bank
                .set(id, value)
        };
        match result {
            Ok(()) => self.write_shared(s),
            Err(e) => self.notify(&e),
        };
        true
    }
    pub(super) fn draw_audio_matrix(&mut self, p: &mut Painter) {
        if self.audio_ui.add.is_some() {
            self.draw_audio_add(p);
        } else {
            self.draw_audio_canvas(p);
        }
    }
}

impl App {
    /// Removing an added instance asks first, opening on Cancel, with the
    /// existing confirmation. Nothing changes until Remove is pressed.
    fn ask_remove_instance(&mut self, id: u32) {
        let Some(g) = self.shared.graph.as_ref() else {
            return;
        };
        let Some(instance) = g.numberz.iter().find(|n| n.id == id) else {
            return;
        };
        let index = instance
            .bank
            .get(crate::numberz::PROGRAM)
            .unwrap_or_default() as usize;
        let mut pairs: Vec<(u32, u32)> = g
            .routes
            .iter()
            .filter(|r| r.source.node == id || r.destination.node == id)
            .map(|r| (r.source.node, r.destination.node))
            .collect();
        pairs.sort();
        pairs.dedup();
        let name = crate::audio_graph::fv1_name(id);
        self.files_ui.layers.push(super::overlay::Layer::Confirm(
            super::overlay::Confirm {
                lines: vec![
                    format!("Remove {name}"),
                    crate::numberz::program(index).name.to_string(),
                ],
                loss: format!(
                    "Its program, settings, {} and source routes are removed. Other instances keep their numbers.",
                    match pairs.len() {
                        1 => "1 cable".to_string(),
                        n => format!("{n} cables"),
                    }
                ),
                verb: "Remove".into(),
                keycap: "",
                on_verb: false,
                action: super::overlay::Verb::RemoveInstance(id),
            },
        ));
    }
    /// Confirmed: remove only this instance, its routes and its source
    /// assignments; other instances keep their identities and settings.
    pub(super) fn remove_audio_instance(&mut self, id: u32) {
        let mut shared = self.shared.clone();
        if let Some(g) = &mut shared.graph {
            g.remove(id);
            shared.motion.remove_instance(id);
        }
        self.write_shared(shared);
        self.audio_ui.module = None;
        self.audio_ui.chain.existing = false;
        self.audio_ui.return_focus = None;
        self.patch_ui.modules.stop = None;
        self.actions_to_chain(Item::AudioAdd);
    }
}

#[cfg(test)]
mod tests {
    use super::super::panel_tests::Panel;
    use super::*;
    fn focus(p: &mut Panel, item: Item) {
        super::super::routing_views::tests::prepare_focus(p, item);
        let items = if let Some(container) = p.app.patch_ui.entered {
            p.app.inner_items(container)
        } else {
            p.app.page_items(p.app.patch_ui.page)
        };
        let from = items
            .iter()
            .position(|i| *i == p.app.patch_active())
            .unwrap();
        let to = items
            .iter()
            .position(|i| *i == item)
            .unwrap_or_else(|| panic!("missing {item:?}"));
        let mut delta = to as i32 - from as i32;
        while delta != 0 {
            let step = delta.clamp(-127, 127);
            p.events(&[(5, step as i8 as u8)]);
            delta -= step;
        }
        assert_eq!(p.app.patch_active(), item);
    }
    fn enter() -> Panel {
        let mut p = super::super::patch_menu::tests::modules();
        super::super::patch_menu::tests::open(&mut p, 11);
        p
    }
    fn connect(p: &mut Panel, source: u32, destination: u32, tap: bool) {
        focus(p, Item::AudioOut(source, false));
        p.events(&[(7, 0)]);
        focus(
            p,
            Item::AudioNode(if destination == 0 {
                super::super::audio_canvas::OUTPUT
            } else {
                destination
            }),
        );
        p.events(&[(7, 0), (7, 0)]);
        if tap {
            focus(p, Item::AudioDetail(1));
            p.events(&[(7, 0)]);
        }
        p.events(&[(14, 0)]);
        assert_eq!(p.app.patch_active(), Item::AudioConn(source, destination));
    }
    #[test]
    fn dispatcher_connects_parallel_stereo_opens_effect_and_returns() {
        let mut p = enter();
        let original = p.app.shared.clone();
        for _ in 0..2 {
            focus(&mut p, Item::AudioAdd);
            super::super::audio_add::tests::place_unconnected(&mut p);
        }
        assert!(!p.app.shared.graph.as_ref().unwrap().enabled);
        connect(&mut p, 1, 9, false);
        connect(&mut p, 1, 10, false);
        connect(&mut p, 9, 0, false);
        connect(&mut p, 10, 0, false);
        let g = p.app.audio_graph();
        for (s, d) in [(1, 9), (1, 10), (9, 0), (10, 0)] {
            assert_eq!(g.pair_routes(s, d), vec![(0, 0, 1.), (1, 1, 1.)]);
        }
        focus(&mut p, Item::AudioNode(10));
        p.events(&[(7, 0)]); // its stop, controls entered
        assert_eq!(p.app.audio_ui.instance, Some(10));
        p.events(&[(7, 0), (14, 0)]);
        assert_eq!(
            p.app.patch_active(),
            Item::AudioNode(10),
            "back to its station"
        );
        assert_eq!(p.app.shared.sound, original.sound);
        assert_eq!(p.app.shared.motion, original.motion);
        for brightness in [100, 50] {
            p.app.appearance.brightness = brightness;
            for id in [3, 9, 10] {
                focus(&mut p, Item::AudioNode(id));
                capture(&mut p, &format!("full-chain-node-{id}-{brightness}"));
            }
        }
        let retained = p.painter.pixels[55 * 800 * 4..418 * 800 * 4].to_vec();
        let mut fresh = Painter::new().unwrap();
        p.app.render(&mut fresh);
        assert_eq!(
            retained,
            fresh.pixels[55 * 800 * 4..418 * 800 * 4],
            "fresh and retained matrix pixels"
        );
        p.app.appearance.brightness = 100;
        p.app.render(&mut p.painter);
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.painter
                .png(&std::path::PathBuf::from(dir).join("first-stereo-journey.png"))
                .unwrap();
        }
    }
    fn capture(p: &mut Panel, name: &str) {
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.app.render(&mut p.painter);
            let mut fresh = Painter::new().unwrap();
            fresh.begin_frame(false);
            p.app.render_contents(&mut fresh);
            fresh.finish_frame();
            fresh
                .png(&std::path::PathBuf::from(&dir).join(format!("{name}-fresh.png")))
                .unwrap();
            let region = 55 * 800 * 4..418 * 800 * 4;
            let mismatch = p.painter.pixels[region.clone()]
                .iter()
                .zip(&fresh.pixels[region])
                .position(|(a, b)| a != b);
            assert!(
                mismatch.is_none(),
                "{name}: retained body differs at {mismatch:?}"
            );
            p.painter
                .png(&std::path::PathBuf::from(dir).join(format!("{name}.png")))
                .unwrap();
        }
    }
    fn slider(p: &mut Panel, raw: i32) {
        p.app.assignment_context();
        let id = super::super::rack_input::SLIDERS[0];
        // A stationary ADC is reference state, not a move after changing cells.
        if p.app.assignment_input().raw(id as usize) == Some(raw) {
            p.app
                .assignment_input()
                .pot(id, id, if raw == 0 { 1 } else { raw - 1 });
            p.app.poll_assignment();
        }
        p.app.assignment_input().pot(id, id, raw);
        p.app.poll_assignment();
        p.app.render(&mut p.painter);
    }
    #[test]
    fn overview_feedback_lane_keeps_labels_clear_in_both_viewports_and_modes() {
        let mut p = enter();
        let mut g = Graph::default();
        for _ in 0..5 {
            g.add().unwrap();
        }
        g.remove(12);
        for (s, d, value) in [
            (5, 9, 1.),
            (6, 11, 1.),
            (9, 11, 1.),
            (11, 7, 1.),
            (9, 1, 0.1),
        ] {
            g.replace_pair(s, d, &[(0, 0, value), (1, 1, value)]);
        }
        for active in [false, true] {
            g.enabled = true;
            if !active {
                p.app.chain_settle();
            }
            let mut shared = p.app.shared.clone();
            shared.graph = Some(g.clone());
            p.app.write_shared(shared);
            if active {
                p.app.chain_begin();
            }
            let original = p.app.shared.clone();
            for id in [9, 1] {
                focus(&mut p, Item::AudioNode(id));
                capture(
                    &mut p,
                    &format!(
                        "feedback-overview-{}-node{id}",
                        if active { "active" } else { "draft" }
                    ),
                );
                assert_eq!(p.app.shared, original);
                assert_eq!(p.app.patch_active(), Item::AudioNode(id));
                // This unobstructed part of the horizontal return must have
                // both ink and gaps, not one solid polyline segment.
                let pixels: Vec<_> = (280..340)
                    .map(|x| &p.painter.pixels[(288 * 800 + x) * 4..(288 * 800 + x) * 4 + 3])
                    .collect();
                assert!(pixels.windows(2).filter(|pair| pair[0] != pair[1]).count() > 8);
            }
        }
    }
    #[test]
    fn signed_snapshot_channels_cancel_keep_and_disk_reopen() {
        use crate::audio_graph::Route;
        let mut p = enter();
        let mut shared = p.app.shared.clone();
        let mut g = Graph {
            enabled: true,
            ..Default::default()
        };
        g.replace_pair(
            1,
            6,
            &[(0, 0, 0.6), (0, 1, -0.3), (1, 1, 0.7), (2, 1, -0.2)],
        );
        shared.graph = Some(g);
        p.app.write_shared(shared);
        let original = p.app.shared.clone();
        focus(&mut p, Item::AudioConn(1, 6));
        p.events(&[(7, 0)]);
        assert_eq!(
            p.app.shared, original,
            "open does not normalize imported routes"
        );
        p.events(&[(5, 186)]); // -70 -> zero
        assert_eq!(p.app.audio_gain(), 0.);
        assert!(p
            .app
            .audio_graph()
            .pair_routes(1, 6)
            .iter()
            .all(|r| r.2 == 0.));
        capture(&mut p, "custom-zero");
        p.events(&[(5, 35)]);
        assert_eq!(
            p.app.audio_graph().pair_routes(1, 6),
            vec![(0, 0, 0.3), (0, 1, -0.15), (1, 1, 0.35), (2, 1, -0.1)]
        );
        p.events(&[(5, 35)]);
        assert_eq!(
            p.app.shared, original,
            "zero then resume restores exact vector"
        );
        slider(&mut p, 1023); // absolute A = -1
        assert_eq!(p.app.audio_gain(), -1.);
        let inverted = p.app.audio_graph().pair_routes(1, 6);
        assert!(inverted[0].2 < 0. && inverted[1].2 > 0. && inverted[2].2 == -1.);
        assert!((inverted[1].2 / inverted[0].2 + 0.5).abs() < 0.000001);
        capture(&mut p, "custom-negative");
        p.events(&[(14, 0)]);
        assert_eq!(
            p.app.shared, original,
            "Escape restores order and gains exactly"
        );
        focus(&mut p, Item::AudioDetail(1));
        p.events(&[(7, 0)]);
        assert_eq!(p.app.shared, original, "Custom Tap is inert");
        focus(&mut p, Item::AudioDetail(2));
        p.events(&[(7, 0)]);
        focus(&mut p, Item::AudioChannel(2, 1));
        p.events(&[(7, 0), (5, 10), (7, 0)]);
        let mut expected = original.graph.clone().unwrap();
        expected.set_channel(
            Port {
                node: 1,
                channel: 2,
            },
            Port {
                node: 6,
                channel: 1,
            },
            -0.1,
        );
        let actual = p.app.audio_graph();
        for (a, b) in actual.routes.iter().zip(&expected.routes) {
            assert_eq!((a.source, a.destination), (b.source, b.destination));
            assert!((a.gain - b.gain).abs() < 0.000001);
        }
        capture(&mut p, "custom-channels");
        p.app.appearance.brightness = 100;
        p.app.render(&mut p.painter);
        capture(&mut p, "skip-channels-100");
        p.events(&[(14, 0), (14, 0)]);
        assert_eq!(p.app.patch_active(), Item::AudioConn(1, 6));
        assert_eq!(
            crate::device::tests::matrix_disk_roundtrip(&p.app.shared),
            p.app.shared
        );
        p.events(&[(7, 0)]);
        slider(&mut p, 513); // exact central dead zone = zero
        assert_eq!(p.app.audio_gain(), 0.);
        p.events(&[(7, 0)]);
        assert!(p.app.audio_graph().pair_routes(1, 6).is_empty());
        assert_eq!(p.app.patch_active(), Item::AudioOut(1, false));
        // Imported all-zero custom routes remain exact; Channels can establish a level.
        let mut shared = p.app.shared.clone();
        shared.graph.as_mut().unwrap().routes.push(Route {
            source: Port {
                node: 2,
                channel: 3,
            },
            destination: Port {
                node: 6,
                channel: 0,
            },
            gain: 0.,
        });
        p.app.write_shared(shared);
        focus(&mut p, Item::AudioConn(2, 6));
        p.events(&[(7, 0), (5, 10)]);
        assert_eq!(p.app.audio_gain(), 0.);
        p.events(&[(7, 0)]); // keep imported zero explicitly disconnects the pair
        assert_eq!(p.app.patch_active(), Item::AudioOut(2, false));
        connect(&mut p, 2, 6, true);
        p.events(&[(7, 0), (7, 0)]);
        focus(&mut p, Item::AudioDetail(2));
        p.events(&[(7, 0)]);
        for (sc, dc) in [(2, 0), (3, 1)] {
            focus(&mut p, Item::AudioChannel(sc, dc));
            p.events(&[(7, 0)]);
            slider(&mut p, 513);
            p.events(&[(7, 0)]);
        }
        assert_eq!(
            p.app.patch_active(),
            Item::AudioOut(2, false),
            "last zero channel leaves a valid surviving control"
        );
    }
    #[test]
    fn out_aux_instance_identity_primary_faces_and_stale_sliders() {
        let mut p = enter();
        for _ in 0..2 {
            focus(&mut p, Item::AudioAdd);
            super::super::audio_add::tests::place_unconnected(&mut p);
        }
        connect(&mut p, 2, 9, true);
        assert_eq!(
            p.app.audio_graph().pair_routes(2, 9),
            vec![(2, 0, 1.), (3, 1, 1.)]
        );
        p.events(&[(7, 0), (7, 0)]); // detail keep
        focus(&mut p, Item::AudioDetail(1));
        p.events(&[(7, 0)]);
        assert_eq!(
            p.app.audio_graph().pair_routes(2, 9),
            vec![(0, 0, 1.), (1, 1, 1.)]
        );
        p.events(&[(14, 0)]);
        let old = p.app.rack_ui.input.token;
        let input = p.app.assignment_input();
        input.pot(
            super::super::rack_input::SLIDERS[0],
            super::super::rack_input::SLIDERS[0],
            0,
        );
        p.events(&[(14, 0)]);
        assert_ne!(old, p.app.rack_ui.input.token);
        let before = p.app.shared.clone();
        p.app.poll_assignment();
        assert_eq!(p.app.shared, before);
        let survivor = p.app.audio_graph().numberz[1].clone();
        focus(&mut p, Item::AudioRemove(9));
        // Opens the confirmation on Cancel; turn to Remove, press.
        p.events(&[(7, 0), (5, 1), (7, 0)]);
        assert_eq!(p.app.audio_graph().numberz, vec![survivor]);
        focus(&mut p, Item::AudioShelf(10));
        p.events(&[(7, 0), (7, 0)]);
        assert_eq!(p.app.numberz_instance_name(), "FX 3");
        p.events(&[(14, 0), (14, 0)]);
        assert_eq!(p.app.patch_active(), Item::AudioShelf(10));
        for id in [0, 1, 2, 3, 4, 5, 6, 7, 8] {
            let item = if id == 2 {
                Item::AudioShelf(id)
            } else {
                Item::AudioNode(id)
            };
            focus(&mut p, item);
            // A playing module's station opens its stop with controls
            // entered; Grains and an unconnected module open their actions,
            // whose Controls opens the face.
            let stop = !matches!(id, 0 | 2);
            if stop {
                p.events(&[(7, 0)]);
            } else {
                p.events(&[(7, 0), (7, 0)]);
            }
            assert_eq!(p.app.extra_instance(), id == 2);
            if stop {
                let plug = super::super::patch_menu::Plug::of_node(id).unwrap();
                assert_eq!(p.app.bar_stop(), Some(plug));
                if !matches!(id, 3 | 4 | 5 | 7 | 8) {
                    p.events(&[(14, 0)]);
                    assert_eq!(p.app.patch_active(), item, "back to its station");
                    let _ = plug;
                    continue;
                }
                let caller = item;
                let control = match id {
                    3 => "post_streams_l_shape",
                    4 => "post_band1_frequency",
                    5 => "post_drive",
                    7 => "post_delay_time",
                    _ => "post_reverb_time",
                };
                let item = Item::Setting(p.app.setting_index(control));
                focus(&mut p, item);
                let before = p.app.get(control);
                p.events(&[(7, 0), (5, 1), (7, 0)]);
                assert_ne!(
                    p.app.get(control),
                    before,
                    "primary stage parameter uses its owner"
                );
                p.events(&[(28, 0)]);
                assert!(
                    p.app.motion_ui.actions.is_some(),
                    "primary assignment actions stay available"
                );
                p.events(&[(14, 0)]);
                p.events(&[(14, 0)]);
                assert_eq!(p.app.patch_active(), caller, "back to its station");
                assert_eq!(p.app.audio_ui.instance, None);
                continue;
            }
            if id != 0 {
                p.events(&[(7, 0)]);
            }
            p.events(&[(14, 0)]);
            assert_eq!(p.app.patch_ui.page, AUDIO_MATRIX);
            assert_eq!(p.app.patch_active(), Item::AudioDetail(4));
            p.events(&[(14, 0)]);
            assert_eq!(p.app.patch_active(), item);
        }
        focus(&mut p, Item::Chain(0));
        p.events(&[(7, 0), (7, 0)]);
        assert!(!p.app.audio_graph().enabled);
        assert_eq!(
            crate::device::tests::matrix_disk_roundtrip(&p.app.shared),
            p.app.shared
        );
    }
    #[test]
    fn every_overflow_stop_is_visible_with_matching_hits_and_static_cache() {
        use crate::appearance::Theme;
        let mut p = enter();
        let mut g = Graph::default();
        for _ in 0..42 {
            g.add().unwrap();
        }
        // A long serial path, an overfull parallel column and an overfull shelf.
        g.routes.clear();
        let mut source = 0;
        for dest in 9..29 {
            g.replace_pair(source, dest, &[(0, 0, 1.), (1, 1, 1.)]);
            source = dest;
        }
        g.replace_pair(source, 0, &[(0, 0, 1.), (1, 1, 1.)]);
        for dest in 29..41 {
            g.replace_pair(0, dest, &[(0, 0, 1.), (1, 1, 1.)]);
            g.replace_pair(dest, 0, &[(0, 0, 1.), (1, 1, 1.)]);
        }
        p.app.shared.graph = Some(g);
        p.app.render(&mut p.painter);
        let items = p.app.audio_items();
        for item in items {
            focus(&mut p, item);
            assert!(
                p.app
                    .audio_ui
                    .canvas
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .cables_within_canvas(),
                "scrolled route geometry stays inside canvas at {item:?}"
            );
            let hits = &p.app.hits;
            assert!(
                hits.iter().any(|h| h.a == Action::PatchItem(item)),
                "focused stop {item:?} must be drawn/hittable"
            );
            let h = hits
                .iter()
                .rev()
                .find(|h| h.a == Action::PatchItem(item))
                .unwrap();
            assert!(h.r.0 >= 0 && h.r.1 >= 55 && h.r.0 + h.r.2 <= 800 && h.r.1 + h.r.3 <= 418);
            assert_eq!(
                hits.iter()
                    .rev()
                    .find(|other| other.r.contains(h.r.0 + h.r.2 / 2, h.r.1 + h.r.3 / 2))
                    .unwrap()
                    .a,
                Action::PatchItem(item),
                "focused stop hit must resolve to its identity"
            );
        }
        let cached = p.app.audio_ui.canvas.borrow().as_ref().unwrap().identity();
        p.app.render(&mut p.painter);
        assert_eq!(
            cached,
            p.app.audio_ui.canvas.borrow().as_ref().unwrap().identity(),
            "unchanged frame reuses prepared cable geometry"
        );
        focus(&mut p, Item::AudioOut(0, false));
        p.events(&[(7, 0)]);
        for destination in p.app.audio_items() {
            focus(&mut p, destination);
            assert!(
                p.app
                    .audio_ui
                    .canvas
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .cables_within_canvas(),
                "armed preview stays inside canvas"
            );
            assert!(
                p.app
                    .hits
                    .iter()
                    .any(|h| h.a == Action::PatchItem(destination)),
                "armed destination must be visible"
            );
        }
        focus(&mut p, Item::AudioNode(50));
        p.events(&[(7, 0), (7, 0), (14, 0)]);
        assert_eq!(
            p.app.audio_graph().pair_routes(0, 50),
            vec![(0, 0, 1.), (1, 1, 1.)]
        );
        for theme in [Theme::Dark, Theme::White] {
            p.app.appearance.theme = theme;
            for brightness in [100, 50] {
                p.app.appearance.brightness = brightness;
                for (label, item) in [
                    ("long-chain", Item::AudioNode(26)),
                    ("parallel", Item::AudioNode(37)),
                    ("shelf", Item::AudioShelf(49)),
                ] {
                    focus(&mut p, item);
                    capture(&mut p, &format!("{label}-{}-{brightness}", theme.name()));
                }
            }
        }
        p.app.appearance.theme = Theme::Dark;
        p.app.appearance.brightness = 100;
        focus(&mut p, Item::AudioNode(26));
        let header = p.painter.pixels[..92 * 800 * 4].to_vec();
        focus(&mut p, Item::AudioNode(37));
        assert_eq!(
            header,
            p.painter.pixels[..92 * 800 * 4],
            "offscreen skip cables must not repaint the title/menu"
        );
        focus(&mut p, Item::AudioConn(13, 14));
        capture(&mut p, "wrapped-dark-100");
    }
    #[test]
    fn secondary_resonate_and_shift_escape_never_alias_primary_identity() {
        let mut p = Panel::new();
        p.app.shared.motion.set_depth(0, 1, 35.).unwrap();
        let primary = p.app.shared.clone();
        p.events(&[(13, 0), (5, 1), (7, 0)]);
        super::super::patch_menu::tests::open(&mut p, 11);
        focus(&mut p, Item::AudioShelf(2));
        p.events(&[(7, 0)]);
        let item = Item::Setting(p.app.setting_index("rings_structure"));
        focus(&mut p, item);
        p.events(&[(7, 0), (5, 17), (7, 0)]);
        assert_eq!(p.app.get("rings_structure"), 52.);
        assert_eq!(p.app.rack_effective("rings_structure"), 52.);
        assert!(p.app.modulation_arcs("rings_structure").is_empty());
        assert!(p.app.page_items(RESONATOR).contains(&Item::MotionTrigger));
        p.events(&[(28, 0)]);
        assert!(p.app.motion_ui.actions.is_none());
        assert_eq!(p.app.shared.sound, primary.sound);
        assert_eq!(p.app.shared.motion, primary.motion);
        capture(&mut p, "matrix-resonate-2");
        p.events(&[(14, 0), (14, 0)]);
        assert_eq!(p.app.patch_active(), Item::AudioShelf(2));
        p.events(&[(7, 0)]);
        focus(&mut p, item);
        p.events(&[(7, 0), (5, 10)]);
        p.app.shift = true;
        p.events(&[(14, 0)]);
        p.app.shift = false;
        assert_eq!(p.app.tab, 0);
        assert!(p.app.audio_ui.instance.is_none());
        assert_eq!(
            p.app
                .shared
                .graph
                .as_ref()
                .unwrap()
                .second
                .get("rings_structure"),
            Some(52.)
        );
        assert_eq!(
            p.app.get("rings_structure"),
            primary.sound.get("rings_structure").unwrap()
        );
    }
    #[test]
    fn each_instance_selects_all53_programs_defaults_gestures_and_saved_ids() {
        let mut p = Panel::new();
        p.events(&[(13, 0), (5, 1), (7, 0)]);
        super::super::patch_menu::tests::open(&mut p, 11);
        focus(&mut p, Item::AudioAdd);
        super::super::audio_add::tests::place_unconnected(&mut p);
        focus(&mut p, Item::AudioAdd);
        super::super::audio_add::tests::place_unconnected(&mut p);
        for id in [9, 10] {
            focus(&mut p, Item::AudioShelf(id));
            p.events(&[(7, 0)]);
            for program in 0..crate::numberz::PROGRAM_COUNT {
                let item = Item::Setting(p.app.setting_index(crate::numberz::PROGRAM));
                focus(&mut p, item);
                super::super::filters::tests::pick_program(&mut p, program);
                let selected = crate::numberz::program(program);
                assert_eq!(p.app.get(crate::numberz::PROGRAM), program as f32);
                for n in 0..3 {
                    assert!(
                        (p.app.get(crate::numberz::CONTROLS[n]) - selected.defaults[n] * 100.)
                            .abs()
                            < 0.0001
                    );
                }
                if let Some(gesture) = &selected.gesture {
                    focus(&mut p, Item::FxGesture(gesture.choices.len() - 1));
                    p.events(&[(7, 0)]);
                    if gesture.choices.iter().any(|c| c.label.contains("Overdub")) {
                        capture(&mut p, "matrix-numberz-overdub");
                    }
                }
                let encoded = p.app.shared.encode();
                assert_eq!(
                    crate::resonator::Shared::recall(&encoded, &Default::default()).unwrap(),
                    p.app.shared
                );
            }
            p.events(&[(14, 0)]);
        }
        for (id, program) in [(9, 7), (10, 43)] {
            focus(&mut p, Item::AudioShelf(id));
            p.events(&[(7, 0)]);
            let item = Item::Setting(p.app.setting_index(crate::numberz::PROGRAM));
            focus(&mut p, item);
            super::super::filters::tests::pick_program(&mut p, program as usize);
            let item = Item::Setting(p.app.setting_index(crate::numberz::CONTROLS[0]));
            focus(&mut p, item);
            p.events(&[(7, 0), (5, id as u8), (7, 0), (14, 0)]);
        }
        assert_eq!(
            crate::device::tests::matrix_disk_roundtrip(&p.app.shared),
            p.app.shared
        );
        assert_eq!(p.app.shared.post, crate::post_fx::Bank::default());
    }
    #[test]
    fn sparse_patch_captures_browse_grab_channels_and_parent_returns() {
        use crate::appearance::Theme;
        let mut p = enter();
        let mut g = Graph {
            enabled: true,
            ..Default::default()
        };
        g.routes.clear();
        p.app.shared.graph = Some(g);
        for _ in 0..1 {
            focus(&mut p, Item::AudioAdd);
            super::super::audio_add::tests::place_unconnected(&mut p);
        }
        connect(&mut p, 0, 1, false);
        connect(&mut p, 1, 6, false);
        connect(&mut p, 1, 9, false);
        connect(&mut p, 6, 0, false);
        connect(&mut p, 9, 0, false);
        for theme in [Theme::Dark, Theme::White] {
            p.app.appearance.theme = theme;
            for brightness in [100, 50] {
                p.app.appearance.brightness = brightness;
                focus(&mut p, Item::AudioConn(1, 9));
                capture(
                    &mut p,
                    &format!("stereo-browse-{}-{brightness}", theme.name()),
                );
                p.events(&[(7, 0), (5, 216)]); // -40: 0.60
                assert!((p.app.audio_gain() - 0.6).abs() < 0.000001);
                capture(
                    &mut p,
                    &format!("stereo-edit-{}-{brightness}", theme.name()),
                );
                p.events(&[(14, 0)]);
                assert_eq!(p.app.audio_gain(), 1.);
                focus(&mut p, Item::AudioDetail(2));
                p.events(&[(7, 0)]);
                focus(&mut p, Item::AudioChannel(3, 1));
                capture(
                    &mut p,
                    &format!("stereo-channels-{}-{brightness}", theme.name()),
                );
                p.events(&[(14, 0), (14, 0)]);
                focus(&mut p, Item::AudioOut(1, false));
                p.events(&[(7, 0)]);
                focus(&mut p, Item::AudioNode(2));
                capture(
                    &mut p,
                    &format!("stereo-armed-{}-{brightness}", theme.name()),
                );
                p.events(&[(14, 0)]);
            }
        }
        connect(&mut p, 9, 1, false);
        focus(&mut p, Item::AudioConn(9, 1));
        p.app.appearance.theme = Theme::Dark;
        p.app.appearance.brightness = 100;
        capture(&mut p, "feedback-dark-100");
        p.app.appearance.theme = Theme::White;
        capture(&mut p, "feedback-white-100");
        focus(&mut p, Item::AudioConn(1, 9));
        p.events(&[(7, 0), (7, 0)]);
        focus(&mut p, Item::AudioDetail(3));
        p.events(&[(7, 0)]);
        assert_eq!(p.app.patch_active(), Item::AudioDetail(4));
        assert!(p.app.audio_graph().pair_routes(1, 9).is_empty());
        p.events(&[(13, 0)]);
        assert!(!p.app.patch_ui.module_nav);
        assert_eq!(
            p.app.patch_ui.page, AUDIO_MATRIX,
            "the Patch bar is on Modules"
        );
        p.events(&[(7, 0), (7, 0)]);
        p.app.shift = true;
        p.events(&[(14, 0)]);
        p.app.shift = false;
        assert_eq!(p.app.tab, 0);
    }
    #[test]
    fn channels_owns_covered_hits_title_is_inert_and_upper_graph_remains_usable() {
        let mut p = enter();
        focus(&mut p, Item::AudioConn(1, 3));
        p.events(&[(7, 0), (7, 0)]);
        focus(&mut p, Item::AudioDetail(2));
        p.events(&[(7, 0)]);
        let shared = p.app.shared.clone();
        let panel = Rect(16, 232, 768, 186);
        for hit in &p.app.hits {
            let overlap = hit.r.intersection(panel);
            if overlap.2 > 0 && overlap.3 > 0 {
                assert!(
                    matches!(hit.a, Action::PatchItem(Item::AudioChannel(..))),
                    "covered hit must belong to a visible channel cell"
                );
            }
        }
        for (x, y) in [(60, 250), (440, 390), (50, 370), (770, 260)] {
            assert!(
                !p.app.hits.iter().any(|h| h.r.contains(x, y)),
                "title/blank area has no underlying hit"
            );
            p.app.pointer(x, y, true);
            p.app.pointer(x, y, false);
            p.app.render(&mut p.painter);
            assert!(p.app.audio_ui.grab.is_none());
            p.events(&[(5, 255)]);
            assert_eq!(
                p.app.shared, shared,
                "blank pointer plus encoder browses, never edits"
            );
        }
        p.app.pointer(160, 328, true);
        p.app.pointer(160, 328, false);
        p.app.render(&mut p.painter);
        assert_eq!(p.app.patch_active(), Item::AudioChannel(1, 0));
        assert!(p.app.audio_ui.grab.is_some());
        p.events(&[(5, 255)]);
        assert_eq!(
            p.app.audio_graph().gain(
                Port {
                    node: 1,
                    channel: 1
                },
                Port {
                    node: 3,
                    channel: 0
                }
            ),
            -0.01
        );
        assert_eq!(
            p.app.audio_graph().gain(
                Port {
                    node: 1,
                    channel: 0
                },
                Port {
                    node: 3,
                    channel: 0
                }
            ),
            1.
        );
        capture(&mut p, "repair-visible-channel-hit");
        p.events(&[(14, 0)]);
        assert_eq!(p.app.shared, shared);
        let node = p
            .app
            .hits
            .iter()
            .find(|h| h.a == Action::PatchItem(Item::AudioNode(0)))
            .unwrap()
            .r;
        let (x, y) = (node.0 + node.2 / 2, node.1 + node.3 / 2);
        assert!(y < 232);
        p.app.pointer(x, y, true);
        p.app.pointer(x, y, false);
        p.app.render(&mut p.painter);
        assert_eq!(p.app.audio_ui.module, Some(0));
        assert_eq!(p.app.patch_active(), Item::AudioDetail(4));
        p.events(&[(7, 0)]);
        assert_eq!(p.app.patch_ui.page, PLAY);
        assert_eq!(p.app.audio_ui.instance, Some(0));
        p.events(&[(14, 0)]);
        assert_eq!(p.app.patch_ui.page, AUDIO_MATRIX);
        assert_eq!(p.app.shared, shared);
    }
    #[test]
    fn cached_navigation_reuses_gain_changes_and_falls_back_for_topology() {
        let mut p = enter();
        focus(&mut p, Item::AudioAdd);
        super::super::audio_add::tests::place_unconnected(&mut p);
        p.events(&[(14, 0)]);
        // The canvas (and its navigation cache) draws a played graph.
        let mut shared = p.app.shared.clone();
        shared.graph.as_mut().unwrap().enabled = true;
        p.app.write_shared(shared);
        focus(&mut p, Item::AudioNode(0));
        let g = p.app.audio_graph();
        let order = super::super::audio_canvas::order(&g);
        let mut gain = g.clone();
        gain.enabled = true;
        gain.routes[0].gain = -0.5;
        assert_eq!(
            p.app
                .audio_ui
                .canvas
                .borrow()
                .as_ref()
                .unwrap()
                .navigation(&gain),
            Some(order)
        );
        gain.add().unwrap();
        assert!(p
            .app
            .audio_ui
            .canvas
            .borrow()
            .as_ref()
            .unwrap()
            .navigation(&gain)
            .is_none());
        let mut shared = p.app.shared.clone();
        shared.graph = Some(gain);
        p.app.write_shared(shared);
        assert!(!p.app.audio_items().contains(&Item::AudioShelf(10)));
        p.app.audio_press(Item::Chain(5)); // production inventory transition before repaint
        assert!(
            p.app.audio_items().contains(&Item::AudioShelf(10)),
            "new instance is reachable in Connect existing before repaint rebuilds navigation"
        );
        p.events(&[]);
        focus(&mut p, Item::AudioShelf(10));
        p.events(&[(7, 0), (14, 0)]);
        assert_eq!(p.app.patch_active(), Item::AudioShelf(10));
        let mut shared = p.app.shared.clone();
        shared
            .graph
            .as_mut()
            .unwrap()
            .replace_pair(9, 10, &[(0, 0, 1.), (1, 1, 1.)]);
        assert!(p
            .app
            .audio_ui
            .canvas
            .borrow()
            .as_ref()
            .unwrap()
            .navigation(shared.graph.as_ref().unwrap())
            .is_none());
        p.app.write_shared(shared);
        focus(&mut p, Item::AudioNode(9));
        p.events(&[(7, 0)]);
        assert!(p.app.audio_items().contains(&Item::AudioConn(9, 10)));
        p.events(&[]);
        focus(&mut p, Item::AudioConn(9, 10));
        p.events(&[(7, 0), (5, 255), (14, 0)]);
        assert_eq!(p.app.patch_active(), Item::AudioConn(9, 10));
        focus(&mut p, Item::AudioRemove(9));
        // Opens the confirmation on Cancel; turn to Remove, press.
        p.events(&[(7, 0), (5, 1), (7, 0)]);
        assert!(!p.app.audio_items().iter().any(|i| matches!(
            i,
            Item::AudioNode(9)
                | Item::AudioShelf(9)
                | Item::AudioOut(9, _)
                | Item::AudioConn(9, _)
                | Item::AudioRemove(9)
        )));
    }
}
