//! Connect the existing views to the instrument controller. No demo mutation runs
//! for an instrument action: errors stay visible and the next frame uses readback.
use super::*;
use crate::device::{
    self,
    storage::{self, Result},
    Device,
};
const VOICE_KEYS: [(&str, &str); 4] = [
    ("voice1_pitch", "voice1_volume"),
    ("voice2_pitch", "voice2_volume"),
    ("voice3_pitch", "voice3_volume"),
    ("voice4_pitch", "voice4_volume"),
];
fn view_value(values: &mut HashMap<String, f32>, key: &str, value: f32) {
    if let Some(old) = values.get_mut(key) {
        *old = value;
    } else {
        values.insert(key.into(), value);
    }
}

struct PatchSource<'a> {
    state: &'a device::abi::Ipc,
    document: &'a storage::Document,
    macros: &'a crate::macros::Bank,
    dirty: bool,
    normalize: bool,
    voice_pitch: [f32; 4],
    voice_volume: [f32; 4],
}
fn project_patch(catalog: &[Setting], source: PatchSource<'_>) -> Patch {
    let state = source.state;
    let doc = source.document;
    let mut values = HashMap::new();
    for s in catalog {
        if let Some(v) = device::bindings::patch(&s.id).and_then(|b| b.read(state)) {
            values.insert(s.id.clone(), v);
        }
    }
    values.insert("sample_size".into(), doc.number("samplesize").unwrap_or(0.));
    values.insert("normalize".into(), f32::from(source.normalize));
    for n in 0..12 {
        values.insert(format!("scale{n}"), state.western_scale[n] as f32);
    }
    for (n, (pitch, volume)) in VOICE_KEYS.iter().enumerate() {
        values.insert((*pitch).into(), source.voice_pitch[n]);
        values.insert((*volume).into(), source.voice_volume[n]);
    }
    for id in ["direction", "pan"] {
        values.insert(
            id.into(),
            device::bindings::patch(id).unwrap().read(state).unwrap(),
        );
    }
    Patch {
        name: doc.text("name").into(),
        sample: doc.text("sample").into(),
        params: device::bindings::params(state),
        values,
        routes: std::array::from_fn(|r| std::array::from_fn(|c| state.mod_matrix[r * 11 + c])),
        lfo_destinations: [state.lfo1dest, state.lfo2dest].map(|dest| {
            usize::try_from(dest)
                .ok()
                .filter(|&dest| dest < catalog::DESTINATIONS.len())
        }),
        cv_destinations: [state.cv1dest, state.cv2dest].map(|dest| {
            usize::try_from(dest)
                .ok()
                .filter(|&dest| dest < catalog::DESTINATIONS.len())
        }),
        macros: source.macros.clone(),
        dirty: source.dirty,
    }
}

#[cfg(test)]
mod projection_tests {
    use super::*;
    #[test]
    fn native_patch_projection_preserves_metadata_routes_macros_and_live_voice_updates() {
        // Typed native-format data, not a Device or native-engine substitute.
        let mut document = storage::Document::defaults("patch");
        document.put("name", "Inactive preset");
        document.put("sample", "new sample.wav");
        document.put("samplesize", 9.25);
        let mut state = document.ipc().unwrap();
        state.sample_pos = 0.125;
        state.grain_size = 0.0123;
        state.mod_matrix[98] = -0.73;
        state.lfo1dest = 7;
        state.cv2dest = 3;
        state.western_scale[11] = 0;
        let mut bank = crate::macros::Bank::default();
        bank.0[2].value = 37.;
        bank.0[2].lfo.seed = 419;
        let mut patch = project_patch(
            &catalog::catalog(),
            PatchSource {
                state: &state,
                document: &document,
                macros: &bank,
                dirty: true,
                normalize: false,
                voice_pitch: [61., 62., 63., 64.],
                voice_volume: [11., 22., 33., 44.],
            },
        );
        assert_eq!(patch.name, "Inactive preset");
        assert_eq!(patch.sample, "new sample.wav");
        assert_eq!(patch.values["sample_size"], 9.25);
        assert_eq!(patch.values["normalize"], 0.);
        assert_eq!(patch.values["scale11"], 0.);
        assert_eq!(patch.params[0], 12.5);
        assert!((patch.params[1] - 12.3).abs() < 0.0001);
        assert_eq!(patch.routes[8][10], -0.73);
        assert_eq!(patch.lfo_destinations[0], Some(7));
        assert_eq!(patch.cv_destinations[1], Some(3));
        assert_eq!(patch.macros, bank);
        assert!(patch.dirty);
        let key_addresses: Vec<_> = VOICE_KEYS
            .iter()
            .flat_map(|(a, b)| [a, b])
            .map(|id| patch.values.get_key_value(*id).unwrap().0.as_ptr())
            .collect();
        for frame in 0..10 {
            for (n, (pitch, volume)) in VOICE_KEYS.iter().enumerate() {
                view_value(&mut patch.values, pitch, (frame * 10 + n) as f32);
                view_value(&mut patch.values, volume, (frame + n) as f32);
            }
        }
        for (i, key) in VOICE_KEYS.iter().flat_map(|(a, b)| [a, b]).enumerate() {
            assert_eq!(
                patch.values.get_key_value(*key).unwrap().0.as_ptr(),
                key_addresses[i],
                "unchanged voice keys must not be reallocated"
            );
        }
        assert_eq!(patch.values["voice4_pitch"], 93.);
        assert_eq!(patch.values["voice4_volume"], 12.);
        assert_eq!(patch.macros, bank);
    }
}

impl App {
    pub(super) fn sync_device_view(&mut self) {
        let Some(d) = self.device.as_ref() else {
            return;
        };
        let revisions = d.view_revisions();
        let seen = self.device_view;
        if seen.is_none_or(|old| old.shared != revisions.shared) {
            self.shared.clone_from(&d.shared);
        }
        if seen.is_none_or(|old| old.shared != revisions.shared || old.system != revisions.system) {
            self.shared_edited = d.shared_edited();
        }
        for i in 0..32 {
            let state = &d.states[i];
            let doc = &d.documents[i];
            if seen.is_some_and(|old| old.patches[i] == revisions.patches[i]) {
                continue;
            }
            self.patches[i] = project_patch(
                &self.catalog,
                PatchSource {
                    state,
                    document: doc,
                    macros: &d.macros[i],
                    dirty: d.dirty[i],
                    normalize: d.normalize,
                    voice_pitch: d.voice_pitch,
                    voice_volume: d.voice_volume,
                },
            );
        }
        if seen.is_none_or(|old| old.normalize != revisions.normalize) {
            for patch in &mut self.patches {
                view_value(&mut patch.values, "normalize", f32::from(d.normalize));
            }
        }
        if seen.is_none_or(|old| old.system != revisions.system) {
            for s in &self.catalog {
                if let Some((key, scale)) = device::bindings::system(&s.id) {
                    self.system.insert(
                        s.id.clone(),
                        d.system.number(key).unwrap_or(s.default / scale) * scale,
                    );
                }
            }
            self.system
                .insert("samba".into(), d.system.number("samba").unwrap_or(0.));
        }
        view_value(&mut self.system, "matrix_mode", f32::from(d.matrix_mode()));
        self.snapshot = d.performance.current;
        self.snapshots = std::array::from_fn(|i| {
            let m = &d.performance.multis[i];
            (
                m.patchnums.map(|i| i.max(0) as usize),
                m.partenables.map(|i| i != 0),
                m.part_volumes.map(|v| v * 100.),
            )
        });
        (self.parts, self.enabled, self.volumes) = self.snapshots[self.snapshot];
        self.part = d.part();
        let focused = d.slot();
        for (n, (pitch, volume)) in VOICE_KEYS.iter().enumerate() {
            view_value(&mut self.patches[focused].values, pitch, d.voice_pitch[n]);
            view_value(&mut self.patches[focused].values, volume, d.voice_volume[n]);
        }
        d.performance
            .document
            .text("name")
            .clone_into(&mut self.performance);
        self.performance_slot = d.performance_slot;
        self.playing = d.playing;
        self.shift = d.shift;
        self.recording = d.recording;
        self.aux_recording = d.auxiliary_active();
        if seen.is_none_or(|old| old.files != revisions.files) {
            self.directory = d.directory.display().to_string();
            self.files.clone_from(&d.files);
            self.clipboard = d
                .clipboard
                .iter()
                .map(|path| {
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
        }
        self.device_view = Some(revisions);
        if self.metadata_sync.elapsed() >= Duration::from_secs(1) {
            self.usb_mounted = d.location(1).is_ok();
            self.metadata_sync = Instant::now();
        }
        self.settle_voice_focus();
    }
    /// A Play voice's level exists only while it sounds (set_voice_vol gates
    /// on playing_notes). The desktop demo has no voices to play: always on.
    pub(super) fn voice_level_active(&self, voice: usize) -> bool {
        #[cfg(test)]
        if let Some(playing) = self.test_voices_playing {
            return playing[voice];
        }
        self.device.as_ref().is_none_or(|d| d.voice_playing(voice))
    }
    /// A Level that stops being editable hands focus to its voice's Pitch.
    pub(super) fn settle_voice_focus(&mut self) {
        if !self.in_patch_root() || self.patch_ui.page != super::patch_root::VOICES {
            return;
        }
        // The stored focus, not the resolved one: once the Level leaves the
        // stops, page_focus would already fall to the next voice's Pitch.
        let stored = self.stored_page_focus(super::patch_root::VOICES);
        for voice in 0..4 {
            let level = self.setting_index(&format!("voice{}_volume", voice + 1));
            if stored == Some(super::patch_root::Item::Setting(level))
                && !self.voice_level_active(voice)
            {
                if matches!(self.live, Some(LiveEdit { target: LiveTarget::Setting(i), .. }) if i == level)
                {
                    self.live = None;
                }
                let pitch = self.setting_index(&format!("voice{}_pitch", voice + 1));
                self.set_page_focus(super::patch_root::Item::Setting(pitch));
            }
        }
    }
    pub(super) fn refresh_performance_list(&mut self) {
        if let Some(d) = &self.device {
            self.performance_library = d
                .performance_paths
                .iter()
                .enumerate()
                .map(|(i, path)| {
                    // Named as it loads: values the load repairs keep the name.
                    let name = storage::Performance::parse(&path.join("performance.grm"))
                        .map(|p| p.document.text("name").to_string())
                        .unwrap_or_else(|_| format!("Empty {:02}", i + 1));
                    (name, vec![])
                })
                .collect();
        }
    }
    /// Show what the last load replaced, as stock's popups do, and log each line.
    pub(super) fn show_load_notices(&mut self) {
        let Some(notices) = self.device.as_mut().map(|d| std::mem::take(&mut d.notices)) else {
            return;
        };
        for notice in &notices {
            eprintln!("GR-1 load: {notice}");
        }
        if let Some(first) = notices.first() {
            // The count leads: the main face shows two short lines.
            let count = match notices.len() {
                1 => "1 repair".to_string(),
                n => format!("{n} repairs"),
            };
            self.error(&format!("{count}. {first}"));
            // Longer than other notices: it may appear while nobody looks.
            self.toast_until = Instant::now() + Duration::from_secs(15);
        }
    }
    pub(super) fn device_result<T>(&mut self, result: Result<T>) -> Option<T> {
        match result {
            Ok(v) => {
                self.sync_device_view();
                self.show_load_notices();
                Some(v)
            }
            Err(e) => {
                // A failed load's replacements are logged, not shown later.
                for notice in self
                    .device
                    .as_mut()
                    .map(|d| std::mem::take(&mut d.notices))
                    .unwrap_or_default()
                {
                    eprintln!("GR-1 load: {notice}");
                }
                eprintln!("GR-1: {e}");
                self.notify(&e);
                None
            }
        }
    }
    pub(super) fn device_set(&mut self, index: usize, value: f32) -> bool {
        let id = self.catalog[index].id.clone();
        if self.set_instance_value(&id, value) {
            return true;
        }
        let id = &id;
        if crate::motion::supports(id)
            || crate::resonator::supports(id)
            || crate::post_fx::supports(id)
        {
            let mut shared = self.shared.clone();
            let result = if crate::motion::supports(id) {
                shared.motion.set(id, value)
            } else if crate::post_fx::supports(id) {
                shared.post.set(id, value)
            } else {
                shared.sound.set(id, value)
            };
            match result {
                Ok(()) => self.write_shared(shared),
                Err(e) => self.notify(&e),
            }
            return true;
        }
        if let Some(d) = &mut self.device {
            let result = d.setting(&self.catalog[index].id, value);
            self.device_result(result);
            true
        } else {
            false
        }
    }
    pub(super) fn device_live(&mut self, target: LiveTarget, value: f32) -> bool {
        if let LiveTarget::Setting(i) = target {
            if crate::resonator::supports(&self.catalog[i].id)
                || crate::motion::supports(&self.catalog[i].id)
                || crate::post_fx::supports(&self.catalog[i].id)
            {
                return self.device_set(i, value);
            }
        }
        let Some(d) = &mut self.device else {
            return false;
        };
        let result = match target {
            LiveTarget::Param(i, alt) => d.param(i, alt, value),
            LiveTarget::Setting(i) => d.setting(&self.catalog[i].id, value),
            LiveTarget::Route(r, c) => d.route(r, c, value),
            LiveTarget::PartVolume(i) => d.part_volume(i, value / 100.),
        };
        self.device_result(result);
        true
    }
    pub(super) fn device_action(&mut self, a: &Action) -> bool {
        let Some(mut d) = self.device.take() else {
            return false;
        };
        let mut consumed = true;
        // Only this action's part edits owe notifications.
        d.part_echo.clear();
        let result: Result<()> = (|| {
            match a {
                Action::Part(i) | Action::EditVolume(i) => {
                    d.multi(|m| m.stencilnr_in_focus = *i as i32)?;
                    self.live = None;
                    if matches!(a, Action::EditVolume(_)) {
                        consumed = false;
                    }
                }
                Action::Play => d.play(),
                Action::Shift => {
                    self.latched = !self.shift;
                    d.shift(self.latched);
                }
                Action::Save => {
                    self.live = None;
                    d.save_patch()?;
                    self.notify("Patch saved");
                }
                Action::Preset(i) => {
                    let current = &d.performance.multis[d.performance.current];
                    let other = current.patchnums.iter().position(|n| *n == *i as i32);
                    d.multi(|m| {
                        if let Some(part) = other {
                            m.stencilnr_in_focus = part as i32
                        } else {
                            m.patchnums[m.stencilnr_in_focus as usize] = *i as i32
                        }
                    })?;
                    self.live = None;
                }
                Action::PartEnable(i) => d.multi(|m| crate::device::toggle_part(m, *i))?,
                Action::Snapshot(i) => {
                    d.select_multi(*i)?;
                    self.live = None;
                }
                Action::ChooseSlot(i) => {
                    if let Some(Modal::Slots { operation, .. }) = self.modal.take() {
                        if operation == "assign_part" {
                            d.multi(|m| m.patchnums[m.stencilnr_in_focus as usize] = *i as i32)?;
                        } else if operation == "load_patch" {
                            let path =
                                d.performance_paths[d.performance_slot].join(format!("{i:03}"));
                            d.load_patch(&path, d.slot())?;
                        } else {
                            d.copy(operation, *i)?;
                        }
                    }
                }
                _ => consumed = false,
            }
            Ok(())
        })();
        // What the engine will report for the part calls that ran (enable,
        // disable, focus), including a refused or partial change. It queues
        // after anything still owed for an earlier change.
        self.engine_echo.append(&mut d.part_echo);
        self.device = Some(d);
        self.device_result(result);
        consumed
    }
    /// The engine's own notifications for a part change this host made are
    /// readback, not the player's preset button: skip their navigation.
    pub(super) fn consume_engine_echo(&mut self, event: &device::native::PanelEvent) -> bool {
        crate::device::consume_echo(&mut self.engine_echo, event.action, event.value)
    }
    pub(super) fn device_operation(&mut self, op: &'static str) -> bool {
        let Some(mut d) = self.device.take() else {
            return false;
        };
        let mut consumed = true;
        let result: Result<()> = (|| {
            match op {
                "record" => d.record(self.recording.is_none())?,
                "stop_record" => d.record(false)?,
                "aux" => d.aux(!d.auxiliary_active()),
                "save_perf" => {
                    if self.selected_performance != d.performance_slot || d.imported() {
                        self.modal = Some(Modal::Confirm("save_perf_as"));
                    } else {
                        d.save_performance(d.performance_slot)?;
                        self.notify("Performance saved");
                    }
                }
                "update" => self.notify(
                    "Firmware 3.4.4 target. Use the prepared stock update/recovery procedure.",
                ),
                _ => consumed = false,
            }
            Ok(())
        })();
        self.device = Some(d);
        self.device_result(result);
        if op == "save_perf" {
            self.refresh_performance_list();
        }
        consumed
    }
    /// The device operation behind a confirmed verb; None without a device.
    pub(super) fn run_device_op(&mut self, op: &str) -> Option<Result<()>> {
        let mut d = self.device.take()?;
        let slot = self.selected_performance;
        let result: Result<()> = (|| {
            match op {
                "clear_sample" => d.clear(true)?,
                "clear_patch" => d.clear(false)?,
                "revert_patch" => d.revert()?,
                "init_perf" => d.initialize_performance()?,
                "save_perf_as" => d.save_performance(slot)?,
                "load_perf" => d.load_performance(slot)?,
                "copy_all" | "template_all" => {
                    let source = d.slot();
                    for i in 0..32 {
                        if i != source {
                            d.copy(op, i)?;
                        }
                    }
                }
                "factory" => d.reset_settings()?,
                "shutdown" => d.shutdown()?,
                "unmount" => d.unmount()?,
                _ => return Err(format!("Unknown operation: {op}")),
            }
            Ok(())
        })();
        self.device = Some(d);
        if op == "unmount" {
            let d = self.device.as_ref().unwrap();
            let internal = d.layout.internal();
            let job = result.is_ok().then(|| d.start_listing(internal.clone()));
            return Some(self.complete_unmount(
                result,
                internal.to_string_lossy().into_owned(),
                job,
            ));
        }
        Some(result)
    }
    pub(super) fn device_confirm(&mut self, op: &str) -> bool {
        let Some(result) = self.run_device_op(op) else {
            return false;
        };
        if result.is_ok() {
            match op {
                "save_perf_as" => self.notify("Performance saved"),
                "load_perf" => self.notify("Performance loaded"),
                _ => {}
            }
        }
        self.device_result(result);
        self.refresh_performance_list();
        true
    }
    /// The engine screen id for the current interface state .
    pub(super) fn screen_id(&self) -> i32 {
        if let Some(screen) = self.overlay_screen_id() {
            screen
        } else if self.perf_active() {
            perf_root::SCREEN_ID
        } else if self.panel_sidebar && self.menu_root == 1 {
            3
        } else {
            match self.tab {
                0 => 0,
                1 | 2 => 4,
                3 => 3,
                4 | 5 => 5,
                _ => 0,
            }
        }
    }
    pub(super) fn device_context(&mut self) {
        self.assignment_context();
        let screen = self.screen_id();
        self.screen_sent = Some(screen);
        if let Some(d) = &mut self.device {
            d.screen(screen);
        }
    }
    pub(super) fn poll_device(&mut self, painter: &mut Painter) {
        let Some(d) = &mut self.device else { return };
        let started = Instant::now();
        let events = d.poll();
        self.native_poll_time = started.elapsed();
        let sync_started = Instant::now();
        let Some(events) = self.device_result(events) else {
            return;
        };
        if events
            .iter()
            .any(|e| matches!(e.action, 1 | 2 | 5 | 7..=16 | 20..=22 | 24))
        {
            self.input_received = Some(started);
        }
        if events.iter().any(|e| matches!(e.action, 10 | 27)) {
            self.assignment_invalidate();
        }
        self.poll_assignment();
        self.dispatch_panel_events(painter, events);
        self.run_due_preview();
        self.device_context();
        self.view_sync_time = sync_started.elapsed();
    }
    pub(super) fn dispatch_panel_events(
        &mut self,
        painter: &mut Painter,
        events: Vec<device::native::PanelEvent>,
    ) {
        // Recall can change DEST without a press, including reloading the
        // same preset. Re-base the readout after the already-synced snapshot.
        if events.iter().any(|event| matches!(event.action, 10 | 27)) {
            self.assignment_invalidate();
            self.touch = status::Touch::default();
            self.comparison = None;
            self.macros_ui.grab = None;
        }
        // Every event in one poll was emitted under the screen set before it.
        let arrival = self.arrival_screen();
        if !events.is_empty() {
            self.panel_batch += 1;
        }
        // Holding Shift selects the focused Files row .
        self.perf_shift_edge();
        for event in events {
            let nes_before = (self.panel_trace && self.nes_active()).then(|| self.trace_state());
            if self.nes_panel_event(&event) {
                if let Some(before) = nes_before {
                    self.trace_panel_event(&event, arrival, &before);
                }
                continue;
            }
            // Rack detents use canonical item/depth state; streamed native
            // notifications between them do not consume layout. Paint once
            // after the batch, or before a subsequent layout-consuming action.
            let rack_turn = matches!(event.action, 5 | 8 | 9 | 11 | 16)
                && self.in_patch_root()
                && self.patch_ui.page == super::patch_root::RESONATOR
                && self.motion_ui.view == 3
                && self.modal.is_none()
                && !self.overlay_active();
            if !rack_turn
                && (self.navigation_dirty || self.rendered_context != self.focus_context())
            {
                self.render(painter);
            }
            let before = self.panel_trace.then(|| self.trace_state());
            self.handle_panel_event(&event);
            if let Some(before) = before {
                self.trace_panel_event(&event, arrival, &before);
            }
        }
        self.device_context();
    }
    fn arrival_screen(&self) -> Option<i32> {
        match &self.device {
            Some(d) => d.screen_id(),
            None => self.screen_sent,
        }
    }
    fn trace_state(&self) -> String {
        format!(
            "ctx={} focus={} live={}",
            self.focus_context(),
            // The Patch root names its focus in the context.
            self.focus_target
                .as_ref()
                .filter(|_| !self.in_patch_root())
                .map_or("-".into(), |a| format!("{a:?}").replace(' ', "")),
            u8::from(self.live.is_some())
        )
    }
    /// One line per received panel event (GR1_UI_PANEL_TRACE=1): its id, name
    /// and value, the screen id under which it arrived, the engine's Shift
    /// flags at that poll, and the interface state before and after it.
    fn trace_panel_event(
        &mut self,
        event: &device::native::PanelEvent,
        arrival: Option<i32>,
        before: &str,
    ) {
        self.panel_seq += 1;
        // WIN_NOTIFY, UPDATE_PATCH, UPDATE_MOD and CONTROL_NAME stream at
        // frame rate or faster: print the first of each in a run, then their
        // counts when another event arrives.
        if STREAMING.contains(&event.action) {
            match self.trace_run.iter_mut().find(|(a, _)| *a == event.action) {
                Some((_, count)) => {
                    *count += 1;
                    return;
                }
                None => self.trace_run.push((event.action, 0)),
            }
        } else {
            self.flush_trace_run();
        }
        let (shift, explicit) = match &self.device {
            Some(d) => (
                u8::from(d.shift).to_string(),
                u8::from(d.shift_explicit).to_string(),
            ),
            None => (u8::from(self.shift).to_string(), "-".into()),
        };
        let mut line = format!(
            "[gr1-panel] t={:.3} batch={} seq={} event={} {} value={}",
            self.demo_started.elapsed().as_secs_f64(),
            self.panel_batch,
            self.panel_seq,
            event.action,
            event_name(event.action),
            event.value
        );
        if event.action == 5 {
            line += &format!(" delta={}", encoder_delta(event.value));
        }
        if let Some(text) = &event.text {
            line += &format!(" text={text:?}");
        }
        line += &format!(
            " screen={} shift={shift} explicit={explicit} | {before} -> {} next_screen={}",
            arrival.map_or("-".into(), |s| s.to_string()),
            self.trace_state(),
            self.screen_id()
        );
        self.emit_trace(line);
    }
    fn flush_trace_run(&mut self) {
        let repeats: Vec<String> = self
            .trace_run
            .drain(..)
            .filter(|(_, count)| *count > 0)
            .map(|(action, count)| format!("{action} {} x{count}", event_name(action)))
            .collect();
        if !repeats.is_empty() {
            let line = format!(
                "[gr1-panel] t={:.3} repeated {}",
                self.demo_started.elapsed().as_secs_f64(),
                repeats.join(", ")
            );
            self.emit_trace(line);
        }
    }
    /// Keyboard input from SDL, which does not pass through the panel stream.
    pub(super) fn trace_sdl(&mut self, what: &str) {
        if self.panel_trace {
            let line = format!(
                "[gr1-panel] t={:.3} sdl {what} screen={} | {}",
                self.demo_started.elapsed().as_secs_f64(),
                self.arrival_screen().map_or("-".into(), |s| s.to_string()),
                self.trace_state()
            );
            self.emit_trace(line);
        }
    }
    fn emit_trace(&mut self, line: String) {
        eprintln!("{line}");
        #[cfg(test)]
        self.panel_trace_lines.push(line);
    }
    pub(super) fn handle_panel_event(&mut self, event: &device::native::PanelEvent) {
        if self.consume_engine_echo(event) {
            return;
        }
        if event.action == 14 && self.shift {
            self.exit_to_waveform();
            return;
        }
        // Raw Escape may arrive before its GUI FIFO report. Consume that
        // report even if another button has since changed the visible root.
        if event.action == 14 && self.consume_assignment_escape() {
            return;
        }
        if event.action == 14 && self.cancel_resonate_performance() {
            return;
        }
        if self.files_ui.listing.is_some() {
            match event.action {
                14 => {
                    self.cancel_listing();
                    return;
                }
                6 | 10 | 12 | 13 | 15 | 33..=35 => {
                    self.cancel_listing();
                }
                1..=5 | 7 | 19 | 22 | 28 | 29 => return,
                _ => {}
            }
        }
        let had_overlay = self.overlay_active();
        if !had_overlay && self.perf_event(event) {
            return;
        }
        let sample_root = self.sample_root_active() && !self.overlay_active();
        self.sample_pre_event(event);
        // A panel verb or another root while a value is grabbed first keeps
        // the value, then acts .
        if self.in_patch_root() && matches!(event.action, 1..=4 | 12 | 15 | 18 | 19 | 29 | 32) {
            self.patch_keep();
        }
        let covered = self.overlay_active() || self.modal.is_some();
        if self.overlay_event(event) {
            return;
        }
        if event.action == 13 && (covered || self.tab != 1) {
            // Shift+Patch: direct access to the expanded instrument.
            self.open_patch_directory();
            return;
        }
        if sample_root && self.sample_event(event) {
            return;
        }
        if self.in_patch_root() && !matches!(event.action, 8..=11 | 16 | 20 | 21 | 23 | 25..=27) {
            // An error notice stays until the next input.
            self.clear_error();
        }
        if event.action == 14 && self.main_face.quick_focus.take().is_some() {
            self.assignment_input().status_focus(false);
            return;
        }
        if self.in_patch_root() && self.patch_event(event) {
            return;
        }
        match event.action {
            // A preset button inside a menu returns to the main screen, as
            // stock does; the engine selects the preset.
            10 if self.tab != 0 || self.modal.is_some() => self.action(Action::Nav(0)),
            19 => self.action(Action::Save),
            // A sample armed by Copy to preset pastes into the focused preset.
            3 | 4 if self.tab == 0 && self.modal.is_none() && self.copy_arm.is_some() => {
                self.paste_armed_sample()
            }
            // With Perf lit, Copy on the main screen copies the preset to all
            // (manual p.73); Shift+Copy copies its settings (the template).
            3 | 4 if self.tab == 0 && self.files_ui.lit == overlay::DataKind::Perf => {
                let source = self.parts[self.part];
                let all = !self.shift;
                self.perf_ask_copy_all(source, all);
            }
            3 | 4 => self.action(Action::Op("copy_patch")),
            5 => self.panel_turn(encoder_delta(event.value)),
            6 => self.action(Action::Nav(0)),
            7 => self.panel_press(),
            12 => self.open_perf_root(!had_overlay),
            13 => self.open_panel_menu(0),
            14 => self.back(),
            15 => self.open_sample_root(false),
            17 => {}
            18 => self.action(Action::Op("update")),
            21 | 23 => {
                // The engine counts the C string's terminating NUL in the length.
                if let Some(text) = event.text.as_deref().map(|t| t.trim_end_matches('\0')) {
                    if event.action == 23 {
                        // The input device the engine names, for the Record page.
                        self.sample_ui.input = Some(text.to_string());
                    }
                    // A control the engine names becomes the readout, not a notice.
                    match (event.action == 21)
                        .then(|| self.engine_control(text))
                        .flatten()
                    {
                        Some(target) => self.touched(target),
                        None => self.notify(text),
                    }
                }
            }
            22 => self.panel_slider(event.value),
            28 => self.action(Action::Op("unmount")),
            29 => self.action(Action::Op(match event.value {
                0 => "clear_sample",
                2 => "init_perf",
                _ => "clear_patch",
            })),
            30 => self.notify("Preset is already assigned to another part"),
            32 => self.action(Action::Op("factory")),
            _ => {}
        }
    }
}

/// Events the trace prints once per run (see trace_panel_event).
const STREAMING: [u8; 4] = [9, 11, 16, 21];

/// The engine's signed encoder decoding: values above 128 are negative.
pub(super) fn encoder_delta(value: u8) -> i32 {
    if value > 128 {
        value as i32 - 256
    } else {
        value as i32
    }
}

/// GUI event names from the pinned firmware.
pub(super) fn event_name(action: u8) -> &'static str {
    match action {
        0 => "NONE",
        1 => "LOAD",
        2 => "SAVE",
        3 => "PASTE",
        4 => "COPY",
        5 => "ENC_ROT",
        6 => "MAIN",
        7 => "ENC_PUSH",
        8 => "ADSR_NOTIFY",
        9 => "WIN_NOTIFY",
        10 => "SET_PRESET",
        11 => "UPDATE_PATCH",
        12 => "PERF_MENU",
        13 => "PATCH_MENU",
        14 => "ESC",
        15 => "SAMPLE_MENU",
        16 => "UPDATE_MOD",
        17 => "REC",
        18 => "UPDATE_FW",
        19 => "QUICKSAVE",
        20 => "UPDATE_PARAM",
        21 => "CONTROL_NAME",
        22 => "SLIDER_WIDGET",
        23 => "CARD_NAME",
        24 => "NOTEON",
        25 => "SET_MULTIDISPLAY",
        26 => "SET_PARTFOCUS",
        27 => "SOFTSET_PRESET",
        28 => "UNMOUNT",
        29 => "KILL",
        30 => "DUPLICATE",
        31 => "SHIFT",
        32 => "FACTORY_RESET",
        33 => "SAMPLE_BTN",
        34 => "PATCH_BTN",
        35 => "PERF_BTN",
        36 => "SCREENSHOT",
        _ => "UNKNOWN",
    }
}

pub(super) fn command_line(args: &[String]) -> Result<Option<Device>> {
    let value = |flag: &str| -> Result<Option<&str>> {
        args.iter()
            .position(|a| a == flag)
            .map(|i| {
                args.get(i + 1)
                    .map(String::as_str)
                    .ok_or_else(|| format!("{flag} needs a path"))
            })
            .transpose()
    };
    let library = value("--engine")?.map(std::path::PathBuf::from).unwrap_or(
        std::env::current_exe()
            .map_err(|e| e.to_string())?
            .parent()
            .unwrap()
            .join("lib/libgr.so.1.0.1"),
    );
    if args.iter().any(|a| a == "--check-device") {
        println!("{}", device::native::preflight(&library)?);
        std::process::exit(0);
    }
    if let Some(path) = value("--check-files")? {
        let counts = storage::check_tree(
            Path::new(path),
            value("--export-checked-files")?.map(Path::new),
        )?;
        println!(
            "Read and round-tripped {} patches and {} performances; no engine loaded",
            counts.0, counts.1
        );
        std::process::exit(0);
    }
    if args.iter().any(|a| a == "--device") {
        if args.iter().any(|a| a == "--captures") {
            return Err("Capture mode is desktop-only".into());
        }
        Device::open(
            &library,
            Path::new(value("--data-root")?.unwrap_or("/media/internal")),
        )
        .map(Some)
    } else {
        Ok(None)
    }
}
