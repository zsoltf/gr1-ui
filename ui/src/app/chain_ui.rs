//! Routing's chain selection and live editing; Shared owns recalled state.
use super::{patch_root::*, *};
use crate::effect_chain::{Entry, Preset};
use std::path::PathBuf;
#[derive(Default)]
pub(super) struct State {
    pub choices: Option<Vec<Entry>>,
    pub preview: Option<crate::resonator::Shared>,
    pub pan: Option<usize>,
    /// What Revert restores: the chain and its settings before the first
    /// change since the chain was loaded or saved. It survives leaving
    /// Modules and ends with a load, a save or Revert.
    pub edit: Option<crate::resonator::Shared>,
    /// The performance has been edited since `edit` was taken; when it
    /// reads unedited again, it was saved or another one was loaded.
    pub seen_edit: bool,
    pub existing: bool,
    pub pending: Option<(PathBuf, Entry)>,
    pub directory: Option<PathBuf>,
}
impl App {
    /// Leaving Modules keeps every change and what Revert restores.
    pub(super) fn chain_leave(&mut self) {
        if self.audio_ui.chain.edit.is_some() {
            self.audio_keep();
            self.chain_settle();
        }
        self.audio_ui.chain.choices = None;
        self.audio_ui.chain.preview = None;
        self.audio_ui.chain.pan = None;
        self.audio_ui.chain.pending = None;
    }

    pub(super) fn chain_primary_value(&self, id: &str) -> f32 {
        self.audio_ui
            .chain
            .preview
            .as_ref()
            .and_then(|s| s.sound.get(id).or_else(|| s.post.get(id)))
            .unwrap_or_else(|| self.get(id))
    }
    pub(super) fn draw_chain_inventory(&mut self, p: &mut Painter) {
        self.draw_routing_band(p);
        p.text(24, 100, 20, "Connect an existing module", INK);
        let items = self.audio_items();
        let selected = self.patch_active();
        let at = items.iter().position(|i| *i == selected).unwrap_or(0);
        let start = at.saturating_sub(6);
        for (row, item) in items.iter().skip(start).take(8).enumerate() {
            let label = match item {
                Item::Chain(6) => "Back".into(),
                Item::AudioAdd => "+ New FX…".into(),
                Item::AudioShelf(id) => self
                    .audio_graph()
                    .nodes()
                    .into_iter()
                    .find(|n| n.0 == *id)
                    .map(|n| n.2)
                    .unwrap_or_default(),
                _ => String::new(),
            };
            let r = Rect(24, 142 + row as i32 * 30, 752, 28);
            if *item == selected {
                // As in the module actions lists: a band and the brackets.
                p.round_rect(r, 3, VALUE_FOCUS.mix(0.15));
                super::rack::brackets(p, r, VALUE_FOCUS);
            }
            p.text(
                32,
                r.1 + 4,
                16,
                &label,
                if *item == selected { VALUE_FOCUS } else { INK },
            );
            self.rack_hit(r, *item);
        }
        p.text(
            24,
            400,
            13,
            "Select: Open connections   Esc: Back",
            CONTROL_LABEL,
        );
    }

    fn chain_directory(&self) -> PathBuf {
        if let Some(path) = &self.audio_ui.chain.directory {
            return path.clone();
        }
        if let Some(d) = &self.device {
            return d.layout.internal().join("effect-chains");
        }
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
            })
            .join("gr1/effect-chains")
    }
    pub(super) fn chain_name(&self) -> String {
        let original = self.audio_ui.chain.edit.as_ref().unwrap_or(&self.shared);
        let name = if self.shared.chain.name.is_empty() {
            if original.graph.as_ref().is_some_and(|g| g.enabled) {
                "Custom chain"
            } else {
                "Linear"
            }
        } else {
            &self.shared.chain.name
        };
        let fallback = self.audio_ui.chain.edit.as_ref().map(Preset::capture);
        let reference = self.shared.chain.reference.as_ref().or(fallback.as_ref());
        if reference.is_some_and(|p| *p != Preset::capture(&self.shared)) {
            format!("{name} · Modified")
        } else {
            name.into()
        }
    }
    /// Chain, Add, Connect existing and Save as; Revert while the chain has
    /// changed since it was loaded or saved.
    pub(super) fn chain_header_items(&self) -> Vec<Item> {
        let mut items = vec![
            Item::Chain(0),
            Item::AudioAdd,
            Item::Chain(5),
            Item::Chain(2),
        ];
        if self.chain_changed() {
            items.push(Item::Chain(4));
        }
        items
    }
    /// Start what Revert can undo, unless it is already started. Nothing
    /// is written.
    pub(super) fn chain_begin(&mut self) {
        if self.audio_ui.chain.edit.is_none() {
            self.audio_ui.chain.edit = Some(self.shared.clone());
            self.audio_ui.chain.seen_edit = false;
        }
    }
    /// Once per frame: a saved or newly loaded performance ends what Revert
    /// can undo, wherever it was saved or loaded.
    pub(super) fn chain_watch(&mut self) {
        let Some(edit) = &self.audio_ui.chain.edit else {
            return;
        };
        if self.performance_edited() {
            self.audio_ui.chain.seen_edit = true;
        } else if self.audio_ui.chain.seen_edit || *edit != self.shared {
            self.audio_ui.chain.edit = None;
        }
    }
    /// The chain Revert returns to, by name.
    pub(super) fn revert_target(&self) -> Option<String> {
        let original = self.audio_ui.chain.edit.as_ref()?;
        Some(if !original.chain.name.is_empty() {
            original.chain.name.clone()
        } else if original.graph.as_ref().is_some_and(|g| g.enabled) {
            "Custom chain".into()
        } else {
            "Linear".into()
        })
    }
    pub(super) fn chain_changed(&self) -> bool {
        self.audio_ui.chain.edit.as_ref().is_some_and(|e| {
            e.graph != self.shared.graph
                || e.sound != self.shared.sound
                || e.post != self.shared.post
        })
    }
    pub(super) fn chain_open(&mut self) {
        let mut choices = crate::effect_chain::factories(&self.shared);
        if let Some(saved) = &self.shared.chain.saved {
            choices.push(Entry {
                id: "saved-routing".into(),
                name: "Saved routing".into(),
                preset: saved.clone(),
            });
        } else if let Some(g) = self
            .shared
            .graph
            .as_ref()
            .filter(|_| !self.shared.chain.legacy_checked)
        {
            if !g.enabled {
                choices.push(Entry {
                    id: "saved-routing".into(),
                    name: "Saved routing".into(),
                    preset: Preset {
                        linear: false,
                        sound: self.shared.sound,
                        post: self.shared.post,
                        graph: g.clone(),
                    },
                });
            }
        }
        let dir = self.chain_directory();
        if dir.exists() {
            let loaded = (|| -> Result<Vec<Entry>, String> {
                let mut entries = vec![];
                for path in std::fs::read_dir(&dir).map_err(|e| e.to_string())? {
                    let path = path.map_err(|e| e.to_string())?.path();
                    if path.extension().is_some_and(|x| x == "json") {
                        entries.push(Entry::load(&path)?);
                    }
                }
                entries.sort_by(|a, b| a.name.cmp(&b.name));
                Ok(entries)
            })();
            match loaded {
                Ok(entries) => choices.extend(entries),
                Err(e) => {
                    self.error(&e);
                    return;
                }
            }
        }
        // Open on the chain in use, so turning steps to its neighbours.
        let at = choices
            .iter()
            .position(|e| e.id == self.shared.chain.entry)
            .unwrap_or(0);
        self.audio_ui.chain.choices = Some(choices);
        self.set_page_focus(Item::ChainEntry(at));
        self.chain_preview(at);
    }
    fn chain_preview(&mut self, index: usize) {
        self.audio_ui.chain.pan = None;
        let Some(entry) = self
            .audio_ui
            .chain
            .choices
            .as_ref()
            .and_then(|x| x.get(index))
        else {
            return;
        };
        match entry.apply(&self.shared) {
            Ok(s) => self.audio_ui.chain.preview = Some(s),
            Err(e) => self.error(&e),
        }
    }
    pub(super) fn chain_turn(&mut self, delta: i32) -> bool {
        if self.patch_ui.page != AUDIO_MATRIX || self.audio_ui.chain.choices.is_none() {
            return false;
        }
        if self.shift {
            let count = super::audio_canvas::order(&self.audio_graph())
                .into_iter()
                .filter(|id| {
                    *id == 0
                        || *id == super::audio_canvas::OUTPUT
                        || self
                            .audio_graph()
                            .routes
                            .iter()
                            .any(|r| r.source.node == *id || r.destination.node == *id)
                })
                .count();
            self.audio_ui.chain.pan = Some(
                (self.audio_ui.chain.pan.unwrap_or(0) as i32 + delta)
                    .clamp(0, count.saturating_sub(1) as i32) as usize,
            );
            return true;
        }
        let at = if let Item::ChainEntry(n) = self.patch_active() {
            n
        } else {
            0
        };
        let count = self.audio_ui.chain.choices.as_ref().unwrap().len();
        let next = (at as i32 + delta).clamp(0, count as i32 - 1) as usize;
        self.set_page_focus(Item::ChainEntry(next));
        self.chain_preview(next);
        true
    }
    pub(super) fn chain_press(&mut self, item: Item) {
        match item {
            Item::ChainEntry(n) => {
                let Some(entry) = self
                    .audio_ui
                    .chain
                    .choices
                    .as_ref()
                    .and_then(|x| x.get(n))
                    .cloned()
                else {
                    return;
                };
                match entry.apply(&self.shared) {
                    Ok(s) => {
                        // Loading is its own step: Revert starts afresh.
                        self.audio_ui.chain.edit = None;
                        self.write_shared(s);
                        self.audio_ui.chain.preview = None;
                        self.audio_ui.chain.choices = None;
                        self.set_page_focus(Item::Chain(0));
                    }
                    Err(e) => self.error(&e),
                }
            }
            Item::Chain(0) => self.chain_open(),
            Item::Chain(2) => self.open_name_editor(super::overlay::NamePurpose::Chain),
            Item::Chain(4) => self.chain_revert(),
            Item::Chain(5) => {
                self.chain_begin();
                self.audio_ui.chain.existing = true;
                let items = self.audio_items();
                self.set_page_focus(items.first().copied().unwrap_or(Item::Chain(6)));
            }
            Item::Chain(6) => {
                self.audio_ui.chain.existing = false;
                self.set_page_focus(Item::Chain(5));
            }
            _ => {}
        }
        self.navigation_dirty = true;
        self.device_context();
    }
    /// Leaving the chain keeps its changes: a changed chain without a name
    /// is named and remembers what it was changed from, so it reads as
    /// Modified. What Revert restores stays.
    pub(super) fn chain_settle(&mut self) {
        if let Some(original) = &self.audio_ui.chain.edit {
            if self.shared.chain.reference.is_none()
                && Preset::capture(original) != Preset::capture(&self.shared)
            {
                let mut shared = self.shared.clone();
                shared.chain.name = if original.graph.as_ref().is_some_and(|g| g.enabled) {
                    "Custom chain"
                } else {
                    "Linear"
                }
                .into();
                shared.chain.reference = Some(Preset::capture(original));
                self.write_shared(shared);
            }
        }
        self.chain_reset_ui();
    }
    /// Revert: the chain and its settings as they were before the first
    /// change, including a deleted block's own bindings.
    pub(super) fn chain_revert(&mut self) {
        if let Some(original) = self.audio_ui.chain.edit.take() {
            {
                let mut shared = self.shared.clone();
                let removed: std::collections::BTreeSet<_> = original
                    .graph
                    .iter()
                    .flat_map(|g| g.numberz.iter())
                    .filter(|n| {
                        !self
                            .shared
                            .graph
                            .as_ref()
                            .is_some_and(|g| g.numberz.iter().any(|now| now.id == n.id))
                    })
                    .map(|n| n.id)
                    .collect();
                for (i, r) in original.motion.instances.iter().enumerate().rev() {
                    if removed.contains(&r.node) {
                        shared
                            .motion
                            .instances
                            .insert(i.min(shared.motion.instances.len()), r.clone());
                    }
                }
                for (i, r) in original.motion.envelope.routes.iter().enumerate().rev() {
                    if removed.contains(&r.node) {
                        shared
                            .motion
                            .envelope
                            .routes
                            .insert(i.min(shared.motion.envelope.routes.len()), r.clone());
                    }
                }

                shared.sound = original.sound;
                shared.post = original.post;
                shared.graph = original.graph;
                shared.chain = original.chain;
                // Cancel removes edit-created blocks and their own links, but
                // never recycles an identity that was already published.
                if let Some(now) = &self.shared.graph {
                    for n in &now.numberz {
                        if !shared
                            .graph
                            .as_ref()
                            .is_some_and(|g| g.numberz.iter().any(|old| old.id == n.id))
                        {
                            shared.motion.remove_instance(n.id);
                        }
                    }
                    if now.next_id > shared.graph.as_ref().map_or(9, |g| g.next_id) {
                        let g = shared
                            .graph
                            .get_or_insert_with(|| crate::audio_graph::Graph {
                                enabled: false,
                                ..Default::default()
                            });
                        g.next_id = now.next_id;
                    }
                }
                self.write_shared(shared);
            }
        }
        self.chain_reset_ui();
        self.set_page_focus(Item::Chain(0));
    }
    fn chain_reset_ui(&mut self) {
        self.audio_ui.draft = false;
        self.audio_ui.chain.existing = false;
        self.audio_ui.module = None;
        self.audio_ui.pair = None;
        self.audio_ui.armed = None;
        self.audio_ui.incoming = None;
        self.audio_ui.grab = None;
    }
    pub(super) fn chain_escape(&mut self) -> bool {
        if self.audio_ui.chain.choices.take().is_some() {
            self.audio_ui.chain.preview = None;
            self.set_page_focus(Item::Chain(0));
            return true;
        }
        if self.audio_ui.chain.existing {
            self.audio_ui.chain.existing = false;
            self.set_page_focus(Item::Chain(5));
            return true;
        }
        // Escape keeps what was done; Revert is the explicit undo.
        false
    }
    /// Called only by a real route mutation, never by opening Edit or a picker.
    pub(super) fn chain_route_shared(&self) -> crate::resonator::Shared {
        let mut shared = self.shared.clone();
        if self.audio_ui.chain.edit.is_some() && !shared.graph.as_ref().is_some_and(|g| g.enabled) {
            crate::effect_chain::preserve_saved(&mut shared);
            let routes = crate::audio_graph::Graph::default().routes;
            let g = shared.graph.get_or_insert_with(Default::default);
            g.routes = routes;
            g.enabled = true;
        }
        shared
    }
    pub(super) fn chain_save_name(&mut self, name: &str) {
        let safe = match crate::device::storage::file_name(name) {
            Ok(x) => x,
            Err(e) => {
                self.error(&e);
                return;
            }
        };
        let path = self.chain_directory().join(format!("{safe}.json"));
        let mut entry = Entry {
            id: crate::effect_chain::new_identity(),
            name: name.into(),
            preset: Preset::capture(&self.shared),
        };
        if path.exists() {
            match Entry::load(&path) {
                Ok(old) => entry.id = old.id,
                Err(e) => {
                    self.error(&e);
                    return;
                }
            }
            self.audio_ui.chain.pending = Some((path, entry));
            self.files_ui
                .layers
                .push(super::overlay::Layer::Confirm(super::overlay::Confirm {
                    lines: vec![format!("Replace chain {name}?")],
                    loss: "The saved chain will be replaced.".into(),
                    verb: "Replace".into(),
                    keycap: "",
                    on_verb: false,
                    action: super::overlay::Verb::ReplaceChain,
                }));
        } else {
            self.chain_write(path, entry);
        }
    }
    pub(super) fn chain_replace(&mut self) {
        if let Some((path, entry)) = self.audio_ui.chain.pending.take() {
            self.chain_write(path, entry);
        }
    }
    fn chain_write(&mut self, path: PathBuf, mut entry: Entry) {
        let previous = if path.exists() {
            match Entry::load(&path) {
                Ok(entry) => Some(entry),
                Err(e) => {
                    self.error(&e);
                    return;
                }
            }
        } else {
            None
        };
        let mut shared = self.shared.clone();
        crate::effect_chain::preserve_saved(&mut shared);
        let mapping = entry.prepare_save(&shared, previous.as_ref());
        let result = serde_json::to_vec_pretty(&entry.encode())
            .map_err(|e| e.to_string())
            .and_then(|bytes| crate::device::storage::atomic_write(&path, &bytes));
        match result {
            Err(e) => self.error(&e),
            Ok(()) => {
                shared.chain.name = entry.name.clone();
                shared.chain.entry = entry.id.clone();
                shared.chain.reference = Some(Preset::capture(&shared));
                shared.chain.mappings.insert(entry.id, mapping);
                self.audio_ui.chain.edit = None;
                self.write_shared(shared);
                if matches!(
                    self.files_ui.layers.last(),
                    Some(super::overlay::Layer::Name(_))
                ) {
                    self.files_ui.layers.pop();
                }
                self.set_page_focus(Item::Chain(2));
                self.notify("Effect chain saved");
            }
        }
    }
    pub(super) fn draw_chain_preview_footer(&mut self, p: &mut Painter) {
        let Some(choices) = &self.audio_ui.chain.choices else {
            return;
        };
        let at = if let Item::ChainEntry(n) = self.patch_active() {
            n
        } else {
            0
        };
        let Some(entry) = choices.get(at) else {
            return;
        };
        let source = if entry.id.starts_with("factory-") {
            "Factory"
        } else if entry.id == "saved-routing" {
            "Retained"
        } else {
            "User"
        };
        p.text(
            24,
            392,
            16,
            &format!("{} / {}  {}", at + 1, choices.len(), source),
            CONTROL_LABEL,
        );
        super::components::key_hints(
            p,
            784,
            390,
            &[("Select", "Load"), ("Esc", "Cancel"), ("Shift Turn", "Pan")],
        );
    }
}
