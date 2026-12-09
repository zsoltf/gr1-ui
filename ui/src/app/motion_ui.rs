//! Shared Resonator interaction: source, relative knob, keep/cancel.
use super::patch_root::{Item, RESONATOR};
use super::*;
use crate::panel::{Report, LFO1, LFO2, PATCH, RESONATOR_POTS};
use std::collections::VecDeque;

pub(super) const TRIGGER_TARGET: usize = crate::motion::TARGET_COUNT;
pub(super) fn destination_name(target: usize) -> &'static str {
    if target == TRIGGER_TARGET {
        "Trigger"
    } else {
        crate::motion::target_name(target)
    }
}
fn macro_destination(target: usize) -> crate::macros::Target {
    crate::macros::Target::from_id(crate::motion::target_id(target).unwrap()).unwrap()
}
pub(super) const SOUND_IDS: [&str; 11] = [
    "rings_enabled",
    "rings_bypass",
    "rings_model",
    "rings_voices",
    "rings_structure",
    "rings_brightness",
    "rings_damping",
    "rings_position",
    "rings_note",
    "rings_mix",
    "rings_width",
];
pub(super) const KNOB_TARGETS: [usize; 6] = [1, 2, 3, 4, 0, 5];
#[derive(Clone)]
pub(super) enum Routes {
    Trigger(bool),
    Instance(f32),
    Envelope(f32),
    Motion([crate::motion::Route; crate::motion::ROUTE_CAPACITY]),
    Macro([crate::macros::Mapping; 4]),
}
pub(super) struct Grab {
    pub node: Option<u32>,
    pub source: usize,
    pub target: usize,
    pub original: Routes,
}
fn restore_pair<T: Copy + Default, const N: usize>(
    current: [T; N],
    original: [T; N],
    pair: impl Fn(&T) -> bool,
    empty: impl Fn(&T) -> bool,
) -> Option<[T; N]> {
    let mut restored = current;
    for route in &mut restored {
        if pair(route) {
            *route = T::default();
        }
    }
    for route in original.iter().filter(|r| pair(r)) {
        let slot = restored.iter().position(&empty)?;
        restored[slot] = *route;
    }
    Some(restored)
}
pub(super) struct Ui {
    pub view: usize,
    pub bank: usize,
    pub selected: [usize; 2],
    pub armed: Option<usize>,
    pub route_grab: Option<Grab>,
    pub held: Option<(i32, bool)>,
    pub held_capture: Option<(u32, [usize; 4])>,
    pub actions: Option<(usize, usize)>,
    pub learn: Option<usize>,
    pub preview: Option<crate::motion::Preview>,
    pub cv: [f32; 8],
    pub triggers: [u32; 2],
    pub effective: Option<[f32; 7]>,
    pub post_effective: Option<[f32; 33]>,
    pub history: VecDeque<[f32; 8]>,
    sampled: Option<Instant>,
    pub context: Option<(usize, usize)>,
    pub token: u32,
    last_knob: usize,
    prefix: Option<usize>,
    pub demo_midi: Box<crate::midi::Input>,
    remainder: [f32; 6],
    role: [Option<usize>; 6],
}
impl Default for Ui {
    fn default() -> Self {
        Self {
            view: 0,
            bank: 0,
            selected: [0; 2],
            armed: None,
            route_grab: None,
            held: None,
            held_capture: None,
            actions: None,
            learn: None,
            preview: None,
            cv: [0.; 8],
            triggers: [0; 2],
            effective: None,
            post_effective: None,
            history: VecDeque::new(),
            sampled: None,
            context: None,
            token: 1,
            last_knob: 0,
            prefix: None,
            demo_midi: Box::default(),
            remainder: [0.; 6],
            role: [None; 6],
        }
    }
}
impl App {
    pub(super) fn motion_frame(&mut self) {
        self.envelope_frame();
        if self.device.is_some() {
            self.motion_ui.post_effective = crate::resonator::post_effective();
            if let Some((cv, effective, triggers)) = crate::resonator::live() {
                self.motion_ui.cv = cv;
                self.motion_ui.triggers = triggers;
                self.motion_ui.effective = Some(effective);
            }
        } else {
            let offsets = self.shared_macro_offsets();
            let mut raw = self.shared.motion.raw(
                offsets[crate::macros::Target::RINGS_END..crate::macros::Target::MOTION_END]
                    .try_into()
                    .unwrap(),
            );
            if self.shared.sound.get("rings_enabled") != Some(1.)
                && self.shared.motion.excite_masks == [0; 2]
                && self.shared.motion.instances.is_empty()
                && self.shared.motion.second_trigger_mask == 0
                && !self.shared.motion.routes.iter().any(|r| {
                    r.source < 8
                        && r.target >= 7
                        && r.target < crate::motion::TARGET_COUNT as u32
                        && r.amount != 0.
                })
            {
                raw.settings.enabled = 0;
            }
            if let Some(preview) = &mut self.motion_ui.preview {
                preview.step(&raw.settings);
                self.motion_ui.cv = preview.cv;
                self.motion_ui.triggers[0] = preview.gates;
            }
            let extra = self.shared.motion.offsets(self.motion_ui.cv);
            let sums = std::array::from_fn(|i| {
                extra[i]
                    + offsets[crate::macros::Target::NATIVE_COUNT + i]
                    + self.envelope_value() * self.shared.motion.envelope.depth(0, i)
            });
            self.motion_ui.effective = Some(
                crate::resonator::MOD_IDS.map(|id| self.shared.sound.effective(id, sums).unwrap()),
            );
        }
        self.rack_frame();
        let now = self
            .demo_clock
            .map(|t| self.demo_started + Duration::from_secs_f32(t))
            .unwrap_or_else(Instant::now);
        if self
            .motion_ui
            .sampled
            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(33))
        {
            self.motion_ui.sampled = Some(now);
            self.motion_ui.history.push_back(self.motion_ui.cv);
            if self.motion_ui.history.len() > 120 {
                self.motion_ui.history.pop_front();
            }
        }
    }
    pub(super) fn motion_effective(&self, id: &str) -> Option<f32> {
        if let Some(n) = crate::post_fx::MOD_IDS.iter().position(|s| *s == id) {
            if self.device.is_some() {
                return self.motion_ui.post_effective.map(|v| v[n]);
            }
            let offsets = self.shared_macro_offsets();
            let cv = self.shared.motion.offsets(self.motion_ui.cv);
            let sums = std::array::from_fn(|i| {
                cv[i + 7]
                    + offsets[crate::macros::Target::MOTION_END + i]
                    + self.envelope_value() * self.shared.motion.envelope.depth(0, i + 7)
            });
            return Some(self.shared.post.effective(sums)[n]);
        }
        let i = crate::resonator::MOD_IDS.iter().position(|s| *s == id)?;
        if self.device.is_some() && self.shared.sound.get("rings_enabled") != Some(1.) {
            return None;
        }
        self.motion_ui.effective.map(|v| v[i])
    }

    pub(super) fn motion_context(&mut self) {
        let active = self.in_patch_root()
            && ((self.patch_ui.page == RESONATOR
                && (self.motion_ui.view != 4 || self.motion_ui.armed.is_some()))
                || self.patch_ui.page == super::patch_root::FILTERS
                || (self.patch_ui.page == super::patch_root::AUDIO_MATRIX
                    && self.motion_ui.armed.is_some()))
            && !self.nes_active();
        let context = active.then_some((self.performance_slot, self.parts[self.part]));
        let outer = [
            self.performance_slot,
            self.snapshot,
            self.part,
            self.parts[self.part],
        ];
        if self
            .motion_ui
            .held_capture
            .is_some_and(|(_, saved)| !active || saved != outer)
        {
            self.motion_keep_depth();
            self.motion_ui.armed = None;
            self.motion_ui.held = None;
            self.motion_ui.held_capture = None;
        }

        let changed = self.motion_ui.context.map(|c| c.0) != context.map(|c| c.0);
        let macro_changed = self.motion_ui.armed.is_some_and(|s| (8..12).contains(&s))
            && self.motion_ui.context != context;
        if changed || macro_changed {
            self.motion_ui.route_grab = None;
            self.motion_ui.armed = None;
            self.motion_ui.held = None;
            self.motion_ui.held_capture = None;
            self.motion_ui.actions = None;
            self.motion_ui.learn = None;
            self.midi_input().learn(None);
            self.motion_ui.token = self.motion_ui.token.wrapping_add(1).max(1);
        }
        self.motion_ui.context = context;

        if active && self.device.is_none() {
            for id in RESONATOR_POTS {
                if self.assignment_input().raw(id as usize).is_none() {
                    self.assignment_input().pot(id, id, 506);
                }
            }
        }
    }
    pub(super) fn midi_input(&self) -> &crate::midi::Input {
        self.device
            .as_ref()
            .map_or(&self.motion_ui.demo_midi, |d| d.midi_input())
    }
    pub(super) fn poll_resonator_midi(&mut self) {
        let learned = self.midi_input().learned();
        let values = (0..crate::midi::CONTROL_COUNT)
            .filter(|i| self.motion_ui.learn != Some(*i))
            .filter_map(|i| self.midi_input().take(i).map(|v| (i, v)))
            .collect::<Vec<_>>();
        if learned.is_none() && values.is_empty() {
            return;
        }
        let mut shared = self.shared.clone();
        if let Some((binding, value)) = learned {
            if self.motion_ui.learn == Some(binding.target) {
                let target = binding.target;
                crate::midi::bind(&mut shared.midi, binding);
                if shared.midi == self.shared.midi {
                    // Relearning the same binding still ends the transient
                    // latch and retires any pre-Learn mapped value. Changed
                    // bindings get this publication from write_shared instead.
                    self.midi_input().configure(&shared.midi);
                }
                if let Err(e) = shared.set_value(target, crate::midi::scaled(target, value)) {
                    self.notify(&e);
                }
                self.motion_ui.learn = None;
            } else {
                self.midi_input().learn(None);
            }
        }
        for (target, value) in values {
            if let Err(e) = shared.set_value(target, crate::midi::scaled(target, value)) {
                self.notify(&e);
            }
        }
        self.write_shared(shared);
    }
    pub(super) fn motion_items(&self) -> Vec<Item> {
        let setting = |id: &str| Item::Setting(self.setting_index(id));
        if self.motion_ui.view == 5 {
            return self.envelope_items();
        }
        if self.motion_ui.view == 4 {
            let mut out = vec![Item::Capture(0)];
            if self.capture_can_use() {
                out.push(Item::Capture(1));
            }
            return out;
        }
        let mut out = vec![];
        match self.motion_ui.view {
            0 => {
                // Power, then the seven sound controls, then their route rows,
                // the model/voice utilities below them. Rack is explicitly above.
                out.extend(SOUND_IDS[..2].iter().map(|id| setting(id)));
                out.extend(Self::chain_button_items(super::patch_menu::Plug::Resonate(
                    if self.audio_ui.instance == Some(2) {
                        2
                    } else {
                        1
                    },
                )));
                out.extend(SOUND_IDS[4..].iter().map(|id| setting(id)));
                for target in [1, 2, 3, 4, 0, 5, 6] {
                    out.extend(
                        (0..12)
                            .chain(std::iter::once(crate::follower::SOURCE))
                            .filter(|source| self.motion_depth(*source, target) != 0.)
                            .take(2)
                            .map(|source| Item::MotionConnection(source, target)),
                    );
                }
                out.push(Item::MotionTrigger);
                out.extend(
                    (12..15)
                        .filter(|s| {
                            self.motion_depth(*s, TRIGGER_TARGET) != 0.
                                && self.motion_ui.armed != Some(*s)
                        })
                        .map(|s| Item::MotionConnection(s, TRIGGER_TARGET)),
                );
                out.push(Item::Capture(0));
                if self.capture_can_use() {
                    out.push(Item::Capture(1));
                }
                out.extend(SOUND_IDS[2..4].iter().map(|id| setting(id)));
            }
            1 | 2 => {
                let bank = self.motion_ui.view - 1;
                let ids = if bank == 0 {
                    &crate::motion::IDS[..6]
                } else {
                    &crate::motion::IDS[6..]
                };
                out.extend(ids.iter().map(|id| setting(id)));
                if bank == 1 {
                    out.push(Item::MotionRegenerate);
                }
                for source in bank * 4..bank * 4 + 4 {
                    out.push(Item::MotionSource(source));
                    out.extend(self.source_links(source).into_iter().map(|r| r.0));
                }
                if bank == 1 {
                    for source in 12..15 {
                        out.push(Item::MotionSource(source));
                        if self.motion_depth(source, TRIGGER_TARGET) != 0. {
                            out.push(Item::MotionConnection(source, TRIGGER_TARGET));
                        }
                        if self.shared.motion.second_trigger_mask & (1 << (source - 12)) != 0
                            || self.motion_ui.route_grab.as_ref().is_some_and(|g| {
                                g.node == Some(2)
                                    && g.source == source
                                    && g.target == TRIGGER_TARGET
                            })
                        {
                            out.push(Item::InstanceConnection(source, 2, TRIGGER_TARGET));
                        }
                    }
                }
            }
            _ => {
                // Finish each visible module before moving to the next plate;
                // each plate starts with its title, which opens its face.
                out.push(Item::MotionView(0));
                out.extend(
                    [
                        "rings_enabled",
                        "rings_bypass",
                        "rings_model",
                        "rings_voices",
                        "rings_note",
                        "rings_mix",
                        "rings_width",
                        "rings_structure",
                        "rings_brightness",
                        "rings_damping",
                        "rings_position",
                    ]
                    .map(setting),
                );
                out.push(Item::MotionTrigger);
                out.extend(
                    (12..15)
                        .filter(|s| {
                            self.motion_depth(*s, TRIGGER_TARGET) != 0.
                                && self.motion_ui.armed != Some(*s)
                        })
                        .map(|s| Item::MotionConnection(s, TRIGGER_TARGET)),
                );
                for bank in 0..2 {
                    out.push(Item::MotionView(bank + 1));
                    let ids = if bank == 0 {
                        &crate::motion::IDS[1..6]
                    } else {
                        &crate::motion::IDS[7..]
                    };
                    out.extend(ids.iter().map(|id| setting(id)));
                    out.extend((bank * 4..bank * 4 + 4).map(Item::MotionSource));
                    if bank == 1 {
                        out.extend((12..15).map(Item::MotionSource));
                    }
                }
            }
        }
        out
    }
    pub(super) fn motion_connections(&self) -> Vec<(usize, usize)> {
        let cv = std::array::from_fn::<_, 7, _>(|t| self.shared.motion.depths(t));
        let mut out = vec![];
        for source in 0..12 {
            for target in 0..7 {
                let depth = if source < 8 {
                    cv[target][source]
                } else {
                    self.motion_depth(source, target)
                };
                if depth != 0. {
                    out.push((source, target));
                }
            }
        }
        out.extend(
            (12..15)
                .filter(|s| self.motion_depth(*s, TRIGGER_TARGET) != 0.)
                .map(|s| (s, TRIGGER_TARGET)),
        );
        out
    }
    pub(super) fn source_connections(&self, source: usize) -> Vec<(usize, f32)> {
        let values = self.shared.motion.source_depths(source);
        values
            .into_iter()
            .enumerate()
            .filter(|(target, amount)| {
                *amount != 0.
                    || self
                        .motion_ui
                        .route_grab
                        .as_ref()
                        .is_some_and(|g| g.source == source && g.target == *target)
            })
            .collect()
    }

    pub(super) fn motion_node(&self) -> Option<u32> {
        if let Some(grab) = &self.motion_ui.route_grab {
            return grab.node;
        }
        self.audio_ui.instance.filter(|id| *id == 2 || *id >= 9)
    }
    pub(super) fn motion_name(&self, node: Option<u32>, target: usize) -> String {
        if let Some(node) = node {
            let name = self
                .shared
                .graph
                .as_ref()
                .and_then(|g| g.nodes().into_iter().find(|n| n.0 == node))
                .map_or_else(|| format!("Instance {node}"), |n| n.2);
            let control = if node >= 9 {
                let pot = target.saturating_sub(36).min(3);
                if pot == 3 {
                    "Mix"
                } else {
                    let program = self
                        .shared
                        .graph
                        .as_ref()
                        .and_then(|g| g.numberz.iter().find(|n| n.id == node))
                        .and_then(|n| n.bank.get(crate::numberz::PROGRAM))
                        .unwrap_or(0.) as usize;
                    let label = crate::numberz::program(program).labels[pot].as_str();
                    if label.is_empty() {
                        ["POT1", "POT2", "POT3"][pot]
                    } else {
                        label
                    }
                }
            } else {
                destination_name(target)
            };
            format!("{name} {control}")
        } else {
            destination_name(target).into()
        }
    }
    pub(super) fn source_links(&self, source: usize) -> Vec<(Item, String, f32)> {
        let mut out: Vec<_> = self
            .source_connections(source)
            .into_iter()
            .map(|(t, d)| {
                (
                    Item::MotionConnection(source, t),
                    destination_name(t).into(),
                    d,
                )
            })
            .collect();
        for r in &self.shared.motion.instances {
            if r.source == source {
                out.push((
                    Item::InstanceConnection(source, r.node, r.target),
                    self.motion_name(Some(r.node), r.target),
                    r.amount,
                ));
            }
        }
        if let Some(g) = &self.motion_ui.route_grab {
            if g.source == source {
                if let Some(node) = g.node {
                    let item = Item::InstanceConnection(source, node, g.target);
                    if !out.iter().any(|r| r.0 == item) {
                        out.push((item, self.motion_name(Some(node), g.target), 0.));
                    }
                }
            }
        }
        out
    }
    fn motion_prepare_face(&mut self) {
        if self.audio_ui.instance == Some(2)
            && self.shared.graph.is_none()
            && self.motion_ui.route_grab.is_none()
        {
            let mut shared = self.shared.clone();
            shared.graph = Some(crate::audio_graph::Graph {
                enabled: false,
                ..Default::default()
            });
            self.write_shared(shared);
        }
    }
    pub(super) fn motion_instance_exists(&self, node: u32) -> bool {
        self.shared
            .graph
            .as_ref()
            .is_some_and(|g| node == 2 || g.numberz.iter().any(|n| n.id == node))
    }
    pub(super) fn motion_begin_instance(&mut self, source: usize, node: u32, target: usize) {
        if !self.motion_instance_exists(node) {
            return;
        }
        self.motion_keep_depth();
        self.patch_keep();
        let amount = if source == crate::follower::SOURCE {
            self.shared.motion.envelope.depth(node, target)
        } else if crate::follower::trigger(source) {
            f32::from(self.shared.motion.second_trigger_mask & (1 << (source - 12)) != 0)
        } else {
            self.shared.motion.instance_depth(node, target, source)
        };
        self.motion_ui.route_grab = Some(Grab {
            node: Some(node),
            source,
            target,
            original: if source == crate::follower::SOURCE {
                Routes::Envelope(amount)
            } else {
                Routes::Instance(amount)
            },
        });
    }
    pub(super) fn motion_depth(&self, source: usize, target: usize) -> f32 {
        if source == crate::follower::SOURCE {
            return self
                .shared
                .motion
                .envelope
                .depth(self.motion_node().unwrap_or(0), target);
        }
        if source >= 16 {
            return 0.;
        }
        if let Some(node) = self.motion_node() {
            return if source < 8 {
                self.shared.motion.instance_depth(node, target, source)
            } else if (12..15).contains(&source) && node == 2 && target == TRIGGER_TARGET {
                f32::from(self.shared.motion.second_trigger_mask & (1 << (source - 12)) != 0)
            } else {
                0.
            };
        }
        if (12..15).contains(&source) {
            return f32::from(
                target == TRIGGER_TARGET
                    && self.shared.motion.trigger_mask & (1 << (source - 12)) != 0,
            );
        }
        if source < 8 {
            self.shared.motion.depth(target, source)
        } else {
            self.patch().macros.0[source - 8]
                .routes
                .iter()
                .filter(|r| r.target == Some(macro_destination(target)))
                .map(|r| r.amount)
                .sum()
        }
    }
    fn motion_set_depth(&mut self, source: usize, target: usize, amount: f32) {
        if source == crate::follower::SOURCE {
            let node = self.motion_node().unwrap_or(0);
            if node != 0 && !self.motion_instance_exists(node) {
                self.motion_ui.route_grab = None;
                self.motion_ui.armed = None;
                return;
            }
            let mut shared = self.shared.clone();
            match shared.motion.envelope.set_depth(node, target, amount) {
                Ok(()) => self.write_shared(shared),
                Err(e) => self.notify(&e),
            };
            return;
        }
        if source >= 16 {
            return;
        }
        if let Some(node) = self.motion_node() {
            if !self.motion_instance_exists(node) {
                self.motion_ui.route_grab = None;
                self.motion_ui.armed = None;
                if matches!(self.motion_ui.view, 1 | 2) {
                    self.set_page_focus(Item::MotionSource(source));
                }
                return;
            }
            let mut shared = self.shared.clone();
            if source < 8 {
                if let Err(e) = shared
                    .motion
                    .set_instance_depth(node, target, source, amount)
                {
                    self.notify(&e);
                    return;
                }
            } else if node == 2 && (12..15).contains(&source) && target == TRIGGER_TARGET {
                let bit = 1 << (source - 12);
                shared.motion.second_trigger_mask =
                    (shared.motion.second_trigger_mask & !bit) | if amount > 0. { bit } else { 0 };
            } else {
                return;
            }
            self.write_shared(shared);
            return;
        }
        if (12..15).contains(&source) {
            if target == TRIGGER_TARGET {
                let mut shared = self.shared.clone();
                if shared.motion.set_trigger(source - 12, amount > 0.).is_ok() {
                    self.write_shared(shared);
                }
            }
            return;
        }
        if source < 8 {
            let mut shared = self.shared.clone();
            match shared.motion.set_depth(target, source, amount) {
                Ok(()) => self.write_shared(shared),
                Err(e) => self.error(&e),
            }
        } else {
            let mut bank = self.patch().macros.clone();
            let routes = &mut bank.0[source - 8].routes;
            let dest = macro_destination(target);
            let row = routes
                .iter()
                .position(|r| r.target == Some(dest))
                .or_else(|| routes.iter().position(|r| r.target.is_none()));
            let Some(row) = row else {
                self.notify("Macro has four destinations");
                return;
            };
            for r in routes.iter_mut() {
                if r.target == Some(dest) {
                    *r = Default::default();
                }
            }
            if amount != 0. {
                routes[row] = crate::macros::Mapping {
                    target: Some(dest),
                    amount,
                };
            }
            self.write_macro_bank(bank);
        }
    }
    pub(super) fn motion_arm(&mut self, source: usize) {
        if source >= 16 {
            return;
        }
        if self.extra_instance() && (8..12).contains(&source) {
            return;
        }
        self.motion_keep_depth();
        self.patch_keep();
        if !self.extra_instance() {
            self.remember_patch_visit();
        }
        if self.patch_ui.module_nav {
            self.patch_ui.modules.armed_from =
                self.current_plug().map(|plug| (plug, self.patch_active()));
        }
        self.motion_ui.armed = Some(source);
        if self.patch_ui.page == super::patch_root::FILTERS && crate::follower::continuous(source) {
            let id = self.fx_bindings()[0];
            self.set_page_focus(Item::Setting(self.setting_index(id)));
        } else {
            if !self.extra_instance() {
                // The source jumps to Resonate 1's destinations; the bar then
                // carries it to any other module's face.
                self.patch_ui.page = super::patch_root::RESONATOR;
                self.motion_ui.view = 0;
                self.patch_ui.modules.stop = Some(super::patch_menu::Plug::Resonate(1));
            }
            self.set_page_focus(if (12..15).contains(&source) {
                Item::MotionTrigger
            } else {
                Item::Setting(self.setting_index("rings_structure"))
            });
        }
        self.navigation_dirty = true;
        self.rack_input_context();
    }
    pub(super) fn motion_begin_trigger(&mut self, source: usize) {
        if !(12..15).contains(&source) {
            return;
        }
        if self
            .motion_ui
            .route_grab
            .as_ref()
            .is_some_and(|g| g.source == source && g.target == TRIGGER_TARGET)
        {
            return;
        }
        self.motion_prepare_face();
        self.motion_arm(source);
        let original = self.motion_depth(source, TRIGGER_TARGET) > 0.;
        self.motion_ui.route_grab = Some(Grab {
            node: self.motion_node(),
            source,
            target: TRIGGER_TARGET,
            original: if self.motion_node().is_some() {
                Routes::Instance(f32::from(original))
            } else {
                Routes::Trigger(original)
            },
        });
        self.motion_ui.armed = Some(source);
        self.set_page_focus(Item::MotionTrigger);
    }
    pub(super) fn motion_toggle_trigger(&mut self, source: usize) {
        let next = self.motion_depth(source, TRIGGER_TARGET) == 0.;
        self.motion_begin_trigger(source);
        self.motion_set_depth(source, TRIGGER_TARGET, f32::from(next));
    }
    pub(super) fn motion_begin_depth(&mut self, source: usize, target: usize) {
        if (12..15).contains(&source) {
            if target == TRIGGER_TARGET {
                self.motion_begin_trigger(source);
            }
            return;
        }

        if self
            .motion_ui
            .route_grab
            .as_ref()
            .is_some_and(|g| g.source == source && g.target == target)
        {
            return;
        }
        self.motion_prepare_face();
        let inline = self.patch_ui.page == RESONATOR
            && matches!(self.motion_ui.view, 1 | 2 | 5)
            && self.patch_active() == Item::MotionConnection(source, target);
        self.motion_keep_depth();
        self.patch_keep();
        let original = if source == crate::follower::SOURCE {
            Routes::Envelope(self.motion_depth(source, target))
        } else if let Some(node) = self.motion_node() {
            Routes::Instance(self.shared.motion.instance_depth(node, target, source))
        } else if source < 8 {
            Routes::Motion(self.shared.motion.routes)
        } else {
            Routes::Macro(self.patch().macros.0[source - 8].routes)
        };
        if !inline {
            self.motion_ui.armed = Some(source);
        }
        self.motion_ui.route_grab = Some(Grab {
            node: self.motion_node(),
            source,
            target,
            original,
        });
        if inline {
            return;
        }
        if self.patch_ui.page == RESONATOR
            && !self.extra_instance()
            && target < 7
            && self.motion_ui.view != 0
        {
            // A Resonate destination is edited on Resonate 1's face.
            self.motion_ui.view = 0;
            self.patch_ui.modules.stop = Some(super::patch_menu::Plug::Resonate(1));
        }
        self.set_page_focus(Item::Setting(
            self.setting_index(crate::motion::target_id(target).unwrap()),
        ));
    }
    pub(super) fn motion_keep_depth(&mut self) {
        let zero = self
            .motion_ui
            .route_grab
            .as_ref()
            .is_some_and(|g| self.motion_depth(g.source, g.target) == 0.);
        if let Some(grab) = self.motion_ui.route_grab.take() {
            if self.patch_ui.page == RESONATOR && matches!(self.motion_ui.view, 1 | 2 | 5) && zero {
                self.set_page_focus(Item::MotionSource(grab.source));
            }
        }
    }
    pub(super) fn motion_restore_depth(&mut self) {
        if let Some(grab) = self.motion_ui.route_grab.take() {
            // MIDI may have edited other connections during this grab. Restore
            // only this pair; a full bank keeps its newer edits and reports capacity.
            match grab.original {
                Routes::Envelope(amount) => {
                    let node = grab.node.unwrap_or(0);
                    if node == 0 || self.motion_instance_exists(node) {
                        let mut shared = self.shared.clone();
                        let _ = shared.motion.envelope.set_depth(node, grab.target, amount);
                        self.write_shared(shared);
                    }
                }
                Routes::Instance(amount) => {
                    let mut shared = self.shared.clone();
                    if let Some(node) = grab.node {
                        if !self.motion_instance_exists(node) {
                            self.motion_ui.armed = None;
                            return;
                        }
                        if grab.target == TRIGGER_TARGET {
                            let bit = 1 << (grab.source - 12);
                            shared.motion.second_trigger_mask = (shared.motion.second_trigger_mask
                                & !bit)
                                | if amount > 0. { bit } else { 0 };
                        } else {
                            let _ = shared.motion.set_instance_depth(
                                node,
                                grab.target,
                                grab.source,
                                amount,
                            );
                        }
                    }
                    self.write_shared(shared);
                }
                Routes::Trigger(original) => {
                    self.motion_set_depth(grab.source, TRIGGER_TARGET, f32::from(original))
                }
                Routes::Motion(original) => {
                    let routes = restore_pair(
                        self.shared.motion.routes,
                        original,
                        |r| r.source as usize == grab.source && r.target as usize == grab.target,
                        |r| {
                            r.source >= 8
                                || r.target >= crate::motion::TARGET_COUNT as u32
                                || r.amount == 0.
                        },
                    );
                    if let Some(routes) = routes {
                        let mut shared = self.shared.clone();
                        shared.motion.routes = routes;
                        self.write_shared(shared);
                    } else {
                        self.notify(&format!(
                            "Cannot restore depth: all{} CV routes are used",
                            crate::motion::ROUTE_CAPACITY
                        ));
                    }
                }
                Routes::Macro(original) => {
                    let mut bank = self.patch().macros.clone();
                    let routes = &mut bank.0[grab.source - 8].routes;
                    if let Some(restored) = restore_pair(
                        *routes,
                        original,
                        |r| r.target == Some(macro_destination(grab.target)),
                        |r| r.target.is_none(),
                    ) {
                        *routes = restored;
                        self.write_macro_bank(bank);
                    } else {
                        self.notify("Cannot restore depth: four destinations are now used");
                    }
                }
            }
        }
    }
    fn motion_finish(&mut self) {
        self.motion_keep_depth();
        self.motion_ui.armed = None;
        self.motion_ui.held = None;
        self.motion_ui.held_capture = None;
    }
    fn motion_step(&mut self, knob: usize, role: usize, delta: f32, step: f32) -> f32 {
        if self.motion_ui.role[knob] != Some(role) {
            self.motion_ui.role[knob] = Some(role);
            self.motion_ui.remainder[knob] = 0.;
        }
        let movement = delta + self.motion_ui.remainder[knob];
        let steps = (movement / step).trunc() * step;
        self.motion_ui.remainder[knob] = movement - steps;
        steps
    }
    fn motion_source(bank: usize, output: usize) -> usize {
        if bank == 1 && output >= 4 {
            12 + output - 4
        } else {
            bank * 4 + output
        }
    }
    pub(super) fn motion_report(&mut self, r: Report) {
        if self.motion_ui.context.is_none() || r.token != self.motion_ui.token {
            return;
        }
        if r.kind == 7 {
            if r.raw != 0 && (self.motion_ui.actions.is_some() || self.motion_ui.learn.is_some()) {
                self.motion_ui.actions = None;
                self.motion_ui.learn = None;
                self.midi_input().learn(None);
            }
            match r.pot {
                PATCH if r.raw != 0 => {
                    if self.motion_ui.armed.is_some() {
                        self.motion_finish();
                    } else if self.motion_ui.view == 5 {
                        self.motion_arm(crate::follower::SOURCE);
                    } else if matches!(self.motion_ui.view, 1 | 2) {
                        let bank = self.motion_ui.view - 1;
                        self.motion_arm(Self::motion_source(bank, self.motion_ui.selected[bank]));
                    } else {
                        self.enter_motion_view(1 + self.motion_ui.bank);
                        self.set_page_focus(Item::MotionSource(Self::motion_source(
                            self.motion_ui.bank,
                            self.motion_ui.selected[self.motion_ui.bank],
                        )));
                    }
                }
                LFO1 | LFO2 if r.raw != 0 => {
                    self.motion_ui.held = Some((r.pot, false));
                }
                LFO1 | LFO2 => {
                    if let Some((button, moved)) = self.motion_ui.held.take() {
                        if button != r.pot {
                            return;
                        }
                        if moved {
                            self.motion_finish();
                        } else {
                            let bank = (r.pot - LFO1) as usize;
                            self.motion_finish();
                            if self.motion_ui.view == 1 + bank {
                                self.motion_ui.selected[bank] = (self.motion_ui.selected[bank] + 1)
                                    % if bank == 1 { 7 } else { 4 };
                            }
                            self.motion_ui.bank = bank;
                            self.enter_motion_view(bank + 1);
                            self.set_page_focus(Item::MotionSource(Self::motion_source(
                                bank,
                                self.motion_ui.selected[bank],
                            )));
                        }
                    }
                }
                _ => {}
            }
            self.navigation_dirty = true;
            self.rack_input_context();
            return;
        }
        if r.kind != 6 || self.motion_ui.actions.is_some() || self.motion_ui.learn.is_some() {
            return;
        }
        let Some(knob) = RESONATOR_POTS.iter().position(|id| *id == r.pot) else {
            return;
        };
        self.motion_ui.last_knob = knob;
        if let Some((button, false)) = self.motion_ui.held {
            let bank = (button - LFO1) as usize;
            self.motion_arm(Self::motion_source(bank, self.motion_ui.selected[bank]));
            self.motion_ui.held = Some((button, true));
        }
        let alternate = knob == 5 && r.virtual_pot == 16;
        let delta = (r.raw - r.origin) as f32 / 1000.;
        if let Some(source) = self.motion_ui.armed {
            if (12..15).contains(&source) {
                return;
            }
            let target = if self.patch_ui.page == super::patch_root::FILTERS {
                let ids = self.fx_bindings();
                let Some(target) = ids
                    .get(if alternate { 6 } else { knob })
                    .and_then(|id| crate::motion::target_index(id))
                else {
                    return;
                };
                target
            } else if alternate {
                6
            } else {
                KNOB_TARGETS[knob]
            };
            self.motion_begin_depth(source, target);
            let limit = crate::motion::depth_limit(target);
            let step = if target == 0 { 0.1 } else { 1. };
            let steps = self.motion_step(
                knob,
                100 + source * crate::motion::TARGET_COUNT + target,
                delta * limit * 2.,
                step,
            );
            let amount = self.motion_depth(source, target) + steps;
            self.motion_set_depth(source, target, amount.clamp(-limit, limit));
        } else {
            let id = if self.motion_ui.view == 1 {
                [
                    Some("motion_tides_rate"),
                    Some("motion_tides_slope"),
                    Some("motion_tides_shape"),
                    Some("motion_tides_smooth"),
                    Some("motion_tides_shift"),
                    None,
                ][knob]
            } else if self.motion_ui.view == 2 {
                Some(if alternate {
                    "motion_marbles_jitter"
                } else {
                    [
                        "motion_marbles_rate",
                        "motion_marbles_bias",
                        "motion_marbles_spread",
                        "motion_marbles_steps",
                        "motion_marbles_loop",
                        "motion_marbles_length",
                    ][knob]
                })
            } else {
                None // Shared sound uses the seven absolute sliders; rotary gestures are routing-only.
            };
            if let Some(id) = id {
                self.patch_keep();
                let index = self.setting_index(id);
                let target = crate::midi::target(id).unwrap();
                let (lo, hi, step) = crate::midi::range(target);
                let base = self.get(id);
                let next = if matches!(id, "motion_tides_rate" | "motion_marbles_rate") {
                    base * (hi / lo).powf(delta)
                } else {
                    base + delta * (hi - lo)
                };
                let steps = self.motion_step(knob, target, next - base, step);
                self.set(index, (base + steps).clamp(lo, hi));
                self.set_page_focus(Item::Setting(index));
            }
        }
    }
    pub(super) fn motion_key(&mut self, key: Keycode, down: bool, repeat: bool, mods: Mod) -> bool {
        if self.motion_ui.context.is_none() {
            return false;
        }
        if self.motion_ui.actions.is_some() || self.motion_ui.learn.is_some() {
            return matches!(
                key,
                Keycode::T
                    | Keycode::R
                    | Keycode::M
                    | Keycode::Z
                    | Keycode::X
                    | Keycode::Num1
                    | Keycode::Num2
                    | Keycode::Num3
                    | Keycode::Num4
                    | Keycode::Num5
                    | Keycode::Num6
                    | Keycode::Left
                    | Keycode::Right
            );
        }
        if key == Keycode::Z || key == Keycode::X {
            self.assignment_input().button(
                if key == Keycode::Z { LFO1 } else { LFO2 },
                down,
                false,
            );
            self.poll_assignment();
            return true;
        }
        if !down {
            return false;
        }
        if !repeat {
            match key {
                Keycode::T => {
                    self.motion_ui.prefix = Some(0);
                    return true;
                }
                Keycode::R => {
                    self.motion_ui.prefix = Some(1);
                    return true;
                }
                Keycode::M => {
                    self.motion_ui.prefix = Some(2);
                    return true;
                }
                _ => {}
            }
        }
        let n = match key {
            Keycode::Num1 => Some(0),
            Keycode::Num2 => Some(1),
            Keycode::Num3 => Some(2),
            Keycode::Num4 => Some(3),
            Keycode::Num5 => Some(4),
            Keycode::Num6 => Some(5),
            _ => None,
        };
        if let Some(bank) = self.motion_ui.prefix.take() {
            if let Some(n) = n.filter(|n| *n < 4) {
                self.motion_arm(bank * 4 + n);
                return true;
            }
        }
        let (knob, delta) = if let Some(n) = n {
            (n, 25)
        } else {
            match key {
                Keycode::Left => (self.motion_ui.last_knob, -10),
                Keycode::Right => (self.motion_ui.last_knob, 10),
                _ => return false,
            }
        };
        let pot = RESONATOR_POTS[knob];
        let previous = self.assignment_input().raw(pot as usize).unwrap_or(506);
        self.assignment_input().pot(
            pot,
            if knob == 5 && mods.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD) {
                16
            } else {
                pot
            },
            (previous + delta).clamp(6, 1006),
        );
        self.poll_assignment();
        true
    }
    pub(super) fn motion_action_choices(&self, target: usize) -> Vec<(&'static str, u8)> {
        let mut out = vec![("MIDI Learn", 0)];
        let id = crate::midi::target_id(target);
        if (crate::macros::Target::NATIVE_COUNT..crate::macros::Target::COUNT)
            .map(crate::macros::Target)
            .any(|t| t.id() == id)
        {
            out.push(("Assign macro", 1));
        }
        if self.shared.midi.iter().any(|b| b.target == target) {
            out.push(("Clear MIDI binding", 2));
        }
        out
    }
    pub(super) fn motion_turn(&mut self, delta: i32) -> bool {
        let count = self.motion_ui.actions.map_or(0, |(target, _)| {
            self.motion_action_choices(target).len() as i32
        });
        if let Some((_, focus)) = &mut self.motion_ui.actions {
            *focus = (*focus as i32 + delta).clamp(0, count - 1) as usize;
            return true;
        }
        if self.motion_ui.learn.is_some() {
            return true;
        }
        if let Some(grab) = &self.motion_ui.route_grab {
            let (source, target) = (grab.source, grab.target);
            let limit = if target == TRIGGER_TARGET {
                1.
            } else {
                crate::motion::depth_limit(target)
            };
            self.motion_set_depth(
                source,
                target,
                (self.motion_depth(source, target) + delta as f32).clamp(-limit, limit),
            );
            return true;
        }
        false
    }
    pub(super) fn motion_escape(&mut self) -> bool {
        if !matches!(self.patch_ui.page, RESONATOR | super::patch_root::FILTERS) {
            return false;
        }
        if self.motion_ui.actions.take().is_some() {
            return true;
        }
        if self.motion_ui.learn.take().is_some() {
            self.midi_input().learn(None);
            return true;
        }
        if self.motion_ui.armed.take().is_some() {
            self.motion_ui.held = None;
            return true;
        }
        false
    }
    pub(super) fn motion_shift_select(&mut self) {
        if self.motion_ui.armed == Some(crate::follower::SOURCE)
            || self
                .motion_ui
                .route_grab
                .as_ref()
                .is_some_and(|g| g.source == crate::follower::SOURCE)
            || matches!(
                self.patch_active(),
                Item::MotionConnection(crate::follower::SOURCE, _)
                    | Item::InstanceConnection(crate::follower::SOURCE, _, _)
                    | Item::EnvelopeTap
            )
            || (self.patch_ui.page == RESONATOR && self.motion_ui.view == 5)
        {
            return;
        }
        if self.extra_instance()
            || self
                .motion_ui
                .route_grab
                .as_ref()
                .is_some_and(|g| g.node.is_some())
            || matches!(self.patch_active(), Item::InstanceConnection(..))
        {
            return;
        }
        let depth = self
            .motion_ui
            .route_grab
            .as_ref()
            .filter(|g| g.source < 8)
            .map(|g| 25 + g.target * 8 + g.source);
        let target = depth.or_else(|| match self.patch_active() {
            Item::Setting(i) => crate::midi::target(&self.catalog[i].id),
            Item::MotionConnection(source, target) if source < 8 => Some(25 + target * 8 + source),
            _ => None,
        });
        self.patch_keep();
        if let Some(target) = target {
            self.motion_ui.actions = Some((target, 0));
        }
    }
    pub(super) fn motion_action_press(&mut self) -> bool {
        let Some((target, focus)) = self.motion_ui.actions.take() else {
            return false;
        };
        // The list can shrink while it is open (a binding cleared elsewhere).
        let Some(choice) = self.motion_action_choices(target).get(focus).map(|c| c.1) else {
            return true;
        };
        match choice {
            0 => {
                self.motion_ui.learn = Some(target);
                self.midi_input().learn(Some(target));
            }
            1 => {
                self.rings_macro_route(&crate::midi::target_id(target));
            }
            _ => {
                let mut shared = self.shared.clone();
                shared.midi.retain(|b| b.target != target);
                self.write_shared(shared);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::panel_tests::Panel;
    use super::*;
    #[test]
    fn source_faces_scroll_every_connection_and_edit_filter_depths_inline() {
        let mut p = setup();
        for target in 0..crate::motion::TARGET_COUNT {
            for source in 0..8 {
                p.app.shared.motion.set_depth(target, source, 1.).unwrap();
            }
        }
        let bases = (p.app.shared.sound, p.app.shared.post.clone());
        for (module, bank) in [(3, 0), (4, 1)] {
            p.app.open_module_page(module);
            p.events(&[]);
            let mut seen = std::collections::BTreeSet::new();
            let count = p.app.page_items(RESONATOR).len();
            for _ in 0..count {
                if let Item::MotionConnection(source, target) = p.app.patch_active() {
                    assert!((bank * 4..bank * 4 + 4).contains(&source));
                    assert!(
                        p.app
                            .hits
                            .iter()
                            .any(|h| h.a
                                == Action::PatchItem(Item::MotionConnection(source, target))),
                        "source{source} target{target} must have a visible matching hit"
                    );
                    seen.insert((source, target));
                }
                p.events(&[(5, 1)]);
            }
            assert_eq!(seen.len(), 4 * crate::motion::TARGET_COUNT);
            let source = bank * 4 + 3;
            let target = crate::motion::TARGET_COUNT - 1;
            let item = Item::MotionConnection(source, target);
            if bank == 1 {
                p.app.motion_ui.armed = Some(0);
            }
            p.app.set_page_focus(item);
            p.events(&[]);
            let row = p
                .app
                .hits
                .iter()
                .find(|h| h.a == Action::PatchItem(item))
                .unwrap()
                .r;
            let before = p.painter.save(row);
            let armed = p.app.motion_ui.armed;
            if let Some(out) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
                p.painter
                    .png(&std::path::Path::new(&out).join(format!("full-source-bank{bank}.png")))
                    .unwrap();
            }
            p.events(&[(7, 0), (5, 255)]);
            assert_eq!(p.app.motion_ui.view, bank + 1);
            assert_eq!(p.app.patch_active(), item);
            assert_eq!(p.app.motion_depth(source, target), 0.);
            assert_ne!(
                p.painter.save(row),
                before,
                "the actual depth readout changes visibly"
            );
            assert!(
                p.app.hits.iter().any(|h| h.a == Action::PatchItem(item)),
                "zero stays visible until keep/cancel"
            );
            p.events(&[(14, 0)]);
            assert_eq!(p.app.motion_depth(source, target), 1.);
            assert_eq!(p.app.patch_active(), item);
            assert_eq!(
                p.app.motion_ui.armed, armed,
                "inline editing does not change the source-mapping mode"
            );
            if p.painter.save(row) != before {
                if let Some(out) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
                    p.painter
                        .png(
                            &std::path::Path::new(&out)
                                .join(format!("full-source-bank{bank}-cancel.png")),
                        )
                        .unwrap();
                }
            }
            assert!(
                p.painter.save(row) == before,
                "cancel redraws the original signed depth"
            );
            p.events(&[(7, 0), (5, 1), (7, 0)]);
            assert_eq!(p.app.motion_depth(source, target), 2.);
            p.events(&[(7, 0), (5, 254), (7, 0)]);
            assert_eq!(p.app.motion_depth(source, target), 0.);
            assert_eq!(p.app.patch_active(), Item::MotionSource(source));
            assert!(!p.app.page_items(RESONATOR).contains(&item));
            assert_eq!((p.app.shared.sound, p.app.shared.post.clone()), bases);
        }
    }
    fn setup() -> Panel {
        let mut p = Panel::new();
        p.app.open_patch_page(RESONATOR, None);
        p.events(&[]);
        p
    }
    fn button(p: &mut Panel, id: i32, down: bool) {
        assert!(p.app.assignment_input().button(id, down, false));
        p.app.poll_assignment();
        p.app.render(&mut p.painter);
    }
    fn move_by(p: &mut Panel, knob: usize, delta: i32) {
        let pot = RESONATOR_POTS[knob];
        let raw = p.app.assignment_input().raw(pot as usize).unwrap();
        assert!(p
            .app
            .assignment_input()
            .pot(pot, pot, raw + delta)
            .is_none());
        p.app.poll_assignment();
    }
    #[test]
    fn batched_rack_detents_match_individual_navigation_and_depth_cancel() {
        let fixture = || {
            let mut p = setup();
            for target in 0..7 {
                for source in 0..8 {
                    p.app.shared.motion.set_depth(target, source, 3.).unwrap();
                }
            }
            p.app.enter_motion_view(3);
            p.app.set_page_focus(Item::MotionView(0));
            p.events(&[]);
            p.app.render_passes = 0;
            p
        };
        let mut batch = fixture();
        let mut individual = fixture();
        let index = batch
            .app
            .page_items(RESONATOR)
            .iter()
            .position(|i| *i == Item::MotionSource(7))
            .unwrap();
        let from = batch
            .app
            .page_items(RESONATOR)
            .iter()
            .position(|i| *i == batch.app.patch_active())
            .unwrap();
        let index = index - from;
        let mut events = Vec::new();
        for _ in 0..index {
            events.extend([(5, 1), (16, 0), (9, 0), (11, 0), (8, 0)]);
        }
        events.push((7, 0));
        batch.events(&events);
        for event in events {
            individual.events(&[event]);
        }
        assert_eq!(batch.app.motion_ui.armed, Some(7));
        assert_eq!(batch.app.patch_active(), individual.app.patch_active());
        assert_eq!(batch.app.shared, individual.app.shared);
        assert!(batch.app.render_passes * 2 < individual.app.render_passes);
        assert!(
            batch.app.render_passes <= 3,
            "stream notifications must not paint between queued detents: {} passes",
            batch.app.render_passes
        );
        let mut edit = vec![(5, 255), (7, 0)]; // Width, then grab its depth.
        for _ in 0..10 {
            edit.extend([(5, 1), (16, 0)]);
        }
        edit.push((14, 0));
        let before = batch.app.shared.clone();
        batch.events(&edit);
        for event in edit {
            individual.events(&[event]);
        }
        assert_eq!(batch.app.shared, before);
        assert_eq!(batch.app.shared, individual.app.shared);
        assert_eq!(batch.app.patch_active(), individual.app.patch_active());
    }
    #[test]
    fn trigger_select_toggles_each_press_and_patch_keeps_without_a_second_cable() {
        let mut p = setup();
        p.app.motion_arm(12);
        p.events(&[(7, 0)]);
        assert_eq!(p.app.shared.motion.trigger_mask, 1);
        p.events(&[(7, 0)]);
        assert_eq!(
            p.app.shared.motion.trigger_mask, 0,
            "second Select disconnects"
        );
        p.events(&[(7, 0)]);
        assert_eq!(p.app.shared.motion.trigger_mask, 1);
        p.events(&[(14, 0)]);
        assert_eq!(
            p.app.shared.motion.trigger_mask, 0,
            "Escape restores entry value"
        );
        p.events(&[(7, 0)]);
        button(&mut p, PATCH, true);
        assert_eq!(p.app.shared.motion.trigger_mask, 1);
        assert!(p.app.motion_ui.armed.is_none());

        // The old extra patch plug ended here, separate from the routed cable.
        let plug = Rect(651, 402, 16, 14);
        p.app.motion_ui.armed = None;
        p.app.render(&mut p.painter);
        let unarmed = p.painter.save(plug);
        p.app.motion_arm(12);
        p.app.render(&mut p.painter);
        assert_eq!(
            p.painter.save(plug),
            unarmed,
            "connected trigger has one cable"
        );
    }
    #[test]
    fn trigger_badge_reopens_its_route_and_escape_restores_it() {
        for source in [12, 13, 14] {
            let mut p = setup();
            p.app.motion_set_depth(source, TRIGGER_TARGET, 1.);
            p.events(&[]);
            let expected = 1 << (source - 12);
            let r = p
                .app
                .hits
                .iter()
                .rev()
                .find(|h| h.a == Action::PatchItem(Item::MotionConnection(source, TRIGGER_TARGET)))
                .expect("the badge is drawn")
                .r;
            let (x, y) = (r.0 + r.2 / 2, r.1 + r.3 / 2);
            p.app.pointer(x, y, true);
            p.app.release_pointer(x, y);
            p.events(&[]);
            assert_eq!(p.app.motion_ui.armed, Some(source));
            assert_eq!(p.app.patch_active(), Item::MotionTrigger);
            assert_eq!(
                p.app.shared.motion.trigger_mask, expected,
                "opening keeps the cable"
            );
            p.events(&[(5, 255)]);
            assert_eq!(p.app.shared.motion.trigger_mask, 0);
            p.events(&[(14, 0), (14, 0)]);
            assert_eq!(
                p.app.shared.motion.trigger_mask, expected,
                "Escape restores it"
            );
        }
    }
    #[test]
    fn trigger_badge_opens_without_toggling_and_unused_socket_finds_the_sources() {
        let mut p = setup();
        p.app.motion_set_depth(13, TRIGGER_TARGET, 1.);
        p.app.action(Action::PatchItem(Item::MotionConnection(
            13,
            TRIGGER_TARGET,
        )));
        p.events(&[]);
        assert_eq!(p.app.motion_ui.view, 0);
        assert_eq!(p.app.patch_active(), Item::MotionTrigger);
        assert_eq!(p.app.shared.motion.trigger_mask, 2, "opening is navigation");
        assert!(
            !p.app
                .motion_items()
                .contains(&Item::MotionConnection(13, TRIGGER_TARGET)),
            "the armed On value belongs to the socket control"
        );
        p.events(&[(5, 255)]);
        assert_eq!(p.app.shared.motion.trigger_mask, 0);
        p.events(&[(14, 0), (14, 0)]);
        assert_eq!(p.app.shared.motion.trigger_mask, 2);
        assert!(p.app.motion_ui.armed.is_none());
        p.app.action(Action::PatchItem(Item::MotionTrigger));
        p.events(&[]);
        assert_eq!(p.app.motion_ui.view, 2);
        assert_eq!(p.app.patch_active(), Item::MotionSource(12));
        assert_eq!(p.app.shared.motion.trigger_mask, 2);
    }
    #[test]
    fn all_three_trigger_sources_patch_cancel_keep_and_preserve_macros_and_parts() {
        for lane in 0..3 {
            let mut p = setup();
            p.app.motion_set_depth(0, 1, 17.);
            let continuous = p.app.shared.motion.routes;
            let bases = p.app.shared.sound;
            button(&mut p, LFO2, true);
            button(&mut p, LFO2, false);
            for _ in 0..4 + lane {
                button(&mut p, LFO2, true);
                button(&mut p, LFO2, false);
            }
            assert_eq!(p.app.patch_active(), Item::MotionSource(12 + lane));
            p.events(&[(7, 0)]);
            assert_eq!(p.app.motion_ui.armed, Some(12 + lane));
            assert_eq!(p.app.patch_active(), Item::MotionTrigger);
            move_by(&mut p, 0, 25);
            assert_eq!(p.app.shared.sound, bases);
            assert_eq!(p.app.shared.motion.routes, continuous);
            p.events(&[(7, 0)]);
            assert_eq!(p.app.shared.motion.trigger_mask, 1 << lane);
            let other = (lane + 1) % 3;
            let mut shared = p.app.shared.clone();
            shared.motion.set_trigger(other, true).unwrap();
            p.app.write_shared(shared);
            p.events(&[(14, 0)]);
            assert_eq!(
                p.app.shared.motion.trigger_mask,
                1 << other,
                "cancel only restores the selected binary pair"
            );
            assert_eq!(p.app.motion_ui.armed, Some(12 + lane));
            p.events(&[(14, 0)]);
            assert!(p.app.motion_ui.armed.is_none());
            button(&mut p, LFO2, true);
            button(&mut p, LFO2, false);
            p.events(&[(7, 0), (7, 0)]);
            assert_eq!(p.app.shared.motion.trigger_mask, (1 << lane) | (1 << other));
            assert!(p.app.motion_ui.route_grab.is_some());
            button(&mut p, PATCH, true);
            assert!(p.app.motion_ui.armed.is_none());
            let saved = p.app.shared.clone();
            let recalled =
                crate::resonator::Shared::recall(&saved.encode(), &p.app.patch().macros).unwrap();
            assert_eq!(recalled, saved);
            button(&mut p, LFO2, true);
            button(&mut p, LFO2, false);
            p.events(&[(7, 0)]);
            p.app.action(Action::PartEnable(1));
            p.app.action(Action::Part(1));
            p.events(&[]);
            assert_eq!(p.app.shared, saved);
            assert_eq!(
                p.app.motion_ui.armed,
                Some(12 + lane),
                "a trigger is not a per-patch macro identity"
            );
            button(&mut p, PATCH, true);
            for m in 0..4 {
                p.app.motion_arm(8 + m);
                move_by(&mut p, 0, 25);
                p.app.render(&mut p.painter);
                assert_ne!(p.app.motion_depth(8 + m, 1), 0.);
                p.events(&[(14, 0), (14, 0)]);
                assert_eq!(p.app.motion_depth(8 + m, 1), 0.);
            }
            assert_eq!(p.app.shared.motion.routes, continuous);
            assert_eq!(p.app.shared.motion.trigger_mask, saved.motion.trigger_mask);
        }
    }
    #[test]
    fn physical_shortcuts_relative_knobs_slow_turns_cancel_and_part_changes_keep_shared_sound() {
        let mut p = setup();
        let native = p.app.patch().params;
        let enabled = p.app.setting_index("rings_enabled");
        p.app.set(enabled, 1.);
        button(&mut p, LFO1, true);
        button(&mut p, LFO1, false);
        assert_eq!(p.app.motion_ui.view, 1);
        assert_eq!(p.app.patch_active(), Item::MotionSource(0));
        button(&mut p, PATCH, true);
        assert_eq!(p.app.motion_ui.armed, Some(0));
        assert_eq!(p.app.motion_ui.view, 0, "Resonate 1's destinations");
        // Replaying single-ADC changes catches lost movement from per-event rounding.
        let pot = RESONATOR_POTS[0];
        let start = p.app.assignment_input().raw(pot as usize).unwrap();
        for raw in start + 1..=start + 40 {
            p.app.assignment_input().pot(pot, pot, raw);
        }
        p.app.poll_assignment();
        assert_eq!(p.app.motion_depth(0, 1), 8.);
        move_by(&mut p, 1, -50);
        assert_eq!(p.app.motion_depth(0, 2), -10.);
        p.events(&[(14, 0)]);
        assert_eq!(p.app.motion_depth(0, 1), 8.);
        assert_eq!(p.app.motion_depth(0, 2), 0.);
        p.app.action(Action::PartEnable(1));
        p.app.action(Action::Part(1));
        p.events(&[]);
        assert_eq!(p.app.get("rings_enabled"), 1.);
        assert_eq!(p.app.get("rings_structure"), 35.);
        assert_eq!(p.app.motion_depth(0, 1), 8.);
        assert_eq!(p.app.motion_ui.armed, Some(0));
        button(&mut p, PATCH, true);
        assert!(p.app.motion_ui.armed.is_none());
        // A held source needs no Select: first knob selects its destination.
        button(&mut p, LFO2, true);
        move_by(&mut p, 3, 50);
        button(&mut p, LFO2, false);
        assert_eq!(p.app.motion_depth(4, 4), 10.);
        assert!(p.app.motion_ui.armed.is_none());
        assert_eq!(p.app.patches[0].params, native);
        let slot = p.app.part;
        p.app.action(Action::Part(0));
        assert_eq!(p.app.get("rings_enabled"), 1.);
        assert_eq!(p.app.motion_depth(4, 4), 10.);
        p.app.action(Action::Part(slot));
    }
    #[test]
    fn cancelling_one_depth_preserves_other_midi_depths_and_full_bank_edits() {
        let mut p = setup();
        let bases = p.app.shared.sound.clone();
        p.app.motion_set_depth(0, 1, 1.);
        let mut shared = p.app.shared.clone();
        shared.midi.push(crate::midi::Binding {
            channel: 2,
            cc: 20,
            target: 25 + 8,
        });
        p.app.write_shared(shared);
        p.app.motion_begin_depth(0, 2);
        move_by(&mut p, 1, 25);
        assert!(p.app.midi_input().capture(2, 20, 127));
        p.app.poll_resonator_midi();
        assert_eq!(p.app.motion_depth(0, 1), 100.);
        p.events(&[(14, 0)]);
        assert_eq!(p.app.motion_depth(0, 1), 100.);
        assert_eq!(p.app.motion_depth(0, 2), 0.);
        assert_eq!(p.app.shared.sound, bases);

        // Every other pair can be added during a grab, and cancellation still
        // restores this pair without evicting any of those independent edits.
        p.app.motion_begin_depth(0, 1);
        p.app.motion_set_depth(0, 1, 0.);
        for target in 0..7 {
            for source in 0..8 {
                if (source, target) != (0, 1) {
                    p.app.motion_set_depth(source, target, 10.);
                }
            }
        }
        p.app.motion_restore_depth();
        assert_eq!(p.app.motion_depth(0, 1), 100.);
        for target in 0..7 {
            for source in 0..8 {
                if (source, target) != (0, 1) {
                    assert_eq!(p.app.motion_depth(source, target), 10.);
                }
            }
        }

        // Legacy duplicate pairs can sum beyond one route's range. Cancel
        // retains those original contributions, without reverting another pair.
        let mut shared = p.app.shared.clone();
        shared.motion.routes = [Default::default(); crate::motion::ROUTE_CAPACITY];
        for (slot, amount) in [50., 60.].into_iter().enumerate() {
            shared.motion.routes[slot] = crate::motion::Route {
                source: 0,
                target: 1,
                amount,
            };
        }
        p.app.write_shared(shared);
        p.app.motion_begin_depth(0, 1);
        p.app.motion_set_depth(0, 1, 20.);
        p.app.motion_set_depth(1, 2, 40.);
        p.app.motion_restore_depth();
        assert_eq!(p.app.motion_depth(0, 1), 110.);
        assert_eq!(p.app.motion_depth(1, 2), 40.);

        p.app.motion_set_depth(8, 1, 10.);
        p.app.motion_begin_depth(8, 1);
        p.app.motion_set_depth(8, 1, 30.);
        p.app.motion_set_depth(8, 2, 40.);
        p.app.motion_restore_depth();
        assert_eq!(p.app.motion_depth(8, 1), 10.);
        assert_eq!(p.app.motion_depth(8, 2), 40.);
    }
    #[test]
    fn learn_uses_its_own_first_value_and_other_mappings_keep_running() {
        for learned_cc in [20, 21] {
            let mut p = setup();
            let mut shared = p.app.shared.clone();
            shared.midi = vec![
                crate::midi::Binding {
                    channel: 2,
                    cc: 22,
                    target: 7,
                },
                crate::midi::Binding {
                    channel: 2,
                    cc: 20,
                    target: 6,
                },
            ];
            p.app.write_shared(shared);
            assert!(p.app.midi_input().capture(2, 20, 127)); // old queued target value
            p.app
                .set_page_focus(Item::Setting(p.app.setting_index("rings_structure")));
            p.app.motion_shift_select();
            p.app.motion_action_press();
            assert_eq!(p.app.motion_ui.learn, Some(6));
            assert!(p.app.midi_input().capture(2, learned_cc, 0)); // one message is sufficient
            assert!(p.app.midi_input().capture(2, 22, 0)); // other mappings still run
            p.app.poll_resonator_midi();
            p.app.poll_resonator_midi(); // an unchanged binding cannot replay its old queued value
            assert_eq!(p.app.get("rings_brightness"), 0.);
            assert!(p.app.motion_ui.learn.is_none());
            assert_eq!(p.app.get("rings_structure"), 0.);
            assert!(p
                .app
                .shared
                .midi
                .iter()
                .any(|b| b.target == 6 && b.cc == learned_cc));
            assert!(p.app.midi_input().learned().is_none());
            assert!(p.app.midi_input().capture(2, learned_cc, 127));
            p.app.poll_resonator_midi();
            assert_eq!(p.app.get("rings_structure"), 100.);
        }
    }
    #[test]
    fn midi_learn_all_control_endpoints_and_performance_recall_preserve_patch_profiles() {
        let mut p = setup();
        let legacy = p.app.patch().macros.clone();
        p.app
            .set_page_focus(Item::Setting(p.app.setting_index("rings_structure")));
        p.events(&[(28, 0), (7, 0)]);
        assert_eq!(p.app.motion_ui.learn, Some(6));
        assert!(p.app.midi_input().capture(2, 20, 127));
        p.app.poll_resonator_midi();
        assert_eq!(p.app.get("rings_structure"), 100.);
        assert_eq!(p.app.shared.midi[0].channel, 2);
        assert!(p.app.motion_ui.learn.is_none());
        assert!(!p.app.midi_input().capture(2, 21, 127));
        p.app.action(Action::PartEnable(1));
        p.app.action(Action::Part(1));
        assert!(p.app.midi_input().capture(2, 20, 0));
        p.app.poll_resonator_midi();
        assert_eq!(p.app.get("rings_structure"), 0.);
        let shared = p.app.shared.clone();
        p.app.operation("save_perf");
        p.app.write_shared(Default::default());
        p.app.selected_performance = 0;
        p.app.confirm("load_perf");
        assert_eq!(p.app.shared, shared);
        assert_eq!(
            p.app.patches[0].macros, legacy,
            "global repair cannot rewrite old patch metadata"
        );
        let mut perf = crate::device::storage::Performance::default();
        perf.document
            .put(crate::resonator::SHARED_KEY, shared.encode());
        let disk = crate::device::storage::Document::parse(
            &perf.document().render("performance"),
            "performance",
        )
        .unwrap();
        let restored = crate::resonator::Shared::recall(
            &serde_json::from_str(disk.text(crate::resonator::SHARED_KEY)).unwrap(),
            &legacy,
        )
        .unwrap();
        assert_eq!(restored, shared);
        for target in 0..25 {
            for cc in [0, 64, 127] {
                let mut edited = shared.clone();
                let value = crate::midi::scaled(target, cc);
                edited.set_value(target, value).unwrap();
                assert_eq!(edited.value(target), value);
            }
        }
        // Cancelling Learn does not consume new unmapped controllers.
        p.events(&[(28, 0), (7, 0), (14, 0)]);
        assert!(p.app.motion_ui.learn.is_none());
        assert!(!p.app.midi_input().capture(2, 21, 80));
        // The new global section initializes once from a legacy focused bank.
        let mut old = legacy;
        old.1.set("rings_enabled", 1.).unwrap();
        assert_eq!(
            crate::resonator::Shared::recall(&serde_json::Value::Null, &old)
                .unwrap()
                .sound,
            old.1
        );
    }
}
