//! Modules is one bar of stops: Chain, then every module the routing plays.
//! Turning the bar previews immediately and writes no sound; Select enters
//! the stop's controls; Escape returns to the bar, then to the Patch bar.
//! A module face opens its place in the chain from its Chain button.
//! Navigation only: Shared owns sound, routes and instance settings.
use super::patch_root::*;
use super::*;

pub(super) const TOP_PAGES: [usize; 11] = [
    MACROS,
    AUDIO_MATRIX,
    PLAY,
    TIMING,
    SHAPE,
    FX,
    VOICES,
    KEYS,
    MATRIX,
    LFO1,
    LFO1 + 1,
];
pub(super) const TOP_NAMES: [&str; 11] = [
    "Macros",
    "Modules",
    "Play",
    "Timing",
    "Shape",
    "FX",
    "Voices",
    "Keys",
    "Patch Mod",
    "LFO 1",
    "LFO 2",
];
/// The Patch bar's tab for a page: every Modules page is the Modules tab.
pub(super) fn top_page(page: usize) -> usize {
    if matches!(page, RESONATOR | FILTERS) {
        AUDIO_MATRIX
    } else {
        page
    }
}

/// One detail face, by stable identity. Added instances keep their node id.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Plug {
    /// Node 1 (the fixed-chain resonator) or 2 (the second instance).
    Resonate(u32),
    Drift,
    Scatter,
    Breathe,
    Bands,
    Grime,
    /// Node 6 (the fixed-chain FX 1) or an added instance's node.
    Fv1(u32),
    Space,
    Envelope,
}
impl Default for Plug {
    fn default() -> Self {
        Plug::Resonate(1)
    }
}
impl Plug {
    pub(super) fn name(self) -> String {
        match self {
            Plug::Resonate(n) => format!("Resonate {n}"),
            Plug::Drift => "Drift".into(),
            Plug::Scatter => "Scatter".into(),
            Plug::Breathe => "Breathe".into(),
            Plug::Bands => "Bands".into(),
            Plug::Grime => "Grime".into(),
            Plug::Fv1(n) => crate::audio_graph::fv1_name(n),
            Plug::Space => "Delay/Reverb".into(),
            Plug::Envelope => "Envelope".into(),
        }
    }
    /// The added instance whose own settings this face edits.
    pub(super) fn instance(self) -> Option<u32> {
        match self {
            Plug::Resonate(2) => Some(2),
            Plug::Fv1(n) if n >= 9 => Some(n),
            _ => None,
        }
    }
    /// The face of an audio station; Grains and Out have none.
    pub(super) fn of_node(node: u32) -> Option<Plug> {
        Some(match node {
            1 | 2 => Plug::Resonate(node),
            3 => Plug::Breathe,
            4 => Plug::Bands,
            5 => Plug::Grime,
            6 => Plug::Fv1(6),
            7 | 8 => Plug::Space,
            n if n >= 9 && n != super::audio_canvas::OUTPUT => Plug::Fv1(n),
            _ => return None,
        })
    }
    /// The audio stations this face stands for; modulation has none.
    pub(super) fn nodes(self) -> Vec<u32> {
        match self {
            Plug::Resonate(n) | Plug::Fv1(n) => vec![n],
            Plug::Breathe => vec![3],
            Plug::Bands => vec![4],
            Plug::Grime => vec![5],
            Plug::Space => vec![7, 8],
            Plug::Drift | Plug::Scatter | Plug::Envelope => vec![],
        }
    }
}
/// Where a remembered control selection belongs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Place {
    Chain,
    Face(Plug),
}
/// Modules navigation state; persisted with each return visit.
#[derive(Clone, Default, Debug, PartialEq)]
pub(super) struct ModulesNav {
    /// The bar's stop: Chain (`None`) or a module. While a module's place in
    /// the chain is open on the routing page, the bar stays on its stop.
    pub stop: Option<Plug>,
    /// The last control selected on Chain and each face, with its position
    /// for the nearest remaining control after a deletion.
    pub bodies: Vec<(Place, Item, usize)>,
    /// The Routing station or Modulation entry that opened the face on
    /// screen; Escape from its controls returns there.
    pub from_station: Option<Item>,
    /// The face and output a modulation source was armed from: cancelling
    /// on the bar returns there.
    pub armed_from: Option<(Plug, Item)>,
}

impl App {
    fn fv1_ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self
            .shared
            .graph
            .as_ref()
            .map(|g| g.numberz.iter().map(|n| n.id).collect())
            .unwrap_or_default();
        ids.sort();
        ids
    }
    /// The module stops after Chain: the modules the routing plays, in
    /// reading order, and the face on screen. Grows with added instances.
    pub(super) fn plugins(&self) -> Vec<Plug> {
        let mut out = vec![
            Plug::Resonate(1),
            Plug::Drift,
            Plug::Scatter,
            Plug::Breathe,
            Plug::Bands,
            Plug::Grime,
            Plug::Fv1(6),
        ];
        out.extend(self.fv1_ids().into_iter().map(Plug::Fv1));
        out.extend([Plug::Space, Plug::Resonate(2), Plug::Envelope]);
        let shown = self.bar_stop();
        out.retain(|q| self.plug_routed(*q) || shown == Some(*q));
        out
    }
    /// Whether the routing plays this module: on a path from the granular
    /// output to the main output, or in Linear's fixed chain. Drift, Scatter
    /// and Envelope modulate and always count.
    pub(super) fn plug_routed(&self, plug: Plug) -> bool {
        let nodes = plug.nodes();
        if nodes.is_empty() {
            return true;
        }
        self.node_routed(&nodes)
    }
    /// An audio station is on and the routing plays it.
    pub(super) fn node_plays(&self, node: u32) -> bool {
        let s = &self.shared;
        let g = s.graph.as_ref();
        let on = match node {
            1 => s.sound.get("rings_enabled"),
            2 => g.and_then(|g| g.second.get("rings_enabled")),
            n if n >= 9 => g
                .and_then(|g| g.numberz.iter().find(|x| x.id == n))
                .and_then(|x| x.bank.get("post_numberz_enabled")),
            n => s.post.get(match n {
                3 => "post_streams_enabled",
                4 => "post_bands_enabled",
                5 => "post_drive_enabled",
                6 => "post_numberz_enabled",
                7 => "post_delay_enabled",
                _ => "post_reverb_enabled",
            }),
        };
        on.unwrap_or(0.) > 0. && self.node_routed(&[node])
    }
    pub(super) fn node_routed(&self, nodes: &[u32]) -> bool {
        match self.shared.graph.as_ref().filter(|g| g.enabled) {
            None => nodes.iter().any(|n| (1..=8).contains(n) && *n != 2),
            Some(g) => {
                let routed = routed_nodes(g);
                nodes.iter().any(|n| routed.contains(n))
            }
        }
    }
    /// The bar's stops: Chain and the modules.
    pub(super) fn module_header(&self) -> Vec<Item> {
        std::iter::once(Item::ChainTab)
            .chain(self.plugins().into_iter().map(Item::PluginTab))
            .collect()
    }
    pub(super) fn bar_item(item: Item) -> bool {
        matches!(item, Item::ModuleMenu | Item::ChainTab | Item::PluginTab(_))
    }
    /// The current page's controls, after the bar.
    pub(super) fn module_body(&self) -> Vec<Item> {
        let items = self.page_items(self.patch_ui.page);
        let header = if self.patch_ui.module_nav {
            self.module_header().len()
        } else {
            0
        };
        items[header.min(items.len())..].to_vec()
    }
    /// The detail face on screen, by identity.
    pub(super) fn current_plug(&self) -> Option<Plug> {
        let instance = self.audio_ui.instance;
        match self.patch_ui.page {
            RESONATOR => match self.motion_ui.view {
                0 => Some(Plug::Resonate(if instance == Some(2) { 2 } else { 1 })),
                1 => Some(Plug::Drift),
                2 => Some(Plug::Scatter),
                5 => Some(Plug::Envelope),
                _ => None,
            },
            FILTERS => match self.fx_ui.view {
                1 => Some(Plug::Breathe),
                2 => Some(Plug::Bands),
                3 => Some(Plug::Grime),
                4 => Some(Plug::Space),
                5 => Some(Plug::Fv1(instance.filter(|n| *n >= 9).unwrap_or(6))),
                _ => None,
            },
            _ => None,
        }
    }
    /// The bar's current stop: the face on screen, the module whose place in
    /// the chain is open, or Chain (`None`).
    pub(super) fn bar_stop(&self) -> Option<Plug> {
        self.current_plug().or_else(|| {
            if self.patch_ui.page == AUDIO_MATRIX {
                self.patch_ui.modules.stop
            } else {
                None
            }
        })
    }
    /// Chain is on screen (not a module's place in it).
    pub(super) fn on_chain(&self) -> bool {
        self.patch_ui.page == AUDIO_MATRIX
            && self.audio_ui.instance.is_none()
            && self.patch_ui.modules.stop.is_none()
    }
    /// A module's place in the chain, opened from its face's Chain button.
    pub(super) fn module_actions_open(&self) -> bool {
        self.patch_ui.module_nav
            && self.patch_ui.page == AUDIO_MATRIX
            && self.patch_ui.modules.stop.is_some()
            && self.audio_ui.module.is_some()
    }
    fn show_chain(&mut self) {
        self.patch_ui.page = AUDIO_MATRIX;
        self.patch_ui.modules.stop = None;
        self.patch_ui.entered = None;
        self.audio_ui.instance = None;
        self.audio_ui.module = None;
        self.audio_ui.incoming = None;
        self.audio_ui.pair = None;
        self.audio_ui.armed = None;
        self.audio_ui.channels = false;
        self.audio_ui.chain.existing = false;
    }
    /// Where the controls on screen belong.
    fn place(&self) -> Option<Place> {
        if let Some(plug) = self.current_plug() {
            Some(Place::Face(plug))
        } else if self.on_chain() && self.audio_ui.module.is_none() {
            Some(Place::Chain)
        } else {
            None
        }
    }
    /// Remember the focused control before focus moves to the bar. Writes
    /// nothing; the bar's own focus is never recorded.
    fn remember_body(&mut self) {
        if !self.patch_ui.module_nav {
            return;
        }
        let item = self.patch_active();
        let (Some(place), false) = (self.place(), Self::bar_item(item)) else {
            return;
        };
        let at = self.module_body().iter().position(|i| *i == item);
        if let Some(at) = at {
            let bodies = &mut self.patch_ui.modules.bodies;
            bodies.retain(|(p, ..)| *p != place);
            bodies.push((place, item, at));
        }
    }
    fn leave_for_bar(&mut self) {
        self.remember_body();
        self.patch_keep();
        self.audio_ui.add = None;
        self.audio_ui.chain.choices = None;
        self.audio_ui.chain.preview = None;
        self.audio_ui.chain.pan = None;
        self.page_return
            .retain(|v| matches!(v, Visit::Outside { .. }));
        self.patch_ui.module_nav = true;
        self.patch_ui.entered = None;
        self.patch_ui.shortcut = false;
        self.patch_ui.on_strip = false;
    }
    /// Preview Chain from the bar; focus stays on its stop.
    pub(super) fn preview_chain(&mut self) {
        self.leave_for_bar();
        self.patch_ui.modules.from_station = None;
        self.show_chain();
        self.set_page_focus(Item::ChainTab);
        self.navigation_dirty = true;
        self.device_context();
    }
    /// Enter the controls at the remembered selection: the same control by
    /// identity, else the nearest one left, else the first.
    fn focus_body(&mut self) {
        let body = self.module_body();
        let remembered = self.place().and_then(|place| {
            self.patch_ui
                .modules
                .bodies
                .iter()
                .find(|(p, ..)| *p == place)
                .map(|(_, item, at)| (*item, *at))
        });
        let item = match remembered {
            Some((item, _)) if body.contains(&item) => Some(item),
            Some((_, at)) => body.get(at.min(body.len().saturating_sub(1))).copied(),
            None => body.first().copied(),
        };
        if let Some(item) = item {
            self.set_page_focus(item);
        }
    }
    /// Open Chain and enter its controls.
    pub(super) fn enter_chain(&mut self) {
        self.preview_chain();
        self.focus_body();
    }
    pub(super) fn show_face(&mut self, plug: Plug) {
        self.audio_ui.instance = plug.instance();
        self.audio_ui.module = None;
        self.audio_ui.incoming = None;
        self.audio_ui.pair = None;
        self.audio_ui.armed = None;
        self.audio_ui.channels = false;
        if plug.instance().is_some() {
            // Macros do not reach added instances; CV and triggers do.
            self.motion_ui.armed = self.motion_ui.armed.filter(|s| *s < 8 || *s >= 12);
        }
        self.motion_ui.actions = None;
        self.patch_ui.entered = None;
        self.patch_ui.modules.stop = Some(plug);
        let (page, view) = match plug {
            Plug::Resonate(_) => (RESONATOR, 0),
            Plug::Drift => (RESONATOR, 1),
            Plug::Scatter => (RESONATOR, 2),
            Plug::Envelope => (RESONATOR, 5),
            Plug::Breathe => (FILTERS, 1),
            Plug::Bands => (FILTERS, 2),
            Plug::Grime => (FILTERS, 3),
            Plug::Space => (FILTERS, 4),
            Plug::Fv1(_) => (FILTERS, 5),
        };
        self.patch_ui.page = page;
        if page == RESONATOR {
            self.motion_ui.view = view;
            if matches!(view, 1 | 2) {
                self.motion_ui.bank = view - 1;
            }
        } else {
            self.fx_ui.view = view;
        }
    }
    /// Preview one module's face from the bar; nothing is written.
    pub(super) fn preview_plug(&mut self, plug: Plug) {
        self.leave_for_bar();
        self.patch_ui.modules.from_station = None;
        self.show_face(plug);
        self.set_page_focus(Item::PluginTab(plug));
        self.navigation_dirty = true;
        self.device_context();
    }
    pub(super) fn enter_plug(&mut self, plug: Plug) {
        if self.current_plug() != Some(plug) || !self.patch_ui.module_nav {
            self.preview_plug(plug);
        }
        self.focus_body();
        self.navigation_dirty = true;
        self.device_context();
    }
    /// A Chain station or Modulation entry: that module's stop, controls
    /// entered. Reverb's station enters the Reverb half of Delay/Reverb.
    pub(super) fn jump_to_station(&mut self, node: u32) {
        let Some(plug) = Plug::of_node(node) else {
            return;
        };
        let from = self.patch_active();
        self.chain_begin();
        self.enter_plug(plug);
        self.patch_ui.modules.from_station = Some(from);
        if node == 8 {
            let reverb = Item::Setting(self.setting_index("post_reverb_enabled"));
            if self.module_body().contains(&reverb) {
                self.set_page_focus(reverb);
            }
        }
    }
    /// The face's Chain button: this module's actions and connections on the
    /// routing page, with the bar kept on its stop. Escape returns here.
    pub(super) fn open_module_actions(&mut self, node: u32) {
        if self.face_from_actions() {
            // The face was opened from these actions; go back to them.
            self.audio_return();
            return;
        }
        let Some(plug) = self.current_plug() else {
            return;
        };
        self.patch_keep();
        self.chain_begin();
        self.remember_patch_visit();
        self.patch_ui.page = AUDIO_MATRIX;
        self.patch_ui.modules.stop = Some(plug);
        self.patch_ui.entered = None;
        self.audio_ui.instance = None;
        self.audio_ui.chain.existing = false;
        self.audio_ui.pair = None;
        self.audio_ui.armed = None;
        self.audio_ui.incoming = None;
        self.audio_ui.channels = false;
        self.audio_ui.module = Some(node);
        let items = self.audio_items();
        // Its first action after Controls, which only leads back.
        let first = items
            .iter()
            .copied()
            .find(|i| *i != Item::AudioDetail(4))
            .unwrap_or(items[0]);
        self.set_page_focus(first);
        self.navigation_dirty = true;
        self.device_context();
    }
    /// Back from a module's actions to its face, at its Chain button.
    pub(super) fn close_module_actions(&mut self) {
        self.audio_ui.module = None;
        self.audio_ui.pair = None;
        self.audio_ui.armed = None;
        self.audio_ui.incoming = None;
        self.audio_ui.channels = false;
        if matches!(self.page_return.last(), Some(Visit::Patch { .. })) {
            self.patch_previous();
        } else if let Some(plug) = self.patch_ui.modules.stop {
            self.enter_plug(plug);
        }
    }
    /// The module left the chain or a new one joined it: Chain shows the
    /// result, with `focus` selected.
    pub(super) fn actions_to_chain(&mut self, focus: Item) {
        self.page_return
            .retain(|v| matches!(v, Visit::Outside { .. }));
        self.patch_ui.modules.stop = None;
        self.audio_ui.instance = None;
        self.set_page_focus(focus);
    }
    /// This face was opened from a station's actions (Connect existing);
    /// Escape and its Chain button return there.
    pub(super) fn face_from_actions(&self) -> bool {
        self.current_plug().is_some()
            && matches!(
                self.page_return.last(),
                Some(Visit::Patch {
                    page: AUDIO_MATRIX,
                    ..
                })
            )
    }
    fn focus_bar(&mut self) {
        if self.module_actions_open() {
            if let Some(plug) = self.patch_ui.modules.stop {
                self.preview_plug(plug);
            }
            return;
        }
        self.remember_body();
        let item = match self.bar_stop() {
            Some(plug) => Item::PluginTab(plug),
            None => Item::ChainTab,
        };
        self.set_page_focus(item);
    }
    /// Restore the preceding top-level bar without changing any sound value.
    pub(super) fn open_patch_directory(&mut self) {
        let caller = self.patch_active();
        self.chain_leave();
        self.set_page_focus(caller);
        self.audio_ui.module = None;
        self.audio_ui.incoming = None;
        self.audio_keep();
        self.audio_ui.pair = None;
        self.audio_ui.armed = None;
        self.audio_ui.channels = false;
        let from_modules = self.patch_ui.module_nav;
        let stop = self
            .current_plug()
            .filter(|plug| self.plugins().contains(plug));
        if from_modules {
            self.remember_body();
        }
        self.audio_ui.instance = None;
        let remembered = (self.motion_ui.view, self.fx_ui.view, self.patch_active());
        self.open_patch_root();
        if from_modules {
            // The Patch bar keeps showing the stop being left, so Select
            // reopens Modules there.
            match stop {
                Some(plug) => self.show_face(plug),
                None => {
                    self.show_chain();
                    let first = self.audio_items()[0];
                    self.set_page_focus(first);
                }
            }
        } else {
            self.motion_ui.view = remembered.0;
            self.fx_ui.view = remembered.1;
            self.set_page_focus(remembered.2);
        }
        self.patch_ui.module_nav = false;
        self.patch_ui.on_strip = true;
        self.page_return
            .retain(|v| matches!(v, Visit::Outside { .. }));
        self.motion_ui.armed = None;
        self.motion_ui.held = None;
        self.motion_ui.actions = None;
        if self.motion_ui.learn.take().is_some() {
            self.midi_input().learn(None);
        }
        self.navigation_dirty = true;
        self.device_context();
    }
    /// Legacy module index of what is on screen (benchmark witnesses).
    pub(super) fn module_index(&self) -> usize {
        match self.current_plug() {
            Some(Plug::Resonate(_)) => 2,
            Some(Plug::Drift) => 3,
            Some(Plug::Scatter) => 4,
            Some(Plug::Breathe) => 5,
            Some(Plug::Bands) => 6,
            Some(Plug::Grime) => 7,
            Some(Plug::Fv1(_)) => 8,
            Some(Plug::Space) => 9,
            Some(Plug::Envelope) => 12,
            None => 11,
        }
    }
    /// Modules from the Patch bar opens on what it already shows: the module
    /// face on screen, else Routing. It starts what Revert can undo.
    pub(super) fn open_modules(&mut self) {
        self.chain_begin();
        match self
            .current_plug()
            .filter(|plug| self.plugins().contains(plug))
        {
            Some(plug) => self.preview_plug(plug),
            None => self.preview_chain(),
        }
    }
    /// Open a legacy module page and enter its controls: 0, 1 and 11 are
    /// Chain, 10 is Capture (now under Sample), the rest are faces.
    pub(super) fn open_module_page(&mut self, index: usize) {
        let plug = match index {
            0 | 1 | 11 => return self.enter_chain(),
            10 => {
                self.open_sample_root(false);
                self.sample_ui.page = super::sample_root::Page::Capture;
                return;
            }
            2 => Plug::Resonate(1),
            3 => Plug::Drift,
            4 => Plug::Scatter,
            5 => Plug::Breathe,
            6 => Plug::Bands,
            7 => Plug::Grime,
            8 => Plug::Fv1(6),
            9 => Plug::Space,
            12 => Plug::Envelope,
            _ => return,
        };
        self.enter_plug(plug);
    }
    pub(super) fn module_escape(&mut self) -> bool {
        if !self.patch_ui.module_nav {
            return false;
        }
        let on_bar = Self::bar_item(self.patch_active());
        // A station's Controls opened this face directly; return there.
        if !on_bar && self.face_from_actions() && self.audio_ui.instance.is_some() {
            return self.audio_return();
        }
        // A selected CV source crosses the bar to reach another face. Depth
        // edits have already cancelled in patch_escape. Escape on the bar
        // clears the source; an unfinished connection still cancels first.
        if !self.patch_ui.shortcut
            && self
                .motion_ui
                .armed
                .is_some_and(|s| crate::follower::continuous(s) || crate::follower::trigger(s))
            && self.motion_ui.actions.is_none()
            && self.motion_ui.learn.is_none()
            && !on_bar
        {
            self.focus_bar();
            return true;
        }
        // Cancelling an armed source on the bar returns to the output it was
        // armed from, on its own face.
        if on_bar && self.motion_ui.armed.is_some() && self.motion_ui.route_grab.is_none() {
            if let Some((plug, source)) = self.patch_ui.modules.armed_from.take() {
                self.motion_ui.armed = None;
                self.motion_ui.held = None;
                self.enter_plug(plug);
                if self.module_body().contains(&source) {
                    self.set_page_focus(source);
                }
                self.navigation_dirty = true;
                self.device_context();
                return true;
            }
        }
        if self.motion_escape() {
            return true;
        }
        // Back to the Routing station or Modulation entry that opened it.
        if !on_bar && self.current_plug().is_some() {
            if let Some(station) = self.patch_ui.modules.from_station {
                self.preview_chain();
                self.set_page_focus(station);
                self.navigation_dirty = true;
                self.device_context();
                return true;
            }
        }
        if self.patch_ui.shortcut {
            self.patch_previous();
        } else if on_bar {
            self.open_patch_directory();
        } else if matches!(self.page_return.last(), Some(Visit::Patch { .. })) {
            self.patch_previous();
        } else {
            self.focus_bar();
        }
        true
    }
    /// Whether a module is switched on, wherever it is routed.
    pub(super) fn plug_on(&self, plug: Plug) -> bool {
        match plug {
            Plug::Drift => self.get("motion_tides_enabled") > 0.,
            Plug::Scatter => self.get("motion_marbles_enabled") > 0.,
            Plug::Envelope => self.shared.motion.envelope.enabled,
            _ => plug.nodes().iter().any(|n| self.route_on(*n)),
        }
    }
    /// Shift+Select on a bar stop, a Routing station or a Modulation entry
    /// switches that module on or off without entering it, so a turn and a
    /// press reach each one. Delay/Reverb's stop switches both halves; their
    /// stations switch one each.
    pub(super) fn quick_toggle(&mut self) -> bool {
        if !self.patch_ui.module_nav || self.patch_ui.on_strip {
            return false;
        }
        let item = self.patch_active();
        let (plug, nodes) = match item {
            Item::PluginTab(plug) | Item::ChainModulation(plug) => (plug, plug.nodes()),
            Item::AudioNode(id) => match Plug::of_node(id) {
                Some(plug) => (plug, vec![id]),
                None => return false,
            },
            _ => return false,
        };
        let name = match item {
            Item::AudioNode(id) => self.route_name(id),
            _ => plug.name(),
        };
        self.toggle_module(plug, &nodes, &name);
        self.navigation_dirty = true;
        self.device_context();
        true
    }
    /// Switch a module (or the given stations of it) on or off, with a
    /// notice. Main's footer and the Modules shortcuts share it.
    pub(super) fn toggle_module(&mut self, plug: Plug, nodes: &[u32], name: &str) {
        let on = if nodes.is_empty() {
            self.plug_on(plug)
        } else {
            nodes.iter().any(|n| self.route_on(*n))
        };
        let value = if on { 0. } else { 1. };
        if nodes.is_empty() {
            let id = match plug {
                Plug::Drift => "motion_tides_enabled",
                Plug::Scatter => "motion_marbles_enabled",
                _ => "envelope_enabled",
            };
            let i = self.setting_index(id);
            self.set(i, value);
        } else {
            for node in nodes {
                self.set_station_on(*node, value);
            }
        }
        self.notify(&format!("{name} {}", if on { "off" } else { "on" }));
    }
    /// A station's own switch. Resonate 2 and added FX write their own
    /// instance, from any screen.
    fn set_station_on(&mut self, node: u32, value: f32) {
        if node == 2 || node >= 9 {
            let id = if node == 2 {
                "rings_enabled"
            } else {
                "post_numberz_enabled"
            };
            let mut s = self.shared.clone();
            let Some(g) = s.graph.as_mut() else {
                return;
            };
            let result = if node == 2 {
                g.second.set(id, value)
            } else {
                match g.numberz.iter_mut().find(|n| n.id == node) {
                    Some(n) => n.bank.set(id, value),
                    None => return,
                }
            };
            match result {
                Ok(()) => self.write_shared(s),
                Err(e) => self.notify(&e),
            }
            return;
        }
        let id = match node {
            1 | 2 => "rings_enabled",
            3 => "post_streams_enabled",
            4 => "post_bands_enabled",
            5 => "post_drive_enabled",
            7 => "post_delay_enabled",
            8 => "post_reverb_enabled",
            _ => "post_numberz_enabled",
        };
        // A primary station: never through an instance face's context.
        let saved = self.audio_ui.instance.take();
        let i = self.setting_index(id);
        self.set(i, value);
        self.audio_ui.instance = saved;
    }
    /// The face's Chain button stop, after its On switch: one per station.
    /// Delay/Reverb lists one in each half itself.
    pub(super) fn chain_button_items(plug: Plug) -> Vec<Item> {
        match plug {
            Plug::Space => vec![],
            _ => plug.nodes().into_iter().map(Item::ChainButton).collect(),
        }
    }
    /// Each Chain button on the face on screen: in the title row beside the
    /// On switch, or in each half's header on Delay/Reverb.
    pub(super) fn draw_chain_buttons(&mut self, p: &mut Painter) {
        // Main's Patch cycle shows faces for the faders only.
        if !self.in_patch_root() {
            return;
        }
        let Some(plug) = self.current_plug() else {
            return;
        };
        let rects: Vec<(u32, Rect)> = match plug {
            Plug::Space => vec![(7, Rect(296, 101, 96, 26)), (8, Rect(688, 101, 96, 26))],
            _ => {
                // Resonate's title row also holds Bypass; keep clear of it in
                // every skin's lettering.
                let x = match plug {
                    Plug::Resonate(n) => {
                        let title = if n == 2 { "Resonate 2" } else { "Resonate" };
                        let on = 50 + p.width_in(Face::Bold, title, 20).ceil() as i32 + 22;
                        let bypass = [Face::Regular, Face::Bold]
                            .map(|face| p.width_in(face, "Bypass", 16))
                            .into_iter()
                            .fold(0f32, f32::max)
                            .ceil() as i32;
                        (on + 60 - 4 + bypass + 20 + 8).max(300)
                    }
                    _ => 300,
                };
                plug.nodes()
                    .into_iter()
                    .map(|n| (n, Rect(x, 57, 96, 28)))
                    .collect()
            }
        };
        for (node, r) in rects {
            let item = Item::ChainButton(node);
            let focused = !self.patch_ui.on_strip && self.patch_active() == item;
            super::components::action_button(p, r, "Routing ›", focused);
            if focused {
                super::rack::brackets(p, r, VALUE_FOCUS);
            }
            self.rack_hit(r, item);
        }
    }
    pub(super) fn draw_module_bar(&mut self, p: &mut Painter) {
        let active = (!self.patch_ui.on_strip).then(|| self.patch_active());
        let start = super::components::header_root(p, "Modules", false);
        self.rack_hit(Rect(0, 0, start - 12, 44), Item::ModuleMenu);
        let plugs = self.plugins();
        let mut stops: Vec<(Item, String)> = vec![(Item::ChainTab, "Routing".into())];
        stops.extend(plugs.iter().map(|q| (Item::PluginTab(*q), q.name())));
        let current = match self.bar_stop() {
            Some(plug) => Item::PluginTab(plug),
            None => Item::ChainTab,
        };
        let at = stops.iter().position(|s| s.0 == current).unwrap_or(0);
        let size = super::components::TAB_SIZE;
        let gap = 18;
        let widths: Vec<i32> = stops
            .iter()
            .map(|(_, name)| p.width_in(Face::Condensed, name, size).ceil() as i32 + gap)
            .collect();
        let room = 772 - start;
        let mut first = 0;
        while widths[first..=at].iter().sum::<i32>() > room {
            first += 1;
        }
        if first > 0 {
            p.text_in(Face::Condensed, start - 14, 12, size, "<", INK3);
        }
        let mut x = start;
        for index in first..stops.len() {
            if x + widths[index] - gap > 778 {
                p.text_in(Face::Condensed, 784, 12, size, ">", INK3);
                break;
            }
            let width = widths[index] - gap;
            let (item, name) = &stops[index];
            super::components::header_tab(
                p,
                x,
                size,
                name,
                width,
                if index == at {
                    super::components::TabState::Current
                } else if matches!(item, Item::PluginTab(plug) if !self.plug_on(*plug)) {
                    super::components::TabState::Off
                } else {
                    super::components::TabState::Other
                },
                active == Some(*item),
            );
            self.rack_hit(Rect(x - 4, 0, width + 8, 44), *item);
            x += widths[index];
        }
        p.rect(Rect(0, 44, 800, 1), RULE);
    }
}

#[cfg(test)]
pub(super) mod tests {
    //! Expected journeys are written out here from the accepted design, not
    //! derived from App::page_items.
    use super::super::panel_tests::Panel;
    use super::*;
    const TURN_UP: (u8, u8) = (5, 1);
    const TURN_DOWN: (u8, u8) = (5, 255);
    const PRESS: (u8, u8) = (7, 0);
    const ESC: (u8, u8) = (14, 0);
    const PATCH: (u8, u8) = (13, 0);

    /// Turn the encoder until `item` is focused, one detent at a time.
    pub(in crate::app) fn focus(p: &mut Panel, item: Item) {
        super::super::routing_views::tests::prepare_focus(p, item);
        for _ in 0..200 {
            if p.app.patch_active() == item {
                return;
            }
            let items = p.app.page_items(p.app.patch_ui.page);
            let from = items.iter().position(|i| *i == p.app.patch_active());
            let to = items.iter().position(|i| *i == item);
            let (Some(from), Some(to)) = (from, to) else {
                panic!("{item:?} not reachable from {:?}", p.app.patch_active());
            };
            p.events(&[if to > from { TURN_UP } else { TURN_DOWN }]);
        }
        panic!("{item:?} not reached");
    }
    const SHIFT_SELECT: (u8, u8) = (28, 0);
    #[test]
    fn shift_select_switches_modules_from_the_bar_stations_and_modulation_line() {
        let mut p = modules();
        route(&mut p, true);
        let on = |p: &Panel, id: &str| p.app.get(id) > 0.;
        // A bar stop switches its module without entering it.
        focus(&mut p, Item::PluginTab(Plug::Breathe));
        assert!(!on(&p, "post_streams_enabled"));
        p.events(&[SHIFT_SELECT]);
        assert!(on(&p, "post_streams_enabled"));
        assert_eq!(
            p.app.patch_active(),
            Item::PluginTab(Plug::Breathe),
            "stays on the bar"
        );
        assert!(p.app.toast.contains("Breathe on"));
        p.events(&[SHIFT_SELECT]);
        assert!(!on(&p, "post_streams_enabled"));
        // Delay/Reverb's stop switches both halves.
        focus(&mut p, Item::PluginTab(Plug::Space));
        p.events(&[SHIFT_SELECT]);
        assert!(on(&p, "post_delay_enabled") && on(&p, "post_reverb_enabled"));
        p.events(&[SHIFT_SELECT]);
        assert!(!on(&p, "post_delay_enabled") && !on(&p, "post_reverb_enabled"));
        // Resonate 2 switches its own instance, never Resonate 1.
        let first = on(&p, "rings_enabled");
        let second = p.app.route_on(2);
        focus(&mut p, Item::PluginTab(Plug::Resonate(2)));
        p.events(&[SHIFT_SELECT]);
        assert_eq!(p.app.route_on(2), !second);
        focus(&mut p, Item::ChainTab);
        assert_eq!(on(&p, "rings_enabled"), first, "Resonate 1 untouched");
        // A Routing station switches one half; a Modulation entry its source.
        p.events(&[PRESS]);
        focus(&mut p, Item::AudioNode(8));
        p.events(&[SHIFT_SELECT]);
        assert!(on(&p, "post_reverb_enabled") && !on(&p, "post_delay_enabled"));
        assert_eq!(p.app.patch_active(), Item::AudioNode(8));
        focus(&mut p, Item::ChainModulation(Plug::Scatter));
        let scatter = on(&p, "motion_marbles_enabled");
        p.events(&[SHIFT_SELECT]);
        assert_eq!(on(&p, "motion_marbles_enabled"), !scatter);
    }
    /// Escape to the bar (never past it).
    pub(in crate::app) fn to_bar(p: &mut Panel) {
        for _ in 0..6 {
            if App::bar_item(p.app.patch_active()) {
                return;
            }
            p.events(&[ESC]);
        }
        panic!("bar not reached: {:?}", p.app.patch_active());
    }
    /// Open Modules from Main through the parent bar: the bar at Chain.
    pub(in crate::app) fn modules() -> Panel {
        let mut p = Panel::new();
        p.events(&[PATCH, TURN_UP, PRESS]);
        assert!(p.app.patch_ui.module_nav);
        assert_eq!(p.app.patch_active(), Item::ChainTab);
        p
    }
    /// Route Resonate 2 and every added FX in parallel with the default
    /// chain, so the bar lists every module.
    pub(in crate::app) fn route_everything(p: &mut Panel) {
        route(p, true);
    }
    /// Route every added FX, and Resonate 2 if asked.
    pub(in crate::app) fn route(p: &mut Panel, second: bool) {
        let mut shared = p.app.shared.clone();
        let g = shared.graph.get_or_insert_with(Default::default);
        g.enabled = true;
        let ids: Vec<u32> = second
            .then_some(2)
            .into_iter()
            .chain(g.numberz.iter().map(|n| n.id))
            .collect();
        for id in ids {
            for (s, d) in [(0, id), (id, 8)] {
                if g.pair_routes(s, d).is_empty() {
                    g.replace_pair(s, d, &[(0, 0, 1.), (1, 1, 1.)]);
                }
            }
        }
        p.app.write_shared(shared);
    }
    /// Reach a former module page through the bar and enter its controls:
    /// 0, 1 and 11 are Chain; the rest are module stops.
    pub(in crate::app) fn open(p: &mut Panel, index: usize) {
        to_bar(p);
        let stop = match index {
            0 | 1 | 10 | 11 => Item::ChainTab,
            2 => Item::PluginTab(Plug::Resonate(1)),
            3 => Item::PluginTab(Plug::Drift),
            4 => Item::PluginTab(Plug::Scatter),
            5 => Item::PluginTab(Plug::Breathe),
            6 => Item::PluginTab(Plug::Bands),
            7 => Item::PluginTab(Plug::Grime),
            8 => Item::PluginTab(Plug::Fv1(6)),
            9 => Item::PluginTab(Plug::Space),
            _ => Item::PluginTab(Plug::Envelope),
        };
        focus(p, stop);
        p.events(&[PRESS]);
    }
    fn add_instances(p: &mut Panel, n: usize) -> Vec<u32> {
        to_bar(p);
        focus(p, Item::ChainTab);
        p.events(&[PRESS]);
        let mut ids = vec![];
        for _ in 0..n {
            focus(p, Item::AudioAdd);
            super::super::audio_add::tests::place_unconnected(p);
            let Item::AudioShelf(id) = p.app.patch_active() else {
                panic!("new instance is focused on the shelf");
            };
            ids.push(id);
        }
        p.events(&[ESC]);
        route(p, false);
        to_bar(p);
        ids
    }
    /// Everything that sounds; leaving Modules may name a changed chain.
    fn sound(
        s: &crate::resonator::Shared,
    ) -> (
        crate::resonator::Sound,
        crate::post_fx::Bank,
        Option<crate::audio_graph::Graph>,
        crate::motion::Bank,
    ) {
        (s.sound, s.post.clone(), s.graph.clone(), s.motion.clone())
    }
    fn factory(p: &mut Panel, id: &str) {
        let shared = p.app.shared.clone();
        let entry = crate::effect_chain::factories(&shared)
            .into_iter()
            .find(|e| e.id == id)
            .unwrap();
        let shared = entry.apply(&shared).unwrap();
        p.app.write_shared(shared);
    }

    #[test]
    fn the_bar_lists_chain_then_only_the_modules_the_routing_plays() {
        let mut p = modules();
        factory(&mut p, "factory-dual-resonators");
        assert_eq!(
            p.app.plugins(),
            vec![
                Plug::Resonate(1),
                Plug::Drift,
                Plug::Scatter,
                Plug::Space,
                Plug::Resonate(2),
                Plug::Envelope
            ]
        );
        assert_eq!(
            p.app.module_header()[0],
            Item::ChainTab,
            "Chain comes first"
        );
        factory(&mut p, "factory-linear");
        assert!(!p.app.plugins().contains(&Plug::Resonate(2)));
        assert!(p.app.plugins().contains(&Plug::Grime));
        assert_eq!(p.app.module_header().len(), 1 + p.app.plugins().len());
    }

    #[test]
    fn modules_opens_on_the_bar_at_chain_and_turning_previews_each_face_without_writes() {
        let mut p = modules();
        route_everything(&mut p);
        let added = add_instances(&mut p, 1);
        assert_eq!(added, vec![9]);
        focus(&mut p, Item::ChainTab);
        assert!(p.app.on_chain(), "Chain shows the routing");
        assert_eq!(p.app.patch_ui.page, AUDIO_MATRIX);
        let before = p.app.shared.clone();
        let names = [
            "Resonate 1",
            "Drift",
            "Scatter",
            "Breathe",
            "Bands",
            "Grime",
            "FX 1",
            "FX 2",
            "Delay/Reverb",
            "Resonate 2",
            "Envelope",
        ];
        for name in names {
            p.events(&[TURN_UP]);
            let Item::PluginTab(plug) = p.app.patch_active() else {
                panic!("focus stays on the bar");
            };
            assert_eq!(plug.name(), name);
            assert_eq!(p.app.current_plug(), Some(plug), "{name} face previews");
            assert_eq!(
                p.app.audio_ui.instance,
                plug.instance(),
                "{name} edits its own owner"
            );
            assert!(p.app.live.is_none());
            assert_eq!(p.app.shared, before, "previewing {name} writes nothing");
        }
        p.events(&[TURN_UP]);
        assert_eq!(
            p.app.patch_active(),
            Item::PluginTab(Plug::Envelope),
            "the bar stops"
        );
        // Back to Chain previews the routing again.
        focus(&mut p, Item::ChainTab);
        assert!(p.app.on_chain());
        // Escape on the bar restores the Patch bar on Modules.
        p.events(&[ESC]);
        assert!(!p.app.patch_ui.module_nav);
        assert!(p.app.patch_ui.on_strip);
        assert_eq!(top_page(p.app.patch_ui.page), AUDIO_MATRIX);
        p.events(&[PRESS]);
        assert_eq!(
            p.app.patch_active(),
            Item::ChainTab,
            "Modules opens at Chain"
        );
        assert_eq!(sound(&p.app.shared), sound(&before));
    }

    #[test]
    fn one_press_from_a_module_stop_enters_controls_and_escape_returns_to_it() {
        let mut p = modules();
        route_everything(&mut p);
        assert_eq!(add_instances(&mut p, 1), vec![9]);
        let before = p.app.shared.clone();
        // Resonate 1: one press from its stop.
        focus(&mut p, Item::PluginTab(Plug::Resonate(1)));
        p.events(&[PRESS]);
        assert_eq!(
            p.app.patch_active(),
            Item::Setting(p.app.setting_index("rings_enabled")),
            "the first control"
        );
        let brightness = Item::Setting(p.app.setting_index("rings_brightness"));
        focus(&mut p, brightness);
        p.events(&[ESC]);
        assert_eq!(p.app.patch_active(), Item::PluginTab(Plug::Resonate(1)));
        // Another stop and back: the control is remembered.
        p.events(&[TURN_UP, TURN_DOWN, PRESS]);
        assert_eq!(p.app.patch_active(), brightness);
        assert_eq!(p.app.shared, before, "browsing writes nothing");
        // Enter FX 2, edit, cancel, return to its stop, preview the next.
        to_bar(&mut p);
        focus(&mut p, Item::PluginTab(Plug::Fv1(9)));
        p.events(&[PRESS]);
        let wet = crate::numberz::CONTROLS[0];
        let wet_item = Item::Setting(p.app.setting_index(wet));
        focus(&mut p, wet_item);
        let value = p.app.get(wet);
        p.events(&[PRESS, TURN_UP, TURN_UP]);
        let bank = |p: &Panel| {
            p.app.shared.graph.as_ref().unwrap().numberz[0]
                .bank
                .get(wet)
        };
        assert_eq!(bank(&p), Some(value + 2.), "the edit reaches FX 2");
        assert_eq!(p.app.shared.post, before.post, "FX 1 is untouched");
        p.events(&[ESC]);
        assert_eq!(p.app.shared, before, "Escape cancels the edit first");
        assert_eq!(p.app.patch_active(), wet_item);
        p.events(&[ESC]);
        assert_eq!(p.app.patch_active(), Item::PluginTab(Plug::Fv1(9)));
        p.events(&[TURN_UP]);
        assert_eq!(p.app.current_plug(), Some(Plug::Space));
        p.events(&[ESC]);
        assert!(
            !p.app.patch_ui.module_nav,
            "Escape on the bar: the Patch bar"
        );
        assert_eq!(sound(&p.app.shared), sound(&before));
    }

    #[test]
    fn chain_stations_and_modulation_open_the_module_stop_with_controls_entered() {
        let mut p = modules();
        p.events(&[PRESS]);
        assert_eq!(
            p.app.patch_active(),
            Item::Chain(0),
            "Chain's first control"
        );
        let before = p.app.shared.clone();
        for (node, plug, control) in [
            (1, Plug::Resonate(1), "rings_enabled"),
            (3, Plug::Breathe, "post_streams_enabled"),
            (6, Plug::Fv1(6), "post_numberz_enabled"),
            (8, Plug::Space, "post_reverb_enabled"),
        ] {
            to_bar(&mut p);
            focus(&mut p, Item::ChainTab);
            p.events(&[PRESS]);
            focus(&mut p, Item::AudioNode(node));
            p.events(&[PRESS]);
            assert_eq!(p.app.current_plug(), Some(plug), "station {node}");
            assert_eq!(p.app.bar_stop(), Some(plug), "the bar is on its stop");
            assert_eq!(
                p.app.patch_active(),
                Item::Setting(p.app.setting_index(control)),
                "station {node} enters its controls"
            );
            // Escape goes back to the station that opened it.
            p.events(&[ESC]);
            assert_eq!(p.app.patch_active(), Item::AudioNode(node));
            assert!(p.app.on_chain());
        }
        for (plug, control) in [
            (Plug::Drift, "motion_tides_enabled"),
            (Plug::Scatter, "motion_marbles_enabled"),
            (Plug::Envelope, "envelope_enabled"),
        ] {
            to_bar(&mut p);
            focus(&mut p, Item::ChainTab);
            p.events(&[PRESS]);
            focus(&mut p, Item::ChainModulation(plug));
            p.events(&[PRESS]);
            assert_eq!(p.app.current_plug(), Some(plug));
            assert!(
                p.app.module_body()[0] == p.app.patch_active()
                    || p.app.patch_active() == Item::Setting(p.app.setting_index(control)),
                "{plug:?} enters its controls"
            );
            p.events(&[ESC]);
            assert_eq!(p.app.patch_active(), Item::ChainModulation(plug));
        }
        assert_eq!(p.app.shared, before, "opening stops writes nothing");
        // Grains and Out keep their actions in place.
        to_bar(&mut p);
        focus(&mut p, Item::ChainTab);
        p.events(&[PRESS]);
        focus(&mut p, Item::AudioNode(0));
        p.events(&[PRESS]);
        assert!(p.app.on_chain());
        assert_eq!(p.app.audio_ui.module, Some(0));
    }

    #[test]
    fn a_faces_chain_button_opens_its_actions_and_returns_to_the_face() {
        let mut p = modules();
        focus(&mut p, Item::PluginTab(Plug::Breathe));
        p.events(&[PRESS]);
        // On, then Chain: one turn from the first control.
        p.events(&[TURN_UP]);
        assert_eq!(p.app.patch_active(), Item::ChainButton(3));
        p.events(&[PRESS]);
        assert!(p.app.module_actions_open());
        assert_eq!(
            p.app.bar_stop(),
            Some(Plug::Breathe),
            "the bar stays on Breathe"
        );
        assert_eq!(
            p.app.patch_active(),
            Item::AudioDetail(6),
            "Add after first"
        );
        let items = p.app.audio_items();
        for item in [
            Item::AudioDetail(4),
            Item::AudioDetail(6),
            Item::AudioDetail(7),
            Item::AudioDetail(8),
            Item::AudioDetail(5),
            Item::AudioOut(3, false),
        ] {
            assert!(items.contains(&item), "{item:?}");
        }
        assert!(items.iter().any(|i| matches!(i, Item::AudioConn(_, 3))));
        p.events(&[ESC]);
        assert_eq!(p.app.current_plug(), Some(Plug::Breathe));
        assert_eq!(
            p.app.patch_active(),
            Item::ChainButton(3),
            "back at its button"
        );
        // Controls also leads back.
        p.events(&[PRESS]);
        focus(&mut p, Item::AudioDetail(4));
        p.events(&[PRESS]);
        assert_eq!(p.app.patch_active(), Item::ChainButton(3));
        // A connection level from the face: From Resonate 1 to 60%.
        p.events(&[PRESS]);
        focus(&mut p, Item::AudioConn(1, 3));
        p.events(&[PRESS, (5, 216), PRESS]);
        let level =
            crate::audio_graph::pair_level(&p.app.shared.graph.as_ref().unwrap().pair_routes(1, 3));
        assert!((level - 0.6).abs() < 1e-4, "{level}");
        // Delay/Reverb has a button for each half.
        to_bar(&mut p);
        p.events(&[ESC]);
        p.events(&[PRESS]);
        focus(&mut p, Item::PluginTab(Plug::Space));
        p.events(&[PRESS]);
        let body = p.app.module_body();
        assert!(body.contains(&Item::ChainButton(7)) && body.contains(&Item::ChainButton(8)));
        // Drift modulates: no Chain button.
        to_bar(&mut p);
        focus(&mut p, Item::PluginTab(Plug::Drift));
        p.events(&[PRESS]);
        assert!(!p
            .app
            .module_body()
            .iter()
            .any(|i| matches!(i, Item::ChainButton(_))));
    }

    #[test]
    fn taking_a_module_out_from_its_face_shows_the_chain_without_its_stop() {
        let mut p = modules();
        focus(&mut p, Item::PluginTab(Plug::Bands));
        p.events(&[PRESS, TURN_UP, PRESS]);
        assert_eq!(p.app.audio_ui.module, Some(4));
        focus(&mut p, Item::AudioDetail(8));
        p.events(&[PRESS]);
        assert!(p.app.on_chain(), "Chain shows the result");
        assert!(
            !p.app.plugins().contains(&Plug::Bands),
            "Bands' stop is gone"
        );
        assert_eq!(p.app.bar_stop(), None);
        assert!(p
            .app
            .page_return
            .iter()
            .all(|v| matches!(v, Visit::Outside { .. })));
        let g = p.app.shared.graph.as_ref().unwrap();
        assert!(g.enabled);
        assert!(!g.pair_routes(3, 5).is_empty(), "Breathe joins Grime");
        p.events(&[ESC]);
        assert_eq!(p.app.patch_active(), Item::ChainTab);
    }

    #[test]
    fn connect_existing_faces_return_to_their_caller_and_deletion_keeps_identities() {
        let mut p = modules();
        assert_eq!(add_instances(&mut p, 2), vec![9, 10]);
        // A disconnected Resonate 2 from Connect existing returns there.
        focus(&mut p, Item::ChainTab);
        p.events(&[PRESS]);
        focus(&mut p, Item::Chain(5));
        p.events(&[PRESS]);
        focus(&mut p, Item::AudioShelf(2));
        p.events(&[PRESS, PRESS]);
        assert_eq!(p.app.current_plug(), Some(Plug::Resonate(2)));
        p.events(&[ESC]);
        assert_eq!(p.app.patch_active(), Item::AudioDetail(4));
        p.events(&[ESC]);
        assert_eq!(p.app.patch_active(), Item::AudioShelf(2));
        // Deleting FX 2 keeps FX 3 and its name.
        p.events(&[ESC]);
        focus(&mut p, Item::AudioNode(9));
        p.events(&[PRESS]);
        assert_eq!(p.app.current_plug(), Some(Plug::Fv1(9)));
        focus(&mut p, Item::ChainButton(9));
        p.events(&[PRESS]);
        focus(&mut p, Item::AudioRemove(9));
        // Opens the confirmation on Cancel; turn to Remove, press.
        p.events(&[PRESS, (5, 1), PRESS]);
        assert!(p.app.on_chain());
        let names: Vec<_> = p.app.plugins().into_iter().map(Plug::name).collect();
        assert!(names.contains(&"FX 3".to_string()));
        assert!(!names.contains(&"FX 2".to_string()));
    }

    #[test]
    fn armed_source_reaches_an_added_fv1_through_the_bar() {
        let mut p = modules();
        route_everything(&mut p);
        assert_eq!(add_instances(&mut p, 1), vec![9]);
        focus(&mut p, Item::PluginTab(Plug::Drift));
        p.events(&[PRESS]);
        focus(&mut p, Item::MotionSource(0));
        p.events(&[PRESS]);
        assert_eq!(p.app.motion_ui.armed, Some(0));
        assert_eq!(
            p.app.current_plug(),
            Some(Plug::Resonate(1)),
            "the source jumps to Resonate 1's destinations"
        );
        assert_eq!(p.app.bar_stop(), Some(Plug::Resonate(1)));
        p.events(&[ESC]);
        assert_eq!(p.app.patch_active(), Item::PluginTab(Plug::Resonate(1)));
        assert_eq!(p.app.motion_ui.armed, Some(0), "Escape keeps the source");
        // FX 2's face accepts it; Escape cancels the depth edit.
        let wet = crate::numberz::CONTROLS[0];
        let index = p.app.setting_index(wet);
        let target = crate::motion::target_index(wet).unwrap();
        let base = p.app.shared.graph.as_ref().unwrap().numberz[0].bank.clone();
        focus(&mut p, Item::PluginTab(Plug::Fv1(9)));
        p.events(&[PRESS]);
        assert_eq!(p.app.motion_ui.armed, Some(0));
        focus(&mut p, Item::Setting(index));
        p.events(&[PRESS, (5, 3), PRESS]);
        let depth = |p: &Panel| p.app.shared.motion.instance_depth(9, target, 0);
        assert_eq!(depth(&p), 3.);
        p.events(&[PRESS, (5, 2)]);
        assert_eq!(depth(&p), 5.);
        p.events(&[ESC]);
        assert_eq!(depth(&p), 3., "cancel restores the kept depth");
        assert_eq!(p.app.shared.graph.as_ref().unwrap().numberz[0].bank, base);
        assert_eq!(
            p.app.shared.post.get(wet),
            crate::post_fx::Bank::default().get(wet)
        );
    }

    #[test]
    fn armed_readouts_show_each_edited_instances_own_values() {
        let mut p = modules();
        route_everything(&mut p);
        assert_eq!(add_instances(&mut p, 1), vec![9]);
        let wet = crate::numberz::CONTROLS[0];
        let wet_index = p.app.setting_index(wet);
        let structure = p.app.setting_index("rings_structure");
        // Different bases: FX 1 Wet 40, FX 2 Wet 60; Resonate 2 at 70.
        let mut shared = p.app.shared.clone();
        shared.post.set(wet, 40.).unwrap();
        let g = shared.graph.as_mut().unwrap();
        g.numberz[0].bank.set(wet, 60.).unwrap();
        g.second.set("rings_structure", 70.).unwrap();
        assert!(g.enabled, "the routing plays the instances");
        p.app.write_shared(shared);
        // Arm Drift 1 on its face.
        focus(&mut p, Item::PluginTab(Plug::Drift));
        p.events(&[PRESS]);
        focus(&mut p, Item::MotionSource(0));
        p.events(&[PRESS, ESC]);
        assert_eq!(p.app.motion_ui.armed, Some(0));
        let text = |p: &Panel, value: f32| p.app.field_text(wet_index, value);
        // FX 2's face through the bar.
        focus(&mut p, Item::PluginTab(Plug::Fv1(9)));
        p.events(&[PRESS]);
        focus(&mut p, Item::Setting(wet_index));
        p.events(&[PRESS, TURN_UP]);
        assert_eq!(p.app.armed_readout(), Some((text(&p, 60.), text(&p, 60.))));
        // A live source moves the instance's own value, not FX 1's.
        let target = crate::motion::target_index(wet).unwrap();
        p.app.motion_ui.cv[0] = 0.5;
        let depth = p.app.shared.motion.instance_depth(9, target, 0);
        assert_eq!(depth, 1.);
        let (lo, hi) = {
            let r = crate::motion::target_range(target);
            (r.0, r.1)
        };
        let expected = text(&p, (60. + 0.5 * depth).clamp(lo, hi));
        assert_eq!(
            p.app.armed_readout(),
            Some((text(&p, 60.), expected.clone()))
        );
        let mut shared = p.app.shared.clone();
        shared.post.set(wet, 10.).unwrap();
        p.app.write_shared(shared);
        assert_eq!(
            p.app.armed_readout(),
            Some((text(&p, 60.), expected)),
            "FX 1 cannot change FX 2's readout"
        );
        let bases = p.app.shared.clone();
        p.events(&[ESC]);
        assert_eq!(
            p.app.shared.motion.instance_depth(9, target, 0),
            0.,
            "cancel"
        );
        assert_eq!(p.app.shared.graph, bases.graph);
        assert_eq!(p.app.shared.post, bases.post);
        // Resonate 2's face reads its own Structure.
        to_bar(&mut p);
        focus(&mut p, Item::PluginTab(Plug::Resonate(2)));
        p.events(&[PRESS]);
        focus(&mut p, Item::Setting(structure));
        p.events(&[PRESS, TURN_UP]);
        let (base, _) = p.app.armed_readout().unwrap();
        assert_eq!(
            base,
            p.app.field_text(structure, 70.),
            "not Resonate 1's 35"
        );
        p.events(&[ESC]);
        assert_eq!(p.app.shared.graph, bases.graph);
    }

    #[test]
    fn body_selection_survives_previews_and_deletion() {
        let mut p = modules();
        route_everything(&mut p);
        assert_eq!(add_instances(&mut p, 1), vec![9]);
        // Chain remembers its station.
        focus(&mut p, Item::ChainTab);
        p.events(&[PRESS]);
        focus(&mut p, Item::AudioNode(2));
        let before = p.app.shared.clone();
        p.events(&[ESC, TURN_UP, TURN_DOWN, PRESS]);
        assert_eq!(p.app.patch_active(), Item::AudioNode(2));
        // FX 2's control comes back.
        let wet = p.app.setting_index(crate::numberz::CONTROLS[0]);
        p.events(&[ESC]);
        focus(&mut p, Item::PluginTab(Plug::Fv1(9)));
        p.events(&[PRESS]);
        focus(&mut p, Item::Setting(wet));
        p.events(&[ESC]);
        focus(&mut p, Item::ChainTab);
        focus(&mut p, Item::PluginTab(Plug::Fv1(9)));
        p.events(&[PRESS]);
        assert_eq!(p.app.patch_active(), Item::Setting(wet));
        assert_eq!(p.app.audio_ui.instance, Some(9));
        assert_eq!(p.app.shared, before);
    }

    #[test]
    fn menu_round_trips_and_shortcuts_restore_their_callers() {
        let mut p = modules();
        let before = p.app.shared.clone();
        focus(&mut p, Item::PluginTab(Plug::Resonate(1)));
        p.events(&[PRESS]);
        let brightness = Item::Setting(p.app.setting_index("rings_brightness"));
        focus(&mut p, brightness);
        // Shift+Patch straight from the control restores the Patch bar.
        p.events(&[PATCH]);
        assert!(!p.app.patch_ui.module_nav);
        p.events(&[PRESS]);
        assert_eq!(
            p.app.patch_active(),
            Item::PluginTab(Plug::Resonate(1)),
            "Modules reopens on the stop the Patch bar shows"
        );
        focus(&mut p, Item::PluginTab(Plug::Resonate(1)));
        p.events(&[PRESS]);
        assert_eq!(
            p.app.patch_active(),
            brightness,
            "Resonate keeps its control"
        );
        assert_eq!(p.app.shared, before);
        p.app.shift = true;
        p.events(&[ESC]);
        p.app.shift = false;
        assert_eq!(p.app.tab, 0, "Shift+Escape returns to Main");
        assert!(
            !p.app
                .page_return
                .iter()
                .any(|v| matches!(v, Visit::Patch { .. })),
            "no false history"
        );
    }
}

/// Nodes on a path from the granular output (node 0's sources) to the main
/// output (node 0's destinations).
fn routed_nodes(g: &crate::audio_graph::Graph) -> std::collections::HashSet<u32> {
    let reach = |forward: bool| {
        let mut seen = std::collections::HashSet::new();
        let mut stack = vec![0];
        while let Some(at) = stack.pop() {
            for r in &g.routes {
                let (from, to) = if forward {
                    (r.source.node, r.destination.node)
                } else {
                    (r.destination.node, r.source.node)
                };
                if from == at && to != 0 && seen.insert(to) {
                    stack.push(to);
                }
            }
        }
        seen
    };
    let after = reach(true);
    reach(false)
        .into_iter()
        .filter(|n| after.contains(n))
        .collect()
}
