//! The Patch root of the redesign : patch pages
//! under one page strip, the field grammar and the live strip's switches.
//! The engine owns every value; a grabbed number is applied live through the
//! existing device operations, a choice only on Select. Focus memory per page
//! and per container, the grab's restore value and the strip position are
//! interface state.
use super::device_ui::encoder_delta;
use super::*;
use crate::device::native::PanelEvent;

pub(super) use catalog::PATCH_PAGES as PAGES;
pub(super) const AUDIO_MATRIX: usize = 12;
pub(super) const MACROS: usize = 0;
pub(super) const FILTERS: usize = 2;
pub(super) const PLAY: usize = 3;
pub(super) const TIMING: usize = 4;
pub(super) const SHAPE: usize = 5;
pub(super) const FX: usize = 6;
pub(super) const VOICES: usize = 7;
pub(super) const KEYS: usize = 8;
pub(super) const MATRIX: usize = 9;
pub(super) const LFO1: usize = 10;
pub(super) const RESONATOR: usize = 1;

/// One focusable thing on a Patch page, by identity .
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Item {
    /// A catalog setting.
    Setting(usize),
    /// Grain Size on the Shape page, the panel knob's own value.
    GrainSize,
    /// The Voices page's scale keyboard, entered with a press.
    Scale,
    /// One key of the entered scale, C = 0.
    Key(usize),
    /// A matrix source row, entered with a press.
    Row(usize),
    /// A matrix cell: source, destination.
    Cell(usize, usize),
    /// The LFO page's AUX shape Record/Stop.
    Aux,
    Compare,
    KeepComparison,
    MacroField(usize),
    MotionView(usize),
    FxView(usize),
    FxMode(usize, usize),
    FxNoiseMode(usize),
    FxExcite(usize, usize),
    FxGesture(usize),
    MotionRegenerate,
    EnvelopeTap,
    MotionTrigger,
    MotionConnection(usize, usize),
    InstanceConnection(usize, u32, usize),
    MotionSource(usize),
    Capture(usize),
    AudioMode(usize),
    Chain(usize),
    ChainEntry(usize),
    AudioAdd,
    AudioNode(u32),
    AudioRemove(u32),
    AudioOut(u32, bool),
    AudioConn(u32, u32),
    AudioShelf(u32),
    AudioDetail(usize),
    AudioChannel(u32, u32),
    /// The Modules title (pointer only): restores the Patch bar.
    ModuleMenu,
    /// The Modules bar's first stop: the chain.
    ChainTab,
    /// A module stop on the Modules bar, by stable identity.
    PluginTab(super::patch_menu::Plug),
    /// Chain's Modulation line: opens that module's stop.
    ChainModulation(super::patch_menu::Plug),
    /// A module face's Chain button: that station's place in the chain.
    ChainButton(u32),
    /// Add's picker: an unconnected module, or a new FX with a program.
    AddModule(u32),
    AddProgram(usize),
}

/// Patch-root behavior that depends on instrument checks not yet observed.
#[derive(Clone, Copy, Debug)]
pub(super) struct PatchPolicy {
    /// Unobserved: NOTEON (24) under id 4. While Keyboard tuning is grabbed,
    /// a played note sets it (stock's learn, only while grabbed). If the
    /// event does not arrive, tuning is set by turning, which always works.
    pub noteon_learns_tuning: bool,
}
impl Default for PatchPolicy {
    fn default() -> Self {
        Self {
            noteon_learns_tuning: true,
        }
    }
}

/// Navigation snapshots only; parameters remain in their existing owners.
#[derive(Clone)]
pub(super) enum Visit {
    Outside {
        tab: usize,
        group: usize,
        page: usize,
        source: usize,
        action: Option<Action>,
    },
    Patch {
        instance: Option<u32>,
        page: usize,
        view: usize,
        macro_view: macros_ui::View,
        fx_view: usize,
        focus: Item,
        entered: Option<Item>,
        strip: bool,
        module_nav: bool,
        modules: super::patch_menu::ModulesNav,
    },
}

#[derive(Default)]
pub(super) struct PatchRoot {
    pub page: usize,
    pub module_nav: bool,
    /// Modules navigation: the view bar or Select's strip, remembered view,
    /// Rack page, plugin and fader owners. Navigation only.
    pub modules: super::patch_menu::ModulesNav,
    /// Live page browsing: encoder focus is on the header, while the page stays active.
    pub on_strip: bool,
    /// Main's direct parameter shortcuts return to their caller on Escape.
    pub shortcut: bool,
    /// Focus per page, by identity, with its position for the nearest
    /// neighbor when the item is gone (3.5.3).
    focus: [Option<(Item, usize)>; PAGES.len()],
    /// The matrix row or the scale entered with a press.
    pub entered: Option<Item>,
    /// Focus inside each container: a row's cell, the scale's key.
    inner: HashMap<Item, Item>,
    /// A choice being turned: its setting and the option shown in amber.
    /// Nothing reaches the engine until Select.
    pub choice: Option<(usize, f32)>,
    /// The FX program picker while its choice is grabbed: the highlighted
    /// bank, and whether turning moves through that bank's programs.
    pub program_bank: Option<(usize, bool)>,
    pub policy: PatchPolicy,
    /// Catalog indices of the placed settings, in placement order.
    placed: Vec<usize>,
    /// The active and grabbed items as the current frame draws them.
    pub drawn: (Option<Item>, Option<Item>),
}

impl PatchRoot {
    /// Catalog indices of every placed setting, in placement order.
    pub(super) fn new(catalog: &[Setting]) -> Self {
        let mut placed: Vec<usize> = catalog::placement()
            .iter()
            .filter_map(|(id, ..)| catalog.iter().position(|s| s.id == *id))
            .collect();
        placed.extend(catalog.iter().enumerate().filter_map(|(i, s)| {
            (crate::resonator::supports(&s.id) || crate::post_fx::supports(&s.id)).then_some(i)
        }));
        Self {
            placed,
            ..Default::default()
        }
    }
}

/// The effect type's parameters (FX page, effect column).
fn effect_params(fx_type: usize) -> &'static [&'static str] {
    match fx_type {
        0 => &[],
        1 => &["delay_time", "delay_feedback"],
        2 => &["distortion"],
        3 => &["bit_reduction", "rate_reduction"],
        _ => &["reverb_time", "reverb_amount"],
    }
}

impl App {
    /// The Patch root is on screen and receives the panel.
    pub(super) fn in_patch_root(&self) -> bool {
        self.tab == 1 && self.modal.is_none() && !self.overlay_active()
    }

    /// Settings of one group of a page, in placement order.
    pub(super) fn group_settings(&self, page: usize, group: &str) -> Vec<usize> {
        self.patch_ui
            .placed
            .iter()
            .copied()
            .filter(|i| {
                let s = &self.catalog[*i];
                s.page == PAGES[page] && s.group == group
            })
            .collect()
    }

    /// The effect column: Type, then the parameters of the chosen type.
    pub(super) fn effect_settings(&self) -> Vec<usize> {
        let mut v = vec![self.setting_index("fx_type")];
        v.extend(
            effect_params(self.get("fx_type") as usize)
                .iter()
                .map(|id| self.setting_index(id)),
        );
        v
    }

    /// Page items in focus order: down the left column, then the right
    /// .
    pub(super) fn page_items(&self, page: usize) -> Vec<Item> {
        let settings = |groups: &[&str]| -> Vec<Item> {
            groups
                .iter()
                .flat_map(|g| self.group_settings(page, g))
                .map(Item::Setting)
                .collect()
        };
        let items = match page {
            PLAY => {
                // In Tape mode the Pitch row reads Tape slew (manual p.27).
                let hide = if self.get("sample_mode") == 2. {
                    "pitch"
                } else {
                    "tape_slew"
                };
                let hide = self.setting_index(hide);
                let mut items: Vec<Item> = settings(&["Playback", "Grains"])
                    .into_iter()
                    .filter(|i| *i != Item::Setting(hide))
                    .collect();
                items.push(Item::Compare);
                if self.comparison_side().is_some() {
                    items.push(Item::KeepComparison);
                }
                items
            }
            MACROS => self
                .macro_order()
                .into_iter()
                .map(Item::MacroField)
                .collect(),
            TIMING => settings(&["Grains", "Scan"]),
            SHAPE => {
                let mut v = settings(&["Amplitude", "Grain window"]);
                v.push(Item::GrainSize);
                v
            }
            FX => {
                let mut v = settings(&["Knobs"]);
                v.extend(self.effect_settings().into_iter().map(Item::Setting));
                v.extend(settings(&["Filter", "Sub-oscillator"]));
                v
            }
            VOICES => {
                let mut v = settings(&["Play mode"]);
                v.push(Item::Scale);
                for n in 1..=4 {
                    v.push(Item::Setting(
                        self.setting_index(&format!("voice{n}_pitch")),
                    ));
                    // A level is a stop only while its voice plays.
                    if self.voice_level_active(n - 1) {
                        v.push(Item::Setting(
                            self.setting_index(&format!("voice{n}_volume")),
                        ));
                    }
                }
                v
            }
            RESONATOR => self.motion_items(),
            FILTERS => self.fx_items(),
            AUDIO_MATRIX => self.audio_items(),
            KEYS => settings(&["Keyboard", "Area 1", "Area 2", "Area 3"]),
            MATRIX => {
                let mut v: Vec<Item> = (0..catalog::SOURCES.len()).map(Item::Row).collect();
                v.extend(settings(&["Matrix"]));
                v
            }
            _ => {
                let mut v = settings(&[PAGES[page]]);
                v.push(Item::Aux);
                v
            }
        };
        if self.patch_ui.module_nav && matches!(page, RESONATOR | FILTERS | AUDIO_MATRIX) {
            let mut header = self.module_header();
            header.extend(items);
            header
        } else {
            items
        }
    }

    /// Items inside an entered container: a row's available cells, the keys.
    pub(super) fn inner_items(&self, container: Item) -> Vec<Item> {
        match container {
            Item::Row(r) => (0..catalog::DESTINATIONS.len())
                .filter(|c| catalog::route_allowed(r, *c))
                .map(|c| Item::Cell(r, c))
                .collect(),
            Item::Scale => (0..12).map(Item::Key).collect(),
            _ => vec![],
        }
    }

    /// The focused item of a page: the remembered one, or its nearest
    /// remaining neighbor.
    pub(super) fn page_focus(&self, page: usize) -> Item {
        let items = self.page_items(page);
        match self.patch_ui.focus[page] {
            Some((item, _)) if items.contains(&item) => item,
            Some((Item::KeepComparison, _)) => Item::Compare,
            Some((Item::AudioMode(_), _)) if page == AUDIO_MATRIX => self.audio_items()[0],
            Some((_, at)) => items[at.min(items.len() - 1)],
            None if page == RESONATOR && self.motion_ui.view == 0 => {
                Item::Setting(self.setting_index("rings_enabled"))
            }
            None => items[0],
        }
    }

    /// The item the next press acts on: inside an entered container, else
    /// the page's focus.
    pub(super) fn patch_active(&self) -> Item {
        if self.patch_ui.page == MACROS {
            return Item::MacroField(self.macros_ui.focus);
        }
        if let Some(container) = self.patch_ui.entered {
            let items = self.inner_items(container);
            let remembered = self.patch_ui.inner.get(&container).copied();
            return remembered.filter(|i| items.contains(i)).unwrap_or(items[0]);
        }
        self.page_focus(self.patch_ui.page)
    }

    /// What a grabbed number changes live.
    pub(super) fn item_target(&self, item: Item) -> Option<LiveTarget> {
        match item {
            Item::Setting(i) if matches!(self.catalog[i].kind, Kind::Number { .. }) => {
                Some(LiveTarget::Setting(i))
            }
            Item::GrainSize => Some(LiveTarget::Param(1, false)),
            Item::Cell(r, c) => Some(LiveTarget::Route(r, c)),
            _ => None,
        }
    }

    /// The grabbed item, if any: a choice being turned or a number changing.
    pub(super) fn patch_grabbed(&self) -> Option<Item> {
        if self.patch_ui.page == MACROS {
            return self
                .macros_ui
                .grab
                .as_ref()
                .map(|_| Item::MacroField(self.macros_ui.focus));
        }
        if let Some(grab) = &self.motion_ui.route_grab {
            if grab.target == super::motion_ui::TRIGGER_TARGET {
                return Some(Item::MotionTrigger);
            }
            return Some(Item::Setting(
                self.setting_index(crate::motion::target_id(grab.target).unwrap()),
            ));
        }
        if let Some((i, _)) = self.patch_ui.choice {
            return Some(Item::Setting(i));
        }
        let live = self.live?;
        let item = self.patch_active();
        (self.item_target(item) == Some(live.target)).then_some(item)
    }

    /// Interface context for the panel trace.
    pub(super) fn patch_context(&self) -> String {
        if self.patch_ui.page == MACROS && !self.patch_ui.on_strip {
            return format!(
                "patch:Macros:{:?}:{}:{}",
                self.macros_ui.view,
                self.macros_ui.focus,
                self.macros_ui.grab.is_some()
            );
        }
        let at = if self.patch_ui.on_strip {
            "strip".to_string()
        } else {
            format!("{:?}", self.patch_active()).replace(' ', "")
        };
        let grab = if self.patch_grabbed().is_some() {
            ":grab"
        } else {
            ""
        };
        let route = if self.patch_ui.page == AUDIO_MATRIX {
            format!(
                ":routing{:?}:draft{}:edit{}:chain_edit{}:preview{}:existing{}",
                self.audio_ui.module,
                self.audio_ui.draft,
                self.audio_ui.grab.is_some(),
                self.audio_ui.chain.edit.is_some(),
                self.audio_ui.chain.choices.is_some(),
                self.audio_ui.chain.existing
            )
        } else {
            String::new()
        };
        format!(
            "patch:{}:{at}{grab}{route}",
            PAGES[self.patch_ui.page].replace(' ', "")
        )
    }

    /// The control last focused on a page, even if no longer a stop.
    pub(super) fn stored_page_focus(&self, page: usize) -> Option<Item> {
        self.patch_ui.focus[page].map(|(item, _)| item)
    }
    pub(super) fn set_page_focus(&mut self, item: Item) {
        let page = self.patch_ui.page;
        let at = self.page_items(page).iter().position(|i| *i == item);
        if let Some(at) = at {
            self.patch_ui.focus[page] = Some((item, at));
        }
    }

    fn patch_visit(&self) -> Visit {
        Visit::Patch {
            instance: self.audio_ui.instance,
            page: self.patch_ui.page,
            view: self.motion_ui.view,
            macro_view: self.macros_ui.view,
            fx_view: self.fx_ui.view,
            focus: self.patch_active(),
            entered: self.patch_ui.entered,
            strip: self.patch_ui.on_strip,
            module_nav: self.patch_ui.module_nav,
            modules: self.patch_ui.modules.clone(),
        }
    }
    pub(super) fn remember_patch_visit(&mut self) {
        self.page_return.push(self.patch_visit());
    }
    pub(super) fn patch_previous(&mut self) {
        self.patch_ui.module_nav = false;
        match self.page_return.pop() {
            Some(Visit::Patch {
                instance,
                page,
                view,
                macro_view,
                fx_view,
                focus,
                entered,
                strip,
                module_nav,
                modules,
            }) => {
                self.audio_ui.instance = instance;
                self.patch_ui.module_nav = module_nav;
                self.patch_ui.modules = modules;
                self.patch_ui.page = page;
                if page == MACROS {
                    self.macros_ui.view = macro_view;
                    if let Item::MacroField(field) = focus {
                        self.macros_ui.focus = field;
                    }
                }
                self.fx_ui.view = fx_view;
                self.motion_ui.view = view;
                if matches!(view, 1 | 2) {
                    self.motion_ui.bank = view - 1;
                }
                self.patch_ui.entered = entered;
                self.patch_ui.on_strip = strip;
                self.set_page_focus(focus);
            }
            Some(Visit::Outside {
                tab,
                group,
                page,
                source,
                action,
            }) => {
                self.tab = tab;
                self.group = group;
                self.page = page;
                self.source = source;
                if let Some(action) = action {
                    self.focus_memory.insert(self.focus_context(), action);
                }
            }
            None => self.action(Action::Nav(0)),
        }
        self.navigation_dirty = true;
        self.device_context();
    }
    pub(super) fn patch_up(&mut self) {
        if self.patch_ui.on_strip
            || matches!(self.page_return.last(), Some(Visit::Patch { .. }))
            || self.patch_ui.shortcut
        {
            self.patch_previous();
        } else {
            self.patch_ui.on_strip = true;
        }
    }
    pub(super) fn browse_patch_page(&mut self, page: usize) {
        self.patch_ui.module_nav = false;
        self.patch_keep();
        self.page_return
            .retain(|v| matches!(v, Visit::Outside { .. }));
        self.patch_ui.page = page;
        if page == AUDIO_MATRIX {
            // The Modules tab previews Chain.
            self.patch_ui.modules.stop = None;
            self.audio_ui.instance = None;
            self.audio_ui.module = None;
            self.audio_ui.pair = None;
            self.audio_ui.armed = None;
            self.audio_ui.incoming = None;
            self.audio_ui.chain.existing = false;
        }
        self.enter_patch_page(page);
        if page == AUDIO_MATRIX {
            let first = self.audio_items()[0];
            self.set_page_focus(first);
        }
        self.patch_ui.shortcut = false;
        self.patch_ui.on_strip = true;
    }
    pub(super) fn enter_patch_page(&mut self, page: usize) {
        self.patch_keep();
        if page != self.patch_ui.page {
            self.remember_patch_visit();
        }
        self.patch_ui.page = page;
        self.patch_ui.entered = None;
        if page == AUDIO_MATRIX {
            let first = self.audio_items()[0];
            self.set_page_focus(first);
        }
        if page == FILTERS {
            self.fx_ui.view = 1;
            self.set_page_focus(Item::Setting(self.setting_index("post_streams_enabled")));
        }
        if page == RESONATOR {
            self.motion_ui.view = 0;
            self.set_page_focus(Item::Setting(self.setting_index("rings_enabled")));
        }
    }
    fn open_motion_navigation(&mut self, view: usize) {
        if view != 3 {
            self.enter_motion_view(view);
            return;
        }
        self.patch_keep();
        let module = self.motion_ui.view.min(2);
        // Rack is the parent surface, not another forward visit to a face.
        self.page_return.retain(|visit| {
            !matches!(
                visit,
                Visit::Patch {
                    page: RESONATOR,
                    ..
                }
            )
        });
        self.motion_ui.view = 3;
        self.patch_ui.entered = None;
        self.set_page_focus(Item::MotionView(module));
    }
    pub(super) fn enter_motion_view(&mut self, view: usize) {
        self.patch_keep();
        if view != self.motion_ui.view {
            self.remember_patch_visit();
        }
        if matches!(view, 1 | 2) {
            self.audio_ui.instance = None;
            self.patch_ui.page = RESONATOR;
        }
        self.motion_ui.view = view;
        if matches!(view, 1 | 2) {
            self.motion_ui.bank = view - 1;
        }
        let item = if matches!(view, 1 | 2) {
            Item::Setting(self.setting_index(if view == 1 {
                "motion_tides_enabled"
            } else {
                "motion_marbles_enabled"
            }))
        } else if view == 0 {
            Item::Setting(self.setting_index("rings_enabled"))
        } else {
            Item::MotionView(0)
        };
        self.set_page_focus(item);
    }
    pub(super) fn open_patch_root(&mut self) {
        self.audio_ui.instance = None;
        self.patch_ui.module_nav = false;
        let outside = (!self.in_patch_root()).then(|| Visit::Outside {
            tab: self.tab,
            group: self.group,
            page: self.page,
            source: self.source,
            action: self
                .focus
                .and_then(|i| self.hits.get(i))
                .map(|h| h.a.clone()),
        });
        self.close_overlay();
        self.action(Action::Nav(1));
        if let Some(visit) = outside {
            self.page_return.push(visit);
            self.patch_ui.shortcut = false;
        }
        self.patch_ui.on_strip = true;
        self.patch_ui.entered = None;
        if matches!(self.patch_ui.page, RESONATOR | FILTERS) {
            // The Patch bar's Modules tab previews Chain.
            self.patch_ui.page = AUDIO_MATRIX;
            self.patch_ui.modules.stop = None;
            let first = self.audio_items()[0];
            self.set_page_focus(first);
        }
    }
    pub(super) fn open_patch_page(&mut self, page: usize, item: Option<Item>) {
        let outside = !self.in_patch_root();
        self.open_patch_root();
        // A direct shortcut visits only its requested page, not the root's
        // remembered page. Keep the actual outside caller as its return.
        if outside {
            self.patch_ui.page = page;
            self.patch_ui.shortcut = true;
        }
        self.enter_patch_page(page);
        self.patch_ui.module_nav = matches!(page, RESONATOR | FILTERS | AUDIO_MATRIX);
        self.patch_ui.on_strip = false;
        if let Some(item) = item {
            self.set_page_focus(item);
        }
        self.device_context();
    }

    /// Panel events while the root is on screen. True when consumed.
    pub(super) fn patch_event(&mut self, event: &PanelEvent) -> bool {
        match event.action {
            5 => self.patch_turn(encoder_delta(event.value)),
            7 => self.patch_press(),
            // Shift+Escape: restore any grab, then the main screen.
            14 if self.files_ui.policy.shifted_escape && self.shift => {
                self.patch_restore();
                self.action(Action::Nav(0));
            }
            14 => self.patch_escape(),
            // Shift+Patch restores the parent page bar.
            13 => self.open_patch_directory(),
            22 => self.patch_slider(event.value),
            // Shift+press may arrive as UNMOUNT ; a field has
            // no sheet, and the root never unmounts the stick.
            // Shift+Select on a module's stop or station switches it.
            28 if self.quick_toggle() => {}
            28 if matches!(self.patch_ui.page, RESONATOR | FILTERS) => self.motion_shift_select(),
            28 => {}
            24 => self.patch_note(event.value),
            _ => return false,
        }
        true
    }

    pub(super) fn patch_turn(&mut self, delta: i32) {
        if self.patch_ui.page == MACROS && !self.patch_ui.on_strip {
            self.macros_turn(delta);
            return;
        }
        if delta == 0 {
            return;
        }
        if self.patch_ui.on_strip {
            let pages = super::patch_menu::TOP_PAGES;
            let from = pages
                .iter()
                .position(|p| *p == self.patch_ui.page)
                .unwrap_or(1) as i32;
            let page = pages[(from + delta).clamp(0, pages.len() as i32 - 1) as usize];
            if page != self.patch_ui.page {
                self.browse_patch_page(page);
            }
            return;
        }
        if self.chain_turn(delta) {
            return;
        }
        if self.patch_ui.page == AUDIO_MATRIX && self.audio_ui.grab.is_some() {
            let value = self.audio_gain() + delta as f32 * 0.01;
            // Percentage steps can leave f32 residue at zero (135 - 100 - 35).
            // Keep arbitrary imported gains; only remove inaudible roundoff here.
            self.audio_set_gain(if value.abs() < 0.000001 { 0. } else { value });
            return;
        }
        if self.envelope_turn(delta) {
            return;
        }
        if self.motion_turn(delta) {
            return;
        }
        if self.program_picker_turn(delta) {
            return;
        }
        if let Some((i, pending)) = self.patch_ui.choice {
            // The option cycles in amber; nothing reaches the engine.
            if let Kind::Choice(options) = &self.catalog[i].kind {
                let next = (pending as i32 + delta).rem_euclid(options.len() as i32);
                self.patch_ui.choice = Some((i, next as f32));
            }
            return;
        }
        if let Some(edit) = self.live {
            // The engine already scales a Shift-held detent by ten.
            let (_, _, step) = self.target_range(edit.target);
            let value = self.target_value(edit.target) + delta as f32 * step;
            self.write_live((value / step).round() * step);
            return;
        }
        let move_in = |items: &[Item], at: Item| {
            let i = items.iter().position(|x| *x == at).unwrap_or(0) as i32;
            items[(i + delta).clamp(0, items.len() as i32 - 1) as usize]
        };
        if let Some(container) = self.patch_ui.entered {
            let next = move_in(&self.inner_items(container), self.patch_active());
            self.patch_ui.inner.insert(container, next);
        } else {
            let page = self.patch_ui.page;
            let items = self.page_items(page);
            let at = self.page_focus(page);
            let items =
                if self.patch_ui.module_nav && matches!(page, RESONATOR | FILTERS | AUDIO_MATRIX) {
                    let header = self.module_header().len();
                    if Self::bar_item(at) {
                        &items[..header]
                    } else {
                        &items[header..]
                    }
                } else {
                    &items[..]
                };
            let next = move_in(items, at);
            if self.patch_ui.module_nav && next != at {
                // The bar previews immediately; browsing writes no sound.
                match next {
                    Item::ChainTab => self.preview_chain(),
                    Item::PluginTab(plug) => self.preview_plug(plug),
                    _ => {}
                }
            }
            self.set_page_focus(next);
            self.add_program_focused();
        }
    }

    pub(super) fn patch_press(&mut self) {
        if self.patch_ui.on_strip {
            if super::patch_menu::top_page(self.patch_ui.page) == AUDIO_MATRIX {
                self.open_modules();
            } else {
                self.patch_ui.on_strip = false;
            }
            return;
        }
        self.patch_ui.on_strip = false;
        if self.patch_ui.page == MACROS {
            self.macros_press();
            return;
        }
        if self.envelope_ui.choice.is_some() {
            self.envelope_keep();
            return;
        }
        if self.motion_ui.learn.is_some() {
            return;
        }
        if self.motion_action_press() {
            return;
        }
        if self.patch_ui.page == RESONATOR && self.patch_active() == Item::MotionTrigger {
            if let Some(source) = self.motion_ui.armed.filter(|s| (12..15).contains(s)) {
                self.motion_toggle_trigger(source);
                return;
            }
        }
        if self.program_picker_press() {
            return;
        }
        if self.patch_ui.choice.is_some()
            || self.live.is_some()
            || self.motion_ui.route_grab.is_some()
        {
            self.patch_keep();
            return;
        }
        let item = self.patch_active();
        match item {
            Item::Chain(_)
            | Item::ChainEntry(_)
            | Item::AudioMode(_)
            | Item::AudioAdd
            | Item::AudioNode(_)
            | Item::AudioRemove(_)
            | Item::AudioOut(..)
            | Item::AudioConn(..)
            | Item::AudioShelf(_)
            | Item::AudioDetail(_)
            | Item::AudioChannel(..) => self.audio_press(item),
            Item::ModuleMenu => self.open_patch_directory(),
            Item::ChainTab => self.enter_chain(),
            Item::PluginTab(plug) => self.enter_plug(plug),
            Item::ChainModulation(plug) => {
                self.chain_begin();
                self.enter_plug(plug);
                self.patch_ui.modules.from_station = Some(item);
            }
            Item::ChainButton(node) => self.open_module_actions(node),
            Item::AddProgram(_) | Item::AddModule(_) => self.add_press(item),
            Item::Setting(i) => {
                let value = self.value(&self.catalog[i]);
                match self.catalog[i].kind {
                    Kind::Toggle => self.set(i, if value > 0. { 0. } else { 1. }),
                    Kind::Choice(_) => {
                        self.patch_ui.choice = Some((i, value));
                        if self.catalog[i].id == crate::numberz::PROGRAM {
                            // The program picker opens on the current bank.
                            self.patch_ui.program_bank =
                                Some((crate::numberz::bank_of(value as usize), false));
                        }
                    }
                    Kind::Number { .. } => {
                        let id = &self.catalog[i].id;
                        if matches!(self.patch_ui.page, RESONATOR | FILTERS)
                            && self
                                .motion_ui
                                .armed
                                .is_some_and(crate::follower::continuous)
                            && crate::motion::target_index(id).is_some()
                        {
                            let target = crate::motion::target_index(id).unwrap();
                            self.motion_begin_depth(self.motion_ui.armed.unwrap(), target);
                        } else {
                            self.start_live(LiveTarget::Setting(i));
                        }
                    }
                }
            }
            Item::Row(_) | Item::Scale => self.patch_ui.entered = Some(item),
            Item::Key(n) => self.toggle_scale_key(n),
            Item::Aux => self.operation("aux"),
            Item::Compare => self.compare_patch(),
            Item::KeepComparison => self.keep_comparison(),
            Item::MacroField(_) => {}
            Item::EnvelopeTap => self.envelope_ui.choice = Some(self.shared.motion.envelope.tap),
            Item::MotionView(view) => self.open_motion_navigation(view),
            Item::Capture(action) => self.capture_action(action),
            Item::FxView(view) => self.open_fx_view(view),
            Item::FxMode(channel, mode) => self.fx_set_mode(channel, mode),
            Item::FxNoiseMode(mode) => self.fx_set_noise_mode(mode),
            Item::FxExcite(channel, lane) => self.fx_toggle_excite(channel, lane),
            Item::FxGesture(n) => self.fx_set_gesture(n),
            Item::MotionTrigger => {
                if let Some(source) = self.motion_ui.armed.filter(|s| (12..15).contains(s)) {
                    self.motion_toggle_trigger(source);
                } else {
                    self.open_motion_navigation(2);
                    self.motion_ui.selected[1] = 4;
                    self.set_page_focus(Item::MotionSource(12));
                }
            }
            Item::MotionSource(source) => {
                if (12..15).contains(&source) {
                    self.motion_ui.selected[1] = source - 8;
                } else if source < 8 {
                    self.motion_ui.selected[source / 4] = source % 4;
                }
                self.motion_arm(source);
            }
            Item::MotionConnection(source, target) => self.motion_begin_depth(source, target),
            Item::InstanceConnection(source, node, target) => {
                self.motion_begin_instance(source, node, target)
            }
            Item::MotionRegenerate => {
                let mut shared = self.shared.clone();
                shared.motion.regenerate();
                self.write_shared(shared);
            }
            Item::GrainSize | Item::Cell(..) => {
                if let Some(target) = self.item_target(item) {
                    self.start_live(target);
                }
            }
        }
    }

    fn patch_escape(&mut self) {
        if self.envelope_ui.choice.take().is_some() {
            return;
        }
        if let Some((bank, true)) = self.patch_ui.program_bank {
            // Back from a bank's programs to the banks; the program shown
            // returns to the one in use.
            self.patch_ui.program_bank = Some((bank, false));
            if let Some((i, _)) = self.patch_ui.choice {
                self.patch_ui.choice = Some((i, self.value(&self.catalog[i])));
            }
            return;
        }
        if self.audio_escape() {
            return;
        }
        if self.patch_ui.page == MACROS && !self.patch_ui.on_strip {
            self.macros_escape();
            return;
        }
        if self.patch_grabbed().is_some() || self.live.is_some() {
            self.patch_restore();
        } else if (self.motion_ui.actions.is_some() || self.motion_ui.learn.is_some())
            && self.motion_escape()
        {
        } else if self.module_escape() {
        } else if self.audio_return() {
        } else if self.motion_escape() {
        } else if self.patch_ui.entered.is_some() {
            self.patch_ui.entered = None;
        } else {
            self.patch_up();
        }
    }

    /// Select keeps the grab: a choice applies now; a number already did.
    pub(super) fn patch_keep(&mut self) {
        self.envelope_keep();
        self.audio_keep();
        self.motion_keep_depth();
        if self.patch_ui.page == MACROS {
            self.macros_keep();
        }
        self.patch_ui.program_bank = None;
        if let Some((i, value)) = self.patch_ui.choice.take() {
            if self.value(&self.catalog[i]) != value {
                self.set(i, value);
            }
        }
        if self.live.is_some() {
            self.live = None;
        }
    }

    /// Escape restores the value from the moment of the grab.
    pub(super) fn patch_restore(&mut self) {
        self.envelope_ui.choice = None;
        self.audio_cancel();
        self.motion_restore_depth();
        if self.patch_ui.page == MACROS {
            self.macros_restore();
        }
        self.patch_ui.choice = None;
        self.patch_ui.program_bank = None;
        if let Some(edit) = self.live {
            self.write_live(edit.original);
            if self.device.is_none() {
                self.patch_mut().dirty = edit.was_dirty;
            }
            self.live = None;
        }
    }

    /// Position edits the highlighted number immediately; explicit grabs keep
    /// their existing restore/choice behavior.
    fn patch_slider(&mut self, value: u8) {
        if self.patch_ui.on_strip
            || self.assignment_input().held()
            || self.motion_ui.actions.is_some()
            || self.motion_ui.learn.is_some()
            || self.motion_ui.armed.is_some()
        {
            return;
        }
        if self.patch_ui.page == MACROS {
            self.macros_slider(value);
            return;
        }
        let fraction = value as f32 / 255.;
        if let Some((i, _)) = self.patch_ui.choice {
            if let Kind::Choice(options) = &self.catalog[i].kind {
                let last = options.len().saturating_sub(1) as f32;
                self.patch_ui.choice = Some((i, (fraction * last).round()));
            }
        } else if let Some(edit) = self.live {
            let (lo, hi, step) = self.target_range(edit.target);
            self.write_live(((lo + (hi - lo) * fraction) / step).round() * step);
        } else if let Some(target) = self.item_target(self.patch_active()) {
            // Buffer resizing retains its explicit Select/commit step.
            if matches!(target, LiveTarget::Setting(i) if self.catalog[i].id == "sample_size") {
                return;
            }
            let (lo, hi, step) = self.target_range(target);
            let value = super::within(((lo + (hi - lo) * fraction) / step).round() * step, lo, hi);
            if let LiveTarget::Setting(i) = target {
                let value = self.ordered_split(i, value);
                self.set(i, value);
            } else {
                self.start_live(target);
                self.write_live(value);
                self.live = None;
            }
            self.touched(target);
            self.patch_ui.on_strip = false;
        }
    }

    /// Keyboard tuning learns the next played note, only while grabbed.
    fn patch_note(&mut self, note: u8) {
        let tuning = LiveTarget::Setting(self.setting_index("tuning"));
        if self.patch_ui.policy.noteon_learns_tuning && self.live.map(|l| l.target) == Some(tuning)
        {
            self.write_live(note as f32);
        }
    }

    /// The scale's notes as the patch holds them; unset notes are on.
    pub(super) fn scale_notes(&self) -> [bool; 12] {
        std::array::from_fn(|n| {
            self.patch()
                .values
                .get(&format!("scale{n}"))
                .copied()
                .unwrap_or(1.)
                > 0.
        })
    }

    /// A press on a scale key toggles it at once.
    fn toggle_scale_key(&mut self, key: usize) {
        let mut notes = self.scale_notes();
        notes[key] = !notes[key];
        if let Some(d) = &mut self.device {
            let result = d.scale(notes);
            self.device_result(result);
        } else {
            for (n, on) in notes.iter().enumerate() {
                self.patch_mut()
                    .values
                    .insert(format!("scale{n}"), f32::from(u8::from(*on)));
            }
            self.patch_mut().dirty = true;
        }
    }

    /// Desktop pointer: focus an item and press it.
    pub(super) fn click_patch_item(&mut self, item: Item) {
        self.patch_keep();
        // The visible upper graph/header stays actionable above connection
        // detail. Leave its scoped list before focusing the clicked control.
        if self.patch_ui.page == AUDIO_MATRIX
            && self.audio_ui.pair.is_some()
            && matches!(
                item,
                Item::AudioMode(_)
                    | Item::AudioAdd
                    | Item::AudioNode(_)
                    | Item::AudioRemove(_)
                    | Item::AudioOut(..)
                    | Item::AudioConn(..)
                    | Item::AudioShelf(_)
            )
        {
            self.audio_ui.pair = None;
            self.audio_ui.channels = false;
            if matches!(
                item,
                Item::AudioNode(_) | Item::AudioShelf(_) | Item::AudioMode(_) | Item::AudioAdd
            ) {
                self.audio_ui.module = None;
            }
        }
        self.patch_ui.on_strip = false;
        if let Item::MotionView(view) = item {
            if self.motion_ui.view == 3 {
                self.set_page_focus(item);
            }
            self.open_motion_navigation(view);
            return;
        }
        if let Item::MacroField(field) = item {
            self.macros_ui.focus = field;
            self.macros_press();
            return;
        }
        if let Item::PluginTab(plug) = item {
            if self.current_plug() != Some(plug) {
                self.preview_plug(plug);
                return;
            }
        }
        if item == Item::ChainTab && !self.on_chain() {
            self.preview_chain();
            return;
        }
        match item {
            Item::Cell(r, _) => {
                self.patch_ui.entered = Some(Item::Row(r));
                self.patch_ui.inner.insert(Item::Row(r), item);
            }
            Item::Key(_) => {
                self.patch_ui.entered = Some(Item::Scale);
                self.patch_ui.inner.insert(Item::Scale, item);
            }
            _ => {
                self.patch_ui.entered = None;
                self.set_page_focus(item);
            }
        }
        self.patch_press();
    }
}

/// How often the live strip redraws .
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StripRate {
    /// Every frame, 60 Hz.
    Every,
    /// Fallback: every other frame, 30 Hz.
    Half,
    /// Fallback: 60 Hz, but frozen while a value is grabbed.
    FreezeWhileGrabbed,
}

/// Live strip behavior that depends on the pre-Patch instrument checks . Each fallback is one switch. `GR1_UI_STRIP` sets them for
/// a trial without a rebuild: a comma list of `off`, `no-grains`, `30hz` and
/// `freeze-grab`; unset, the strip is live at 60 Hz with grains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct StripPolicy {
    /// Off only to measure frames without the strip; the status bar then
    /// leaves its middle empty.
    pub shown: bool,
    /// Unobserved: whether grain, scan and spray readback continue under menu
    /// id 4. Fallback (false): the waveform, the loop and the last scan
    /// position, without grains or the spray spotlight.
    pub grains: bool,
    /// Unobserved: the strip's frame cost. Fallbacks: 30 Hz, or frozen while
    /// a value is grabbed.
    pub rate: StripRate,
}
impl Default for StripPolicy {
    fn default() -> Self {
        Self {
            shown: true,
            grains: true,
            rate: StripRate::Every,
        }
    }
}
impl StripPolicy {
    pub(super) fn from_env() -> Self {
        Self::parse(&std::env::var("GR1_UI_STRIP").unwrap_or_default())
    }
    pub(super) fn parse(text: &str) -> Self {
        let mut policy = Self::default();
        for word in text.split(',').map(str::trim) {
            match word {
                "off" => policy.shown = false,
                "no-grains" => policy.grains = false,
                "30hz" => policy.rate = StripRate::Half,
                "freeze-grab" => policy.rate = StripRate::FreezeWhileGrabbed,
                "" => {}
                other => eprintln!("GR1_UI_STRIP: unknown switch {other:?}"),
            }
        }
        policy
    }
    /// The mode as the readback trace names it.
    pub(super) fn mode(&self) -> &'static str {
        match (self.grains, self.rate) {
            (true, StripRate::Every) => "live-60hz",
            (true, StripRate::Half) => "live-30hz",
            (true, StripRate::FreezeWhileGrabbed) => "live-freeze-grab",
            (false, StripRate::Every) => "no-grains-60hz",
            (false, StripRate::Half) => "no-grains-30hz",
            (false, StripRate::FreezeWhileGrabbed) => "no-grains-freeze-grab",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_switches_parse_from_one_variable() {
        assert_eq!(StripPolicy::parse(""), StripPolicy::default());
        assert_eq!(StripPolicy::default().mode(), "live-60hz");
        let p = StripPolicy::parse("no-grains, 30hz");
        assert!(p.shown && !p.grains);
        assert_eq!(p.rate, StripRate::Half);
        assert_eq!(p.mode(), "no-grains-30hz");
        assert!(!StripPolicy::parse("off").shown);
        assert_eq!(
            StripPolicy::parse("freeze-grab").rate,
            StripRate::FreezeWhileGrabbed
        );
    }
}

impl App {
    /// Turning in the FX program picker: through the banks, or through the
    /// open bank's programs. The program stays staged until Select.
    fn program_picker_turn(&mut self, delta: i32) -> bool {
        let (Some((bank, inside)), Some((i, pending))) =
            (self.patch_ui.program_bank, self.patch_ui.choice)
        else {
            return false;
        };
        let banks = crate::numberz::banks();
        if inside {
            let range = banks[bank].1.clone();
            let next = (pending as i32 + delta).clamp(range.start as i32, range.end as i32 - 1);
            self.patch_ui.choice = Some((i, next as f32));
        } else {
            let next = (bank as i32 + delta).clamp(0, banks.len() as i32 - 1) as usize;
            self.patch_ui.program_bank = Some((next, false));
        }
        true
    }
    /// Select in the picker: a bank opens its programs; a program is kept.
    fn program_picker_press(&mut self) -> bool {
        let (Some((bank, false)), Some((i, _))) =
            (self.patch_ui.program_bank, self.patch_ui.choice)
        else {
            return false;
        };
        let range = crate::numberz::banks()[bank].1.clone();
        let current = self.value(&self.catalog[i]) as usize;
        let start = if range.contains(&current) {
            current
        } else {
            range.start
        };
        self.patch_ui.program_bank = Some((bank, true));
        self.patch_ui.choice = Some((i, start as f32));
        true
    }
}
