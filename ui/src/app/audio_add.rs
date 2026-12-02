//! Add: choose a module for one place in the chain, and it is connected there.
//! The picker is navigation state; Shared changes only when Select adds the
//! module. Unconnected modules come first, then a new FX with each program.
//! Graph owns the placement rules; a refused placement writes nothing.
use super::patch_root::*;
use super::rack::{brackets, control_caption, knob, Knob};
use super::*;
use crate::audio_graph::{Graph, Place};

const OUTPUT: u32 = super::audio_canvas::OUTPUT;
const ROWS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Draft {
    /// The program shown beside the list.
    pub program: usize,
    /// The station the module joins, and where; `None` adds a new FX
    /// without connecting it, for Connect existing.
    pub anchor: u32,
    pub place: Option<Place>,
}

impl App {
    /// Modules that are in no route, in the chain's display order.
    pub(super) fn add_unconnected(&self) -> Vec<u32> {
        let g = self.audio_graph();
        super::audio_canvas::order(&g)
            .into_iter()
            .filter(|id| {
                *id != 0
                    && *id != OUTPUT
                    && !g
                        .routes
                        .iter()
                        .any(|r| r.source.node == *id || r.destination.node == *id)
            })
            .collect()
    }
    pub(super) fn add_items(&self) -> Vec<Item> {
        let mut items: Vec<_> = if self.audio_ui.add.is_some_and(|d| d.place.is_none()) {
            vec![]
        } else {
            self.add_unconnected()
                .into_iter()
                .map(Item::AddModule)
                .collect()
        };
        items.extend((0..crate::numberz::PROGRAM_COUNT).map(Item::AddProgram));
        items
    }
    /// Open the picker for `place` beside `anchor` (Out is `OUTPUT`).
    pub(super) fn add_start(&mut self, anchor: u32, place: Option<Place>) {
        self.chain_begin();
        let program = self.audio_ui.add.map_or(0, |d| d.program);
        self.audio_ui.add = Some(Draft {
            program,
            anchor,
            place,
        });
        let first = self.add_items()[0];
        self.set_page_focus(first);
        self.add_program_focused();
    }
    pub(super) fn add_title(&self, draft: Draft) -> String {
        let name = self.route_name(draft.anchor);
        match draft.place {
            Some(Place::After) => format!("Add after {name}"),
            Some(Place::Before) => format!("Add before {name}"),
            Some(Place::Parallel) => format!("Add beside {name}"),
            None => "New FX, not connected".into(),
        }
    }
    /// Escape: back to the action that opened the picker.
    pub(super) fn add_escape(&mut self) -> bool {
        let Some(draft) = self.audio_ui.add.take() else {
            return false;
        };
        let back = if self.audio_ui.module.is_some() {
            Item::AudioDetail(match draft.place {
                Some(Place::Parallel) => 7,
                _ => 6,
            })
        } else {
            Item::AudioAdd
        };
        self.set_page_focus(back);
        true
    }
    pub(super) fn add_press(&mut self, item: Item) {
        match item {
            Item::AddProgram(_) | Item::AddModule(_) => self.add_commit(item),
            _ => {}
        }
        self.navigation_dirty = true;
    }
    /// Focus by program while the list scrolls: preview only, no writes.
    pub(super) fn add_program_focused(&mut self) {
        if let (Some(draft), Item::AddProgram(program)) = (self.audio_ui.add, self.patch_active()) {
            if draft.program != program {
                self.audio_ui.add = Some(Draft { program, ..draft });
            }
        }
    }
    /// Add the chosen module at the draft's place and switch it on. Every
    /// other route and level stays as it was; Revert undoes the whole visit.
    fn add_commit(&mut self, item: Item) {
        let Some(draft) = self.audio_ui.add else {
            return;
        };
        // An unconnected FX leaves the playing chain (and Linear) as it is.
        let mut shared = if draft.place.is_some() {
            self.chain_route_shared()
        } else {
            self.shared.clone()
        };
        let g = shared.graph.get_or_insert_with(|| Graph {
            enabled: false,
            ..Default::default()
        });
        let id = match item {
            Item::AddModule(id) => id,
            Item::AddProgram(program) => match g.add() {
                Ok(id) => {
                    let n = g.numberz.iter_mut().find(|n| n.id == id).unwrap();
                    n.bank.set(crate::numberz::PROGRAM, program as f32).unwrap();
                    id
                }
                Err(e) => {
                    self.notify(&e);
                    return;
                }
            },
            _ => return,
        };
        let anchor = if draft.anchor == OUTPUT {
            0
        } else {
            draft.anchor
        };
        if let Some(place) = draft.place {
            if let Err(e) = g.insert(anchor, id, place) {
                self.notify(&e);
                return;
            }
            g.enabled = true;
        }
        let on = match id {
            2 => g.second.set("rings_enabled", 1.),
            n if n >= 9 => g
                .numberz
                .iter_mut()
                .find(|x| x.id == n)
                .unwrap()
                .bank
                .set("post_numberz_enabled", 1.),
            1 => shared.sound.set("rings_enabled", 1.),
            n => shared.post.set(
                match n {
                    3 => "post_streams_enabled",
                    4 => "post_bands_enabled",
                    5 => "post_drive_enabled",
                    6 => "post_numberz_enabled",
                    7 => "post_delay_enabled",
                    _ => "post_reverb_enabled",
                },
                1.,
            ),
        };
        if let Err(e) = on {
            self.notify(&e);
            return;
        }
        self.write_shared(shared);
        self.audio_ui.add = None;
        self.audio_ui.module = None;
        self.audio_ui.pair = None;
        self.audio_ui.return_focus = None;
        self.patch_ui.modules.stop = None;
        // An unconnected FX waits in Connect existing, selected.
        self.audio_ui.chain.existing = draft.place.is_none();
        self.actions_to_chain(if draft.place.is_some() {
            Item::AudioNode(id)
        } else {
            Item::AudioShelf(id)
        });
        self.navigation_dirty = true;
        self.device_context();
    }
    pub(super) fn draw_audio_add(&mut self, p: &mut Painter) {
        let Some(draft) = self.audio_ui.add else {
            return;
        };
        let active = (!self.patch_ui.on_strip).then(|| self.patch_active());
        let next = self.shared.graph.as_ref().map_or(9, |g| g.next_id);
        p.fit_in(Face::Bold, 24, 56, 20, 520, &self.add_title(draft), INK);
        let items = self.add_items();
        let at = active
            .and_then(|a| items.iter().position(|i| *i == a))
            .unwrap_or(0);
        let start = at.saturating_sub(ROWS / 2).min(items.len() - ROWS);
        let programs = crate::numberz::programs();
        let g = self.audio_graph();
        for row in 0..ROWS {
            let item = items[start + row];
            let y = 96 + row as i32 * 40;
            let r = Rect(16, y, 320, 36);
            let focused = active == Some(item);
            if focused {
                p.round_rect(r, 3, RAISED);
            }
            let (number, name, detail) = match item {
                Item::AddModule(id) => (
                    String::new(),
                    self.route_name(id),
                    self.node_subtitle(&g, id),
                ),
                Item::AddProgram(i) => (
                    format!("{:02}", i + 1),
                    programs[i].name.clone(),
                    programs[i].bank.clone(),
                ),
                _ => continue,
            };
            p.text_in(Face::Condensed, 28, y + 8, 16, &number, INK3);
            p.fit_in(
                Face::Condensed,
                60,
                y + 6,
                18,
                190,
                &name,
                if focused { VALUE_FOCUS } else { INK2 },
            );
            p.text_right(Face::Condensed, 326, y + 9, 13, &detail, INK3);
            self.rack_hit(r, item);
            if focused {
                brackets(p, r, VALUE_FOCUS);
            }
        }
        let track = Rect(344, 96, 3, ROWS as i32 * 40 - 4);
        p.round_rect(track, 1, GROOVE);
        let thumb = track.3 * ROWS as i32 / items.len() as i32;
        let pos = track.1 + (track.3 - thumb) * start as i32 / (items.len() - ROWS) as i32;
        p.round_rect(Rect(343, pos, 5, thumb), 2, INK3);
        super::components::key_hints(p, 784, 58, &[("Select", "Add"), ("Esc", "Back")]);
        if let Some(Item::AddModule(id)) = active {
            p.text_in(Face::Bold, 372, 96, 24, &self.route_name(id), INK);
            p.fit_in(
                Face::Condensed,
                372,
                132,
                16,
                412,
                &self.node_subtitle(&g, id),
                BLUE,
            );
            p.text_in(
                Face::Condensed,
                372,
                162,
                16,
                "Not connected; keeps its settings",
                INK2,
            );
            return;
        }
        let program = crate::numberz::program(draft.program);
        p.text_in(
            Face::Bold,
            372,
            96,
            24,
            &format!("{} · {}", crate::audio_graph::fv1_name(next), program.name),
            INK,
        );
        p.text_in(Face::Condensed, 372, 132, 16, &program.bank, BLUE);
        p.text_right(
            Face::Condensed,
            784,
            132,
            16,
            &format!("{:02} / {}", draft.program + 1, programs.len()),
            INK3,
        );
        let mut y = 162;
        let mut line = String::new();
        for word in program.description.split_whitespace() {
            let next = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if p.width_in(Face::Condensed, &next, 16) > 404. && y < 234 {
                p.text_in(Face::Condensed, 372, y, 16, &line, INK2);
                y += 24;
                line = word.to_string();
            } else {
                line = next;
            }
        }
        p.text_in(Face::Condensed, 372, y, 16, &line, INK2);
        // The new instance's controls at the program's defaults, with the
        // faders they take on its face: Sides, Tilt, Curve, then Mix on A.
        p.rect(Rect(372, 286, 412, 1), RULE);
        p.text_in(Face::Condensed, 372, 296, 13, "Starts at", CONTROL_LABEL);
        let mix = crate::post_fx::Bank::default()
            .get(crate::numberz::CONTROLS[3])
            .unwrap_or(0.);
        for k in 0..4 {
            let cx = [418., 516., 614., 730.][k];
            let value = if k < 3 {
                program.defaults[k] * 100.
            } else {
                mix
            };
            let index = self.setting_index(crate::numberz::CONTROLS[k]);
            knob(
                p,
                Knob {
                    caption_width: 0.,
                    x: cx,
                    y: 352.,
                    r: 13.,
                    base: self.range_fraction(LiveTarget::Setting(index), value),
                    live: None,
                    zero: None,
                    label: "",
                    value: "",
                    unit: "",
                    value_color: INK,
                    arcs: vec![],
                    focus: None,
                    legend: "",
                },
            );
            let label = if k < 3 {
                program.labels[k].split(" (").next().unwrap_or_default()
            } else {
                "Mix"
            };
            // Name, then its physical fader beneath: long program names
            // never run into the next control.
            let size = [13, 11]
                .into_iter()
                .find(|s| p.width_in(Face::Condensed, label, *s) <= 92.)
                .unwrap_or(11);
            control_caption(p, cx, 368., size, label, None, CONTROL_LABEL);
            let hint = ["Sides", "Tilt", "Curve", "A"][k];
            let w = p.width_in(Face::Condensed, hint, 13);
            p.text_in(
                Face::Condensed,
                (cx - w / 2.) as i32,
                386,
                13,
                hint,
                CONTROL_LEGEND,
            );
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::panel_tests::Panel;
    use super::super::patch_menu::tests::focus;
    use super::*;
    fn routing() -> Panel {
        let mut p = super::super::patch_menu::tests::modules();
        super::super::patch_menu::tests::open(&mut p, 11);
        p
    }
    fn stereo_at(gain: f32) -> Vec<(u32, u32, f32)> {
        vec![(0, 0, gain), (1, 1, gain)]
    }
    /// From Routing: Connect existing, + New FX, its first program. The
    /// new FX is left unconnected and selected in Connect existing.
    pub(in crate::app) fn place_unconnected(p: &mut Panel) {
        focus(p, Item::Chain(5));
        p.events(&[(7, 0)]);
        focus(p, Item::AudioAdd);
        p.events(&[(7, 0), (7, 0)]);
    }
    /// From the Routing page: open a station's actions and its picker.
    pub(in crate::app) fn pick(p: &mut Panel, station: u32, action: usize) {
        focus(p, Item::AudioNode(station));
        p.events(&[(7, 0)]);
        focus(p, Item::AudioDetail(action));
        p.events(&[(7, 0)]);
    }

    #[test]
    fn picker_browses_and_escapes_without_writes() {
        let mut p = routing();
        let before = p.app.shared.clone();
        pick(&mut p, 4, 6);
        assert_eq!(
            p.app.add_title(p.app.audio_ui.add.unwrap()),
            "Add after Bands"
        );
        assert_eq!(
            p.app.patch_active(),
            Item::AddModule(2),
            "unused Resonate 2 comes first"
        );
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.app.render(&mut p.painter);
            p.painter
                .png(&std::path::PathBuf::from(dir).join("add-after-bands.png"))
                .unwrap();
        }
        p.events(&[(5, 2)]);
        assert_eq!(p.app.audio_ui.add.unwrap().program, 1, "Cedar Room shows");
        assert_eq!(p.app.shared.graph, before.graph, "browsing writes nothing");
        p.events(&[(14, 0)]);
        assert_eq!(p.app.audio_ui.add, None);
        assert_eq!(p.app.patch_active(), Item::AudioDetail(6));
        assert_eq!(p.app.audio_ui.module, Some(4));
        p.events(&[(14, 0)]);
        assert_eq!(
            p.app.patch_active(),
            Item::ChainButton(4),
            "Escape returns to Bands' face"
        );
        p.events(&[(14, 0)]);
        assert_eq!(p.app.shared, before);
        assert!(
            !p.app.audio_items().contains(&Item::Chain(4)),
            "nothing to revert"
        );
    }

    /// Tiles drawn on Routing never share pixels, whatever was added.
    fn tiles_are_separate(p: &mut Panel, label: &str) {
        p.app.render(&mut p.painter);
        let tiles: Vec<Rect> = p
            .app
            .hits
            .iter()
            .filter(|h| matches!(h.a, Action::PatchItem(Item::AudioNode(_))))
            .map(|h| h.r)
            .collect();
        for (n, a) in tiles.iter().enumerate() {
            for b in &tiles[n + 1..] {
                let o = a.intersection(*b);
                assert!(o.2 <= 0 || o.3 <= 0, "{label}: {a:?} overlaps {b:?}");
            }
        }
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.painter
                .png(&std::path::PathBuf::from(dir).join(format!("{label}.png")))
                .unwrap();
        }
    }
    #[test]
    fn added_modules_stay_readable_on_routing() {
        for (action, label) in [(6, "after"), (7, "beside")] {
            let mut p = routing();
            pick(&mut p, 6, action);
            focus(&mut p, Item::AddProgram(1));
            p.events(&[(7, 0)]);
            tiles_are_separate(&mut p, &format!("routing-{label}-fx1"));
            focus(&mut p, Item::AudioNode(6));
            tiles_are_separate(&mut p, &format!("routing-{label}-fx1-focus"));
        }
    }

    #[test]
    fn after_beside_before_and_take_out_write_the_chain_and_revert_restores_it() {
        let mut p = routing();
        assert!(
            p.app.shared.graph.is_none(),
            "the default patch plays the fixed chain"
        );
        let original = p.app.shared.clone();
        let fixed = p.app.audio_graph();
        // Beside FX 1: Grime feeds a new branch into Delay at FX 1's level.
        pick(&mut p, 6, 7);
        focus(&mut p, Item::AddProgram(1));
        p.events(&[(7, 0)]);
        let g = p.app.audio_graph();
        assert!(g.enabled, "adding edits the audible chain");
        assert_eq!(g.numberz[0].id, 9);
        assert_eq!(g.numberz[0].bank.get(crate::numberz::PROGRAM), Some(1.));
        assert_eq!(
            g.numberz[0].bank.get("post_numberz_enabled"),
            Some(1.),
            "an added module plays"
        );
        assert_eq!(g.pair_routes(5, 9), stereo_at(1.));
        assert_eq!(
            g.pair_routes(9, 7),
            stereo_at(0.5),
            "the new parallel branch starts at 50%"
        );
        for (s, d) in [(5, 6), (6, 7)] {
            assert_eq!(g.pair_routes(s, d), fixed.pair_routes(s, d), "{s}->{d}");
        }
        assert_eq!(p.app.patch_active(), Item::AudioNode(9));
        assert_eq!(p.app.audio_ui.module, None, "back on the chain");
        assert!(
            p.app.audio_items().contains(&Item::Chain(4)),
            "Revert shows"
        );
        // A custom FX 2 -> Delay output moves after FX 3 exactly.
        let mut shared = p.app.shared.clone();
        let custom = vec![(0, 0, 0.6), (0, 1, -0.3), (1, 1, 0.7)];
        shared.graph.as_mut().unwrap().replace_pair(9, 7, &custom);
        p.app.write_shared(shared);
        let before = p.app.audio_graph();
        p.events(&[(7, 0)]);
        focus(&mut p, Item::AudioDetail(6));
        p.events(&[(7, 0)]);
        focus(&mut p, Item::AddProgram(1));
        p.events(&[(7, 0)]);
        let g = p.app.audio_graph();
        assert!(g.pair_routes(9, 7).is_empty());
        assert_eq!(g.pair_routes(9, 10), stereo_at(1.));
        assert_eq!(g.pair_routes(10, 7), custom, "custom routes move unchanged");
        assert_eq!(g.pair_routes(5, 9), before.pair_routes(5, 9));
        assert_eq!(
            p.app
                .plugins()
                .into_iter()
                .map(|q| q.name())
                .filter(|n| n.starts_with("FX "))
                .collect::<Vec<_>>(),
            ["FX 1", "FX 2", "FX 3"]
        );
        // Take FX 3 out: FX 2 joins Delay with the same custom routes.
        p.events(&[(7, 0)]);
        focus(&mut p, Item::AudioDetail(8));
        p.events(&[(7, 0)]);
        let g = p.app.audio_graph();
        assert_eq!(g.pair_routes(9, 7), custom);
        assert!(g.numberz.iter().any(|n| n.id == 10), "FX 3 is kept");
        assert_eq!(p.app.patch_active(), Item::AudioNode(7));
        // The header adds before Out; an unconnected module is offered first.
        focus(&mut p, Item::AudioAdd);
        p.events(&[(7, 0)]);
        assert_eq!(p.app.patch_active(), Item::AddModule(2));
        focus(&mut p, Item::AddModule(10));
        p.events(&[(7, 0)]);
        let g = p.app.audio_graph();
        assert_eq!(g.pair_routes(8, 10), stereo_at(1.));
        assert_eq!(g.pair_routes(10, 0), stereo_at(1.));
        let recalled =
            crate::resonator::Shared::recall(&p.app.shared.encode(), &Default::default()).unwrap();
        assert_eq!(recalled, p.app.shared, "saved and reopened identically");
        focus(&mut p, Item::Chain(4));
        p.events(&[(7, 0)]);
        let g = p.app.shared.graph.as_ref().unwrap();
        assert!(!g.enabled && g.numberz.is_empty(), "the fixed chain again");
        assert_eq!(p.app.shared.post, original.post);
        assert!(!p.app.audio_items().contains(&Item::Chain(4)));
    }
}
